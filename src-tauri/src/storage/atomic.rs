//! Crash-safe file replacement.
//!
//! A write goes to a uniquely named temporary sibling, is flushed to disk and then
//! renamed over the destination. Rust's `std::fs::rename` replaces an existing file
//! on every supported OS (on Windows through `MoveFileExW` with
//! `MOVEFILE_REPLACE_EXISTING` or its POSIX-semantics successor), so the previous
//! file is never deleted first: an interruption leaves either the old or the new
//! complete content, plus at most a stray temporary file that startup removes.

use std::fs::{self, OpenOptions};
use std::io::{self, Write};
use std::path::{Path, PathBuf};
use std::time::{Duration, Instant};

use uuid::Uuid;

const TEMP_MARKER: &str = ".tmp-";

/// A fully written and flushed temporary file waiting to replace its destination.
#[derive(Debug)]
pub struct PreparedWrite {
    temp: PathBuf,
    destination: PathBuf,
}

impl PreparedWrite {
    /// Atomically replaces the destination with the prepared content.
    pub fn commit(self) -> io::Result<()> {
        if let Err(error) = rename(&self.temp, &self.destination) {
            let _ = fs::remove_file(&self.temp);
            return Err(error);
        }
        sync_parent(&self.destination)
    }

    /// Path of the temporary file (tests use it to simulate a crash before commit).
    pub fn temp_path(&self) -> &Path {
        &self.temp
    }
}

/// How long a rename waits for another program to let go of a file.
const BUSY_WAIT: Duration = Duration::from_secs(3);

/// A file another program has open without sharing it: on Windows,
/// antivirus software scanning a file just written, a backup or sync program,
/// or Explorer's preview (`ERROR_ACCESS_DENIED`, `ERROR_SHARING_VIOLATION`,
/// `ERROR_LOCK_VIOLATION`). Other systems let a rename go through.
pub fn is_busy(error: &io::Error) -> bool {
    cfg!(windows) && matches!(error.raw_os_error(), Some(5 | 32 | 33))
}

/// The next pause before trying again, or `None` once [`BUSY_WAIT`] is spent.
pub fn busy_pause(error: &io::Error, started: Instant, tries: u32) -> Option<Duration> {
    pause_within(error, started, tries, BUSY_WAIT)
}

/// [`busy_pause`] for a file of a Java runtime being unpacked: antivirus software on a
/// slow computer looks at a library for longer than at a settings file.
pub fn runtime_busy_pause(error: &io::Error, started: Instant, tries: u32) -> Option<Duration> {
    pause_within(error, started, tries, FOLDER_BUSY_WAIT)
}

fn pause_within(
    error: &io::Error,
    started: Instant,
    tries: u32,
    wait: Duration,
) -> Option<Duration> {
    (is_busy(error) && started.elapsed() < wait).then(|| Duration::from_millis(25 << tries.min(4)))
}

/// `fs::rename` that waits a moment, a few seconds at most, while another
/// program holds the file or folder open (see [`is_busy`]).
pub fn rename(from: &Path, to: &Path) -> io::Result<()> {
    rename_within(from, to, BUSY_WAIT)
}

/// How long a whole folder's rename waits: antivirus software checks a tree of
/// new files (a Java runtime's hundreds) one by one, and a folder moves only
/// once nothing inside it is open.
const FOLDER_BUSY_WAIT: Duration = Duration::from_secs(15);

/// [`rename`] for a whole folder, such as a Java runtime, which waits longer ([`FOLDER_BUSY_WAIT`]).
pub fn rename_folder(from: &Path, to: &Path) -> io::Result<()> {
    rename_within(from, to, FOLDER_BUSY_WAIT)
}

fn rename_within(from: &Path, to: &Path, wait: Duration) -> io::Result<()> {
    let started = Instant::now();
    let mut tries = 0;
    loop {
        match fs::rename(from, to) {
            Err(error) => match pause_within(&error, started, tries, wait) {
                Some(pause) => {
                    std::thread::sleep(pause);
                    tries += 1;
                }
                None => return Err(error),
            },
            Ok(()) => return Ok(()),
        }
    }
}

/// Writes `bytes` to a temporary sibling of `destination` and flushes it.
pub fn prepare(destination: &Path, bytes: &[u8]) -> io::Result<PreparedWrite> {
    prepare_as(destination, bytes, Reader::Anyone)
}

/// Who may read a file written here.
#[derive(Clone, Copy, PartialEq, Eq)]
enum Reader {
    Anyone,
    /// This account alone.
    Private,
}

fn prepare_as(destination: &Path, bytes: &[u8], reader: Reader) -> io::Result<PreparedWrite> {
    let parent = destination
        .parent()
        .ok_or_else(|| io::Error::new(io::ErrorKind::InvalidInput, "destination has no parent"))?;
    let name = destination
        .file_name()
        .ok_or_else(|| io::Error::new(io::ErrorKind::InvalidInput, "destination has no name"))?
        .to_string_lossy();
    let temp = parent.join(format!(".{name}{TEMP_MARKER}{}", Uuid::new_v4().simple()));
    let result = (|| {
        let mut options = OpenOptions::new();
        options.write(true).create_new(true);
        #[cfg(unix)]
        if reader != Reader::Anyone {
            use std::os::unix::fs::OpenOptionsExt;
            options.mode(0o600);
        }
        #[cfg(not(any(unix, windows)))]
        let _ = reader;
        let mut file = options.open(&temp)?;
        // Before the secret is in it: other accounts lose what the folder passed on
        // (a data folder in `C:\Games` lets every user read). A drive without
        // permissions (exFAT) has nothing to close, and the write goes on.
        #[cfg(windows)]
        if reader == Reader::Private
            && let Err(code) = game_sandbox::windows::keep_private(&temp)
        {
            eprintln!("storage: a private file kept its folder's permissions ({code})");
        }
        file.write_all(bytes)?;
        file.sync_all()
    })();
    if let Err(error) = result {
        let _ = fs::remove_file(&temp);
        return Err(error);
    }
    Ok(PreparedWrite {
        temp,
        destination: destination.to_path_buf(),
    })
}

/// Atomically replaces `destination` with `bytes`.
pub fn write(destination: &Path, bytes: &[u8]) -> io::Result<()> {
    prepare(destination, bytes)?.commit()
}

/// Atomically replaces `destination` with `bytes` that only this account may
/// read (mode 0600 on Unix; on Windows no entry for every user of the computer,
/// `game_sandbox::windows::keep_private`).
pub fn write_private(destination: &Path, bytes: &[u8]) -> io::Result<()> {
    prepare_as(destination, bytes, Reader::Private)?.commit()
}

/// Removes temporary files left behind by interrupted writes in `dir`. Only files
/// that match this module's naming pattern are touched.
pub fn remove_stale_temps(dir: &Path) -> io::Result<usize> {
    let mut removed = 0;
    let entries = match fs::read_dir(dir) {
        Ok(entries) => entries,
        Err(error) if error.kind() == io::ErrorKind::NotFound => return Ok(0),
        Err(error) => return Err(error),
    };
    for entry in entries {
        let entry = entry?;
        let name = entry.file_name();
        let name = name.to_string_lossy();
        if name.starts_with('.') && name.contains(TEMP_MARKER) && entry.file_type()?.is_file() {
            fs::remove_file(entry.path())?;
            removed += 1;
        }
    }
    Ok(removed)
}

#[cfg(unix)]
fn sync_parent(path: &Path) -> io::Result<()> {
    match path.parent() {
        Some(parent) => fs::File::open(parent)?.sync_all(),
        None => Ok(()),
    }
}

#[cfg(not(unix))]
fn sync_parent(_path: &Path) -> io::Result<()> {
    // Windows offers no portable directory handle flush; the rename itself is
    // durable once MoveFileEx returns with the file data already flushed.
    Ok(())
}

/// How a file's access list reads on Windows, for tests here and in the modules that
/// keep files private.
#[cfg(test)]
#[cfg(windows)]
pub(crate) mod acl {
    use std::fs;
    use std::path::Path;

    /// The DACL of `path` in SDDL (`D:P(A;;FA;;;S-1-5-…)…`), read by `icacls /save`: the
    /// well-known accounts show by their short names (`WD` Everyone, `AU` Authenticated
    /// Users, `IU` Interactive, `BU` Users, `BG` Guests) whatever the system's language.
    pub(crate) fn dacl_of(path: &Path) -> String {
        let out = tempfile::tempdir().unwrap();
        let saved = out.path().join("acl.txt");
        let status = std::process::Command::new(r"C:\Windows\System32\icacls.exe")
            .arg(path)
            .arg("/save")
            .arg(&saved)
            .arg("/q")
            .status()
            .unwrap();
        assert!(status.success(), "icacls saves the list");
        let bytes = fs::read(&saved).unwrap();
        let units: Vec<u16> = bytes
            .as_chunks::<2>()
            .0
            .iter()
            .map(|c| u16::from_le_bytes(*c))
            .collect();
        let text = String::from_utf16_lossy(&units);
        let at = text.find("D:").expect("a DACL in the saved list");
        text[at..]
            .lines()
            .next()
            .unwrap_or_default()
            .trim()
            .to_owned()
    }

    /// Whether a DACL in SDDL names one of the accounts every user of the computer is in.
    pub(crate) fn names_everybody(dacl: &str) -> bool {
        ["WD", "AU", "IU", "BU", "BG"]
            .iter()
            .any(|alias| dacl.contains(&format!(";{alias})")))
    }

    /// A folder that passes read and change to every user, as `C:\` does.
    pub(crate) fn wide_folder() -> tempfile::TempDir {
        let dir = tempfile::tempdir().unwrap();
        let status = std::process::Command::new(r"C:\Windows\System32\icacls.exe")
            .arg(dir.path())
            .args([
                "/grant",
                "*S-1-5-32-545:(OI)(CI)R",
                "/grant",
                "*S-1-5-11:(OI)(CI)M",
                "/q",
            ])
            .status()
            .unwrap();
        assert!(status.success(), "the wide folder is made");
        assert!(
            names_everybody(&dacl_of(dir.path())),
            "{}",
            dacl_of(dir.path())
        );
        dir
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[cfg(unix)]
    #[test]
    fn a_private_file_is_this_accounts_alone() {
        use std::os::unix::fs::PermissionsExt;
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("server.properties");
        write(&path, b"open").unwrap();
        write_private(&path, b"rcon.password=x").unwrap();
        let mode = fs::metadata(&path).unwrap().permissions().mode() & 0o777;
        assert_eq!(mode, 0o600);
    }

    #[cfg(windows)]
    #[test]
    fn a_private_file_stays_this_accounts_to_read_and_replace() {
        use super::acl::{dacl_of, names_everybody, wide_folder};
        // In a folder every user may read and change, as a data folder in `C:\` is.
        let dir = wide_folder();
        let path = dir.path().join("server.properties");
        write(&path, b"open").unwrap();
        assert!(
            names_everybody(&dacl_of(&path)),
            "a plain file takes the folder's"
        );
        write_private(&path, b"rcon.password=x").unwrap();
        write_private(&path, b"rcon.password=y").unwrap();
        assert_eq!(fs::read(&path).unwrap(), b"rcon.password=y");
        let dacl = dacl_of(&path);
        assert!(
            dacl.starts_with("D:P"),
            "it takes nothing from its folder: {dacl}"
        );
        assert!(!names_everybody(&dacl), "no entry for every user: {dacl}");
        write(&path, b"open").unwrap();
        fs::remove_file(&path).unwrap();
    }

    #[test]
    fn replaces_existing_content() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("settings.json");
        write(&path, b"first").unwrap();
        write(&path, b"second").unwrap();
        assert_eq!(fs::read(&path).unwrap(), b"second");
        assert_eq!(fs::read_dir(dir.path()).unwrap().count(), 1);
    }

    #[test]
    fn interrupted_write_keeps_previous_version_and_is_cleaned_up() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("settings.json");
        write(&path, b"last good").unwrap();

        // Simulate a crash after the temporary file is flushed but before rename.
        let prepared = prepare(&path, b"never committed").unwrap();
        let temp = prepared.temp_path().to_path_buf();
        std::mem::forget(prepared);

        assert_eq!(fs::read(&path).unwrap(), b"last good");
        assert!(temp.exists());
        assert_eq!(remove_stale_temps(dir.path()).unwrap(), 1);
        assert!(!temp.exists());
        assert_eq!(fs::read(&path).unwrap(), b"last good");
    }

    #[test]
    fn stale_temp_cleanup_ignores_other_files() {
        let dir = tempfile::tempdir().unwrap();
        fs::write(dir.path().join("instance.json"), b"{}").unwrap();
        fs::write(dir.path().join(".hidden"), b"x").unwrap();
        fs::write(dir.path().join("notes.tmp-1"), b"x").unwrap();
        assert_eq!(remove_stale_temps(dir.path()).unwrap(), 0);
        assert_eq!(fs::read_dir(dir.path()).unwrap().count(), 3);
        assert_eq!(remove_stale_temps(&dir.path().join("missing")).unwrap(), 0);
    }

    #[cfg(windows)]
    #[test]
    fn rename_waits_while_another_program_holds_the_file() {
        use std::os::windows::fs::OpenOptionsExt;
        let dir = tempfile::tempdir().unwrap();
        let from = dir.path().join("new.jar");
        let to = dir.path().join("final.jar");
        fs::write(&from, b"content").unwrap();
        // Opened without sharing, as antivirus software scanning it would.
        let held = OpenOptions::new()
            .read(true)
            .share_mode(0)
            .open(&from)
            .unwrap();
        let release = std::thread::spawn(move || {
            std::thread::sleep(Duration::from_millis(300));
            drop(held);
        });
        rename(&from, &to).unwrap();
        release.join().unwrap();
        assert_eq!(fs::read(&to).unwrap(), b"content");
    }

    #[test]
    fn rename_does_not_wait_for_a_missing_file() {
        let dir = tempfile::tempdir().unwrap();
        let started = Instant::now();
        assert!(rename(&dir.path().join("none"), &dir.path().join("x")).is_err());
        assert!(started.elapsed() < Duration::from_millis(500));
    }

    #[test]
    fn failed_commit_removes_temp() {
        let dir = tempfile::tempdir().unwrap();
        let destination = dir.path().join("target");
        fs::create_dir(&destination).unwrap();
        fs::write(destination.join("child"), b"x").unwrap();
        // Renaming a file over a non-empty directory fails on every platform.
        let prepared = prepare(&destination, b"data").unwrap();
        let temp = prepared.temp_path().to_path_buf();
        assert!(prepared.commit().is_err());
        assert!(!temp.exists());
    }
}
