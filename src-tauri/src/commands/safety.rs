//! Unified Tauri commands for the client-side mod safety gate (`crate::mods::safety`):
//! confirming staged local files across all entry points, inspecting an installation's
//! `mods/` and `jar_mods` before launch, and resolving pre-launch safety findings.

use std::collections::HashSet;
use std::sync::Arc;

use tauri::{AppHandle, Manager, Runtime};

use super::{blocking, mods};
use crate::commands::content_drop::apply_staged_drop;
use crate::error::{ErrorCode, LauncherError, LauncherResult};
use crate::mods::safety::{
    PrelaunchSafetyAction, SafetyConfirmChoice, SafetyConfirmResult, SafetyPrompt, StagedBatch,
    inspect_installation_before_launch, remove_flagged_files,
};
use crate::state::AppState;
use crate::storage::paths::InstanceId;

fn apply_sandbox_choice(
    state: &AppState,
    instance_id: InstanceId,
    choice: SafetyConfirmChoice,
) -> LauncherResult<()> {
    if !crate::sandbox::OFFERED {
        return Ok(());
    }
    match choice {
        SafetyConfirmChoice::EnableSandbox => {
            state.try_update_instance(instance_id, |instance| {
                instance.sandbox.on = true;
                Ok(())
            })?;
        }
        SafetyConfirmChoice::EnableOfflineSandbox => {
            state.try_update_instance(instance_id, |instance| {
                instance.sandbox = crate::sandbox::Record {
                    on: true,
                    offline: true,
                };
                Ok(())
            })?;
        }
        SafetyConfirmChoice::Cancel | SafetyConfirmChoice::AllowAsIs => {}
    }
    Ok(())
}

/// Resolves a staged local-file safety prompt (`content_drop`, `instance_jar_mods_add`,
/// or `phone_pick_mod_file`).
#[tauri::command]
pub async fn mods_safety_confirm<R: Runtime>(
    app: AppHandle<R>,
    token: String,
    choice: SafetyConfirmChoice,
) -> LauncherResult<SafetyConfirmResult> {
    let mods_state = mods(&app);
    let Some(batch) = mods_state.safety.take(&token) else {
        if choice == SafetyConfirmChoice::Cancel {
            return Ok(SafetyConfirmResult::Cancelled);
        }
        return Err(LauncherError::invalid_input(
            "This request is no longer waiting for a choice.",
        ));
    };

    if choice == SafetyConfirmChoice::Cancel {
        drop(batch);
        return Ok(SafetyConfirmResult::Cancelled);
    }

    match batch {
        StagedBatch::ContentDrop {
            instance_id,
            instance_loader,
            files,
            partial_report,
        } => {
            let _claim = mods_state.content.claim(instance_id)?;
            let sha1s: Vec<String> = files.iter().map(|f| f.sha1.clone()).collect();
            let report = blocking(app.clone(), move |state: &AppState| {
                let root = state.require_data_root()?;
                state.require_instance(instance_id)?;
                state.activity().ensure_instance_idle(instance_id)?;
                apply_sandbox_choice(state, instance_id, choice)?;
                let game = root.game_dir(instance_id);
                let report = apply_staged_drop(&game, instance_loader, &files, partial_report)?;
                if !report.added.is_empty() {
                    state
                        .console()
                        .info("Dropped files: content was added after safety confirmation");
                }
                Ok(report)
            })
            .await?;
            mods_state.safety.allow_prelaunch(instance_id, sha1s);
            Ok(SafetyConfirmResult::ContentDrop { report })
        }
        StagedBatch::JarMod {
            instance_id,
            path,
            _guard,
            name,
            sha1,
        } => {
            let root = {
                let state = app.state::<AppState>();
                let root = state.require_data_root()?;
                state.require_instance(instance_id)?;
                state.activity().ensure_instance_idle(instance_id)?;
                root
            };
            let keep_root = root.clone();
            let kept = tauri::async_runtime::spawn_blocking(move || {
                let _keep_alive = _guard;
                crate::jar_mods::keep(&keep_root, instance_id, &path, &name)
            })
            .await
            .map_err(|_| LauncherError::internal("A file operation stopped unexpectedly."))??;

            let view = blocking(app.clone(), move |state: &AppState| {
                apply_sandbox_choice(state, instance_id, choice)?;
                match state.try_update_instance(instance_id, |instance| {
                    crate::jar_mods::add(&mut instance.jar_mods, kept)
                }) {
                    Ok(((), instance)) => {
                        state.console().info(format!(
                            "Jar mod added: {} of {}",
                            instance.jar_mods.len(),
                            crate::jar_mods::MAX_OWN
                        ));
                        Ok(crate::jar_mods::view(&instance))
                    }
                    Err(error) => {
                        if let Some(instance) = state.instance(instance_id) {
                            crate::jar_mods::sweep(&root, instance_id, &instance.jar_mods);
                        }
                        Err(error)
                    }
                }
            })
            .await?;
            mods_state.safety.allow_prelaunch(instance_id, [sha1]);
            Ok(SafetyConfirmResult::JarMod { view })
        }
        StagedBatch::PhonePickMod {
            instance_id,
            path,
            _guard,
            name,
            sha1,
            sniffed,
        } => {
            let file = crate::opened::OpenedFile::new(path, _guard, sniffed, sha1.clone());
            let final_name = blocking(app.clone(), move |state: &AppState| {
                let root = state.require_data_root()?;
                state.require_instance(instance_id)?;
                state.activity().ensure_instance_idle(instance_id)?;
                let game = root.game_dir(instance_id);
                let target = crate::opened::put_in_game(&game, "mods", &file.path, &name)?;
                state
                    .console()
                    .info("Opened file: a mod was put in an installation");
                Ok(target
                    .file_name()
                    .map(|n| n.to_string_lossy().into_owned())
                    .unwrap_or(name))
            })
            .await?;
            mods_state.safety.allow_prelaunch(instance_id, [sha1]);
            Ok(SafetyConfirmResult::PhoneMod { name: final_name })
        }
    }
}

/// Fast cached pre-launch check of an installation's `mods/` folder and legacy `jar_mods`.
/// Returns `None` when nothing requires the player's attention.
#[tauri::command]
pub async fn mods_safety_before_launch<R: Runtime>(
    app: AppHandle<R>,
    instance_id: InstanceId,
) -> LauncherResult<Option<SafetyPrompt>> {
    let mods_state = mods(&app);
    let harmful: Arc<HashSet<String>> = mods_state.harmful_best_effort().await;
    let mods_for_scan = Arc::clone(&mods_state);
    blocking(app, move |state: &AppState| {
        let root = state.require_data_root()?;
        let instance = state.require_instance(instance_id)?;
        Ok(inspect_installation_before_launch(
            &mods_for_scan.safety,
            &root,
            instance_id,
            &instance.jar_mods,
            &harmful,
        ))
    })
    .await
}

/// Applies the player's pre-launch decision for flagged files found in `mods/` or `jar_mods`.
#[tauri::command]
pub async fn mods_safety_resolve_prelaunch<R: Runtime>(
    app: AppHandle<R>,
    instance_id: InstanceId,
    action: PrelaunchSafetyAction,
    sha1s: Vec<String>,
) -> LauncherResult<()> {
    let mods_state = mods(&app);
    let sha1_set: HashSet<String> = sha1s.iter().cloned().collect();
    if sha1_set.is_empty() {
        return Ok(());
    }

    if action != PrelaunchSafetyAction::RemoveAndPlay {
        let harmful = mods_state.harmful_best_effort().await;
        let blocked: Vec<String> = sha1_set
            .iter()
            .filter(|sha| harmful.contains(*sha))
            .map(|sha| sha.chars().take(12).collect())
            .collect();
        if !blocked.is_empty() {
            return Err(LauncherError::templated(
                ErrorCode::PermissionDenied,
                "The catalog blocks these mods as harmful: {files}. Remove them from the installation.",
                crate::error::params([("files", blocked.join(", ").into())]),
            ));
        }
    }

    let mods_for_action = Arc::clone(&mods_state);
    blocking(app, move |state: &AppState| {
        let root = state.require_data_root()?;
        state.require_instance(instance_id)?;
        state.activity().ensure_instance_idle(instance_id)?;
        match action {
            PrelaunchSafetyAction::RemoveAndPlay => {
                let removed = remove_flagged_files(&root, instance_id, &sha1_set);
                let _ = state.try_update_instance(instance_id, |instance| {
                    let before = instance.jar_mods.len();
                    instance
                        .jar_mods
                        .retain(|own| !sha1_set.contains(own.sha1.as_str()));
                    if instance.jar_mods.len() != before {
                        crate::jar_mods::sweep(&root, instance_id, &instance.jar_mods);
                    }
                    Ok(())
                });
                if !removed.is_empty() {
                    state
                        .console()
                        .info("Pre-launch safety: removed flagged mod files before launch");
                }
            }
            PrelaunchSafetyAction::EnableOfflineSandbox => {
                apply_sandbox_choice(
                    state,
                    instance_id,
                    SafetyConfirmChoice::EnableOfflineSandbox,
                )?;
                mods_for_action
                    .safety
                    .allow_prelaunch(instance_id, sha1_set);
            }
            PrelaunchSafetyAction::AllowAsIs => {
                mods_for_action
                    .safety
                    .allow_prelaunch(instance_id, sha1_set);
            }
        }
        Ok(())
    })
    .await
}
