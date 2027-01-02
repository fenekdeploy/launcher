//! Commands of the Studio mods' filming worlds (`crate::filming`).

use serde::{Deserialize, Serialize};
use tauri::{AppHandle, Manager, Runtime, State};

use super::{
    ModsPackQueued, MoodWork, MutationRequest, blocking, enqueue_with_setup, mods,
    mood_work_with_phase, preferred_loader, run_blocking,
};
use crate::error::{LauncherError, LauncherResult};
use crate::filming::{FilmedView, of, picture, refresh};
use crate::install::service::{PrepareContext, PreparedInstance};
use crate::mods::{Catalog, content};
use crate::state::AppState;
use crate::state::dto::CreateInstancePayload;

/// A mod's filming worlds, by its slug in the catalog.
#[tauri::command]
pub async fn filming_worlds<R: Runtime>(
    app: AppHandle<R>,
    slug: String,
) -> LauncherResult<FilmedView> {
    let state = app.state::<AppState>();
    if let Some(root) = state.data_root().filter(|_| !state.offline()) {
        refresh(&root, state.app_version()).await?;
    }
    Ok(of(&slug)?.into())
}

/// The picture of one of its places, as a `data:` address.
#[tauri::command]
pub async fn filming_picture<R: Runtime>(
    app: AppHandle<R>,
    slug: String,
    place: String,
) -> LauncherResult<String> {
    let found = of(&slug)?;
    let version = app.state::<AppState>().app_version().to_owned();
    picture(found.place(&place)?, &version).await
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct FilmingCreatePayload {
    pub slug: String,
    pub place: String,
    /// The installation's name and the world's, in the launcher's language.
    pub display_name: String,
    pub world_name: String,
}

/// Makes an installation with the mod and queues its install with the world in it.
#[tauri::command]
pub async fn filming_create<R: Runtime>(
    app: AppHandle<R>,
    installer: State<'_, super::Installer>,
    request: MutationRequest<FilmingCreatePayload>,
) -> LauncherResult<ModsPackQueued> {
    crate::state::ledger::validate_request_id(&request.request_id)?;
    let payload = request.payload;
    let film = of(&payload.slug)?;
    film.place(&payload.place)?;
    let world_name = crate::worlds::saves::valid_new_name(&payload.world_name)?;
    crate::mods::online(&app.state::<AppState>())?;
    let versions = app
        .state::<super::Sources>()
        .get()?
        .loader_versions(film.loader, &film.game)
        .await?;
    let loader = preferred_loader(film.loader, &versions)?;
    let create = MutationRequest {
        request_id: request.request_id,
        payload: CreateInstancePayload {
            liteloader: false,
            display_name: payload.display_name,
            version_id: film.game,
            loader: Some(loader),
        },
    };
    let instance = blocking(app.clone(), move |state| {
        state.create_instance_with(create, 2)
    })
    .await?;
    let root = app.state::<AppState>().require_data_root()?;
    let operation = enqueue_with_setup(
        installer.get()?,
        &root,
        &uuid::Uuid::new_v4().to_string(),
        instance.id,
        &crate::mods::pending::PendingSetup::Filming {
            slug: payload.slug,
            place: payload.place,
            world_name,
        },
    )?;
    Ok(ModsPackQueued {
        instance,
        operation,
    })
}

/// Puts the mod, what it needs and the world into the installation made for them.
pub(super) async fn set_up<R: Runtime>(
    app: &AppHandle<R>,
    ctx: &PrepareContext<'_>,
    instance: &crate::storage::models::InstanceFile,
    cancel: &crate::download::CancelToken,
    (slug, place, world_name): (&str, &str, &str),
) -> LauncherResult<PreparedInstance> {
    let (root, id) = (ctx.root, ctx.instance_id);
    crate::mods::online(&app.state::<AppState>())?;
    let known = || {
        let film = of(slug)?;
        let place = film.place(place)?.clone();
        Ok::<_, LauncherError>((film, place))
    };
    let (film, place) = match known() {
        Ok(found) => found,
        // A restart without the kept list: it is asked for again, as the window does.
        Err(_) => {
            refresh(ctx.root, app.state::<AppState>().app_version()).await?;
            known()?
        }
    };
    let target = content::Target::of(instance);
    if target.game != film.game || target.loader != Some(film.loader) {
        return Err(LauncherError::invalid_input(
            "This filming world needs a different Minecraft version or mod loader than this installation has.",
        ));
    }
    let mods = mods(app);
    let project = mods.client.project(slug).await?;
    let fitting = content::fitting(&mods.client, &project.id, "mod", &target).await?;
    let version = content::best(&fitting).ok_or_else(|| {
        LauncherError::invalid_input("The mod has no version for this Minecraft version yet.")
    })?;
    let pick = crate::mods::mood::MoodPick {
        project_id: project.id.clone(),
        version_id: version.id.clone(),
        title: project.title.clone(),
    };
    let report = mood_work_with_phase(
        app,
        &mods,
        root,
        id,
        &target,
        MoodWork::Put(std::slice::from_ref(&pick)),
        cancel,
        Some(ctx.phase),
    )
    .await?;
    if report.skipped.iter().any(|s| s.reason != "there") {
        return Err(LauncherError::invalid_input(
            "The mod couldn’t be added to this installation.",
        ));
    }
    let name = world_name.to_owned();
    let archive = mods.content.filming_world(root, id, &place, cancel).await?;
    let game = root.game_dir(id);
    let token = cancel.clone();
    run_blocking(move || {
        let saves = game.join("saves");
        let put = crate::mods::world::unpack(
            &archive,
            &saves,
            &crate::mods::world::world_name(&name),
            &token,
        );
        let _ = std::fs::remove_file(&archive);
        let world = saves.join(put?);
        // A world without its name does not stay: the next try unpacks it anew.
        crate::worlds::saves::rename(&world, &name).inspect_err(|_| {
            let _ = std::fs::remove_dir_all(&world);
        })
    })
    .await??;
    Ok(PreparedInstance {
        skip_game_install: false,
        downloads: crate::download::DownloadReport {
            downloaded_files: u64::from(report.added) + 1,
            ..crate::download::DownloadReport::default()
        },
        pack: None,
        launch_after: false,
    })
}
