//! The launcher's own record of what went wrong (stage 1), kept in the
//! data folder's `logs` and never sent anywhere by itself.
//!
//! - `launcher.log`: the console's launcher entries, rotated at
//!   [`MAX_LOG_BYTES`] with [`MAX_LOG_FILES`] files.
//! - `launcher-crashes/*.json`: one [`Failure`] per panic, error in the window,
//!   or start after an exit that was not clean; the newest [`MAX_FAILURES`] stay.
//! - `session.json`: exists while the launcher runs, with its last sign of life
//!   ([`heartbeat`]) and a hang being recorded. Finding one at start means the last
//!   session did not close: the computer restarted after its last sign of life, it
//!   hung and was ended, or it was ended suddenly. The system's own record of that
//!   end is looked for and kept with it (`system`).
//! - Before the data folder is known, records go to a folder of the user's own
//!   ([`begin_early`]) and move to the data folder at [`begin`].
//!
//! Texts here are what the launcher itself wrote: console entries never hold a
//! token (console.rs), and the export and reports sanitize again on the way out.

use std::fs::{self, File, OpenOptions};
use std::io::{self, Read, Seek, SeekFrom, Write};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex, PoisonError, RwLock};
use std::time::Duration;

use chrono::{DateTime, Utc};
use serde::{Deserialize, Serialize};

mod system;

pub const LOG_FILE: &str = "launcher.log";
pub const MAX_LOG_BYTES: u64 = 2 * 1024 * 1024;
pub const MAX_LOG_FILES: usize = 5;
pub const FAILURES_DIR: &str = "launcher-crashes";
pub const MAX_FAILURES: usize = 30;
const SESSION_FILE: &str = "session.json";
/// Lines of `launcher.log` kept with a failure.
const TAIL_LINES: usize = 200;
/// Errors from the window recorded per session; a page in a loop stays bounded.
const MAX_FRONTEND_PER_SESSION: usize = 20;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum FailureKind {
    /// A Rust panic.
    Panic,
    /// An error in the window's code.
    Frontend,
    /// The last session ended without closing normally.
    UncleanExit,
    /// The launcher's main thread or its shown window stopped answering.
    Hang,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Failure {
    pub id: String,
    pub kind: FailureKind,
    pub at: DateTime<Utc>,
    pub version: String,
    pub os: String,
    pub arch: String,
    pub message: String,
    /// Source place of a panic, `file:line`, or what a hang held (`main:start`).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub place: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub thread: Option<String>,
    /// A panic's backtrace or a window error's stack.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub stack: Option<String>,
    /// The last lines of `launcher.log` when it happened.
    #[serde(default)]
    pub log_tail: Vec<String>,
    /// Set once the player sent it or chose not to (stage 2).
    #[serde(default)]
    pub reported: bool,
    /// Set once counted in the anonymous statistics (stage 3), or never to be: it
    /// happened while the statistics were off, or they were turned off before it
    /// counted.
    #[serde(default)]
    pub counted: bool,
    /// Why a session did not close (`restart`, `hang`, `ended`) or what hung
    /// (`main`, `window`).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub cause: Option<String>,
    /// The system's own record of the end: Windows' Application Error or Hang
    /// event, macOS' crash report; without paths.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub system: Option<String>,
    /// Neither offered to the player nor counted as a launcher crash (OS restart,
    /// normal Android background kill or APK update).
    #[serde(default)]
    pub quiet: bool,
    /// The Package run that built this launcher (stage 3): with `os` and `arch` it
    /// names the symbols and source maps kept for it.
    ///
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub build: Option<String>,
    /// A panic's stack as `module+0xoffset`, newest first (`self` is the
    /// launcher): the players' launcher has no symbols to name them.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub frames: Vec<String>,
}

impl Failure {
    pub fn new(kind: FailureKind, version: &str, message: impl Into<String>) -> Self {
        Self {
            id: uuid::Uuid::new_v4().to_string(),
            kind,
            at: Utc::now(),
            version: version.to_owned(),
            os: std::env::consts::OS.to_owned(),
            arch: std::env::consts::ARCH.to_owned(),
            message: message.into(),
            place: None,
            thread: None,
            stack: None,
            log_tail: Vec::new(),
            reported: false,
            // A failure while the statistics are off never counts, even once they
            // are back on.
            counted: STATS_OFF.load(Ordering::SeqCst),
            cause: None,
            system: None,
            quiet: false,
            build: build().map(str::to_owned),
            frames: Vec::new(),
        }
    }

    /// Groups failures of the same cause: the kind and the place or the cause,
    /// or the message's first line without numbers.
    pub fn signature(&self) -> String {
        let what = self
            .place
            .clone()
            .or_else(|| self.cause.clone())
            .unwrap_or_else(|| {
                self.message
                    .lines()
                    .next()
                    .unwrap_or_default()
                    .chars()
                    .filter(|c| !c.is_ascii_digit())
                    .take(120)
                    .collect()
            });
        format!("{}:{what}", crate::console::name(&self.kind))
    }
}

/// The launcher log file, rotated by size.
pub struct LogFile {
    dir: PathBuf,
    file: Option<File>,
    written: u64,
}

fn log_name(index: usize) -> String {
    if index == 0 {
        LOG_FILE.to_owned()
    } else {
        format!("launcher.{index}.log")
    }
}

impl LogFile {
    pub fn open(logs_dir: &Path) -> Self {
        let _ = fs::create_dir_all(logs_dir);
        let path = logs_dir.join(LOG_FILE);
        let written = fs::metadata(&path).map(|m| m.len()).unwrap_or(0);
        let file = OpenOptions::new()
            .create(true)
            .append(true)
            .open(&path)
            .ok();
        Self {
            dir: logs_dir.to_path_buf(),
            file,
            written,
        }
    }

    fn rotate(&mut self) {
        self.file = None;
        let _ = fs::remove_file(self.dir.join(log_name(MAX_LOG_FILES - 1)));
        for index in (0..MAX_LOG_FILES - 1).rev() {
            let _ = fs::rename(
                self.dir.join(log_name(index)),
                self.dir.join(log_name(index + 1)),
            );
        }
        self.file = OpenOptions::new()
            .create(true)
            .append(true)
            .open(self.dir.join(LOG_FILE))
            .ok();
        self.written = 0;
    }

    /// Appends one line; a failed write is dropped (the console still has it).
    pub fn write_line(&mut self, line: &str) {
        if self.written >= MAX_LOG_BYTES {
            self.rotate();
        }
        if let Some(file) = &mut self.file
            && writeln!(file, "{line}").is_ok()
        {
            self.written += line.len() as u64 + 1;
        }
    }
}

/// The last `lines` lines of a file, reading at most its last 256 KiB.
pub fn tail(path: &Path, lines: usize) -> Vec<String> {
    let Ok(mut file) = File::open(path) else {
        return Vec::new();
    };
    let length = file.metadata().map(|m| m.len()).unwrap_or(0);
    let _ = file.seek(SeekFrom::Start(length.saturating_sub(256 * 1024)));
    let mut bytes = Vec::new();
    let _ = file.read_to_end(&mut bytes);
    let text = String::from_utf8_lossy(&bytes);
    let all: Vec<&str> = text.lines().collect();
    all[all.len().saturating_sub(lines)..]
        .iter()
        .map(|l| (*l).to_owned())
        .collect()
}

/// Writes a failure record and keeps the newest [`MAX_FAILURES`].
pub fn record(logs_dir: &Path, failure: &Failure) -> io::Result<PathBuf> {
    let dir = logs_dir.join(FAILURES_DIR);
    fs::create_dir_all(&dir)?;
    let name = format!(
        "{}-{}-{}.json",
        failure.at.format("%Y%m%dT%H%M%S"),
        crate::console::name(&failure.kind),
        &failure.id[..8]
    );
    let path = dir.join(name);
    let json = serde_json::to_vec_pretty(failure).map_err(io::Error::other)?;
    crate::storage::atomic::write(&path, &json)?;
    let mut files: Vec<_> = fs::read_dir(&dir)?
        .flatten()
        .map(|e| e.path())
        .filter(|p| p.extension().is_some_and(|x| x == "json"))
        .collect();
    files.sort();
    for old in files.iter().take(files.len().saturating_sub(MAX_FAILURES)) {
        let _ = fs::remove_file(old);
    }
    Ok(path)
}

/// Failure records, newest first.
pub fn failures(logs_dir: &Path) -> Vec<Failure> {
    let Ok(entries) = fs::read_dir(logs_dir.join(FAILURES_DIR)) else {
        return Vec::new();
    };
    let mut list: Vec<Failure> = entries
        .flatten()
        .filter_map(|e| fs::read(e.path()).ok())
        .filter_map(|bytes| serde_json::from_slice(&bytes).ok())
        .collect();
    list.sort_by_key(|f| std::cmp::Reverse(f.at));
    list
}

/// Changes one failure record.
pub fn update(logs_dir: &Path, id: &str, change: impl FnOnce(&mut Failure)) -> io::Result<()> {
    for entry in fs::read_dir(logs_dir.join(FAILURES_DIR))?.flatten() {
        let Ok(bytes) = fs::read(entry.path()) else {
            continue;
        };
        if let Ok(mut failure) = serde_json::from_slice::<Failure>(&bytes)
            && failure.id == id
        {
            change(&mut failure);
            let json = serde_json::to_vec_pretty(&failure).map_err(io::Error::other)?;
            return crate::storage::atomic::write(&entry.path(), &json);
        }
    }
    Err(io::ErrorKind::NotFound.into())
}

/// Whether the statistics are off, for failures recorded from now on.
static STATS_OFF: AtomicBool = AtomicBool::new(false);

/// The player's statistics setting, at start and whenever it changes.
pub fn set_stats(on: bool) {
    STATS_OFF.store(!on, Ordering::SeqCst);
}

/// The statistics were turned off: no failure recorded so far counts later.
pub fn settle_uncounted(logs_dir: &Path) {
    for failure in failures(logs_dir).into_iter().filter(|f| !f.counted) {
        let _ = update(logs_dir, &failure.id, |f| f.counted = true);
    }
}

/// The player answered the offer to send a failure: it and every failure before it are
/// not offered again. One answer is enough, or the next old failure comes up at once in
/// the same words and looks as if nothing was sent.
pub fn mark_reported(logs_dir: &Path, id: &str) -> io::Result<()> {
    let list = failures(logs_dir);
    let answered = list
        .iter()
        .find(|f| f.id == id)
        .ok_or(io::ErrorKind::NotFound)?
        .at;
    for failure in list.iter().filter(|f| !f.reported && f.at <= answered) {
        update(logs_dir, &failure.id, |f| f.reported = true)?;
    }
    Ok(())
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Session {
    pid: u32,
    started_at: DateTime<Utc>,
    version: String,
    /// The last sign of life ([`heartbeat`]).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    alive_at: Option<DateTime<Utc>>,
    /// A hang being recorded: its record's ID, until the launcher answers again.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    hang: Option<String>,
    /// The version an update is installing ([`updating_to`]): its installer ends this
    /// launcher, which is no failure once that version starts.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    updating_to: Option<String>,
}

/// Where failures go; the panic hook reads it.
struct Journal {
    logs_dir: PathBuf,
    version: String,
    /// This run's marker in the data folder; none in the early journal.
    session: Option<Mutex<Session>>,
    /// Messages recorded this session, with their record's ID.
    frontend: Mutex<Vec<(String, String)>>,
    /// The session closed cleanly ([`end`]): nothing writes its marker again, or the
    /// next start would count a clean close as a failure.
    ended: AtomicBool,
}

impl Journal {
    /// Writes this run's marker, unless the session already closed.
    fn keep(&self, session: &Session) {
        if !self.ended.load(Ordering::SeqCst) {
            write_session(&self.logs_dir, session);
        }
    }
}

static JOURNAL: RwLock<Option<Arc<Journal>>> = RwLock::new(None);
/// The launcher's language and name, for the message box of a panic.
static ALERT: Mutex<(String, String)> = Mutex::new((String::new(), String::new()));

fn journal() -> Option<Arc<Journal>> {
    JOURNAL
        .read()
        .unwrap_or_else(PoisonError::into_inner)
        .clone()
}

fn set_journal(journal: Journal) {
    *JOURNAL.write().unwrap_or_else(PoisonError::into_inner) = Some(Arc::new(journal));
}

fn lock<T>(mutex: &Mutex<T>) -> std::sync::MutexGuard<'_, T> {
    mutex.lock().unwrap_or_else(PoisonError::into_inner)
}

#[cfg(not(target_os = "android"))]
fn env_dir(name: &str) -> Option<PathBuf> {
    std::env::var_os(name)
        .map(PathBuf::from)
        .filter(|p| p.is_absolute())
}

/// A folder in the launcher's own (`location::OWN_FOLDER`) for records made
/// before the data folder is known.
#[cfg(windows)]
fn early_dir() -> Option<PathBuf> {
    env_dir("LOCALAPPDATA").map(|d| d.join(crate::location::OWN_FOLDER).join("early-logs"))
}

#[cfg(target_os = "macos")]
fn early_dir() -> Option<PathBuf> {
    env_dir("HOME").map(|d| {
        d.join("Library/Application Support")
            .join(crate::location::OWN_FOLDER)
            .join("early-logs")
    })
}

#[cfg(all(unix, not(target_os = "macos"), not(target_os = "android")))]
fn early_dir() -> Option<PathBuf> {
    env_dir("XDG_DATA_HOME")
        .or_else(|| env_dir("HOME").map(|h| h.join(".local").join("share")))
        .map(|d| d.join(crate::location::OWN_FOLDER).join("early-logs"))
}

/// A phone's app keeps its files in its own folder, known from the start.
#[cfg(any(target_os = "android", not(any(unix, windows))))]
fn early_dir() -> Option<PathBuf> {
    None
}

/// Lets the panic hook write before the data folder is known: a panic in
/// the launcher's start is kept and moves to the data folder at [`begin`].
pub fn begin_early(version: &str) {
    let Some(dir) = early_dir() else {
        return;
    };
    if journal().is_some() {
        return;
    }
    set_journal(Journal {
        logs_dir: dir,
        version: version.to_owned(),
        session: None,
        frontend: Mutex::new(Vec::new()),
        ended: AtomicBool::new(false),
    });
}

/// The language and the name the message box of a panic uses.
pub fn set_alert(language: &str, product: &str) {
    *lock(&ALERT) = (language.to_owned(), product.to_owned());
}

/// The launcher's current UI language tag, defaulting to `"en"`.
#[cfg(target_os = "android")]
pub fn current_language() -> String {
    let language = lock(&ALERT).0.clone();
    if language.is_empty() {
        "en".to_owned()
    } else {
        language
    }
}

/// Starts the session in `logs_dir`: records an unclean end of the last one,
/// marks this one as running and lets the panic hook write there.
pub fn begin(logs_dir: &Path, version: &str) -> Option<Failure> {
    let (mut unclean, session, last) = begin_session(logs_dir, version);
    if let Some(early) = early_dir() {
        adopt(&early, logs_dir);
    }
    set_journal(Journal {
        logs_dir: logs_dir.to_path_buf(),
        version: version.to_owned(),
        session: Some(Mutex::new(session)),
        frontend: Mutex::new(Vec::new()),
        ended: AtomicBool::new(false),
    });
    // The system's own record of that end. On Android, querying ApplicationExitInfo is
    // a fast local Binder call and apps routinely exit in the background without a close
    // event, so resolve it synchronously here and surface a banner only when Android
    // explicitly reports a crash, ANR or a resource kill in sight. A phone's hang that
    // never ended is asked about too: an ANR's trace names what held the main thread.
    // On desktop (Windows wevtutil /
    // macOS .ips), keep the lookup off the startup path.
    if let (Some(failure), Some(last)) = (&mut unclean, last)
        && (failure.kind == FailureKind::UncleanExit || cfg!(target_os = "android"))
    {
        #[cfg(target_os = "android")]
        if let Some(found) = system::record_of(last.pid, last.started_at) {
            take_system_record(failure, found.clone());
            let _ = update(logs_dir, &failure.id, |f| take_system_record(f, found));
        }
        // Also when the computer restarted since: the launcher may have crashed before.
        #[cfg(not(target_os = "android"))]
        {
            let logs = logs_dir.to_path_buf();
            let id = failure.id.clone();
            let _ = std::thread::Builder::new()
                .name("journal-system-record".into())
                .spawn(move || {
                    if let Some(found) = system::record_of(last.pid, last.started_at) {
                        let _ = update(&logs, &id, |f| take_system_record(f, found));
                    }
                });
        }
    }
    unclean
}

/// Puts the system's own record of an unclean end into its failure. With one, a restart
/// of the computer came after that end and did not cause it: it is offered and counted.
fn take_system_record(failure: &mut Failure, found: system::Record) {
    // A hang keeps where it was seen, and stays the launcher's own however the player or
    // the phone ended it, unless the phone was out of memory: then nothing ran in time.
    if failure.kind == FailureKind::Hang {
        failure.quiet = found.cause.as_deref() == Some("low_memory");
        failure.system = Some(found.text);
        return;
    }
    let restart = failure.cause.as_deref() == Some("restart");
    failure.system = Some(found.text);
    if found.cause.is_some() {
        failure.cause = found.cause;
    } else if restart {
        failure.cause = Some("ended".to_owned());
    }
    failure.quiet = found.quiet;
    // As a quiet end it may already be settled without counting.
    if restart && !failure.quiet {
        failure.counted = STATS_OFF.load(Ordering::SeqCst);
    }
}

/// Records made before the data folder was known move into it.
fn adopt(early: &Path, logs_dir: &Path) {
    let Ok(entries) = fs::read_dir(early.join(FAILURES_DIR)) else {
        return;
    };
    for path in entries.flatten().map(|e| e.path()) {
        let failure = fs::read(&path)
            .ok()
            .and_then(|bytes| serde_json::from_slice::<Failure>(&bytes).ok());
        if failure.is_none_or(|f| record(logs_dir, &f).is_ok()) {
            let _ = fs::remove_file(&path);
        }
    }
}

/// The time the computer started, when the system tells it.
fn boot_time() -> Option<DateTime<Utc>> {
    let seconds = sysinfo::System::boot_time();
    if seconds == 0 {
        return None;
    }
    DateTime::from_timestamp(i64::try_from(seconds).ok()?, 0)
}

type Begun = (Option<Failure>, Session, Option<Session>);

fn begin_session(logs_dir: &Path, version: &str) -> Begun {
    let marker = logs_dir.join(SESSION_FILE);
    let previous: Option<Session> = fs::read(&marker)
        .ok()
        .and_then(|bytes| serde_json::from_slice(&bytes).ok());
    // An update's installer ended the last launcher: no failure once its version runs.
    let unclean = previous
        .as_ref()
        .filter(|last| last.updating_to.as_deref() != Some(version))
        .map(|last| unclean_record(logs_dir, last, boot_time()));
    let session = Session {
        pid: std::process::id(),
        started_at: Utc::now(),
        version: version.to_owned(),
        alive_at: None,
        hang: None,
        updating_to: None,
    };
    let _ = fs::create_dir_all(logs_dir);
    write_session(logs_dir, &session);
    (unclean, session, previous)
}

/// Why the last session did not close, as a record.
fn unclean_record(logs_dir: &Path, last: &Session, booted: Option<DateTime<Utc>>) -> Failure {
    // A hang already recorded ends here: the launcher never answered again.
    if let Some(id) = &last.hang {
        let mut ended = None;
        let _ = update(logs_dir, id, |f| {
            f.message
                .push_str(" It did not answer again, and the launcher was ended.");
            ended = Some(f.clone());
        });
        if let Some(failure) = ended {
            return failure;
        }
    }
    let alive = last.alive_at.unwrap_or(last.started_at);
    let restarted = booted.is_some_and(|boot| boot > alive);
    let (cause, how) = if restarted {
        (
            "restart",
            "the computer restarted or lost power while it ran",
        )
    } else {
        (
            "ended",
            "it was ended suddenly, by the system, another program or an error outside its own code",
        )
    };
    let mut failure = Failure::new(
        FailureKind::UncleanExit,
        &last.version,
        format!(
            "The launcher started at {} did not close normally: {how}. Its last sign of life was at {}.",
            last.started_at.format("%Y-%m-%d %H:%M:%S UTC"),
            alive.format("%Y-%m-%d %H:%M:%S UTC"),
        ),
    );
    failure.cause = Some(cause.to_owned());
    // On Android there is no window close button, so OS kills in the background or during
    // APK updates are normal; stay quiet unless LauncherExit reports a real crash or ANR.
    failure.quiet = restarted || cfg!(target_os = "android");
    failure.log_tail = tail(&logs_dir.join(LOG_FILE), TAIL_LINES);
    let _ = record(logs_dir, &failure);
    failure
}

fn write_session(logs_dir: &Path, session: &Session) {
    if let Ok(json) = serde_json::to_vec(session) {
        let _ = crate::storage::atomic::write(&logs_dir.join(SESSION_FILE), &json);
    }
}

/// A clean exit: the next start finds no marker.
pub fn end(logs_dir: &Path) {
    // Held while the marker goes, so a heartbeat or an update's note in between cannot
    // write it back (an update installed at close comes after this).
    let journal = journal().filter(|j| j.logs_dir == logs_dir);
    let _held = journal.as_ref().and_then(|j| j.session.as_ref().map(lock));
    if let Some(journal) = &journal {
        journal.ended.store(true, Ordering::SeqCst);
    }
    let _ = fs::remove_file(logs_dir.join(SESSION_FILE));
}

/// An update to `version` is about to install. Its installer ends this launcher without
/// a clean exit (on Windows at once), so the next start does not count that end as a
/// failure when it runs `version`; when the update did not go in, it still does.
pub fn updating_to(version: &str) {
    let Some(journal) = journal() else {
        return;
    };
    let Some(session) = &journal.session else {
        return;
    };
    let mut session = lock(session);
    session.updating_to = Some(version.to_owned());
    journal.keep(&session);
}

/// Notes a sign of life, so the next start tells a restart of the computer from
/// a launcher that was ended (`watchdog`).
pub fn heartbeat() {
    let Some(journal) = journal() else {
        return;
    };
    let Some(session) = &journal.session else {
        return;
    };
    let mut session = lock(session);
    session.alive_at = Some(Utc::now());
    journal.keep(&session);
}

/// The launcher stopped answering: `what` is `main` (its main thread) or `window`
/// (its shown window). `place` groups it (`main:command:<name>`, `main:start`,
/// …, see `watchdog`) and `doing` ends the record's sentence with what the main
/// thread ran. Gives the record's ID for [`hang_ended`].
pub fn hang_began(what: &str, after: Duration, place: &str, doing: &str) -> Option<String> {
    let journal = journal()?;
    let seconds = after.as_secs();
    let message = if what == "main" {
        format!("The launcher's main thread did not answer for {seconds} s{doing}.")
    } else {
        format!("The launcher's window did not answer for {seconds} s while it was shown.")
    };
    let mut failure = Failure::new(FailureKind::Hang, &journal.version, message);
    failure.cause = Some(what.to_owned());
    failure.place = Some(place.to_owned());
    failure.log_tail = tail(&journal.logs_dir.join(LOG_FILE), TAIL_LINES);
    record(&journal.logs_dir, &failure).ok()?;
    if let Some(session) = &journal.session {
        let mut session = lock(session);
        session.hang = Some(failure.id.clone());
        journal.keep(&session);
    }
    Some(failure.id)
}

/// A hang is over after `lasted`; `how` says what ended it, if anything did.
pub fn hang_ended(id: &str, lasted: Duration, how: &str) {
    let Some(journal) = journal() else {
        return;
    };
    let _ = update(&journal.logs_dir, id, |f| {
        f.message.push_str(&format!(
            " It answered again after {} s{how}.",
            lasted.as_secs()
        ));
    });
    if let Some(session) = &journal.session {
        let mut session = lock(session);
        if session.hang.as_deref() == Some(id) {
            session.hang = None;
            journal.keep(&session);
        }
    }
}

/// What the message box of a panic says, in the launcher's language.
fn alert_text(language: &str, message: &str) -> String {
    let message: String = message.chars().take(300).collect();
    let lead = crate::i18n::t(language, "journal.fatalAlert");
    format!("{lead}\n\n{message}")
}

/// The Package run that built this launcher, from `LAUNCHER_BUILD` at build
/// time; none in a build of one's own.
pub fn build() -> Option<&'static str> {
    option_env!("LAUNCHER_BUILD")
        .filter(|b| (1..=20).contains(&b.len()) && b.bytes().all(|c| c.is_ascii_digit()))
}

/// Strips machine- and CI-specific prefixes from a Rust panic `Location::file()` and
/// normalizes Windows backslashes so telemetry signatures keep `crate/src/file.rs:line`
/// without leaking host paths or triggering path redaction (`panic:other`).
fn normalize_panic_file(file: &str) -> String {
    let norm = file.replace('\\', "/");
    // Cargo registry crate: `.../.cargo/registry/src/<index-hash>/<crate-ver>/src/...`
    if let Some((_, after)) = norm.split_once("/registry/src/")
        && let Some((_, crate_rel)) = after.split_once('/')
        && !crate_rel.is_empty()
    {
        return crate_rel.to_owned();
    }
    // Rust standard library: `/rustc/<hash>/library/...`
    if let Some((_, after)) = norm.split_once("/rustc/")
        && let Some((_, std_rel)) = after.split_once('/')
        && !std_rel.is_empty()
    {
        return std_rel.to_owned();
    }
    // Workspace-local paths when built with absolute paths.
    for marker in ["/src-tauri/", "/crates/"] {
        if let Some((_, after)) = norm.split_once(marker)
            && !after.is_empty()
        {
            return if marker == "/crates/" {
                format!("crates/{after}")
            } else {
                after.to_owned()
            };
        }
    }
    // Any remaining absolute or home-relative path: keep only the last 3 segments.
    if norm.starts_with(['/', '~']) || norm.contains(":/") {
        let parts: Vec<&str> = norm
            .split('/')
            .filter(|s| !s.is_empty() && !s.ends_with(':'))
            .collect();
        let start = parts.len().saturating_sub(3);
        return parts[start..].join("/");
    }
    norm
}

/// Whether a panic is tao's answer to Windows closing the launcher in the middle of an
/// event. Windows sends `WM_ENDSESSION` at a shutdown, and tao (0.38) passes it to the
/// event handler without checking that the handler already runs, as it does while WebView2
/// makes a window. Nothing of ours failed and the process is to end anyway, so the hook
/// ends it quietly: no message box in the way of the shutdown, no report at the next start.
#[cfg(any(windows, test))]
fn closed_while_busy(place: Option<&str>, message: &str) -> bool {
    place.is_some_and(|p| {
        p.starts_with("tao-") && p.contains("/platform_impl/windows/event_loop/runner.rs:")
    }) && message.starts_with("either event handler is re-entrant")
}

/// Records panics, then lets the default hook print them. Installed before
/// anything else runs; it writes only once [`begin`] knows the folder.
pub fn install_panic_hook() {
    let default = std::panic::take_hook();
    std::panic::set_hook(Box::new(move |info| {
        let message = info
            .payload()
            .downcast_ref::<&str>()
            .map(|s| (*s).to_owned())
            .or_else(|| info.payload().downcast_ref::<String>().cloned())
            .unwrap_or_else(|| "a panic without a message".to_owned());
        let place = info
            .location()
            .map(|l| format!("{}:{}", normalize_panic_file(l.file()), l.line()));
        #[cfg(windows)]
        if close_button::session_ending() && closed_while_busy(place.as_deref(), &message) {
            let logs_dir = JOURNAL
                .try_read()
                .ok()
                .and_then(|j| j.as_ref().map(|j| j.logs_dir.clone()));
            if let Some(logs_dir) = logs_dir {
                end(&logs_dir);
            }
            std::process::exit(0);
        }
        // Never waits: a panic while the journal changes hands is not recorded.
        let journal = JOURNAL.try_read().ok().and_then(|j| j.clone());
        if let Some(journal) = journal {
            let mut failure = Failure::new(FailureKind::Panic, &journal.version, message.clone());
            failure.place = place;
            failure.thread = std::thread::current().name().map(str::to_owned);
            failure.stack = Some(std::backtrace::Backtrace::force_capture().to_string());
            failure.frames = stack_frames::capture();
            failure.log_tail = tail(&journal.logs_dir.join(LOG_FILE), TAIL_LINES);
            let _ = record(&journal.logs_dir, &failure);
        }
        default(info);
        // A release build ends here (`panic = "abort"`): say so instead of vanishing.
        if !cfg!(debug_assertions) {
            let (language, product) = ALERT.try_lock().map(|a| a.clone()).unwrap_or_default();
            let title = if product.is_empty() {
                "Fenek Launcher"
            } else {
                &product
            };
            fatal_alert::show(title, &alert_text(&language, &message));
        }
    }));
}

/// An error in the window; gives its record's ID, so the window can offer to
/// send it. A repeat of one message gives the first record's ID, and past
/// [`MAX_FRONTEND_PER_SESSION`] messages per session nothing more is recorded.
pub fn frontend_error(message: &str, stack: Option<&str>) -> Option<String> {
    let journal = journal()?;
    let message: String = message.chars().take(2000).collect();
    let mut seen = journal
        .frontend
        .lock()
        .unwrap_or_else(PoisonError::into_inner);
    if let Some((_, id)) = seen.iter().find(|(m, _)| *m == message) {
        return Some(id.clone());
    }
    if seen.len() >= MAX_FRONTEND_PER_SESSION {
        return None;
    }
    let mut failure = Failure::new(FailureKind::Frontend, &journal.version, message.clone());
    failure.stack = stack.map(|s| s.chars().take(8000).collect());
    failure.log_tail = tail(&journal.logs_dir.join(LOG_FILE), TAIL_LINES);
    record(&journal.logs_dir, &failure).ok()?;
    seen.push((message, failure.id.clone()));
    Some(failure.id)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn turning_the_statistics_off_settles_every_failure_waiting_to_count() {
        let dir = tempfile::tempdir().unwrap();
        let mut a = Failure::new(FailureKind::Hang, "1.0.0", "one");
        a.counted = false;
        let mut b = Failure::new(FailureKind::UncleanExit, "1.0.0", "two");
        b.counted = false;
        record(dir.path(), &a).unwrap();
        record(dir.path(), &b).unwrap();
        settle_uncounted(dir.path());
        let all = failures(dir.path());
        assert_eq!(all.len(), 2);
        assert!(all.iter().all(|f| f.counted));
    }

    #[test]
    fn the_log_rotates_and_keeps_five_files() {
        let dir = tempfile::tempdir().unwrap();
        let mut log = LogFile::open(dir.path());
        let line = "x".repeat(1024);
        for _ in 0..(MAX_LOG_BYTES / 1025 + 1) * 7 {
            log.write_line(&line);
        }
        let names: Vec<String> = fs::read_dir(dir.path())
            .unwrap()
            .flatten()
            .map(|e| e.file_name().to_string_lossy().into_owned())
            .collect();
        assert_eq!(names.len(), MAX_LOG_FILES, "{names:?}");
        assert!(fs::metadata(dir.path().join(LOG_FILE)).unwrap().len() <= MAX_LOG_BYTES + 1025);
        assert_eq!(
            tail(&dir.path().join(LOG_FILE), 3),
            vec![line.clone(), line.clone(), line]
        );
    }

    #[test]
    fn a_session_left_open_is_found_at_the_next_start() {
        let dir = tempfile::tempdir().unwrap();
        let mut log = LogFile::open(dir.path());
        log.write_line("last words");
        assert_eq!(begin_session(dir.path(), "0.1.0").0, None);
        // Killed: no end().
        let (unclean, _, last) = begin_session(dir.path(), "0.1.1");
        let unclean = unclean.expect("unclean exit");
        assert_eq!(unclean.kind, FailureKind::UncleanExit);
        assert_eq!(unclean.version, "0.1.0", "the version that did not close");
        assert_eq!(unclean.log_tail, vec!["last words"]);
        assert_eq!(last.map(|s| s.pid), Some(std::process::id()));
        assert_eq!(failures(dir.path()).len(), 1);
        end(dir.path());
        assert_eq!(begin_session(dir.path(), "0.1.1").0, None);
    }

    #[test]
    fn an_update_that_went_in_is_no_failure_and_one_that_did_not_is() {
        let dir = tempfile::tempdir().unwrap();
        let (_, mut first, _) = begin_session(dir.path(), "0.1.0");
        first.updating_to = Some("0.1.1".to_owned());
        write_session(dir.path(), &first);
        // The installer ended it and the new version starts.
        assert_eq!(begin_session(dir.path(), "0.1.1").0, None);
        assert!(failures(dir.path()).is_empty());
        // The next one did not go in: the old version starts again.
        let mut second = session(Utc::now(), None);
        second.updating_to = Some("0.1.2".to_owned());
        write_session(dir.path(), &second);
        assert!(begin_session(dir.path(), "0.1.1").0.is_some());
    }

    /// Tests that set the one journal take turns.
    static ONE_JOURNAL: Mutex<()> = Mutex::new(());

    fn session(started: DateTime<Utc>, alive: Option<DateTime<Utc>>) -> Session {
        Session {
            pid: 1,
            started_at: started,
            version: "0.1.0".to_owned(),
            alive_at: alive,
            hang: None,
            updating_to: None,
        }
    }

    #[test]
    fn a_restart_after_the_last_sign_of_life_is_told_from_a_sudden_end() {
        let dir = tempfile::tempdir().unwrap();
        let started = Utc::now() - chrono::Duration::hours(2);
        let alive = started + chrono::Duration::minutes(90);
        let booted = alive + chrono::Duration::minutes(5);
        let restart = unclean_record(dir.path(), &session(started, Some(alive)), Some(booted));
        assert_eq!(restart.cause.as_deref(), Some("restart"));
        assert!(restart.quiet, "nothing for the player to tell");
        assert_eq!(restart.signature(), "unclean_exit:restart");
        // The system wrote down a crash before that restart: the launcher's own.
        let mut crashed = restart;
        crashed.counted = true;
        take_system_record(
            &mut crashed,
            system::Record {
                text: "Application Error".to_owned(),
                cause: None,
                quiet: false,
            },
        );
        assert_eq!(crashed.signature(), "unclean_exit:ended");
        assert!(!crashed.quiet && !crashed.counted);
        // The computer ran on since before the launcher's last sign of life.
        let earlier = started - chrono::Duration::days(1);
        let ended = unclean_record(dir.path(), &session(started, Some(alive)), Some(earlier));
        assert_eq!(ended.cause.as_deref(), Some("ended"));
        assert!(!ended.quiet);
        assert!(
            ended
                .message
                .contains(&alive.format("%H:%M:%S").to_string())
        );
        // Without a sign of life, its start counts; without a boot time, it ended.
        let unknown = unclean_record(dir.path(), &session(started, None), None);
        assert_eq!(unknown.cause.as_deref(), Some("ended"));
    }

    #[test]
    fn a_clean_close_stays_clean_when_an_update_then_fails_to_install() {
        let _turn = lock(&ONE_JOURNAL);
        let dir = tempfile::tempdir().unwrap();
        let (_, first, _) = begin_session(dir.path(), "0.1.0");
        set_journal(Journal {
            logs_dir: dir.path().to_path_buf(),
            version: "0.1.0".to_owned(),
            session: Some(Mutex::new(first)),
            frontend: Mutex::new(Vec::new()),
            ended: AtomicBool::new(false),
        });
        // Closed, then the update installed at close and its watch come after.
        end(dir.path());
        updating_to("0.1.1");
        heartbeat();
        assert!(!dir.path().join(SESSION_FILE).exists());
        // The update did not go in: the old version starts again, with nothing to tell.
        assert_eq!(begin_session(dir.path(), "0.1.0").0, None);
    }

    #[test]
    fn a_phones_record_of_a_hang_adds_its_words_and_keeps_its_place() {
        let mut hang = Failure::new(FailureKind::Hang, "1.2.9", "silent".to_owned());
        hang.place = Some("main".to_owned());
        for (cause, quiet) in [("anr", false), ("user", false), ("low_memory", true)] {
            let found = system::Record {
                text: format!("Android exit: {cause}"),
                cause: Some(cause.to_owned()),
                quiet: true,
            };
            take_system_record(&mut hang, found);
            assert_eq!(hang.quiet, quiet, "{cause}");
            assert_eq!(hang.signature(), "hang:main");
            assert!(
                hang.system
                    .as_deref()
                    .is_some_and(|text| text.contains(cause))
            );
        }
    }

    #[test]
    fn a_hang_is_recorded_ended_or_found_at_the_next_start() {
        let _turn = lock(&ONE_JOURNAL);
        let dir = tempfile::tempdir().unwrap();
        let (_, first, _) = begin_session(dir.path(), "0.1.0");
        set_journal(Journal {
            logs_dir: dir.path().to_path_buf(),
            version: "0.1.0".to_owned(),
            session: Some(Mutex::new(first)),
            frontend: Mutex::new(Vec::new()),
            ended: AtomicBool::new(false),
        });
        heartbeat();
        let id = hang_began(
            "main",
            Duration::from_secs(21),
            "main:command:list_instances",
            ", while it ran the command list_instances (for 21 s)",
        )
        .expect("recorded");
        let hang = failures(dir.path())
            .into_iter()
            .find(|f| f.id == id)
            .unwrap();
        assert_eq!(hang.kind, FailureKind::Hang);
        assert_eq!(hang.signature(), "hang:main:command:list_instances");
        assert!(
            hang.message
                .starts_with("The launcher's main thread did not answer for 21 s, while it ran the command list_instances (for 21 s)."),
            "{}",
            hang.message
        );
        hang_ended(&id, Duration::from_secs(34), "");
        let hang = failures(dir.path())
            .into_iter()
            .find(|f| f.id == id)
            .unwrap();
        assert!(
            hang.message.ends_with("It answered again after 34 s."),
            "{}",
            hang.message
        );
        // Hung again, and never answered: the next start finishes that record.
        let id = hang_began("window", Duration::from_secs(50), "window", "").expect("recorded");
        let (unclean, _, _) = begin_session(dir.path(), "0.1.1");
        let unclean = unclean.expect("unclean exit");
        assert_eq!(unclean.id, id, "the same record, not a second one");
        assert!(unclean.message.contains("the launcher was ended"));
        assert_eq!(failures(dir.path()).len(), 2);
    }

    #[test]
    fn records_made_before_the_data_folder_move_into_it() {
        let early = tempfile::tempdir().unwrap();
        let logs = tempfile::tempdir().unwrap();
        record(
            early.path(),
            &Failure::new(FailureKind::Panic, "0.1.0", "at start"),
        )
        .unwrap();
        fs::write(early.path().join(FAILURES_DIR).join("junk.json"), "{").unwrap();
        adopt(early.path(), logs.path());
        assert_eq!(failures(logs.path())[0].message, "at start");
        assert_eq!(
            fs::read_dir(early.path().join(FAILURES_DIR))
                .unwrap()
                .count(),
            0
        );
    }

    #[test]
    fn only_taos_panic_at_a_shutdown_ends_quietly() {
        let message = "either event handler is re-entrant (likely), or no event handler is registered (very unlikely)";
        let place = normalize_panic_file(
            r"C:\Users\x\.cargo\registry\src\index.crates.io-1949cf8c6b5b557f\tao-0.38.0\src\platform_impl\windows\event_loop\runner.rs",
        ) + ":246";
        assert!(closed_while_busy(Some(&place), message), "{place}");
        assert!(!closed_while_busy(Some(&place), "another message"));
        assert!(!closed_while_busy(Some("src/lib.rs:246"), message));
        assert!(!closed_while_busy(None, message));
    }

    #[test]
    fn the_message_box_speaks_the_launchers_language() {
        assert!(alert_text("ru-RU", "boom").starts_with("Лаунчер остановился"));
        assert!(alert_text("ar", "boom").starts_with("توقف المشغّل"));
        assert!(alert_text("", "boom").ends_with("\n\nboom"));
        assert_eq!(alert_text("en", &"x".repeat(900)).matches('x').count(), 300);
    }

    #[test]
    fn a_window_error_gives_its_record_and_a_repeat_the_same_one() {
        let _turn = lock(&ONE_JOURNAL);
        let dir = tempfile::tempdir().unwrap();
        set_journal(Journal {
            logs_dir: dir.path().to_path_buf(),
            version: "0.1.0".to_owned(),
            session: None,
            frontend: Mutex::new(Vec::new()),
            ended: AtomicBool::new(false),
        });
        let logs = dir.path();
        let first = frontend_error("TypeError: x is undefined", Some("at a (index.js:1:2)"))
            .expect("recorded");
        let again = frontend_error("TypeError: x is undefined", None).expect("same record");
        assert_eq!(first, again);
        let other = frontend_error("RangeError: too deep", None).expect("recorded");
        assert_ne!(first, other);
        let kept = failures(logs);
        assert!(
            kept.iter()
                .any(|f| f.id == first && f.kind == FailureKind::Frontend)
        );
    }

    #[test]
    fn records_are_bounded_listed_and_marked_sent() {
        let dir = tempfile::tempdir().unwrap();
        for i in 0..MAX_FAILURES + 3 {
            let mut f = Failure::new(FailureKind::Frontend, "0.1.0", format!("error {i}"));
            f.at = Utc::now() + chrono::Duration::seconds(i as i64);
            record(dir.path(), &f).unwrap();
        }
        let list = failures(dir.path());
        assert_eq!(list.len(), MAX_FAILURES);
        assert_eq!(list[0].message, format!("error {}", MAX_FAILURES + 2));
        // An answer about one failure settles the older ones too, never a newer one.
        mark_reported(dir.path(), &list[1].id).unwrap();
        let marked: Vec<bool> = failures(dir.path()).iter().map(|f| f.reported).collect();
        assert!(!marked[0]);
        assert!(marked[1..].iter().all(|m| *m));
        assert!(mark_reported(dir.path(), "none").is_err());
        assert_eq!(list[0].signature(), "frontend:error ");
    }

    #[test]
    fn panic_locations_drop_host_prefixes_and_survive_signature_check() {
        let cases = [
            (
                "/home/runner/.cargo/registry/src/index.crates.io-1949cf8c6b5b557f/tauri-2.5.1/src/webview/mod.rs",
                "tauri-2.5.1/src/webview/mod.rs",
            ),
            (
                "/rustc/1159e78c4747b02ef996e55082b704c09b970588/library/core/src/slice/mod.rs",
                "library/core/src/slice/mod.rs",
            ),
            (
                "/home/runner/_work/launcher/launcher/src-tauri/src/launch/phone.rs",
                "src/launch/phone.rs",
            ),
            (
                r"C:\Users\runner\work\launcher\crates\stack-frames\src\lib.rs",
                "crates/stack-frames/src/lib.rs",
            ),
            (r"src\state\mod.rs", "src/state/mod.rs"),
            (
                "/Users/alice/dev/unknown-crate/src/foo.rs",
                "unknown-crate/src/foo.rs",
            ),
        ];
        for (raw, want) in cases {
            let place = normalize_panic_file(raw);
            assert_eq!(place, want, "raw={raw}");
            let sig = format!("panic:{place}:42");
            assert_eq!(
                crate::stats::usage::crash_signature(&sig),
                sig,
                "signature must survive telemetry redaction: {sig}"
            );
        }
    }
}
