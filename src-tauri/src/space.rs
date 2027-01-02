//! "Not enough space": what is free on the data folder's disk, what the
//! launcher can clear by itself, and the other disks the data could move to.
//!
//! The clearing ("sweep") removes only shared files that no installation uses: game
//! files under `shared/clients`, `shared/libraries` and `shared/assets/objects`, Java
//! runtimes, and unfinished download pieces. What an installation uses is read from
//! every `install.lock.json`; when one of them cannot be read, nothing of that kind is
//! removed. Worlds, mods, screenshots, backups and the Maven tree of loaders (which world
//! servers also use) are never touched. A file removed by mistake would only be
//! downloaded again by Repair, but the reading is strict so that it does not happen.
//!
//! Links inside those folders are never followed. When a person has made one of the
//! folders themselves (`shared/libraries`, `shared/assets/objects`, a `runtimes` level) a
//! link to another drive, the sweep works there too: still only on unused folders named
//! by a content sum.

use std::collections::HashSet;
use std::fs;
use std::path::{Path, PathBuf};
use std::time::{Duration, SystemTime};

use serde::Serialize;

use crate::storage::document::{self, Peeked};
use crate::storage::models::InstallLock;
use crate::storage::paths::{DataRoot, JavaProvider};

/// Files written this recently are kept: an install that stopped may come back for them.
const FRESH: Duration = Duration::from_secs(60 * 60);
/// At most this many installation folders are read.
const MAX_INSTANCES: usize = 2_000;
/// At most this many entries are looked at in one folder.
const MAX_ENTRIES: usize = 400_000;
#[cfg(any(desktop, test))]
/// Smaller disks are not offered for the data (a phone in disk mode, a small stick).
const MIN_DISK: u64 = 16 * 1024 * 1024 * 1024;

/// What a sweep removes, or would remove.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Swept {
    pub bytes: u64,
    pub files: u64,
}

impl Swept {
    fn add(&mut self, bytes: u64) {
        self.bytes = self.bytes.saturating_add(bytes);
        self.files = self.files.saturating_add(1);
    }
}

/// Another disk of this computer the data could move to.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct OtherDisk {
    /// Where the disk is mounted: `D:\` on Windows, `/Volumes/Games` on a Mac.
    pub mount: String,
    /// How a person names it: `D:` on Windows, the volume's name elsewhere.
    pub name: String,
    pub free: u64,
}

/// The data folder's disk and what can be done about its space.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct SpaceView {
    /// Free bytes on the data folder's disk; `None` when the system did not say.
    pub free: Option<u64>,
    /// The data folder's disk as a person names it (`C:`), when there is a name.
    pub disk: Option<String>,
    /// What "Clear" would free.
    pub spare: Swept,
    /// The other disks with room, the freest first.
    pub disks: Vec<OtherDisk>,
}

/// What every installation uses, by kind. `None` for a kind means "unknown": a record
/// could not be read, so nothing of it may go.
#[derive(Debug, Default)]
struct Kept {
    /// Paths relative to the data folder, with `/`.
    paths: Option<HashSet<String>>,
    /// `shared/clients/<sha1>` and `shared/libraries/<sha1>` folders in use.
    folders: Option<HashSet<String>>,
    /// Runtime folders in use, by their archive's SHA-256.
    runtimes: Option<HashSet<String>>,
    /// Java majors a world's server runs on: every runtime of these stays.
    majors: HashSet<u16>,
}

fn is_hex(name: &str, len: usize) -> bool {
    name.len() == len && name.bytes().all(|b| b.is_ascii_hexdigit())
}

/// The `shared/<kind>/<sha1>` folder a path is in, if it is in one.
fn shared_folder(path: &str) -> Option<String> {
    let mut parts = path.split('/');
    let (shared, kind, sha) = (parts.next()?, parts.next()?, parts.next()?);
    (shared == "shared" && matches!(kind, "clients" | "libraries") && is_hex(sha, 40))
        .then(|| format!("shared/{kind}/{sha}"))
}

fn kept(root: &DataRoot) -> Kept {
    let mut paths = HashSet::new();
    let mut folders = HashSet::new();
    let mut runtimes = HashSet::new();
    let mut known = true;
    match fs::read_dir(root.instances_dir()) {
        Ok(entries) => {
            for (index, entry) in entries.enumerate() {
                let Ok(entry) = entry else {
                    known = false;
                    break;
                };
                if index >= MAX_INSTANCES {
                    known = false;
                    break;
                }
                // A plain file there (.DS_Store, desktop.ini) is no installation.
                if entry.file_type().is_ok_and(|kind| kind.is_file()) {
                    continue;
                }
                // Only read: a corrupt lock is left where it is, and counts as unknown.
                let lock = entry.path().join("install.lock.json");
                match document::peek_limited::<InstallLock>(
                    &lock,
                    document::MAX_LARGE_DOCUMENT_BYTES,
                ) {
                    Peeked::Missing => {}
                    Peeked::Valid(lock) => {
                        // An unfinished lock counts too: its install may come back.
                        let all = lock
                            .artifacts
                            .iter()
                            .chain(lock.loader.iter().flat_map(|l| l.generated.iter()))
                            .map(|a| a.path.as_str())
                            .chain(lock.classpath.iter().map(String::as_str));
                        for path in all {
                            if let Some(folder) = shared_folder(path) {
                                folders.insert(folder);
                            }
                            paths.insert(path.to_owned());
                        }
                        runtimes.insert(lock.runtime.archive_sha256.as_str().to_owned());
                    }
                    Peeked::Unusable => known = false,
                }
            }
        }
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => {}
        Err(_) => known = false,
    }
    // A world that can't be read may run on any Java: then every runtime stays.
    let worlds = crate::worlds::world::all(root);
    let majors = worlds
        .iter()
        .flatten()
        // The folder of the Java it runs on: 1.17 declares Java 16 and runs on 17.
        .filter_map(|w| {
            w.server
                .as_ref()
                .map(|s| crate::install::plan::runtime_major(s.java_major))
        })
        .collect();
    if !known {
        return Kept {
            majors,
            ..Kept::default()
        };
    }
    Kept {
        paths: Some(paths),
        folders: Some(folders),
        runtimes: worlds.is_some().then_some(runtimes),
        majors,
    }
}

/// A plain entry's size and whether it is old enough to go; links and odd entries are
/// left alone.
fn old_size(path: &Path, now: SystemTime) -> Option<(bool, u64)> {
    let meta = fs::symlink_metadata(path).ok()?;
    let written = meta.modified().unwrap_or(SystemTime::UNIX_EPOCH);
    let old = now.duration_since(written).is_ok_and(|age| age > FRESH);
    Some((old, meta.len()))
}

/// A folder's plain files: their bytes and count, the newest file's write, links not
/// followed.
fn folder_size(path: &Path) -> (u64, u64, SystemTime) {
    let (mut bytes, mut files, mut newest) = (0u64, 0u64, SystemTime::UNIX_EPOCH);
    let mut stack = vec![path.to_path_buf()];
    let mut seen = 0usize;
    while let Some(dir) = stack.pop() {
        let Ok(entries) = fs::read_dir(&dir) else {
            continue;
        };
        for entry in entries.flatten() {
            seen += 1;
            if seen > MAX_ENTRIES {
                return (bytes, files, SystemTime::now());
            }
            let Ok(meta) = fs::symlink_metadata(entry.path()) else {
                continue;
            };
            if meta.is_dir() {
                stack.push(entry.path());
            } else if meta.is_file() {
                if let Ok(at) = meta.modified() {
                    newest = newest.max(at);
                }
                bytes = bytes.saturating_add(meta.len());
                files += 1;
            }
        }
    }
    (bytes, files, newest)
}

fn entries(dir: &Path) -> impl Iterator<Item = (String, PathBuf)> {
    fs::read_dir(dir)
        .into_iter()
        .flatten()
        .filter_map(Result::ok)
        .take(MAX_ENTRIES)
        .filter_map(|e| Some((e.file_name().to_str()?.to_owned(), e.path())))
}

/// A whole folder that goes: counted, and removed unless `dry`.
fn take_folder(path: &Path, now: SystemTime, dry: bool, swept: &mut Swept) {
    let Ok(meta) = fs::symlink_metadata(path) else {
        return;
    };
    if !meta.is_dir() {
        return;
    }
    let (bytes, files, newest) = folder_size(path);
    if now.duration_since(newest).map_or(true, |age| age <= FRESH) {
        return;
    }
    if dry || fs::remove_dir_all(path).is_ok() {
        swept.bytes = swept.bytes.saturating_add(bytes);
        swept.files = swept.files.saturating_add(files);
    }
}

/// A jar build a closed launcher left unfinished (`.build-*.part`) in a folder that stays.
fn take_parts(dir: &Path, now: SystemTime, dry: bool, swept: &mut Swept) {
    for (name, path) in entries(dir) {
        if name.starts_with(".build-")
            && name.ends_with(".part")
            && fs::symlink_metadata(&path).is_ok_and(|m| m.is_file())
            && let Some((true, bytes)) = old_size(&path, now)
            && (dry || fs::remove_file(&path).is_ok())
        {
            swept.add(bytes);
        }
    }
}

/// Removes (or, `dry`, only counts) what no installation uses.
pub fn sweep(root: &DataRoot, dry: bool) -> Swept {
    sweep_keeping(root, &kept(root), dry)
}

fn sweep_keeping(root: &DataRoot, kept: &Kept, dry: bool) -> Swept {
    let now = SystemTime::now();
    let mut swept = Swept::default();
    let shared = root.path().join("shared");

    if let Some(folders) = &kept.folders {
        for kind in ["clients", "libraries"] {
            for (name, path) in entries(&shared.join(kind)) {
                if is_hex(&name, 40) && !folders.contains(&format!("shared/{kind}/{name}")) {
                    take_folder(&path, now, dry, &mut swept);
                }
            }
        }
    }

    // shared/clients/jarmods/<sha1>/<profile>.jar, named in the locks of the installations
    // that play it, and shared/clients/jarmods/own/<sha1>/<file>.jar, built again before
    // every start of an installation with the player's own jar mods: an older list's
    // copy, or one of an installation that is gone, is never needed again.
    if let Some(paths) = &kept.paths {
        let jarmods = shared.join("clients").join("jarmods");
        for (name, path) in entries(&jarmods) {
            if is_hex(&name, 40) {
                let prefix = format!("shared/clients/jarmods/{name}/");
                if paths.iter().any(|p| p.starts_with(&prefix)) {
                    take_parts(&path, now, dry, &mut swept);
                } else {
                    take_folder(&path, now, dry, &mut swept);
                }
            }
        }
        for (name, path) in entries(&jarmods.join("own")) {
            if is_hex(&name, 40) {
                take_folder(&path, now, dry, &mut swept);
            }
        }
    }

    if let Some(paths) = &kept.paths {
        for (prefix, dir) in entries(&root.assets_root().join("objects")) {
            if !is_hex(&prefix, 2) {
                continue;
            }
            for (name, path) in entries(&dir) {
                if !is_hex(&name, 40)
                    || !name.starts_with(&prefix)
                    || paths.contains(&format!("shared/assets/objects/{prefix}/{name}"))
                {
                    continue;
                }
                if let Some((true, bytes)) = old_size(&path, now)
                    && fs::symlink_metadata(&path).is_ok_and(|m| m.is_file())
                    && (dry || fs::remove_file(&path).is_ok())
                {
                    swept.add(bytes);
                }
            }
        }
    }

    // runtimes/<provider>/<os-arch>/<major>/<image>/<sha256>
    if let Some(runtimes) = &kept.runtimes {
        for (provider, by_target) in entries(&root.runtimes_dir()) {
            if JavaProvider::parse(&provider).is_none() {
                continue;
            }
            for (_, by_major) in entries(&by_target) {
                for (major, by_image) in entries(&by_major) {
                    let Ok(major) = major.parse::<u16>() else {
                        continue;
                    };
                    if kept.majors.contains(&major) {
                        continue;
                    }
                    for (_, by_sum) in entries(&by_image) {
                        for (sum, path) in entries(&by_sum) {
                            if is_hex(&sum, 64) && !runtimes.contains(&sum) {
                                take_folder(&path, now, dry, &mut swept);
                            }
                        }
                    }
                }
            }
        }
    }

    // Unfinished download pieces: kept only to resume, never needed.
    let (bytes, files, _) = folder_size(&root.partial_downloads_dir());
    if files > 0 {
        if !dry {
            crate::download::partial::prune(root, u64::MAX, Some(0));
        }
        swept.bytes = swept.bytes.saturating_add(bytes);
        swept.files = swept.files.saturating_add(files);
    }
    swept
}

/// Free bytes on the data folder's disk.
pub fn free(root: &DataRoot) -> Option<u64> {
    crate::download::available_space(root.path())
}

#[cfg(any(desktop, test))]
/// File systems that are a network share, a memory disk or a system's own.
fn plain_disk(file_system: &str) -> bool {
    let fs = file_system.to_ascii_lowercase();
    !matches!(
        fs.as_str(),
        "smbfs"
            | "nfs"
            | "nfs4"
            | "cifs"
            | "smb3"
            | "afpfs"
            | "webdav"
            | "tmpfs"
            | "ramfs"
            | "devtmpfs"
            | "overlay"
            | "squashfs"
            | "iso9660"
            | "udf"
            | "autofs"
            | "fuse.sshfs"
            | "9p"
            | "devfs"
            | "proc"
            | "sysfs"
    )
}

#[cfg(any(desktop, test))]
/// How a person names a disk by where it is mounted.
fn disk_name(mount: &Path, label: &str) -> String {
    let text = mount.to_string_lossy();
    if cfg!(windows) {
        return text.trim_end_matches(['\\', '/']).to_owned();
    }
    if !label.trim().is_empty() && !label.starts_with('/') {
        return label.trim().to_owned();
    }
    mount
        .file_name()
        .map_or_else(|| text.into_owned(), |n| n.to_string_lossy().into_owned())
}

#[cfg(any(desktop, test))]
/// Places on Linux and macOS where a person's own extra disks are mounted.
fn offered_mount(mount: &Path) -> bool {
    if cfg!(windows) {
        return true;
    }
    if cfg!(target_os = "macos") {
        return mount.starts_with("/Volumes");
    }
    ["/media", "/run/media", "/mnt"]
        .iter()
        .any(|place| mount.starts_with(place) && mount != Path::new(place))
}

/// This computer's other disks with room for the data, the freest first.
#[cfg(desktop)]
pub fn other_disks(root: &DataRoot) -> Vec<OtherDisk> {
    let Ok(data) = std::path::absolute(root.path()) else {
        return Vec::new();
    };
    let disks = sysinfo::Disks::new_with_refreshed_list();
    let own = disks
        .list()
        .iter()
        .filter(|d| data.starts_with(d.mount_point()))
        .max_by_key(|d| d.mount_point().as_os_str().len())
        .map(|d| d.mount_point().to_path_buf());
    let mut found: Vec<OtherDisk> = disks
        .list()
        .iter()
        .filter(|d| Some(d.mount_point()) != own.as_deref())
        // macOS calls every disk that is not built in removable, so an external SSD
        // would never be offered there.
        .filter(|d| (cfg!(target_os = "macos") || !d.is_removable()) && !d.is_read_only())
        .filter(|d| d.total_space() >= MIN_DISK)
        .filter(|d| plain_disk(&d.file_system().to_string_lossy()))
        .filter(|d| offered_mount(d.mount_point()))
        .filter(|d| crate::data_place::risk_of(d.mount_point(), false).is_none())
        .map(|d| OtherDisk {
            mount: d.mount_point().to_string_lossy().into_owned(),
            name: disk_name(d.mount_point(), &d.name().to_string_lossy()),
            free: d.available_space(),
        })
        .collect();
    found.sort_by(|a, b| b.free.cmp(&a.free).then(a.mount.cmp(&b.mount)));
    found.dedup_by(|a, b| a.mount == b.mount);
    found.truncate(8);
    #[cfg(feature = "fulltest")]
    if found.is_empty()
        && let Some(folder) = crate::lifecycle::fulltest::second_disk()
    {
        found.push(OtherDisk {
            mount: folder.to_string_lossy().into_owned(),
            name: "Test".to_owned(),
            free: crate::download::available_space(&folder).unwrap_or(0),
        });
    }
    found
}

#[cfg(mobile)]
pub fn other_disks(_root: &DataRoot) -> Vec<OtherDisk> {
    Vec::new()
}

/// The data folder's disk as a person names it.
#[cfg(desktop)]
fn own_disk(root: &DataRoot) -> Option<String> {
    let data = std::path::absolute(root.path()).ok()?;
    let disks = sysinfo::Disks::new_with_refreshed_list();
    let disk = disks
        .list()
        .iter()
        .filter(|d| data.starts_with(d.mount_point()))
        .max_by_key(|d| d.mount_point().as_os_str().len())?;
    // Only Windows names its disks in a way a player knows; "/" says nothing.
    cfg!(windows).then(|| disk_name(disk.mount_point(), &disk.name().to_string_lossy()))
}

#[cfg(mobile)]
fn own_disk(_root: &DataRoot) -> Option<String> {
    None
}

const GIB: u64 = 1024 * 1024 * 1024;
/// Below this much free space, the home screen offers a roomier disk.
const HINT_MOVE: u64 = 10 * GIB;
/// How much more free space another disk needs to be offered.
const HINT_ROOMIER_BY: u64 = 20 * GIB;
/// Below this much free space with no roomier disk, the home screen warns.
const HINT_LOW: u64 = 5 * GIB;

/// The home screen's word on a nearly full disk: move the data to `other`, or free up
/// space when there is none.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct SpaceHint {
    /// Free bytes on the data folder's disk.
    pub free: u64,
    /// The data folder's disk as a person names it (`C:`), when there is a name.
    pub disk: Option<String>,
    /// A disk with much more room, when there is one.
    pub other: Option<OtherDisk>,
}

/// The hint for `free` bytes on the data's disk, with the other disks (freest first).
fn hint_from(free: u64, disk: Option<String>, disks: &[OtherDisk]) -> Option<SpaceHint> {
    if free >= HINT_MOVE {
        return None;
    }
    let other = disks
        .first()
        .filter(|d| d.free >= free.saturating_add(HINT_ROOMIER_BY))
        .cloned();
    (other.is_some() || free < HINT_LOW).then_some(SpaceHint { free, disk, other })
}

/// Whether the home screen should speak of space now. Cheap when there is room: the
/// other disks are looked at only when the data's disk is nearly full.
pub fn hint(root: &DataRoot) -> Option<SpaceHint> {
    let free = free(root)?;
    if free >= HINT_MOVE {
        return None;
    }
    hint_from(free, own_disk(root), &other_disks(root))
}

/// The whole view, for the window.
pub fn view(root: &DataRoot) -> SpaceView {
    SpaceView {
        free: free(root),
        disk: own_disk(root),
        spare: sweep(root, true),
        disks: other_disks(root),
    }
}

/// The folder for the data on another disk: one of [`other_disks`] by its mount (never
/// a path the window made up), named as the data folder is named now.
#[cfg(desktop)]
pub fn target_on(root: &DataRoot, mount: &str, name: &std::ffi::OsStr) -> Option<PathBuf> {
    let disk = other_disks(root).into_iter().find(|d| d.mount == mount)?;
    Some(PathBuf::from(disk.mount).join(name))
}

#[cfg(test)]
mod tests;
