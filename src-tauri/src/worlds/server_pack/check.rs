//! The start check of a server pack: the pack's files, written again
//! into a folder of their own, started once on the Java the version names,
//! as its start script would. The copy listens on loopback only, in offline
//! mode with an empty whitelist, so nobody can join it, and goes once the
//! server stopped. A start that fails names the mod the loader or the crash
//! report blames ([`failure`]) and its file, for "Remove from the server".

use std::io::Write as _;
use std::path::{Path, PathBuf};
use std::sync::{Arc, Condvar, Mutex, PoisonError};
use std::time::{Duration, Instant, SystemTime};

use super::layout::{Body, Entry};
use super::texts::{self, Start};
use crate::download::CancelToken;
use crate::error::{ErrorCode, LauncherError, LauncherResult};
use crate::lifecycle::child::{self, OutputLine};
use crate::runtime::probe;
use crate::worlds::failure::{self, Problem};
use crate::worlds::output::{self, Event};
use crate::worlds::{host, ping};

/// A start that writes nothing for this long failed.
pub const SILENCE: Duration = Duration::from_secs(180);
/// A start still writing that is not ready after this long failed.
pub const LIMIT: Duration = Duration::from_secs(15 * 60);
/// Time to answer a status ping after the `Done (` line.
const PING_WINDOW: Duration = Duration::from_secs(15);
const PING_TIMEOUT: Duration = Duration::from_secs(3);
/// Time to save and exit after `stop`.
const STOP_WAIT: Duration = Duration::from_secs(60);

/// Files of the pack the copy does without: who may enter and the EULA are
/// the copy's own.
const LEFT_OUT: [&str; 6] = [
    "server.properties",
    "eula.txt",
    "whitelist.json",
    "white-list.txt",
    "ops.json",
    "ops.txt",
];

/// How the check went.
#[derive(Debug, Clone)]
pub enum Outcome {
    /// The server started and answered.
    Started { seconds: u64 },
    /// It did not; `file` is the mod file of the pack its failure blames.
    Failed {
        error: LauncherError,
        file: Option<String>,
        mod_name: Option<String>,
        /// The server's last lines, for a test to show; the window does not.
        last_lines: Vec<String>,
    },
}

#[derive(Default)]
struct Seen {
    done: bool,
    bind_failed: bool,
    eula: bool,
    exited: bool,
    last_line: Option<Instant>,
    problems: Vec<Problem>,
    /// The last `KEPT_LINES` lines the server wrote.
    lines: std::collections::VecDeque<String>,
}

/// Lines of the server's output a failed check keeps.
const KEPT_LINES: usize = 40;

type Signal = Arc<(Mutex<Seen>, Condvar)>;

fn seen(signal: &Signal) -> std::sync::MutexGuard<'_, Seen> {
    signal.0.lock().unwrap_or_else(PoisonError::into_inner)
}

/// The copy's `server.properties`: the pack's, with loopback, offline mode,
/// an empty whitelist and `port`.
fn copy_properties(entries: &[Entry], port: u16) -> String {
    let pack = entries
        .iter()
        .find(|e| e.path == "server.properties")
        .and_then(|e| match &e.body {
            Body::Bytes(bytes) => std::str::from_utf8(bytes).ok().map(str::to_owned),
            Body::File(_) => None,
        })
        .unwrap_or_default();
    let fixed = [
        ("online-mode", "false".to_owned()),
        ("server-ip", "127.0.0.1".to_owned()),
        ("server-port", port.to_string()),
        ("white-list", "true".to_owned()),
        ("enforce-whitelist", "true".to_owned()),
        ("enable-rcon", "false".to_owned()),
        ("enable-query", "false".to_owned()),
    ];
    let mut text = String::from("# The launcher's start check of this pack.\n");
    for line in pack.lines() {
        let key = line.split('=').next().unwrap_or_default();
        if line.starts_with('#') || fixed.iter().any(|(k, _)| *k == key) {
            continue;
        }
        text.push_str(line);
        text.push('\n');
    }
    for (key, value) in fixed {
        text.push_str(&format!("{key}={value}\n"));
    }
    text
}

/// The mod files of the copy.
fn mod_files(dir: &Path) -> Vec<String> {
    std::fs::read_dir(dir.join("mods"))
        .map(|entries| {
            entries
                .filter_map(Result::ok)
                .take(4096)
                .map(|e| e.file_name().to_string_lossy().into_owned())
                .collect()
        })
        .unwrap_or_default()
}

/// The check's server command, run in `dir`.
fn command(
    java: &Path,
    start: &Start,
    heap_mib: u32,
    dir: &Path,
    record: crate::sandbox::Record,
    root: &crate::storage::paths::DataRoot,
) -> std::process::Command {
    let mut command = probe::sanitized_command(java);
    // Java's write check in the Windows sandbox's Low server.
    command.args(crate::compat::low_writes_option(root, record));
    if let Start::Jar(_) = start {
        command.args(texts::jvm_flags(heap_mib));
    }
    command.args(start.tail(cfg!(windows))).current_dir(dir);
    command
}

/// `command` in the mod sandbox when `record` has it on, as a hosted world's server
/// runs (`worlds::host`): the check's folder, Java and the server's own files only.
/// Never without the sandbox the player chose.
fn sandboxed(
    command: std::process::Command,
    record: crate::sandbox::Record,
    root: &crate::storage::paths::DataRoot,
    java: &Path,
    dir: &Path,
) -> LauncherResult<std::process::Command> {
    let args: Vec<String> = command
        .get_args()
        .map(|a| a.to_string_lossy().into_owned())
        .collect();
    let mut folders =
        crate::sandbox::Folders::for_game(dir, dir, java, &args, &crate::sandbox::Roots::of(root));
    folders.server = true;
    let (command, applied) = crate::sandbox::apply(command, record, &folders);
    match applied {
        crate::sandbox::Applied::Busy => Err(LauncherError::new(
            crate::error::ErrorCode::GameAlreadyRunning,
            "Another world's server is already running in the sandbox. Stop it first.",
        )),
        crate::sandbox::Applied::Refused => Err(LauncherError::new(
            crate::error::ErrorCode::RepairRequired,
            "The sandbox couldn’t prepare this world’s files, so the server can’t start.",
        )),
        _ => Ok(command),
    }
}

/// Starts the pack of `entries` from a copy under `work` with `java`, waits
/// for it to be ready and stops it. The copy is removed afterwards.
/// The pack's mods run in the source's mod sandbox when it is on.
pub fn run(
    entries: &[Entry],
    start: &Start,
    java: (
        &Path,
        crate::sandbox::Record,
        &crate::storage::paths::DataRoot,
    ),
    heap_mib: u32,
    work: &Path,
    cancel: &CancelToken,
) -> LauncherResult<Outcome> {
    std::fs::create_dir_all(work).map_err(|e| LauncherError::from_io(&e, "Checking the server"))?;
    let dir = work.join(format!("check-{}", uuid::Uuid::new_v4().simple()));
    let result = run_in(entries, start, java, heap_mib, &dir, cancel);
    let _ = std::fs::remove_dir_all(&dir);
    result
}

fn run_in(
    entries: &[Entry],
    start: &Start,
    (java, record, root): (
        &Path,
        crate::sandbox::Record,
        &crate::storage::paths::DataRoot,
    ),
    heap_mib: u32,
    dir: &Path,
    cancel: &CancelToken,
) -> LauncherResult<Outcome> {
    let kept: Vec<Entry> = entries
        .iter()
        .filter(|e| !LEFT_OUT.contains(&e.path.as_str()))
        .cloned()
        .collect();
    super::write_tree(&kept, dir)?;
    let (port, _) = host::pick_ports()?;
    let write = |name: &str, text: &str| {
        std::fs::write(dir.join(name), text)
            .map_err(|e| LauncherError::from_io(&e, "Checking the server"))
    };
    write("server.properties", &copy_properties(entries, port))?;
    write("eula.txt", &texts::eula(true))?;
    write("whitelist.json", "[]\n")?;
    write("ops.json", "[]\n")?;

    let command = sandboxed(
        command(java, start, heap_mib, dir, record, root),
        record,
        root,
        java,
        dir,
    )?;

    let signal: Signal = Arc::new((Mutex::new(Seen::default()), Condvar::new()));
    let sink_signal = Arc::clone(&signal);
    let sink: child::LineSink = Box::new(move |line: OutputLine| {
        let mut shared = seen(&sink_signal);
        shared.last_line = Some(Instant::now());
        if shared.lines.len() == KEPT_LINES {
            shared.lines.pop_front();
        }
        shared
            .lines
            .push_back(line.text.chars().take(400).collect());
        failure::note(&mut shared.problems, &line.text);
        match output::classify(&line.text) {
            Some(Event::Ready) => shared.done = true,
            Some(Event::BindFailed) => shared.bind_failed = true,
            Some(Event::EulaRequired) => shared.eula = true,
            _ => return,
        }
        drop(shared);
        sink_signal.1.notify_all();
    });
    let exit_signal = Arc::clone(&signal);
    let on_exit = move |_| {
        seen(&exit_signal).exited = true;
        exit_signal.1.notify_all();
    };
    let (spawned, spawned_at) = (Instant::now(), SystemTime::now());
    let (supervised, mut stdin) =
        child::spawn_with_stdin(command, sink, || {}, on_exit).map_err(|e| {
            crate::sandbox::start_failed();
            LauncherError::from_io(&e, "Starting the server check")
        })?;

    let ready = wait_ready(&signal, spawned, cancel);
    let answered = ready.is_ok() && answers(port, &signal);
    let _ = stdin.write_all(b"stop\n").and_then(|()| stdin.flush());
    drop(stdin);
    if !wait_exit(&signal, STOP_WAIT) {
        supervised.kill();
        wait_exit(&signal, Duration::from_secs(10));
    }
    if cancel.is_cancelled() {
        return Err(LauncherError::new(
            ErrorCode::OperationCancelled,
            "The server check was cancelled.",
        ));
    }
    if answered {
        return Ok(Outcome::Started {
            seconds: spawned.elapsed().as_secs(),
        });
    }
    let otherwise = ready.err().unwrap_or_else(|| {
        LauncherError::new(
            ErrorCode::GameExitedWithError,
            "The server started but isn’t responding.",
        )
    });
    let (mut problems, last_lines) = {
        let shared = seen(&signal);
        (
            shared.problems.clone(),
            shared.lines.iter().cloned().collect(),
        )
    };
    for problem in failure::crash_reports(dir, spawned_at) {
        if !problems.contains(&problem) {
            problems.push(problem);
        }
    }
    let files = mod_files(dir);
    let chief = failure::chief(&problems, &files);
    let by = chief.and_then(Problem::by);
    let file = by.and_then(|by| {
        files
            .iter()
            .find(|f| failure::file_is(f, &by.id))
            .map(|f| format!("mods/{f}"))
    });
    Ok(Outcome::Failed {
        error: chief.map_or(otherwise, failure::explain),
        file,
        mod_name: by.map(failure::Named::shown),
        last_lines,
    })
}

/// Waits for the `Done (` line, the server's exit or the end of its time.
fn wait_ready(signal: &Signal, spawned: Instant, cancel: &CancelToken) -> LauncherResult<()> {
    let mut shared = seen(signal);
    loop {
        if shared.done {
            return Ok(());
        }
        if shared.bind_failed {
            return Err(LauncherError::new(
                ErrorCode::AppBusy,
                "Another program is using the port for the check. Check again.",
            ));
        }
        if shared.eula || shared.exited {
            return Err(LauncherError::new(
                ErrorCode::GameExitedWithError,
                "The server stopped while it was starting.",
            ));
        }
        let now = Instant::now();
        let quiet_until = shared.last_line.unwrap_or(spawned).max(spawned) + SILENCE;
        if cancel.is_cancelled() || now >= quiet_until || now >= spawned + LIMIT {
            return Err(LauncherError::new(
                ErrorCode::OperationInterrupted,
                "The server took too long to start.",
            ));
        }
        let wait = (quiet_until.min(spawned + LIMIT) - now).min(Duration::from_secs(1));
        shared = signal
            .1
            .wait_timeout(shared, wait)
            .unwrap_or_else(PoisonError::into_inner)
            .0;
    }
}

/// Whether the ready server answers a status ping on loopback.
fn answers(port: u16, signal: &Signal) -> bool {
    let until = Instant::now() + PING_WINDOW;
    while Instant::now() < until && !seen(signal).exited {
        if ping::status(port, -1, PING_TIMEOUT).is_some() {
            return true;
        }
        std::thread::sleep(Duration::from_millis(250));
    }
    false
}

/// Waits for the server to exit; whether it did.
fn wait_exit(signal: &Signal, timeout: Duration) -> bool {
    let until = Instant::now() + timeout;
    let mut shared = seen(signal);
    while !shared.exited {
        let left = until.saturating_duration_since(Instant::now());
        if left.is_zero() {
            return false;
        }
        shared = signal
            .1
            .wait_timeout(shared, left)
            .unwrap_or_else(PoisonError::into_inner)
            .0;
    }
    true
}

/// Where checks run: beside the launcher's other work folders.
pub fn work_dir(root: &crate::storage::paths::DataRoot) -> PathBuf {
    root.path().join("worlds").join("server-checks")
}

#[cfg(all(test, target_os = "linux"))]
mod tests {
    use super::*;

    /// The check runs the pack's mods in the sandbox the source has on.
    #[test]
    fn the_check_runs_in_the_sources_sandbox() {
        let dir = tempfile::tempdir().unwrap();
        let root = crate::storage::paths::DataRoot::new(dir.path().join("root")).unwrap();
        let check = dir.path().join("check");
        std::fs::create_dir_all(&check).unwrap();
        let java = Path::new("/usr/bin/java");
        let start = |record| {
            sandboxed(
                command(
                    java,
                    &Start::Jar("server.jar".into()),
                    1024,
                    &check,
                    record,
                    &root,
                ),
                record,
                &root,
                java,
                &check,
            )
            .unwrap()
        };
        let asks = |command: &std::process::Command| {
            command
                .get_envs()
                .any(|(name, _)| name == crate::sandbox::links::DIR_VARIABLE)
        };
        let off = crate::sandbox::Record::default();
        assert!(!asks(&start(off)));
        let on = crate::sandbox::Record {
            on: true,
            offline: false,
        };
        if crate::sandbox::OFFERED && crate::sandbox::support() != crate::sandbox::Support::None {
            assert!(asks(&start(on)), "closed in");
        }
    }
}
