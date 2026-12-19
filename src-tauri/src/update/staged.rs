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

/// A name [`hand_to_updating_splash`] gives its files: a prefix, a process number, `.exe`.
#[cfg_attr(not(windows), allow(dead_code))]
fn left_by_an_update(name: &str) -> bool {
    ["fenek-updating-", "fenek-update-"].iter().any(|prefix| {
        name.strip_prefix(prefix)
            .and_then(|rest| rest.strip_suffix(".exe"))
            .is_some_and(|pid| {
                (1..=10).contains(&pid.len()) && pid.bytes().all(|b| b.is_ascii_digit())
            })
    })
}

/// "Restart now" on Windows: hands the verified package to our updating splash
/// (`crates/setup`, copied to `%TEMP%` so `launcher-uninstall.exe` in `$INSTDIR` is
/// never locked), which shows the Workbench card and runs the package itself, silently
/// (`/S /UPDATE /R`), once this launcher has closed. The player sees one installer
/// process, not the splash beside a second installer started by the updater.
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
        for ours in ["fenek-updating-1234.exe", "fenek-update-7.exe"] {
            assert!(left_by_an_update(ours), "{ours}");
        }
        for other in [
            "fenek-update-backup.exe",
            "fenek-update-.exe",
            "fenek-update-12.exe.bak",
            "fenek-updating-12345678901.exe",
            "fenek-update-1 2.exe",
            "other-update-12.exe",
        ] {
            assert!(!left_by_an_update(other), "{other}");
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
