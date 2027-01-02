//! Native patches for phones: native libraries
//! a game needs that the APK of this launcher lacks or carries broken, delivered from the
//! update server so a phone need not wait for the next APK. Minecraft 26.4 was the case
//! (2026-12-11): it loads JNA's `libjnidispatch.so` at start, which no APK before 1.1.1
//! had, and every 26.4 game closed at once.
//!
//! What a phone takes is in `shared/phone-natives.json`, built in and signed from the
//! update server (kind `phone-natives`): each patch names the game versions it is
//! for, the launcher versions it is for (older than `below`, the version whose APK
//! carries the fix) and every file with its SHA-256 and size. The files are native code
//! the game process loads, so, as for Mesa (`crate::phone_mesa`):
//!
//! - each file comes only from `/phone-natives/<id>/<name>` on the update server and
//!   must have its listed sum and size;
//! - they are downloaded into a staging folder, checked, then renamed into place
//!   (`runtimes/app-natives/<key>`, the key a sum over the patch's files);
//! - before every game the folder must hold exactly the patch's files with their sums:
//!   anything else means no patch for that game, and the next one downloads it again;
//! - the libraries of mods (`crate::phone_mod_libraries`) and the engine's fixes
//!   (`crate::phone_engine`) are had the same way;
//! - the game process takes the folder only in that shape (`GameLaunch.kt`) and finds it
//!   before the APK's libraries (`java.library.path`, `org.lwjgl.librarypath`,
//!   `jna.boot.library.path`).

use std::path::{Path, PathBuf};
use std::time::Duration;

use serde::Deserialize;
use sha2::{Digest as _, Sha256 as Sha256Hasher};
use uuid::Uuid;

use crate::download::transport::HttpTransport;
use crate::download::{CancelToken, Digest, DownloadRequest, Executor, ExecutorConfig, NoProgress};
use crate::loader::LoaderKind;
use crate::net::SourcePolicy;
use crate::phone_mesa::{file_ok, names, sha256_ok};
use crate::storage::paths::{DataRoot, Sha256};

/// The list the launcher is built with.
const LIST: &str = include_str!("../../shared/phone-natives.json");
/// Where every listed file is: `<BASE><id>/<name>`.
pub const BASE: &str = "https://upd.lapi.sh/phone-natives/";
/// The folder under `runtimes/` the patches are kept in.
pub const DIR: &str = "app-natives";
pub const MAX_FILE_BYTES: u64 = 64 * 1024 * 1024;
pub const MAX_PATCH_BYTES: u64 = 128 * 1024 * 1024;
pub const MAX_PATCHES: usize = 8;
pub const MAX_FILES: usize = 8;
pub const MAX_GAMES: usize = 64;
const MAX_ABOUT: usize = 2048;
/// The longest a patch's download may take.
const DOWNLOAD_TIMEOUT: Duration = Duration::from_secs(10 * 60);

/// One file of a patch.
#[derive(Debug, Clone, PartialEq, Eq, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct NativeFile {
    pub name: String,
    pub sha256: String,
    pub size: u64,
}

/// One published patch.
#[derive(Debug, Clone, PartialEq, Eq, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Patch {
    pub id: String,
    /// The game versions it is for, exactly as their ids, or an id with a mod loader
    /// (`1.12.2-forge`: that game with that loader alone; launchers before 1.3.0 take
    /// such a name for no game); none: every game.
    #[serde(default)]
    pub games: Vec<String>,
    /// The first launcher version whose APK carries the fix: this one and newer ones
    /// do not take the patch. None: every launcher that reads the list.
    #[serde(default)]
    pub below: Option<String>,
    pub files: Vec<NativeFile>,
}

#[derive(Debug, Clone, Default, Deserialize)]
#[serde(deny_unknown_fields)]
struct Raw {
    #[serde(default)]
    about: String,
    patches: Vec<Patch>,
}

/// A patch's id: `26.4-1`, lower case letters, digits, dots and dashes.
pub fn id_ok(id: &str) -> bool {
    (1..=32).contains(&id.len())
        && id
            .bytes()
            .next()
            .is_some_and(|b| b.is_ascii_lowercase() || b.is_ascii_digit())
        && id
            .bytes()
            .all(|b| b.is_ascii_lowercase() || b.is_ascii_digit() || b == b'.' || b == b'-')
        && !id.contains("..")
}

/// A library's file name as the game's loaders look for it: `lib<name>.so`.
pub fn name_ok(name: &str) -> bool {
    name.len() <= 64
        && name
            .strip_prefix("lib")
            .and_then(|n| n.strip_suffix(".so"))
            .is_some_and(|n| {
                n.bytes()
                    .next()
                    .is_some_and(|b| b.is_ascii_lowercase() || b.is_ascii_digit())
                    && n.bytes().all(|b| {
                        b.is_ascii_lowercase() || b.is_ascii_digit() || b"_+-.".contains(&b)
                    })
                    && !n.contains("..")
            })
}

/// A game version's id as Mojang's list writes them.
fn game_ok(game: &str) -> bool {
    (1..=32).contains(&game.len())
        && game
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || b"._-".contains(&b))
}

/// A launcher version's numbers (`1.1.1`; `1.1.1-beta` as `1.1.1`).
pub(crate) fn numbers(version: &str) -> Option<(u64, u64, u64)> {
    let v = semver::Version::parse(version).ok()?;
    Some((v.major, v.minor, v.patch))
}

/// Where a file of a patch is on the update server.
pub fn url_of(patch: &Patch, file: &NativeFile) -> String {
    format!("{BASE}{}/{}", patch.id, file.name)
}

/// A patch as the launcher takes it: its id, games and launcher version in shape, one to
/// [`MAX_FILES`] files of distinct library names with real sums, within the bounds.
pub fn patch_ok(patch: &Patch) -> bool {
    shape_ok(patch, name_ok)
}

/// [`patch_ok`] for files whose names `name_ok` takes.
pub(crate) fn shape_ok(patch: &Patch, name_ok: fn(&str) -> bool) -> bool {
    let mut total = 0u64;
    let files_ok = (1..=MAX_FILES).contains(&patch.files.len())
        && patch.files.iter().enumerate().all(|(i, file)| {
            total = total.saturating_add(file.size);
            name_ok(&file.name)
                && sha256_ok(&file.sha256)
                && (1..=MAX_FILE_BYTES).contains(&file.size)
                && patch.files[..i].iter().all(|other| other.name != file.name)
        });
    id_ok(&patch.id)
        && patch.games.len() <= MAX_GAMES
        && patch.games.iter().all(|g| game_ok(g))
        && patch
            .below
            .as_deref()
            .is_none_or(|b| b.len() <= 16 && numbers(b).is_some() && !b.contains(['-', '+']))
        && files_ok
        && total <= MAX_PATCH_BYTES
}

/// Reads a list: None when it is not right as a whole; a patch that is not right is
/// left out.
pub fn parse(text: &str) -> Option<Vec<Patch>> {
    let raw: Raw = serde_json::from_str(text).ok()?;
    if raw.about.len() > MAX_ABOUT || raw.patches.len() > MAX_PATCHES {
        return None;
    }
    Some(raw.patches.into_iter().filter(patch_ok).collect())
}

/// The list in use: the signed one while it holds and is right, else the built-in one.
pub fn list() -> Vec<Patch> {
    if let Some(data) = crate::signed_data::current(crate::signed_data::PHONE_NATIVES)
        && let Ok(text) = serde_json::to_string(&*data)
        && let Some(list) = parse(&text)
    {
        return list;
    }
    parse(LIST).unwrap_or_default()
}

/// The patch a game of version `game` with the mod loader `loader` takes on a launcher of
/// version `launcher`: the first one for that game whose fix this launcher's APK does not
/// carry yet. Loaders can change a game's libraries: Cleanroom gives 1.12.2 a new JNA.
pub fn for_game<'a>(
    list: &'a [Patch],
    game: &str,
    loader: Option<LoaderKind>,
    launcher: &str,
) -> Option<&'a Patch> {
    list.iter()
        .find(|patch| patch_ok(patch) && fits(patch, game, loader, launcher))
}

/// Whether a patch is for `game` with the mod loader `loader`, on a launcher of version
/// `launcher`.
pub(crate) fn fits(patch: &Patch, game: &str, loader: Option<LoaderKind>, launcher: &str) -> bool {
    let Some(launcher) = numbers(launcher) else {
        return false;
    };
    let with_loader = loader.map(|kind| format!("{game}-{}", kind.as_str()));
    (patch.games.is_empty()
        || patch
            .games
            .iter()
            .any(|g| g == game || with_loader.as_ref() == Some(g)))
        && patch
            .below
            .as_deref()
            .and_then(numbers)
            .is_none_or(|below| launcher < below)
}

/// The folder name of a patch: a sum over its id and files, so a patch republished with
/// other files is kept apart.
pub fn key(patch: &Patch) -> String {
    let mut files: Vec<&NativeFile> = patch.files.iter().collect();
    files.sort_by(|a, b| a.name.cmp(&b.name));
    let mut hasher = Sha256Hasher::new();
    hasher.update(patch.id.as_bytes());
    hasher.update(b"\n");
    for file in files {
        hasher.update(format!("{} {} {}\n", file.name, file.sha256, file.size).as_bytes());
    }
    hex::encode(hasher.finalize())
}

/// Where a patch is kept: `runtimes/app-natives/<key>`.
pub fn patch_dir(root: &DataRoot, patch: &Patch) -> PathBuf {
    root.runtimes_dir().join(DIR).join(key(patch))
}

/// Whether `dir` holds the patch exactly: every file with its sum, nothing else.
pub fn verified(dir: &Path, patch: &Patch) -> bool {
    let Some(mut found) = names(dir) else {
        return false;
    };
    let mut wanted: Vec<String> = patch.files.iter().map(|f| f.name.clone()).collect();
    found.sort();
    wanted.sort();
    found == wanted
        && patch
            .files
            .iter()
            .all(|file| file_ok(&dir.join(&file.name), &file.sha256, file.size))
}

/// Removes the patches and mods' libraries in `home` whose folder is not in `keep`.
fn tidy(home: &Path, keep: &[String]) {
    let Ok(entries) = std::fs::read_dir(home) else {
        return;
    };
    for entry in entries.flatten() {
        let name = entry.file_name().to_string_lossy().into_owned();
        if !keep.contains(&name) {
            let _ = std::fs::remove_dir_all(entry.path());
            let _ = std::fs::remove_file(entry.path());
        }
    }
}

/// The patch's folder, checked file by file; downloaded first when it is missing or not
/// right. None when it cannot be had: the game then starts without it. `in_use` are the
/// folders ([`key`]) this start already counts on: a download clears out what the lists no
/// longer name, and the lists can change while a game is being prepared.
pub async fn have(
    root: &DataRoot,
    transport: Option<&HttpTransport>,
    patch: &Patch,
    in_use: &[String],
    cancel: &CancelToken,
) -> Option<PathBuf> {
    // The engine's fixes (`crate::phone_engine`) bring LWJGL's jars too.
    if !patch_ok(patch) && !shape_ok(patch, crate::phone_engine::name_ok) {
        return None;
    }
    let dir = patch_dir(root, patch);
    let check = |dir: PathBuf| {
        let patch = patch.clone();
        async move {
            let checked = dir.clone();
            tokio::task::spawn_blocking(move || verified(&checked, &patch))
                .await
                .unwrap_or(false)
                .then_some(dir)
        }
    };
    if let Some(dir) = check(dir.clone()).await {
        return Some(dir);
    }
    let transport = transport?;
    let staging_name = format!(".staging-natives-{}", Uuid::new_v4());
    let staging = root.runtimes_dir().join(&staging_name);
    let mut requests = Vec::with_capacity(patch.files.len());
    for file in &patch.files {
        requests.push(DownloadRequest {
            source: SourcePolicy::PhoneNatives,
            url: SourcePolicy::PhoneNatives
                .check(&url_of(patch, file))
                .ok()?,
            path: format!("runtimes/{staging_name}/{}", file.name),
            size: file.size,
            digest: Digest::Sha256(Sha256::parse(&file.sha256).ok()?),
            label: Some(file.name.clone()),
        });
    }
    let executor = Executor::new(transport.clone(), root.clone(), ExecutorConfig::default());
    let job = Uuid::new_v4();
    let run = executor.run(job, requests, cancel, &NoProgress);
    let downloaded = matches!(tokio::time::timeout(DOWNLOAD_TIMEOUT, run).await, Ok(Ok(_)));
    if !downloaded {
        let _ = tokio::fs::remove_dir_all(root.download_staging(job)).await;
        let _ = tokio::fs::remove_dir_all(&staging).await;
        return None;
    }
    let in_use = in_use.to_vec();
    let (place_patch, place_staging, place_dir) = (patch.clone(), staging.clone(), dir.clone());
    let placed = tokio::task::spawn_blocking(move || {
        if !verified(&place_staging, &place_patch) {
            return false;
        }
        // One at a time: another start may be placing the same patch, or already runs on it.
        static PLACING: std::sync::Mutex<()> = std::sync::Mutex::new(());
        let _placing = PLACING.lock().unwrap_or_else(|e| e.into_inner());
        if verified(&place_dir, &place_patch) {
            return true;
        }
        // A damaged folder of the same patch goes first.
        if std::fs::symlink_metadata(&place_dir).is_ok() {
            let _ = std::fs::remove_dir_all(&place_dir);
            let _ = std::fs::remove_file(&place_dir);
        }
        let Some(parent) = place_dir.parent() else {
            return false;
        };
        if std::fs::create_dir_all(parent).is_err()
            || std::fs::rename(&place_staging, &place_dir).is_err()
        {
            return false;
        }
        // The lists as they are now, not as they were before the wait for the lock: what
        // another start placed meanwhile by a newer list stays.
        let mods = crate::phone_mod_libraries::list();
        let keep: Vec<String> = list()
            .iter()
            .map(key)
            .chain(mods.iter().map(|library| key(&library.patch())))
            .chain(crate::phone_engine::keys())
            .chain(in_use)
            .chain([key(&place_patch)])
            .collect();
        tidy(parent, &keep);
        true
    })
    .await
    .unwrap_or(false);
    let _ = tokio::fs::remove_dir_all(&staging).await;
    if !placed {
        return None;
    }
    // Checked again: what the game loads is what was verified.
    check(dir).await
}

#[cfg(test)]
mod tests;
