//! The worlds of an installation on its page ("Installation worlds"): the
//! list, a world's details, and the changes made from its menu. Every change
//! takes the activity permit of the installation, so none runs while its game
//! does (a world open to friends, is in that game) or while anything
//! else changes files.

use crate::stats::SaveStep as Step;
use serde::{Deserialize, Serialize};
use tauri::{AppHandle, Manager, Runtime};

use super::{ExportResult, blocking, window_title};
use crate::backup::{Reason, Scope};
use crate::error::{ErrorCode, LauncherError, LauncherResult};
use crate::state::AppState;
use crate::state::dto::MutationRequest;
use crate::storage::models::OperationKind;
use crate::storage::paths::InstanceId;
use crate::worlds::{level_rules, saves};

/// Runs `work` with the installation's permit; the console and the page hear
/// of it as of any other change.
fn with_permit<T>(
    state: &AppState,
    instance: InstanceId,
    request_id: &str,
    work: impl FnOnce() -> LauncherResult<T>,
) -> LauncherResult<T> {
    let permit = state.activity().try_acquire(
        OperationKind::Backup,
        Some(instance),
        request_id.to_owned(),
    )?;
    state.announce_runs();
    let result = work();
    drop(permit);
    state.announce_runs();
    result
}

/// `result`, counted for the anonymous statistics when it went well.
fn counted<T>(state: &AppState, step: Step, result: LauncherResult<T>) -> LauncherResult<T> {
    if result.is_ok() {
        crate::stats::save(state, step);
    }
    result
}

/// The worlds of an installation, played last first.
#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct InstanceSaves {
    pub worlds: Vec<saves::SaveSummary>,
    /// All the worlds in its saves; more than `worlds` past [`saves::MAX_WORLDS`].
    pub total: usize,
    /// Its game opens a world at once (`launch::server::opens_worlds`).
    pub quick_play: bool,
    /// Where each listed world stands with the player's cloud, by folder;
    /// empty while its worlds do not sync.
    pub sync: std::collections::BTreeMap<String, crate::account_sync::service::SaveSync>,
}

#[tauri::command]
pub async fn instance_saves<R: Runtime>(
    app: AppHandle<R>,
    instance_id: InstanceId,
) -> LauncherResult<InstanceSaves> {
    let marks_app = app.clone();
    let mut saves = blocking(app, move |state| {
        let root = state.require_data_root()?;
        let instance = state.require_instance(instance_id)?;
        let (worlds, total) = saves::list(&root.game_dir(instance_id));
        // What a stopped copy or a held delete left there goes on the side.
        let game = root.game_dir(instance_id);
        std::thread::spawn(move || crate::worlds::staged::sweep(&game));
        Ok(InstanceSaves {
            worlds,
            total,
            quick_play: crate::launch::server::opens_worlds(
                &instance.version_id,
                instance.loader.as_ref().map(|l| l.kind),
            ),
            sync: std::collections::BTreeMap::new(),
        })
    })
    .await?;
    let folders: Vec<String> = saves.worlds.iter().map(|w| w.folder.clone()).collect();
    let sync = marks_app.state::<std::sync::Arc<crate::account_sync::service::AccountSync>>();
    saves.sync = sync
        .world_marks(&marks_app, instance_id, &folders)
        .unwrap_or_default();
    Ok(saves)
}

#[tauri::command]
pub async fn save_details<R: Runtime>(
    app: AppHandle<R>,
    instance_id: InstanceId,
    save: String,
) -> LauncherResult<saves::SaveDetails> {
    blocking(app, move |state| {
        let root = state.require_data_root()?;
        state.require_instance(instance_id)?;
        let mut details = saves::details(&root.game_dir(instance_id), &save);
        if let Ok(saves::SaveDetails {
            rules: Some(rules), ..
        }) = &mut details
        {
            let key = level_rules::copy_key(&instance_id.to_string(), &save);
            let dir = saves::world_dir(&root.game_dir(instance_id), &save)?;
            rules.earlier = level_rules::earlier_of(
                &level_rules::copies_dir(root.path()),
                &key,
                &dir,
                chrono::Utc::now(),
            );
        }
        counted(state, Step::Details, details)
    })
    .await
}

/// A world's data packs, on and off (C).
#[tauri::command]
pub async fn save_datapacks<R: Runtime>(
    app: AppHandle<R>,
    instance_id: InstanceId,
    save: String,
) -> LauncherResult<Vec<crate::worlds::datapacks::Datapack>> {
    blocking(app, move |state| {
        let root = state.require_data_root()?;
        state.require_instance(instance_id)?;
        let dir = saves::world_dir(&root.game_dir(instance_id), &save)?;
        crate::worlds::datapacks::list(&dir)
    })
    .await
}

#[derive(Debug, Clone, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct SaveDatapackPayload {
    pub instance_id: InstanceId,
    pub save: String,
    /// The pack's file or folder name.
    pub file: String,
    pub on: bool,
}

/// Turns a world's data pack on or off; the game sees it at the next opening.
#[tauri::command]
pub async fn save_set_datapack<R: Runtime>(
    app: AppHandle<R>,
    request: MutationRequest<SaveDatapackPayload>,
) -> LauncherResult<()> {
    crate::state::ledger::validate_request_id(&request.request_id)?;
    let MutationRequest {
        request_id,
        payload,
    } = request;
    blocking(app, move |state| {
        let root = state.require_data_root()?;
        state.require_instance(payload.instance_id)?;
        with_permit(state, payload.instance_id, &request_id, || {
            let dir = saves::world_dir(&root.game_dir(payload.instance_id), &payload.save)?;
            let step = if payload.on {
                Step::PackOn
            } else {
                Step::PackOff
            };
            counted(
                state,
                step,
                crate::worlds::datapacks::set(&dir, &payload.file, payload.on),
            )
        })
    })
    .await
}

#[derive(Debug, Clone, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct SaveNamePayload {
    pub instance_id: InstanceId,
    pub save: String,
    /// The world's new name, or the copy's.
    pub name: String,
}

/// Copies a world inside its installation under a new name; the copy's folder.
#[tauri::command]
pub async fn save_duplicate<R: Runtime>(
    app: AppHandle<R>,
    request: MutationRequest<SaveNamePayload>,
) -> LauncherResult<String> {
    crate::state::ledger::validate_request_id(&request.request_id)?;
    let MutationRequest {
        request_id,
        payload,
    } = request;
    let name = saves::valid_new_name(&payload.name)?;
    blocking(app, move |state| {
        let root = state.require_data_root()?;
        state.require_instance(payload.instance_id)?;
        with_permit(state, payload.instance_id, &request_id, || {
            let copied =
                saves::duplicate(&root.game_dir(payload.instance_id), &payload.save, &name);
            counted(state, Step::Copied, copied)
        })
    })
    .await
}

/// Gives a world a new name in its `level.dat`; its folder stays.
#[tauri::command]
pub async fn save_rename<R: Runtime>(
    app: AppHandle<R>,
    request: MutationRequest<SaveNamePayload>,
) -> LauncherResult<()> {
    crate::state::ledger::validate_request_id(&request.request_id)?;
    let MutationRequest {
        request_id,
        payload,
    } = request;
    let name = saves::valid_new_name(&payload.name)?;
    blocking(app, move |state| {
        let root = state.require_data_root()?;
        state.require_instance(payload.instance_id)?;
        with_permit(state, payload.instance_id, &request_id, || {
            let dir = saves::world_dir(&root.game_dir(payload.instance_id), &payload.save)?;
            counted(state, Step::Renamed, saves::rename(&dir, &name))
        })
    })
    .await
}

#[derive(Debug, Clone, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct SaveRulesPayload {
    pub instance_id: InstanceId,
    pub save: String,
    /// Only known words and yes or no: anything else fails to deserialize.
    pub change: level_rules::RulesChange,
    /// "Put it back": counted as that, not as the changes it makes.
    #[serde(default)]
    pub back: bool,
}

/// The steps a change is counted as, nothing of the world.
fn rules_steps(change: &level_rules::RulesChange, back: bool) -> Vec<Step> {
    if back {
        return vec![Step::RulesBack];
    }
    let mut steps = Vec::new();
    if change.difficulty.is_some() {
        steps.push(Step::Difficulty);
    }
    if change.locked.is_some() {
        steps.push(Step::Lock);
    }
    if change.cheats.is_some() {
        steps.push(Step::Cheats);
    }
    if change.hardcore == Some(false) {
        steps.push(Step::NotHardcore);
    } else if change.mode.is_some() {
        steps.push(Step::Mode);
    }
    if change.game_rules.is_some() {
        steps.push(Step::GameRule);
    }
    steps
}

/// Changes a world's difficulty, its lock, cheats, hardcore, the player's mode or
/// game rules; the rules it has after. Refused while another program has the world
/// open. The files from before the first change are kept 7 days.
#[tauri::command]
pub async fn save_set_rules<R: Runtime>(
    app: AppHandle<R>,
    request: MutationRequest<SaveRulesPayload>,
) -> LauncherResult<level_rules::WorldRules> {
    crate::state::ledger::validate_request_id(&request.request_id)?;
    let MutationRequest {
        request_id,
        payload,
    } = request;
    blocking(app, move |state| {
        let root = state.require_data_root()?;
        state.require_instance(payload.instance_id)?;
        with_permit(state, payload.instance_id, &request_id, || {
            let dir = saves::world_dir(&root.game_dir(payload.instance_id), &payload.save)?;
            let copies = level_rules::copies_dir(root.path());
            let key = level_rules::copy_key(&payload.instance_id.to_string(), &payload.save);
            let place = level_rules::Place {
                dir: &dir,
                copies: &copies,
                key: &key,
            };
            let after = level_rules::set(place, payload.change, chrono::Utc::now())?;
            for step in rules_steps(&payload.change, payload.back) {
                crate::stats::save(state, step);
            }
            Ok(after)
        })
    })
    .await
}

#[derive(Debug, Clone, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct SaveIconPayload {
    pub instance_id: InstanceId,
    pub save: String,
    /// A 64×64 PNG, base64.
    pub png: String,
}

/// Sets a world's icon from a picture the page cut to 64×64; the core decodes
/// it again and writes only its pixels.
#[tauri::command]
pub async fn save_set_icon<R: Runtime>(
    app: AppHandle<R>,
    request: MutationRequest<SaveIconPayload>,
) -> LauncherResult<()> {
    use base64::Engine as _;
    crate::state::ledger::validate_request_id(&request.request_id)?;
    let MutationRequest {
        request_id,
        payload,
    } = request;
    let bad = || LauncherError::invalid_input("This picture can’t be used as a world icon.");
    if payload.png.len() > saves::ICON_BYTES.div_ceil(3) * 4 {
        return Err(bad());
    }
    let bytes = base64::engine::general_purpose::STANDARD
        .decode(payload.png.as_bytes())
        .map_err(|_| bad())?;
    let png = saves::clean_icon(&bytes)?;
    blocking(app, move |state| {
        let root = state.require_data_root()?;
        state.require_instance(payload.instance_id)?;
        with_permit(state, payload.instance_id, &request_id, || {
            let dir = saves::world_dir(&root.game_dir(payload.instance_id), &payload.save)?;
            counted(state, Step::Icon, saves::set_icon(&dir, &png))
        })
    })
    .await
}

/// Saves a world as a zip where the player chooses.
#[tauri::command]
pub async fn save_export<R: Runtime>(
    app: AppHandle<R>,
    instance_id: InstanceId,
    save: String,
    name: Option<String>,
    title: Option<String>,
    share: Option<bool>,
) -> LauncherResult<ExportResult> {
    {
        let state = app.state::<AppState>();
        let root = state.require_data_root()?;
        state.require_instance(instance_id)?;
        saves::world_dir(&root.game_dir(instance_id), &save)?;
    }
    let file_name = saves::zip_name(
        &name
            .as_deref()
            .and_then(saves::clean_name)
            .unwrap_or_else(|| save.clone()),
    );
    let title = window_title(title, "Save the world as zip");
    let language = app.state::<AppState>().settings().language;
    let target = crate::file_dialog::save_or_share(
        &app,
        title,
        file_name,
        super::zip_filter(language.as_str()),
        share.unwrap_or(false),
    )
    .await
    .map_err(zip_location)?;
    let Some(target) = target else {
        return Ok(ExportResult {
            saved: false,
            file_name: None,
        });
    };
    let written = target.path().to_path_buf();
    blocking(app, move |state| {
        let root = state.require_data_root()?;
        with_permit(
            state,
            instance_id,
            &uuid::Uuid::new_v4().to_string(),
            || {
                let dir = saves::world_dir(&root.game_dir(instance_id), &save)?;
                counted(state, Step::ZipSaved, saves::export(&dir, &save, &written))
            },
        )
    })
    .await?;
    let file_name = target.finish().await.map_err(zip_location)?;
    Ok(ExportResult {
        saved: true,
        file_name,
    })
}

/// A save dialog's problem as the world zip's error.
fn zip_location(problem: crate::file_dialog::FileProblem) -> LauncherError {
    match problem {
        crate::file_dialog::FileProblem::Unreadable => {
            LauncherError::new(ErrorCode::InvalidInput, "The zip can’t be saved here.")
        }
        other => other.launcher_error(),
    }
}

/// Picks a world's zip in the native dialog and adds the world to the
/// installation; its folder, or none when the dialog was closed.
#[tauri::command]
pub async fn save_import_zip<R: Runtime>(
    app: AppHandle<R>,
    instance_id: InstanceId,
    title: Option<String>,
) -> LauncherResult<Option<String>> {
    app.state::<AppState>().require_instance(instance_id)?;
    let title = window_title(title, "Choose the world's zip");
    let filter = super::zip_filter(app.state::<AppState>().settings().language.as_str());
    let picked = crate::file_dialog::pick_file(&app, title, filter, super::IMPORT_ZIP_MAX)
        .await
        .map_err(crate::file_dialog::FileProblem::launcher_error)?;
    let Some(picked) = picked else {
        return Ok(None);
    };
    let (path, _copy) = picked.into_parts();
    blocking(app, move |state| {
        let root = state.require_data_root()?;
        with_permit(
            state,
            instance_id,
            &uuid::Uuid::new_v4().to_string(),
            || {
                let added = saves::import_zip(&root.game_dir(instance_id), &path).map(Some);
                counted(state, Step::ZipAdded, added)
            },
        )
    })
    .await
}

#[derive(Debug, Clone, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct SaveDeletePayload {
    pub instance_id: InstanceId,
    pub save: String,
    /// The player chose to delete it although its backup failed.
    #[serde(default)]
    pub without_copy: bool,
}

/// What a delete did.
#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct SaveDeleted {
    pub deleted: bool,
    /// The backup that brings it back ("Bring back"), kept 7 days.
    pub backup_id: Option<String>,
    /// Why the backup failed: the world is still there, and the player is asked
    /// whether to delete it without one.
    pub copy_failed: Option<String>,
    /// Another program holds some of its files: the launcher removes them later.
    pub left_files: bool,
}

/// Deletes a world after a backup of it; without a backup only when asked.
#[tauri::command]
pub async fn save_delete<R: Runtime>(
    app: AppHandle<R>,
    request: MutationRequest<SaveDeletePayload>,
) -> LauncherResult<SaveDeleted> {
    crate::state::ledger::validate_request_id(&request.request_id)?;
    let MutationRequest {
        request_id,
        payload,
    } = request;
    blocking(app, move |state| {
        let root = state.require_data_root()?;
        let instance = state.require_instance(payload.instance_id)?;
        let deleted = with_permit(state, payload.instance_id, &request_id, || {
            let dir = saves::world_dir(&root.game_dir(payload.instance_id), &payload.save)?;
            let mut backup_id = None;
            if !payload.without_copy {
                let scope = Scope::World {
                    name: payload.save.clone(),
                };
                match crate::backup::create_locked(
                    state,
                    &root,
                    &instance,
                    scope,
                    Reason::BeforeDelete,
                ) {
                    Ok(info) => backup_id = Some(info.id),
                    Err(error) => {
                        return Ok(SaveDeleted {
                            deleted: false,
                            backup_id: None,
                            copy_failed: Some(error.message),
                            left_files: false,
                        });
                    }
                }
            }
            let left_files = !saves::remove(&dir)?;
            // Its rules' copy goes with it: a new world of the same name is another.
            level_rules::forget(
                &level_rules::copies_dir(root.path()),
                &level_rules::copy_key(&payload.instance_id.to_string(), &payload.save),
            );
            state.console().info("A world was deleted");
            let step = if backup_id.is_some() {
                Step::Deleted
            } else {
                Step::DeletedNoCopy
            };
            crate::stats::save(state, step);
            Ok(SaveDeleted {
                deleted: true,
                backup_id,
                copy_failed: None,
                left_files,
            })
        })?;
        // Backups of worlds deleted over a week ago go now.
        let store = crate::backup::Store::new(root.path());
        saves::prune_deleted(&store, chrono::Utc::now());
        Ok(deleted)
    })
    .await
}

#[derive(Debug, Clone, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct SaveUndeletePayload {
    pub instance_id: InstanceId,
    pub backup_id: String,
}

/// "Bring back": brings back a world deleted from the installation page, from the
/// backup made before; beside a world that took its folder since, as a copy.
/// Its folder.
#[tauri::command]
pub async fn save_undelete<R: Runtime>(
    app: AppHandle<R>,
    request: MutationRequest<SaveUndeletePayload>,
) -> LauncherResult<String> {
    crate::state::ledger::validate_request_id(&request.request_id)?;
    let payload = request.payload;
    blocking(app, move |state| {
        let root = state.require_data_root()?;
        state.require_instance(payload.instance_id)?;
        let store = crate::backup::Store::new(root.path());
        let snapshot = store.load(&payload.backup_id)?;
        let info = &snapshot.info;
        let Scope::World { name } = &info.scope else {
            return Err(LauncherError::invalid_input(
                "This is not a backup of a deleted world.",
            ));
        };
        if info.reason != Reason::BeforeDelete || info.instance_id != payload.instance_id {
            return Err(LauncherError::invalid_input(
                "This is not a backup of a deleted world.",
            ));
        }
        let taken =
            std::fs::symlink_metadata(root.game_dir(payload.instance_id).join("saves").join(name))
                .is_ok();
        let restored = crate::backup::restore(state, &payload.backup_id, taken)?;
        let back = restored
            .world
            .ok_or_else(|| LauncherError::internal("Couldn’t bring the world back."));
        counted(state, Step::BroughtBack, back)
    })
    .await
}

/// Deletes backups of worlds deleted over a week ago; at start, after a pause.
pub fn prune_later(root: crate::storage::paths::DataRoot) {
    tauri::async_runtime::spawn(async move {
        tokio::time::sleep(std::time::Duration::from_secs(120)).await;
        let _ = tauri::async_runtime::spawn_blocking(move || {
            let store = crate::backup::Store::new(root.path());
            saves::prune_deleted(&store, chrono::Utc::now());
        })
        .await;
    });
}
