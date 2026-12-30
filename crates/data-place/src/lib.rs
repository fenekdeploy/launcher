//! Whether a folder is a poor place for the launcher's data.
//!
//! A folder a cloud client syncs (OneDrive, Dropbox, iCloud Drive, Google Drive, Yandex
//! Disk, Box, …) reads and locks a world's files while the game writes them, may turn
//! mods and Java into placeholders that need the network, and fills the player's free
//! cloud space. A network folder is slow and breaks worlds when it drops. A folder the
//! launcher cannot write to does not work at all.
//!
//! [`assess`] answers from [`Places`] alone, so it is plain logic the launcher and the
//! installer share and test with made-up places; [`Places::of_this_computer`] (feature
//! `system`) gathers them: the cloud folders Windows itself lists (the SyncRootManager
//! key), OneDrive's own folders, mapped network drives, macOS's `~/Library/CloudStorage`
//! and iCloud Drive. Clouds no system list names are found by folder names
//! ([`FolderName`], from the launcher's signed `risky-folders` list). [`writable`] is the
//! write probe, and [`cloud_attributes`] reads Windows' placeholder marks on a folder.

use std::path::{Component, Path, PathBuf, Prefix};

/// A cloud the player may know by name; [`Cloud::Other`] for the rest.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum Cloud {
    OneDrive,
    Dropbox,
    ICloud,
    GoogleDrive,
    YandexDisk,
    Box,
    Other,
}

impl Cloud {
    /// The name in lists and the interface: `oneDrive`, `dropbox`, `iCloud`,
    /// `googleDrive`, `yandexDisk`, `box`, `other`.
    pub fn key(self) -> &'static str {
        match self {
            Cloud::OneDrive => "oneDrive",
            Cloud::Dropbox => "dropbox",
            Cloud::ICloud => "iCloud",
            Cloud::GoogleDrive => "googleDrive",
            Cloud::YandexDisk => "yandexDisk",
            Cloud::Box => "box",
            Cloud::Other => "other",
        }
    }

    /// The cloud a list names; an unknown key is [`Cloud::Other`].
    pub fn from_key(key: &str) -> Cloud {
        [
            Cloud::OneDrive,
            Cloud::Dropbox,
            Cloud::ICloud,
            Cloud::GoogleDrive,
            Cloud::YandexDisk,
            Cloud::Box,
        ]
        .into_iter()
        .find(|c| c.key() == key)
        .unwrap_or(Cloud::Other)
    }

    /// The cloud a sync client's own name points to ("OneDrive!S-1-5-…!Personal",
    /// "Dropbox!…", "GoogleDrive", "iCloudDrive", "GoogleDrive-name@…", …).
    pub fn from_client(name: &str) -> Cloud {
        let name = name.to_lowercase();
        let has = |part: &str| name.contains(part);
        if has("onedrive") {
            Cloud::OneDrive
        } else if has("dropbox") {
            Cloud::Dropbox
        } else if has("icloud") {
            Cloud::ICloud
        } else if has("googledrive") || has("google drive") || has("drivefs") {
            Cloud::GoogleDrive
        } else if has("yandex") {
            Cloud::YandexDisk
        } else if name.starts_with("box") || has("!box") {
            Cloud::Box
        } else {
            Cloud::Other
        }
    }
}

/// Why a folder is a poor place for the data.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Risk {
    /// A cloud client syncs it.
    Cloud(Cloud),
    /// It is on another computer: a share or a mapped network drive.
    Network,
    /// The launcher cannot write there.
    ReadOnly,
}

/// A folder name that marks a cloud's folder, from a list.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct FolderName {
    /// Compared without case; at most [`MAX_NAME_CHARS`] characters, no separators.
    pub name: String,
    pub cloud: Cloud,
    /// Also matches a name that starts with it ("OneDrive - School").
    pub prefix: bool,
}

/// The most folder names taken from a list, and the longest name.
pub const MAX_NAMES: usize = 200;
pub const MAX_NAME_CHARS: usize = 64;

impl FolderName {
    /// A list entry when it is sound: 2 to [`MAX_NAME_CHARS`] characters, no path
    /// separator, colon, control character or dot-only name.
    pub fn new(name: &str, cloud: Cloud, prefix: bool) -> Option<FolderName> {
        let chars = name.chars().count();
        let sound = (2..=MAX_NAME_CHARS).contains(&chars)
            && !name
                .chars()
                .any(|c| c.is_control() || invisible(c) || matches!(c, '/' | '\\' | ':'))
            && !name.chars().all(|c| c == '.')
            && name.trim() == name;
        sound.then(|| FolderName {
            name: name.to_lowercase(),
            cloud,
            prefix,
        })
    }

    fn matches(&self, component: &str) -> bool {
        if self.prefix {
            component.starts_with(&self.name)
        } else {
            component == self.name
        }
    }
}

/// Characters that change how text reads without being seen: zero-width ones,
/// direction marks and overrides, the byte order mark.
fn invisible(c: char) -> bool {
    matches!(c, '\u{200B}'..='\u{200F}' | '\u{202A}'..='\u{202E}' | '\u{2060}'..='\u{2069}' | '\u{FEFF}')
}

/// The places that make a folder risky.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Places {
    /// Folders cloud clients sync, with their cloud.
    pub cloud_roots: Vec<(PathBuf, Cloud)>,
    /// Mapped network drives ("Z:\").
    pub network_roots: Vec<PathBuf>,
    /// Folder names that mark a cloud's folder anywhere in a path.
    pub folder_names: Vec<FolderName>,
}

/// The longest path compared; a longer one is not looked into.
const MAX_PATH_BYTES: usize = 4096;

/// A path as compared: lower case, `/` between parts, without Windows' `\\?\`
/// prefix (a share as `//server/share`), without a trailing separator.
fn key(path: &Path) -> Option<String> {
    let mut out = String::new();
    for component in path.components() {
        match component {
            Component::Prefix(prefix) => match prefix.kind() {
                Prefix::Verbatim(s) => out.push_str(&s.to_string_lossy()),
                Prefix::VerbatimUNC(server, share) | Prefix::UNC(server, share) => {
                    out.push_str("//");
                    out.push_str(&server.to_string_lossy());
                    out.push('/');
                    out.push_str(&share.to_string_lossy());
                }
                Prefix::VerbatimDisk(d) | Prefix::Disk(d) => {
                    out.push(char::from(d));
                    out.push(':');
                }
                Prefix::DeviceNS(s) => out.push_str(&s.to_string_lossy()),
            },
            Component::RootDir => {}
            Component::CurDir => continue,
            Component::ParentDir => return None,
            Component::Normal(part) => {
                out.push('/');
                out.push_str(&part.to_string_lossy());
            }
        }
    }
    (out.len() <= MAX_PATH_BYTES).then(|| out.to_lowercase())
}

fn within(path: &str, root: &str) -> bool {
    !root.is_empty()
        && root != "/"
        && (path == root
            || path
                .strip_prefix(root)
                .is_some_and(|rest| rest.starts_with('/')))
}

fn is_share(path: &Path) -> bool {
    matches!(
        path.components().next(),
        Some(Component::Prefix(p)) if matches!(p.kind(), Prefix::UNC(..) | Prefix::VerbatimUNC(..))
    )
}

/// The path as the file system sees it: links and `..` resolved through the nearest
/// folder that exists, so a link into a cloud folder counts as the cloud folder.
pub fn real(path: &Path) -> PathBuf {
    path.ancestors()
        .find_map(|a| std::fs::canonicalize(a).ok().map(|real| (a, real)))
        .map(|(a, real)| real.join(path.strip_prefix(a).unwrap_or(Path::new(""))))
        .unwrap_or_else(|| path.to_path_buf())
}

/// Why `path` is a poor place for the data, by the places alone; the write probe
/// ([`writable`]) and placeholder marks ([`cloud_attributes`]) are separate. Checks
/// the path as given and as the file system resolves it.
pub fn assess(path: &Path, places: &Places) -> Option<Risk> {
    let resolved = real(path);
    [path, resolved.as_path()]
        .into_iter()
        .find_map(|p| assess_one(p, places))
}

fn assess_one(path: &Path, places: &Places) -> Option<Risk> {
    let key = key(path)?;
    for (root, cloud) in &places.cloud_roots {
        if key_of_root(root).is_some_and(|root| within(&key, &root)) {
            return Some(Risk::Cloud(*cloud));
        }
    }
    let parts: Vec<&str> = key.split('/').filter(|p| !p.is_empty()).collect();
    for name in &places.folder_names {
        if parts.iter().any(|part| name.matches(part)) {
            return Some(Risk::Cloud(name.cloud));
        }
    }
    if is_share(path)
        || places
            .network_roots
            .iter()
            .any(|root| key_of_drive(root).is_some_and(|root| within(&key, &root)))
    {
        return Some(Risk::Network);
    }
    None
}

fn key_of_root(root: &Path) -> Option<String> {
    // A root must be absolute to mean anything; "C:" alone or "/" never counts.
    if !root.is_absolute() {
        return None;
    }
    key(root).filter(|k| k.len() > 3 || k.starts_with("//"))
}

/// A network drive's key: a mapped drive's root ("Z:\\") counts as a whole.
fn key_of_drive(root: &Path) -> Option<String> {
    if !root.is_absolute() {
        return None;
    }
    key(root).filter(|k| !k.is_empty() && k != "/")
}

/// Whether the launcher can write to `folder`: creates, writes and deletes a small
/// file. A folder that does not exist yet answers for the nearest one that does.
pub fn writable(folder: &Path) -> bool {
    let Some(existing) = folder.ancestors().find(|a| a.is_dir()) else {
        return false;
    };
    let stamp = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map_or(0, |d| d.as_nanos());
    // A fresh file only (never one that is there already, or a link to another), and only
    // the file made here is deleted.
    for attempt in 0..8u32 {
        let probe = existing.join(format!(
            ".write-probe-{}-{stamp:x}-{attempt}",
            std::process::id()
        ));
        let mut file = match std::fs::OpenOptions::new()
            .write(true)
            .create_new(true)
            .open(&probe)
        {
            Ok(file) => file,
            Err(e) if e.kind() == std::io::ErrorKind::AlreadyExists => continue,
            Err(_) => return false,
        };
        let wrote = std::io::Write::write_all(&mut file, b"probe").is_ok();
        drop(file);
        let removed = std::fs::remove_file(&probe).is_ok();
        return wrote && removed;
    }
    false
}

/// Windows' marks a cloud's files carry: pinned, unpinned, or fetched when opened.
#[cfg(windows)]
const CLOUD_MARKS: u32 = 0x0008_0000 | 0x0010_0000 | 0x0004_0000 | 0x0040_0000;

/// Whether `path` carries a cloud's placeholder marks (Windows only): any cloud on
/// Windows' own file API sets them, listed or not.
pub fn cloud_attributes(path: &Path) -> bool {
    #[cfg(windows)]
    {
        use std::os::windows::fs::MetadataExt as _;
        std::fs::symlink_metadata(path).is_ok_and(|m| m.file_attributes() & CLOUD_MARKS != 0)
    }
    #[cfg(not(windows))]
    {
        let _ = path;
        false
    }
}

pub mod room;

mod java;
pub use java::{
    JavaPathProblem, ansi_holds, default_place, holds_launcher_data, java_path_problem,
    java_text_problem,
};

#[cfg(feature = "system")]
mod system;

#[cfg(test)]
mod tests;
