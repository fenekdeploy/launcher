//! The backup store: content-addressed objects plus one manifest per
//! snapshot, under `DATA_ROOT/backups`.
//!
//! - `objects/<first two hex digits>/<sha256>` holds each distinct file once, so a
//!   snapshot costs only the files that changed since any earlier one.
//! - `snapshots/<id>.json` lists every file of a snapshot with its size,
//!   modification time and SHA-256.
//! - A file whose size and modification time match the previous snapshot of the
//!   same scope is not read again (incremental), as long as its object exists.
//! - Restores write into a fresh folder, verify every file against its SHA-256,
//!   and only then swap it in.
//! - Writing a snapshot (its objects, then its manifest) and removing unused objects
//!   ([`Store::collect`]) never overlap: objects already in and not yet listed are
//!   never taken for unused.

use std::collections::{HashMap, HashSet};
use std::fs;
use std::io::{Read, Write};
use std::path::{Path, PathBuf};
use std::sync::{Arc, LazyLock, Mutex, PoisonError, RwLock, RwLockReadGuard};
use std::time::{SystemTime, UNIX_EPOCH};

use chrono::{DateTime, Utc};
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};
use uuid::Uuid;

use crate::error::{ErrorCode, LauncherError, LauncherResult};
use crate::storage::document::SCHEMA_VERSION;
use crate::storage::paths::InstanceId;

/// What a snapshot holds.
#[derive(Debug, Clone, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum Scope {
    /// One world: `saves/<name>` of the installation's game folder.
    World { name: String },
    /// The whole game folder: worlds, mods, settings, resource packs.
    Installation,
}

/// Why a snapshot was made.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Reason {
    Manual,
    /// Made automatically after a game session; pruned to the kept count.
    AfterPlay,
    /// Made after a game that crashed, pruned among its own kind: copies of a
    /// world that keeps crashing never push out the last ones after a good game.
    AfterCrash,
    /// The state a restore replaced.
    BeforeRestore,
    /// The installation just before it was deleted.
    BeforeDelete,
    /// The installation just before a modpack update changed it.
    BeforeUpdate,
    /// A single-player world just before it was opened for friends;
    /// pruned like [`Reason::AfterPlay`].
    BeforeGuests,
    /// A world kept open every 2 hours while friends play, pruned
    /// among its own kind so the backups after play stay.
    WhilePlaying,
    /// A single-player world just before its advancements and statistics
    /// moved to another nick.
    BeforeNickMove,
    /// A world just before the same world from the phone replaced it.
    BeforePhoneWorld,
    /// A world just before its version from another of the player's devices
    /// replaced it.
    BeforeSync,
    /// A hosted world just before hosting custody was handed off to another room member.
    BeforeHandoff,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct FileEntry {
    /// Relative to the scope's folder, `/`-separated.
    pub path: String,
    pub size: u64,
    pub sha256: String,
    pub modified_ms: i64,
}

/// Everything about a snapshot except its file list.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct SnapshotInfo {
    pub id: String,
    pub instance_id: InstanceId,
    pub instance_name: String,
    pub version_label: String,
    /// The Minecraft version and loader, so a whole-installation backup can
    /// bring back a deleted installation. Missing in older backups.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub version_id: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub loader: Option<crate::loader::LoaderChoice>,
    pub scope: Scope,
    pub reason: Reason,
    pub created_at: DateTime<Utc>,
    pub file_count: u64,
    /// Size of all files in the snapshot.
    pub total_bytes: u64,
    /// Bytes this snapshot added to the store.
    pub new_bytes: u64,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Snapshot {
    pub schema_version: u64,
    #[serde(flatten)]
    pub info: SnapshotInfo,
    pub files: Vec<FileEntry>,
    /// A whole installation's own jar mods, which live beside its game
    /// folder: they come back with it.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub jar_mods: Vec<KeptJarMod>,
    /// A whole installation's friends' files still being checked, as its content
    /// record lists them: they come back with their mark, so the game plays walled off.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub held: Vec<crate::mods::content::LockedItem>,
    /// The wall those files put around the installation (`mods::held`), as its record
    /// had it: it comes back too, also when the held file itself was gone by then.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub wall: Option<Wall>,
}

/// `ContentLock::walled` and `walled_for`, kept with a backup.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Wall {
    pub before: std::collections::BTreeMap<String, String>,
    pub waits_for: Vec<String>,
}

/// One of the installation's own jar mods, as its record lists it, and its
/// object in the store.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct KeptJarMod {
    #[serde(flatten)]
    pub listed: crate::jar_mods::OwnJarMod,
    pub sha256: String,
}

impl Snapshot {
    /// Every object it names: its files' and its jar mods'.
    fn objects(&self) -> impl Iterator<Item = (&str, u64)> {
        self.files
            .iter()
            .map(|f| (f.sha256.as_str(), f.size))
            .chain(
                self.jar_mods
                    .iter()
                    .map(|j| (j.sha256.as_str(), j.listed.size)),
            )
    }
}

/// Who and what a new snapshot belongs to.
pub struct Origin {
    pub instance_id: InstanceId,
    pub instance_name: String,
    pub version_label: String,
    pub version_id: String,
    pub loader: Option<crate::loader::LoaderChoice>,
    pub scope: Scope,
    pub reason: Reason,
}

/// A world folder name: one path component, nothing that could leave `saves`.
/// The name before `.restoring-<tag>` or `.replaced-<tag>`, the folders
/// [`Store::restore_replacing`] writes beside its target, and whether it is the
/// restored copy; none for any other name.
pub fn restore_leftover(name: &str) -> Option<(&str, bool)> {
    [(".restoring-", true), (".replaced-", false)]
        .into_iter()
        .find_map(|(mark, restoring)| {
            let (before, tag) = name.rsplit_once(mark)?;
            (!before.is_empty()
                && tag.len() == 32
                && tag.bytes().all(|b| matches!(b, b'0'..=b'9' | b'a'..=b'f')))
            .then_some((before, restoring))
        })
}

/// Clears what a restore stopped halfway (the launcher killed, the power gone)
/// left in `dir`: an unfinished copy goes, and the folder it was to replace
/// comes back when nothing is in its place, else goes too. Only real folders
/// are touched, never a link.
pub fn tidy_restores(dir: &Path) {
    let Ok(entries) = fs::read_dir(dir) else {
        return;
    };
    let mut entries: Vec<_> = entries
        .filter_map(Result::ok)
        .filter(|e| e.file_type().is_ok_and(|t| t.is_dir()))
        .collect();
    // The unfinished copies first, so a target they hold no longer counts.
    entries.sort_by_key(|e| !e.file_name().to_string_lossy().contains(".restoring-"));
    for entry in entries {
        let name = entry.file_name();
        let Some((target, restoring)) = name.to_str().and_then(restore_leftover) else {
            continue;
        };
        let target = dir.join(target);
        if restoring
            || fs::symlink_metadata(&target).is_ok()
            || crate::storage::atomic::rename(&entry.path(), &target).is_err()
        {
            let _ = fs::remove_dir_all(entry.path());
        }
    }
}

/// What a backup of a world the game or a server plays right now leaves out: files that
/// stay locked while it runs, which Windows lets nobody read, so that one of them failed
/// the whole backup. The game's `session.lock` is made anew at every start, and so is the
/// index SQLite keeps beside a mod's database (`DistantHorizons.sqlite-shm`).
pub fn held_while_running(path: &str) -> bool {
    path == "session.lock" || path.ends_with("-shm")
}

pub fn valid_world_name(name: &str) -> bool {
    !name.is_empty()
        && name != "."
        && name != ".."
        && !name.contains(['/', '\\', ':', '\0'])
        && name.trim() == name
}

/// A world folder name a backup takes on this system: [`valid_world_name`] on
/// Windows; elsewhere any one name, as a `:`, a `\\` or a space at its edge are
/// ordinary there and a world so named still deserves its copies.
pub fn backup_world_name(name: &str) -> bool {
    if cfg!(windows) {
        return valid_world_name(name);
    }
    !name.is_empty() && name != "." && name != ".." && !name.contains(['/', '\0'])
}

/// Characters a manifest path's part never holds here. On Windows `\` separates
/// folders and `:` names a drive or a stream; elsewhere both are ordinary in a name
/// (a note saved as `12:00.txt`), so a backup holds them and brings them back.
#[cfg(windows)]
const NOT_IN_A_NAME: &[char] = &['\\', ':', '\0'];
#[cfg(not(windows))]
const NOT_IN_A_NAME: &[char] = &['\0'];

/// A manifest path: relative, `/`-separated, without `.`/`..` or, on Windows, drive
/// letters and `\`.
pub(crate) fn safe_relative(path: &str) -> Option<PathBuf> {
    let mut out = PathBuf::new();
    for part in path.split('/') {
        if part.is_empty() || part == "." || part == ".." || part.contains(NOT_IN_A_NAME) {
            return None;
        }
        out.push(part);
    }
    (!out.as_os_str().is_empty()).then_some(out)
}

/// Most bytes a manifest takes; large worlds list many files.
const MANIFEST_LIMIT: u64 = crate::storage::document::MAX_LARGE_DOCUMENT_BYTES;

/// A manifest: `Ok(None)` when it went between the listing and the read, an error when
/// it is there but not one this launcher can use (unreadable, damaged or newer).
/// Read without touching the file: a damaged manifest stays where it is, so the next
/// collection still sees it and keeps its objects (find-bugs 2026-12-16 H-3).
fn read_manifest_as(path: &Path, limit: u64) -> Result<Option<Snapshot>, ()> {
    use crate::storage::document::{self, Peeked};
    match document::peek_limited::<Snapshot>(path, limit) {
        // A hash also names the object's file: anything but 64 hex digits
        // (a damaged or edited manifest) would point elsewhere.
        Peeked::Valid(s) if s.objects().all(|(sha256, _)| is_sha256(sha256)) => Ok(Some(s)),
        Peeked::Missing => Ok(None),
        _ => Err(()),
    }
}

/// A snapshot manifest, when it is there and sound.
fn read_manifest(path: &Path, limit: u64) -> Option<Snapshot> {
    read_manifest_as(path, limit).ok().flatten()
}

/// Every manifest in `dir`, or `None` when any of them, or the folder, could not be
/// read: what decides which objects are unused must see all of them. A folder that
/// is not there holds none.
fn every_manifest(dir: &Path, limit: u64) -> Option<Vec<Snapshot>> {
    let entries = match fs::read_dir(dir) {
        Ok(entries) => entries,
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => return Some(Vec::new()),
        Err(_) => return None,
    };
    let mut found = Vec::new();
    for entry in entries {
        let path = entry.ok()?.path();
        // A manifest an older launcher moved aside as damaged may still name objects:
        // nothing is collected while one is there.
        if path
            .file_name()
            .and_then(|n| n.to_str())
            .is_some_and(|n| n.contains(".json.corrupt-"))
        {
            return None;
        }
        if path.extension().is_none_or(|x| x != "json") {
            continue;
        }
        found.extend(read_manifest_as(&path, limit).ok()?);
    }
    Some(found)
}

/// One lock per store folder: writing a snapshot holds it shared, removing unused
/// objects alone.
fn gate(root: &Path) -> Arc<RwLock<()>> {
    static GATES: LazyLock<Mutex<HashMap<PathBuf, Arc<RwLock<()>>>>> =
        LazyLock::new(Mutex::default);
    GATES
        .lock()
        .unwrap_or_else(PoisonError::into_inner)
        .entry(root.to_path_buf())
        .or_default()
        .clone()
}

fn is_sha256(text: &str) -> bool {
    text.len() == 64 && text.bytes().all(|b| matches!(b, b'0'..=b'9' | b'a'..=b'f'))
}

/// Milliseconds since 1970 of a modification time; 0 before then or unknown.
fn millis(time: Option<SystemTime>) -> i64 {
    time.and_then(|t| t.duration_since(UNIX_EPOCH).ok())
        .map_or(0, |d| i64::try_from(d.as_millis()).unwrap_or(i64::MAX))
}

/// Size and modification time of a file found by [`walk`], as it was listed.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) struct Meta {
    len: u64,
    modified_ms: i64,
}

impl Meta {
    pub(crate) fn len(&self) -> u64 {
        self.len
    }

    fn modified_ms(&self) -> i64 {
        self.modified_ms
    }

    #[cfg(unix)]
    fn of(stat: &rustix::fs::Stat) -> Self {
        // The fields' integer types differ between systems.
        fn whole<T: TryInto<u64>>(n: T) -> Option<u64> {
            n.try_into().ok()
        }
        fn nanos<T: TryInto<u32>>(n: T) -> u32 {
            n.try_into().unwrap_or(0)
        }
        let modified = whole(stat.st_mtime).and_then(|secs| {
            UNIX_EPOCH.checked_add(std::time::Duration::new(secs, nanos(stat.st_mtime_nsec)))
        });
        Self {
            len: whole(stat.st_size).unwrap_or(0),
            modified_ms: millis(modified),
        }
    }

    #[cfg(not(unix))]
    fn of(meta: &fs::Metadata) -> Self {
        Self {
            len: meta.len(),
            modified_ms: millis(meta.modified().ok()),
        }
    }
}

/// Where a file found by [`walk`] is. Its content is read only through
/// [`Place::open`], which never follows a link: the game or a world server may swap a
/// folder or the file for one at any time after the listing.
#[derive(Debug, Clone)]
pub(crate) struct Place {
    path: PathBuf,
    relative: String,
    /// The walked folder as it was opened.
    #[cfg(unix)]
    root: std::sync::Arc<std::os::fd::OwnedFd>,
    /// The walked folder's final path, as Windows resolved it when the walk began.
    #[cfg(not(unix))]
    root: std::sync::Arc<PathBuf>,
}

impl Place {
    /// The file's path, for what only names it.
    pub(crate) fn path(&self) -> &Path {
        &self.path
    }

    /// The file, opened only when it is still a regular file inside the walked
    /// folder, reached through no link or junction.
    pub(crate) fn open(&self) -> std::io::Result<fs::File> {
        #[cfg(unix)]
        {
            use rustix::fs::{FileType, OFlags};
            let file = nofollow::open_in(&self.root, &self.relative, OFlags::NONBLOCK)?;
            let stat = rustix::fs::fstat(&file)?;
            if FileType::from_raw_mode(stat.st_mode) != FileType::RegularFile {
                return Err(not_plain());
            }
            Ok(fs::File::from(file))
        }
        #[cfg(not(unix))]
        {
            let open = |flags: u32| {
                let mut options = fs::OpenOptions::new();
                options.read(true);
                #[cfg(windows)]
                std::os::windows::fs::OpenOptionsExt::custom_flags(&mut options, flags);
                #[cfg(not(windows))]
                let _ = flags;
                options.open(&self.path)
            };
            // The file itself, never what a link or junction there leads to.
            #[cfg(windows)]
            let opened = {
                let file = open(OPEN_REPARSE_POINT)?;
                let reparse = {
                    use std::os::windows::fs::MetadataExt;
                    file.metadata()?.file_attributes() & REPARSE_POINT != 0
                };
                if reparse && !game_sandbox::windows::is_link(&file)? {
                    // A cloud file's placeholder (OneDrive), no link: opened as any file
                    // is, so that its contents come down; the place is checked below.
                    open(0)?
                } else {
                    file
                }
            };
            #[cfg(not(windows))]
            let opened = open(0)?;
            // What was opened is the file in the walked folder, wherever a junction
            // swapped in on the way since the listing would have led.
            #[cfg(windows)]
            let in_place = game_sandbox::windows::final_path(&opened).is_some_and(|now| {
                now.as_os_str().eq_ignore_ascii_case(
                    self.root.join(self.relative.replace('/', "\\")).as_os_str(),
                )
            });
            #[cfg(not(windows))]
            let in_place = true;
            if !in_place || !opened.metadata().is_ok_and(|m| m.is_file()) {
                return Err(not_plain());
            }
            Ok(opened)
        }
    }
}

fn not_plain() -> std::io::Error {
    std::io::Error::new(
        std::io::ErrorKind::InvalidInput,
        "not a regular file in the folder",
    )
}

/// `FILE_FLAG_OPEN_REPARSE_POINT`.
#[cfg(windows)]
const OPEN_REPARSE_POINT: u32 = 0x0020_0000;
/// `FILE_ATTRIBUTE_REPARSE_POINT`.
#[cfg(windows)]
const REPARSE_POINT: u32 = 0x400;
/// `FILE_FLAG_BACKUP_SEMANTICS`, which opening a folder needs.
#[cfg(windows)]
const BACKUP_SEMANTICS: u32 = 0x0200_0000;

#[cfg(unix)]
mod nofollow {
    use std::os::fd::OwnedFd;

    use rustix::fs::{Mode, OFlags};

    pub(super) const DIR: OFlags = OFlags::RDONLY
        .union(OFlags::DIRECTORY)
        .union(OFlags::NOFOLLOW)
        .union(OFlags::CLOEXEC);

    /// `relative` (`/`-separated names) under `root`, every part opened without
    /// following a link, the last one with `last` too. Empty: `root` again.
    pub(super) fn open_in(
        root: &OwnedFd,
        relative: &str,
        last: OFlags,
    ) -> std::io::Result<OwnedFd> {
        let mut parts = relative.split('/').filter(|p| !p.is_empty()).peekable();
        let mut at = rustix::fs::openat(root, ".", DIR, Mode::empty())?;
        while let Some(part) = parts.next() {
            if matches!(part, "." | "..") {
                return Err(std::io::ErrorKind::InvalidInput.into());
            }
            let flags = if parts.peek().is_some() {
                DIR
            } else {
                last | OFlags::RDONLY | OFlags::NOFOLLOW | OFlags::CLOEXEC
            };
            at = rustix::fs::openat(&at, part, flags, Mode::empty())?;
        }
        Ok(at)
    }
}

/// A file found by [`walk`]: relative path (`/`-separated), where it is, its size and
/// time.
pub(crate) type Found = (String, Place, Meta);

/// Regular files under `dir`, sorted, with paths relative to it, and how many entries
/// were skipped. Symbolic links (on Windows also junctions) are skipped: the launcher
/// never creates them and they may point anywhere. On Unix every folder is opened from
/// the one above without following a link, so a folder swapped for a link after it was
/// listed is skipped too, never walked. The root itself is reached from the folder two
/// above it without following a link: `dir` and the folder that holds it (`saves`, a
/// server's folder) may be the game's, which may swap either for a link after it was
/// checked; the folders above are the launcher's.
pub(crate) fn walk(dir: &Path) -> LauncherResult<(Vec<Found>, u64)> {
    let reading = |e: &std::io::Error| LauncherError::from_io(e, "Reading the folder to back up");
    // The root itself is a real folder: a game or server may have put a link (on
    // Windows a junction) in its place, which may lead anywhere.
    let not_a_folder =
        || LauncherError::invalid_input("The folder you want to back up isn’t a regular folder.");
    if fs::symlink_metadata(dir).is_ok_and(|m| !m.is_dir()) {
        return Err(not_a_folder());
    }
    let mut files = Vec::new();
    let mut skipped = 0;
    #[cfg(unix)]
    {
        use rustix::fs::{AtFlags, Dir, FileType, Mode};
        use rustix::io::Errno;
        let opened = || -> std::io::Result<std::os::fd::OwnedFd> {
            let (base, relative) = from_above(dir);
            let base = rustix::fs::open(
                base,
                rustix::fs::OFlags::RDONLY
                    | rustix::fs::OFlags::DIRECTORY
                    | rustix::fs::OFlags::CLOEXEC,
                Mode::empty(),
            )?;
            nofollow::open_in(&base, &relative, nofollow::DIR)
        };
        let root = opened().map_err(|e| {
            if matches!(Errno::from_io_error(&e), Some(Errno::LOOP | Errno::NOTDIR)) {
                not_a_folder()
            } else {
                reading(&e)
            }
        })?;
        let root = std::sync::Arc::new(root);
        let mut stack = vec![String::new()];
        while let Some(prefix) = stack.pop() {
            let folder = match nofollow::open_in(&root, &prefix, nofollow::DIR) {
                Ok(folder) => folder,
                // No longer a folder: a link swapped in since it was listed.
                Err(e) if matches!(Errno::from_io_error(&e), Some(Errno::LOOP | Errno::NOTDIR)) => {
                    skipped += 1;
                    continue;
                }
                Err(e) => return Err(reading(&e)),
            };
            for entry in Dir::read_from(&folder).map_err(|e| reading(&e.into()))? {
                let entry = entry.map_err(|e| reading(&e.into()))?;
                let Ok(name) = entry.file_name().to_str() else {
                    skipped += 1;
                    continue;
                };
                if matches!(name, "." | "..") {
                    continue;
                }
                let relative = if prefix.is_empty() {
                    name.to_owned()
                } else {
                    format!("{prefix}/{name}")
                };
                let stat = rustix::fs::statat(&folder, name, AtFlags::SYMLINK_NOFOLLOW)
                    .map_err(|e| reading(&e.into()))?;
                match FileType::from_raw_mode(stat.st_mode) {
                    FileType::Symlink => skipped += 1,
                    FileType::Directory => stack.push(relative),
                    FileType::RegularFile => {
                        let place = Place {
                            path: dir.join(&relative),
                            relative: relative.clone(),
                            root: root.clone(),
                        };
                        files.push((relative, place, Meta::of(&stat)));
                    }
                    _ => {}
                }
            }
        }
    }
    #[cfg(not(unix))]
    {
        let root = final_root(dir).map_err(|e| reading(&e))?;
        let root = std::sync::Arc::new(root.ok_or_else(not_a_folder)?);
        let mut stack = vec![(dir.to_path_buf(), String::new())];
        while let Some((folder, prefix)) = stack.pop() {
            for entry in fs::read_dir(&folder).map_err(|e| reading(&e))? {
                let entry = entry.map_err(|e| reading(&e))?;
                let Some(name) = entry.file_name().to_str().map(str::to_owned) else {
                    skipped += 1;
                    continue;
                };
                let relative = if prefix.is_empty() {
                    name
                } else {
                    format!("{prefix}/{name}")
                };
                let kind = entry.file_type().map_err(|e| reading(&e))?;
                if kind.is_symlink() {
                    skipped += 1;
                } else if kind.is_dir() {
                    stack.push((entry.path(), relative));
                } else if kind.is_file() {
                    // Asked of the file itself, not the listing: NTFS refreshes the
                    // size and time a listing reports only now and then, so a world
                    // the game wrote a while ago may list an old size, and a copy
                    // checked against it would fail as "changed while copied".
                    let meta = fs::symlink_metadata(entry.path()).map_err(|e| reading(&e))?;
                    if !meta.is_file() {
                        skipped += 1;
                        continue;
                    }
                    let place = Place {
                        path: entry.path(),
                        relative: relative.clone(),
                        root: root.clone(),
                    };
                    files.push((relative, place, Meta::of(&meta)));
                }
            }
        }
    }
    files.sort_by(|a, b| a.0.cmp(&b.0));
    Ok((files, skipped))
}

/// The folder two above `dir`, the launcher's, and the way from there to `dir`
/// (`/`-separated); `dir` itself with no way when it has no such folder above.
fn from_above(dir: &Path) -> (&Path, String) {
    let parts = || -> Option<(&Path, String)> {
        let holder = dir.parent()?;
        let base = holder.parent()?;
        let way = format!(
            "{}/{}",
            holder.file_name()?.to_str()?,
            dir.file_name()?.to_str()?
        );
        Some((base, way))
    };
    parts().unwrap_or((dir, String::new()))
}

/// The final path of the folder `dir` itself, opened without following a link or
/// junction in its place, and found where it should be under the folder two above
/// it (no junction swapped in on the way); `None` when it is not a plain folder.
#[cfg(not(unix))]
fn final_root(dir: &Path) -> std::io::Result<Option<PathBuf>> {
    let mut options = fs::OpenOptions::new();
    options.read(true);
    #[cfg(windows)]
    std::os::windows::fs::OpenOptionsExt::custom_flags(
        &mut options,
        OPEN_REPARSE_POINT | BACKUP_SEMANTICS,
    );
    let opened = options.open(dir)?;
    let plain = opened.metadata()?.is_dir();
    #[cfg(windows)]
    let path = game_sandbox::windows::final_path(&opened);
    #[cfg(not(windows))]
    let path = fs::canonicalize(dir).ok();
    let (base, way) = from_above(dir);
    let expected = fs::canonicalize(base).ok().map(|base| {
        way.split('/')
            .filter(|p| !p.is_empty())
            .fold(base, |at, p| at.join(p))
    });
    let in_place = path
        .as_ref()
        .zip(expected)
        .is_some_and(|(now, expected)| now.as_os_str().eq_ignore_ascii_case(expected.as_os_str()));
    Ok(path.filter(|_| plain && in_place))
}

pub struct Store {
    root: PathBuf,
    gate: Arc<RwLock<()>>,
    manifest_limit: u64,
}

impl Store {
    /// The store under `data_root/backups`.
    pub fn new(data_root: &Path) -> Self {
        Self::at(data_root.join("backups"))
    }

    /// A store of its own in `root`, such as the hosted worlds' (W9).
    pub fn at(root: PathBuf) -> Self {
        Self {
            gate: gate(&root),
            root,
            manifest_limit: MANIFEST_LIMIT,
        }
    }

    #[cfg(test)]
    pub(crate) fn with_manifest_limit(mut self, limit: u64) -> Self {
        self.manifest_limit = limit;
        self
    }

    /// Held while a snapshot is written: [`Self::collect`] waits for it.
    pub(crate) fn writing(&self) -> RwLockReadGuard<'_, ()> {
        self.gate.read().unwrap_or_else(PoisonError::into_inner)
    }

    /// Writes a manifest no larger than the store reads back.
    fn save_manifest(&self, path: &Path, snapshot: &Snapshot) -> LauncherResult<()> {
        if let Some(parent) = path.parent() {
            fs::create_dir_all(parent)
                .map_err(|e| LauncherError::from_io(&e, "Writing the backup"))?;
        }
        crate::storage::document::save_limited(path, snapshot, None, self.manifest_limit).map_err(
            |e| {
                if e.kind() == std::io::ErrorKind::FileTooLarge {
                    LauncherError::invalid_input("A backup can’t hold this many files.")
                } else {
                    LauncherError::from_io(&e, "Writing the backup")
                }
            },
        )
    }

    fn objects(&self) -> PathBuf {
        self.root.join("objects")
    }

    fn snapshots(&self) -> PathBuf {
        self.root.join("snapshots")
    }

    fn object_path(&self, sha256: &str) -> PathBuf {
        self.objects().join(&sha256[..2]).join(sha256)
    }

    fn manifest_path(&self, id: &str) -> PathBuf {
        self.snapshots().join(format!("{id}.json"))
    }

    /// Snapshots kept by another part of the launcher under a name of its own
    /// (sync's last state of each world): never listed as backups,
    /// but their files stay in the store.
    fn pins(&self) -> PathBuf {
        self.root.join("pinned")
    }

    fn pin_path(&self, name: &str) -> Option<PathBuf> {
        let ok = (1..=64).contains(&name.len())
            && name
                .bytes()
                .all(|b| b.is_ascii_alphanumeric() || b == b'-' || b == b'_');
        ok.then(|| self.pins().join(format!("{name}.json")))
    }

    /// Keeps `snapshot` as the pin `name` (letters, digits, `-` and `_`).
    pub fn pin(&self, name: &str, snapshot: &Snapshot) -> LauncherResult<()> {
        let path = self
            .pin_path(name)
            .ok_or_else(|| LauncherError::internal("That pinned copy name isn’t valid."))?;
        let _writing = self.writing();
        self.save_manifest(&path, snapshot)
    }

    /// The pin `name`, when it is there and sound.
    pub fn pinned(&self, name: &str) -> Option<Snapshot> {
        read_manifest(&self.pin_path(name)?, self.manifest_limit)
    }

    /// Lets the pin `name` go; its files go with the next `collect`.
    pub fn unpin(&self, name: &str) {
        if let Some(path) = self.pin_path(name) {
            let _ = fs::remove_file(path);
        }
    }

    /// The objects pins keep: deleting backups never frees them.
    pub fn pinned_objects(&self) -> HashSet<String> {
        let Ok(entries) = fs::read_dir(self.pins()) else {
            return HashSet::new();
        };
        entries
            .filter_map(Result::ok)
            .filter(|e| e.path().extension().is_some_and(|x| x == "json"))
            .filter_map(|e| read_manifest(&e.path(), self.manifest_limit))
            .flat_map(|s| {
                s.objects()
                    .map(|(sha256, _)| sha256.to_owned())
                    .collect::<Vec<_>>()
            })
            .collect()
    }

    /// Copies `source` into the store while hashing it; returns the SHA-256 and
    /// whether the object was new. What is read is the file found, never what a link
    /// swapped in for it or a folder on its way since leads to.
    /// Stores at most the first `listed` bytes of `source`, the size its walk saw, so a
    /// file growing meanwhile (a live backup, or a game filling a sparse file) neither
    /// outgrows the space checked for nor leaves an entry whose size is not its
    /// object's. The object's SHA-256, whether it is new, and its length.
    fn put(
        &self,
        source: impl FnOnce() -> std::io::Result<fs::File>,
        listed: u64,
    ) -> LauncherResult<(String, bool, u64)> {
        let staging = self.root.join("staging");
        fs::create_dir_all(&staging)
            .map_err(|e| LauncherError::from_io(&e, "Preparing the backup folder"))?;
        let temp = staging.join(Uuid::new_v4().to_string());
        let result = (|| {
            let mut input = source()
                .map_err(|e| LauncherError::from_io(&e, "Reading a file to back up"))?
                .take(listed);
            let mut output = fs::File::create(&temp)
                .map_err(|e| LauncherError::from_io(&e, "Writing the backup"))?;
            let mut hasher = Sha256::new();
            let mut buffer = vec![0u8; 256 * 1024];
            let mut len = 0u64;
            loop {
                let n = input
                    .read(&mut buffer)
                    .map_err(|e| LauncherError::from_io(&e, "Reading a file to back up"))?;
                if n == 0 {
                    break;
                }
                len += n as u64;
                hasher.update(&buffer[..n]);
                output
                    .write_all(&buffer[..n])
                    .map_err(|e| LauncherError::from_io(&e, "Writing the backup"))?;
            }
            output
                .sync_all()
                .map_err(|e| LauncherError::from_io(&e, "Writing the backup"))?;
            let sha256 = hex::encode(hasher.finalize());
            let target = self.object_path(&sha256);
            // An object of another length is damaged: the fresh copy takes its place.
            if fs::metadata(&target).is_ok_and(|m| m.is_file() && m.len() == len) {
                return Ok((sha256, false, len));
            }
            fs::create_dir_all(target.parent().unwrap_or(&self.root))
                .map_err(|e| LauncherError::from_io(&e, "Writing the backup"))?;
            crate::storage::atomic::rename(&temp, &target)
                .map_err(|e| LauncherError::from_io(&e, "Writing the backup"))?;
            Ok((sha256, true, len))
        })();
        let _ = fs::remove_file(&temp);
        result
    }

    /// The file of an object the store holds, by its SHA-256 (64 lowercase hex).
    pub fn object_file(&self, sha256: &str) -> Option<PathBuf> {
        let ok = sha256.len() == 64
            && sha256
                .bytes()
                .all(|b| b.is_ascii_digit() || (b'a'..=b'f').contains(&b));
        let path = ok.then(|| self.object_path(sha256))?;
        path.is_file().then_some(path)
    }

    /// Takes `file` (a download) in as the object `sha256` when it has exactly
    /// that hash and `size`; the file is moved or removed either way.
    pub fn take_object(&self, sha256: &str, size: u64, file: &Path) -> LauncherResult<bool> {
        let result = (|| {
            let ok = sha256.len() == 64
                && sha256
                    .bytes()
                    .all(|b| b.is_ascii_digit() || (b'a'..=b'f').contains(&b));
            if !ok {
                return Ok(false);
            }
            let mut input = fs::File::open(file)
                .map_err(|e| LauncherError::from_io(&e, "Reading a download"))?;
            let mut hasher = Sha256::new();
            let mut buffer = vec![0u8; 256 * 1024];
            let mut read = 0u64;
            loop {
                let n = input
                    .read(&mut buffer)
                    .map_err(|e| LauncherError::from_io(&e, "Reading a download"))?;
                if n == 0 {
                    break;
                }
                read += n as u64;
                if read > size {
                    return Ok(false);
                }
                hasher.update(&buffer[..n]);
            }
            if read != size || hex::encode(hasher.finalize()) != sha256 {
                return Ok(false);
            }
            let target = self.object_path(sha256);
            if target.is_file() {
                return Ok(true);
            }
            fs::create_dir_all(target.parent().unwrap_or(&self.root))
                .map_err(|e| LauncherError::from_io(&e, "Writing the backup"))?;
            crate::storage::atomic::rename(file, &target)
                .map_err(|e| LauncherError::from_io(&e, "Writing the backup"))?;
            Ok(true)
        })();
        let _ = fs::remove_file(file);
        result
    }

    /// A folder in the store's own disk for downloads on their way in.
    pub fn staging(&self) -> LauncherResult<PathBuf> {
        let staging = self.root.join("staging");
        fs::create_dir_all(&staging)
            .map_err(|e| LauncherError::from_io(&e, "Preparing the backup folder"))?;
        Ok(staging)
    }

    /// Backs up `source` as a new snapshot. Files unchanged since `previous`
    /// (same size and modification time) are taken from it without reading.
    pub fn create(
        &self,
        source: &Path,
        origin: Origin,
        previous: Option<&Snapshot>,
    ) -> LauncherResult<(Snapshot, u64)> {
        self.create_leaving_out(source, origin, previous, &|_| false)
    }

    /// [`Self::create`] without the files whose relative path `leave_out`
    /// names ([`held_while_running`], for a world somebody plays).
    pub fn create_leaving_out(
        &self,
        source: &Path,
        origin: Origin,
        previous: Option<&Snapshot>,
        leave_out: &dyn Fn(&str) -> bool,
    ) -> LauncherResult<(Snapshot, u64)> {
        let _writing = self.writing();
        let (snapshot, skipped) =
            self.take_in_unlocked(source, origin, previous, leave_out, None)?;
        self.publish(&snapshot)?;
        Ok((snapshot, skipped))
    }

    /// [`Self::create`] of a whole installation, with its own jar mods
    /// from `jar_folder`, its `jarmods` folder beside the game folder, and the
    /// entries of its friends' files still being checked with the wall they left.
    pub fn create_installation(
        &self,
        source: &Path,
        origin: Origin,
        previous: Option<&Snapshot>,
        jar_folder: &Path,
        jar_mods: &[crate::jar_mods::OwnJarMod],
        (held, wall): (Vec<crate::mods::content::LockedItem>, Option<Wall>),
    ) -> LauncherResult<(Snapshot, u64)> {
        let _writing = self.writing();
        let (mut snapshot, skipped) = self.take_in_unlocked(
            source,
            origin,
            previous,
            &|_| false,
            Some((jar_folder, jar_mods)),
        )?;
        snapshot.held = held;
        snapshot.wall = wall;
        self.publish(&snapshot)?;
        Ok((snapshot, skipped))
    }

    /// Lists `snapshot` as a backup. The caller holds [`Self::writing`] from before its
    /// files went in.
    pub(crate) fn publish(&self, snapshot: &Snapshot) -> LauncherResult<()> {
        self.save_manifest(&self.manifest_path(&snapshot.info.id), snapshot)
    }

    /// [`Self::create_leaving_out`] without a backup to show: the files go into
    /// the store, and the snapshot is the caller's to [`Self::pin`]. Until it
    /// is pinned, a `collect` may take its files away.
    pub fn take_in(
        &self,
        source: &Path,
        origin: Origin,
        previous: Option<&Snapshot>,
        leave_out: &dyn Fn(&str) -> bool,
    ) -> LauncherResult<(Snapshot, u64)> {
        let _writing = self.writing();
        self.take_in_unlocked(source, origin, previous, leave_out, None)
    }

    fn take_in_unlocked(
        &self,
        source: &Path,
        origin: Origin,
        previous: Option<&Snapshot>,
        leave_out: &dyn Fn(&str) -> bool,
        jars: Option<(&Path, &[crate::jar_mods::OwnJarMod])>,
    ) -> LauncherResult<(Snapshot, u64)> {
        // Never through a link in place of the folder.
        if !fs::symlink_metadata(source).is_ok_and(|m| m.is_dir()) {
            return Err(LauncherError::new(
                ErrorCode::InvalidInput,
                "There’s nothing to back up yet.",
            ));
        }
        let known: HashMap<&str, &FileEntry> = previous
            .map(|p| p.files.iter().map(|f| (f.path.as_str(), f)).collect())
            .unwrap_or_default();
        let (mut found, skipped) = walk(source)?;
        found.retain(|(path, _, _)| !leave_out(path));
        let mut files = Vec::with_capacity(found.len());
        let (mut total_bytes, mut new_bytes) = (0u64, 0u64);
        for (path, full, meta) in found {
            let (listed, modified) = (meta.len(), meta.modified_ms());
            let reused = known.get(path.as_str()).filter(|f| {
                f.size == listed
                    && f.modified_ms == modified
                    && self.object_path(&f.sha256).is_file()
            });
            // The size of what was stored, which a restore checks.
            let (sha256, size) = match reused {
                Some(entry) => (entry.sha256.clone(), listed),
                None => {
                    let (sha256, added, size) = self.put(|| full.open(), listed)?;
                    if added {
                        new_bytes = new_bytes.saturating_add(size);
                    }
                    (sha256, size)
                }
            };
            total_bytes = total_bytes.saturating_add(size);
            files.push(FileEntry {
                path,
                size,
                sha256,
                modified_ms: modified,
            });
        }
        let mut jar_mods = Vec::new();
        for (folder, listed) in jars
            .into_iter()
            .flat_map(|(f, l)| l.iter().map(move |j| (f, j)))
        {
            let name = format!("{}.jar", listed.sha1.as_str());
            let open = || {
                crate::storage::plain::open(folder, Path::new(&name))?
                    .ok_or_else(|| std::io::Error::from(std::io::ErrorKind::NotFound))
            };
            let (sha256, added, size) = self.put(open, crate::jar_mods::MAX_FILE_BYTES)?;
            if added {
                new_bytes = new_bytes.saturating_add(size);
            }
            total_bytes = total_bytes.saturating_add(size);
            jar_mods.push(KeptJarMod {
                listed: crate::jar_mods::OwnJarMod {
                    size,
                    ..listed.clone()
                },
                sha256,
            });
        }
        // Later than the newest of its scope even when the clock stepped back or
        // ticks coarsely: pruning keeps the newest, so it must be this one.
        let newest = self
            .latest(origin.instance_id, &origin.scope)
            .map(|s| s.info.created_at);
        let created_at = after(Utc::now(), newest);
        let snapshot = Snapshot {
            schema_version: SCHEMA_VERSION,
            info: SnapshotInfo {
                id: Uuid::new_v4().to_string(),
                instance_id: origin.instance_id,
                instance_name: origin.instance_name,
                version_label: origin.version_label,
                version_id: Some(origin.version_id),
                loader: origin.loader,
                scope: origin.scope,
                reason: origin.reason,
                created_at,
                file_count: files.len() as u64,
                total_bytes,
                new_bytes,
            },
            files,
            jar_mods,
            held: Vec::new(),
            wall: None,
        };
        Ok((snapshot, skipped))
    }

    /// True when `source` has exactly the files, sizes and times of `previous`.
    pub fn unchanged(source: &Path, previous: &Snapshot) -> bool {
        Self::unchanged_leaving_out(source, previous, &|_| false)
    }

    /// [`Self::unchanged`] with the files `leave_out` names left out of both.
    pub fn unchanged_leaving_out(
        source: &Path,
        previous: &Snapshot,
        leave_out: &dyn Fn(&str) -> bool,
    ) -> bool {
        let Ok((mut found, _)) = walk(source) else {
            return false;
        };
        found.retain(|(path, _, _)| !leave_out(path));
        let kept: Vec<&FileEntry> = previous
            .files
            .iter()
            .filter(|f| !leave_out(&f.path))
            .collect();
        found.len() == kept.len()
            && found.iter().zip(kept).all(|((path, _, meta), entry)| {
                *path == entry.path
                    && meta.len() == entry.size
                    && meta.modified_ms() == entry.modified_ms
            })
    }

    /// Bytes a new snapshot of `source` may add to the store: the files that
    /// differ from `previous` by path, size or time (all of them without one).
    /// An upper bound: a changed file with the same content is stored once. Sizes the
    /// game set never wrap the sum: it stops at `u64::MAX`, which no space check passes.
    pub fn new_bytes_at_most(source: &Path, previous: Option<&Snapshot>) -> LauncherResult<u64> {
        let (found, _) = walk(source)?;
        let known: HashMap<&str, &FileEntry> = previous
            .map(|p| p.files.iter().map(|f| (f.path.as_str(), f)).collect())
            .unwrap_or_default();
        Ok(found
            .iter()
            .filter(|(path, _, meta)| {
                known.get(path.as_str()).is_none_or(|entry| {
                    entry.size != meta.len() || entry.modified_ms != meta.modified_ms()
                })
            })
            .try_fold(0u64, |sum, (_, _, meta)| sum.checked_add(meta.len()))
            .unwrap_or(u64::MAX))
    }

    /// Every readable snapshot, newest first.
    /// Every snapshot, or none when one could not be read (busy, damaged, too
    /// big or from a newer launcher): for callers that delete what no
    /// snapshot names, where a partial list would lose what one needs.
    pub fn list_whole(&self) -> Option<Vec<Snapshot>> {
        every_manifest(&self.snapshots(), self.manifest_limit)
    }

    pub fn list(&self) -> Vec<Snapshot> {
        let Ok(entries) = fs::read_dir(self.snapshots()) else {
            return Vec::new();
        };
        let mut snapshots: Vec<Snapshot> = entries
            .filter_map(Result::ok)
            .filter(|e| e.path().extension().is_some_and(|x| x == "json"))
            .filter_map(|e| read_manifest(&e.path(), self.manifest_limit))
            .collect();
        snapshots.sort_by_key(|s| std::cmp::Reverse(s.info.created_at));
        snapshots
    }

    pub fn load(&self, id: &str) -> LauncherResult<Snapshot> {
        // Only the form the store writes: no braces, `urn:` or other spellings in a path.
        if !Uuid::parse_str(id).is_ok_and(|uuid| uuid.hyphenated().to_string() == id) {
            return Err(not_found());
        }
        read_manifest(&self.manifest_path(id), self.manifest_limit).ok_or_else(not_found)
    }

    /// The objects of `snapshot` that are missing or hold other bytes than it lists.
    pub fn unsound_objects(&self, snapshot: &Snapshot) -> Vec<String> {
        let mut checked: HashSet<&str> = HashSet::new();
        let mut unsound = Vec::new();
        for (sha256, listed) in snapshot.objects() {
            if !checked.insert(sha256) {
                continue;
            }
            let sound = fs::File::open(self.object_path(sha256)).is_ok_and(|mut file| {
                let mut hasher = Sha256::new();
                let mut buffer = vec![0u8; 256 * 1024];
                let mut size = 0u64;
                loop {
                    match file.read(&mut buffer) {
                        Ok(0) => break,
                        Ok(n) => {
                            hasher.update(&buffer[..n]);
                            size += n as u64;
                        }
                        Err(_) => return false,
                    }
                }
                size == listed && hex::encode(hasher.finalize()) == sha256
            });
            if !sound {
                unsound.push(sha256.to_owned());
            }
        }
        unsound
    }

    /// Removes a damaged object, so the next backup of the same file stores it again.
    pub fn drop_object(&self, sha256: &str) {
        if is_sha256(sha256) {
            let _ = fs::remove_file(self.object_path(sha256));
        }
    }

    /// The newest snapshot of `scope` of an installation.
    pub fn latest(&self, instance: InstanceId, scope: &Scope) -> Option<Snapshot> {
        self.list()
            .into_iter()
            .find(|s| s.info.instance_id == instance && s.info.scope == *scope)
    }

    /// Writes `snapshot` into `target`, which must not exist yet; every file is
    /// checked against its SHA-256. A failure leaves nothing behind.
    pub fn restore_into(&self, snapshot: &Snapshot, target: &Path) -> LauncherResult<()> {
        if target.exists() {
            return Err(LauncherError::internal(
                "The folder to restore into already exists.",
            ));
        }
        let result = (|| {
            fs::create_dir_all(target)
                .map_err(|e| LauncherError::from_io(&e, "Restoring the backup"))?;
            for entry in &snapshot.files {
                let relative = safe_relative(&entry.path).ok_or_else(damaged)?;
                let destination = target.join(relative);
                if let Some(parent) = destination.parent() {
                    fs::create_dir_all(parent)
                        .map_err(|e| LauncherError::from_io(&e, "Restoring the backup"))?;
                }
                let mut input =
                    fs::File::open(self.object_path(&entry.sha256)).map_err(|_| damaged())?;
                let mut output = fs::File::create(&destination)
                    .map_err(|e| LauncherError::from_io(&e, "Restoring the backup"))?;
                let mut hasher = Sha256::new();
                let mut buffer = vec![0u8; 256 * 1024];
                let mut size = 0u64;
                loop {
                    let n = input.read(&mut buffer).map_err(|_| damaged())?;
                    if n == 0 {
                        break;
                    }
                    hasher.update(&buffer[..n]);
                    size += n as u64;
                    output
                        .write_all(&buffer[..n])
                        .map_err(|e| LauncherError::from_io(&e, "Restoring the backup"))?;
                }
                if size != entry.size || hex::encode(hasher.finalize()) != entry.sha256 {
                    return Err(damaged());
                }
            }
            Ok(())
        })();
        if result.is_err() {
            let _ = fs::remove_dir_all(target);
        }
        result
    }

    /// Restores `snapshot` in place of `target`: written beside it first, then
    /// swapped in, so a failed restore keeps the current folder.
    pub fn restore_replacing(&self, snapshot: &Snapshot, target: &Path) -> LauncherResult<()> {
        let tag = Uuid::new_v4().simple().to_string();
        let name = target
            .file_name()
            .and_then(|n| n.to_str())
            .unwrap_or("restore");
        let staged = target.with_file_name(format!("{name}.restoring-{tag}"));
        self.restore_into(snapshot, &staged)?;
        let old = target.with_file_name(format!("{name}.replaced-{tag}"));
        if target.exists()
            && let Err(e) = crate::storage::atomic::rename(target, &old)
        {
            let _ = fs::remove_dir_all(&staged);
            return Err(LauncherError::from_io(&e, "Restoring the backup"));
        }
        if let Err(e) = crate::storage::atomic::rename(&staged, target) {
            // Put the current folder back.
            let _ = crate::storage::atomic::rename(&old, target);
            let _ = fs::remove_dir_all(&staged);
            return Err(LauncherError::from_io(&e, "Restoring the backup"));
        }
        let _ = fs::remove_dir_all(&old);
        Ok(())
    }

    /// [`Self::restore_replacing`] of a whole installation that keeps the
    /// current `keep` folder (its worlds, `saves`) as it is now: the snapshot's
    /// files under it are not written, and the current folder moves into the
    /// restored one before the swap.
    pub fn restore_replacing_keeping(
        &self,
        snapshot: &Snapshot,
        target: &Path,
        keep: &str,
    ) -> LauncherResult<()> {
        let prefix = format!("{keep}/");
        let mut without = snapshot.clone();
        without
            .files
            .retain(|f| f.path != keep && !f.path.starts_with(&prefix));
        let tag = Uuid::new_v4().simple().to_string();
        let name = target
            .file_name()
            .and_then(|n| n.to_str())
            .unwrap_or("restore");
        let staged = target.with_file_name(format!("{name}.restoring-{tag}"));
        self.restore_into(&without, &staged)?;
        let kept = target.join(keep);
        let moved = staged.join(keep);
        let carried = fs::symlink_metadata(&kept).is_ok_and(|m| m.is_dir());
        if carried && let Err(e) = crate::storage::atomic::rename(&kept, &moved) {
            let _ = fs::remove_dir_all(&staged);
            return Err(LauncherError::from_io(&e, "Restoring the backup"));
        }
        let put_back = |target_ready: bool| {
            let restored_kept =
                !carried || (target_ready && crate::storage::atomic::rename(&moved, &kept).is_ok());
            if restored_kept {
                let _ = fs::remove_dir_all(&staged);
            }
        };
        let old = target.with_file_name(format!("{name}.replaced-{tag}"));
        if target.exists()
            && let Err(e) = crate::storage::atomic::rename(target, &old)
        {
            put_back(true);
            return Err(LauncherError::from_io(&e, "Restoring the backup"));
        }
        if let Err(e) = crate::storage::atomic::rename(&staged, target) {
            let target_back = !old.exists() || crate::storage::atomic::rename(&old, target).is_ok();
            put_back(target_back);
            return Err(LauncherError::from_io(&e, "Restoring the backup"));
        }
        let _ = fs::remove_dir_all(&old);
        Ok(())
    }

    /// Deletes a snapshot's manifest; its objects go with the next `collect`.
    pub fn delete(&self, id: &str) -> LauncherResult<()> {
        self.load(id)?;
        fs::remove_file(self.manifest_path(id))
            .map_err(|e| LauncherError::from_io(&e, "Deleting the backup"))
    }

    /// Removes objects no snapshot or pin refers to; returns the bytes freed. Waits
    /// for a snapshot being written, and removes nothing unless every manifest and pin
    /// was read: one it could not read may still need any object.
    pub fn collect(&self) -> u64 {
        let _alone = self.gate.write().unwrap_or_else(PoisonError::into_inner);
        let (Some(snapshots), Some(pins)) = (
            every_manifest(&self.snapshots(), self.manifest_limit),
            every_manifest(&self.pins(), self.manifest_limit),
        ) else {
            return 0;
        };
        let referenced: HashSet<String> = snapshots
            .into_iter()
            .chain(pins)
            .flat_map(|s| {
                s.objects()
                    .map(|(sha256, _)| sha256.to_owned())
                    .collect::<Vec<_>>()
            })
            .collect();
        let mut freed = 0;
        let Ok(prefixes) = fs::read_dir(self.objects()) else {
            return 0;
        };
        for prefix in prefixes.filter_map(Result::ok) {
            let Ok(objects) = fs::read_dir(prefix.path()) else {
                continue;
            };
            for object in objects.filter_map(Result::ok) {
                let name = object.file_name().to_string_lossy().into_owned();
                if !referenced.contains(&name) {
                    let size = object.metadata().map_or(0, |m| m.len());
                    if fs::remove_file(object.path()).is_ok() {
                        freed += size;
                    }
                }
            }
        }
        // What is on its way in (a copy being hashed, a download) stays; what
        // an earlier run left behind goes.
        let stale = std::time::SystemTime::now() - std::time::Duration::from_secs(60 * 60);
        if let Ok(entries) = fs::read_dir(self.root.join("staging")) {
            for entry in entries.filter_map(Result::ok) {
                let old = entry
                    .metadata()
                    .and_then(|m| m.modified())
                    .is_ok_and(|t| t < stale);
                if old {
                    let _ = fs::remove_file(entry.path());
                }
            }
        }
        freed
    }

    /// Deletes the oldest automatic snapshots of `scope` beyond `keep`.
    pub fn prune(&self, instance: InstanceId, scope: &Scope, keep: usize) -> usize {
        self.prune_made_for(instance, scope, Reason::AfterPlay, keep)
    }

    /// Keeps the newest `keep` snapshots of `scope` made for `reason`.
    pub fn prune_made_for(
        &self,
        instance: InstanceId,
        scope: &Scope,
        reason: Reason,
        keep: usize,
    ) -> usize {
        let old: Vec<String> = self
            .list()
            .into_iter()
            .filter(|s| {
                s.info.instance_id == instance && s.info.scope == *scope && s.info.reason == reason
            })
            .skip(keep)
            .map(|s| s.info.id)
            .collect();
        old.iter().filter(|id| self.delete(id).is_ok()).count()
    }

    /// Bytes the stored objects take.
    pub fn size(&self) -> u64 {
        let Ok(prefixes) = fs::read_dir(self.objects()) else {
            return 0;
        };
        prefixes
            .filter_map(Result::ok)
            .filter_map(|p| fs::read_dir(p.path()).ok())
            .flatten()
            .filter_map(Result::ok)
            .filter_map(|o| o.metadata().ok())
            .map(|m| m.len())
            .sum()
    }
}

/// `now`, or just after `newest` when that is not earlier.
fn after(now: DateTime<Utc>, newest: Option<DateTime<Utc>>) -> DateTime<Utc> {
    match newest {
        Some(newest) if newest >= now => newest + chrono::Duration::milliseconds(1),
        _ => now,
    }
}

/// What deleting snapshots frees, from the stored files they share: per
/// installation, the bytes only that installation's snapshots use; and together,
/// the bytes only the snapshots of installations in `group` use. A file used by
/// another installation's snapshot counts for neither. Sizes are the manifests'
/// (a restore checks every object against them), added without overflowing.
pub fn unshared_bytes(
    snapshots: &[Snapshot],
    group: impl Fn(InstanceId) -> bool,
    held: &HashSet<String>,
) -> (HashMap<InstanceId, u64>, u64) {
    struct Use {
        size: u64,
        /// The one installation using it; `None` once a second one does.
        only: Option<InstanceId>,
        in_group: bool,
    }
    let mut uses: HashMap<&str, Use> = HashMap::new();
    for snapshot in snapshots {
        let id = snapshot.info.instance_id;
        let in_group = group(id);
        // A pin keeps its files whatever is deleted: they free nothing.
        for (sha256, size) in snapshot
            .objects()
            .filter(|(sha256, _)| !held.contains(*sha256))
        {
            uses.entry(sha256)
                .and_modify(|used| {
                    if used.only != Some(id) {
                        used.only = None;
                    }
                    used.in_group &= in_group;
                })
                .or_insert(Use {
                    size,
                    only: Some(id),
                    in_group,
                });
        }
    }
    let mut each: HashMap<InstanceId, u64> = HashMap::new();
    let mut together = 0_u64;
    for used in uses.into_values() {
        if let Some(id) = used.only {
            let bytes = each.entry(id).or_default();
            *bytes = bytes.saturating_add(used.size);
        }
        if used.in_group {
            together = together.saturating_add(used.size);
        }
    }
    (each, together)
}

fn not_found() -> LauncherError {
    LauncherError::new(
        ErrorCode::InvalidInput,
        "This backup doesn’t exist anymore.",
    )
}

fn damaged() -> LauncherError {
    LauncherError::new(
        ErrorCode::HashMismatch,
        "This backup is damaged and can’t be restored.",
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_stopped_restore_leaves_the_folder_it_replaced_and_nothing_else() {
        let dir = tempfile::tempdir().unwrap();
        let tag = |n: u8| format!("{n:032x}");
        let put = |name: &str| {
            fs::create_dir_all(dir.path().join(name)).unwrap();
            fs::write(dir.path().join(name).join("level.dat"), name).unwrap();
        };
        // Stopped between the two renames: only the folder moved aside is left.
        put(&format!("Island.restoring-{}", tag(1)));
        put(&format!("Island.replaced-{}", tag(1)));
        // Stopped after the swap: the old folder beside the restored one.
        put("Cave");
        put(&format!("Cave.replaced-{}", tag(2)));
        // Not ours: a world named so by the player.
        put("Notes.replaced-soon");
        tidy_restores(dir.path());
        let mut left: Vec<String> = fs::read_dir(dir.path())
            .unwrap()
            .map(|e| e.unwrap().file_name().into_string().unwrap())
            .collect();
        left.sort();
        assert_eq!(left, ["Cave", "Island", "Notes.replaced-soon"]);
        assert_eq!(
            fs::read_to_string(dir.path().join("Island/level.dat")).unwrap(),
            format!("Island.replaced-{}", tag(1))
        );
        assert_eq!(
            fs::read_to_string(dir.path().join("Cave/level.dat")).unwrap(),
            "Cave"
        );
    }

    /// A world file the game wrote while it still held it open: NTFS lists the size it
    /// had before, the file itself says the real one. The walk takes the file's, so a copy
    /// checked against it does not fail as "changed while copied" (a player's world move,
    /// 2026-12-10).
    #[cfg(windows)]
    #[test]
    fn a_file_written_while_held_open_is_walked_at_its_real_size() {
        use std::io::Write;
        let dir = tempfile::tempdir().unwrap();
        let world = dir.path().join("saves").join("W");
        fs::create_dir_all(world.join("region")).unwrap();
        let path = world.join("region").join("r.0.0.mca");
        fs::write(&path, b"0123456789").unwrap();
        let mut held = fs::OpenOptions::new().append(true).open(&path).unwrap();
        held.write_all(&vec![7u8; 1 << 20]).unwrap();
        held.flush().unwrap();
        let real = 10 + (1u64 << 20);
        let listed = fs::read_dir(world.join("region"))
            .unwrap()
            .flatten()
            .find(|e| e.file_name() == "r.0.0.mca")
            .map(|e| e.metadata().unwrap().len())
            .unwrap();
        let (found, _) = walk(&world).unwrap();
        assert_eq!(found.len(), 1);
        assert_eq!(found[0].2.len(), real, "the listing said {listed}");
        let target = dir.path().join("copy");
        crate::worlds::safety::copy_files(&found, &target).unwrap();
        assert_eq!(
            fs::metadata(target.join("region/r.0.0.mca")).unwrap().len(),
            real
        );
        drop(held);
    }

    /// A link the game left for the folder that holds the world (`saves`), checked
    /// before and swapped in since: the walk does not follow it.
    #[cfg(unix)]
    #[test]
    fn a_world_under_a_linked_saves_folder_is_never_walked() {
        let dir = tempfile::tempdir().unwrap();
        let outside = dir.path().join("outside");
        write(&outside, "W/marker.txt", "theirs");
        let game = dir.path().join("game");
        fs::create_dir(&game).unwrap();
        std::os::unix::fs::symlink(&outside, game.join("saves")).unwrap();
        assert!(walk(&game.join("saves/W")).is_err());
        // The same world in a real folder is walked.
        fs::remove_file(game.join("saves")).unwrap();
        write(&game, "saves/W/level.dat", "ours");
        let (found, _) = walk(&game.join("saves/W")).unwrap();
        assert_eq!(found.len(), 1);
    }

    /// A folder to back up that is a link, as a game or server in the sandbox may leave
    /// in place of its world, is never walked.
    #[cfg(unix)]
    #[test]
    fn a_linked_folder_is_never_backed_up() {
        let outside = tempfile::tempdir().unwrap();
        write(outside.path(), "secret.txt", "theirs");
        let dir = tempfile::tempdir().unwrap();
        let link = dir.path().join("world");
        std::os::unix::fs::symlink(outside.path(), &link).unwrap();
        assert!(walk(&link).is_err());
        let store = Store::new(&dir.path().join("data"));
        let taken = store.take_in(
            &link,
            origin(Scope::Installation, Reason::Manual),
            None,
            &|_| false,
        );
        assert!(taken.is_err());
    }

    /// Links inside the folder, to a folder or to a file, are skipped and never read
    ///
    #[cfg(unix)]
    #[test]
    fn links_inside_the_folder_are_never_followed() {
        let outside = tempfile::tempdir().unwrap();
        write(outside.path(), "marker.txt", "theirs");
        let dir = tempfile::tempdir().unwrap();
        let world = dir.path().join("world");
        write(&world, "level.dat", "level");
        write(&world, "region/r.0.0.mca", "region");
        std::os::unix::fs::symlink(outside.path(), world.join("linked")).unwrap();
        std::os::unix::fs::symlink(outside.path().join("marker.txt"), world.join("a.dat")).unwrap();
        let (found, skipped) = walk(&world).unwrap();
        let paths: Vec<&str> = found.iter().map(|(p, _, _)| p.as_str()).collect();
        assert_eq!(paths, ["level.dat", "region/r.0.0.mca"]);
        assert_eq!(skipped, 2);
        // Size and time read as before, so snapshots made by an older launcher still
        // count their files unchanged.
        let meta = fs::metadata(world.join("region/r.0.0.mca")).unwrap();
        assert_eq!(found[1].2.len(), meta.len());
        assert_eq!(found[1].2.modified_ms(), millis(meta.modified().ok()));
        let store = Store::new(&dir.path().join("data"));
        let (snapshot, _) = store
            .take_in(
                &world,
                origin(Scope::Installation, Reason::Manual),
                None,
                &|_| false,
            )
            .unwrap();
        assert_eq!(snapshot.files.len(), 2);
    }

    /// A file that grows or shrinks after the walk listed it (a live backup) is stored
    /// as far as read, never past its listed size, and its length is what the entry
    /// records: the snapshot still restores.
    #[test]
    fn a_file_changing_after_the_walk_is_stored_within_its_listed_size() {
        let dir = tempfile::tempdir().unwrap();
        let world = dir.path().join("world");
        write(&world, "grows.dat", "12345678");
        write(&world, "shrinks.dat", "12345678");
        let (found, _) = walk(&world).unwrap();
        let store = Store::new(&dir.path().join("data"));
        fs::write(world.join("grows.dat"), "1234567890abcdef").unwrap();
        fs::write(world.join("shrinks.dat"), "1234").unwrap();
        for ((path, place, meta), kept) in found.iter().zip(["12345678", "1234"]) {
            assert_eq!(meta.len(), 8, "{path}");
            let (sha256, _, len) = store.put(|| place.open(), meta.len()).unwrap();
            assert_eq!(len, kept.len() as u64, "{path}");
            let object = store.object_file(&sha256).unwrap();
            assert_eq!(fs::read(object).unwrap(), kept.as_bytes(), "{path}");
        }
    }

    /// A file, or a folder on its way, swapped for a link after the walk listed it is
    /// not read: the store takes only the file the walk found.
    #[cfg(unix)]
    #[test]
    fn a_file_or_folder_swapped_for_a_link_after_the_walk_is_not_read() {
        let outside = tempfile::tempdir().unwrap();
        write(outside.path(), "r.0.0.mca", "theirs");
        let dir = tempfile::tempdir().unwrap();
        let world = dir.path().join("world");
        write(&world, "level.dat", "level");
        write(&world, "region/r.0.0.mca", "region");
        let (found, _) = walk(&world).unwrap();
        let store = Store::new(&dir.path().join("data"));

        fs::rename(world.join("level.dat"), dir.path().join("level.dat")).unwrap();
        std::os::unix::fs::symlink(outside.path().join("r.0.0.mca"), world.join("level.dat"))
            .unwrap();
        fs::rename(world.join("region"), dir.path().join("region")).unwrap();
        std::os::unix::fs::symlink(outside.path(), world.join("region")).unwrap();
        for (path, place, _) in &found {
            assert!(place.open().is_err(), "{path}");
            assert!(store.put(|| place.open(), 8).is_err(), "{path}");
        }
        assert_eq!(store.size(), 0);
    }

    /// A folder to back up, renamed away while its files wait to be read, still gives
    /// its own files, not those of what took its place.
    #[cfg(unix)]
    #[test]
    fn found_files_are_read_from_the_folder_that_was_walked() {
        let dir = tempfile::tempdir().unwrap();
        let world = dir.path().join("world");
        write(&world, "level.dat", "level");
        let (found, _) = walk(&world).unwrap();
        fs::rename(&world, dir.path().join("moved")).unwrap();
        write(&world, "level.dat", "other");
        let mut text = String::new();
        found[0]
            .1
            .open()
            .unwrap()
            .read_to_string(&mut text)
            .unwrap();
        assert_eq!(text, "level");
    }

    /// While a thread keeps swapping a part of the world for a link to a folder or file
    /// outside, as a mod of a hosted world's server could during a live backup, no walk
    /// lists and no snapshot holds what is outside.
    #[cfg(unix)]
    fn race(swap_folder: bool) {
        use std::sync::Arc;
        use std::sync::atomic::{AtomicBool, Ordering};
        use std::time::{Duration, Instant};
        const MARKER: &str = "outside the world";
        let outside = tempfile::tempdir().unwrap();
        write(outside.path(), "marker.txt", MARKER);
        write(outside.path(), "level.dat", MARKER);
        let dir = tempfile::tempdir().unwrap();
        let world = dir.path().join("world");
        write(&world, "level.dat", "level");
        write(&world, "sub/level.dat", "in the world");
        let (name, target) = if swap_folder {
            ("sub", outside.path().to_path_buf())
        } else {
            ("level.dat", outside.path().join("marker.txt"))
        };
        let stop = Arc::new(AtomicBool::new(false));
        let swapper = {
            let (stop, world, hidden) = (stop.clone(), world.clone(), dir.path().join("hidden"));
            std::thread::spawn(move || {
                let here = world.join(name);
                while !stop.load(Ordering::Relaxed) {
                    let _ = fs::rename(&here, &hidden);
                    let _ = std::os::unix::fs::symlink(&target, &here);
                    std::thread::yield_now();
                    let _ = fs::remove_file(&here);
                    let _ = fs::rename(&hidden, &here);
                }
            })
        };
        let marker = hex::encode(Sha256::digest(MARKER.as_bytes()));
        let store = Store::new(&dir.path().join("data"));
        let started = Instant::now();
        let mut rounds = 0;
        // A busy disk takes a round slowly: it still gets the rounds the race needs.
        while rounds < 2000 && (rounds <= 10 || started.elapsed() < Duration::from_millis(1500)) {
            rounds += 1;
            if let Ok((found, _)) = walk(&world) {
                assert!(found.iter().all(|(p, _, _)| !p.contains("marker")));
            }
            let taken = store.take_in(
                &world,
                origin(Scope::Installation, Reason::Manual),
                None,
                &|_| false,
            );
            if let Ok((snapshot, _)) = taken {
                assert!(snapshot.files.iter().all(|f| f.sha256 != marker));
            }
        }
        stop.store(true, Ordering::Relaxed);
        swapper.join().unwrap();
        assert!(store.object_file(&marker).is_none());
    }

    #[cfg(unix)]
    #[test]
    fn a_folder_swapped_for_a_link_during_a_backup_is_never_walked() {
        race(true);
    }

    #[cfg(unix)]
    #[test]
    fn a_file_swapped_for_a_link_during_a_backup_is_never_read() {
        race(false);
    }

    fn origin(scope: Scope, reason: Reason) -> Origin {
        Origin {
            instance_id: InstanceId::generate(),
            instance_name: "A".into(),
            version_label: "Minecraft 1.21.1".into(),
            version_id: "1.21.1".into(),
            loader: None,
            scope,
            reason,
        }
    }

    fn write(dir: &Path, path: &str, text: &str) {
        let file = dir.join(path);
        fs::create_dir_all(file.parent().unwrap()).unwrap();
        fs::write(file, text).unwrap();
    }

    #[test]
    fn a_manifest_too_large_to_read_back_is_never_written() {
        let dir = tempfile::tempdir().unwrap();
        let data = dir.path().join("data");
        let source = dir.path().join("world");
        for i in 0..50 {
            write(&source, &format!("file-{i:03}.txt"), "x");
        }
        let store = Store::new(&data).with_manifest_limit(2048);
        let error = store
            .create(&source, origin(Scope::Installation, Reason::Manual), None)
            .unwrap_err();
        assert_eq!(error.code, ErrorCode::InvalidInput);
        assert!(store.list().is_empty());
        assert!(
            Store::new(&data)
                .create(&source, origin(Scope::Installation, Reason::Manual), None)
                .is_ok()
        );
    }

    #[test]
    fn unshared_bytes_are_what_deleting_snapshots_frees() {
        let dir = tempfile::tempdir().unwrap();
        let store = Store::new(&dir.path().join("data"));
        let (a, b, c) = (
            InstanceId::generate(),
            InstanceId::generate(),
            InstanceId::generate(),
        );
        let make = |id: InstanceId, folder: &str, files: &[(&str, &str)]| {
            let folder = dir.path().join(folder);
            for (path, text) in files {
                write(&folder, path, text);
            }
            let mut o = origin(Scope::Installation, Reason::Manual);
            o.instance_id = id;
            store.create(&folder, o, None).unwrap();
        };
        // A uses its own file twice and changes it; the jar is A's and B's; "ccccc"
        // is B's and C's.
        make(
            a,
            "a1",
            &[
                ("mods/shared.jar", "mod"),
                ("a.dat", "aaaa"),
                ("copy.dat", "aaaa"),
            ],
        );
        make(a, "a2", &[("mods/shared.jar", "mod"), ("a.dat", "aaaaaa")]);
        make(
            b,
            "b",
            &[
                ("mods/shared.jar", "mod"),
                ("b.dat", "bb"),
                ("bc.dat", "ccccc"),
            ],
        );
        make(c, "c", &[("bc.dat", "ccccc"), ("c.dat", "c")]);
        let snapshots = store.list();
        let (each, together) = unshared_bytes(&snapshots, |id| id == a || id == c, &HashSet::new());
        assert_eq!(each.get(&a), Some(&(4 + 6)), "the same file once");
        assert_eq!(each.get(&b), Some(&2));
        assert_eq!(each.get(&c), Some(&1));
        assert_eq!(together, 4 + 6 + 1, "files B also uses stay");
        // Together can be more than each: what B and C share counts for the pair.
        assert_eq!(
            unshared_bytes(&snapshots, |id| id != a, &HashSet::new()).1,
            2 + 5 + 1
        );

        // Deleting all of A's snapshots frees what was said, and the jar is then B's.
        for s in snapshots.iter().filter(|s| s.info.instance_id == a) {
            store.delete(&s.info.id).unwrap();
        }
        assert_eq!(store.collect(), 4 + 6);
        let snapshots = store.list();
        let (each, together) = unshared_bytes(&snapshots, |_| true, &HashSet::new());
        assert_eq!(each.get(&b), Some(&(3 + 2)));
        assert_eq!(each.get(&a), None);
        assert_eq!(together, 3 + 2 + 5 + 1);
        for s in &snapshots {
            store.delete(&s.info.id).unwrap();
        }
        assert_eq!(store.collect(), together);
    }

    #[test]
    fn the_newest_snapshot_is_kept_when_the_clock_steps_back() {
        let dir = tempfile::tempdir().unwrap();
        let store = Store::new(&dir.path().join("data"));
        let world = dir.path().join("World");
        let o = origin(Scope::Installation, Reason::BeforeUpdate);
        let id = o.instance_id;
        let again = || Origin {
            instance_id: id,
            ..origin(Scope::Installation, Reason::BeforeUpdate)
        };
        write(&world, "level.dat", "a");
        let (mut first, _) = store.create(&world, o, None).unwrap();
        // The first one written an hour ahead, as by a clock that then stepped back.
        first.info.created_at += chrono::Duration::hours(1);
        crate::storage::document::save(&store.manifest_path(&first.info.id), &first, None).unwrap();
        write(&world, "level.dat", "bb");
        let (second, _) = store.create(&world, again(), None).unwrap();
        assert!(second.info.created_at > first.info.created_at);
        assert_eq!(
            store.prune_made_for(id, &Scope::Installation, Reason::BeforeUpdate, 1),
            1
        );
        assert!(
            store.load(&second.info.id).is_ok(),
            "the one just made stays"
        );
        assert!(store.load(&first.info.id).is_err());
        let now = Utc::now();
        assert_eq!(after(now, None), now);
        assert_eq!(after(now, Some(now - chrono::Duration::seconds(1))), now);
        assert!(after(now, Some(now)) > now);
    }

    #[test]
    fn unshared_bytes_never_overflow() {
        assert_eq!(
            unshared_bytes(&[], |_| true, &HashSet::new()),
            (HashMap::new(), 0)
        );
        let dir = tempfile::tempdir().unwrap();
        let store = Store::new(&dir.path().join("data"));
        let world = dir.path().join("World");
        write(&world, "level.dat", "level");
        let (mut snapshot, _) = store
            .create(&world, origin(Scope::Installation, Reason::Manual), None)
            .unwrap();
        // An edited manifest: sizes no disk holds.
        snapshot.files = ["a", "b"]
            .map(|c| FileEntry {
                path: c.into(),
                size: u64::MAX,
                sha256: c.repeat(64),
                modified_ms: 0,
            })
            .into();
        let id = snapshot.info.instance_id;
        let (each, together) = unshared_bytes(&[snapshot], |_| true, &HashSet::new());
        assert_eq!(each.get(&id), Some(&u64::MAX));
        assert_eq!(together, u64::MAX);
    }

    #[test]
    fn snapshots_are_incremental_and_deduplicated() {
        let dir = tempfile::tempdir().unwrap();
        let store = Store::new(&dir.path().join("data"));
        let world = dir.path().join("World");
        write(&world, "level.dat", "level");
        write(&world, "region/r.0.0.mca", &"x".repeat(1000));
        write(&world, "copy.dat", "level");
        let (first, _) = store
            .create(&world, origin(Scope::Installation, Reason::Manual), None)
            .unwrap();
        assert_eq!(first.info.file_count, 3);
        assert_eq!(first.info.total_bytes, 1010);
        assert_eq!(
            first.info.new_bytes, 1005,
            "identical files are stored once"
        );

        // Only the changed file is new; the unchanged ones are not even read.
        std::thread::sleep(std::time::Duration::from_millis(20));
        write(&world, "level.dat", "level 2");
        let (second, _) = store
            .create(
                &world,
                origin(Scope::Installation, Reason::Manual),
                Some(&first),
            )
            .unwrap();
        assert_eq!(second.info.new_bytes, 7);
        assert!(!Store::unchanged(&world, &first));
        assert!(Store::unchanged(&world, &second));
        assert_eq!(store.list().len(), 2);
        assert_eq!(store.size(), 1012);

        // Deleting the first snapshot frees nothing: "level" is still copy.dat.
        store.delete(&first.info.id).unwrap();
        assert_eq!(store.collect(), 0);
        let restored = dir.path().join("restored");
        store
            .restore_into(&store.load(&second.info.id).unwrap(), &restored)
            .unwrap();
        assert_eq!(
            fs::read_to_string(restored.join("level.dat")).unwrap(),
            "level 2"
        );
        assert_eq!(
            fs::read_to_string(restored.join("copy.dat")).unwrap(),
            "level"
        );
        // Deleting the last one frees everything.
        store.delete(&second.info.id).unwrap();
        assert_eq!(store.collect(), 1012);
        assert_eq!(store.size(), 0);
    }

    #[test]
    fn a_pin_keeps_its_files_without_being_a_backup() {
        let dir = tempfile::tempdir().unwrap();
        let store = Store::new(&dir.path().join("data"));
        let world = dir.path().join("saves").join("World");
        write(&world, "level.dat", "pinned");
        let scope = Scope::World {
            name: "World".into(),
        };
        let (snapshot, _) = store
            .take_in(&world, origin(scope, Reason::BeforeSync), None, &|_| false)
            .unwrap();
        assert!(store.list().is_empty(), "taken in, not a backup");
        store.pin("sync-abc", &snapshot).unwrap();
        assert!(store.list().is_empty(), "a pin is never listed");
        store.collect();
        assert!(store.object_file(&snapshot.files[0].sha256).is_some());
        assert_eq!(store.pinned("sync-abc"), Some(snapshot.clone()));
        for bad in ["", "../x", "a/b", "a.b", &"x".repeat(65)] {
            assert!(store.pin(bad, &snapshot).is_err(), "{bad}");
            assert_eq!(store.pinned(bad), None);
        }
        // What is on its way in stays; what an earlier run left goes.
        let staging = store.staging().unwrap();
        fs::write(staging.join("fresh"), "x").unwrap();
        let old = staging.join("old");
        fs::write(&old, "x").unwrap();
        fs::File::options()
            .write(true)
            .open(&old)
            .unwrap()
            .set_modified(std::time::SystemTime::now() - std::time::Duration::from_secs(2 * 3600))
            .unwrap();
        store.unpin("sync-abc");
        store.collect();
        assert!(store.object_file(&snapshot.files[0].sha256).is_none());
        assert!(staging.join("fresh").exists() && !old.exists());
    }

    #[test]
    fn a_restore_replaces_the_folder_or_keeps_it() {
        let dir = tempfile::tempdir().unwrap();
        let store = Store::new(&dir.path().join("data"));
        let world = dir.path().join("saves").join("World");
        write(&world, "level.dat", "old");
        let (snapshot, _) = store
            .create(
                &world,
                origin(
                    Scope::World {
                        name: "World".into(),
                    },
                    Reason::Manual,
                ),
                None,
            )
            .unwrap();
        write(&world, "level.dat", "new");
        write(&world, "extra.dat", "later");
        store.restore_replacing(&snapshot, &world).unwrap();
        assert_eq!(fs::read_to_string(world.join("level.dat")).unwrap(), "old");
        assert!(!world.join("extra.dat").exists(), "an exact restore");
        let leftovers: Vec<_> = fs::read_dir(world.parent().unwrap()).unwrap().collect();
        assert_eq!(leftovers.len(), 1, "no staging folders left");

        // A damaged object stops the restore and keeps the current folder.
        let object = store.object_path(&snapshot.files[0].sha256);
        fs::write(&object, "tampered").unwrap();
        write(&world, "level.dat", "current");
        assert_eq!(
            store.restore_replacing(&snapshot, &world).unwrap_err().code,
            ErrorCode::HashMismatch
        );
        assert_eq!(
            fs::read_to_string(world.join("level.dat")).unwrap(),
            "current"
        );
    }

    #[test]
    fn a_manifest_with_a_bad_hash_is_damaged_not_followed() {
        let dir = tempfile::tempdir().unwrap();
        let store = Store::new(&dir.path().join("data"));
        let world = dir.path().join("World");
        write(&world, "level.dat", "x");
        let (snapshot, _) = store
            .create(
                &world,
                origin(
                    Scope::World {
                        name: "World".into(),
                    },
                    Reason::Manual,
                ),
                None,
            )
            .unwrap();
        let path = store.manifest_path(&snapshot.info.id);
        let text = fs::read_to_string(&path).unwrap();
        for bad in ["a", "../../../../outside"] {
            fs::write(&path, text.replace(&snapshot.files[0].sha256, bad)).unwrap();
            assert!(store.load(&snapshot.info.id).is_err(), "{bad}");
            assert!(store.list().is_empty(), "{bad}");
        }
    }

    #[test]
    fn automatic_snapshots_are_pruned_manual_ones_kept() {
        let dir = tempfile::tempdir().unwrap();
        let store = Store::new(&dir.path().join("data"));
        let world = dir.path().join("World");
        write(&world, "level.dat", "a");
        let id = InstanceId::generate();
        let scope = Scope::World {
            name: "World".into(),
        };
        for reason in [
            Reason::Manual,
            Reason::AfterPlay,
            Reason::AfterPlay,
            Reason::AfterPlay,
        ] {
            let mut o = origin(scope.clone(), reason);
            o.instance_id = id;
            store.create(&world, o, None).unwrap();
            std::thread::sleep(std::time::Duration::from_millis(5));
        }
        assert_eq!(store.prune(id, &scope, 2), 1);
        let left: Vec<Reason> = store.list().iter().map(|s| s.info.reason).collect();
        assert_eq!(left, [Reason::AfterPlay, Reason::AfterPlay, Reason::Manual]);
        assert_eq!(
            store.latest(id, &scope).unwrap().info.reason,
            Reason::AfterPlay
        );
    }

    #[test]
    fn names_and_manifest_paths_cannot_leave_their_folder() {
        for bad in ["", ".", "..", "a/b", "a\\b", "C:", " x"] {
            assert!(!valid_world_name(bad), "{bad:?}");
        }
        assert!(valid_world_name("New World (1)"));
        for bad in ["../x", "a//b", "/abs", "a/../b", "a\0b"] {
            assert!(safe_relative(bad).is_none(), "{bad}");
        }
        assert!(safe_relative("region/r.0.0.mca").is_some());
        // A drive or `\` only means something to Windows; elsewhere they are names.
        for system in ["C:/x", "a\\b", "notes 12:00.txt"] {
            assert_eq!(safe_relative(system).is_none(), cfg!(windows), "{system}");
        }
        let dir = tempfile::tempdir().unwrap();
        let store = Store::new(dir.path());
        assert!(store.load("../../etc/passwd").is_err());
    }
}
