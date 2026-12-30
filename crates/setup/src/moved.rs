//! Updating a launcher copy that is not the installed one (moved by hand, or a portable
//! copy) in its own folder (`win::updating`). The package would install into the folder
//! the registry names, so it is not run: its new programs are taken out of it
//! ([`crate::nsis`]) and put in place of the copy's own, each old one kept beside as
//! `<name>.old` until the new launcher opens. The registry, shortcuts and the uninstall
//! entry stay as they are: they belong to the installed launcher, or to none.
//!
//! The uninstaller repairs a broken launcher the same way ([`repair`], `win::mend`), also
//! one whose `launcher.exe` is gone.

use std::fs;
use std::io;
use std::path::{Path, PathBuf};

use crate::nsis;
use crate::plan::LAUNCHER_EXE;

/// The launcher's uninstaller, replaced too when the copy has one beside it.
pub const UNINSTALLER: &str = "launcher-uninstall.exe";
/// What an old program is renamed to while the new one is tried.
pub const OLD: &str = ".old";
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

/// The programs swapped: each new one in place, and where its old one waits, if there
/// was one.
#[derive(Debug)]
pub struct Swapped {
    done: Vec<(PathBuf, Option<PathBuf>)>,
}

impl Swapped {
    /// The new launcher opened: the old programs go. One still running (the old
    /// launcher, if it never ended) stays and is removed at the next update.
    pub fn finish(self) {
        for old in self.done.iter().filter_map(|(_, old)| old.as_ref()) {
            let _ = fs::remove_file(old);
        }
    }

    /// The new launcher failed: every old program comes back in its place.
    pub fn undo(self) -> io::Result<()> {
        let mut result = Ok(());
        for (path, old) in self.done.iter().rev() {
            let back = fs::remove_file(path).and_then(|()| match old {
                Some(old) => fs::rename(old, path),
                None => Ok(()),
            });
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

/// Puts each new program (`from`) in place of its old one (`to`), the old one, if it is
/// there, kept as `<to>.old`; on any failure every program swapped so far comes back.
fn swap(pairs: &[(PathBuf, PathBuf)]) -> io::Result<Swapped> {
    let mut swapped = Swapped { done: Vec::new() };
    for (from, to) in pairs {
        let step = || -> io::Result<Option<PathBuf>> {
            if matches!(fs::symlink_metadata(to), Err(e) if e.kind() == io::ErrorKind::NotFound) {
                return fs::rename(from, to).map(|()| None);
            }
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
            Ok(Some(old))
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
    if !fs::symlink_metadata(exe).is_ok_and(|m| m.is_file()) {
        return Err("no launcher".into());
    }
    put(package, exe).map_err(|e| e.to_string())
}

/// Why the programs of a package could not take their places.
#[derive(Debug)]
pub enum NotPut {
    /// The step, for the log.
    Unpack(nsis::Unpack),
    Disk(&'static str, io::Error),
}

impl NotPut {
    /// Whether the disk had no more room.
    pub fn is_full(&self) -> bool {
        match self {
            Self::Unpack(nsis::Unpack::Io(e)) | Self::Disk(_, e) => is_full(e),
            Self::Unpack(_) => false,
        }
    }
}

impl NotPut {
    /// Windows' number of the refusal, when it is Windows that refused.
    pub fn number(&self) -> Option<u32> {
        match self {
            Self::Unpack(nsis::Unpack::Io(e)) | Self::Disk(_, e) => number(e),
            Self::Unpack(_) => None,
        }
    }

    /// Whether another program holds a file (an antivirus, a launcher still closing), so
    /// that waiting or a restart helps.
    pub fn is_held(&self) -> bool {
        // Access denied, a sharing violation, a locked part, a file mapped by a program.
        matches!(self.number(), Some(5 | 32 | 33 | 1224))
    }
}

/// Windows' number of an error.
pub fn number(e: &io::Error) -> Option<u32> {
    e.raw_os_error().and_then(|n| u32::try_from(n).ok())
}

/// Whether a file could not be written for want of room.
pub fn is_full(e: &io::Error) -> bool {
    matches!(
        e.kind(),
        io::ErrorKind::StorageFull | io::ErrorKind::QuotaExceeded
    )
}

impl std::fmt::Display for NotPut {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::Unpack(e) => write!(f, "unpack: {e}"),
            Self::Disk(step, e) => write!(f, "{step}: {}", e.kind()),
        }
    }
}

/// Puts the launcher from `package`, its checked update, into `dir` anew: over a broken
/// `launcher.exe` or where none is left.
pub fn repair(package: &Path, dir: &Path) -> Result<Swapped, NotPut> {
    put(package, &dir.join(LAUNCHER_EXE))
}

fn same_bytes(a: &Path, b: &Path) -> bool {
    let size = |p: &Path| fs::metadata(p).map(|m| m.len()).ok();
    size(a) == size(b) && matches!((fs::read(a), fs::read(b)), (Ok(a), Ok(b)) if a == b)
}

fn put(package: &Path, exe: &Path) -> Result<Swapped, NotPut> {
    let dir = exe
        .parent()
        .ok_or_else(|| NotPut::Disk("staging", io::Error::other("no folder")))?;
    let staged = staging(dir).map_err(|e| NotPut::Disk("staging", e))?;
    let result = (|| {
        nsis::extract(package, &[LAUNCHER_EXE, UNINSTALLER], &staged).map_err(NotPut::Unpack)?;
        let mut pairs = vec![(staged.join(LAUNCHER_EXE), exe.to_path_buf())];
        let uninstaller = dir.join(UNINSTALLER);
        let new = staged.join(UNINSTALLER);
        // One that is this package's already stays: put in again by a second repair, it
        // would need the name of the old one, which still runs and cannot be removed.
        if fs::symlink_metadata(&uninstaller).is_ok_and(|m| m.is_file())
            && !same_bytes(&new, &uninstaller)
        {
            pairs.push((new, uninstaller));
        }
        swap(&pairs).map_err(|e| NotPut::Disk("swap", e))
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
    fn a_missing_program_is_put_in_and_taken_back() {
        let dir = folder("gone");
        let (a, b) = (dir.join(LAUNCHER_EXE), dir.join(UNINSTALLER));
        fs::write(&b, "old b").unwrap();
        let (na, nb) = (dir.join("new-a"), dir.join("new-b"));
        let new = || {
            fs::write(&na, "new a").unwrap();
            fs::write(&nb, "new b").unwrap();
            swap(&[(na.clone(), a.clone()), (nb.clone(), b.clone())]).unwrap()
        };
        new().undo().unwrap();
        assert!(!a.exists());
        assert_eq!(fs::read_to_string(&b).unwrap(), "old b");
        new().finish();
        assert_eq!(fs::read_to_string(&a).unwrap(), "new a");
        assert_eq!(fs::read_to_string(&b).unwrap(), "new b");
        assert!(!dir.join("launcher.exe.old").exists());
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
    fn a_second_repair_leaves_the_uninstaller_it_put_in() {
        let dir = folder("twice");
        let files: [(&str, &[u8]); 2] = [(LAUNCHER_EXE, b"MZ new a"), (UNINSTALLER, b"MZ new b")];
        let package = crate::nsis::tests::package(&dir, &files, false);
        let ours = dir.join(UNINSTALLER);
        fs::write(&ours, "old b").unwrap();
        repair(&package, &dir).unwrap().finish();
        assert_eq!(fs::read_to_string(&ours).unwrap(), "MZ new b");
        // The old one still runs: it stays and its name cannot be taken. A folder of that
        // name stands in for it here.
        let held = dir.join("launcher-uninstall.exe.old");
        fs::create_dir(&held).unwrap();
        fs::write(dir.join(LAUNCHER_EXE), "").unwrap();
        repair(&package, &dir).unwrap().finish();
        let launcher = dir.join(LAUNCHER_EXE);
        assert_eq!(fs::read_to_string(launcher).unwrap(), "MZ new a");
        assert_eq!(fs::read_to_string(&ours).unwrap(), "MZ new b");
        // One of another version is still replaced, so it needs that name.
        fs::write(&ours, "old b").unwrap();
        assert!(repair(&package, &dir).is_err());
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
        assert!(!repair(&package, &dir).unwrap_err().is_full());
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
