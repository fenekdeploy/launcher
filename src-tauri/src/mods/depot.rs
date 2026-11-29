//! The shared store of catalog files: a mod, resource pack or shader that
//! several installations use is kept on disk once (the plan from the
//! comparison with other launchers, stage 2).
//!
//! - The store is `shared/content/<ab>/<sha256>`. A file the catalog brings
//!   into a game folder is linked into the store after its download; the
//!   next installation that wants the same file gets a hard link to it
//!   instead of a download. Where the disk cannot link (FAT32, exFAT, a
//!   file linked too many times), the file is copied.
//! - Only `mods/`, `resourcepacks/`, `shaderpacks/` and a world's
//!   `datapacks/` take part, and only `.jar` and `.zip` files: those are
//!   read by the game, never written. Settings and worlds stay each
//!   installation's own.
//! - A file is checked against its SHA-256 after it is linked or copied
//!   into the game folder and before it is renamed into place, so a store
//!   copy that changed on disk is never used (it is removed instead).
//! - Files installed before the store existed count too: a file another
//!   installation has, as its `content.lock.json` says, is taken from there.
//! - Removing a store file never harms an installation (its link keeps the
//!   content), so the sweep removes every file no installation's record
//!   names, at start and after an installation is deleted.

use std::collections::{HashMap, HashSet};
use std::fs;
use std::io::Read;
use std::path::{Path, PathBuf};

use crate::download::{Digest, DownloadRequest, resolve_managed_path};
use crate::storage::paths::{DataRoot, InstanceId, Sha256};

/// Folders of a game folder whose files the store shares.
pub(crate) const SHARED_FOLDERS: &[&str] = &["mods", "resourcepacks", "shaderpacks"];
/// Kinds of files it shares.
const SHARED_KINDS: &[&str] = &["jar", "zip"];
const DISABLED: &str = ".disabled";
/// Names of files on their way into place.
const INCOMING: &str = ".incoming-";

/// Whether a path relative to a game folder (as it is on) is shared.
pub fn shareable(path: &str) -> bool {
    let parts: Vec<&str> = path.split('/').collect();
    let folder_ok = match parts.as_slice() {
        [folder, _] => SHARED_FOLDERS.contains(folder),
        ["saves", world, "datapacks", _] => !world.is_empty(),
        _ => false,
    };
    let name = parts.last().copied().unwrap_or_default();
    let name = name.strip_suffix(DISABLED).unwrap_or(name);
    folder_ok
        && !name.starts_with('.')
        && name
            .rsplit_once('.')
            .is_some_and(|(_, kind)| SHARED_KINDS.contains(&kind.to_ascii_lowercase().as_str()))
}

/// The game-folder path of a request (`instances/<id>/game/<path>`), when
/// the store shares it.
fn shared_request(request: &DownloadRequest) -> Option<&Sha256> {
    let Digest::Sha256(sha) = &request.digest else {
        return None;
    };
    let rest = request.path.strip_prefix("instances/")?;
    let (id, rest) = rest.split_once('/')?;
    id.parse::<InstanceId>().ok()?;
    let path = rest.strip_prefix("game/")?;
    shareable(path).then_some(sha)
}

/// SHA-256 of a plain file (links are not followed) of the given size.
fn sha256_if(path: &Path, size: u64) -> Option<String> {
    use sha2::Digest as _;
    let meta = fs::symlink_metadata(path).ok()?;
    if !meta.is_file() || meta.len() != size {
        return None;
    }
    let mut file = fs::File::open(path).ok()?;
    let mut hasher = sha2::Sha256::new();
    let mut buffer = vec![0u8; 64 * 1024];
    loop {
        let read = file.read(&mut buffer).ok()?;
        if read == 0 {
            break;
        }
        hasher.update(&buffer[..read]);
    }
    Some(hex::encode(hasher.finalize()))
}

fn incoming(dir: &Path) -> PathBuf {
    dir.join(format!("{INCOMING}{}", uuid::Uuid::new_v4().simple()))
}

/// A hard link to `from` at `to`, or a copy where the disk cannot link or the sandbox
/// cannot keep a game from writing a linked file ([`crate::sandbox::LINKS_SHARED`]).
fn link_or_copy(from: &Path, to: &Path) -> bool {
    (crate::sandbox::LINKS_SHARED && fs::hard_link(from, to).is_ok()) || fs::copy(from, to).is_ok()
}

/// Puts the store's `from` at `to` (which is missing) if it is the file asked for.
fn place(from: &Path, to: &Path, size: u64, sha: &Sha256) -> bool {
    let Some(parent) = to.parent() else {
        return false;
    };
    if fs::create_dir_all(parent).is_err() {
        return false;
    }
    let temp = incoming(parent);
    // Checked after linking: the link is the very content that goes in.
    let ok = link_or_copy(from, &temp)
        && sha256_if(&temp, size).as_deref() == Some(sha.as_str())
        && fs::rename(&temp, to).is_ok();
    if !ok {
        let _ = fs::remove_file(&temp);
    }
    ok
}

/// Puts a copy of another installation's file at `to` (which is missing) if it is the
/// file asked for. Its game may have left a link, a pipe or a huge file in its place, so
/// the file is opened once without following a link, and no more than `size` bytes are
/// read from that handle, hashed on the way.
fn copy_found(game: &Path, relative: &str, to: &Path, size: u64, sha: &Sha256) -> bool {
    use sha2::Digest as _;
    use std::io::Write as _;
    let Ok(Some(file)) = crate::storage::plain::open(game, Path::new(relative)) else {
        return false;
    };
    if file.metadata().map(|m| m.len()).ok() != Some(size) {
        return false;
    }
    let Some(parent) = to.parent() else {
        return false;
    };
    if fs::create_dir_all(parent).is_err() {
        return false;
    }
    let temp = incoming(parent);
    let Ok(mut out) = fs::OpenOptions::new()
        .write(true)
        .create_new(true)
        .open(&temp)
    else {
        return false;
    };
    let mut from = file.take(size + 1);
    let mut hasher = sha2::Sha256::new();
    let mut buffer = vec![0u8; 64 * 1024];
    let mut copied = 0u64;
    let read_all = loop {
        match from.read(&mut buffer) {
            Ok(0) => break true,
            Ok(read) => {
                copied += read as u64;
                hasher.update(&buffer[..read]);
                if copied > size || out.write_all(&buffer[..read]).is_err() {
                    break false;
                }
            }
            Err(_) => break false,
        }
    };
    let ok = read_all
        && copied == size
        && hex::encode(hasher.finalize()) == sha.as_str()
        && out.sync_all().is_ok()
        && fs::rename(&temp, to).is_ok();
    if !ok {
        let _ = fs::remove_file(&temp);
    }
    ok
}

/// Keeps `from` (checked already) in the store, unless it is there.
fn store(root: &DataRoot, sha: &Sha256, from: &Path) {
    let target = root.depot_file(sha);
    if fs::symlink_metadata(&target).is_ok() {
        return;
    }
    let Some(parent) = target.parent() else {
        return;
    };
    if fs::create_dir_all(parent).is_err() {
        return;
    }
    let temp = incoming(parent);
    if !(link_or_copy(from, &temp) && fs::rename(&temp, &target).is_ok()) {
        let _ = fs::remove_file(&temp);
    }
}

/// Every installation's id, by its folder.
fn instances(root: &DataRoot) -> Vec<InstanceId> {
    let Ok(entries) = fs::read_dir(root.instances_dir()) else {
        return Vec::new();
    };
    entries
        .filter_map(Result::ok)
        .filter_map(|e| e.file_name().to_str()?.parse().ok())
        .collect()
}

/// The files installations have from the catalog, as their records say:
/// SHA-256 to their places (on and turned off): the game folder and the path in it.
fn recorded(root: &DataRoot) -> HashMap<String, Vec<(PathBuf, String)>> {
    let mut found: HashMap<String, Vec<(PathBuf, String)>> = HashMap::new();
    for id in instances(root) {
        let lock = super::content::load_lock(root, id);
        let game = root.game_dir(id);
        let items = lock.items.iter().map(|i| (&i.path, &i.sha256));
        let pack = lock
            .pack
            .iter()
            .flat_map(|p| p.files.iter())
            .map(|e| (&e.path, &e.sha256));
        for (path, sha) in items.chain(pack) {
            if !shareable(path) {
                continue;
            }
            if resolve_managed_path(root, &format!("instances/{id}/game/{path}")).is_err() {
                continue;
            }
            let places = found.entry(sha.to_ascii_lowercase()).or_default();
            places.push((game.clone(), path.clone()));
            places.push((game.clone(), format!("{path}{DISABLED}")));
        }
    }
    found
}

/// Places the files the store (or another installation) has, and returns
/// the requests still to download. Anything that fails is downloaded.
pub fn take(root: &DataRoot, requests: Vec<DownloadRequest>) -> Vec<DownloadRequest> {
    let mut others: Option<HashMap<String, Vec<(PathBuf, String)>>> = None;
    let mut left = Vec::new();
    for request in requests {
        let Some(sha) = shared_request(&request).cloned() else {
            left.push(request);
            continue;
        };
        let Ok(to) = resolve_managed_path(root, &request.path) else {
            left.push(request);
            continue;
        };
        if fs::symlink_metadata(&to).is_ok() {
            // The download checks what is there.
            left.push(request);
            continue;
        }
        let kept = root.depot_file(&sha);
        if fs::symlink_metadata(&kept).is_ok() {
            if place(&kept, &to, request.size, &sha) {
                continue;
            }
            // Changed on disk: not to be used again.
            if sha256_if(&kept, request.size).as_deref() != Some(sha.as_str()) {
                let _ = fs::remove_file(&kept);
            }
        }
        // Another installation's file is copied, never linked: its game may be running
        // in the sandbox, whose account keeps the right to write its own files, and a
        // link would hand it this installation's copy too.
        let places = others.get_or_insert_with(|| recorded(root));
        let copied = places
            .get(sha.as_str())
            .into_iter()
            .flatten()
            .any(|(game, path)| {
                game.join(path) != to && copy_found(game, path, &to, request.size, &sha)
            });
        if copied {
            store(root, &sha, &to);
        } else {
            left.push(request);
        }
    }
    left
}

/// Keeps the files just downloaded into game folders in the store.
pub fn keep(root: &DataRoot, requests: &[DownloadRequest]) {
    for request in requests {
        let Some(sha) = shared_request(request) else {
            continue;
        };
        if let Ok(path) = resolve_managed_path(root, &request.path)
            && fs::symlink_metadata(&path).is_ok_and(|m| m.is_file())
        {
            store(root, sha, &path);
        }
    }
}

/// Removes the store's files no installation's record names, and leftovers
/// of interrupted moves; returns how many files and bytes went.
pub fn sweep(root: &DataRoot) -> (u64, u64) {
    let named: HashSet<String> = recorded(root).into_keys().collect();
    let (mut files, mut bytes) = (0u64, 0u64);
    let Ok(dirs) = fs::read_dir(root.depot_dir()) else {
        return (0, 0);
    };
    for dir in dirs.filter_map(Result::ok) {
        if !dir.file_type().is_ok_and(|t| t.is_dir()) {
            continue;
        }
        let Ok(entries) = fs::read_dir(dir.path()) else {
            continue;
        };
        let mut empty = true;
        for entry in entries.filter_map(Result::ok) {
            let name = entry.file_name().to_string_lossy().into_owned();
            let stale = name.starts_with(INCOMING)
                || (Sha256::parse(&name).is_ok() && !named.contains(&name));
            let Ok(meta) = fs::symlink_metadata(entry.path()) else {
                continue;
            };
            if stale && !meta.is_dir() && fs::remove_file(entry.path()).is_ok() {
                files += 1;
                bytes += meta.len();
            } else {
                empty = false;
            }
        }
        if empty {
            let _ = fs::remove_dir(dir.path());
        }
    }
    (files, bytes)
}

/// Sweeps in the background.
pub fn sweep_later(root: DataRoot) {
    std::thread::spawn(move || {
        sweep(&root);
    });
}

#[cfg(test)]
mod tests;
