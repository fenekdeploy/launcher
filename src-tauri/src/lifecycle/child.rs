//! Supervision of one owned child process.
//!
//! stdout and stderr are read concurrently on their own threads so the child can
//! never block on a full pipe. Captured output is bounded. After the child exits,
//! remaining pipe data is drained for at most [`DRAIN_LIMIT`]; a grandchild that
//! inherited the pipes cannot delay the result indefinitely. The child handle is
//! owned by the supervisor thread, never by a window, so closing the UI cannot drop
//! or kill it.

use std::collections::VecDeque;
use std::io::{BufRead, BufReader, Read};
use std::process::{Child, ChildStderr, ChildStdin, ChildStdout, Command, ExitStatus, Stdio};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc;
use std::sync::{Arc, Mutex, PoisonError};
use std::thread;
use std::time::{Duration, Instant};

/// Maximum time to wait for pipe EOF after the child has exited.
pub const DRAIN_LIMIT: Duration = Duration::from_secs(2);
/// Maximum bytes kept from a single line; longer lines are truncated with a marker.
pub const MAX_LINE_BYTES: usize = 64 * 1024;
/// Lines kept in the in-memory tail.
pub const TAIL_LINES: usize = 2_000;
/// Bytes kept in the in-memory tail.
pub const TAIL_BYTES: usize = 2 * 1024 * 1024;

pub const TRUNCATION_MARKER: &str = " …[line truncated]";
/// How long a start waits for a program that is still held open for writing.
const BUSY_LIMIT: Duration = Duration::from_secs(3);
/// How long a start on Windows tries again a program refused with "access denied".
const DENIED_LIMIT: Duration = Duration::from_secs(8);

/// Whether a start that failed with `kind`, `elapsed` after the first try, is tried
/// again, and after how long.
///
/// - ETXTBSY: a program the launcher has just written (a Java it unpacked, a script)
///   is held open for writing by any process another thread forks while the file is
///   open, until that process calls exec. Nothing ran, and the hold ends on its own.
/// - Access denied on Windows: an antivirus that scans the program as it starts can
///   refuse `CreateProcess` for a moment, and the same Java starts a minute later (a
///   player's log, 2026-12-10: four of eleven starts refused, the others fine). A
///   program that stays refused (a folder without execute permission, AppLocker)
///   still ends in the "Java was blocked" error, only a few seconds later.
fn start_again_after(
    kind: std::io::ErrorKind,
    elapsed: Duration,
    windows: bool,
) -> Option<Duration> {
    match kind {
        std::io::ErrorKind::ExecutableFileBusy if elapsed < BUSY_LIMIT => {
            Some(Duration::from_millis(10))
        }
        std::io::ErrorKind::PermissionDenied if windows && elapsed < DENIED_LIMIT => {
            Some(Duration::from_millis(400))
        }
        _ => None,
    }
}

/// Runs `start` until it succeeds or fails for good ([`start_again_after`]).
fn start_retrying<T>(mut start: impl FnMut() -> std::io::Result<T>) -> std::io::Result<T> {
    let first = Instant::now();
    loop {
        match start() {
            Err(error) => match start_again_after(error.kind(), first.elapsed(), cfg!(windows)) {
                Some(pause) => thread::sleep(pause),
                None => return Err(error),
            },
            started => return started,
        }
    }
}

/// Starts `command`, trying again for a moment while its program is "busy" (ETXTBSY)
/// or, on Windows, refused by a scan ([`start_again_after`]).
pub fn spawn_when_free(command: &mut Command) -> std::io::Result<Child> {
    start_retrying(|| command.spawn())
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Stream {
    Stdout,
    Stderr,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct OutputLine {
    pub stream: Stream,
    pub text: String,
}

/// A bounded tail of captured lines. Oldest lines are dropped first.
#[derive(Debug, Default)]
pub struct OutputTail {
    lines: VecDeque<OutputLine>,
    bytes: usize,
    dropped: u64,
}

impl OutputTail {
    pub fn push(&mut self, line: OutputLine) {
        self.bytes += line.text.len();
        self.lines.push_back(line);
        while self.lines.len() > TAIL_LINES || self.bytes > TAIL_BYTES {
            match self.lines.pop_front() {
                Some(old) => {
                    self.bytes -= old.text.len();
                    self.dropped += 1;
                }
                None => break,
            }
        }
    }

    pub fn lines(&self) -> impl Iterator<Item = &OutputLine> {
        self.lines.iter()
    }

    pub fn len(&self) -> usize {
        self.lines.len()
    }

    pub fn is_empty(&self) -> bool {
        self.lines.is_empty()
    }

    /// Number of lines dropped from the front because of the bounds.
    pub fn dropped(&self) -> u64 {
        self.dropped
    }
}

/// Receives each captured line; used for redaction and log sinks (P09).
pub type LineSink = Box<dyn FnMut(OutputLine) + Send>;

/// Final result of a supervised child.
#[derive(Debug)]
pub struct ChildOutcome {
    pub status: Result<ExitStatus, String>,
    pub duration: Duration,
    /// True when pipes were still open after [`DRAIN_LIMIT`] and capture was closed.
    pub drain_timed_out: bool,
}

/// Splits a byte stream into lines with a hard per-line bound. Invalid UTF-8 is
/// replaced, never rejected.
fn read_lines(reader: impl Read, stream: Stream, mut emit: impl FnMut(OutputLine)) {
    let mut reader = BufReader::with_capacity(16 * 1024, reader);
    let mut line = Vec::with_capacity(256);
    let mut truncated = false;
    loop {
        let buffer = match reader.fill_buf() {
            Ok([]) => break,
            Ok(buffer) => buffer,
            Err(error) if error.kind() == std::io::ErrorKind::Interrupted => continue,
            Err(_) => break,
        };
        let (consumed, newline) = match buffer.iter().position(|b| *b == b'\n') {
            Some(index) => (index + 1, true),
            None => (buffer.len(), false),
        };
        let content = &buffer[..if newline { consumed - 1 } else { consumed }];
        let room = MAX_LINE_BYTES.saturating_sub(line.len());
        if content.len() > room {
            line.extend_from_slice(&content[..room]);
            truncated = true;
        } else {
            line.extend_from_slice(content);
        }
        reader.consume(consumed);
        if newline {
            emit(finish_line(&mut line, &mut truncated, stream));
        }
    }
    if !line.is_empty() || truncated {
        emit(finish_line(&mut line, &mut truncated, stream));
    }
}

fn finish_line(line: &mut Vec<u8>, truncated: &mut bool, stream: Stream) -> OutputLine {
    if line.last() == Some(&b'\r') {
        line.pop();
    }
    let mut text = String::from_utf8_lossy(line).into_owned();
    if *truncated {
        text.push_str(TRUNCATION_MARKER);
    }
    line.clear();
    *truncated = false;
    OutputLine { stream, text }
}

/// What the supervisor thread is asked to do with its child. Both act on the child it
/// holds, before that child is reaped, so its PID cannot belong to another process yet.
enum Request {
    /// End it at once.
    Kill,
    /// Ask it to close as its window's close button would; the answer says
    /// whether the request reached it. With a [`CloseTo`], the process it names
    /// instead, when it names one.
    Close(mpsc::Sender<bool>, Option<CloseTo>),
}

/// Which process a close request goes to, given the child's PID: the game's Java
/// under a wrapper that stays its parent, checked again as it is asked.
/// `None` sends it to the child itself.
pub type CloseTo = Arc<dyn Fn(u32) -> Option<u32> + Send + Sync>;

/// How long [`Closing::answer`] waits for the supervisor's answer.
const CLOSE_ANSWER: Duration = Duration::from_secs(8);

/// A running supervised child. Dropping this value does not kill the child.
pub struct Supervised {
    pid: u32,
    started: Instant,
    kill_tx: mpsc::Sender<Request>,
    exited: Arc<AtomicBool>,
    close_to: Mutex<Option<CloseTo>>,
}

impl Supervised {
    /// Sends later close requests where `close_to` says.
    pub fn close_through(&self, close_to: CloseTo) {
        *self.close_to.lock().unwrap_or_else(PoisonError::into_inner) = Some(close_to);
    }

    pub fn pid(&self) -> u32 {
        self.pid
    }

    pub fn started(&self) -> Instant {
        self.started
    }

    /// True once the process has exited (its output may still be draining).
    pub fn has_exited(&self) -> bool {
        self.exited.load(Ordering::SeqCst)
    }

    /// Requests termination of this exact owned child. Never targets other
    /// processes. Returns false once the child has exited.
    pub fn kill(&self) -> bool {
        !self.exited.load(Ordering::SeqCst) && self.kill_tx.send(Request::Kill).is_ok()
    }

    /// Asks this exact owned child to close and save, the way closing its window does
    /// ([`super::close`]). The answer comes from [`Closing::answer`]; `None` once
    /// the child has exited.
    pub fn ask_to_close(&self) -> Option<Closing> {
        if self.exited.load(Ordering::SeqCst) {
            return None;
        }
        let (tx, rx) = mpsc::channel();
        let close_to = self
            .close_to
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .clone();
        self.kill_tx.send(Request::Close(tx, close_to)).ok()?;
        Some(Closing(rx))
    }
}

/// A request to close on its way to the supervisor thread.
pub struct Closing(mpsc::Receiver<bool>);

impl Closing {
    /// `Some(true)` when the request reached the child, `Some(false)` when it could not
    /// be asked (no window yet, or not on this system), `None` when it ended first.
    pub fn answer(self) -> Option<bool> {
        self.0.recv_timeout(CLOSE_ANSWER).ok()
    }
}

/// Windows `CreateProcess` flag that prevents allocating a visible console window
/// (`conhost.exe` / Windows Terminal) for console-subsystem executables such as
/// `java.exe`, `cmd.exe`, or `taskkill.exe`.
pub const WINDOWS_NO_WINDOW: u32 = 0x0800_0000;

/// Configures `command` so it never opens a visible console window on Windows.
/// No-op on other platforms.
pub fn no_window(command: &mut Command) {
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt as _;
        command.creation_flags(WINDOWS_NO_WINDOW);
    }
    #[cfg(not(windows))]
    let _ = command;
}

/// Spawns `command` with piped output and supervises it on background threads.
/// `on_process_exit` runs as soon as the process has exited, before the output
/// drain; `on_exit` runs exactly once afterwards with the final outcome. Both run
/// on the supervisor thread.
pub fn spawn(
    command: Command,
    sink: LineSink,
    on_process_exit: impl FnOnce() + Send + 'static,
    on_exit: impl FnOnce(ChildOutcome) + Send + 'static,
) -> std::io::Result<Supervised> {
    spawn_inner(
        command,
        false,
        Tree::Alone,
        0,
        sink,
        on_process_exit,
        on_exit,
    )
    .map(|(supervised, _)| supervised)
}

/// What else ends with a child.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Tree {
    /// Only the child; what it started is left alone.
    Alone,
    /// A child that leads its own process group (a wrapped game): a kill
    /// ends the whole group.
    Group,
    /// Everything the child started ends with it, on a kill and when it exits by
    /// itself (LabyMod): a process group on Unix, a job on Windows. The
    /// child starts in the job, so nothing it starts can slip out before the job
    /// holds it.
    EndsWithChild,
}

/// [`spawn`] for a child that started its own process group (a command or a
/// wrapped game): a kill ends the whole group, so a script's or a wrapper's
/// children end with it.
pub fn spawn_grouped(
    command: Command,
    sink: LineSink,
    on_process_exit: impl FnOnce() + Send + 'static,
    on_exit: impl FnOnce(ChildOutcome) + Send + 'static,
) -> std::io::Result<Supervised> {
    spawn_inner(
        command,
        false,
        Tree::Group,
        0,
        sink,
        on_process_exit,
        on_exit,
    )
    .map(|(supervised, _)| supervised)
}

/// [`spawn`] with a piped stdin, for a child that takes console commands (a
/// world server). The caller owns the returned writer; dropping it closes stdin.
pub fn spawn_with_stdin(
    command: Command,
    sink: LineSink,
    on_process_exit: impl FnOnce() + Send + 'static,
    on_exit: impl FnOnce(ChildOutcome) + Send + 'static,
) -> std::io::Result<(Supervised, ChildStdin)> {
    spawn_with_stdin_in(command, Tree::Alone, 0, sink, on_process_exit, on_exit)
}

/// [`spawn_with_stdin`], with what ends with the child and extra Windows
/// `CreateProcess` creation flags (always combined with [`WINDOWS_NO_WINDOW`]).
pub fn spawn_with_stdin_in(
    command: Command,
    tree: Tree,
    windows_flags: u32,
    sink: LineSink,
    on_process_exit: impl FnOnce() + Send + 'static,
    on_exit: impl FnOnce(ChildOutcome) + Send + 'static,
) -> std::io::Result<(Supervised, ChildStdin)> {
    let (supervised, stdin) = spawn_inner(
        command,
        true,
        tree,
        windows_flags,
        sink,
        on_process_exit,
        on_exit,
    )?;
    let stdin = stdin.ok_or_else(|| std::io::Error::other("stdin was not piped"))?;
    Ok((supervised, stdin))
}

fn spawn_inner(
    mut command: Command,
    piped_stdin: bool,
    tree: Tree,
    windows_flags: u32,
    sink: LineSink,
    on_process_exit: impl FnOnce() + Send + 'static,
    on_exit: impl FnOnce(ChildOutcome) + Send + 'static,
) -> std::io::Result<(Supervised, Option<ChildStdin>)> {
    command
        .stdin(if piped_stdin {
            Stdio::piped()
        } else {
            Stdio::null()
        })
        .stdout(Stdio::piped())
        .stderr(Stdio::piped());
    // A grouped child leads its own group here too: a command made again on the way
    // (the macOS sandbox wraps it in `sandbox-exec`) loses the group its caller set, and
    // a kill of a group that does not exist would leave the game running.
    // On Linux it also leads a session of its own, without the launcher's terminal.
    #[cfg(target_os = "linux")]
    if tree != Tree::Alone {
        game_sandbox::own_session(&mut command);
    }
    #[cfg(all(unix, not(target_os = "linux")))]
    if tree != Tree::Alone {
        use std::os::unix::process::CommandExt;
        command.process_group(0);
    }
    #[cfg(not(windows))]
    let _ = windows_flags;
    let started = Instant::now();
    // Supervised children always have piped stdio and never want a visible console
    // window on Windows; enforcing `WINDOWS_NO_WINDOW` here guarantees wrappers or
    // priority changes cannot accidentally clear it.
    // The job holds the child from its start, and what it starts; closing it ends them.
    #[cfg(windows)]
    let (mut child, mut job) = {
        let flags = WINDOWS_NO_WINDOW | windows_flags;
        match tree {
            Tree::EndsWithChild => {
                let (child, job) =
                    start_retrying(|| process_tree::Job::start(&mut command, flags))?;
                (child, Some(job))
            }
            Tree::Alone | Tree::Group => {
                use std::os::windows::process::CommandExt as _;
                command.creation_flags(flags);
                (spawn_when_free(&mut command)?, None)
            }
        }
    };
    #[cfg(not(windows))]
    let mut child = spawn_when_free(&mut command)?;
    let pid = child.id();
    let stdin = child.stdin.take();
    let stdout = child.stdout.take();
    let stderr = child.stderr.take();
    let (kill_tx, kill_rx) = mpsc::channel::<Request>();
    let exited = Arc::new(AtomicBool::new(false));
    let exited_flag = Arc::clone(&exited);

    let sink = Arc::new(Mutex::new(sink));
    let (done_tx, done_rx) = mpsc::channel::<()>();
    let readers = start_readers(stdout, stderr, &sink, &done_tx);
    drop(done_tx);

    thread::Builder::new()
        .name(format!("child-{pid}"))
        .spawn(move || {
            let status = wait_or_kill(
                &mut child,
                &kill_rx,
                tree,
                #[cfg(windows)]
                &mut job,
            );
            // Whatever the game started that is still running ends here.
            #[cfg(windows)]
            drop(job);
            exited_flag.store(true, Ordering::SeqCst);
            on_process_exit();
            let deadline = Instant::now() + DRAIN_LIMIT;
            let mut finished = 0;
            let mut drain_timed_out = false;
            while finished < readers {
                let remaining = deadline.saturating_duration_since(Instant::now());
                match done_rx.recv_timeout(remaining) {
                    Ok(()) => finished += 1,
                    Err(mpsc::RecvTimeoutError::Timeout) => {
                        drain_timed_out = true;
                        break;
                    }
                    Err(mpsc::RecvTimeoutError::Disconnected) => break,
                }
            }
            on_exit(ChildOutcome {
                status,
                duration: started.elapsed(),
                drain_timed_out,
            });
        })?;

    Ok((
        Supervised {
            pid,
            started,
            kill_tx,
            exited,
            close_to: Mutex::new(None),
        },
        stdin,
    ))
}

fn start_readers(
    stdout: Option<ChildStdout>,
    stderr: Option<ChildStderr>,
    sink: &Arc<Mutex<LineSink>>,
    done: &mpsc::Sender<()>,
) -> usize {
    let mut count = 0;
    let mut start = |reader: Box<dyn Read + Send>, stream: Stream| {
        let sink = Arc::clone(sink);
        let done = done.clone();
        let spawned = thread::Builder::new()
            .name(format!("child-{stream:?}").to_lowercase())
            .spawn(move || {
                read_lines(reader, stream, |line| {
                    let mut sink = sink.lock().unwrap_or_else(PoisonError::into_inner);
                    (sink)(line);
                });
                let _ = done.send(());
            });
        if spawned.is_ok() {
            count += 1;
        }
    };
    if let Some(stdout) = stdout {
        start(Box::new(stdout), Stream::Stdout);
    }
    if let Some(stderr) = stderr {
        start(Box::new(stderr), Stream::Stderr);
    }
    count
}

/// Waits for exit, polling only to notice an explicit kill request. The poll
/// interval is short enough for a responsive Stop and cheap enough to be idle.
fn wait_or_kill(
    child: &mut Child,
    kill_rx: &mpsc::Receiver<Request>,
    tree: Tree,
    #[cfg(windows)] job: &mut Option<process_tree::Job>,
) -> Result<ExitStatus, String> {
    loop {
        if tree == Tree::EndsWithChild {
            match exited_unreaped(child) {
                Ok(true) => {
                    // The child is not yet reaped, so its id still names its group.
                    // On Windows the job does this when it is closed.
                    #[cfg(unix)]
                    kill_group(child.id());
                    return child.wait().map_err(|e| format!("{:?}", e.kind()));
                }
                Ok(false) => {}
                Err(error) => return Err(error),
            }
        } else {
            match child.try_wait() {
                Ok(Some(status)) => return Ok(status),
                Ok(None) => {}
                Err(error) => return Err(format!("{:?}", error.kind())),
            }
        }
        match kill_rx.recv_timeout(Duration::from_millis(250)) {
            Ok(Request::Kill) => {
                // On Windows, `Tree::EndsWithChild` already holds the child and
                // everything it started in `job`; dropping it terminates the
                // whole tree at once instead of blocking on `taskkill.exe`.
                #[cfg(windows)]
                if job.take().is_none() && tree == Tree::Group {
                    kill_group(child.id());
                }
                #[cfg(not(windows))]
                if tree != Tree::Alone {
                    kill_group(child.id());
                }
                let _ = child.kill();
                return child.wait().map_err(|e| format!("{:?}", e.kind()));
            }
            // Not reaped yet: the PID is still this child's, even if it has just ended.
            Ok(Request::Close(answer, close_to)) => {
                let pid = close_to
                    .and_then(|to| to(child.id()))
                    .unwrap_or_else(|| child.id());
                let _ = answer.send(super::close::ask(pid));
            }
            Err(mpsc::RecvTimeoutError::Timeout | mpsc::RecvTimeoutError::Disconnected) => {}
        }
    }
}

/// Whether the child has exited, leaving it unreaped (Unix): its id stays its own
/// and its group's until [`Child::wait`].
#[cfg(unix)]
fn exited_unreaped(child: &Child) -> Result<bool, String> {
    use rustix::process::{Pid, WaitId, WaitIdOptions, waitid};
    let pid = i32::try_from(child.id())
        .ok()
        .and_then(Pid::from_raw)
        .ok_or_else(|| "InvalidInput".to_owned())?;
    let options = WaitIdOptions::EXITED | WaitIdOptions::NOHANG | WaitIdOptions::NOWAIT;
    match waitid(WaitId::Pid(pid), options) {
        Ok(found) => Ok(found.is_some()),
        Err(rustix::io::Errno::INTR) => Ok(false),
        Err(error) => Err(format!("{:?}", std::io::Error::from(error).kind())),
    }
}

/// Windows: the job ends what is left, so a plain wait is enough.
#[cfg(not(unix))]
fn exited_unreaped(child: &mut Child) -> Result<bool, String> {
    child
        .try_wait()
        .map(|s| s.is_some())
        .map_err(|e| format!("{:?}", e.kind()))
}

/// Ends the process group a grouped child leads (its id is the group's), while
/// the child is not yet waited for, so the id cannot belong to another group.
#[cfg(unix)]
fn kill_group(pid: u32) {
    if let Some(group) = i32::try_from(pid)
        .ok()
        .and_then(rustix::process::Pid::from_raw)
    {
        let _ = rustix::process::kill_process_group(group, rustix::process::Signal::KILL);
    }
}

/// Windows has no process groups: `taskkill /T` ends the child's whole tree (a
/// `.bat` started through `cmd /c` and what it started), while the child is not yet
/// waited for, so its id is still its own.
#[cfg(windows)]
fn kill_group(pid: u32) {
    use std::os::windows::process::CommandExt;
    let Some(root) = std::env::var_os("SystemRoot") else {
        return;
    };
    let program = std::path::Path::new(&root)
        .join("System32")
        .join("taskkill.exe");
    let _ = Command::new(program)
        .args(["/T", "/F", "/PID", &pid.to_string()])
        .creation_flags(WINDOWS_NO_WINDOW)
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .status();
}

#[cfg(not(any(unix, windows)))]
fn kill_group(_pid: u32) {}

/// A game that runs in a process the launcher did not start itself and cannot wait on:
/// on a phone, the app's own `:game` process. It is watched instead.
pub trait Remote: Send + 'static {
    /// Its exit status once it has ended.
    fn try_wait(&mut self) -> Result<Option<ExitStatus>, String>;
    /// Ends it at once.
    fn kill(&mut self);
}

/// How often a remote game's output file is looked at.
const FOLLOW_EVERY: Duration = Duration::from_millis(100);

/// A file another process writes, read as it grows: the end of the file is the end of the
/// output only once `ended` is set (after the writer is gone).
pub struct FollowFile {
    path: std::path::PathBuf,
    file: Option<std::fs::File>,
    ended: Arc<AtomicBool>,
}

impl FollowFile {
    pub fn new(path: std::path::PathBuf, ended: Arc<AtomicBool>) -> Self {
        Self {
            path,
            file: None,
            ended,
        }
    }
}

impl Read for FollowFile {
    fn read(&mut self, buf: &mut [u8]) -> std::io::Result<usize> {
        loop {
            // Looked at before the read: what was written before the end is read.
            let ended = self.ended.load(Ordering::SeqCst);
            if self.file.is_none() {
                self.file = std::fs::File::open(&self.path).ok();
            }
            if let Some(file) = &mut self.file {
                let read = file.read(buf)?;
                if read > 0 {
                    return Ok(read);
                }
            }
            if ended {
                return Ok(0);
            }
            thread::sleep(FOLLOW_EVERY);
        }
    }
}

/// Watches `remote` as [`spawn`] watches a child: its output (one stream, the file
/// `output`) goes to `sink`, `on_process_exit` runs when it ends and `on_exit` once the
/// output is read (waiting at most [`DRAIN_LIMIT`] more).
pub fn supervise_remote(
    mut remote: impl Remote,
    pid: u32,
    output: std::path::PathBuf,
    sink: LineSink,
    on_process_exit: impl FnOnce() + Send + 'static,
    on_exit: impl FnOnce(ChildOutcome) + Send + 'static,
) -> std::io::Result<Supervised> {
    let started = Instant::now();
    let (kill_tx, kill_rx) = mpsc::channel::<Request>();
    let exited = Arc::new(AtomicBool::new(false));
    let exited_flag = Arc::clone(&exited);
    let ended = Arc::new(AtomicBool::new(false));
    let (done_tx, done_rx) = mpsc::channel::<()>();
    let reader = FollowFile::new(output, Arc::clone(&ended));
    thread::Builder::new()
        .name("game-output".to_owned())
        .spawn(move || {
            read_lines(reader, Stream::Stdout, sink);
            let _ = done_tx.send(());
        })?;
    thread::Builder::new()
        .name(format!("game-{pid}"))
        .spawn(move || {
            let status = loop {
                match remote.try_wait() {
                    Ok(Some(status)) => break Ok(status),
                    Ok(None) => {}
                    Err(error) => break Err(error),
                }
                match kill_rx.recv_timeout(Duration::from_millis(250)) {
                    Ok(Request::Kill) => remote.kill(),
                    // A phone's game has no window to close from here.
                    Ok(Request::Close(answer, _)) => {
                        let _ = answer.send(false);
                    }
                    Err(_) => {}
                }
            };
            exited_flag.store(true, Ordering::SeqCst);
            ended.store(true, Ordering::SeqCst);
            on_process_exit();
            let drain_timed_out = done_rx.recv_timeout(DRAIN_LIMIT).is_err();
            on_exit(ChildOutcome {
                status,
                duration: started.elapsed(),
                drain_timed_out,
            });
        })?;
    Ok(Supervised {
        pid,
        started,
        kill_tx,
        exited,
        close_to: Mutex::new(None),
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_start_refused_for_a_moment_is_tried_again_only_where_that_happens() {
        use std::io::ErrorKind::{ExecutableFileBusy, NotFound, PermissionDenied};
        let now = Duration::ZERO;
        assert!(start_again_after(ExecutableFileBusy, now, false).is_some());
        assert!(start_again_after(ExecutableFileBusy, BUSY_LIMIT, false).is_none());
        // An antivirus scan refuses a start on Windows only; elsewhere access denied
        // is a real refusal.
        assert!(start_again_after(PermissionDenied, now, true).is_some());
        assert!(start_again_after(PermissionDenied, now, false).is_none());
        assert!(start_again_after(PermissionDenied, DENIED_LIMIT, true).is_none());
        assert!(start_again_after(NotFound, now, true).is_none());

        let mut tries = 0;
        let started = start_retrying(|| {
            tries += 1;
            if tries < 3 {
                Err(std::io::Error::from(ExecutableFileBusy))
            } else {
                Ok(tries)
            }
        });
        assert_eq!(started.unwrap(), 3);
        let mut tries = 0;
        let refused: std::io::Result<()> = start_retrying(|| {
            tries += 1;
            Err(std::io::Error::from(NotFound))
        });
        assert_eq!(refused.unwrap_err().kind(), NotFound);
        assert_eq!(tries, 1);
    }

    /// A grouped child leads its own group and session, away from the launcher's terminal.
    #[cfg(target_os = "linux")]
    #[test]
    fn a_grouped_child_leads_its_own_session() {
        let dir = tempfile::tempdir().unwrap();
        let out = dir.path().join("ids");
        let mut command = Command::new("/bin/sh");
        command.arg("-c").arg(format!(
            "echo $$ $(cut -d' ' -f5,6 /proc/$$/stat) > '{}'",
            out.display()
        ));
        let (tx, rx) = mpsc::channel();
        let _supervised = spawn_grouped(
            command,
            Box::new(|_| {}),
            || {},
            move |o| {
                let _ = tx.send(o);
            },
        )
        .unwrap();
        rx.recv_timeout(Duration::from_secs(10)).unwrap();
        let text = std::fs::read_to_string(&out).unwrap();
        let ids: Vec<&str> = text.split_whitespace().collect();
        assert_eq!(ids.len(), 3, "{text}");
        assert_eq!(ids[0], ids[1], "its own group");
        assert_eq!(ids[0], ids[2], "its own session");
    }

    /// A close goes where `close_through` says, and to the child when it says nothing.
    #[cfg(all(unix, not(target_os = "android")))]
    #[test]
    fn a_close_goes_where_it_is_sent() {
        let mut inner = Command::new("sleep").arg("30").spawn().unwrap();
        let inner_pid = inner.id();
        let mut command = Command::new("sleep");
        command.arg("30");
        let (tx, rx) = mpsc::channel();
        let supervised = spawn(
            command,
            Box::new(|_| {}),
            || {},
            move |o| {
                let _ = tx.send(o);
            },
        )
        .unwrap();
        supervised.close_through(Arc::new(move |_| Some(inner_pid)));
        assert_eq!(supervised.ask_to_close().unwrap().answer(), Some(true));
        assert!(std::os::unix::process::ExitStatusExt::signal(&inner.wait().unwrap()).is_some());
        assert!(!supervised.has_exited());
        supervised.close_through(Arc::new(|_| None));
        assert_eq!(supervised.ask_to_close().unwrap().answer(), Some(true));
        rx.recv_timeout(Duration::from_secs(10)).unwrap();
    }

    #[test]
    fn lines_are_split_bounded_and_lossy() {
        let mut long = vec![b'x'; MAX_LINE_BYTES + 10];
        long.extend_from_slice(b"\nnext\r\n\xff\xfe tail");
        let mut lines = Vec::new();
        read_lines(&long[..], Stream::Stdout, |l| lines.push(l.text));
        assert_eq!(lines.len(), 3);
        assert_eq!(lines[0].len(), MAX_LINE_BYTES + TRUNCATION_MARKER.len());
        assert!(lines[0].ends_with(TRUNCATION_MARKER));
        assert_eq!(lines[1], "next");
        assert!(lines[2].ends_with(" tail"));
    }

    #[test]
    fn tail_is_bounded_by_lines() {
        let mut tail = OutputTail::default();
        for i in 0..(TAIL_LINES + 5) {
            tail.push(OutputLine {
                stream: Stream::Stdout,
                text: format!("{i}"),
            });
        }
        assert_eq!(tail.len(), TAIL_LINES);
        assert_eq!(tail.dropped(), 5);
        assert_eq!(tail.lines().next().unwrap().text, "5");
    }

    #[test]
    fn tail_is_bounded_by_bytes() {
        let mut tail = OutputTail::default();
        let big = "y".repeat(MAX_LINE_BYTES);
        for _ in 0..40 {
            tail.push(OutputLine {
                stream: Stream::Stderr,
                text: big.clone(),
            });
        }
        assert!(tail.lines().map(|l| l.text.len()).sum::<usize>() <= TAIL_BYTES);
        assert!(tail.dropped() > 0);
    }

    /// Writes its output on the second look and ends with code 3 on the fifth.
    #[cfg(unix)]
    struct Finishing(u32, std::path::PathBuf);

    #[cfg(unix)]
    impl Remote for Finishing {
        fn try_wait(&mut self) -> Result<Option<ExitStatus>, String> {
            use std::os::unix::process::ExitStatusExt;
            self.0 += 1;
            if self.0 == 2 {
                std::fs::write(&self.1, "first\nsecond\nlast without newline").unwrap();
            }
            Ok((self.0 >= 5).then(|| ExitStatus::from_raw(3 << 8)))
        }

        fn kill(&mut self) {}
    }

    /// Runs until it is killed.
    #[cfg(unix)]
    struct Endless(Arc<AtomicBool>);

    #[cfg(unix)]
    impl Remote for Endless {
        fn try_wait(&mut self) -> Result<Option<ExitStatus>, String> {
            use std::os::unix::process::ExitStatusExt;
            Ok(self
                .0
                .load(Ordering::SeqCst)
                .then(|| ExitStatus::from_raw(9)))
        }

        fn kill(&mut self) {
            self.0.store(true, Ordering::SeqCst);
        }
    }

    #[cfg(unix)]
    #[test]
    fn a_remote_game_is_followed_to_its_end_and_its_output_read_whole() {
        let dir = tempfile::tempdir().unwrap();
        let out = dir.path().join("game.out");
        let lines = Arc::new(Mutex::new(Vec::new()));
        let seen = Arc::clone(&lines);
        let (tx, rx) = mpsc::channel();
        let supervised = supervise_remote(
            Finishing(0, out.clone()),
            42,
            out,
            Box::new(move |line| seen.lock().unwrap().push(line.text)),
            || {},
            move |outcome| tx.send(outcome).unwrap(),
        )
        .unwrap();
        assert_eq!(supervised.pid(), 42);
        let outcome = rx.recv_timeout(Duration::from_secs(10)).unwrap();
        assert_eq!(outcome.status.unwrap().code(), Some(3));
        assert!(!outcome.drain_timed_out);
        assert!(supervised.has_exited());
        assert_eq!(
            *lines.lock().unwrap(),
            ["first", "second", "last without newline"]
        );
    }

    #[cfg(unix)]
    #[test]
    fn a_remote_game_without_output_is_killed_on_request() {
        use std::os::unix::process::ExitStatusExt;
        let dir = tempfile::tempdir().unwrap();
        let killed = Arc::new(AtomicBool::new(false));
        let (tx, rx) = mpsc::channel();
        let supervised = supervise_remote(
            Endless(Arc::clone(&killed)),
            7,
            dir.path().join("missing.out"),
            Box::new(|_| {}),
            || {},
            move |outcome| tx.send(outcome).unwrap(),
        )
        .unwrap();
        assert!(supervised.kill());
        let outcome = rx.recv_timeout(Duration::from_secs(10)).unwrap();
        assert!(killed.load(Ordering::SeqCst));
        assert_eq!(outcome.status.unwrap().signal(), Some(9));
    }

    /// Starts a shell that leaves a process behind (a grandchild, which starts its own
    /// child on Windows) and then exits at once, or, with `crash`, keeps running until it
    /// is killed; true when what it left was still running after the shell ended. What it
    /// leaves writes its file every second, and only what comes after the end counts: a
    /// busy machine can take seconds to get to the kill.
    fn left_behind_outlives(tree: Tree, crash: bool) -> bool {
        let dir = tempfile::tempdir().unwrap();
        let marker = dir.path().join("late");
        #[cfg(unix)]
        let command = {
            let mut command = Command::new("/bin/sh");
            command.arg("-c").arg(format!(
                "(for i in 1 2 3 4 5 6 7 8 9 10 11 12 13 14 15; do sleep 1; touch '{}'; done) \
                 >/dev/null 2>&1 </dev/null & {}",
                marker.display(),
                if crash { "sleep 30" } else { "exit 0" }
            ));
            command
        };
        #[cfg(windows)]
        let command = {
            use std::os::windows::process::CommandExt as _;
            let path = marker.display().to_string();
            assert!(!path.contains([' ', '"', '&']), "{path}");
            let mut command = Command::new("cmd.exe");
            command.raw_arg(format!(
                "/D /C start \"\" /B cmd /D /C \"for /L %i in (1,1,15) do \
                 @(ping -n 2 127.0.0.1 >NUL & echo x>{path})\" \
                 >NUL 2>NUL <NUL & {}",
                if crash {
                    "ping -n 30 127.0.0.1 >NUL"
                } else {
                    "exit 0"
                }
            ));
            command
        };
        let (tx, rx) = mpsc::channel();
        let (supervised, _stdin) = spawn_with_stdin_in(
            command,
            tree,
            0,
            Box::new(|_| {}),
            || {},
            move |outcome| {
                let _ = tx.send(outcome);
            },
        )
        .unwrap();
        if crash {
            // The game ends as a crash would: the launcher's kill, its own children
            // still running.
            thread::sleep(Duration::from_millis(700));
            assert!(supervised.kill());
        }
        let outcome = rx.recv_timeout(Duration::from_secs(20)).unwrap();
        if !crash {
            assert!(outcome.status.unwrap().success());
        }
        thread::sleep(Duration::from_millis(500));
        let _ = std::fs::remove_file(&marker);
        thread::sleep(Duration::from_secs(4));
        marker.exists()
    }

    #[cfg(any(unix, windows))]
    #[test]
    fn what_a_labymod_game_started_ends_with_it() {
        for crash in [false, true] {
            assert!(
                !left_behind_outlives(Tree::EndsWithChild, crash),
                "a process the game started outlived the game (crash: {crash})"
            );
            // The same shell alone leaves it running: the check above means something.
            assert!(left_behind_outlives(Tree::Alone, crash), "crash: {crash}");
        }
    }

    #[cfg(windows)]
    #[test]
    fn supervised_console_child_has_no_visible_window() {
        use std::os::windows::process::CommandExt as _;
        for tree in [Tree::Alone, Tree::Group, Tree::EndsWithChild] {
            let mut command = Command::new("cmd.exe");
            // Even if a caller explicitly cleared creation_flags, spawn_inner enforces
            // WINDOWS_NO_WINDOW across all Tree modes.
            command.creation_flags(0);
            command.args(["/D", "/C", "echo ready & ping -n 3 127.0.0.1 >NUL"]);
            let (line_tx, line_rx) = mpsc::channel();
            let (exit_tx, exit_rx) = mpsc::channel();
            let (supervised, _stdin) = spawn_with_stdin_in(
                command,
                tree,
                0,
                Box::new(move |line| {
                    let _ = line_tx.send(line.text);
                }),
                || {},
                move |outcome| {
                    let _ = exit_tx.send(outcome);
                },
            )
            .unwrap();
            let first = line_rx.recv_timeout(Duration::from_secs(10)).unwrap();
            assert_eq!(first.trim(), "ready");
            assert!(
                !crate::lifecycle::close::has_visible_window_in_tree(supervised.pid()),
                "console child opened a visible window under {tree:?}"
            );
            let outcome = exit_rx.recv_timeout(Duration::from_secs(15)).unwrap();
            assert!(outcome.status.unwrap().success());
        }
    }
}
