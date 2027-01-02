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
    open_as(base, relative, false)
}

/// [`open`] for reading and writing, as a lock on the file needs; nothing is created
/// or truncated.
pub fn open_rw(base: &Path, relative: &Path) -> io::Result<Option<File>> {
    open_as(base, relative, true)
}

fn open_as(base: &Path, relative: &Path, write: bool) -> io::Result<Option<File>> {
    let parts = parts(relative)?;
    let Some((leaf, folders)) = parts.split_last() else {
        return Err(refused());
    };
    match imp::open(base, folders, leaf, write) {
        Err(e) if e.kind() == io::ErrorKind::NotFound => Ok(None),
        other => other.map(Some),
    }
}

/// Deletes the plain file at `base/relative`, found as [`open`] finds it, from the
/// folder as it was opened: never what a link there leads to, nor a file in a folder
/// the game swapped in on the way. `false` when there is none.
pub fn remove(base: &Path, relative: &Path) -> io::Result<bool> {
    let parts = parts(relative)?;
    let Some((leaf, folders)) = parts.split_last() else {
        return Err(refused());
    };
    match imp::remove(base, folders, leaf) {
        Err(e) if e.kind() == io::ErrorKind::NotFound => Ok(false),
        other => other.map(|()| true),
    }
}

/// The names of `relative`, which may hold only plain names.
fn parts(relative: &Path) -> io::Result<Vec<&std::ffi::OsStr>> {
    relative
        .components()
        .map(|part| match part {
            Component::Normal(part) => Ok(part),
            _ => Err(refused()),
        })
        .collect()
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

/// A small plain file whole, `None` when there is none; an error for a link, a pipe or a
/// file over `max` bytes.
pub fn read_bytes(base: &Path, relative: &Path, max: u64) -> io::Result<Option<Vec<u8>>> {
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
    Ok(Some(bytes))
}

/// A small plain file's text, `None` when there is none; an error for a link, a file over
/// `max` bytes or text that is not UTF-8.
pub fn read_small(base: &Path, relative: &Path, max: u64) -> io::Result<Option<String>> {
    read_bytes(base, relative, max)?
        .map(|bytes| String::from_utf8(bytes).map_err(|_| io::Error::other("not text")))
        .transpose()
}

/// Replaces the file `name` in `folder`, a folder the game may write in, with `bytes`:
/// written to a new temporary file there and renamed over `name`, both inside the
/// folder as it was opened, without following a link. A link the game swaps in for the
/// folder or the file meanwhile is never followed or written through. `private`: only
/// this account may read the file.
pub fn replace(folder: &Path, name: &str, bytes: &[u8], private: bool) -> io::Result<()> {
    replace_from(folder, name, &mut &bytes[..], private)
}

/// [`replace`] with what `from` reads, streamed: a large file (a mod, a pack the player
/// adds) is never held whole in memory.
pub fn replace_from(
    folder: &Path,
    name: &str,
    from: &mut dyn Read,
    private: bool,
) -> io::Result<()> {
    if Path::new(name).components().count() != 1
        || !matches!(
            Path::new(name).components().next(),
            Some(Component::Normal(_))
        )
    {
        return Err(refused());
    }
    imp::replace(folder, name, from, private)
}

fn refused() -> io::Error {
    io::Error::other(NOT_PLAIN)
}

const NOT_PLAIN: &str = "not a plain file";

/// Whether [`open`] refused what is there because it is not a plain file: a link
/// or a junction on the way or at the end, a pipe, a device. Any other error is
/// one of reading.
pub fn not_plain(error: &io::Error) -> bool {
    #[cfg(unix)]
    if matches!(
        rustix::io::Errno::from_io_error(error),
        Some(rustix::io::Errno::LOOP | rustix::io::Errno::NOTDIR)
    ) {
        return true;
    }
    error
        .get_ref()
        .is_some_and(|inner| inner.to_string() == NOT_PLAIN)
}

/// `folder` held open so that it cannot be renamed, deleted or swapped for a junction
/// while the handle lives (no `FILE_SHARE_DELETE`), once it is checked to be a real
/// folder at its own path.
#[cfg(windows)]
pub(crate) fn hold_folder(folder: &Path) -> io::Result<File> {
    imp::hold(folder)
}

/// Opens the plain file `name` in the folder `held` ([`hold_folder`]) for deleting or
/// renaming by its handle: the file itself, never what a link there leads to, and
/// checked to lie in the held folder.
#[cfg(windows)]
pub(crate) fn open_to_move(held: &File, folder: &Path, name: &str) -> io::Result<File> {
    imp::open_to_move(held, folder, name)
}

#[cfg(unix)]
mod imp {
    use std::ffi::OsStr;
    use std::fs::File;
    use std::io;
    use std::path::Path;

    use rustix::fs::{FileType, Mode, OFlags};

    /// The last of `folders` under `base`, each opened without following a link.
    fn folder(base: &Path, folders: &[&OsStr]) -> io::Result<rustix::fd::OwnedFd> {
        let dir = OFlags::RDONLY | OFlags::DIRECTORY | OFlags::NOFOLLOW | OFlags::CLOEXEC;
        let mut at = rustix::fs::open(base, dir, Mode::empty())?;
        for folder in folders {
            at = rustix::fs::openat(&at, *folder, dir, Mode::empty())?;
        }
        Ok(at)
    }

    pub fn remove(base: &Path, folders: &[&OsStr], leaf: &OsStr) -> io::Result<()> {
        let at = folder(base, folders)?;
        let stat = rustix::fs::statat(&at, leaf, rustix::fs::AtFlags::SYMLINK_NOFOLLOW)?;
        if FileType::from_raw_mode(stat.st_mode) != FileType::RegularFile {
            return Err(super::refused());
        }
        rustix::fs::unlinkat(&at, leaf, rustix::fs::AtFlags::empty()).map_err(io::Error::from)
    }

    pub fn open(base: &Path, folders: &[&OsStr], leaf: &OsStr, write: bool) -> io::Result<File> {
        let at = folder(base, folders)?;
        let access = if write { OFlags::RDWR } else { OFlags::RDONLY };
        let file = rustix::fs::openat(
            &at,
            leaf,
            access | OFlags::NOFOLLOW | OFlags::NONBLOCK | OFlags::CLOEXEC,
            Mode::empty(),
        )?;
        if FileType::from_raw_mode(rustix::fs::fstat(&file)?.st_mode) != FileType::RegularFile {
            return Err(super::refused());
        }
        Ok(File::from(file))
    }

    pub fn replace(
        folder: &Path,
        name: &str,
        from: &mut dyn io::Read,
        private: bool,
    ) -> io::Result<()> {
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
        let written = io::copy(from, &mut file)
            .and_then(|_| file.sync_all())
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

    pub fn open(base: &Path, folders: &[&OsStr], leaf: &OsStr, write: bool) -> io::Result<File> {
        let mut relative = folders.iter().collect::<std::path::PathBuf>();
        relative.push(leaf);
        if !crate::sandbox::plain_way(base, &relative) {
            return Err(super::refused());
        }
        // `base` held from here on, so that it cannot become a junction meanwhile.
        #[cfg(windows)]
        let held = hold(base)?;
        let path = base.join(&relative);
        let opened = |flags: u32| {
            let mut options = std::fs::OpenOptions::new();
            options.read(true).write(write);
            #[cfg(windows)]
            std::os::windows::fs::OpenOptionsExt::custom_flags(&mut options, flags);
            #[cfg(not(windows))]
            let _ = flags;
            options.open(&path)
        };
        // The file itself, never what a link or junction there leads to.
        #[cfg(windows)]
        let file = {
            let file = opened(OPEN_REPARSE_POINT)?;
            let reparse = {
                use std::os::windows::fs::MetadataExt;
                file.metadata()?.file_attributes() & REPARSE_POINT != 0
            };
            if reparse && !game_sandbox::windows::is_link(&file)? {
                // A cloud file's placeholder (OneDrive), no link: opened as any file is,
                // so that its contents come down; the place is checked below.
                opened(0)?
            } else {
                file
            }
        };
        #[cfg(not(windows))]
        let file = opened(0)?;
        // What was opened is the file under the held `base`, wherever a junction
        // swapped in on the way since the check would have led.
        #[cfg(windows)]
        let in_place = in_place(&held, &file, &relative);
        #[cfg(not(windows))]
        let in_place = true;
        if in_place && file.metadata()?.is_file() {
            Ok(file)
        } else {
            Err(super::refused())
        }
    }

    /// The folder held open from the check to the rename, without letting it be renamed
    /// or deleted meanwhile (no `FILE_SHARE_DELETE`; Windows does not rename a folder
    /// above a file held open either): the temporary file is made by path, checked to lie
    /// in the held folder before anything is written, renamed by handle to the held
    /// folder's own path and checked there again. A junction swapped in for the folder
    /// gets at most an empty file, which goes again.
    #[cfg(windows)]
    pub fn replace(
        folder: &Path,
        name: &str,
        from: &mut dyn io::Read,
        private: bool,
    ) -> io::Result<()> {
        use std::os::windows::fs::OpenOptionsExt;

        use game_sandbox::windows::{delete_open, final_path, keep_private_open, rename_to};
        const GENERIC_WRITE: u32 = 0x4000_0000;
        const READ_CONTROL: u32 = 0x0002_0000;
        const WRITE_DAC: u32 = 0x0004_0000;
        let held = hold(folder)?;
        let temp = format!(".{name}.tmp-{}", uuid::Uuid::new_v4().simple());
        let mut file = std::fs::OpenOptions::new()
            .write(true)
            .create_new(true)
            .access_mode(GENERIC_WRITE | DELETE | READ_CONTROL | WRITE_DAC)
            .custom_flags(OPEN_REPARSE_POINT)
            .open(folder.join(&temp))?;
        let written = (|| {
            let placed = final_path(&file)
                .zip(final_path(&held))
                .is_some_and(|(made, now)| made.parent().is_some_and(|p| same(p, &now)));
            if !placed {
                return Err(super::refused());
            }
            if private {
                keep_private_open(&file)
                    .map_err(|code| io::Error::other(format!("not kept private ({code})")))?;
            }
            io::copy(from, &mut file)?;
            file.sync_all()?;
            let now = final_path(&held).ok_or_else(super::refused)?;
            // The reader of the file (the game, an antivirus) may hold it a moment.
            let started = std::time::Instant::now();
            let mut tries = 0;
            while let Err(error) = rename_to(&file, &now.join(name)) {
                let pause =
                    crate::storage::atomic::busy_pause(&error, started, tries).ok_or(error)?;
                std::thread::sleep(pause);
                tries += 1;
            }
            let landed = final_path(&file)
                .zip(final_path(&held))
                .is_some_and(|(at, now)| at.parent().is_some_and(|p| same(p, &now)));
            if landed {
                Ok(())
            } else {
                Err(super::refused())
            }
        })();
        if written.is_err() {
            let _ = delete_open(&file);
        }
        written
    }

    #[cfg(not(windows))]
    pub fn replace(
        _folder: &Path,
        _name: &str,
        _from: &mut dyn io::Read,
        _private: bool,
    ) -> io::Result<()> {
        Err(super::refused())
    }

    /// The file found as [`open`] finds it, opened for deleting itself (never what a
    /// link there leads to), checked in the held `base`, and deleted by its handle.
    #[cfg(windows)]
    pub fn remove(base: &Path, folders: &[&OsStr], leaf: &OsStr) -> io::Result<()> {
        use std::os::windows::fs::OpenOptionsExt;
        const READ_ATTRIBUTES: u32 = 0x0080;
        let mut relative = folders.iter().collect::<std::path::PathBuf>();
        relative.push(leaf);
        if !crate::sandbox::plain_way(base, &relative) {
            return Err(super::refused());
        }
        let held = hold(base)?;
        let file = std::fs::OpenOptions::new()
            .access_mode(DELETE | READ_ATTRIBUTES)
            .custom_flags(OPEN_REPARSE_POINT)
            .open(base.join(&relative))?;
        // A cloud file's placeholder is a reparse point too, but no link.
        if game_sandbox::windows::is_link(&file)?
            || !file.metadata()?.is_file()
            || !in_place(&held, &file, &relative)
        {
            return Err(super::refused());
        }
        game_sandbox::windows::delete_open(&file)
    }

    #[cfg(not(windows))]
    pub fn remove(_base: &Path, _folders: &[&OsStr], _leaf: &OsStr) -> io::Result<()> {
        Err(super::refused())
    }

    /// `folder` held open, without letting it be renamed or deleted (no
    /// `FILE_SHARE_DELETE`; Windows does not rename a folder above a file held open
    /// either), once it is checked to be a real folder, no link or junction, at its own
    /// path.
    #[cfg(windows)]
    pub(super) fn hold(folder: &Path) -> io::Result<File> {
        use std::os::windows::fs::OpenOptionsExt;
        const BACKUP_SEMANTICS: u32 = 0x0200_0000;
        const SHARE_READ_WRITE: u32 = 0x1 | 0x2;
        let held = std::fs::OpenOptions::new()
            .read(true)
            .custom_flags(BACKUP_SEMANTICS | OPEN_REPARSE_POINT)
            .share_mode(SHARE_READ_WRITE)
            .open(folder)?;
        let expected = folder
            .parent()
            .and_then(|parent| std::fs::canonicalize(parent).ok())
            .zip(folder.file_name())
            .map(|(parent, own)| parent.join(own));
        let at_own_path = game_sandbox::windows::final_path(&held)
            .zip(expected)
            .is_some_and(|(now, expected)| same(&now, &expected));
        // A folder in OneDrive is a reparse point too, but no link.
        if !held.metadata()?.is_dir() || game_sandbox::windows::is_link(&held)? || !at_own_path {
            return Err(super::refused());
        }
        Ok(held)
    }

    #[cfg(windows)]
    pub(super) fn open_to_move(held: &File, folder: &Path, name: &str) -> io::Result<File> {
        use std::os::windows::fs::OpenOptionsExt;
        const READ_ATTRIBUTES: u32 = 0x0080;
        let file = std::fs::OpenOptions::new()
            .access_mode(DELETE | READ_ATTRIBUTES)
            .custom_flags(OPEN_REPARSE_POINT)
            .open(folder.join(name))?;
        if game_sandbox::windows::is_link(&file)?
            || !file.metadata()?.is_file()
            || !in_place(held, &file, Path::new(name))
        {
            return Err(super::refused());
        }
        Ok(file)
    }

    /// Whether `file` is `relative` under the held folder as it is now.
    #[cfg(windows)]
    fn in_place(held: &File, file: &File, relative: &Path) -> bool {
        game_sandbox::windows::final_path(held)
            .zip(game_sandbox::windows::final_path(file))
            .is_some_and(|(held, now)| same(&now, &held.join(relative)))
    }

    #[cfg(windows)]
    fn same(a: &Path, b: &Path) -> bool {
        a.as_os_str().eq_ignore_ascii_case(b.as_os_str())
    }

    /// `DELETE`.
    #[cfg(windows)]
    const DELETE: u32 = 0x0001_0000;

    /// `FILE_FLAG_OPEN_REPARSE_POINT`.
    #[cfg(windows)]
    const OPEN_REPARSE_POINT: u32 = 0x0020_0000;
    /// `FILE_ATTRIBUTE_REPARSE_POINT`.
    #[cfg(windows)]
    const REPARSE_POINT: u32 = 0x0400;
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
        // Told apart from an error of reading, which a copy does not pass over.
        for linked in ["logs/secret.txt", "a.txt"] {
            let refused = open(&game, Path::new(linked)).expect_err("refused");
            assert!(not_plain(&refused), "{linked}: {refused:?}");
        }
        assert!(!not_plain(&io::Error::from(
            io::ErrorKind::PermissionDenied
        )));
        assert!(!not_plain(&io::Error::other("disk")));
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

    #[cfg(windows)]
    #[test]
    fn a_junction_for_the_folder_is_never_written_through() {
        let dir = tempfile::tempdir().expect("tempdir");
        let outside = dir.path().join("outside");
        fs::create_dir(&outside).expect("outside");
        let share = dir.path().join("share");
        let made = std::process::Command::new("cmd")
            .arg("/C")
            .arg("mklink")
            .arg("/J")
            .arg(&share)
            .arg(&outside)
            .stdout(std::process::Stdio::null())
            .status()
            .expect("mklink");
        assert!(made.success());
        assert!(replace(&share, "a.json", b"x", false).is_err());
        assert_eq!(fs::read_dir(&outside).expect("list").count(), 0);
        // Nor read or deleted through.
        fs::write(outside.join("b.json"), "keep").expect("outside file");
        assert!(open(&share, Path::new("b.json")).is_err());
        assert!(remove(&share, Path::new("b.json")).is_err());
        assert!(outside.join("b.json").exists());
    }

    #[test]
    fn deletes_a_plain_file_and_nothing_that_is_missing() {
        let dir = tempfile::tempdir().expect("tempdir");
        fs::create_dir(dir.path().join("share")).expect("share");
        fs::write(dir.path().join("share/a"), "x").expect("file");
        assert!(remove(dir.path(), Path::new("share/a")).expect("remove"));
        assert!(!dir.path().join("share/a").exists());
        assert!(!remove(dir.path(), Path::new("share/a")).expect("again"));
        assert!(!remove(dir.path(), Path::new("none/a")).expect("no folder"));
        assert!(remove(dir.path(), Path::new("share")).is_err());
        assert!(remove(dir.path(), Path::new("../a")).is_err());
    }

    #[cfg(unix)]
    #[test]
    fn a_link_is_never_deleted_through() {
        use std::os::unix::fs::symlink;
        let dir = tempfile::tempdir().expect("tempdir");
        let outside = dir.path().join("outside");
        fs::create_dir(&outside).expect("outside");
        fs::write(outside.join("a"), "keep").expect("outside file");
        let base = dir.path().join("base");
        fs::create_dir_all(base.join("share")).expect("share");
        symlink(outside.join("a"), base.join("share/a")).expect("link");
        symlink(&outside, base.join("linked")).expect("folder link");
        assert!(remove(&base, Path::new("share/a")).is_err());
        assert!(remove(&base, Path::new("linked/a")).is_err());
        assert!(remove(&base.join("linked"), Path::new("a")).is_err());
        assert!(outside.join("a").exists());
    }

    #[cfg(target_os = "linux")]
    #[test]
    fn a_folder_swapped_for_a_link_meanwhile_loses_nothing() {
        use rustix::fs::{CWD, RenameFlags, renameat_with};
        use std::sync::atomic::{AtomicBool, Ordering};
        let dir = tempfile::tempdir().expect("tempdir");
        let outside = dir.path().join("outside");
        fs::create_dir(&outside).expect("outside");
        fs::write(outside.join("a"), "keep").expect("outside file");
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
            for _ in 0..2000 {
                let _ = remove(&share, Path::new("a"));
                let _ = remove(&swap, Path::new("a"));
            }
            stop.store(true, Ordering::Relaxed);
        });
        assert!(outside.join("a").exists());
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
        crate::test_script::fifo(&fifo);
        assert!(open(dir.path(), Path::new("latest.log")).is_err());
    }
}
