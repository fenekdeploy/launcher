//! The point to go back to after a change of an installation's mods
//! "Put back as it was".
//!
//! It lives in `instances/<id>/rollback/`, beside the game folder: `saved.json`
//! (when, the content lock as it was, the names in each content folder, the
//! world copies) and `files/<path>`, copies of the files the change was about
//! to replace or remove. A second change before the game ran well with the
//! first adds what it touches for the first time and keeps the rest: "Bring back"
//! goes back to the state before the first one. Once the game ran well, the
//! next change starts a new point; a point is kept [`KEEP_DAYS`] days.
//!
//! Before the first change every world of the installation is copied into the
//! backup store (`BeforeUpdate`, the newest [`WORLD_COPIES`] kept per
//! world): the copy comes first, and when it fails nothing changes and the
//! player chooses to go on without it. A modpack's or mood's update keeps the
//! whole installation copy it makes already, and the installation's version,
//! loader and mood, instead of single files.
//!
//! "Bring back" removes what the launcher put in since (a file in today's lock,
//! installed after the point, whose name was not there), puts the copies back
//! and restores the lock; a file the player dropped in by hand stays. With the
//! worlds, each copied world is restored too (`backup::undo_change`).
//!
//! `saved.json` is read as untrusted: bounded, every path through
//! `content_path`, every world name through `valid_world_name`, and a copy
//! counts only when the store has it for the same installation and world.

use std::collections::{BTreeMap, HashSet};
use std::fs;
use std::path::{Path, PathBuf};

use serde::{Deserialize, Serialize};

use super::{ContentLock, content_path, enabled_form, load_lock, lock_path, now, present};
use crate::backup::store::{self, Reason, Scope, Snapshot, SnapshotInfo, Store};
use crate::error::{LauncherError, LauncherResult};
use crate::loader::LoaderChoice;
use crate::mods::mood::MoodMemory;
use crate::storage::models::InstanceFile;
use crate::storage::paths::{DataRoot, InstanceId};

const DIR: &str = "rollback";
const SAVED: &str = "saved.json";
const FILES: &str = "files";
/// Files one point keeps (as many as one check offers).
pub const MAX_FILES: usize = 300;
/// Names remembered per folder.
const MAX_NAMES: usize = 5000;
/// The saved lock is a content lock; a larger one is not ours.
const MAX_LOCK_BYTES: usize = super::MAX_LOCK_BYTES as usize;
/// How long a point is offered.
pub const KEEP_DAYS: i64 = 7;
/// Copies made before a change kept per world.
pub const WORLD_COPIES: usize = 3;
/// Worlds copied before one change, at most.
pub const MAX_WORLDS: usize = 200;
/// The safe detail on an error of the copy step: the interface offers to go
/// on without the copy.
pub const COPY_STEP: &str = "worldCopy";

/// Whether an error is a failed copy before a change, which the interface offers to
/// go on without.
pub fn is_copy_failure(error: &LauncherError) -> bool {
    error
        .safe_details
        .as_ref()
        .and_then(|d| d.get("step"))
        .is_some_and(|step| *step == crate::error::SafeValue::from(COPY_STEP))
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
struct KeptWorld {
    name: String,
    /// The backup made just before the change.
    backup: String,
}

/// The installation's game as it was before a pack's update.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct KeptGame {
    pub version_id: String,
    pub loader: Option<LoaderChoice>,
    /// LiteLoader's version next to Forge; none also in a copy kept before it was saved.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub liteloader: Option<String>,
}

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
struct Saved {
    /// Seconds, as the lock's `installedAt`.
    at: i64,
    /// The content lock as it was, or none when there was none.
    lock: Option<ContentLock>,
    /// Relative folder → the names in it, as on disk.
    folders: BTreeMap<String, Vec<String>>,
    /// The copies in `files/`, relative to the game folder.
    files: Vec<String>,
    /// The worlds copied before the change.
    #[serde(default)]
    worlds: Vec<KeptWorld>,
    /// The player went on without copying the worlds.
    #[serde(default)]
    without_worlds: bool,
    /// The copy of the whole installation a pack's or mood's update made.
    #[serde(default)]
    whole: Option<String>,
    #[serde(default)]
    game: Option<KeptGame>,
    #[serde(default)]
    mood: Option<MoodMemory>,
    /// The game ran well since: the next change starts a new point.
    #[serde(default)]
    ran_well: bool,
}

/// A point to go back to, as the interface shows it.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Point {
    /// When the first change of it was made, in seconds.
    pub at: i64,
    /// Until when it is offered, in seconds.
    pub until: i64,
    /// The game ran well since.
    pub ran_well: bool,
    /// A pack's or mood's update: the whole installation goes back.
    pub whole: bool,
    /// The worlds that come back with "Bring back"; for a whole point, every
    /// world of the copy.
    pub worlds: Vec<String>,
    /// Of those, the ones changed since their copy (played in): going back
    /// loses that, so the interface asks first.
    pub changed: Vec<String>,
    /// The player went on without copying the worlds.
    pub without_worlds: bool,
}

/// Whether the folder differs from the copy's files under `prefix` (a whole
/// installation's `saves/<name>/`, or the whole copy with "").
fn changed_since(folder: &Path, snapshot: &Snapshot, prefix: &str) -> bool {
    let mut part = snapshot.clone();
    part.files = snapshot
        .files
        .iter()
        .filter_map(|f| {
            f.path.strip_prefix(prefix).map(|rest| store::FileEntry {
                path: rest.to_owned(),
                ..f.clone()
            })
        })
        .collect();
    !folder.is_dir() || !Store::unchanged(folder, &part)
}

fn dir(root: &DataRoot, id: InstanceId) -> PathBuf {
    root.instance_dir(id).join(DIR)
}

fn read(root: &DataRoot, id: InstanceId) -> Option<Saved> {
    let path = dir(root, id).join(SAVED);
    let meta = fs::symlink_metadata(&path).ok()?;
    if !meta.is_file() || meta.len() > (MAX_LOCK_BYTES + 4 * 1024 * 1024) as u64 {
        return None;
    }
    let saved: Saved = serde_json::from_slice(&fs::read(&path).ok()?).ok()?;
    live(&saved, now()).then_some(saved)
}

/// Not older than [`KEEP_DAYS`], and not from the future (a clock set back
/// by more than a minute leaves nothing to go back to).
fn live(saved: &Saved, at: i64) -> bool {
    saved.at <= at + 60 && at - saved.at < KEEP_DAYS * 24 * 60 * 60
}

fn write(root: &DataRoot, id: InstanceId, saved: &Saved) -> LauncherResult<()> {
    let text = serde_json::to_vec(saved)
        .map_err(|_| LauncherError::internal("Couldn’t save the list of saved files."))?;
    let base = dir(root, id);
    fs::create_dir_all(&base).map_err(|e| keep_error(&e))?;
    // Written last: without it nothing counts as kept.
    crate::storage::atomic::write(&base.join(SAVED), &text).map_err(|e| keep_error(&e))
}

fn keep_error(e: &std::io::Error) -> LauncherError {
    LauncherError::from_io(e, "Saving files the update will replace")
}

/// Since when the content is kept, in seconds, while the game has not run well
/// since: the feed's card offers "Put back as it was".
pub fn kept(root: &DataRoot, id: InstanceId) -> Option<i64> {
    read(root, id).filter(|s| !s.ran_well).map(|s| s.at)
}

/// The point to go back to, while it is offered.
pub fn point(root: &DataRoot, id: InstanceId) -> Option<Point> {
    let saved = read(root, id)?;
    let store = Store::new(root.path());
    let saves = root.game_dir(id).join("saves");
    let mut changed = Vec::new();
    let worlds = match &saved.whole {
        Some(whole) => match store.load(whole).ok().filter(|s| whole_of(s, id)) {
            Some(copy) => {
                let names = worlds_in(&copy);
                for name in &names {
                    if changed_since(&saves.join(name), &copy, &format!("saves/{name}/")) {
                        changed.push(name.clone());
                    }
                }
                names
            }
            None => Vec::new(),
        },
        None => {
            let mut names = Vec::new();
            for kept in saved.worlds.iter().take(MAX_WORLDS) {
                if !store::valid_world_name(&kept.name) || names.contains(&kept.name) {
                    continue;
                }
                let Some(copy) = store.load(&kept.backup).ok().filter(|s| {
                    s.info.instance_id == id
                        && s.info.scope
                            == Scope::World {
                                name: kept.name.clone(),
                            }
                }) else {
                    continue;
                };
                if changed_since(&saves.join(&kept.name), &copy, "") {
                    changed.push(kept.name.clone());
                }
                names.push(kept.name.clone());
            }
            names
        }
    };
    Some(Point {
        at: saved.at,
        until: saved.at + KEEP_DAYS * 24 * 60 * 60,
        ran_well: saved.ran_well,
        whole: saved.whole.is_some(),
        worlds,
        changed,
        without_worlds: saved.without_worlds,
    })
}

/// The game ran well with the change: the feed's card goes, the point stays
/// until it is old or the next change.
pub fn ran_well(root: &DataRoot, id: InstanceId) {
    if let Some(mut saved) = read(root, id)
        && !saved.ran_well
    {
        saved.ran_well = true;
        let _ = write(root, id, &saved);
    }
}

/// Forgets the point.
pub fn clear(root: &DataRoot, id: InstanceId) {
    let _ = fs::remove_dir_all(dir(root, id));
}

/// The content folders a set of paths touches: the three top ones always,
/// and the data packs of each world named.
fn folders_for(paths: &[String]) -> Vec<String> {
    let mut folders: Vec<String> = ["mods", "resourcepacks", "shaderpacks"]
        .iter()
        .map(|f| (*f).to_owned())
        .collect();
    for path in paths {
        if let ["saves", world, "datapacks", _] = path.split('/').collect::<Vec<_>>().as_slice() {
            let folder = format!("saves/{world}/datapacks");
            if !folders.contains(&folder) {
                folders.push(folder);
            }
        }
    }
    folders
}

fn names_in(game: &Path, folder: &str) -> Vec<String> {
    let Ok(entries) = fs::read_dir(game.join(folder)) else {
        return Vec::new();
    };
    let mut names: Vec<String> = entries
        .filter_map(Result::ok)
        .filter_map(|e| e.file_name().to_str().map(str::to_owned))
        .take(MAX_NAMES)
        .collect();
    names.sort();
    names
}

/// Copies each world named into the backup store before a change; a world
/// whose last copy before a change is unchanged keeps it. Checks the free
/// space first. An error carries [`COPY_STEP`].
fn copy_worlds(
    root: &DataRoot,
    instance: &InstanceFile,
    names: &[String],
) -> LauncherResult<Vec<KeptWorld>> {
    let marked = |e: LauncherError| e.with_detail("step", COPY_STEP);
    let store = Store::new(root.path());
    let saves = root.game_dir(instance.id).join("saves");
    let mut kept = Vec::new();
    for name in names.iter().take(MAX_WORLDS) {
        let scope = Scope::World { name: name.clone() };
        let folder = saves.join(name);
        let previous = store.latest(instance.id, &scope);
        if let Some(last) = &previous
            && last.info.reason == Reason::BeforeUpdate
            && Store::unchanged(&folder, last)
        {
            kept.push(KeptWorld {
                name: name.clone(),
                backup: last.info.id.clone(),
            });
            continue;
        }
        let need = Store::new_bytes_at_most(&folder, previous.as_ref()).map_err(marked)?;
        crate::worlds::safety::ensure_space(root.path(), need).map_err(marked)?;
        let (info, _) =
            crate::backup::snapshot(root, instance, scope.clone(), Reason::BeforeUpdate)
                .map_err(marked)?;
        store.prune_made_for(instance.id, &scope, Reason::BeforeUpdate, WORLD_COPIES);
        kept.push(KeptWorld {
            name: name.clone(),
            backup: info.id,
        });
    }
    Ok(kept)
}

/// Whether a file came in after the point was made: its folder was recorded
/// without its name. Going back removes it, so it is not kept.
fn came_since(saved: &Saved, on: &str) -> bool {
    let Some((folder, name)) = on.rsplit_once('/') else {
        return false;
    };
    saved
        .folders
        .get(folder)
        .is_some_and(|names| !names.iter().any(|n| enabled_form(n) == name))
}

/// Keeps the files at `paths` (relative to the game folder, on or off), what
/// the content folders hold and, with `worlds`, a copy of every world, before
/// a change replaces or removes them.
pub fn save(
    root: &DataRoot,
    instance: &InstanceFile,
    paths: &[String],
    worlds: bool,
) -> LauncherResult<()> {
    if paths.len() > MAX_FILES {
        return Err(LauncherError::invalid_input(
            "Too many files to update at once.",
        ));
    }
    let id = instance.id;
    let game = root.game_dir(id);
    for path in paths {
        content_path(&game, path)?;
    }
    let mut saved = match read(root, id) {
        // The copy of the whole installation covers any change after it.
        Some(saved) if !saved.ran_well && saved.whole.is_some() => return Ok(()),
        Some(saved) if !saved.ran_well => saved,
        _ => {
            clear(root, id);
            Saved {
                at: now(),
                lock: fs::symlink_metadata(lock_path(root, id))
                    .is_ok_and(|m| m.is_file())
                    .then(|| load_lock(root, id)),
                ..Saved::default()
            }
        }
    };
    // The worlds first: when that fails nothing else is kept.
    if worlds {
        let copied: HashSet<&str> = saved.worlds.iter().map(|w| w.name.as_str()).collect();
        let missing: Vec<String> = crate::backup::worlds(&game)
            .into_iter()
            .filter(|n| !copied.contains(n.as_str()))
            .collect();
        let made = copy_worlds(root, instance, &missing)?;
        saved.worlds.extend(made);
    } else if saved.worlds.is_empty() {
        saved.without_worlds = true;
    }
    let base = dir(root, id);
    for path in paths {
        let Some(there) = present(&game, enabled_form(path)) else {
            continue;
        };
        let from = content_path(&game, &there)?;
        let on = enabled_form(&there);
        // Not following links: only plain files are copied; a file kept
        // already keeps its first copy.
        if !fs::symlink_metadata(&from).is_ok_and(|m| m.is_file())
            || saved.files.iter().any(|f| enabled_form(f) == on)
            || came_since(&saved, on)
        {
            continue;
        }
        if saved.files.len() >= MAX_FILES {
            return Err(LauncherError::invalid_input(
                "Too many files to update at once.",
            ));
        }
        let to = there
            .split('/')
            .fold(base.join(FILES), |p, part| p.join(part));
        if let Some(parent) = to.parent() {
            fs::create_dir_all(parent).map_err(|e| keep_error(&e))?;
        }
        fs::copy(&from, &to).map_err(|e| keep_error(&e))?;
        saved.files.push(there);
    }
    for folder in folders_for(paths) {
        saved
            .folders
            .entry(folder)
            .or_insert_with_key(|folder| names_in(&game, folder));
    }
    write(root, id, &saved)
}

/// Before the installation's loader changes: the worlds copied as before a
/// mods change, and its version and loader kept so that "Bring back" brings
/// them back.
pub fn save_game(root: &DataRoot, instance: &InstanceFile, worlds: bool) -> LauncherResult<()> {
    save(root, instance, &[], worlds)?;
    let Some(mut saved) = read(root, instance.id) else {
        return Ok(());
    };
    if saved.whole.is_none() && saved.game.is_none() {
        saved.game = Some(KeptGame {
            version_id: instance.version_id.clone(),
            loader: instance.loader.clone(),
            liteloader: instance.liteloader.clone(),
        });
        write(root, instance.id, &saved)?;
    }
    Ok(())
}

/// Keeps the copy of the whole installation a pack's or mood's update just
/// made, with the installation's lock, version, loader and mood as they are.
/// A point not yet run well with keeps its first copy.
pub fn save_whole(
    root: &DataRoot,
    instance: &InstanceFile,
    backup: &SnapshotInfo,
) -> LauncherResult<()> {
    let id = instance.id;
    if backup.instance_id != id || backup.scope != Scope::Installation {
        return Err(LauncherError::internal(
            "This backup is from another installation.",
        ));
    }
    if read(root, id).is_some_and(|s| !s.ran_well && s.whole.is_some()) {
        return Ok(());
    }
    clear(root, id);
    let saved = Saved {
        at: now(),
        lock: fs::symlink_metadata(lock_path(root, id))
            .is_ok_and(|m| m.is_file())
            .then(|| load_lock(root, id)),
        whole: Some(backup.id.clone()),
        game: Some(KeptGame {
            version_id: instance.version_id.clone(),
            loader: instance.loader.clone(),
            liteloader: instance.liteloader.clone(),
        }),
        mood: crate::mods::mood::load_memory(root, id),
        ..Saved::default()
    };
    write(root, id, &saved)
}

fn whole_of(snapshot: &Snapshot, id: InstanceId) -> bool {
    snapshot.info.instance_id == id && snapshot.info.scope == Scope::Installation
}

/// The worlds (folders with a `level.dat`) in a copy of a whole installation.
fn worlds_in(snapshot: &Snapshot) -> Vec<String> {
    let mut names: Vec<String> = snapshot
        .files
        .iter()
        .filter_map(|f| match f.path.split('/').collect::<Vec<_>>().as_slice() {
            ["saves", name, "level.dat"] if store::valid_world_name(name) => {
                Some((*name).to_owned())
            }
            _ => None,
        })
        .collect();
    names.sort_by_key(|n| n.to_lowercase());
    names.dedup();
    names
}

/// What going back takes, checked: the store's copies of this installation
/// only.
pub struct Plan {
    saved: Saved,
    /// Each copied world and its copy; a copy the store no longer has is left
    /// out (and named in `lost`).
    pub worlds: Vec<(String, Snapshot)>,
    pub lost: Vec<String>,
    pub whole: Option<Snapshot>,
    pub game: Option<KeptGame>,
}

/// The point, checked, or why there is nothing to go back to.
pub fn plan(root: &DataRoot, id: InstanceId) -> LauncherResult<Plan> {
    let Some(saved) = read(root, id) else {
        return Err(LauncherError::invalid_input(
            "There’s nothing to undo: the change is more than a week old, or another change was made after it.",
        ));
    };
    let store = Store::new(root.path());
    let whole = match &saved.whole {
        Some(backup) => Some(
            store
                .load(backup)
                .ok()
                .filter(|s| whole_of(s, id))
                .ok_or_else(|| {
                    LauncherError::invalid_input(
                        "The copy of the installation made before the update was deleted.",
                    )
                })?,
        ),
        None => None,
    };
    let mut worlds = Vec::new();
    let mut lost = Vec::new();
    let mut seen = HashSet::new();
    for kept in saved.worlds.iter().take(MAX_WORLDS) {
        if !store::valid_world_name(&kept.name) || !seen.insert(kept.name.as_str()) {
            continue;
        }
        let scope = Scope::World {
            name: kept.name.clone(),
        };
        match store.load(&kept.backup) {
            Ok(snapshot) if snapshot.info.instance_id == id && snapshot.info.scope == scope => {
                worlds.push((kept.name.clone(), snapshot));
            }
            _ => lost.push(kept.name.clone()),
        }
    }
    let game = match &saved.game {
        Some(game) if crate::loader::valid_version(&game.version_id) => {
            if let Some(loader) = &game.loader {
                loader.validate()?;
            }
            Some(game.clone())
        }
        Some(_) => {
            return Err(LauncherError::invalid_input(
                "The saved Minecraft version isn’t valid.",
            ));
        }
        None => None,
    };
    Ok(Plan {
        saved,
        worlds,
        lost,
        whole,
        game,
    })
}

/// Puts back the kept files, the lock and the mood, then forgets the point;
/// the number of files put back. The worlds and a whole installation are the
/// caller's (`backup::undo_change`), which holds the installation.
pub fn put_back(root: &DataRoot, id: InstanceId, plan: &Plan) -> LauncherResult<usize> {
    let saved = &plan.saved;
    let game = root.game_dir(id);
    let base = dir(root, id);
    let undo =
        |e: &std::io::Error| LauncherError::from_io(e, "Restoring files from before the update");
    let mut put = 0;
    // A held own file (stage 2) still here after the point is put back keeps its
    // mark, and the wall stays either way: the point's record knows neither.
    let held_before = load_lock(root, id);
    let mut carried: Vec<super::LockedItem> = Vec::new();
    if saved.whole.is_none() {
        // What the launcher put in since: in today's lock, newer than the
        // copy, under a name that was not there.
        let was: HashSet<(String, String)> = saved
            .folders
            .iter()
            .flat_map(|(folder, names)| {
                names
                    .iter()
                    .map(move |n| (folder.clone(), enabled_form(n).to_owned()))
            })
            .collect();
        let now_lock = load_lock(root, id);
        for item in now_lock.items.iter().filter(|i| i.installed_at >= saved.at) {
            let Some((folder, name)) = item.path.rsplit_once('/') else {
                continue;
            };
            if !saved.folders.contains_key(folder)
                || was.contains(&(folder.to_owned(), name.to_owned()))
            {
                continue;
            }
            if let Some(there) = present(&game, &item.path)
                && let Ok(path) = content_path(&game, &there)
            {
                fs::remove_file(&path).map_err(|e| undo(&e))?;
            }
        }
        for relative in saved.files.iter().take(MAX_FILES) {
            let Ok(to) = content_path(&game, relative) else {
                continue;
            };
            let from = relative
                .split('/')
                .fold(base.join(FILES), |p, part| p.join(part));
            if !fs::symlink_metadata(&from).is_ok_and(|m| m.is_file()) {
                continue;
            }
            // The other form of the same file (turned on or off since) goes.
            let on = enabled_form(relative);
            for form in [on.to_owned(), format!("{on}.disabled")] {
                if form != *relative
                    && let Ok(other) = content_path(&game, &form)
                    && fs::symlink_metadata(&other).is_ok()
                {
                    let _ = fs::remove_file(&other);
                }
            }
            if fs::symlink_metadata(&to).is_ok() {
                fs::remove_file(&to).map_err(|e| undo(&e))?;
            }
            if let Some(parent) = to.parent() {
                fs::create_dir_all(parent).map_err(|e| undo(&e))?;
            }
            fs::copy(&from, &to).map_err(|e| undo(&e))?;
            put += 1;
        }
        let restored: HashSet<&str> = saved.files.iter().map(|f| enabled_form(f)).collect();
        carried = held_before
            .items
            .iter()
            .filter(|i| {
                i.held_code.is_some()
                    && !restored.contains(enabled_form(&i.path))
                    && present(&game, &i.path).is_some()
            })
            .cloned()
            .collect();
    }
    let walled = held_before.walled.clone().filter(|_| saved.whole.is_none());
    if !carried.is_empty() || walled.is_some() {
        let mut lock = saved.lock.clone().unwrap_or_else(|| super::ContentLock {
            schema_version: crate::storage::document::SCHEMA_VERSION,
            ..super::ContentLock::default()
        });
        for item in carried {
            lock.items
                .retain(|i| enabled_form(&i.path) != enabled_form(&item.path));
            lock.items.push(item);
        }
        if lock.walled.is_none() {
            lock.walled = walled;
        }
        // Kept from both: each held file that played here, before the update or after.
        if saved.whole.is_none() {
            for sha in held_before.walled_for {
                if !lock.walled_for.contains(&sha) {
                    lock.walled_for.push(sha);
                }
            }
        }
        super::save_lock(root, id, &lock)?;
    } else {
        match &saved.lock {
            Some(lock) => super::save_lock(root, id, lock)?,
            None => {
                let _ = fs::remove_file(lock_path(root, id));
            }
        }
    }
    if let Some(mood) = saved.mood.as_ref().filter(|m| m.sound()) {
        crate::mods::mood::save_memory(root, id, mood)?;
    }
    clear(root, id);
    Ok(put)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::mods::content::LockedItem;

    fn item(path: &str, at: i64) -> LockedItem {
        LockedItem {
            path: path.to_owned(),
            sha256: "0".repeat(64),
            size: 1,
            project_id: format!("p-{path}"),
            version_id: "v".to_owned(),
            kind: "mod".to_owned(),
            title: path.to_owned(),
            version_number: "1".to_owned(),
            published: 0,
            icon: None,
            dependency: false,
            requires: None,
            installed_at: at,
            source: None,
            from: None,
            held_code: None,
        }
    }

    fn setup() -> (tempfile::TempDir, DataRoot, InstanceFile) {
        let temp = tempfile::tempdir().unwrap();
        let state = crate::state::AppState::initialize(
            DataRoot::new(temp.path().to_path_buf()),
            "test",
            crate::validation::MemoryPolicy::from_physical_bytes(16 << 30),
            Box::new(crate::state::NoopSink),
        );
        let id = state
            .create_instance(crate::state::dto::MutationRequest {
                request_id: uuid::Uuid::new_v4().to_string(),
                payload: crate::state::dto::CreateInstancePayload {
                    liteloader: false,
                    display_name: "Survival".into(),
                    version_id: "1.21.1".into(),
                    loader: None,
                },
            })
            .unwrap()
            .id;
        let instance = state.instance(id).unwrap();
        let root = state.data_root().unwrap();
        fs::create_dir_all(root.game_dir(id).join("mods")).unwrap();
        (temp, root, instance)
    }

    fn restore(root: &DataRoot, id: InstanceId) -> LauncherResult<usize> {
        let plan = plan(root, id)?;
        put_back(root, id, &plan)
    }

    fn world(root: &DataRoot, id: InstanceId, name: &str, text: &str) {
        write(root, id, &format!("saves/{name}/level.dat"), text);
        write(
            root,
            id,
            &format!("saves/{name}/region/r.0.0.mca"),
            "chunks",
        );
    }

    fn write(root: &DataRoot, id: InstanceId, path: &str, text: &str) {
        let full = root.game_dir(id).join(path);
        fs::create_dir_all(full.parent().unwrap()).unwrap();
        fs::write(full, text).unwrap();
    }

    fn lock_with(root: &DataRoot, id: InstanceId, items: Vec<LockedItem>) {
        let lock = ContentLock {
            schema_version: crate::storage::document::SCHEMA_VERSION,
            items,
            pack: None,
            published: None,
            published_print: None,
            pinned: Vec::new(),
            walled: None,
            walled_for: Vec::new(),
        };
        super::super::save_lock(root, id, &lock).unwrap();
    }

    #[test]
    fn undo_puts_the_old_files_and_lock_back_and_removes_what_came() {
        let (_temp, root, instance) = setup();
        let id = instance.id;
        write(&root, id, "mods/a-1.jar", "old a");
        write(&root, id, "mods/b-1.jar.disabled", "old b");
        write(&root, id, "mods/mine.jar", "the player's");
        lock_with(
            &root,
            id,
            vec![item("mods/a-1.jar", 10), item("mods/b-1.jar", 10)],
        );
        save(
            &root,
            &instance,
            &["mods/a-1.jar".to_owned(), "mods/b-1.jar".to_owned()],
            false,
        )
        .unwrap();
        assert!(kept(&root, id).is_some());

        // The update: new files, a new dependency, the old ones gone.
        let later = now();
        fs::remove_file(root.game_dir(id).join("mods/a-1.jar")).unwrap();
        fs::remove_file(root.game_dir(id).join("mods/b-1.jar.disabled")).unwrap();
        write(&root, id, "mods/a-2.jar", "new a");
        write(&root, id, "mods/b-2.jar.disabled", "new b");
        write(&root, id, "mods/dep.jar", "new dependency");
        write(&root, id, "mods/dropped.jar", "dropped in by hand");
        lock_with(
            &root,
            id,
            vec![
                item("mods/a-2.jar", later),
                item("mods/b-2.jar", later),
                item("mods/dep.jar", later),
            ],
        );

        assert_eq!(restore(&root, id).unwrap(), 2);
        let mut names = names_in(&root.game_dir(id), "mods");
        names.sort();
        assert_eq!(
            names,
            ["a-1.jar", "b-1.jar.disabled", "dropped.jar", "mine.jar"]
        );
        assert_eq!(
            fs::read_to_string(root.game_dir(id).join("mods/a-1.jar")).unwrap(),
            "old a"
        );
        let lock = load_lock(&root, id);
        assert_eq!(
            lock.items
                .iter()
                .map(|i| i.path.as_str())
                .collect::<Vec<_>>(),
            ["mods/a-1.jar", "mods/b-1.jar"]
        );
        assert!(kept(&root, id).is_none());
        assert!(restore(&root, id).is_err());
    }

    #[test]
    fn a_held_file_put_in_since_keeps_its_mark_and_the_wall() {
        let (_temp, root, instance) = setup();
        let id = instance.id;
        write(&root, id, "mods/x.jar", "let go");
        write(&root, id, "mods/other-1.jar", "old other");
        lock_with(
            &root,
            id,
            vec![item("mods/x.jar", 10), item("mods/other-1.jar", 10)],
        );
        // One held file played here before the update too.
        let mut lock = load_lock(&root, id);
        lock.walled = Some(std::collections::BTreeMap::new());
        lock.walled_for = vec!["aa".to_owned()];
        super::super::save_lock(&root, id, &lock).unwrap();
        save(&root, &instance, &["mods/other-1.jar".to_owned()], false).unwrap();
        // A friend's file under the same name, still checked, replaces it.
        write(&root, id, "mods/x.jar", "held");
        let mut held = item("mods/x.jar", now());
        held.held_code = Some("K7QM-3XRP".to_owned());
        let mut lock = load_lock(&root, id);
        lock.items[0] = held;
        lock.walled = Some(std::collections::BTreeMap::new());
        lock.walled_for.push("ab".to_owned());
        super::super::save_lock(&root, id, &lock).unwrap();

        restore(&root, id).unwrap();
        let lock = load_lock(&root, id);
        let x = lock.items.iter().find(|i| i.path == "mods/x.jar").unwrap();
        assert_eq!(x.held_code.as_deref(), Some("K7QM-3XRP"));
        assert!(lock.walled.is_some());
        assert_eq!(lock.walled_for, ["aa", "ab"]);
        assert!(crate::mods::held::in_installation(&root, id));
    }

    #[test]
    fn a_second_update_keeps_the_first_copy() {
        let (_temp, root, instance) = setup();
        let id = instance.id;
        write(&root, id, "mods/a-1.jar", "first");
        lock_with(&root, id, vec![item("mods/a-1.jar", 10)]);
        save(&root, &instance, &["mods/a-1.jar".to_owned()], false).unwrap();
        fs::remove_file(root.game_dir(id).join("mods/a-1.jar")).unwrap();
        write(&root, id, "mods/a-2.jar", "second");
        lock_with(&root, id, vec![item("mods/a-2.jar", now())]);
        save(&root, &instance, &["mods/a-2.jar".to_owned()], false).unwrap();
        fs::remove_file(root.game_dir(id).join("mods/a-2.jar")).unwrap();
        write(&root, id, "mods/a-3.jar", "third");
        lock_with(&root, id, vec![item("mods/a-3.jar", now())]);

        restore(&root, id).unwrap();
        assert_eq!(names_in(&root.game_dir(id), "mods"), ["a-1.jar"]);
        assert_eq!(
            fs::read_to_string(root.game_dir(id).join("mods/a-1.jar")).unwrap(),
            "first"
        );
    }

    #[test]
    fn paths_outside_the_content_folders_are_refused() {
        let (_temp, root, instance) = setup();
        let id = instance.id;
        for bad in [
            "../x.jar",
            "mods/../../x.jar",
            "options.txt",
            "mods/a/b.jar",
            "/etc/passwd",
            "mods/.hidden",
        ] {
            assert!(
                save(&root, &instance, &[bad.to_owned()], false).is_err(),
                "{bad}"
            );
        }
        assert!(kept(&root, id).is_none());
        let many: Vec<String> = (0..=MAX_FILES).map(|n| format!("mods/{n}.jar")).collect();
        assert!(save(&root, &instance, &many, false).is_err());
    }

    #[test]
    fn clear_forgets_and_a_damaged_record_is_nothing() {
        let (_temp, root, instance) = setup();
        let id = instance.id;
        write(&root, id, "mods/a.jar", "a");
        save(&root, &instance, &["mods/a.jar".to_owned()], false).unwrap();
        clear(&root, id);
        assert!(kept(&root, id).is_none());
        fs::create_dir_all(dir(&root, id)).unwrap();
        fs::write(dir(&root, id).join(SAVED), "{not json").unwrap();
        assert!(kept(&root, id).is_none());
    }

    #[test]
    fn worlds_are_copied_first_and_a_later_change_adds_its_files() {
        let (_temp, root, instance) = setup();
        let id = instance.id;
        world(&root, id, "Home", "v1");
        write(&root, id, "mods/a-1.jar", "old a");
        write(&root, id, "mods/b-1.jar", "old b");
        lock_with(
            &root,
            id,
            vec![item("mods/a-1.jar", 10), item("mods/b-1.jar", 10)],
        );
        save(&root, &instance, &["mods/a-1.jar".to_owned()], true).unwrap();
        let first = point(&root, id).unwrap();
        assert_eq!(first.worlds, ["Home"]);
        assert!(first.changed.is_empty());
        assert!(!first.whole && !first.ran_well && !first.without_worlds);
        write(&root, id, "saves/Home/level.dat", "played, longer");
        assert_eq!(point(&root, id).unwrap().changed, ["Home"]);
        assert_eq!(first.until - first.at, KEEP_DAYS * 24 * 60 * 60);
        let copies = Store::new(root.path()).list();
        assert_eq!(copies.len(), 1);
        assert_eq!(copies[0].info.reason, Reason::BeforeUpdate);

        // A second change before playing: b is kept too, the world copy stays one.
        fs::remove_file(root.game_dir(id).join("mods/a-1.jar")).unwrap();
        write(&root, id, "mods/a-2.jar", "new a");
        save(&root, &instance, &["mods/b-1.jar".to_owned()], true).unwrap();
        assert_eq!(Store::new(root.path()).list().len(), 1);
        fs::remove_file(root.game_dir(id).join("mods/b-1.jar")).unwrap();
        lock_with(&root, id, vec![item("mods/a-2.jar", now())]);

        assert_eq!(restore(&root, id).unwrap(), 2);
        assert_eq!(names_in(&root.game_dir(id), "mods"), ["a-1.jar", "b-1.jar"]);
        assert!(point(&root, id).is_none());
    }

    #[test]
    fn after_a_good_run_the_next_change_starts_a_new_point() {
        let (_temp, root, instance) = setup();
        let id = instance.id;
        write(&root, id, "mods/a-1.jar", "first");
        save(&root, &instance, &["mods/a-1.jar".to_owned()], false).unwrap();
        assert!(point(&root, id).unwrap().without_worlds);
        ran_well(&root, id);
        assert!(kept(&root, id).is_none(), "the feed's card goes");
        assert!(point(&root, id).unwrap().ran_well, "the point stays");
        fs::write(root.game_dir(id).join("mods/a-1.jar"), "second").unwrap();
        save(&root, &instance, &["mods/a-1.jar".to_owned()], false).unwrap();
        assert!(!point(&root, id).unwrap().ran_well);
        fs::write(root.game_dir(id).join("mods/a-1.jar"), "third").unwrap();
        restore(&root, id).unwrap();
        assert_eq!(
            fs::read_to_string(root.game_dir(id).join("mods/a-1.jar")).unwrap(),
            "second"
        );
    }

    #[test]
    fn an_old_or_future_point_is_nothing() {
        let (_temp, root, instance) = setup();
        let id = instance.id;
        write(&root, id, "mods/a.jar", "a");
        save(&root, &instance, &["mods/a.jar".to_owned()], false).unwrap();
        let mut saved = read(&root, id).unwrap();
        for at in [now() - KEEP_DAYS * 24 * 60 * 60 - 1, now() + 3600] {
            saved.at = at;
            super::write(&root, id, &saved).unwrap();
            assert!(point(&root, id).is_none());
            assert!(kept(&root, id).is_none());
            assert!(plan(&root, id).is_err());
        }
    }

    #[test]
    fn a_forged_record_names_no_other_world_or_installation() {
        let (_temp, root, instance) = setup();
        let id = instance.id;
        world(&root, id, "Home", "v1");
        write(&root, id, "mods/a.jar", "a");
        save(&root, &instance, &["mods/a.jar".to_owned()], true).unwrap();
        let mut saved = read(&root, id).unwrap();
        let real = saved.worlds[0].backup.clone();
        saved.worlds = vec![
            KeptWorld {
                name: "../../evil".into(),
                backup: real.clone(),
            },
            KeptWorld {
                name: "Other".into(),
                backup: real.clone(),
            },
            KeptWorld {
                name: "Home".into(),
                backup: "../../x".into(),
            },
            KeptWorld {
                name: "Home".into(),
                backup: real,
            },
        ];
        saved.files = vec!["../outside.jar".into(), "options.txt".into()];
        super::write(&root, id, &saved).unwrap();
        let checked = plan(&root, id).unwrap();
        assert_eq!(
            checked
                .worlds
                .iter()
                .map(|(n, _)| n.as_str())
                .collect::<Vec<_>>(),
            Vec::<&str>::new(),
            "the first Home names a bad copy, the second is the same world"
        );
        assert_eq!(checked.lost, ["Other", "Home"]);
        assert_eq!(put_back(&root, id, &checked).unwrap(), 0);
        assert!(!root.instance_dir(id).join("outside.jar").exists());

        // A whole copy that is of another installation, or a bad version.
        save(&root, &instance, &["mods/a.jar".to_owned()], false).unwrap();
        let mut saved = read(&root, id).unwrap();
        saved.whole = Some(uuid::Uuid::new_v4().to_string());
        super::write(&root, id, &saved).unwrap();
        assert!(plan(&root, id).is_err());
        saved.whole = None;
        saved.game = Some(KeptGame {
            version_id: "../1.21".into(),
            loader: None,
            liteloader: None,
        });
        super::write(&root, id, &saved).unwrap();
        assert!(plan(&root, id).is_err());
        // Junk is nothing.
        fs::write(dir(&root, id).join(SAVED), vec![b'['; 100_000]).unwrap();
        assert!(point(&root, id).is_none());
    }

    #[test]
    fn each_world_keeps_its_last_copies_and_an_unchanged_one_is_reused() {
        let (_temp, root, instance) = setup();
        let id = instance.id;
        world(&root, id, "Home", "v0");
        let store = Store::new(root.path());
        save(&root, &instance, &[], true).unwrap();
        save(&root, &instance, &[], true).unwrap();
        assert_eq!(store.list().len(), 1, "unchanged: the copy is reused");
        for n in 1..=5 {
            clear(&root, id);
            write(
                &root,
                id,
                "saves/Home/level.dat",
                &format!("v{n}{}", "x".repeat(n)),
            );
            save(&root, &instance, &[], true).unwrap();
        }
        assert_eq!(store.list().len(), WORLD_COPIES);
        let point = read(&root, id).unwrap();
        assert!(store.load(&point.worlds[0].backup).is_ok());
    }
}
