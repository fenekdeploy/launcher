//! Disk staging for verified desktop update packages and one-shot tray restart
//! markers (`DATA_ROOT/updates/`).
//!
//! Keeping the downloaded payload on disk instead of in RAM (`Vec<u8>`) avoids
//! holding 60–100 MB in memory while the launcher idles in the tray and lets a
//! ready update survive a forced shutdown or busy exit without re-downloading.
//! Before installation, `tauri-plugin-updater` still re-verifies the minisign
//! signature of the bytes read back from disk.

use std::path::{Path, PathBuf};

const DIR: &str = "updates";
const PREFIX: &str = "staged-";
const SUFFIX: &str = ".pkg";
const TRAY_MARKER: &str = "start-in-tray";
const SHOWN_MARKER: &str = "start-shown";

/// A version as it may safely name a staged update file: a digit first, then
/// ASCII alphanumerics and `.`, `+`, `-`, with no `..`.
pub fn plain_version(version: &str) -> bool {
    (1..=40).contains(&version.len())
        && version.bytes().next().is_some_and(|b| b.is_ascii_digit())
        && version
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || b".+-".contains(&b))
        && !version.contains("..")
}

/// Path to the staged package for `version`: `updates/staged-<version>.pkg`.
pub fn package_path(root: &Path, version: &str) -> Option<PathBuf> {
    plain_version(version).then(|| root.join(DIR).join(format!("{PREFIX}{version}{SUFFIX}")))
}

/// Atomically writes `bytes` for `version` and removes any older staged package.
pub fn keep(root: &Path, version: &str, bytes: &[u8]) -> std::io::Result<PathBuf> {
    let path = package_path(root, version)
        .ok_or_else(|| std::io::Error::new(std::io::ErrorKind::InvalidInput, "not a version"))?;
    forget(root);
    let dir = root.join(DIR);
    std::fs::create_dir_all(&dir)?;
    let part = path.with_extension("pkg.part");
    {
        use std::io::Write as _;
        let mut file = std::fs::File::create(&part)?;
        file.write_all(bytes)?;
        // On disk before the rename, so a crash never leaves a short package by the
        // final name.
        file.sync_all()?;
    }
    std::fs::rename(&part, &path)?;
    Ok(path)
}

/// The version of a staged desktop package waiting on disk, if any.
pub fn kept(root: &Path) -> Option<String> {
    let entries = std::fs::read_dir(root.join(DIR)).ok()?;
    entries.flatten().find_map(|entry| {
        let name = entry.file_name();
        let version = name
            .to_str()?
            .strip_prefix(PREFIX)?
            .strip_suffix(SUFFIX)?
            .to_owned();
        (plain_version(&version) && entry.file_type().is_ok_and(|t| t.is_file())).then_some(version)
    })
}

/// Reads the staged package bytes for `version` from disk.
pub fn read(root: &Path, version: &str) -> std::io::Result<Vec<u8>> {
    let path = package_path(root, version)
        .ok_or_else(|| std::io::Error::new(std::io::ErrorKind::InvalidInput, "not a version"))?;
    std::fs::read(path)
}

/// Removes partial downloads and any staged package matching the now-running
/// `running` version. A staged package for a different version stays so the
/// next check can promote it to `Phase::Ready` without re-downloading.
pub fn tidy(root: &Path, running: &str) {
    if let Ok(entries) = std::fs::read_dir(root.join(DIR)) {
        let installed = format!("{PREFIX}{running}{SUFFIX}");
        for entry in entries.flatten() {
            let name = entry.file_name();
            let name = name.to_string_lossy();
            if name.starts_with(PREFIX)
                && (name.ends_with(".pkg.part") || *name == installed)
                && entry.file_type().is_ok_and(|t| t.is_file())
            {
                let _ = std::fs::remove_file(entry.path());
            }
        }
    }
    #[cfg(windows)]
    clean_updating_splashes();
}

/// Removes all staged packages and partial downloads.
pub fn forget(root: &Path) {
    let Ok(entries) = std::fs::read_dir(root.join(DIR)) else {
        return;
    };
    for entry in entries.flatten() {
        let name = entry.file_name();
        let name = name.to_string_lossy();
        if name.starts_with(PREFIX)
            && (name.ends_with(SUFFIX) || name.ends_with(".pkg.part"))
            && entry.file_type().is_ok_and(|t| t.is_file())
        {
            let _ = std::fs::remove_file(entry.path());
        }
    }
}

/// How long after the mark a start may still be the tray restart it was made for.
const TRAY_MARK_FOR: std::time::Duration = std::time::Duration::from_secs(10 * 60);

/// Marks the next start of `version` as a silent tray restart after a background
/// close-to-tray update.
pub fn mark_start_in_tray(root: &Path, version: &str) {
    if !plain_version(version) {
        return;
    }
    let dir = root.join(DIR);
    let _ = std::fs::create_dir_all(&dir);
    let _ = std::fs::write(dir.join(TRAY_MARKER), version.as_bytes());
}

/// Marks that the next start, a restart the player asked for, shows its window: the
/// restart passes this start's arguments on, `--background` of a start with the system too.
pub fn mark_start_shown(root: &Path) {
    let dir = root.join(DIR);
    let _ = std::fs::create_dir_all(&dir);
    let _ = std::fs::write(dir.join(SHOWN_MARKER), b"");
}

/// Consumes the one-shot `start-shown` marker: true when it is recent.
pub fn take_start_shown(root: &Path) -> bool {
    let marker = root.join(DIR).join(SHOWN_MARKER);
    let fresh = std::fs::metadata(&marker)
        .and_then(|m| m.modified())
        .ok()
        .and_then(|at| at.elapsed().ok())
        .is_some_and(|age| age <= TRAY_MARK_FOR);
    let _ = std::fs::remove_file(&marker);
    fresh
}

/// Consumes the one-shot `start-in-tray` marker: true only when the running version is
/// the one the marker was made for and it is recent. After an install that failed, the
/// next start is the old version or comes much later, and opens its window as usual.
pub fn take_start_in_tray(root: &Path, running: &str) -> bool {
    let marker = root.join(DIR).join(TRAY_MARKER);
    if !marker.is_file() {
        return false;
    }
    let fresh = std::fs::metadata(&marker)
        .and_then(|m| m.modified())
        .ok()
        .and_then(|at| at.elapsed().ok())
        .is_some_and(|age| age <= TRAY_MARK_FOR);
    let ours = std::fs::read(&marker).is_ok_and(|text| text == running.as_bytes());
    let _ = std::fs::remove_file(&marker);
    fresh && ours
}

/// Removes the marker when the install it was made for did not happen.
pub fn drop_start_in_tray(root: &Path) {
    let _ = std::fs::remove_file(root.join(DIR).join(TRAY_MARKER));
}

/// Best-effort cleanup of what a previous Windows update left in `%TEMP%`: the
/// updating splash's copies (`fenek-updating-<pid>.exe`) and the packages it ran
/// (`fenek-update-<pid>.exe`), by those exact names only: another program's
/// `fenek-update-backup.exe` stays.
#[cfg(windows)]
fn clean_updating_splashes() {
    let Ok(entries) = std::fs::read_dir(std::env::temp_dir()) else {
        return;
    };
    for entry in entries.flatten() {
        if left_by_an_update(&entry.file_name().to_string_lossy())
            && entry.file_type().is_ok_and(|t| t.is_file())
        {
            let _ = std::fs::remove_file(entry.path());
        }
    }
}

/// A name [`hand_to_updating_splash`] gives its files: a prefix, a process number, `.exe`,
/// or the splash's word about a package that stopped ([`why_not`]), `.why`.
#[cfg_attr(not(windows), allow(dead_code))]
fn left_by_an_update(name: &str) -> bool {
    ["fenek-updating-", "fenek-update-"].iter().any(|prefix| {
        name.strip_prefix(prefix)
            .and_then(|rest| rest.strip_suffix(".exe").or(rest.strip_suffix(".why")))
            .is_some_and(|pid| {
                (1..=10).contains(&pid.len()) && pid.bytes().all(|b| b.is_ascii_digit())
            })
    })
}

/// Why the update the launcher `pid` handed over is not there, as a word of
/// [`crate::stats::usage::UPDATE_FAILS`]. The splash leaves the package's exit code, or a
/// word of its own, beside the package (`crates/setup/src/win/updating.rs`); nothing there
/// means the work was cut short (Windows shutting down) or went through the updater.
pub fn why_not(pid: u32) -> &'static str {
    use std::io::Read as _;
    let mut word = String::new();
    let file = std::env::temp_dir().join(format!("fenek-update-{pid}.why"));
    if let Ok(file) = std::fs::File::open(file) {
        let _ = file.take(16).read_to_string(&mut word);
    }
    fail_word(&word)
}

/// The package's own exit codes are `src-tauri/nsis/hooks.nsh`'s.
fn fail_word(left: &str) -> &'static str {
    match left {
        "" => "cut",
        "101" => "write",
        "102" => "place",
        "start" => "start",
        "copy" => "copy",
        "hung" => "hung",
        _ => "other",
    }
}

/// What an updated launcher does once its update is in.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum After {
    /// "Restart now": it opens, and the card shows meanwhile.
    Open,
    /// The player closed it: it stays closed.
    Closed,
    /// It sat in the tray: it goes back there.
    Tray,
}

/// The file the splash holds in the temporary folder while an update goes in behind a
/// closed window.
#[cfg(windows)]
const WAIT_FILE: &str = "fenek-updating.wait";

/// At the launcher's start on Windows, before its window: `true` when its own update is
/// going in behind a closed window. The package would close this launcher in the middle, so
/// it ends instead; the splash, told here, shows its card and opens the new launcher.
#[cfg(windows)]
pub fn waits_for_its_update() -> bool {
    super::installed_here()
        && tell_splash(
            &std::env::temp_dir().join(WAIT_FILE),
            &start_word(std::env::args_os()),
            crate::autostart::in_background(
                std::env::args_os().map(|arg| arg.to_string_lossy().into_owned()),
            ),
        )
}

/// How this launcher was started, for the splash to open the new one the same way: `open`
/// and its arguments, each on a line (a link, an installation, the tray at sign-in). Ones
/// the splash would not take are left out.
#[cfg(windows)]
fn start_word(args: impl Iterator<Item = std::ffi::OsString>) -> String {
    const MAX_WORD: usize = 4096;
    let mut word = "open".to_owned();
    for arg in args.skip(1) {
        match arg.to_str() {
            Some(arg) if !arg.chars().any(char::is_control) => {
                word.push('\n');
                word.push_str(arg);
            }
            _ => return "open".to_owned(),
        }
    }
    if word.len() > MAX_WORD {
        return "open".to_owned();
    }
    word
}

/// Whether a splash holds `file`. Its file goes with its process, but a power cut leaves it
/// on the disk: with nobody behind it, it is removed here, or the launcher would end at
/// every start, after a reinstall too. An antivirus may hold such a file for a moment, so
/// it is tried for a second.
#[cfg(windows)]
fn splash_holds(file: &Path) -> bool {
    use std::os::windows::fs::OpenOptionsExt as _;
    const ERROR_SHARING_VIOLATION: i32 = 32;
    for again in 0..10 {
        if again > 0 {
            std::thread::sleep(std::time::Duration::from_millis(100));
        }
        // Shared with nobody, so it opens only when nobody else has it open.
        match std::fs::File::options()
            .write(true)
            .share_mode(0)
            .open(file)
        {
            Ok(left) => {
                drop(left);
                let _ = std::fs::remove_file(file);
                return false;
            }
            Err(e) if e.raw_os_error() == Some(ERROR_SHARING_VIOLATION) => {}
            Err(_) => return false,
        }
    }
    true
}

/// Leaves `word` in `file` when a splash holds it open.
///
/// The splash reads the word and lets go under the file's lock, and leaves `over` there: a
/// launcher that comes that late is not waited for and starts as usual. `quiet` is a start
/// with the computer: it does not take back what the player asked for.
#[cfg(windows)]
fn tell_splash(file: &Path, word: &str, quiet: bool) -> bool {
    use std::io::{Read as _, Seek as _, SeekFrom, Write as _};
    if !splash_holds(file) {
        return false;
    }
    let tell = || -> std::io::Result<bool> {
        let mut file = std::fs::File::options().read(true).write(true).open(file)?;
        file.lock()?;
        let mut there = Vec::new();
        (&mut file).take(256).read_to_end(&mut there)?;
        if there == b"over" {
            return Ok(false);
        }
        if there.is_empty() || !quiet {
            file.set_len(0)?;
            file.seek(SeekFrom::Start(0))?;
            file.write_all(word.as_bytes())?;
        }
        Ok(true)
    };
    tell().unwrap_or(false)
}

/// "Restart now" on Windows, and an install at close: hands the verified package to our updating splash
/// (`crates/setup`, copied to `%TEMP%` so `launcher-uninstall.exe` in `$INSTDIR` is
/// never locked), which shows the Workbench card and runs the package itself, silently
/// (`/S /UPDATE /R`), once this launcher has closed. The player sees one installer
/// process, not the splash beside a second installer started by the updater. An install
/// behind a closed window shows no card unless the player opens the launcher meanwhile
/// ([`waits_for_its_update`]).
///
/// `false` when the splash cannot take it: a build without `launcher-uninstall.exe`, a
/// package that is no Windows program, a temporary folder the splash would refuse, or a
/// splash that ended at once (it refused its arguments). The caller then installs
/// through the updater as before. On `true` the caller exits.
#[cfg(windows)]
pub fn hand_to_updating_splash(
    package: &[u8],
    version: &str,
    language: &str,
    dark: Option<bool>,
    after: After,
) -> bool {
    if !plain_version(version) || !package.starts_with(b"MZ") {
        return false;
    }
    let Ok(exe) = std::env::current_exe() else {
        return false;
    };
    let Some(dir) = exe.parent() else {
        return false;
    };
    let source = dir.join("launcher-uninstall.exe");
    if !source.is_file() {
        return false;
    }
    let pid = std::process::id();
    let temp = std::env::temp_dir();
    let splash = temp.join(format!("fenek-updating-{pid}.exe"));
    let package_file = temp.join(format!("fenek-update-{pid}.exe"));
    // What the splash accepts (`crates/setup/src/args.rs`): checked here, so a refusal
    // there never leaves the player with no launcher and no update.
    let (Some(package_arg), Some(launcher_arg)) = (
        splash_path(&package_file),
        splash_path(&exe).filter(|_| exe.file_name().is_some_and(|n| n == "launcher.exe")),
    ) else {
        return false;
    };
    let written = std::fs::read(&source).is_ok_and(|bytes| write_new(&splash, &bytes).is_ok())
        && write_new(&package_file, package).is_ok();
    let gone = || {
        let _ = std::fs::remove_file(&splash);
        let _ = std::fs::remove_file(&package_file);
    };
    if !written {
        gone();
        return false;
    }
    let mut cmd = std::process::Command::new(&splash);
    crate::lifecycle::child::no_window(&mut cmd);
    cmd.arg("--updating")
        .arg(format!("--pid={pid}"))
        .arg(format!("--version={version}"))
        .arg(format!("--package={package_arg}"))
        .arg(format!("--launcher={launcher_arg}"));
    if !language.is_empty() {
        cmd.arg(format!("--lang={language}"));
    }
    if let Some(is_dark) = dark {
        cmd.arg(if is_dark {
            "--theme=dark"
        } else {
            "--theme=light"
        });
    }
    match after {
        After::Open => {}
        After::Closed => {
            cmd.arg("--behind=closed");
        }
        After::Tray => {
            cmd.arg("--behind=tray");
        }
    }
    cmd.stdin(std::process::Stdio::null())
        .stdout(std::process::Stdio::null())
        .stderr(std::process::Stdio::null());
    let Ok(mut child) = cmd.spawn() else {
        gone();
        return false;
    };
    // A splash that took its arguments waits for this process; one that refused them
    // ends at once.
    for _ in 0..15 {
        std::thread::sleep(std::time::Duration::from_millis(100));
        if !matches!(child.try_wait(), Ok(None)) {
            gone();
            return false;
        }
    }
    true
}

/// Whether [`hand_to_updating_splash`] can be used at all: this program is
/// `launcher.exe` at a path the splash takes, with `launcher-uninstall.exe` beside it.
#[cfg(windows)]
pub fn splash_available() -> bool {
    std::env::current_exe().is_ok_and(|exe| {
        exe.file_name().is_some_and(|n| n == "launcher.exe")
            && splash_path(&exe).is_some()
            && exe
                .parent()
                .is_some_and(|dir| dir.join("launcher-uninstall.exe").is_file())
    })
}

#[cfg(not(windows))]
pub fn splash_available() -> bool {
    false
}

/// A path as the splash takes it: plain absolute (`C:\...`), no `/`, no `.` or `..`,
/// at most 1024 bytes.
#[cfg(windows)]
fn splash_path(path: &Path) -> Option<String> {
    let text = path.to_str()?;
    let bytes = text.as_bytes();
    (bytes.len() > 3
        && bytes.len() <= 1024
        && bytes[0].is_ascii_alphabetic()
        && bytes[1] == b':'
        && bytes[2] == b'\\'
        && !text.contains('/')
        && !text.chars().any(char::is_control)
        && !text.split('\\').any(|part| part == ".." || part == "."))
    .then(|| text.to_owned())
}

/// Writes a file that must not exist yet, so a file someone placed under the same
/// name is never run in place of the verified package.
#[cfg(windows)]
fn write_new(path: &Path, bytes: &[u8]) -> std::io::Result<()> {
    use std::io::Write as _;
    let _ = std::fs::remove_file(path);
    let mut file = std::fs::File::options()
        .write(true)
        .create_new(true)
        .open(path)?;
    file.write_all(bytes)?;
    file.sync_all()
}

#[cfg(not(windows))]
pub fn hand_to_updating_splash(
    _package: &[u8],
    _version: &str,
    _language: &str,
    _dark: Option<bool>,
    _after: After,
) -> bool {
    false
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn staged_package_persists_until_its_version_runs() {
        let root = tempfile::tempdir().unwrap();
        assert_eq!(kept(root.path()), None);
        let path = keep(root.path(), "1.6.0", b"payload").unwrap();
        std::fs::write(root.path().join("updates/staged-1.7.0.pkg.part"), b"half").unwrap();

        // Starting the old version keeps the staged package and cleans partial downloads.
        tidy(root.path(), "1.5.0");
        assert!(path.is_file());
        assert_eq!(kept(root.path()).as_deref(), Some("1.6.0"));
        assert_eq!(read(root.path(), "1.6.0").unwrap(), b"payload");

        // Starting the updated version removes its staged package.
        tidy(root.path(), "1.6.0");
        assert!(!path.exists());
        assert_eq!(kept(root.path()), None);
    }

    #[cfg(windows)]
    #[test]
    fn a_wait_file_an_antivirus_holds_does_not_stop_the_launcher() {
        let root = tempfile::tempdir().unwrap();
        let file = root.path().join("left.wait");
        std::fs::write(&file, "open").unwrap();
        let held = std::fs::File::open(&file).unwrap();
        let lets_go = std::thread::spawn(move || {
            std::thread::sleep(std::time::Duration::from_millis(250));
            drop(held);
        });
        assert!(!tell_splash(&file, "open", false));
        assert!(!file.exists());
        lets_go.join().unwrap();
    }

    #[cfg(windows)]
    #[test]
    fn a_start_is_told_with_its_arguments() {
        let word = |args: &[&str]| start_word(args.iter().map(Into::into));
        assert_eq!(word(&["launcher"]), "open");
        assert_eq!(word(&["launcher", "--a", "b c"]), "open\n--a\nb c");
        assert_eq!(word(&["launcher", "a\nb"]), "open");
        assert_eq!(word(&["launcher", &"a".repeat(5000)]), "open");
    }

    #[cfg(windows)]
    #[test]
    fn a_wait_file_left_by_a_power_cut_does_not_stop_the_launcher() {
        use std::os::windows::fs::OpenOptionsExt as _;
        let root = tempfile::tempdir().unwrap();
        let file = root.path().join("left.wait");
        assert!(!tell_splash(&file, "open", false));

        // Nobody holds it: it goes, and the launcher starts.
        for left in ["", "open"] {
            std::fs::write(&file, left).unwrap();
            assert!(!tell_splash(&file, "open", false));
            assert!(!file.exists());
        }

        // A splash at work, as `crates/setup/src/win/updating.rs` holds it.
        let held = std::fs::File::options()
            .read(true)
            .write(true)
            .create(true)
            .truncate(true)
            .custom_flags(0x0400_0000)
            .open(&file)
            .unwrap();
        let word = start_word(
            ["launcher", "fenek://mod/sodium"]
                .map(Into::into)
                .into_iter(),
        );
        assert!(tell_splash(&file, "open\n--background", true));
        assert!(tell_splash(&file, &word, false));
        assert!(tell_splash(&file, "open\n--background", true));
        assert_eq!(std::fs::read(&file).unwrap(), b"open\nfenek://mod/sodium");
        std::fs::write(&file, "over").unwrap();
        assert!(!tell_splash(&file, "open", false));
        drop(held);
        assert!(!file.exists());
    }

    #[test]
    fn start_shown_marker_is_one_shot() {
        let root = tempfile::tempdir().unwrap();
        assert!(!take_start_shown(root.path()));
        mark_start_shown(root.path());
        assert!(take_start_shown(root.path()));
        assert!(!take_start_shown(root.path()));
    }

    #[test]
    fn start_in_tray_marker_is_one_shot() {
        let root = tempfile::tempdir().unwrap();
        assert!(!take_start_in_tray(root.path(), "1.6.0"));
        mark_start_in_tray(root.path(), "1.6.0");
        assert!(take_start_in_tray(root.path(), "1.6.0"));
        assert!(!take_start_in_tray(root.path(), "1.6.0"));
    }

    #[test]
    fn a_failed_install_starts_with_its_window() {
        let root = tempfile::tempdir().unwrap();
        // The old version starts again: the install did not happen.
        mark_start_in_tray(root.path(), "1.6.0");
        assert!(!take_start_in_tray(root.path(), "1.5.0"));
        assert!(!root.path().join("updates/start-in-tray").exists());
        // A stale mark from long ago is not honoured.
        mark_start_in_tray(root.path(), "1.6.0");
        let old = std::time::SystemTime::now() - TRAY_MARK_FOR * 2;
        std::fs::File::options()
            .write(true)
            .open(root.path().join("updates/start-in-tray"))
            .unwrap()
            .set_modified(old)
            .unwrap();
        assert!(!take_start_in_tray(root.path(), "1.6.0"));
        // A junk version is never written.
        mark_start_in_tray(root.path(), "../x");
        assert!(!root.path().join("updates/start-in-tray").exists());
        mark_start_in_tray(root.path(), "1.6.0");
        drop_start_in_tray(root.path());
        assert!(!take_start_in_tray(root.path(), "1.6.0"));
    }

    #[test]
    fn only_the_updates_own_temporary_files_are_cleaned() {
        for ours in [
            "fenek-updating-1234.exe",
            "fenek-update-7.exe",
            "fenek-update-7.why",
        ] {
            assert!(left_by_an_update(ours), "{ours}");
        }
        for other in [
            "fenek-update-backup.exe",
            "fenek-update-.exe",
            "fenek-update-12.exe.bak",
            "fenek-updating-12345678901.exe",
            "fenek-update-1 2.exe",
            "other-update-12.exe",
            "fenek-updating.wait",
        ] {
            assert!(!left_by_an_update(other), "{other}");
        }
    }

    #[test]
    fn a_stopped_package_is_counted_by_a_known_word() {
        for left in ["", "101", "102", "2", "start", "copy", "-1", "junk\0"] {
            let word = fail_word(left);
            assert!(
                crate::stats::usage::UPDATE_FAILS.contains(&word),
                "{left}: {word}"
            );
        }
        assert_eq!(fail_word("101"), "write");
        assert_eq!(fail_word("2"), "other");
        // Nothing left by a process that never was.
        assert_eq!(why_not(0), "cut");
        // The package's codes are the ones named here.
        let hooks = include_str!("../../nsis/hooks.nsh");
        for code in ["LAUNCHER_EXIT_WRITE 101", "LAUNCHER_EXIT_PLACE 102"] {
            assert!(hooks.contains(code), "{code}");
        }
    }

    #[test]
    fn rejects_path_traversal_versions() {
        let root = tempfile::tempdir().unwrap();
        for bad in ["", "v1.0.0", "../1.0.0", "1..2", "1/2", "1.0 2"] {
            assert!(package_path(root.path(), bad).is_none(), "{bad:?}");
            assert!(keep(root.path(), bad, b"x").is_err(), "{bad:?}");
        }
    }
}
