//! The installation's list: what the computer offers and the phone
//! checks before it takes anything.
//!
//! - The computer walks the game folder, never through a link, and lists
//!   every file of the folders known by name ([`known_path`]) except those
//!   that belong to the computer: `options.txt` and its siblings, a world's
//!   `session.lock`, unfinished downloads and the launcher's own skins mod.
//! - The phone checks the list again as it would a stranger's zip: those
//!   rules, at most [`MAX_FILES`] files, [`MAX_TOTAL`] bytes, one path once
//!   (in any case of letters), no file where another needs a folder, real
//!   sums, a version and loader the launcher accepts.

use std::collections::{BTreeMap, HashMap, HashSet};
use std::fs;
use std::io::Read;
use std::path::{Path, PathBuf};

use serde::{Deserialize, Serialize};
use sha2::{Digest as _, Sha256};

use super::wire::{clean_name, sha256_text};
use crate::download::CancelToken;
use crate::error::{ErrorCode, LauncherError, LauncherResult};
use crate::loader::{LoaderChoice, valid_version};
use crate::mods::pack::{COREMODS, MOD_DATA_ROOTS, ROOTS, known_path};

/// Files a list holds at most.
pub const MAX_FILES: usize = 20_000;
/// Bytes of all its files together.
pub const MAX_TOTAL: u64 = 32 * 1024 * 1024 * 1024;
/// The icon and the content lock.
pub const MAX_ICON: u64 = 1024 * 1024;
pub const MAX_LOCK: u64 = 4 * 1024 * 1024;
/// Folders walked at most deep, as [`known_path`] allows.
const MAX_DEPTH: usize = 16;
/// Entries looked at on the computer, files or not, in the folders that may move.
const MAX_WALKED: usize = 200_000;
/// The installation's name, in characters.
pub const MAX_NAME: usize = 64;
/// Files of the game folder that stay with the computer.
const STAYS: &[&str] = &["options.txt", "optionsof.txt", "optionsshaders.txt"];
/// Names inside folders that stay: a world in use, unfinished files.
fn stays_inside(name: &str) -> bool {
    name == "session.lock"
        || name.starts_with(".incoming-")
        || name.starts_with(".tmp")
        || name.ends_with(".part")
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct Blob {
    pub size: u64,
    pub sha256: String,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct FileEntry {
    /// Relative to the game folder, `/` between names.
    pub path: String,
    pub size: u64,
    pub sha256: String,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct Manifest {
    pub name: String,
    /// The computer's name, for "From the computer …".
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub computer: Option<String>,
    pub game: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub loader: Option<LoaderChoice>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub icon: Option<Blob>,
    /// `content.lock.json`, so the catalog's updates work on the phone too.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub lock: Option<Blob>,
    pub files: Vec<FileEntry>,
    /// The folder in `saves/` of the world played last, ticked first.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub last_world: Option<String>,
}

/// A world of the list: a folder in `saves/` with a `level.dat`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct World {
    pub folder: String,
    pub bytes: u64,
    pub files: u64,
}

fn bad_list() -> LauncherError {
    LauncherError::new(
        ErrorCode::UnsupportedVersionMetadata,
        "The computer sent an installation the launcher can’t accept.",
    )
}

/// Whether the computer offers a file at `path` of its game folder.
pub fn offered(path: &str) -> bool {
    let name = path.rsplit('/').next().unwrap_or(path);
    known_path(path)
        && !STAYS.contains(&path)
        && !stays_inside(name)
        && !(path.starts_with("mods/") && crate::skins_mod::is_ours(name))
}

/// Whether a folder right in the game folder may hold a file [`known_path`] takes.
fn known_root(root: &str) -> bool {
    ROOTS.contains(&root) || MOD_DATA_ROOTS.contains(&root) || root == COREMODS
}

/// The world folder a path is in, if any.
pub fn world_of(path: &str) -> Option<&str> {
    let rest = path.strip_prefix("saves/")?;
    let (folder, inside) = rest.split_once('/')?;
    (!inside.is_empty()).then_some(folder)
}

impl Manifest {
    /// Checks a list from the other side; the name comes back cleaned.
    pub fn check(mut self) -> LauncherResult<Manifest> {
        self.name = clean_name(&self.name, MAX_NAME).ok_or_else(bad_list)?;
        self.computer = self
            .computer
            .as_deref()
            .and_then(|c| clean_name(c, MAX_NAME));
        if !valid_version(&self.game) {
            return Err(bad_list());
        }
        if let Some(loader) = &self.loader {
            loader.validate().map_err(|_| bad_list())?;
        }
        let blob_ok = |b: &Blob, max: u64| b.size <= max && sha256_text(&b.sha256);
        if self.icon.as_ref().is_some_and(|b| !blob_ok(b, MAX_ICON))
            || self.lock.as_ref().is_some_and(|b| !blob_ok(b, MAX_LOCK))
        {
            return Err(bad_list());
        }
        if self.files.len() > MAX_FILES {
            return Err(bad_list());
        }
        let mut total = 0u64;
        let mut seen = HashSet::new();
        let mut folders = HashSet::new();
        for file in &self.files {
            if !offered(&file.path) || !sha256_text(&file.sha256) || file.size > MAX_TOTAL {
                return Err(bad_list());
            }
            total = total.saturating_add(file.size);
            if total > MAX_TOTAL {
                return Err(bad_list());
            }
            // Phones' shared storage and Windows ignore the case of letters.
            if !seen.insert(file.path.to_lowercase()) {
                return Err(bad_list());
            }
            let mut at = 0;
            while let Some(slash) = file.path[at..].find('/') {
                at += slash;
                folders.insert(file.path[..at].to_lowercase());
                at += 1;
            }
        }
        // A file where another file needs a folder.
        if seen.iter().any(|p| folders.contains(p)) {
            return Err(bad_list());
        }
        if let Some(world) = &self.last_world
            && !self.worlds().iter().any(|w| &w.folder == world)
        {
            self.last_world = None;
        }
        Ok(self)
    }

    /// The worlds in the list, by folder name.
    pub fn worlds(&self) -> Vec<World> {
        let mut worlds: BTreeMap<&str, World> = BTreeMap::new();
        let mut real = HashSet::new();
        for file in &self.files {
            let Some(folder) = world_of(&file.path) else {
                continue;
            };
            if file.path == format!("saves/{folder}/level.dat") {
                real.insert(folder);
            }
            let world = worlds.entry(folder).or_insert_with(|| World {
                folder: folder.to_owned(),
                bytes: 0,
                files: 0,
            });
            world.bytes += file.size;
            world.files += 1;
        }
        worlds
            .into_values()
            .filter(|w| real.contains(w.folder.as_str()))
            .collect()
    }

    /// The files taken with `worlds` ticked: everything outside `saves/`, and
    /// the ticked worlds' files.
    pub fn chosen<'a>(&'a self, worlds: &[String]) -> Vec<&'a FileEntry> {
        let real: HashSet<String> = self.worlds().into_iter().map(|w| w.folder).collect();
        self.files
            .iter()
            .filter(|f| match world_of(&f.path) {
                Some(folder) => real.contains(folder) && worlds.iter().any(|w| w == folder),
                None => !f.path.starts_with("saves/"),
            })
            .collect()
    }

    /// Jars in `mods/`, for the memory a new installation gets.
    pub fn mods(&self) -> u32 {
        let count = self
            .files
            .iter()
            .filter(|f| f.path.starts_with("mods/") && f.path.ends_with(".jar"))
            .count();
        u32::try_from(count).unwrap_or(u32::MAX)
    }
}

/// SHA-256 of a file, read in pieces, with Stop checked between them.
pub fn sha256_file(path: &Path, cancel: &CancelToken) -> LauncherResult<(String, u64)> {
    sha256_read(fs::File::open(path).map_err(|e| io(&e))?, u64::MAX, cancel)
}

/// [`sha256_file`] of a file already opened, reading at most `most` bytes and one
/// more: a size past `most` says the file is longer, and the rest is never read.
fn sha256_read(file: fs::File, most: u64, cancel: &CancelToken) -> LauncherResult<(String, u64)> {
    let mut file = file.take(most.saturating_add(1));
    let mut hasher = Sha256::new();
    let mut buffer = vec![0u8; 256 * 1024];
    let mut size = 0u64;
    loop {
        if cancel.is_cancelled() {
            return Err(cancelled());
        }
        let read = file.read(&mut buffer).map_err(|e| io(&e))?;
        if read == 0 {
            break;
        }
        size += read as u64;
        hasher.update(&buffer[..read]);
    }
    Ok((hex::encode(hasher.finalize()), size))
}

fn io(e: &std::io::Error) -> LauncherError {
    LauncherError::from_io(e, "Reading the installation for the phone")
}

pub(super) fn cancelled() -> LauncherError {
    LauncherError::new(
        ErrorCode::OperationCancelled,
        "Moving to the phone stopped.",
    )
}

/// What the computer offers and where each file is, by its sum: the folder it
/// is opened from, its path below that and its size.
pub struct Offer {
    pub manifest: Manifest,
    pub(super) by_sum: HashMap<String, (PathBuf, PathBuf, u64)>,
}

/// The plain file at `relative` under `base`, opened through no link and never
/// waiting on a pipe: the game may change its folder while the offer is read
/// None when it is gone or not a plain file now.
pub(super) fn open_offered(base: &Path, relative: &Path) -> Option<fs::File> {
    crate::storage::plain::open(base, relative).ok().flatten()
}

/// What the offer needs to know of the installation.
pub struct Source<'a> {
    pub name: &'a str,
    pub computer: Option<&'a str>,
    pub game: &'a str,
    pub loader: Option<&'a LoaderChoice>,
    /// The installation's folder: `game/`, the icon, the content lock.
    pub dir: &'a Path,
}

/// Walks the game folder and sums every file offered.
pub fn offer(source: &Source<'_>, cancel: &CancelToken) -> LauncherResult<Offer> {
    offer_in(source, None, MAX_WALKED, cancel)
}

/// [`offer`] of one world only (`saves/<world>`), without the icon or the
/// content lock: what a phone gives back (stage 7).
pub fn offer_world(
    source: &Source<'_>,
    world: &str,
    cancel: &CancelToken,
) -> LauncherResult<Offer> {
    if !super::pair::world_name(world) {
        return Err(LauncherError::invalid_input("This world isn’t here."));
    }
    offer_in(source, Some(world), MAX_WALKED, cancel)
}

/// [`offer`] looking at `most_walked` entries at most.
pub(super) fn offer_in(
    source: &Source<'_>,
    world: Option<&str>,
    most_walked: usize,
    cancel: &CancelToken,
) -> LauncherResult<Offer> {
    let game = source.dir.join("game");
    let mut files = Vec::new();
    let mut by_sum = HashMap::new();
    let mut last_world: Option<(std::time::SystemTime, String)> = None;
    let start = match world {
        Some(world) => (game.join("saves").join(world), format!("saves/{world}"), 2),
        None => (game.clone(), String::new(), 0),
    };
    let mut stack: Vec<(PathBuf, String, usize)> = vec![start];
    let mut walked = 0usize;
    let mut total = 0u64;
    let too_big = || LauncherError::invalid_input("This installation is too big for a phone.");
    let too_many =
        || LauncherError::invalid_input("This installation has too many files for a phone.");
    while let Some((dir, prefix, depth)) = stack.pop() {
        let entries = match fs::read_dir(&dir) {
            Ok(entries) => entries,
            Err(e)
                if e.kind() == std::io::ErrorKind::NotFound
                    && stack.is_empty()
                    && files.is_empty() =>
            {
                break;
            }
            Err(e) => return Err(io(&e)),
        };
        let mut found: Vec<_> = entries.filter_map(Result::ok).collect();
        found.sort_by_key(fs::DirEntry::file_name);
        for entry in found {
            let Some(name) = entry.file_name().to_str().map(str::to_owned) else {
                continue;
            };
            let path = if prefix.is_empty() {
                name.clone()
            } else {
                format!("{prefix}/{name}")
            };
            // `DirEntry::file_type` does not follow links.
            let Ok(kind) = entry.file_type() else {
                continue;
            };
            // A folder that never moves (screenshots, logs, a mod's cache) is neither
            // walked nor counted, nor are the files beside it that stay.
            if depth == 0
                && !(if kind.is_dir() {
                    known_root(&name)
                } else {
                    offered(&path)
                })
            {
                continue;
            }
            walked += 1;
            if walked > most_walked {
                return Err(too_many());
            }
            if kind.is_dir() {
                if depth + 1 < MAX_DEPTH && !stays_inside(&name) {
                    stack.push((entry.path(), path, depth + 1));
                }
            } else if kind.is_file() && offered(&path) {
                if cancel.is_cancelled() {
                    return Err(cancelled());
                }
                // Hashed from the file as it is opened now; one swapped since it
                // was listed is not offered.
                let Some(file) = open_offered(&game, Path::new(&path)) else {
                    continue;
                };
                // The sizes counted before any is read, so a huge (or sparse) file
                // is refused without hashing it; its read stops past what is left.
                let left = MAX_TOTAL - total;
                if file.metadata().map_err(|e| io(&e))?.len() > left {
                    return Err(too_big());
                }
                let (sha256, size) = sha256_read(file, left, cancel)?;
                if size > left {
                    return Err(too_big());
                }
                total += size;
                if let Some(folder) = world_of(&path)
                    && path == format!("saves/{folder}/level.dat")
                    && let Ok(changed) = entry.metadata().and_then(|m| m.modified())
                    && last_world.as_ref().is_none_or(|(t, _)| changed > *t)
                {
                    last_world = Some((changed, folder.to_owned()));
                }
                by_sum.insert(sha256.clone(), (game.clone(), PathBuf::from(&path), size));
                files.push(FileEntry { path, size, sha256 });
                if files.len() > MAX_FILES {
                    return Err(too_many());
                }
            }
        }
    }
    files.sort_by(|a, b| a.path.cmp(&b.path));
    let mut blob = |name: &str, max: u64| -> LauncherResult<Option<Blob>> {
        let Some(file) = open_offered(source.dir, Path::new(name)) else {
            return Ok(None);
        };
        if file.metadata().map_err(|e| io(&e))?.len() > max {
            return Ok(None);
        }
        let (sha256, size) = sha256_read(file, max, cancel)?;
        if size > max {
            return Ok(None);
        }
        by_sum.insert(
            sha256.clone(),
            (source.dir.to_path_buf(), PathBuf::from(name), size),
        );
        Ok(Some(Blob { size, sha256 }))
    };
    let (icon, lock) = if world.is_some() {
        (None, None)
    } else {
        (
            blob(crate::icons::PICTURE_FILE, MAX_ICON)?,
            blob("content.lock.json", MAX_LOCK)?,
        )
    };
    let manifest = Manifest {
        name: clean_name(source.name, MAX_NAME).unwrap_or_else(|| "Minecraft".to_owned()),
        computer: source.computer.and_then(|c| clean_name(c, MAX_NAME)),
        game: source.game.to_owned(),
        loader: source.loader.cloned(),
        icon,
        lock,
        files,
        last_world: last_world.map(|(_, w)| w),
    };
    Ok(Offer { manifest, by_sum })
}
