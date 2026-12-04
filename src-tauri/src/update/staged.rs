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

/// Best-effort cleanup of `%TEMP%\fenek-updating-*.exe` copies left behind by
/// the Windows updating splash after a previous update.
#[cfg(windows)]
fn clean_updating_splashes() {
    let Ok(entries) = std::fs::read_dir(std::env::temp_dir()) else {
        return;
    };
    for entry in entries.flatten() {
        let name = entry.file_name();
        let name = name.to_string_lossy();
        if name.starts_with("fenek-updating-") && name.ends_with(".exe") {
            let _ = std::fs::remove_file(entry.path());
        }
    }
}

/// Best-effort launch of our branded native Win32 updating splash (`crates/setup`)
/// copied to `%TEMP%` so `launcher-uninstall.exe` in `$INSTDIR` is never locked while
/// NSIS silently replaces files (`/S /UPDATE /R`). Failure never blocks the update.
#[cfg(windows)]
pub fn spawn_windows_updating_splash(version: &str, language: &str, dark: Option<bool>) {
    if !plain_version(version) {
        return;
    }
    let Ok(exe) = std::env::current_exe() else {
        return;
    };
    let Some(dir) = exe.parent() else {
        return;
    };
    let source = dir.join("launcher-uninstall.exe");
    if !source.is_file() {
        return;
    }
    let pid = std::process::id();
    let dest = std::env::temp_dir().join(format!("fenek-updating-{pid}.exe"));
    if std::fs::copy(&source, &dest).is_err() {
        return;
    }
    let mut cmd = std::process::Command::new(&dest);
    crate::lifecycle::child::no_window(&mut cmd);
    cmd.arg("--updating")
        .arg(format!("--pid={pid}"))
        .arg(format!("--version={version}"));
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
    let _ = cmd.spawn();
}

#[cfg(not(windows))]
pub fn spawn_windows_updating_splash(_version: &str, _language: &str, _dark: Option<bool>) {}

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
    fn rejects_path_traversal_versions() {
        let root = tempfile::tempdir().unwrap();
        for bad in ["", "v1.0.0", "../1.0.0", "1..2", "1/2", "1.0 2"] {
            assert!(package_path(root.path(), bad).is_none(), "{bad:?}");
            assert!(keep(root.path(), bad, b"x").is_err(), "{bad:?}");
        }
    }
}
