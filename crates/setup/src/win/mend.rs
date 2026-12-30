//! Mending a launcher that does not start, instead of removing it: the look at
//! it before the uninstaller's question, and the work once the player says yes. Each runs
//! on its own thread, and the window reads them on its timer.
//!
//! A broken or missing `launcher.exe` is put back from the update service: the version
//! its own channel has, checked with the key its updates are signed with
//! ([`crate::repair`]), put in place as an update of a moved copy is ([`crate::moved`]).
//! Games, mods and worlds are not touched.

use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex, MutexGuard, PoisonError};
use std::thread::JoinHandle;
use std::time::{Duration, Instant};

use data_place::room::{self, Needs};
use windows::Win32::System::Com::{COINIT_APARTMENTTHREADED, CoInitializeEx};

use super::http::WinHttp;
use super::{shell, trust, updating, work};
use crate::args::Mend;
use crate::health::{self, Program, Trouble};
use crate::help::{HELP_ARG, Look, Topic};
use crate::plan::LAUNCHER_EXE;
use crate::ui::layout::{Code, Failure, MendPhase, Phase, Stuck};
use crate::uninstall::Target;
use crate::webview::{self, NetError};
use crate::{engine, log, moved, repair, sys, uninstall};

fn lock<T>(m: &Mutex<T>) -> MutexGuard<'_, T> {
    m.lock().unwrap_or_else(PoisonError::into_inner)
}

/// What keeps the launcher in `program` from starting, if anything does.
fn check(program: &str) -> Option<Trouble> {
    let exe = Path::new(program).join(LAUNCHER_EXE);
    if sys::running(&exe) {
        return None;
    }
    let state = health::program(&exe);
    let changed = state == Program::Whole && trust::changed(&exe);
    let shortcut = exe
        .to_str()
        .filter(|_| updating::registered_here(&exe))
        .map(|name| {
            sys::shortcut_folders()
                .iter()
                .any(|folder| health::leads_here(folder, name))
        });
    let webview = sys::webview2_version().is_some();
    health::trouble(state, changed, webview, shortcut).filter(|trouble| {
        // A build of our own without the updates' key has no copy to put back.
        !matches!(trouble, Trouble::Missing | Trouble::Damaged) || repair::key().is_some()
    })
}

/// The look at the launcher, in the background.
pub struct Checker {
    found: Arc<Mutex<Option<Option<Trouble>>>>,
    look: Arc<Mutex<Option<Look>>>,
    started: Instant,
}

impl Checker {
    /// Past this the question is asked as if nothing was wrong: a slow disk or an
    /// antivirus must not hold the player.
    const LIMIT: Duration = Duration::from_secs(3);

    pub fn start(program: String) -> Self {
        let found = Arc::new(Mutex::new(None));
        let look = Arc::new(Mutex::new(None));
        let (result, said) = (Arc::clone(&found), Arc::clone(&look));
        std::thread::spawn(move || {
            let trouble = check(&program);
            log::line(&format!(
                "check found={}",
                trouble.map_or("fine", Trouble::word)
            ));
            // One that starts is asked for its last game: a crash with a known fix comes
            // before the question.
            if trouble.is_none() {
                *lock(&said) = Some(uninstall::last_look(&program));
            }
            *lock(&result) = Some(trouble);
        });
        Self {
            found,
            look,
            started: Instant::now(),
        }
    }

    /// What was found (`Some(None)`: nothing wrong, or not known in time); `None` while
    /// it looks.
    pub fn result(&self) -> Option<Option<Trouble>> {
        let found = *lock(&self.found);
        found.or_else(|| (self.started.elapsed() >= Self::LIMIT).then_some(None))
    }

    /// What the launcher said of its last game and sign-in, once; it may come after the
    /// question, whose tiles still use it.
    pub fn take_look(&self) -> Option<Look> {
        lock(&self.look).take()
    }

    /// Whether the look still goes on, past its limit too.
    pub fn works(&self) -> bool {
        lock(&self.found).is_none()
    }

    /// The same, waiting for it until `limit` after the start.
    pub fn result_within(&self, limit: Duration) -> Option<Option<Trouble>> {
        loop {
            let result = self.result();
            if result.is_some() || self.started.elapsed() >= limit {
                return result;
            }
            std::thread::sleep(Duration::from_millis(10));
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq)]
pub enum Stage {
    /// At work, with the share of the phase done when it is known.
    Working(MendPhase, Option<f32>),
    /// Waits for room on this drive: its letter and the bytes missing.
    NoSpace(char, u64),
    /// The network does not let the copy through; it tries again by itself.
    Offline(Code),
    /// Mended; the launcher opens.
    Opening,
    /// It is open.
    Done,
    Stuck(Stuck, Code),
    /// Stopped while it waited for room.
    Canceled,
}

struct Shared {
    stage: Mutex<Stage>,
    webview: Mutex<work::Shared>,
    cancel: AtomicBool,
    /// "Try again" was pressed: the wait for the next try ends.
    hurry: AtomicBool,
    /// Who asked for it, when it was not the player in this window. After a restart
    /// another one is not offered.
    asked: Option<Mend>,
    /// What the launcher is opened at, when the help asked for it.
    topic: Option<(Topic, String)>,
}

/// Why a step that needs the network gave nothing.
enum Miss {
    /// No connection: worth waiting for.
    Offline(Code),
    /// An answer that is not what was asked for.
    Refused(Code),
    End(Stage),
}

impl Miss {
    fn of(e: &NetError) -> Self {
        match e {
            NetError::Canceled => Self::End(Stage::Canceled),
            NetError::Offline(number) => Self::Offline(Code('D', *number)),
            NetError::Refused(status) => Self::Refused(Code('D', u32::from(*status))),
            NetError::TooLarge => Self::Refused(Code('D', 0)),
            NetError::Disk(e) => Self::End(temp_failed(e)),
        }
    }
}

/// The temporary folder does not take the download.
fn temp_failed(e: &std::io::Error) -> Stage {
    Stage::Stuck(Stuck::Still, Code('T', moved::number(e).unwrap_or(0)))
}

/// The waits before the next tries without a connection; the last one repeats.
const WAITS: [Duration; 4] = [
    Duration::from_secs(5),
    Duration::from_secs(10),
    Duration::from_secs(20),
    Duration::from_secs(60),
];
/// Answers that are not the file before the player is asked to tell us.
const REFUSED_TRIES: u32 = 3;
const REFUSED_WAIT: Duration = Duration::from_secs(3);
/// How long a file another program holds is tried again before a restart is offered.
const HELD_LIMIT: Duration = Duration::from_secs(30);

impl Shared {
    fn set(&self, stage: Stage) {
        *lock(&self.stage) = stage;
    }

    fn canceled(&self) -> bool {
        self.cancel.load(Ordering::SeqCst)
    }

    /// The next phase, unless the screen without a connection shows: it goes only once
    /// something comes, so that each try does not swap the screens.
    fn working(&self, phase: MendPhase) {
        let mut stage = lock(&self.stage);
        if !matches!(*stage, Stage::Offline(_)) {
            *stage = Stage::Working(phase, None);
        }
    }

    /// Waits before the next try; "Try again" ends it early.
    fn rest(&self, limit: Duration) -> Result<(), Stage> {
        let until = Instant::now() + limit;
        while Instant::now() < until {
            self.go_on()?;
            if self.hurry.swap(false, Ordering::SeqCst) {
                self.set(Stage::Working(MendPhase::Find, None));
                break;
            }
            std::thread::sleep(Duration::from_millis(100));
        }
        Ok(())
    }

    /// Does `step` until the network lets it through: without a connection as long as the
    /// window is open, and a few times when the answer is not what was asked for.
    fn insist<T>(&self, mut step: impl FnMut() -> Result<T, Miss>) -> Result<T, Stage> {
        let (mut waits, mut refused) = (0, 0);
        loop {
            self.go_on()?;
            match step() {
                Ok(done) => return Ok(done),
                Err(Miss::End(stage)) => return Err(stage),
                Err(Miss::Refused(code)) => {
                    log::line(&format!("mend refused code={code}"));
                    refused += 1;
                    if refused == REFUSED_TRIES {
                        return Err(Stage::Stuck(Stuck::Still, code));
                    }
                    self.rest(REFUSED_WAIT)?;
                }
                Err(Miss::Offline(code)) => {
                    log::line(&format!("mend offline code={code}"));
                    // "Try again" pressed while it tried is answered by that try.
                    self.hurry.store(false, Ordering::SeqCst);
                    self.set(Stage::Offline(code));
                    self.rest(WAITS[waits.min(WAITS.len() - 1)])?;
                    waits += 1;
                }
            }
        }
    }

    /// What a restart of Windows helps with; after one, only telling us is left.
    fn after_restart(&self, stuck: Stuck, code: Code) -> Stage {
        Stage::Stuck(
            if self.asked == Some(Mend::Restarted) {
                Stuck::Still
            } else {
                stuck
            },
            code,
        )
    }

    /// `Err` once it was stopped: asked before each step that changes the computer.
    fn go_on(&self) -> Result<(), Stage> {
        if self.canceled() {
            Err(Stage::Canceled)
        } else {
            Ok(())
        }
    }
}

pub struct Mender {
    shared: Arc<Shared>,
    thread: Option<JoinHandle<()>>,
}

impl Mender {
    pub fn start(target: Target, asked: Option<Mend>, topic: Option<(Topic, String)>) -> Self {
        // A launcher opened for the help is most likely whole: it opens at once.
        let first = match topic {
            Some(_) => Stage::Opening,
            None => Stage::Working(MendPhase::Find, None),
        };
        let shared = Arc::new(Shared {
            stage: Mutex::new(first),
            webview: Mutex::new(work::Shared::new(true)),
            cancel: AtomicBool::new(false),
            hurry: AtomicBool::new(false),
            asked,
            topic,
        });
        let s = Arc::clone(&shared);
        let thread = std::thread::spawn(move || {
            // SAFETY: COM for this thread's shortcuts; it ends with the thread.
            let _ = unsafe { CoInitializeEx(None, COINIT_APARTMENTTHREADED) };
            let end = mend(&target, &s).err().unwrap_or(Stage::Done);
            log::line(&format!("mend end={end:?}"));
            s.set(end);
        });
        Self {
            shared,
            thread: Some(thread),
        }
    }

    /// Stops it, and gives its thread to wait for: a removal starts after its last write.
    pub fn stop(mut self) -> Option<JoinHandle<()>> {
        self.thread.take()
    }

    /// "Try again": the next try now.
    pub fn hurry(&self) {
        self.shared.hurry.store(true, Ordering::SeqCst);
    }

    pub fn stage(&self) -> Stage {
        let stage = *lock(&self.shared.stage);
        match stage {
            // WebView2 comes again after a break, or its installer runs.
            Stage::Offline(_) => {
                let webview = lock(&self.shared.webview);
                if webview.value.is_some() || webview.phase == Phase::WebView {
                    Stage::Working(MendPhase::Webview, webview.value)
                } else {
                    stage
                }
            }
            Stage::Working(MendPhase::Webview, _) => {
                Stage::Working(MendPhase::Webview, lock(&self.shared.webview).value)
            }
            stage => stage,
        }
    }
}

impl Drop for Mender {
    /// Stops it before its next step; one that puts the copy in place ends that step.
    fn drop(&mut self) {
        self.shared.cancel.store(true, Ordering::SeqCst);
    }
}

/// Mends all that is wrong now and opens the launcher; `Err` is the stage to end on.
fn mend(target: &Target, s: &Shared) -> Result<(), Stage> {
    let exe = Path::new(&target.program).join(LAUNCHER_EXE);
    if matches!(
        check(&target.program),
        Some(Trouble::Missing | Trouble::Damaged)
    ) {
        put_program(target, s)?;
    }
    s.go_on()?;
    // A launcher that found none is right even where Windows' registry still names one.
    if s.asked == Some(Mend::Webview) || sys::webview2_version().is_none() {
        s.insist(|| {
            s.working(MendPhase::Webview);
            let put = work::put_in_webview(&s.webview, &s.cancel);
            put.map_err(|stage| webview_missed(stage, s))
        })?;
    }
    s.go_on()?;
    // Without its shortcuts it still opens now, so a refusal is no failure.
    if check(&target.program) == Some(Trouble::Shortcut) {
        for folder in sys::own_shortcut_folders() {
            if let Err(e) = shell::make_shortcut(&folder, &exe) {
                log::line(&format!("shortcut err=0x{:08x}", e.code().0 as u32));
            }
        }
    }
    s.go_on()?;
    s.set(Stage::Opening);
    // Once more when no window came: Windows may still have been looking at the new file.
    let args: &[&str] = match &s.topic {
        Some((topic, about)) if topic.about_mod() => &[HELP_ARG, topic.word(), about],
        Some((topic, _)) => &[HELP_ARG, topic.word()],
        None => &[],
    };
    let mut code = 0;
    for _ in 0..2 {
        s.go_on()?;
        // One already open comes forward and shows no window of its own.
        match engine::open_and_wait(&target.program, args) {
            Ok(()) => return Ok(()),
            Err(_) if sys::other_launcher_window_open(&exe, 0) => return Ok(()),
            Err(number) => code = number,
        }
        log::line(&format!("mend open err={code}"));
    }
    Err(s.after_restart(Stuck::Open, Code('L', code)))
}

/// Why WebView2 did not go in.
fn webview_missed(stage: work::Stage, s: &Shared) -> Miss {
    let number = {
        let mut webview = lock(&s.webview);
        webview.value = None;
        webview.phase = Phase::Download;
        webview.code.take().unwrap_or(0) as u32
    };
    match stage {
        // An HTTP status is an answer; Windows' network errors start at 12000.
        work::Stage::Failed(Failure::Download(_)) if (1..1000).contains(&number) => {
            Miss::Refused(Code('D', number))
        }
        work::Stage::Failed(Failure::Download(_)) => Miss::Offline(Code('D', number)),
        work::Stage::Failed(Failure::Signature) => Miss::Refused(Code('S', 2)),
        work::Stage::Failed(Failure::DownloadDisk) => {
            Miss::End(Stage::Stuck(Stuck::Still, Code('T', number)))
        }
        work::Stage::Canceled => Miss::End(Stage::Canceled),
        _ => Miss::End(s.after_restart(Stuck::Open, Code('W', number))),
    }
}

/// The folder the copy is downloaded into, kept between tries for a resume.
fn download_dir() -> PathBuf {
    std::env::temp_dir().join("launcher-setup-repair")
}

/// How much a package is taken for when the service does not say.
const USUAL_PACKAGE: u64 = 40 * 1024 * 1024;
/// Tries after a disk that had room by its own word was full all the same.
const FULL_TRIES: u32 = 3;

/// Waits until there is room for a package of `size` bytes, `got` of them here.
fn wait_for_room(s: &Shared, dir: &Path, program: &str, size: u64, got: u64) -> Result<(), Stage> {
    loop {
        if s.canceled() {
            return Err(Stage::Canceled);
        }
        let temp = dir.to_str().and_then(shell::free_space);
        let short = room::short(Needs::of(size, got), temp, shell::free_space(program));
        let Some(short) = short else {
            return Ok(());
        };
        s.set(Stage::NoSpace(short.disk, short.missing));
        for _ in 0..10 {
            if s.canceled() {
                return Err(Stage::Canceled);
            }
            std::thread::sleep(Duration::from_millis(200));
        }
    }
}

/// The checked package on the disk, held open without write or delete sharing.
struct Copy {
    package: repair::Package,
    dir: PathBuf,
    path: PathBuf,
    size: u64,
    locked: std::fs::File,
}

/// Downloads the package to repair with and checks it.
fn fetch(target: &Target, s: &Shared) -> Result<Copy, Miss> {
    let none = || Miss::Refused(Code('D', 0));
    let key = repair::key().ok_or_else(none)?;
    let mut http = WinHttp::new().ok_or_else(none)?;
    let package =
        repair::choose(&mut http, target.channel, &target.version).map_err(|e| Miss::of(&e))?;
    let size = repair::size(&mut http, &package).unwrap_or(USUAL_PACKAGE);
    let dir = download_dir();
    work::own_folder(&dir, &package.name).map_err(|e| Miss::End(temp_failed(&e)))?;

    let mut tries = 0;
    let path = loop {
        let got = webview::partial(&dir, &package.name);
        wait_for_room(s, &dir, &target.program, size, got).map_err(Miss::End)?;
        s.working(MendPhase::Download);
        match download(&mut http, &package, &dir, size, s) {
            Ok(path) => break path,
            Err(NetError::Disk(e)) if moved::is_full(&e) && tries < FULL_TRIES => tries += 1,
            Err(e) => return Err(Miss::of(&e)),
        }
    };
    // Held open from the check until its programs are out of it: what goes in is what
    // was checked.
    let locked = trust::open_locked(&path);
    // A file that fails the check is closed here: while it is open it cannot be deleted,
    // and the next try would take the same bad file again.
    let Some(locked) = locked.ok().filter(|_| package.is_signed(&path, key)) else {
        webview::discard(&dir, &package.name);
        return Err(Miss::Refused(Code('S', 1)));
    };
    Ok(Copy {
        package,
        dir,
        path,
        size,
        locked,
    })
}

/// Puts a good `launcher.exe` in place of the broken or missing one.
fn put_program(target: &Target, s: &Shared) -> Result<(), Stage> {
    let copy = s.insist(|| fetch(target, s))?;
    let mut tries = 0;
    let mut held: Option<Instant> = None;
    let swapped = loop {
        s.go_on()?;
        s.set(Stage::Working(MendPhase::Put, None));
        match moved::repair(&copy.path, Path::new(&target.program)) {
            Ok(swapped) => break swapped,
            Err(e) if e.is_full() && tries < FULL_TRIES => {
                tries += 1;
                wait_for_room(s, &copy.dir, &target.program, copy.size, copy.size)?;
            }
            Err(e)
                if e.is_held() && held.get_or_insert_with(Instant::now).elapsed() < HELD_LIMIT =>
            {
                std::thread::sleep(Duration::from_secs(1));
            }
            Err(e) => {
                let code = Code('P', e.number().unwrap_or(0));
                log::line(&format!("mend put err={e} code={code}"));
                return Err(if e.is_held() {
                    s.after_restart(Stuck::Put, code)
                } else {
                    Stage::Stuck(Stuck::Still, code)
                });
            }
        }
    };
    // The old one did not work: nothing to come back to.
    swapped.finish();
    let Copy {
        package,
        dir,
        locked,
        ..
    } = copy;
    // Closed first: an open one cannot be deleted.
    drop(locked);
    webview::discard(&dir, &package.name);
    let _ = std::fs::remove_dir(&dir);
    if updating::registered_here(&Path::new(&target.program).join(LAUNCHER_EXE)) {
        sys::set_installed_version(&package.version);
    }
    Ok(())
}

fn download(
    http: &mut WinHttp,
    package: &repair::Package,
    dir: &Path,
    size: u64,
    s: &Shared,
) -> Result<PathBuf, NetError> {
    let sources = package.sources();
    let sources: Vec<&str> = sources.iter().map(String::as_str).collect();
    let mut progress = |got: u64, total: Option<u64>| {
        let total = total.unwrap_or(size).max(1);
        let share = (got as f64 / total as f64).min(1.0) as f32;
        s.set(Stage::Working(MendPhase::Download, Some(share)));
    };
    let stop = || s.canceled();
    webview::fetch_noting(http, &sources, dir, &package.name, &mut progress, &stop)
        .map(|(path, _)| path)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_folder_without_a_launcher_is_missing_it() {
        let dir = std::env::temp_dir().join(format!("fenek-mend-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let found = check(dir.to_str().unwrap());
        assert_eq!(
            found == Some(Trouble::Missing),
            repair::key().is_some(),
            "{found:?}"
        );
        std::fs::remove_dir_all(&dir).unwrap();
    }

    #[test]
    fn a_look_that_takes_too_long_asks_the_question() {
        let late = Checker {
            found: Arc::new(Mutex::new(None)),
            look: Arc::default(),
            started: Instant::now() - Checker::LIMIT,
        };
        assert_eq!(late.result(), Some(None));
        let slow = Checker {
            found: Arc::new(Mutex::new(None)),
            look: Arc::default(),
            started: Instant::now(),
        };
        assert_eq!(slow.result_within(Duration::from_millis(30)), None);
        *lock(&slow.found) = Some(Some(Trouble::Damaged));
        assert_eq!(slow.result(), Some(Some(Trouble::Damaged)));
    }
}
