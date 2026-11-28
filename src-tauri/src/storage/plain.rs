//! Files a game wrote in its own folder, read by the launcher without following a link
//! A game in the sandbox may leave a link, a junction, a pipe or a huge sparse
//! file where the launcher expects a plain file, and may swap one in after a check: so a
//! file is opened once, from a folder opened without following links, checked on the
//! handle, and read from that handle only, never by its name again.

use std::fs::File;
use std::io::{self, Read};
use std::path::{Component, Path};

/// The plain file at `base/relative`, `None` when there is none. Every folder on the way
/// and the file itself must be the real thing, not a link or a junction; a pipe or a
/// device in its place is refused without waiting on it.
pub fn open(base: &Path, relative: &Path) -> io::Result<Option<File>> {
    let mut parts = Vec::new();
    for part in relative.components() {
        match part {
            Component::Normal(part) => parts.push(part),
            _ => return Err(refused()),
        }
    }
    let Some((leaf, folders)) = parts.split_last() else {
        return Err(refused());
    };
    match imp::open(base, folders, leaf) {
        Err(e) if e.kind() == io::ErrorKind::NotFound => Ok(None),
        other => other.map(Some),
    }
}

/// [`open`] for a file a walk found at `full`, `relative` (with `/`) being its path
/// under the folder the walk started in: opened again as it is now, never through a
/// link the game swapped in since.
pub fn open_found(full: &Path, relative: &str) -> io::Result<Option<File>> {
    let relative = Path::new(relative);
    let base = full
        .ancestors()
        .nth(relative.components().count())
        .ok_or_else(refused)?;
    if base.join(relative) != full {
        return Err(refused());
    }
    open(base, relative)
}

/// At most the first `max` bytes of a file opened by [`open`].
pub fn read_start(file: File, max: u64) -> io::Result<Vec<u8>> {
    let mut bytes = Vec::new();
    file.take(max).read_to_end(&mut bytes)?;
    Ok(bytes)
}

/// A small plain file's text, `None` when there is none; an error for a link, a file over
/// `max` bytes or text that is not UTF-8.
pub fn read_small(base: &Path, relative: &Path, max: u64) -> io::Result<Option<String>> {
    let Some(file) = open(base, relative)? else {
        return Ok(None);
    };
    if file.metadata()?.len() > max {
        return Err(io::Error::other("too long"));
    }
    let bytes = read_start(file, max + 1)?;
    if bytes.len() as u64 > max {
        return Err(io::Error::other("too long"));
    }
    String::from_utf8(bytes)
        .map(Some)
        .map_err(|_| io::Error::other("not text"))
}

/// Replaces the file `name` in `folder`, a folder the game may write in, with `bytes`:
/// written to a new temporary file there and renamed over `name`, both inside the
/// folder as it was opened, without following a link. A link the game swaps in for the
/// folder or the file meanwhile is never followed or written through. `private`: only
/// this account may read the file.
pub fn replace(folder: &Path, name: &str, bytes: &[u8], private: bool) -> io::Result<()> {
    if Path::new(name).components().count() != 1
        || !matches!(
            Path::new(name).components().next(),
            Some(Component::Normal(_))
        )
    {
        return Err(refused());
    }
    imp::replace(folder, name, bytes, private)
}

fn refused() -> io::Error {
    io::Error::other("not a plain file")
}

#[cfg(unix)]
mod imp {
    use std::ffi::OsStr;
    use std::fs::File;
    use std::io;
    use std::path::Path;

    use rustix::fs::{FileType, Mode, OFlags};

    pub fn open(base: &Path, folders: &[&OsStr], leaf: &OsStr) -> io::Result<File> {
        let dir = OFlags::RDONLY | OFlags::DIRECTORY | OFlags::NOFOLLOW | OFlags::CLOEXEC;
        let mut at = rustix::fs::open(base, dir, Mode::empty())?;
        for folder in folders {
            at = rustix::fs::openat(&at, *folder, dir, Mode::empty())?;
        }
        let file = rustix::fs::openat(
            &at,
            leaf,
            OFlags::RDONLY | OFlags::NOFOLLOW | OFlags::NONBLOCK | OFlags::CLOEXEC,
            Mode::empty(),
        )?;
        if FileType::from_raw_mode(rustix::fs::fstat(&file)?.st_mode) != FileType::RegularFile {
            return Err(super::refused());
        }
        Ok(File::from(file))
    }

    pub fn replace(folder: &Path, name: &str, bytes: &[u8], private: bool) -> io::Result<()> {
        use std::io::Write;
        let dir = rustix::fs::open(
            folder,
            OFlags::RDONLY | OFlags::DIRECTORY | OFlags::NOFOLLOW | OFlags::CLOEXEC,
            Mode::empty(),
        )?;
        let temp = format!(".{name}.tmp-{}", uuid::Uuid::new_v4().simple());
        let mode = if private {
            Mode::from_raw_mode(0o600)
        } else {
            Mode::from_raw_mode(0o644)
        };
        let file = rustix::fs::openat(
            &dir,
            temp.as_str(),
            OFlags::WRONLY | OFlags::CREATE | OFlags::EXCL | OFlags::NOFOLLOW | OFlags::CLOEXEC,
            mode,
        )?;
        let mut file = File::from(file);
        let written = file
            .write_all(bytes)
            .and_then(|()| file.sync_all())
            .and_then(|()| {
                rustix::fs::renameat(&dir, temp.as_str(), &dir, name).map_err(io::Error::from)
            });
        if written.is_err() {
            let _ = rustix::fs::unlinkat(&dir, temp.as_str(), rustix::fs::AtFlags::empty());
        }
        written?;
        rustix::fs::fsync(&dir).map_err(io::Error::from)
    }
}

#[cfg(not(unix))]
mod imp {
    use std::ffi::OsStr;
    use std::fs::File;
    use std::io;
    use std::path::Path;

    pub fn open(base: &Path, folders: &[&OsStr], leaf: &OsStr) -> io::Result<File> {
        let mut relative = folders.iter().collect::<std::path::PathBuf>();
        relative.push(leaf);
        if !crate::sandbox::plain_way(base, &relative) {
            return Err(super::refused());
        }
        let mut options = std::fs::OpenOptions::new();
        options.read(true);
        // The file itself, never what a link or junction there leads to.
        #[cfg(windows)]
        std::os::windows::fs::OpenOptionsExt::custom_flags(&mut options, OPEN_REPARSE_POINT);
        let file = options.open(base.join(&relative))?;
        // What was opened is the file under `base`, wherever a junction swapped in on
        // the way since the check would have led.
        #[cfg(windows)]
        let in_place = std::fs::canonicalize(base)
            .ok()
            .zip(game_sandbox::windows::final_path(&file))
            .is_some_and(|(base, now)| {
                now.as_os_str()
                    .eq_ignore_ascii_case(base.join(&relative).as_os_str())
            });
        #[cfg(not(windows))]
        let in_place = true;
        if in_place && file.metadata()?.is_file() {
            Ok(file)
        } else {
            Err(super::refused())
        }
    }

    pub fn replace(folder: &Path, name: &str, bytes: &[u8], private: bool) -> io::Result<()> {
        // `is_dir` is false for a link and for a Windows junction.
        if !std::fs::symlink_metadata(folder).is_ok_and(|m| m.is_dir()) {
            return Err(super::refused());
        }
        let path = folder.join(name);
        if private {
            crate::storage::atomic::write_private(&path, bytes)
        } else {
            crate::storage::atomic::write(&path, bytes)
        }
    }

    /// `FILE_FLAG_OPEN_REPARSE_POINT`.
    #[cfg(windows)]
    const OPEN_REPARSE_POINT: u32 = 0x0020_0000;
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::fs;

    #[test]
    fn reads_a_plain_file_and_nothing_that_is_missing() {
        let dir = tempfile::tempdir().expect("tempdir");
        fs::create_dir(dir.path().join("logs")).expect("logs");
        fs::write(dir.path().join("logs/latest.log"), "hello").expect("log");
        let file = open(dir.path(), Path::new("logs/latest.log"))
            .expect("open")
            .expect("there");
        assert_eq!(read_start(file, 3).expect("read"), b"hel");
        assert!(
            open(dir.path(), Path::new("logs/none.log"))
                .expect("open")
                .is_none()
        );
        assert!(
            open(dir.path(), Path::new("none/x.log"))
                .expect("open")
                .is_none()
        );
        assert!(open(dir.path(), Path::new("../x")).is_err());
        assert!(open(dir.path(), Path::new("")).is_err());
        assert!(open(dir.path(), Path::new("logs")).is_err(), "a folder");
        assert_eq!(
            read_small(dir.path(), Path::new("logs/latest.log"), 5)
                .expect("small")
                .as_deref(),
            Some("hello")
        );
        assert!(read_small(dir.path(), Path::new("logs/latest.log"), 4).is_err());
    }

    #[test]
    fn a_found_file_is_opened_under_the_folder_it_was_found_in() {
        let dir = tempfile::tempdir().expect("tempdir");
        fs::create_dir_all(dir.path().join("config/a")).expect("config");
        fs::write(dir.path().join("config/a/b.toml"), "x").expect("file");
        let full = dir.path().join("config").join("a").join("b.toml");
        assert!(
            open_found(&full, "config/a/b.toml")
                .expect("open")
                .is_some()
        );
        assert!(open_found(&full, "a/b.toml").expect("open").is_some());
        assert!(open_found(&full, "config/x/b.toml").is_err());
    }

    #[cfg(unix)]
    #[test]
    fn a_link_on_the_way_or_at_the_end_is_refused() {
        let dir = tempfile::tempdir().expect("tempdir");
        let outside = dir.path().join("outside");
        fs::create_dir(&outside).expect("outside");
        fs::write(outside.join("secret.txt"), "SECRET").expect("secret");
        let game = dir.path().join("game");
        fs::create_dir(&game).expect("game");
        std::os::unix::fs::symlink(&outside, game.join("logs")).expect("folder link");
        std::os::unix::fs::symlink(outside.join("secret.txt"), game.join("a.txt"))
            .expect("file link");
        assert!(open(&game, Path::new("logs/secret.txt")).is_err());
        assert!(open(&game, Path::new("a.txt")).is_err());
        assert!(open(&outside.join("secret.txt"), Path::new("x")).is_err());
        let linked_base = dir.path().join("linked");
        std::os::unix::fs::symlink(&outside, &linked_base).expect("base link");
        assert!(open(&linked_base, Path::new("secret.txt")).is_err());
    }

    #[test]
    fn a_file_is_replaced_whole_in_a_real_folder_only() {
        let dir = tempfile::tempdir().expect("tempdir");
        replace(dir.path(), "a.json", b"one", false).expect("first");
        replace(dir.path(), "a.json", b"two", true).expect("second");
        assert_eq!(fs::read(dir.path().join("a.json")).expect("read"), b"two");
        assert_eq!(
            fs::read_dir(dir.path()).expect("list").count(),
            1,
            "no temporary left"
        );
        assert!(replace(dir.path(), "../a.json", b"x", false).is_err());
        assert!(replace(dir.path(), "x/a.json", b"x", false).is_err());
        assert!(replace(&dir.path().join("none"), "a.json", b"x", false).is_err());
    }

    #[cfg(unix)]
    #[test]
    fn a_linked_folder_or_file_is_never_written_through() {
        let dir = tempfile::tempdir().expect("tempdir");
        let outside = dir.path().join("outside");
        fs::create_dir(&outside).expect("outside");
        fs::write(outside.join("keep"), "KEEP").expect("keep");
        let share = dir.path().join("share");
        std::os::unix::fs::symlink(&outside, &share).expect("folder link");
        assert!(replace(&share, "a.json", b"x", false).is_err());
        assert!(!outside.join("a.json").exists());
        fs::remove_file(&share).expect("unlink");
        fs::create_dir(&share).expect("share");
        std::os::unix::fs::symlink(outside.join("keep"), share.join("a.json")).expect("file link");
        replace(&share, "a.json", b"x", true).expect("replaced");
        assert_eq!(
            fs::read_to_string(outside.join("keep")).expect("read"),
            "KEEP"
        );
        assert!(
            fs::symlink_metadata(share.join("a.json"))
                .expect("meta")
                .is_file()
        );
    }

    #[cfg(target_os = "linux")]
    #[test]
    fn a_folder_swapped_for_a_link_meanwhile_is_never_written_through() {
        use rustix::fs::{CWD, RenameFlags, renameat_with};
        use std::sync::atomic::{AtomicBool, Ordering};
        let dir = tempfile::tempdir().expect("tempdir");
        let outside = dir.path().join("outside");
        fs::create_dir(&outside).expect("outside");
        let share = dir.path().join("share");
        fs::create_dir(&share).expect("share");
        let swap = dir.path().join("swap");
        std::os::unix::fs::symlink(&outside, &swap).expect("link");
        let stop = AtomicBool::new(false);
        std::thread::scope(|s| {
            s.spawn(|| {
                while !stop.load(Ordering::Relaxed) {
                    let _ = renameat_with(CWD, &share, CWD, &swap, RenameFlags::EXCHANGE);
                }
            });
            for _ in 0..300 {
                let _ = replace(&share, "shot-done.json", b"{}", false);
                let _ = replace(&swap, "shot-done.json", b"{}", false);
            }
            stop.store(true, Ordering::Relaxed);
        });
        assert_eq!(fs::read_dir(&outside).expect("list").count(), 0);
    }

    #[cfg(target_os = "linux")]
    #[test]
    fn a_pipe_is_refused_without_waiting() {
        let dir = tempfile::tempdir().expect("tempdir");
        let fifo = dir.path().join("latest.log");
        rustix::fs::mkfifoat(
            rustix::fs::CWD,
            &fifo,
            rustix::fs::Mode::RUSR | rustix::fs::Mode::WUSR,
        )
        .expect("fifo");
        assert!(open(dir.path(), Path::new("latest.log")).is_err());
    }
}
