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

use std::collections::{HashMap, HashSet};
use std::fs;
use std::io::{Read, Write};
use std::path::{Path, PathBuf};
use std::time::UNIX_EPOCH;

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
pub fn valid_world_name(name: &str) -> bool {
    !name.is_empty()
        && name != "."
        && name != ".."
        && !name.contains(['/', '\\', ':', '\0'])
        && name.trim() == name
}

/// A manifest path: relative, `/`-separated, without `.`/`..` or drive letters.
pub(crate) fn safe_relative(path: &str) -> Option<PathBuf> {
    let mut out = PathBuf::new();
    for part in path.split('/') {
        if part.is_empty() || part == "." || part == ".." || part.contains(['\\', ':', '\0']) {
            return None;
        }
        out.push(part);
    }
    (!out.as_os_str().is_empty()).then_some(out)
}

/// A snapshot manifest; large worlds list many files.
fn read_manifest(path: &Path) -> Option<Snapshot> {
    use crate::storage::document::{self, Loaded};
    match document::load_limited::<Snapshot>(path, None, document::MAX_LARGE_DOCUMENT_BYTES) {
        // A hash also names the object's file: anything but 64 hex digits
        // (a damaged or edited manifest) would point elsewhere.
        Ok(Loaded::Valid(s) | Loaded::RecoveredFromBackup { value: s, .. })
            if s.files.iter().all(|f| is_sha256(&f.sha256)) =>
        {
            Some(s)
        }
        _ => None,
    }
}

fn is_sha256(text: &str) -> bool {
    text.len() == 64 && text.bytes().all(|b| matches!(b, b'0'..=b'9' | b'a'..=b'f'))
}

fn modified_ms(meta: &fs::Metadata) -> i64 {
    meta.modified()
        .ok()
        .and_then(|t| t.duration_since(UNIX_EPOCH).ok())
        .map_or(0, |d| i64::try_from(d.as_millis()).unwrap_or(i64::MAX))
}

/// Regular files under `dir`, sorted, with paths relative to it. Symbolic links
/// are skipped: the launcher never creates them and they may point anywhere.
/// A file found by [`walk`]: relative path, full path, metadata.
pub(crate) type Found = (String, PathBuf, fs::Metadata);

pub(crate) fn walk(dir: &Path) -> LauncherResult<(Vec<Found>, u64)> {
    // The root itself is a real folder: a game or server may have put a link (on
    // Windows a junction) in its place, which may lead anywhere.
    if fs::symlink_metadata(dir).is_ok_and(|m| !m.is_dir()) {
        return Err(LauncherError::invalid_input(
            "The folder you want to back up isn’t a regular folder.",
        ));
    }
    let mut files = Vec::new();
    let mut skipped = 0;
    let mut stack = vec![(dir.to_path_buf(), String::new())];
    while let Some((folder, prefix)) = stack.pop() {
        let entries = fs::read_dir(&folder)
            .map_err(|e| LauncherError::from_io(&e, "Reading the folder to back up"))?;
        for entry in entries {
            let entry =
                entry.map_err(|e| LauncherError::from_io(&e, "Reading the folder to back up"))?;
            let Some(name) = entry.file_name().to_str().map(str::to_owned) else {
                skipped += 1;
                continue;
            };
            let relative = if prefix.is_empty() {
                name
            } else {
                format!("{prefix}/{name}")
            };
            let kind = entry
                .file_type()
                .map_err(|e| LauncherError::from_io(&e, "Reading the folder to back up"))?;
            if kind.is_symlink() {
                skipped += 1;
            } else if kind.is_dir() {
                stack.push((entry.path(), relative));
            } else if kind.is_file() {
                let meta = entry
                    .metadata()
                    .map_err(|e| LauncherError::from_io(&e, "Reading the folder to back up"))?;
                files.push((relative, entry.path(), meta));
            }
        }
    }
    files.sort_by(|a, b| a.0.cmp(&b.0));
    Ok((files, skipped))
}

pub struct Store {
    root: PathBuf,
}

impl Store {
    /// The store under `data_root/backups`.
    pub fn new(data_root: &Path) -> Self {
        Self {
            root: data_root.join("backups"),
        }
    }

    /// A store of its own in `root`, such as the hosted worlds' (W9).
    pub fn at(root: PathBuf) -> Self {
        Self { root }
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
        fs::create_dir_all(self.pins())
            .map_err(|e| LauncherError::from_io(&e, "Writing the backup"))?;
        crate::storage::document::save(&path, snapshot, None)
            .map_err(|e| LauncherError::from_io(&e, "Writing the backup"))
    }

    /// The pin `name`, when it is there and sound.
    pub fn pinned(&self, name: &str) -> Option<Snapshot> {
        read_manifest(&self.pin_path(name)?)
    }

    /// Lets the pin `name` go; its files go with the next `collect`.
    pub fn unpin(&self, name: &str) {
        if let Some(path) = self.pin_path(name) {
            let _ = fs::remove_file(path);
        }
    }

    fn pinned_all(&self) -> Vec<Snapshot> {
        let Ok(entries) = fs::read_dir(self.pins()) else {
            return Vec::new();
        };
        entries
            .filter_map(Result::ok)
            .filter(|e| e.path().extension().is_some_and(|x| x == "json"))
            .filter_map(|e| read_manifest(&e.path()))
            .collect()
    }

    /// Copies `source` into the store while hashing it; returns the SHA-256 and
    /// whether the object was new.
    fn put(&self, source: &Path) -> LauncherResult<(String, bool)> {
        let staging = self.root.join("staging");
        fs::create_dir_all(&staging)
            .map_err(|e| LauncherError::from_io(&e, "Preparing the backup folder"))?;
        let temp = staging.join(Uuid::new_v4().to_string());
        let result = (|| {
            let mut input = fs::File::open(source)
                .map_err(|e| LauncherError::from_io(&e, "Reading a file to back up"))?;
            let mut output = fs::File::create(&temp)
                .map_err(|e| LauncherError::from_io(&e, "Writing the backup"))?;
            let mut hasher = Sha256::new();
            let mut buffer = vec![0u8; 256 * 1024];
            loop {
                let n = input
                    .read(&mut buffer)
                    .map_err(|e| LauncherError::from_io(&e, "Reading a file to back up"))?;
                if n == 0 {
                    break;
                }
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
            if target.is_file() {
                return Ok((sha256, false));
            }
            fs::create_dir_all(target.parent().unwrap_or(&self.root))
                .map_err(|e| LauncherError::from_io(&e, "Writing the backup"))?;
            crate::storage::atomic::rename(&temp, &target)
                .map_err(|e| LauncherError::from_io(&e, "Writing the backup"))?;
            Ok((sha256, true))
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
    /// names (a running world server's `session.lock`, which Windows will not
    /// let anyone read).
    pub fn create_leaving_out(
        &self,
        source: &Path,
        origin: Origin,
        previous: Option<&Snapshot>,
        leave_out: &dyn Fn(&str) -> bool,
    ) -> LauncherResult<(Snapshot, u64)> {
        let (snapshot, skipped) = self.take_in(source, origin, previous, leave_out)?;
        fs::create_dir_all(self.snapshots())
            .map_err(|e| LauncherError::from_io(&e, "Writing the backup"))?;
        crate::storage::document::save(&self.manifest_path(&snapshot.info.id), &snapshot, None)
            .map_err(|e| LauncherError::from_io(&e, "Writing the backup"))?;
        Ok((snapshot, skipped))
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
            let (size, modified) = (meta.len(), modified_ms(&meta));
            let reused = known.get(path.as_str()).filter(|f| {
                f.size == size && f.modified_ms == modified && self.object_path(&f.sha256).is_file()
            });
            let sha256 = match reused {
                Some(entry) => entry.sha256.clone(),
                None => {
                    let (sha256, added) = self.put(&full)?;
                    if added {
                        new_bytes += size;
                    }
                    sha256
                }
            };
            total_bytes += size;
            files.push(FileEntry {
                path,
                size,
                sha256,
                modified_ms: modified,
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
                    && modified_ms(meta) == entry.modified_ms
            })
    }

    /// Bytes a new snapshot of `source` may add to the store: the files that
    /// differ from `previous` by path, size or time (all of them without one).
    /// An upper bound: a changed file with the same content is stored once.
    pub fn new_bytes_at_most(source: &Path, previous: Option<&Snapshot>) -> LauncherResult<u64> {
        let (found, _) = walk(source)?;
        let known: HashMap<&str, &FileEntry> = previous
            .map(|p| p.files.iter().map(|f| (f.path.as_str(), f)).collect())
            .unwrap_or_default();
        Ok(found
            .iter()
            .filter(|(path, _, meta)| {
                known.get(path.as_str()).is_none_or(|entry| {
                    entry.size != meta.len() || entry.modified_ms != modified_ms(meta)
                })
            })
            .map(|(_, _, meta)| meta.len())
            .sum())
    }

    /// Every readable snapshot, newest first.
    pub fn list(&self) -> Vec<Snapshot> {
        let Ok(entries) = fs::read_dir(self.snapshots()) else {
            return Vec::new();
        };
        let mut snapshots: Vec<Snapshot> = entries
            .filter_map(Result::ok)
            .filter(|e| e.path().extension().is_some_and(|x| x == "json"))
            .filter_map(|e| read_manifest(&e.path()))
            .collect();
        snapshots.sort_by_key(|s| std::cmp::Reverse(s.info.created_at));
        snapshots
    }

    pub fn load(&self, id: &str) -> LauncherResult<Snapshot> {
        // Only the form the store writes: no braces, `urn:` or other spellings in a path.
        if !Uuid::parse_str(id).is_ok_and(|uuid| uuid.hyphenated().to_string() == id) {
            return Err(not_found());
        }
        read_manifest(&self.manifest_path(id)).ok_or_else(not_found)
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

    /// Removes objects no snapshot or pin refers to; returns the bytes freed.
    pub fn collect(&self) -> u64 {
        let referenced: HashSet<String> = self
            .list()
            .into_iter()
            .chain(self.pinned_all())
            .flat_map(|s| s.files.into_iter().map(|f| f.sha256))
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
        for file in &snapshot.files {
            uses.entry(file.sha256.as_str())
                .and_modify(|used| {
                    if used.only != Some(id) {
                        used.only = None;
                    }
                    used.in_group &= in_group;
                })
                .or_insert(Use {
                    size: file.size,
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
        let (each, together) = unshared_bytes(&snapshots, |id| id == a || id == c);
        assert_eq!(each.get(&a), Some(&(4 + 6)), "the same file once");
        assert_eq!(each.get(&b), Some(&2));
        assert_eq!(each.get(&c), Some(&1));
        assert_eq!(together, 4 + 6 + 1, "files B also uses stay");
        // Together can be more than each: what B and C share counts for the pair.
        assert_eq!(unshared_bytes(&snapshots, |id| id != a).1, 2 + 5 + 1);

        // Deleting all of A's snapshots frees what was said, and the jar is then B's.
        for s in snapshots.iter().filter(|s| s.info.instance_id == a) {
            store.delete(&s.info.id).unwrap();
        }
        assert_eq!(store.collect(), 4 + 6);
        let snapshots = store.list();
        let (each, together) = unshared_bytes(&snapshots, |_| true);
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
        assert_eq!(unshared_bytes(&[], |_| true), (HashMap::new(), 0));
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
        let (each, together) = unshared_bytes(&[snapshot], |_| true);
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
        for bad in ["../x", "a//b", "/abs", "a/../b", "C:/x", "a\\b"] {
            assert!(safe_relative(bad).is_none(), "{bad}");
        }
        assert!(safe_relative("region/r.0.0.mca").is_some());
        let dir = tempfile::tempdir().unwrap();
        let store = Store::new(dir.path());
        assert!(store.load("../../etc/passwd").is_err());
    }
}
