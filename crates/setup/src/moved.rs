//! Updating a launcher copy that is not the installed one (moved by hand, or a portable
//! copy) in its own folder (`win::updating`). The package would install into the folder
//! the registry names, so it is not run: its new programs are taken out of it
//! ([`crate::nsis`]) and put in place of the copy's own, each old one kept beside as
//! `<name>.old` until the new launcher opens. The registry, shortcuts and the uninstall
//! entry stay as they are: they belong to the installed launcher, or to none.

use std::fs;
use std::io;
use std::path::{Path, PathBuf};

use crate::nsis;
use crate::plan::LAUNCHER_EXE;

/// The launcher's uninstaller, replaced too when the copy has one beside it.
pub const UNINSTALLER: &str = "launcher-uninstall.exe";
/// What an old program is renamed to while the new one is tried.
const OLD: &str = ".old";
/// Tries at a folder name of our own for the files taken out.
const TRIES: u32 = 20;

/// Whether `dir` holds the launcher: `launcher.exe` alone may be another program's, so
/// our uninstaller is beside it, or `dir` is the folder the registry names (a package
/// built without our uninstaller).
pub fn is_ours(dir: &Path, installed: Option<&str>) -> bool {
    let named = || {
        let norm = |p: &str| crate::winpath::normalize(p).ok();
        installed
            .and_then(norm)
            .zip(dir.to_str().and_then(norm))
            .is_some_and(|(a, b)| crate::winpath::same(&a, &b))
    };
    dir.join(LAUNCHER_EXE).is_file() && (dir.join(UNINSTALLER).is_file() || named())
}

/// The programs swapped: each new one in place, and where its old one waits.
#[derive(Debug)]
pub struct Swapped {
    done: Vec<(PathBuf, PathBuf)>,
}

impl Swapped {
    /// The new launcher opened: the old programs go. One still running (the old
    /// launcher, if it never ended) stays and is removed at the next update.
    pub fn finish(self) {
        for (_, old) in &self.done {
            let _ = fs::remove_file(old);
        }
    }

    /// The new launcher failed: every old program comes back in its place.
    pub fn undo(self) -> io::Result<()> {
        let mut result = Ok(());
        for (path, old) in self.done.iter().rev() {
            let back = fs::remove_file(path).and_then(|()| fs::rename(old, path));
            if back.is_err() {
                result = back;
            }
        }
        result
    }
}

/// `<name>.old` beside `path`.
fn old_of(path: &Path) -> Option<PathBuf> {
    let mut name = path.file_name()?.to_os_string();
    name.push(OLD);
    Some(path.with_file_name(name))
}

/// A new empty folder of ours in `dir`, on the same drive, so a rename moves a file.
fn staging(dir: &Path) -> io::Result<PathBuf> {
    let mut last = io::Error::other("no folder");
    for k in 0..TRIES {
        let path = dir.join(format!(".fenek-update-{}-{k}", std::process::id()));
        match fs::create_dir(&path) {
            Ok(()) => return Ok(path),
            Err(e) => last = e,
        }
    }
    Err(last)
}

/// Puts each new program (`from`) in place of its old one (`to`), the old one kept as
/// `<to>.old`; on any failure every program swapped so far comes back.
fn swap(pairs: &[(PathBuf, PathBuf)]) -> io::Result<Swapped> {
    let mut swapped = Swapped { done: Vec::new() };
    for (from, to) in pairs {
        let step = || -> io::Result<PathBuf> {
            let old = old_of(to).ok_or_else(|| io::Error::other("name"))?;
            // One left by an earlier update; a plain file only.
            if fs::symlink_metadata(&old).is_ok_and(|m| m.is_file()) {
                fs::remove_file(&old)?;
            }
            fs::rename(to, &old)?;
            if let Err(e) = fs::rename(from, to) {
                let _ = fs::rename(&old, to);
                return Err(e);
            }
            Ok(old)
        };
        match step() {
            Ok(old) => swapped.done.push((to.clone(), old)),
            Err(e) => {
                let _ = swapped.undo();
                return Err(e);
            }
        }
    }
    Ok(swapped)
}

/// Updates the copy whose launcher is `exe` (a real path, links resolved) from
/// `package`, the launcher's checked update. The launcher keeps its own file name;
/// the uninstaller is replaced only when the copy has one.
pub fn update(package: &Path, exe: &Path) -> Result<Swapped, String> {
    let dir = exe.parent().ok_or("no folder")?;
    if !fs::symlink_metadata(exe).is_ok_and(|m| m.is_file()) {
        return Err("no launcher".into());
    }
    let staged = staging(dir).map_err(|e| format!("staging: {}", e.kind()))?;
    let result = (|| {
        nsis::extract(package, &[LAUNCHER_EXE, UNINSTALLER], &staged)
            .map_err(|e| format!("unpack: {e}"))?;
        let mut pairs = vec![(staged.join(LAUNCHER_EXE), exe.to_path_buf())];
        let uninstaller = dir.join(UNINSTALLER);
        if fs::symlink_metadata(&uninstaller).is_ok_and(|m| m.is_file()) {
            pairs.push((staged.join(UNINSTALLER), uninstaller));
        }
        swap(&pairs).map_err(|e| format!("swap: {}", e.kind()))
    })();
    let _ = fs::remove_dir_all(&staged);
    result
}

#[cfg(test)]
mod tests {
    use super::*;

    fn folder(name: &str) -> PathBuf {
        let dir = std::env::temp_dir().join(format!("fenek-moved-{name}-{}", std::process::id()));
        let _ = fs::remove_dir_all(&dir);
        fs::create_dir_all(&dir).unwrap();
        dir
    }

    #[test]
    fn swaps_keeps_the_old_until_finished_and_undoes() {
        let dir = folder("swap");
        let (a, b) = (dir.join("Fenek.exe"), dir.join(UNINSTALLER));
        fs::write(&a, "old a").unwrap();
        fs::write(&b, "old b").unwrap();
        // A leftover of an earlier update is replaced.
        fs::write(dir.join("Fenek.exe.old"), "older").unwrap();
        let (na, nb) = (dir.join("new-a"), dir.join("new-b"));
        fs::write(&na, "new a").unwrap();
        fs::write(&nb, "new b").unwrap();
        let swapped = swap(&[(na.clone(), a.clone()), (nb.clone(), b.clone())]).unwrap();
        assert_eq!(fs::read_to_string(&a).unwrap(), "new a");
        assert_eq!(
            fs::read_to_string(dir.join("Fenek.exe.old")).unwrap(),
            "old a"
        );
        swapped.undo().unwrap();
        assert_eq!(fs::read_to_string(&a).unwrap(), "old a");
        assert_eq!(fs::read_to_string(&b).unwrap(), "old b");
        assert!(!dir.join("Fenek.exe.old").exists());

        fs::write(&na, "new a").unwrap();
        fs::write(&nb, "new b").unwrap();
        swap(&[(na, a.clone()), (nb, b.clone())]).unwrap().finish();
        assert_eq!(fs::read_to_string(&a).unwrap(), "new a");
        assert_eq!(fs::read_to_string(&b).unwrap(), "new b");
        let mut left: Vec<_> = fs::read_dir(&dir)
            .unwrap()
            .map(|e| e.unwrap().file_name())
            .collect();
        left.sort();
        assert_eq!(left, ["Fenek.exe", UNINSTALLER]);
        let _ = fs::remove_dir_all(dir);
    }

    #[test]
    fn another_programs_launcher_exe_does_not_make_its_folder_ours() {
        let dir = folder("theirs");
        fs::write(dir.join(LAUNCHER_EXE), "theirs").unwrap();
        fs::write(dir.join("uninstall.exe"), "theirs").unwrap();
        assert!(!is_ours(&dir, None));
        assert!(!is_ours(&dir, Some(r"D:\Elsewhere")));
        #[cfg(windows)]
        assert!(is_ours(&dir, dir.to_str()));
        fs::write(dir.join(UNINSTALLER), "ours").unwrap();
        assert!(is_ours(&dir, None));
        fs::remove_file(dir.join(LAUNCHER_EXE)).unwrap();
        assert!(!is_ours(&dir, None));
        let _ = fs::remove_dir_all(dir);
    }

    #[test]
    fn a_failed_step_puts_back_what_was_swapped() {
        let dir = folder("fail");
        let (a, b) = (dir.join(LAUNCHER_EXE), dir.join(UNINSTALLER));
        fs::write(&a, "old a").unwrap();
        fs::write(&b, "old b").unwrap();
        let na = dir.join("new-a");
        fs::write(&na, "new a").unwrap();
        // The second new program is not there.
        assert!(swap(&[(na, a.clone()), (dir.join("gone"), b.clone())]).is_err());
        assert_eq!(fs::read_to_string(&a).unwrap(), "old a");
        assert_eq!(fs::read_to_string(&b).unwrap(), "old b");
        assert!(!dir.join("launcher.exe.old").exists());
        assert!(!dir.join("launcher-uninstall.exe.old").exists());
        let _ = fs::remove_dir_all(dir);
    }

    #[test]
    fn a_package_that_cannot_be_read_changes_nothing() {
        let dir = folder("junk");
        let exe = dir.join(LAUNCHER_EXE);
        fs::write(&exe, "old").unwrap();
        let package = dir.join("package.exe");
        fs::write(&package, b"MZ not a package").unwrap();
        assert!(update(&package, &exe).is_err());
        assert_eq!(fs::read_to_string(&exe).unwrap(), "old");
        let mut left: Vec<_> = fs::read_dir(&dir)
            .unwrap()
            .map(|e| e.unwrap().file_name())
            .collect();
        left.sort();
        assert_eq!(left, [LAUNCHER_EXE, "package.exe"]);
        let _ = fs::remove_dir_all(dir);
    }
}
