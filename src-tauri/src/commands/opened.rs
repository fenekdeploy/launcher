//! The sheet for a file another app opened in the launcher on a phone
//! ([`crate::opened`]): what it is, and the one step the player presses.

use serde::{Deserialize, Serialize};
use tauri::{AppHandle, Manager, Runtime};

use super::{blocking, mods};
use crate::error::{ErrorCode, LauncherError, LauncherResult};
use crate::file_dialog::FileProblem;
use crate::mods::Catalog as _;
use crate::mods::safety::{
    SafetyFileReport, SafetyLevel, SafetyPrompt, StagedBatch, evaluate_file,
};
use crate::opened::{Kind, Loader, Opened, OpenedFile};
use crate::state::AppState;
use crate::storage::models::OperationKind;
use crate::storage::paths::InstanceId;

/// Result of picking a local `.jar` mod on Android: either added directly when safe,
/// or staged behind a unified `ModSafetyDialog` prompt when unverified, risky, or blocked.
#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct PhonePickResult {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub added: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub pending: Option<SafetyPrompt>,
}

/// A modpack the catalog knows by the file's hash.
#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct OpenedPack {
    pub project_id: String,
    pub title: Option<String>,
}

/// What the sheet shows.
#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct OpenedView {
    pub name: String,
    pub bytes: u64,
    pub kind: Kind,
    pub loader: Option<Loader>,
    /// The file's SHA-1: a press names the file it was shown.
    pub sha1: String,
    /// A modpack the catalog knows; none when it does not, or it could not be asked.
    pub pack: Option<OpenedPack>,
    /// A mod the catalog knows (else the sheet says «Not from the catalog»).
    pub in_catalog: bool,
    /// Unified safety report (blocklist + structural archive check) for mods and packs.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub safety: Option<SafetyFileReport>,
}

/// Why nothing is shown for an opened file.
#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase", tag = "problem")]
pub enum OpenedAnswer {
    /// A file to show.
    File(OpenedView),
    /// The phone has no room for its copy, or it is larger than the launcher takes.
    NoSpace,
    TooLarge,
    /// It could not be read, or the launcher does not open such a file.
    Unreadable,
    NotOpened,
    /// A world of Minecraft Bedrock: Java Edition can't open it.
    BedrockWorld,
}

/// The file the import dialog handed over or, on a phone, another app opened in the
/// launcher, once, if one waits: told by its content. None when nothing waits.
#[tauri::command]
pub async fn phone_opened_file<R: Runtime>(app: AppHandle<R>) -> Option<OpenedAnswer> {
    let handed = app.state::<Opened>().take_handed();
    let taken = match handed {
        Some(file) => Ok(file),
        None => tauri::async_runtime::spawn_blocking(crate::file_dialog::take_opened)
            .await
            .ok()
            .flatten()?,
    };
    let (path, copy) = match taken {
        Ok(found) => found,
        Err(FileProblem::NoSpace) => return Some(OpenedAnswer::NoSpace),
        Err(FileProblem::TooLarge) => return Some(OpenedAnswer::TooLarge),
        Err(_) => return Some(OpenedAnswer::Unreadable),
    };
    let looked = path.clone();
    let read = tauri::async_runtime::spawn_blocking(move || {
        let sniffed = crate::opened::sniff(&looked);
        let bytes = std::fs::metadata(&looked).map(|m| m.len()).ok()?;
        let (sha1, _, _) = crate::mods::pack::hashes_of(&looked).ok()?;
        Some((sniffed, bytes, sha1))
    })
    .await
    .ok()
    .flatten();
    let Some((sniffed, bytes, sha1)) = read else {
        return Some(OpenedAnswer::Unreadable);
    };
    if sniffed.kind == Kind::Unknown {
        // Its copy goes with the guard here.
        return Some(OpenedAnswer::NotOpened);
    }
    if sniffed.kind == Kind::BedrockWorld {
        return Some(OpenedAnswer::BedrockWorld);
    }
    let file = OpenedFile::new(path, copy, sniffed, sha1.clone());
    let name = file.name.clone();
    let mods_state = mods(&app);
    // The catalog by the file's hash: a modpack to open there, a mod it knows.
    let found = if matches!(sniffed.kind, Kind::Pack | Kind::Mod) {
        mods_state
            .client
            .lookup(std::slice::from_ref(&sha1))
            .await
            .ok()
            .and_then(|list| list.into_iter().find(|f| f.hash == sha1))
    } else {
        None
    };
    let in_catalog = found.as_ref().is_some_and(crate::mods::Found::vouched);
    let safety = if matches!(
        sniffed.kind,
        Kind::Mod | Kind::ResourcePack | Kind::ShaderPack
    ) {
        let harmful = mods_state
            .harmful_best_effort(&app.state::<AppState>())
            .await;
        let eval_path = file.path.clone();
        let eval_name = name.clone();
        let eval_sha1 = sha1.clone();
        let is_mod = sniffed.kind == Kind::Mod;
        tauri::async_runtime::spawn_blocking(move || {
            evaluate_file(
                &eval_path, &eval_name, bytes, &eval_sha1, is_mod, &harmful, in_catalog, false,
            )
        })
        .await
        .ok()
    } else {
        None
    };
    app.state::<Opened>().put(Some(file));
    Some(OpenedAnswer::File(OpenedView {
        name,
        bytes,
        kind: sniffed.kind,
        loader: sniffed.loader,
        sha1,
        pack: found
            .as_ref()
            .filter(|_| sniffed.kind == Kind::Pack)
            .map(|f| OpenedPack {
                project_id: f.project_id.clone(),
                title: f.title.clone(),
            }),
        in_catalog,
        safety,
    }))
}

/// The opened file is not wanted: its copy goes.
#[tauri::command]
pub fn phone_opened_drop<R: Runtime>(app: AppHandle<R>) {
    app.state::<Opened>().put(None);
}

fn nothing_waits() -> LauncherError {
    LauncherError::invalid_input("The file you opened isn’t there anymore. Open it again.")
}

/// Puts the opened world, mod or resource pack into an installation, the one the player
/// chose. A mod the catalog holds back as harmful is never put in. The name it got.
#[tauri::command]
pub async fn phone_opened_add<R: Runtime>(
    app: AppHandle<R>,
    sha1: String,
    instance_id: InstanceId,
) -> LauncherResult<String> {
    let file = app
        .state::<Opened>()
        .take_if(&sha1)
        .ok_or_else(nothing_waits)?;
    if file.sniffed.kind == Kind::Mod {
        let Ok(harmful) = mods(&app).harmful().await else {
            // Offline: the file waits for the next try.
            app.state::<Opened>().put_back(file);
            return Err(LauncherError::new(
                ErrorCode::ServiceUnavailable,
                "Couldn’t check the catalog to see if this mod is safe. Try again when you’re online.",
            ));
        };
        if harmful.contains(&file.sha1) {
            return Err(LauncherError::new(
                ErrorCode::PermissionDenied,
                "The catalog marks this mod as harmful, so it wasn’t added.",
            ));
        }
    }
    let added_sha1 = file.sha1.clone();
    let waits = app.clone();
    let (added, file) = blocking(app.clone(), move |state: &AppState| {
        Ok((add(state, instance_id, &file), file))
    })
    .await?;
    if added.is_err() {
        // A running game or a full folder: the file waits for the next try.
        waits.state::<Opened>().put_back(file);
    } else {
        mods(&app).safety.allow_prelaunch(instance_id, [added_sha1]);
    }
    added
}

pub(super) fn add(state: &AppState, id: InstanceId, file: &OpenedFile) -> LauncherResult<String> {
    let root = state.require_data_root()?;
    state.require_instance(id)?;
    let game = root.game_dir(id);
    // A new file in mods, resourcepacks or shaderpacks leaves a running game as it is; a
    // world waits for the game to close.
    let folder = match file.sniffed.kind {
        Kind::World => {
            let permit = state.activity().hold_instance(OperationKind::Backup, id)?;
            state.announce_runs();
            let added = crate::worlds::saves::import_zip(&game, &file.path);
            drop(permit);
            state.announce_runs();
            return added;
        }
        Kind::Mod => "mods",
        Kind::ShaderPack => "shaderpacks",
        Kind::ResourcePack => "resourcepacks",
        _ => {
            return Err(LauncherError::invalid_input(
                "This file can’t be added to an installation.",
            ));
        }
    };
    // Not into an installation that is being restored, copied or changed.
    let hold = state
        .activity()
        .hold_beside_game(OperationKind::Restore, id)?;
    let target = crate::opened::put_in_game(&game, folder, &file.path, &file.name);
    drop(hold);
    let target = target?;
    state.console().info(match file.sniffed.kind {
        Kind::Mod => "Opened file: a mod was put in an installation",
        Kind::ShaderPack => "Opened file: a shader pack was put in an installation",
        _ => "Opened file: a resource pack was put in an installation",
    });
    Ok(target
        .file_name()
        .map(|n| n.to_string_lossy().into_owned())
        .unwrap_or_default())
}

/// The opened skin's bytes for the wardrobe, which checks them as a picked file's.
#[tauri::command]
pub async fn phone_opened_skin<R: Runtime>(
    app: AppHandle<R>,
    sha1: String,
) -> LauncherResult<crate::skins::PickedFile> {
    let file = app
        .state::<Opened>()
        .take_if(&sha1)
        .ok_or_else(nothing_waits)?;
    if file.sniffed.kind != Kind::Skin {
        // Still waiting for what it is: a press of its own button adds it.
        app.state::<Opened>().put_back(file);
        return Err(LauncherError::invalid_input("This file isn’t a skin."));
    }
    let path = file.path.clone();
    match crate::skins::read_picked(path).await {
        Ok(picked) => Ok(picked),
        // It will not get smaller: nothing to try again.
        Err(crate::skins::SkinsProblem::TooLarge) => {
            Err(LauncherError::invalid_input("The file is too large."))
        }
        Err(_) => {
            app.state::<Opened>().put_back(file);
            Err(LauncherError::new(
                ErrorCode::StorageError,
                "Couldn’t read the file.",
            ))
        }
    }
}

/// The game folder a file picked on the phone goes into (`phone_pick_game_file`).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum PickFolder {
    Mods,
    Resourcepacks,
    Shaderpacks,
}

impl PickFolder {
    fn kind(self) -> Kind {
        match self {
            Self::Mods => Kind::Mod,
            Self::Resourcepacks => Kind::ResourcePack,
            Self::Shaderpacks => Kind::ShaderPack,
        }
    }
}

/// Picks a mod (`.jar`), resource pack or shader pack (`.zip`) from the system file
/// picker for `folder`. It must read as that kind, then goes through the unified safety
/// gate and is either copied at once (if known safe) or staged behind a
/// `ModSafetyDialog` prompt. A new file only, never over another, so
/// it may go in while the game runs (the game's link windows):
/// a pack shows in the game's list, a mod works from the next start.
/// `Ok(None)` when the picker is cancelled.
#[tauri::command]
pub async fn phone_pick_game_file<R: Runtime>(
    app: AppHandle<R>,
    instance_id: InstanceId,
    folder: PickFolder,
    title: Option<String>,
) -> LauncherResult<Option<PhonePickResult>> {
    app.state::<AppState>().require_instance(instance_id)?;
    let (fallback, filter) = match folder {
        PickFolder::Mods => (
            "Choose a mod (.jar)",
            crate::file_dialog::Filter {
                name: "Minecraft Mod (.jar)",
                extensions: &["jar"],
            },
        ),
        PickFolder::Resourcepacks => (
            "Choose a resource pack (.zip)",
            crate::file_dialog::Filter {
                name: "Resource pack (.zip)",
                extensions: &["zip"],
            },
        ),
        PickFolder::Shaderpacks => (
            "Choose a shader pack (.zip)",
            crate::file_dialog::Filter {
                name: "Shader pack (.zip)",
                extensions: &["zip"],
            },
        ),
    };
    let title = super::window_title(title, fallback);
    let picked = crate::file_dialog::pick_file(&app, title, filter, super::IMPORT_ZIP_MAX)
        .await
        .map_err(FileProblem::launcher_error)?;
    let Some(picked) = picked else {
        return Ok(None);
    };
    let (path, copy) = picked.into_parts();
    let looked = path.clone();
    let read = tauri::async_runtime::spawn_blocking(move || {
        let sniffed = crate::opened::sniff(&looked);
        let bytes = std::fs::metadata(&looked).map(|m| m.len()).ok()?;
        let (sha1, _, _) = crate::mods::pack::hashes_of(&looked).ok()?;
        Some((sniffed, bytes, sha1))
    })
    .await
    .map_err(|_| LauncherError::internal("A file operation stopped unexpectedly."))?;
    let Some((sniffed, bytes, sha1)) = read else {
        return Err(LauncherError::new(
            ErrorCode::StorageError,
            "Couldn’t read the file.",
        ));
    };
    if sniffed.kind != folder.kind() {
        // The picker's title names the kind; packs share the opened file's refusal.
        return Err(if folder == PickFolder::Mods {
            LauncherError::invalid_input("This file isn’t a Minecraft mod (.jar).")
        } else {
            LauncherError::invalid_input("This file can’t be added to an installation.")
        });
    }
    let mods_state = mods(&app);
    let Ok(harmful) = mods_state.harmful().await else {
        return Err(LauncherError::new(
            ErrorCode::ServiceUnavailable,
            "Couldn’t check the catalog to see if this mod is safe. Try again when you’re online.",
        ));
    };
    let in_catalog = mods_state
        .client
        .lookup(std::slice::from_ref(&sha1))
        .await
        .ok()
        .is_some_and(|list| list.iter().any(|f| f.hash == sha1 && f.vouched()));
    let name = path
        .file_name()
        .map(|n| crate::file_dialog::clean_name(&n.to_string_lossy()))
        .filter(|n| !n.is_empty())
        .unwrap_or_else(|| {
            if folder == PickFolder::Mods {
                "mod.jar"
            } else {
                "pack.zip"
            }
            .to_owned()
        });

    let eval_path = path.clone();
    let eval_name = name.clone();
    let eval_sha1 = sha1.clone();
    let verdict = tauri::async_runtime::spawn_blocking(move || {
        evaluate_file(
            &eval_path,
            &eval_name,
            bytes,
            &eval_sha1,
            folder == PickFolder::Mods,
            &harmful,
            in_catalog,
            false,
        )
    })
    .await
    .map_err(|_| LauncherError::internal("A file operation stopped unexpectedly."))?;

    match verdict.level {
        SafetyLevel::Safe => {
            let file = OpenedFile::new(path, copy, sniffed, sha1);
            let added =
                blocking(app, move |state: &AppState| add(state, instance_id, &file)).await?;
            Ok(Some(PhonePickResult {
                added: Some(added),
                pending: None,
            }))
        }
        SafetyLevel::Blocked => Ok(Some(PhonePickResult {
            added: None,
            pending: Some(SafetyPrompt::new(String::new(), instance_id, vec![verdict])),
        })),
        SafetyLevel::Unverified | SafetyLevel::StructuralRisk => {
            let token = mods_state.safety.stage(StagedBatch::PhonePick {
                instance_id,
                path,
                _guard: copy,
                sha1,
                sniffed,
            });
            Ok(Some(PhonePickResult {
                added: None,
                pending: Some(SafetyPrompt::new(token, instance_id, vec![verdict])),
            }))
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::file_dialog::PickedGuard;

    #[test]
    fn an_opened_mod_waits_for_other_work_on_its_installation_but_not_for_the_game() {
        let dir = tempfile::tempdir().unwrap();
        let root = crate::storage::paths::DataRoot::new(dir.path().join("data")).unwrap();
        let state = AppState::initialize(
            Ok(root.clone()),
            "0.1.0",
            crate::validation::MemoryPolicy::from_physical_bytes(16 * 1024 * 1024 * 1024),
            Box::new(crate::state::NoopSink),
        );
        let make = |name: &str| {
            state
                .create_instance(crate::state::dto::MutationRequest {
                    request_id: uuid::Uuid::new_v4().to_string(),
                    payload: crate::state::dto::CreateInstancePayload {
                        liteloader: false,
                        display_name: name.into(),
                        version_id: "1.21.1".into(),
                        loader: None,
                    },
                })
                .unwrap()
                .id
        };
        let id = make("Test");
        let path = dir.path().join("sodium.jar");
        std::fs::write(&path, b"jar").unwrap();
        let sniffed = crate::opened::Sniffed {
            kind: Kind::Mod,
            loader: None,
        };
        let file = OpenedFile::new(path, PickedGuard::none(), sniffed, "0".repeat(40));
        let mods = root.game_dir(id).join("mods");

        let copy = state.activity().hold_instance(OperationKind::Duplicate, id);
        let refused = add(&state, id, &file).unwrap_err();
        assert_eq!(refused.code, ErrorCode::InstanceBusy);
        assert!(!mods.join("sodium.jar").exists());
        drop(copy);

        let game = state
            .activity()
            .try_acquire(OperationKind::Launch, Some(id), "op")
            .unwrap();
        assert_eq!(add(&state, id, &file).unwrap(), "sodium.jar");
        assert!(mods.join("sodium.jar").exists());
        drop(game);
        assert!(!state.activity().is_busy());
    }
}
