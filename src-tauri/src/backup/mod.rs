//! Incremental backups of worlds and installations.
//!
//! The store (see [`store`]) keeps each distinct file once; this module adds the
//! rules around it: one backup or restore at a time under the activity permit
//! (never while the installation's game runs), a backup of the current state
//! before a restore replaces it, and automatic backups after a game session.

pub mod reminders;
pub mod store;

use std::path::{Path, PathBuf};

use serde::{Deserialize, Serialize};
use uuid::Uuid;

use crate::error::{ErrorCode, LauncherError, LauncherResult};
use crate::state::AppState;
use crate::storage::models::{InstanceFile, OperationKind};
use crate::storage::paths::{DataRoot, InstanceId};
pub use store::{Origin, Reason, Scope, SnapshotInfo, Store};

/// Automatic backups kept per world unless the user changes it.
pub const DEFAULT_KEEP: u32 = 10;
/// Most automatic backups kept per world.
pub const MAX_KEEP: u32 = 100;

pub fn validate_keep(keep: u32) -> LauncherResult<u32> {
    if (1..=MAX_KEEP).contains(&keep) {
        Ok(keep)
    } else {
        Err(LauncherError::templated(
            ErrorCode::InvalidInput,
            "You can keep between 1 and {max} automatic backups.",
            crate::error::params([("max", u64::from(MAX_KEEP).into())]),
        ))
    }
}

/// The worlds of one installation.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct InstanceWorlds {
    pub instance_id: InstanceId,
    pub worlds: Vec<String>,
}

/// What deleting every backup of a deleted installation frees.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct DeletedBytes {
    pub instance_id: InstanceId,
    pub bytes: u64,
}

/// Every backup, the worlds that can be backed up, and the space used.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct BackupOverview {
    pub backups: Vec<SnapshotInfo>,
    pub worlds: Vec<InstanceWorlds>,
    /// Bytes all stored files take; shared files count once.
    pub store_bytes: u64,
    /// Per deleted installation with backups, newest backup first: the bytes only
    /// its backups use, which deleting them all frees.
    pub deleted_bytes: Vec<DeletedBytes>,
    /// The bytes only deleted installations' backups use, together.
    pub deleted_total_bytes: u64,
}

/// Where a restore wrote to.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct RestoreResult {
    /// The world folder name (a new one for a copy); `None` for an installation.
    pub world: Option<String>,
    /// The new installation a whole-installation backup became.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub instance_id: Option<InstanceId>,
}

/// What the user made or added in an installation's game folder: the
/// files a delete would lose. Game files the launcher downloads are elsewhere.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct UserData {
    pub worlds: Vec<String>,
    pub mods: u64,
    pub resource_packs: u64,
    pub shader_packs: u64,
    pub screenshots: u64,
    /// Every file of the game folder, settings and logs included.
    pub bytes: u64,
}

impl UserData {
    /// Worlds, mods, packs or screenshots: worth a backup before deleting.
    pub fn any(&self) -> bool {
        !self.worlds.is_empty()
            || self.mods + self.resource_packs + self.shader_packs + self.screenshots > 0
    }
}

/// Entries directly inside `dir` (files or folders; packs can be either).
fn entries(dir: &Path) -> u64 {
    std::fs::read_dir(dir).map_or(0, |e| {
        e.filter_map(Result::ok)
            .filter(|e| !e.file_name().to_string_lossy().starts_with('.'))
            .count() as u64
    })
}

pub fn user_data(game_dir: &Path) -> UserData {
    UserData {
        worlds: worlds(game_dir),
        mods: entries(&game_dir.join("mods")),
        resource_packs: entries(&game_dir.join("resourcepacks")),
        shader_packs: entries(&game_dir.join("shaderpacks")),
        screenshots: entries(&game_dir.join("screenshots")),
        bytes: crate::data_place::tree_size(game_dir),
    }
}

/// What deleting an installation would lose.
pub fn inspect(state: &AppState, instance_id: InstanceId) -> LauncherResult<UserData> {
    let root = state.require_data_root()?;
    state.require_instance(instance_id)?;
    Ok(user_data(&root.game_dir(instance_id)))
}

/// Deletes an installation, after a backup of its whole game folder when
/// asked. Refused while anything runs; files shared with other
/// installations (libraries, assets, Java) stay. The installation goes only once its
/// backup reads back and every file in it would restore.
pub fn delete_instance(
    state: &AppState,
    instance_id: InstanceId,
    backup: bool,
) -> LauncherResult<Option<SnapshotInfo>> {
    let root = state.require_data_root()?;
    let instance = state.require_instance(instance_id)?;
    with_permit(state, OperationKind::Backup, Some(instance_id), || {
        let saved = if backup && root.game_dir(instance_id).is_dir() {
            Some(restorable_backup(state, &root, &instance)?)
        } else {
            None
        };
        state.remove_instance(instance_id)?;
        // Store files only this installation used go too.
        crate::mods::depot::sweep_later(root.clone());
        Ok(saved)
    })
}

/// A backup of the whole installation before it is deleted, checked as a restore
/// would check it: its manifest reads back, every path is one this system can write,
/// and every object holds the bytes it lists. A damaged object (an earlier backup's,
/// which this one reused) is stored again from the installation once; a backup that
/// still fails stops the delete.
fn restorable_backup(
    state: &AppState,
    root: &DataRoot,
    instance: &InstanceFile,
) -> LauncherResult<SnapshotInfo> {
    let store = Store::new(root.path());
    let mut repaired = false;
    loop {
        let made = create_locked(
            state,
            root,
            instance,
            Scope::Installation,
            Reason::BeforeDelete,
        )?;
        let snapshot = store.load(&made.id)?;
        if let Some(entry) = snapshot
            .files
            .iter()
            .find(|f| store::safe_relative(&f.path).is_none())
        {
            let _ = store.delete(&made.id);
            return Err(LauncherError::invalid_input(
                "A file in this installation has a name that can’t be restored, so it wasn’t deleted.",
            )
            .with_detail("path", entry.path.clone()));
        }
        let unsound = store.unsound_objects(&snapshot);
        if unsound.is_empty() {
            return Ok(made);
        }
        let _ = store.delete(&made.id);
        if repaired {
            return Err(store_damaged());
        }
        state.console().warn(format!(
            "Backup: {} damaged stored files; storing them again",
            unsound.len()
        ));
        for sha256 in &unsound {
            store.drop_object(sha256);
        }
        repaired = true;
    }
}

fn store_damaged() -> LauncherError {
    LauncherError::new(
        ErrorCode::HashMismatch,
        "This backup is damaged and can’t be restored.",
    )
}

/// World folders (with a `level.dat`) of a game folder, by name.
pub fn worlds(game_dir: &Path) -> Vec<String> {
    if !crate::sandbox::plain_way(game_dir, Path::new("saves/x")) {
        return Vec::new();
    }
    let Ok(entries) = std::fs::read_dir(game_dir.join("saves")) else {
        return Vec::new();
    };
    let mut names: Vec<String> = entries
        .filter_map(Result::ok)
        // A world is a real folder with a real level.dat: a link the game made in its
        // saves is never followed.
        .filter(|e| {
            e.file_type().is_ok_and(|t| t.is_dir())
                && std::fs::symlink_metadata(e.path().join("level.dat")).is_ok_and(|m| m.is_file())
        })
        .filter_map(|e| e.file_name().to_str().map(str::to_owned))
        .filter(|n| store::valid_world_name(n))
        // A crash search's copy of a world is the launcher's, for a while.
        .filter(|n| n != crate::bisect::world::COPY)
        .collect();
    names.sort_by_key(|n| n.to_lowercase());
    names
}

fn source(root: &DataRoot, id: InstanceId, scope: &Scope) -> LauncherResult<PathBuf> {
    let game = root.game_dir(id);
    match scope {
        Scope::Installation => Ok(game),
        Scope::World { name } if store::valid_world_name(name) => {
            // The game may have put a link in place of `saves` or the world.
            if !crate::sandbox::plain_way(&game, &Path::new("saves").join(name).join("x")) {
                return Err(LauncherError::invalid_input(
                    "This world's folder is not a plain folder.",
                ));
            }
            Ok(game.join("saves").join(name))
        }
        Scope::World { .. } => Err(LauncherError::invalid_input("This world name is invalid.")),
    }
}

fn describe(scope: &Scope) -> String {
    match scope {
        Scope::World { name } => format!("world \"{name}\""),
        Scope::Installation => "the whole installation".to_owned(),
    }
}

fn mib(bytes: u64) -> String {
    format!("{:.1} MiB", bytes as f64 / (1024.0 * 1024.0))
}

/// Every backup and every installation's worlds.
pub fn overview(state: &AppState) -> LauncherResult<BackupOverview> {
    let root = state.require_data_root()?;
    let store = Store::new(root.path());
    let snapshots = store.list();
    let live = state.instance_ids();
    let gone = |id: InstanceId| !live.contains(&id);
    let (each, deleted_total_bytes) =
        store::unshared_bytes(&snapshots, gone, &store.pinned_objects());
    let mut deleted_bytes: Vec<DeletedBytes> = Vec::new();
    for id in snapshots.iter().map(|s| s.info.instance_id) {
        if gone(id) && !deleted_bytes.iter().any(|d| d.instance_id == id) {
            deleted_bytes.push(DeletedBytes {
                instance_id: id,
                bytes: each.get(&id).copied().unwrap_or(0),
            });
        }
    }
    Ok(BackupOverview {
        worlds: live
            .iter()
            .map(|&id| InstanceWorlds {
                instance_id: id,
                worlds: worlds(&root.game_dir(id)),
            })
            .collect(),
        backups: snapshots.into_iter().map(|s| s.info).collect(),
        store_bytes: store.size(),
        deleted_bytes,
        deleted_total_bytes,
    })
}

/// Backs up while the caller holds the permit.
pub(crate) fn create_locked(
    state: &AppState,
    root: &DataRoot,
    instance: &InstanceFile,
    scope: Scope,
    reason: Reason,
) -> LauncherResult<SnapshotInfo> {
    let console = state.console();
    console.info(format!(
        "Backing up {} of \"{}\"",
        describe(&scope),
        instance.display_name
    ));
    let (info, skipped) = snapshot(root, instance, scope, reason)?;
    told_done(console, &info, skipped);
    Ok(info)
}

/// Makes a snapshot without telling the console: `(snapshot, links skipped)`.
pub(crate) fn snapshot(
    root: &DataRoot,
    instance: &InstanceFile,
    scope: Scope,
    reason: Reason,
) -> LauncherResult<(SnapshotInfo, u64)> {
    let store = Store::new(root.path());
    let folder = source(root, instance.id, &scope)?;
    let previous = store.latest(instance.id, &scope);
    let (snapshot, skipped) = store.create(
        &folder,
        Origin {
            instance_id: instance.id,
            instance_name: instance.display_name.clone(),
            version_label: instance.version_label(),
            version_id: instance.version_id.clone(),
            loader: instance.loader.clone(),
            scope,
            reason,
        },
        previous.as_ref(),
    )?;
    Ok((snapshot.info, skipped))
}

/// Tells the console a backup was made.
pub(crate) fn told_done(console: &crate::console::Console, info: &SnapshotInfo, skipped: u64) {
    console.info(format!(
        "Backup done: {} files, {}, {} new",
        info.file_count,
        mib(info.total_bytes),
        mib(info.new_bytes)
    ));
    if skipped > 0 {
        console.warn(format!(
            "{skipped} symbolic links or unreadable names were not backed up"
        ));
    }
}

/// Runs `work` under the activity permit, refusing while anything else runs
/// (in particular this installation's game).
fn with_permit<T>(
    state: &AppState,
    kind: OperationKind,
    instance: Option<InstanceId>,
    work: impl FnOnce() -> LauncherResult<T>,
) -> LauncherResult<T> {
    let permit = state
        .activity()
        .try_acquire(kind, instance, Uuid::new_v4().to_string())?;
    state.announce_runs();
    let result = work();
    drop(permit);
    state.announce_runs();
    if let Err(error) = &result {
        state.console().warn(format!("Backup: {}", error.message));
    }
    result
}

/// Backs up a world or the whole installation now.
pub fn create(
    state: &AppState,
    instance_id: InstanceId,
    scope: Scope,
    reason: Reason,
) -> LauncherResult<SnapshotInfo> {
    let root = state.require_data_root()?;
    let instance = state.require_instance(instance_id)?;
    with_permit(state, OperationKind::Backup, Some(instance_id), || {
        create_locked(state, &root, &instance, scope, reason)
    })
}

/// A copy made inside an install of the same installation, which already holds the main
/// permit: a pack's update from the queue backs the installation up first.
/// Refused unless that install is the one running, so nothing else skips the permit.
pub fn create_in_own_install(
    state: &AppState,
    instance_id: InstanceId,
    scope: Scope,
    reason: Reason,
) -> LauncherResult<SnapshotInfo> {
    let ours = state
        .activity()
        .current()
        .is_some_and(|a| a.kind == OperationKind::Install && a.instance_id == Some(instance_id));
    if !ours {
        return Err(LauncherError::new(
            crate::error::ErrorCode::InstanceBusy,
            "This installation is busy. Wait for the current operation to finish.",
        ));
    }
    let root = state.require_data_root()?;
    let instance = state.require_instance(instance_id)?;
    let result = create_locked(state, &root, &instance, scope, reason);
    if let Err(error) = &result {
        state.console().warn(format!("Backup: {}", error.message));
    }
    result
}

/// A world folder name for a restored copy that does not exist yet.
fn copy_name(saves: &Path, name: &str, at: chrono::DateTime<chrono::Utc>) -> String {
    let base = format!("{name} (backup {})", at.format("%Y-%m-%d %H-%M"));
    let mut candidate = base.clone();
    let mut n = 2;
    while saves.join(&candidate).exists() {
        candidate = format!("{base} {n}");
        n += 1;
    }
    candidate
}

/// Restores a backup in place of the current world or installation (after
/// backing up the current state), or a world beside it as a copy.
pub fn restore(state: &AppState, backup_id: &str, as_copy: bool) -> LauncherResult<RestoreResult> {
    let root = state.require_data_root()?;
    let store = Store::new(root.path());
    let snapshot = store.load(backup_id)?;
    let info = &snapshot.info;
    if as_copy && info.scope == Scope::Installation {
        return Err(whole_in_place_only());
    }
    // The installation was deleted: a backup of all of it brings it back.
    let target = match (
        state.instance(info.instance_id),
        &info.scope,
        &info.version_id,
    ) {
        (Some(found), _, _) => Ok(found),
        (None, Scope::Installation, Some(version)) => Err(version.clone()),
        _ => {
            return Err(LauncherError::new(
                ErrorCode::InstanceNotFound,
                "The installation this backup belongs to was deleted. Only a backup of the whole installation can bring it back.",
            ));
        }
    };
    with_permit(
        state,
        OperationKind::Restore,
        Some(info.instance_id),
        || {
            let version = match target {
                Ok(instance) => {
                    return restore_locked(state, &root, &store, &snapshot, &instance, as_copy);
                }
                Err(version) => version,
            };
            let recreated = state.recreate_instance(
                info.instance_id,
                &info.instance_name,
                &version,
                info.loader.clone(),
            )?;
            // Nothing to keep in a folder just made: no backup of it before the restore.
            let result = store
                .restore_replacing(&snapshot, &root.game_dir(recreated.id))
                .map(|()| RestoreResult {
                    world: None,
                    instance_id: None,
                });
            match &result {
                Ok(_) => state.console().info(format!(
                    "Brought back the deleted installation \"{}\" ({})",
                    recreated.display_name,
                    recreated.version_label()
                )),
                // A failed restore leaves no empty installation behind.
                Err(_) => {
                    let _ = state.remove_instance(recreated.id);
                }
            }
            result
        },
    )
}

fn whole_in_place_only() -> LauncherError {
    LauncherError::invalid_input("A whole installation can only be restored to its original place.")
}

/// [`restore`] into an installation that exists, under the permit.
fn restore_locked(
    state: &AppState,
    root: &DataRoot,
    store: &Store,
    snapshot: &store::Snapshot,
    instance: &InstanceFile,
    as_copy: bool,
) -> LauncherResult<RestoreResult> {
    let console = state.console();
    let scope = snapshot.info.scope.clone();
    match (&scope, as_copy) {
        (Scope::World { name }, true) => {
            let game = root.game_dir(instance.id);
            // Never through a link the game put in place of `saves`.
            if !crate::sandbox::plain_way(&game, Path::new("saves/x")) {
                return Err(LauncherError::invalid_input(
                    "This installation's saves folder is not a normal folder.",
                ));
            }
            let saves = game.join("saves");
            let copy = copy_name(&saves, name, snapshot.info.created_at);
            store.restore_into(snapshot, &saves.join(&copy))?;
            console.info(format!("Backup restored as the world \"{copy}\""));
            Ok(RestoreResult {
                world: Some(copy),
                instance_id: None,
            })
        }
        (Scope::Installation, true) => Err(whole_in_place_only()),
        (_, false) => {
            let target = source(root, instance.id, &scope)?;
            if target.is_dir() {
                create_locked(state, root, instance, scope.clone(), Reason::BeforeRestore)?;
            }
            store.restore_replacing(snapshot, &target)?;
            console.info(format!(
                "Restored {} of \"{}\" from the backup of {}",
                describe(&scope),
                instance.display_name,
                snapshot.info.created_at.format("%Y-%m-%d %H:%M")
            ));
            Ok(RestoreResult {
                world: match scope {
                    Scope::World { name } => Some(name),
                    Scope::Installation => None,
                },
                instance_id: None,
            })
        }
    }
}

/// Restores a backup of a whole installation as a new installation named
/// `display_name`, beside the original, which stays as it is. The new
/// installation has the backup's version and loader and is not installed yet;
/// a failure leaves nothing.
pub fn restore_as_new(
    state: &AppState,
    backup_id: &str,
    display_name: &str,
) -> LauncherResult<RestoreResult> {
    let root = state.require_data_root()?;
    let store = Store::new(root.path());
    let snapshot = store.load(backup_id)?;
    let info = &snapshot.info;
    if info.scope != Scope::Installation {
        return Err(LauncherError::invalid_input(
            "You can only make a new installation from a backup of a whole installation.",
        ));
    }
    let Some(version) = info.version_id.clone() else {
        return Err(LauncherError::invalid_input(
            "This backup is too old to become a new installation.",
        ));
    };
    let display_name = crate::validation::validate_display_name(display_name)?;
    let id = InstanceId::generate();
    with_permit(state, OperationKind::Restore, Some(id), || {
        crate::worlds::safety::ensure_space(&root.instances_dir(), info.total_bytes)?;
        let made = state.recreate_instance(id, &display_name, &version, info.loader.clone())?;
        if let Err(error) = store.restore_replacing(&snapshot, &root.game_dir(id)) {
            let _ = state.remove_instance(id);
            return Err(error);
        }
        state.console().info(format!(
            "Restored the backup of \"{}\" of {} as the new installation \"{}\"",
            info.instance_name,
            info.created_at.format("%Y-%m-%d %H:%M"),
            made.display_name
        ));
        crate::stats::duplicate(state, crate::stats::DuplicateStep::BackupNew);
        Ok(RestoreResult {
            world: None,
            instance_id: Some(id),
        })
    })
}

/// What "Put back as it was" put back.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Undone {
    /// Files of the content folders put back.
    pub files: u64,
    /// The worlds restored from their copies.
    pub worlds: Vec<String>,
    /// Worlds whose copy was deleted since: left as they are.
    pub lost: Vec<String>,
    /// A whole installation came back (a pack's or mood's update).
    pub whole: bool,
    /// The earlier Minecraft version or loader came back: it needs an install.
    pub reinstall: bool,
}

/// Goes back to the point before the last change of the installation's mods
/// with `worlds`, its worlds too, each backed up as it is now first;
/// without, only the mods (a whole installation comes back without `saves`).
/// Never while its game runs or anything else holds the permit.
pub fn undo_change(
    state: &AppState,
    instance_id: InstanceId,
    worlds: bool,
) -> LauncherResult<Undone> {
    use crate::mods::content::rollback;
    let root = state.require_data_root()?;
    let instance = state.require_instance(instance_id)?;
    with_permit(state, OperationKind::Restore, Some(instance_id), || {
        let console = state.console();
        let plan = rollback::plan(&root, instance_id)?;
        let store = Store::new(root.path());
        let mut undone = Undone {
            whole: plan.whole.is_some(),
            ..Undone::default()
        };
        if let Some(snapshot) = &plan.whole {
            let target = root.game_dir(instance_id);
            if target.is_dir() {
                create_locked(
                    state,
                    &root,
                    &instance,
                    Scope::Installation,
                    Reason::BeforeRestore,
                )?;
            }
            if worlds {
                store.restore_replacing(snapshot, &target)?;
                undone.worlds = crate::backup::worlds(&target);
            } else {
                store.restore_replacing_keeping(snapshot, &target, "saves")?;
            }
        } else if worlds {
            for (name, snapshot) in &plan.worlds {
                let scope = Scope::World { name: name.clone() };
                let target = source(&root, instance_id, &scope)?;
                if target.is_dir() {
                    create_locked(state, &root, &instance, scope, Reason::BeforeRestore)?;
                }
                store.restore_replacing(snapshot, &target)?;
                undone.worlds.push(name.clone());
            }
            undone.lost.clone_from(&plan.lost);
        }
        undone.files = rollback::put_back(&root, instance_id, &plan)? as u64;
        if let Some(game) = &plan.game
            && (game.version_id != instance.version_id
                || game.loader != instance.loader
                || (game.liteloader.is_some() && game.liteloader != instance.liteloader))
        {
            // As after a pack moved it: it needs an install again.
            state.update_instance(instance_id, |i| {
                i.version_id.clone_from(&game.version_id);
                i.loader.clone_from(&game.loader);
                i.liteloader.clone_from(&game.liteloader);
                i.manifest_sha1 = None;
                i.health = crate::storage::models::InstallationHealth::NotInstalled;
            })?;
            undone.reinstall = true;
        }
        console.info(format!(
            "Went back to before the change: {} files, {} worlds",
            undone.files,
            undone.worlds.len()
        ));
        Ok(undone)
    })
}

/// Deletes a backup and the stored files no other backup uses. It is work of the
/// backup's installation (which may be deleted): it runs beside a world server,
/// which never reads this store, but not beside a game, another backup or a
/// reset.
pub fn delete(state: &AppState, backup_id: &str) -> LauncherResult<u64> {
    let root = state.require_data_root()?;
    let store = Store::new(root.path());
    let owner = store.load(backup_id)?.info.instance_id;
    with_permit(state, OperationKind::Backup, Some(owner), || {
        store.delete(backup_id)?;
        let freed = store.collect();
        state
            .console()
            .info(format!("Backup deleted; {} freed", mib(freed)));
        Ok(freed)
    })
}

/// Copies after a crashed game kept of each world.
pub const AFTER_CRASH_KEPT: usize = 2;

/// After a game session: backs up each world it changed, then keeps the newest
/// automatic backups per world. Does nothing unless switched on.
pub fn after_play(state: &AppState, instance_id: InstanceId, crashed: bool) {
    let settings = state.settings();
    if !settings.backup_after_play {
        return;
    }
    let (Ok(root), Ok(instance)) = (
        state.require_data_root(),
        state.require_instance(instance_id),
    ) else {
        return;
    };
    let keep = settings.backup_keep as usize;
    let _ = with_permit(state, OperationKind::Backup, Some(instance_id), || {
        let store = Store::new(root.path());
        // One world that fails (an unreadable file) never stops the others' copies.
        for name in worlds(&root.game_dir(instance_id)) {
            let scope = Scope::World { name };
            let made = (|| -> LauncherResult<()> {
                let folder = source(&root, instance_id, &scope)?;
                if store
                    .latest(instance_id, &scope)
                    .is_some_and(|last| Store::unchanged(&folder, &last))
                {
                    return Ok(());
                }
                // A crashed game's copies are kept apart, two of them.
                let reason = if crashed {
                    Reason::AfterCrash
                } else {
                    Reason::AfterPlay
                };
                create_locked(state, &root, &instance, scope.clone(), reason)?;
                if crashed {
                    store.prune_made_for(instance_id, &scope, Reason::AfterCrash, AFTER_CRASH_KEPT);
                } else {
                    store.prune(instance_id, &scope, keep);
                }
                Ok(())
            })();
            if let Err(error) = made {
                state.console().warn(format!("Backup: {}", error.message));
            }
        }
        store.collect();
        Ok(())
    });
}

#[cfg(test)]
mod tests;
