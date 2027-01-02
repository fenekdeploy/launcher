//! The install itself on Windows: the NSIS package runs silently into the
//! planned folder, then the installer adds what the package does not know: the
//! desktop icon choice, the data folder's pointer or the portable marker, and the
//! player's choices.

use std::fs;
use std::io;
use std::os::windows::process::CommandExt;
use std::path::{Path, PathBuf};
use std::process::{Child, Command};
use std::time::{Duration, SystemTime, UNIX_EPOCH};

use crate::choices;
use crate::outcome;
use crate::payload::PACKAGE;
use crate::plan::{Env, FolderState, Folders, LAUNCHER_EXE, PRODUCT_DIR, Plan};
use crate::remove;
use crate::sys;
use crate::winpath;

/// What stopped an install. The details are for the window's message (next stage).
#[derive(Debug)]
#[allow(dead_code)]
pub enum Failure {
    /// This build of the installer has no launcher inside (`SETUP_PAYLOAD`).
    NoPackage,
    /// The program folder cannot be made or written.
    Folder(io::Error),
    /// The NSIS package could not run or ended with an error code.
    Package(Option<i32>),
    /// The data folder or the choices could not be written.
    Choices(io::Error),
}

/// What the installer knows of this computer.
pub fn environment() -> Option<Env> {
    let local_appdata = sys::local_appdata()?;
    let own = crate::winpath::join(&local_appdata, crate::plan::OWN_FOLDER);
    let java_place = sys::program_data()
        .and_then(|data| data_place::default_place(Path::new(&data), Path::new(&own)))
        .and_then(|place| place.to_str().map(str::to_owned));
    Some(Env {
        local_appdata,
        appdata: sys::roaming_appdata()?,
        windir: sys::windows_dir().unwrap_or_else(|| r"C:\Windows".to_owned()),
        shared: sys::shared_folders(),
        program_files: sys::program_files(),
        installed_dir: sys::installed_dir().filter(|d| still_there(d)),
        java_place,
    })
}

/// Whether the folder the registry names still holds the launcher: one removed by
/// hand, or on a drive that is gone, must not hold a new install back.
fn still_there(dir: &str) -> bool {
    let dir = Path::new(dir);
    dir.join(crate::plan::LAUNCHER_EXE).is_file()
        || dir.join(crate::remove::NSIS_UNINSTALLER).is_file()
}

/// Folders as they are on the disk.
pub struct Disk;

impl Folders for Disk {
    fn state(&self, path: &str) -> FolderState {
        let path = Path::new(path);
        let Ok(meta) = fs::symlink_metadata(path) else {
            return FolderState::Missing;
        };
        if !meta.is_dir() {
            return FolderState::Other;
        }
        if crate::moved::is_ours(path, sys::installed_dir().as_deref()) {
            return FolderState::Program;
        }
        if data_place::holds_launcher_data(path) {
            return FolderState::LauncherData;
        }
        match fs::read_dir(path) {
            Ok(mut entries) => {
                if entries.next().is_none() {
                    FolderState::Empty
                } else {
                    FolderState::Other
                }
            }
            Err(_) => FolderState::Other,
        }
    }

    fn exists(&self, path: &str) -> bool {
        fs::symlink_metadata(path).is_ok()
    }

    fn real(&self, path: &str) -> Option<String> {
        // GetFinalPathNameByHandle: `\\?\C:\…` for a lettered drive; a share
        // (`\\?\UNC\…`) or a device path is not a folder the rules take. A folder not
        // made yet is where its nearest existing parent really is, and the rest of its
        // names after that: a junction above it leads it there. Only a name that is not
        // there is passed over: one that is there but does not resolve (a broken
        // junction, a folder closed to us) has no real path, and the caller refuses.
        let path = std::path::Path::new(path);
        let near = path.ancestors().find(|a| {
            !matches!(fs::symlink_metadata(a), Err(e) if e.kind() == std::io::ErrorKind::NotFound)
        })?;
        let real = fs::canonicalize(near).ok()?;
        let rest = path.strip_prefix(near).ok()?.to_path_buf();
        let real = if rest.as_os_str().is_empty() {
            real
        } else {
            real.join(rest)
        };
        let text = real.to_str()?;
        let text = text.strip_prefix(r"\\?\").unwrap_or(text);
        winpath::normalize_up_to(text, crate::remove::MAX_PATH_LEN).ok()
    }

    fn access(&self, path: &str) -> crate::admin::Access {
        crate::elevate::access(path)
    }

    fn text(&self, path: &str) -> Option<String> {
        remove::small_file(Path::new(path))
    }
}

/// A new folder of the installer's own in `%TEMP%`, removed when dropped.
struct Scratch(PathBuf);

impl Scratch {
    fn new() -> io::Result<Self> {
        let base = std::env::temp_dir();
        for attempt in 0..16u32 {
            let nanos = SystemTime::now()
                .duration_since(UNIX_EPOCH)
                .map_or(0, |d| d.subsec_nanos());
            let dir = base.join(format!(
                "launcher-setup-{}-{nanos}-{attempt}",
                std::process::id()
            ));
            // create_dir fails on a folder that is already there: never one planted
            // in advance.
            match fs::create_dir(&dir) {
                Ok(()) => return Ok(Self(dir)),
                Err(e) if e.kind() == io::ErrorKind::AlreadyExists => {}
                Err(e) => return Err(e),
            }
        }
        Err(io::Error::from(io::ErrorKind::AlreadyExists))
    }
}

impl Drop for Scratch {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.0);
    }
}

/// The NSIS package at work.
pub struct Running {
    child: Child,
    plan_dir: String,
    // Removed when the package is done.
    _scratch: Scratch,
}

/// Starts the NSIS package silently into the program folder.
pub fn start_package(plan: &Plan) -> Result<Running, Failure> {
    if PACKAGE.is_empty() {
        return Err(Failure::NoPackage);
    }
    fs::create_dir_all(&plan.program_dir).map_err(Failure::Folder)?;
    let scratch = Scratch::new().map_err(Failure::Folder)?;
    let exe = scratch.0.join(format!("{PRODUCT_DIR}-package.exe"));
    fs::write(&exe, PACKAGE).map_err(Failure::Folder)?;
    let mut command = Command::new(&exe);
    command.arg("/S");
    if !plan.start_menu {
        command.arg("/NS");
    }
    // NSIS takes the folder unquoted, as the last argument.
    command.raw_arg(format!("/D={}", plan.program_dir));
    let child = command
        .spawn()
        .map_err(|e| Failure::Package(e.raw_os_error()))?;
    Ok(Running {
        child,
        plan_dir: plan.program_dir.clone(),
        _scratch: scratch,
    })
}

impl Running {
    /// `None` while the package still runs.
    pub fn poll(&mut self) -> Option<Result<(), Failure>> {
        match self.child.try_wait() {
            Ok(None) => None,
            Ok(Some(status)) if status.success() => {
                if Path::new(&self.plan_dir).join(LAUNCHER_EXE).is_file() {
                    Some(Ok(()))
                } else {
                    Some(Err(Failure::Package(Some(outcome::PACKAGE_GONE))))
                }
            }
            Ok(Some(status)) => Some(Err(Failure::Package(status.code()))),
            Err(_) => Some(Err(Failure::Package(None))),
        }
    }

    /// Waits until the package is done.
    pub fn wait(mut self) -> Result<(), Failure> {
        loop {
            if let Some(result) = self.poll() {
                return result;
            }
            std::thread::sleep(Duration::from_millis(100));
        }
    }

    /// Stops the package.
    pub fn kill(mut self) {
        let _ = self.child.kill();
        let _ = self.child.wait();
    }
}

/// The files a stopped first install may have put in the program's folder: the
/// package's (the launcher, its uninstaller and ours, `src-tauri/nsis/hooks.nsh`) and
/// what `finish` writes beside them.
const OWN_FILES: [&str; 5] = [
    LAUNCHER_EXE,
    remove::NSIS_UNINSTALLER,
    "launcher-uninstall.exe",
    remove::PORTABLE_MARKER,
    choices::CHOICES_FILE,
];

/// Takes back a first install that was stopped: the package's own uninstaller if it
/// got that far, then the files this install puts there, then the folder, which was
/// missing or empty before, only if nothing else came into it meanwhile.
pub fn roll_back(plan: &Plan) {
    let dir = Path::new(&plan.program_dir);
    let uninstaller = dir.join(remove::NSIS_UNINSTALLER);
    if uninstaller.is_file() {
        // _?= keeps the uninstaller in place, so waiting covers the whole removal.
        let _ = Command::new(&uninstaller)
            .arg("/S")
            .raw_arg(format!("_?={}", plan.program_dir))
            .status();
    }
    for name in OWN_FILES {
        let file = dir.join(name);
        if fs::symlink_metadata(&file).is_ok_and(|m| m.is_file()) {
            let _ = fs::remove_file(file);
        }
    }
    // remove_dir takes an empty folder only: another program's file keeps it.
    let _ = fs::remove_dir(dir);
}

/// The package makes a desktop icon in a silent install; it goes if not wanted.
fn drop_desktop_icon(plan: &Plan) {
    if plan.desktop_icon || !plan.start_menu {
        return;
    }
    if let Some(desktop) = sys::desktop() {
        let _ = fs::remove_file(desktop.join(format!("{PRODUCT_DIR}.lnk")));
    }
}

fn write_choices(plan: &Plan) -> Result<(), Failure> {
    let config = Path::new(&plan.config_dir);
    // Portable: the marker beside the program; the launcher makes its
    // launcher-data folder there at its first start.
    if plan.portable {
        let lang = plan.language.unwrap_or_else(crate::win::shell::system_lang);
        choices::write_atomic(
            Path::new(&plan.program_dir),
            remove::PORTABLE_MARKER,
            lang.words().portable_marker,
        )
        .map_err(Failure::Choices)?;
    }
    if let Some(data) = &plan.data_dir {
        fs::create_dir_all(data).map_err(Failure::Choices)?;
        choices::write_atomic(config, choices::POINTER_FILE, &choices::pointer_json(data))
            .map_err(Failure::Choices)?;
    }
    if let Some(text) = &plan.choices {
        // A portable launcher carries its choices with it (to the next computer too):
        // beside its marker, not in this computer's configuration folder.
        let place = if plan.portable {
            Path::new(&plan.program_dir)
        } else {
            config
        };
        // An earlier install's choices the launcher has not read yet: what they chose
        // one way (statistics off) stays.
        let old = remove::small_file(&place.join(choices::CHOICES_FILE));
        let text = choices::merge(old.as_deref(), text);
        choices::write_atomic(place, choices::CHOICES_FILE, &text).map_err(Failure::Choices)?;
    }
    Ok(())
}

/// Before the second try to open a launcher that showed no window: whoever looks at its new
/// file gets a moment to finish.
const OPEN_AGAIN: Duration = Duration::from_secs(2);

/// Opens the launcher and waits until its window shows, so the installer closes
/// with no gap between the two. With the game look's version it opens that version's
/// new installation (`look.rs`).
/// Once more when no window came: Windows or an antivirus may still have been looking at
/// the new file, and a slow start comes forward at the second. `Err` is [`open_and_wait`]'s.
pub fn open_launcher(plan: &Plan) -> Result<(), u32> {
    let exe = Path::new(&plan.program_dir).join(LAUNCHER_EXE);
    let mut code = 0;
    for again in [false, true] {
        if again {
            std::thread::sleep(OPEN_AGAIN);
        }
        match open_and_wait(&plan.program_dir, plan.open_link.as_deref().as_slice()) {
            Ok(()) => return Ok(()),
            // One already open came forward and shows no window of its own.
            Err(_) if sys::other_launcher_window_open(&exe, 0) => return Ok(()),
            Err(number) => code = number,
        }
        crate::log::line(&format!("open err={code}"));
    }
    Err(code)
}

/// Opens the launcher in `dir` with `args` and waits for its window.
/// `Err` holds why none came: Windows' number when it did not start, its exit code when
/// it closed again, 0 when it runs without one.
pub fn open_and_wait(dir: &str, args: &[&str]) -> Result<(), u32> {
    let mut command = Command::new(Path::new(dir).join(LAUNCHER_EXE));
    command.current_dir(dir).args(args);
    match command.spawn() {
        Ok(mut child) => {
            if sys::wait_for_window(child.id(), Duration::from_secs(30)) {
                return Ok(());
            }
            let ended = child.try_wait().ok().flatten().and_then(|s| s.code());
            Err(ended.unwrap_or(0) as u32)
        }
        Err(e) => Err(crate::moved::number(&e).unwrap_or(0)),
    }
}

/// Opens the launcher installed in `dir` as it is. An open one comes forward (it
/// lets only one of itself run), so this does not wait for a new window.
pub fn open_installed(dir: &str) -> bool {
    Command::new(Path::new(dir).join(LAUNCHER_EXE))
        .current_dir(dir)
        .spawn()
        .is_ok()
}

/// What comes after the package: the desktop icon as chosen, the data folder's
/// pointer, the choices and the start with Windows.
pub fn finish(plan: &Plan) -> Result<(), Failure> {
    drop_desktop_icon(plan);
    write_choices(plan)?;
    start_with_windows(plan);
    Ok(())
}

/// The start with Windows, asked for: the player's own `Run` value, so it
/// works from the next sign-in even before the launcher's first start. Not a
/// failure when Windows refuses: the launcher writes it again at that start, from
/// the choices file.
fn start_with_windows(plan: &Plan) {
    if plan.autostart
        && let Some(command) = choices::run_command(&plan.program_dir)
    {
        let _ = sys::set_run_value(choices::RUN_VALUE, &command);
    }
}

/// Installs as planned, without a window. The launcher opens only if the plan says so.
pub fn install(plan: &Plan) -> Result<(), Failure> {
    start_package(plan)?.wait()?;
    finish(plan)?;
    if plan.run {
        let _ = open_launcher(plan);
    }
    Ok(())
}
