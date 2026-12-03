//! The sheet for a file another app opened in the launcher on a phone
//! ([`crate::opened`]): what it is, and the one step the player presses.

use serde::Serialize;
use tauri::{AppHandle, Manager, Runtime};

use super::{blocking, mods};
use crate::error::{ErrorCode, LauncherError, LauncherResult};
use crate::file_dialog::FileProblem;
use crate::mods::Catalog as _;
use crate::opened::{Kind, Loader, Opened, OpenedFile};
use crate::state::AppState;
use crate::storage::paths::InstanceId;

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
}

/// The file another app opened in the launcher, once, if one waits: told by its content.
/// None on a computer, and when nothing waits.
#[tauri::command]
pub async fn phone_opened_file<R: Runtime>(app: AppHandle<R>) -> Option<OpenedAnswer> {
    let taken = tauri::async_runtime::spawn_blocking(crate::file_dialog::take_opened)
        .await
        .ok()
        .flatten()?;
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
    let file = OpenedFile::new(path, copy, sniffed, sha1.clone());
    let name = file.name.clone();
    // The catalog by the file's hash: a modpack to open there, a mod it knows.
    let found = if matches!(sniffed.kind, Kind::Pack | Kind::Mod) {
        mods(&app)
            .client
            .lookup(std::slice::from_ref(&sha1))
            .await
            .ok()
            .and_then(|list| list.into_iter().find(|f| f.hash == sha1))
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
        in_catalog: found.is_some(),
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
    let waits = app.clone();
    let (added, file) = blocking(app, move |state: &AppState| {
        Ok((add(state, instance_id, &file), file))
    })
    .await?;
    if added.is_err() {
        // A running game or a full folder: the file waits for the next try.
        waits.state::<Opened>().put_back(file);
    }
    added
}

fn add(state: &AppState, id: InstanceId, file: &OpenedFile) -> LauncherResult<String> {
    let root = state.require_data_root()?;
    state.require_instance(id)?;
    state.activity().ensure_instance_idle(id)?;
    let game = root.game_dir(id);
    let folder = match file.sniffed.kind {
        Kind::World => return crate::worlds::saves::import_zip(&game, &file.path),
        Kind::Mod => "mods",
        Kind::ShaderPack => "shaderpacks",
        Kind::ResourcePack => "resourcepacks",
        _ => {
            return Err(LauncherError::invalid_input(
                "This file can’t be added to an installation.",
            ));
        }
    };
    let dir = game.join(folder);
    std::fs::create_dir_all(&dir)
        .map_err(|e| LauncherError::from_io(&e, "Creating the folder for the file"))?;
    let target = crate::opened::free_name(&dir, &file.name).ok_or_else(|| {
        LauncherError::invalid_input("This folder has too many files with that name.")
    })?;
    let part = target.with_extension("part");
    std::fs::copy(&file.path, &part)
        .and_then(|_| std::fs::rename(&part, &target))
        .map_err(|e| {
            let _ = std::fs::remove_file(&part);
            LauncherError::from_io(&e, "Adding the file to the installation")
        })?;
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
        return Err(LauncherError::invalid_input("This file isn’t a skin."));
    }
    let path = file.path.clone();
    let Ok(picked) = crate::skins::read_picked(path).await else {
        app.state::<Opened>().put_back(file);
        return Err(LauncherError::new(
            ErrorCode::StorageError,
            "Couldn’t read the file.",
        ));
    };
    drop(file);
    Ok(picked)
}

/// Picks a `.jar` mod file from the system file picker, checks it against the harmful
/// catalog, and copies it into the installation's `mods/` folder. Returns `Ok(None)` when
/// the picker is cancelled.
#[tauri::command]
pub async fn phone_pick_mod_file<R: Runtime>(
    app: AppHandle<R>,
    instance_id: InstanceId,
    title: Option<String>,
) -> LauncherResult<Option<String>> {
    {
        let state = app.state::<AppState>();
        state.require_instance(instance_id)?;
        state.activity().ensure_instance_idle(instance_id)?;
    }
    let title = super::window_title(title, "Choose a mod (.jar)");
    let filter = crate::file_dialog::Filter {
        name: "Minecraft Mod (.jar)",
        extensions: &["jar"],
    };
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
        let (sha1, _, _) = crate::mods::pack::hashes_of(&looked).ok()?;
        Some((sniffed, sha1))
    })
    .await
    .map_err(|_| LauncherError::internal("A file operation stopped unexpectedly."))?;
    let Some((sniffed, sha1)) = read else {
        return Err(LauncherError::new(
            ErrorCode::StorageError,
            "Couldn’t read the file.",
        ));
    };
    if sniffed.kind != Kind::Mod {
        return Err(LauncherError::invalid_input(
            "This file isn’t a Minecraft mod (.jar).",
        ));
    }
    let Ok(harmful) = mods(&app).harmful().await else {
        return Err(LauncherError::new(
            ErrorCode::ServiceUnavailable,
            "Couldn’t check the catalog to see if this mod is safe. Try again when you’re online.",
        ));
    };
    if harmful.contains(&sha1) {
        return Err(LauncherError::new(
            ErrorCode::PermissionDenied,
            "The catalog marks this mod as harmful, so it wasn’t added.",
        ));
    }
    let file = OpenedFile::new(path, copy, sniffed, sha1);
    blocking(app, move |state: &AppState| {
        add(state, instance_id, &file).map(Some)
    })
    .await
}
