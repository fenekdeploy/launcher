//! The install behind the window: runs on its own thread and leaves what the
//! window shows in [`Shared`], which the window reads on its timer.

use std::fs;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex, MutexGuard, PoisonError};
use std::thread::JoinHandle;
use std::time::{Duration, Instant};

use crate::engine::{self, Disk, Failure as EngineFailure};
use crate::found::{self, Bases, Found};
use crate::outcome::{self, Webview};
use crate::plan::{FolderState, Folders, Plan};
use crate::sys;
use crate::ui::layout::{Failure, Phase, WebviewProgress};
use crate::ui::text::Lang;
use crate::webview::{self, NetError, Rate};

use super::http::WinHttp;
use super::trust;

/// The launcher's installed size, measured by the Package workflow when it built this
/// installer: it gives the share of files copied. Without it the bar has no share.
fn expected_bytes() -> Option<u64> {
    option_env!("SETUP_INSTALLED_BYTES")
        .and_then(|b| b.parse().ok())
        .filter(|&b| b > 0)
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Stage {
    Package,
    Opening,
    /// The launcher is installed and open, or was not asked to open.
    Done,
    /// Installed, but its window did not show in time.
    NotOpened,
    Failed(Failure),
    Canceled,
}

#[derive(Debug, Clone)]
pub struct Shared {
    pub stage: Stage,
    pub phase: Phase,
    pub phase_started: Instant,
    pub value: Option<f32>,
    pub eta: Option<u32>,
    pub found: Vec<Found>,
    /// Stopping now takes everything back.
    pub cancellable: bool,
    /// Set when WebView2 goes in first.
    pub webview: Option<WebviewProgress>,
    /// Where WebView2 came from, for the statistics.
    pub source: Webview,
    /// A failure's number, for the statistics: Windows' error, an exit code or
    /// the download's HTTP status (stage 4).
    pub code: Option<i64>,
    /// The language picked while the install goes on, for the launcher's first start.
    pub language: Option<Lang>,
}

pub struct Worker {
    shared: Arc<Mutex<Shared>>,
    cancel: Arc<AtomicBool>,
    _thread: JoinHandle<()>,
}

fn lock(m: &Mutex<Shared>) -> MutexGuard<'_, Shared> {
    m.lock().unwrap_or_else(PoisonError::into_inner)
}

impl Shared {
    /// Nothing done yet; `cancellable`: stopping now takes everything back.
    pub fn new(cancellable: bool) -> Self {
        Self {
            stage: Stage::Package,
            phase: Phase::Files,
            phase_started: Instant::now(),
            value: None,
            eta: None,
            found: Vec::new(),
            cancellable,
            webview: None,
            source: Webview::Had,
            code: None,
            language: None,
        }
    }
}

impl Worker {
    pub fn start(plan: Plan, fresh: bool, scan: Option<Bases>) -> Self {
        let shared = Arc::new(Mutex::new(Shared::new(fresh)));
        let cancel = Arc::new(AtomicBool::new(false));
        let thread = {
            let (shared, cancel) = (Arc::clone(&shared), Arc::clone(&cancel));
            std::thread::spawn(move || {
                let stage = work(&plan, fresh, scan, &shared, &cancel);
                lock(&shared).stage = stage;
            })
        };
        Self {
            shared,
            cancel,
            _thread: thread,
        }
    }

    pub fn snapshot(&self) -> Shared {
        lock(&self.shared).clone()
    }

    /// Asks the install to stop, while stopping it still takes everything back; the
    /// worker's end of each stoppable step reads the flag under the same lock, so a
    /// cancel is either taken whole or refused.
    pub fn cancel(&self) {
        let s = lock(&self.shared);
        if s.cancellable {
            self.cancel.store(true, Ordering::SeqCst);
        }
    }

    /// The language picked in the window after the install began: read just before the
    /// choices are written, so one picked once the launcher opens comes too late.
    pub fn set_language(&self, lang: Lang) {
        lock(&self.shared).language = Some(lang);
    }

    /// Whether the work has ended (done, failed or stopped).
    pub fn finished(&self) -> bool {
        self._thread.is_finished()
    }
}

/// Ends a stoppable step: `false` when a cancel came first (it is taken), else the
/// work goes on and can no longer be stopped until a later step says so.
fn commit(shared: &Mutex<Shared>, cancel: &AtomicBool) -> bool {
    let mut s = lock(shared);
    if cancel.load(Ordering::SeqCst) {
        return false;
    }
    s.cancellable = false;
    true
}

/// Bytes in a folder, at most a few levels and entries deep: enough to follow the copy.
fn folder_bytes(dir: &Path) -> u64 {
    let mut total = 0u64;
    let mut stack: Vec<(PathBuf, u8)> = vec![(dir.to_path_buf(), 0)];
    let mut seen = 0usize;
    while let Some((dir, depth)) = stack.pop() {
        let Ok(entries) = fs::read_dir(&dir) else {
            continue;
        };
        for entry in entries.filter_map(Result::ok) {
            seen += 1;
            if seen > 20_000 {
                return total;
            }
            let Ok(kind) = entry.file_type() else {
                continue;
            };
            if kind.is_dir() && depth < 6 {
                stack.push((entry.path(), depth + 1));
            } else if kind.is_file() {
                total += entry.metadata().map_or(0, |m| m.len());
            }
        }
    }
    total
}

fn work(
    plan: &Plan,
    fresh: bool,
    scan: Option<Bases>,
    shared: &Mutex<Shared>,
    cancel: &AtomicBool,
) -> Stage {
    if let Some(bases) = scan {
        lock(shared).found = found::scan(&bases);
    }
    if sys::webview2_version().is_none() {
        if let Err(stage) = put_in_webview(shared, cancel) {
            return stage;
        }
        let mut s = lock(shared);
        s.phase = Phase::Files;
        s.phase_started = Instant::now();
        s.value = None;
        s.eta = None;
        s.cancellable = fresh;
    }
    // Stopped while looking around or while WebView2 was checked: nothing of the
    // launcher is there yet.
    if cancel.load(Ordering::SeqCst) {
        return Stage::Canceled;
    }
    let webview_missing = sys::webview2_version().is_none();
    let mut running = match engine::start_package(plan) {
        Ok(r) => r,
        Err(e) => return failed(shared, e),
    };
    let expected = expected_bytes();
    let started = Instant::now();
    let mut files_started: Option<Instant> = None;
    let result = loop {
        if let Some(result) = running.poll() {
            break result;
        }
        let bytes = folder_bytes(Path::new(&plan.program_dir));
        // Tauri's package puts WebView2 in first, then copies the files.
        let webview = webview_missing && bytes == 0 && sys::webview2_version().is_none();
        {
            let mut s = lock(shared);
            let phase = if webview {
                Phase::WebView
            } else {
                Phase::Files
            };
            if phase != s.phase {
                s.phase = phase;
                s.phase_started = Instant::now();
            }
            // Microsoft's installer cannot be stopped halfway.
            s.cancellable = fresh && !webview;
            if !webview {
                let since = *files_started.get_or_insert_with(Instant::now);
                if let Some(total) = expected {
                    let value = (bytes as f64 / total as f64).min(0.99);
                    s.value = Some(value as f32);
                    let secs = since.elapsed().as_secs_f64();
                    s.eta = (secs > 1.0 && value > 0.05)
                        .then(|| ((secs / value) * (1.0 - value)).ceil() as u32);
                }
            }
            if cancel.load(Ordering::SeqCst) && s.cancellable {
                drop(s);
                running.kill();
                engine::roll_back(plan);
                return Stage::Canceled;
            }
        }
        std::thread::sleep(Duration::from_millis(150));
    };
    let _ = started;
    // A cancel taken during the last look at the package: the install is taken back
    // even though the package ended, never kept half-told.
    if !commit(shared, cancel) {
        if fresh {
            engine::roll_back(plan);
        }
        return Stage::Canceled;
    }
    let mut plan = plan.clone();
    let picked = lock(shared).language;
    if let Some(lang) = picked {
        plan.choose_language(lang);
    }
    let plan = &plan;
    let result = result.map_err(|e| match e {
        EngineFailure::Package(code) => {
            let free = super::shell::free_space(&plan.program_dir).map(|(_, free)| free);
            EngineFailure::Package(outcome::package_code(code, free, expected))
        }
        other => other,
    });
    if let Err(e) = result.and_then(|()| engine::finish(plan)) {
        return failed(shared, e);
    }
    {
        let mut s = lock(shared);
        s.value = Some(1.0);
        s.eta = None;
        s.cancellable = false;
        s.stage = if plan.run {
            Stage::Opening
        } else {
            Stage::Done
        };
    }
    if !plan.run {
        return Stage::Done;
    }
    match engine::open_launcher(plan) {
        Ok(()) => Stage::Done,
        Err(code) => {
            lock(shared).code = Some(i64::from(code));
            Stage::NotOpened
        }
    }
}

/// The folder WebView2 is downloaded into, kept between tries for a resume.
fn webview_dir() -> PathBuf {
    std::env::temp_dir().join("launcher-setup-webview2")
}

/// Leaves only the download's own files in its folder: nothing else is there when
/// Microsoft's installer runs from it.
fn tidy(dir: &Path, name: &str) {
    let ours = webview::own_names(name);
    let Ok(entries) = fs::read_dir(dir) else {
        return;
    };
    for entry in entries.filter_map(Result::ok) {
        let keep = entry
            .file_name()
            .to_str()
            .is_some_and(|n| ours.iter().any(|o| o == n))
            && entry.file_type().is_ok_and(|t| t.is_file());
        if !keep {
            let path = entry.path();
            // A link or junction goes alone, never what it points to.
            let _ = fs::remove_file(&path).or_else(|_| fs::remove_dir_all(&path));
        }
    }
}

/// Makes `dir` our own plain folder for the download `name`, with nothing else in it. A
/// link or junction of that name goes, never what it points to.
pub(super) fn own_folder(dir: &Path, name: &str) -> std::io::Result<()> {
    if fs::symlink_metadata(dir).is_ok_and(|m| !m.is_dir() || m.file_type().is_symlink()) {
        let _ = fs::remove_file(dir).or_else(|_| fs::remove_dir(dir));
    }
    fs::create_dir_all(dir)?;
    if !fs::symlink_metadata(dir).is_ok_and(|m| m.is_dir() && !m.file_type().is_symlink()) {
        return Err(std::io::Error::other("not a folder"));
    }
    tidy(dir, name);
    Ok(())
}

/// Downloads Microsoft's standalone WebView2 installer, checks it is Microsoft's and
/// runs it silently. `Err` is the stage to end on.
pub(super) fn put_in_webview(shared: &Mutex<Shared>, cancel: &AtomicBool) -> Result<(), Stage> {
    let arm64 = sys::native_arm64();
    let name = webview::file_name(arm64);
    let dir = webview_dir();
    if let Err(e) = own_folder(&dir, name) {
        lock(shared).code = e.raw_os_error().map(i64::from);
        return Err(Stage::Failed(Failure::DownloadDisk));
    }
    {
        let mut s = lock(shared);
        s.phase = Phase::Download;
        s.phase_started = Instant::now();
        s.source = Webview::Missing;
        s.cancellable = true;
        s.value = None;
        s.webview = Some(WebviewProgress {
            got: webview::partial(&dir, name),
            ..WebviewProgress::default()
        });
    }
    let Some(mut http) = WinHttp::new() else {
        return Err(Stage::Failed(Failure::Download(webview::partial(
            &dir, name,
        ))));
    };
    let started = Instant::now();
    let mut rate = Rate::default();
    let mut shown = None::<Instant>;
    let mut progress = |got: u64, total: Option<u64>| {
        rate.add(started.elapsed(), got);
        let due = shown.is_none_or(|t| t.elapsed() >= Duration::from_millis(100));
        if !due && Some(got) != total {
            return;
        }
        shown = Some(Instant::now());
        let mut s = lock(shared);
        s.value = total.map(|t| (got as f64 / t as f64).min(1.0) as f32);
        if let Some(wv) = &mut s.webview {
            wv.got = got;
            wv.total = total;
            wv.speed = rate.per_sec();
            wv.eta = rate.eta(got, total);
        }
    };
    let fetched = webview::fetch_noting(
        &mut http,
        &webview::sources(arm64),
        &dir,
        name,
        &mut progress,
        &|| cancel.load(Ordering::SeqCst),
    );
    let (path, from_microsoft) = match fetched {
        Ok((path, from)) => {
            lock(shared).source = Webview::from_source(from);
            (path, from == Some(0))
        }
        Err(NetError::Canceled) => return Err(Stage::Canceled),
        Err(NetError::Disk(e)) => {
            lock(shared).code = e.raw_os_error().map(i64::from);
            return Err(Stage::Failed(Failure::DownloadDisk));
        }
        Err(e) => {
            lock(shared).code = match e {
                NetError::Refused(status) => Some(i64::from(status)),
                NetError::Offline(number) if number > 0 => Some(i64::from(number)),
                _ => None,
            };
            return Err(Stage::Failed(Failure::Download(webview::partial(
                &dir, name,
            ))));
        }
    };
    // Held open without write or delete sharing from the check until Windows has
    // started it: what runs is what was checked.
    let locked = trust::open_locked(&path);
    let Ok(locked) = locked.and_then(|f| {
        if webview_passes(&path, &f, from_microsoft) {
            Ok(f)
        } else {
            Err(std::io::Error::other("not Microsoft's"))
        }
    }) else {
        webview::discard(&dir, name);
        return Err(Stage::Failed(Failure::Signature));
    };
    // Stopped while the file was checked: Microsoft's installer is not started.
    if !commit(shared, cancel) {
        return Err(Stage::Canceled);
    }
    {
        let mut s = lock(shared);
        s.phase = Phase::WebView;
        s.phase_started = Instant::now();
        s.value = None;
    }
    let began = Instant::now();
    let child = std::process::Command::new(&path)
        .args(webview::INSTALL_ARGS)
        .current_dir(&dir)
        .spawn();
    drop(locked);
    let code = child
        .ok()
        .and_then(|c| wait_bounded(c, WEBVIEW_INSTALL_LIMIT));
    // Microsoft's exit codes vary; what counts is WebView2 being there now.
    if sys::webview2_version().is_none() {
        lock(shared).code = code.map(i64::from);
        return Err(Stage::Failed(Failure::WebView(code)));
    }
    webview::discard(&dir, name);
    let _ = fs::remove_dir(&dir);
    if let Some(wv) = &mut lock(shared).webview {
        wv.installed_in = Some(began.elapsed().as_secs());
    }
    Ok(())
}

/// Whether a downloaded WebView2 installer may run: signed by Microsoft, with its
/// root, and Edge Update's setup that the installer is by the name inside it, whether it
/// came from Microsoft's link (which follows redirects anywhere and lets revocation lists
/// be offline) or our mirror: otherwise any other program Microsoft signed would pass.
/// The download's own name is not in the file: checking for it refused every real
/// installer (2026-12-19). Its processor is no check: both of Microsoft's files are
/// 32-bit x86 programs (checked 2026-12-19). A future rename shows the same day in the daily check, which
/// runs this same test ([`check_webview`]).
fn webview_passes(path: &Path, file: &fs::File, from_microsoft: bool) -> bool {
    trust::signed_by_microsoft(path, file, from_microsoft)
        && trust::original_name(path)
            .is_some_and(|n| n.eq_ignore_ascii_case(webview::ORIGINAL_NAME))
}

/// `--check-webview` (webview2-check.yml, every day): the WebView2 installer for that
/// processor, from Microsoft's link or our mirror, downloaded and checked as an install
/// does, then deleted; nothing runs. 0 = it passes, 2 = no file came, 3 = the check
/// refuses it, 8 = no room on the disk. Microsoft may rename, re-sign or move its
/// installers at any time (2026-12-19: every player without WebView2 failed for days):
/// this says so the same day instead of in the statistics.
pub fn check_webview(arm64: bool, mirror: bool) -> u8 {
    let name = webview::file_name(arm64);
    let dir = std::env::temp_dir().join(format!("fenek-webview-check-{}", std::process::id()));
    let _ = fs::remove_dir_all(&dir);
    if fs::create_dir_all(&dir).is_err() {
        return 8;
    }
    let source = match (arm64, mirror) {
        (false, false) => webview::X64,
        (true, false) => webview::ARM64,
        (false, true) => webview::MIRROR_X64,
        (true, true) => webview::MIRROR_ARM64,
    };
    let code = match WinHttp::new() {
        None => 2,
        Some(mut http) => {
            match webview::fetch_noting(&mut http, &[source], &dir, name, &mut |_, _| {}, &|| false)
            {
                Ok((path, _)) => match trust::open_locked(&path) {
                    Ok(f) if webview_passes(&path, &f, !mirror) => 0,
                    _ => 3,
                },
                Err(NetError::Disk(_)) => 8,
                Err(_) => 2,
            }
        }
    };
    let _ = fs::remove_dir_all(&dir);
    code
}

/// Ends on an engine's failure, its number kept for the statistics.
fn failed(shared: &Mutex<Shared>, e: EngineFailure) -> Stage {
    let code = code_of(&e);
    crate::log::line(&format!(
        "install_failed code={}",
        code.map_or_else(|| "none".to_owned(), |c| c.to_string())
    ));
    lock(shared).code = code;
    Stage::Failed(failure(e))
}

/// An engine failure's number: Windows' error, or the package's exit code.
fn code_of(e: &EngineFailure) -> Option<i64> {
    match e {
        EngineFailure::NoPackage => None,
        EngineFailure::Folder(e) | EngineFailure::Choices(e) => e.raw_os_error().map(i64::from),
        EngineFailure::Package(code) => code.map(i64::from),
    }
}

fn failure(e: EngineFailure) -> Failure {
    match e {
        EngineFailure::NoPackage => Failure::NoPackage,
        EngineFailure::Folder(_) => Failure::Folder,
        EngineFailure::Package(code) => Failure::Package(code),
        EngineFailure::Choices(_) => Failure::Choices,
    }
}

/// Whether the program folder is new to the launcher: stopping then takes it away.
pub fn is_fresh(plan: &Plan) -> bool {
    matches!(
        Disk.state(&plan.program_dir),
        FolderState::Missing | FolderState::Empty
    )
}

/// The longest Microsoft's WebView2 installer is waited for. It takes a minute or two
/// on a slow computer; one that hangs past this is ended, and the window says that the
/// step failed instead of waiting with no way out.
const WEBVIEW_INSTALL_LIMIT: Duration = Duration::from_secs(15 * 60);

/// Waits for `child` at most `limit`; past it, ends it. Its exit code, if it ended.
pub(super) fn wait_bounded(mut child: std::process::Child, limit: Duration) -> Option<i32> {
    let until = Instant::now() + limit;
    loop {
        match child.try_wait() {
            Ok(Some(status)) => return status.code(),
            Ok(None) if Instant::now() < until => std::thread::sleep(Duration::from_millis(250)),
            Ok(None) => {
                crate::log::line("child timeout");
                let _ = child.kill();
                // Its files are free once it is gone; one stuck in Windows itself is left.
                let gone = Instant::now() + Duration::from_secs(5);
                while matches!(child.try_wait(), Ok(None)) && Instant::now() < gone {
                    std::thread::sleep(Duration::from_millis(50));
                }
                return None;
            }
            Err(_) => return None,
        }
    }
}
