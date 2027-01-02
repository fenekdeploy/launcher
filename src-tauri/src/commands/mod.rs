//! IPC command handlers. Handlers validate input and delegate; they hold no business
//! logic. Every command must also be listed in build.rs and granted in capabilities/.
//!
//! A plain `#[tauri::command]` runs on the main thread, which also draws the
//! window. Commands that read or write files, wait for the shared state or start
//! programs are `#[tauri::command(async)]` and run on a worker thread instead, so
//! a file held by antivirus software or a slow disk never freezes the window.

use serde::{Deserialize, Serialize};
use tauri::{AppHandle, Manager, Runtime, State};

use std::sync::Arc;

use crate::auth::client_id::{self, ClientIdStatus};
use crate::auth::service::AuthService;
use crate::catalog::source::{CatalogView, MetadataService, PlanSummary};
use crate::error::{ErrorCode, LauncherError, LauncherResult};
use crate::external::{self, ExternalLink};
use crate::lifecycle::{LifecycleController, RunHandles};
use crate::net::PublicClient;
use crate::state::AppState;
use crate::state::dto::{
    AddNoTokenProfilePayload, AppSnapshot, CheckJavaPayload, ConsolePage, CreateInstancePayload,
    DeleteInstancePayload, InstanceSummary, JavaChoice, MakeSharedPayload, MakeSharedResult,
    MutationRequest, NoTokenProfileView, ProfileIdPayload, RenameInstancePayload,
    SetDefaultProfilePayload, SetInstanceIconPayload, SetInstanceJavaPayload,
    SetInstanceLoaderPayload, SetInstanceNotesPayload, SetInstanceProfilePayload, SettingsPatch,
    SettingsView, UpdateInstanceSettingsPayload,
};
use crate::worlds::safety::export_file_name;

pub mod account_sync;
pub mod achievements;
pub mod content_drop;
pub mod content_queue;
pub mod favs;
pub mod filming;
pub mod keys;
#[cfg(debug_assertions)]
pub mod lab_play;
pub mod mc_friends;
pub mod mc_skin;
pub mod nick;
pub mod opened;
pub mod rtx;
pub mod safety;
pub mod saves;
pub mod space;
pub mod touch;
pub mod transfer;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum BuildProfile {
    Debug,
    Release,
}

impl BuildProfile {
    pub const fn current() -> Self {
        if cfg!(debug_assertions) {
            Self::Debug
        } else {
            Self::Release
        }
    }
}

/// Non-secret build and platform facts. Mirrors `AppInfo` in src/lib/contracts.ts.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct AppInfo {
    pub product_name: String,
    pub app_version: String,
    pub tauri_version: String,
    pub os: String,
    pub arch: String,
    pub build_profile: BuildProfile,
    pub microsoft_client_id: ClientIdStatus,
    /// Name of the debug-build test profile that authorizes launches, if active.
    /// Always `None` in release builds.
    pub test_profile: Option<String>,
}

impl AppInfo {
    pub fn collect(package: &tauri::PackageInfo) -> Self {
        Self {
            product_name: package.name.clone(),
            app_version: package.version.to_string(),
            tauri_version: tauri::VERSION.to_owned(),
            os: std::env::consts::OS.to_owned(),
            arch: std::env::consts::ARCH.to_owned(),
            build_profile: BuildProfile::current(),
            microsoft_client_id: client_id::build_time_status(),
            test_profile: active_test_profile(),
        }
    }
}

#[cfg(debug_assertions)]
fn active_test_profile() -> Option<String> {
    crate::launch::notoken::NoTokenProfile::from_env().map(|p| p.name().to_owned())
}

#[cfg(not(debug_assertions))]
fn active_test_profile() -> Option<String> {
    None
}

#[tauri::command]
pub fn get_app_info<R: tauri::Runtime>(app: tauri::AppHandle<R>) -> AppInfo {
    AppInfo::collect(app.package_info())
}

/// The licences of the game's libraries a phone build carries; none on a computer.
#[tauri::command(async)]
pub fn game_licenses() -> Option<crate::game_licenses::GameLicenses> {
    crate::game_licenses::load()
}

#[tauri::command(async)]
pub fn get_app_snapshot(state: State<'_, AppState>) -> AppSnapshot {
    state.snapshot()
}

#[tauri::command(async)]
pub fn create_instance(
    state: State<'_, AppState>,
    request: MutationRequest<CreateInstancePayload>,
) -> LauncherResult<InstanceSummary> {
    state.create_instance(request)
}

#[tauri::command(async)]
pub fn update_instance_settings(
    state: State<'_, AppState>,
    request: MutationRequest<UpdateInstanceSettingsPayload>,
) -> LauncherResult<InstanceSummary> {
    let id = request.payload.instance_id;
    let was_own = state.instance(id).is_some_and(|i| i.own_game_settings);
    let summary = state.update_instance_settings(request)?;
    // Its own game settings back when it leaves the shared ones.
    if !was_own
        && summary.own_game_settings
        && let Some(root) = state.data_root()
    {
        let _ = crate::game_settings::restore_own(&root, id);
        let _ = crate::game_settings::gamepad::restore_own(&root, id);
    }
    Ok(summary)
}

/// "Make shared": installations with their own value of a setting take
/// the shared one.
#[tauri::command(async)]
pub fn make_instances_shared(
    state: State<'_, AppState>,
    request: MutationRequest<MakeSharedPayload>,
) -> LauncherResult<MakeSharedResult> {
    state.make_instances_shared(request)
}

/// An installation a single-player world can be copied into.
#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct WorldTarget {
    pub instance_id: crate::storage::paths::InstanceId,
    /// The world was last played in a newer game than this installation's.
    pub newer: bool,
}

/// Whether a world of data version `world` (none: older than 1.9) is newer than a
/// game of data version `game` (none: not known, the copy keeps the original safe).
fn world_is_newer(world: Option<i32>, game: Option<u32>) -> bool {
    matches!((world, game), (Some(w), Some(g)) if i64::from(w) > i64::from(g))
}

fn world_version(
    root: &crate::storage::paths::DataRoot,
    id: crate::storage::paths::InstanceId,
    save: &str,
) -> LauncherResult<Option<i32>> {
    if !crate::backup::store::valid_world_name(save) || save.len() > 255 {
        return Err(LauncherError::invalid_input("This world name is invalid."));
    }
    crate::worlds::map::data_version(&root.game_dir(id).join("saves").join(save))
        .ok_or_else(|| LauncherError::invalid_input("This folder isn’t a Minecraft world."))
}

/// The advancements of the single-player world `world` of an installation for
/// the player who plays it there; none before 1.12 or while the
/// installation is not installed.
#[tauri::command]
pub async fn world_advancements(
    state: State<'_, AppState>,
    launcher: State<'_, Launcher>,
    instance_id: crate::storage::paths::InstanceId,
    world: String,
    language: String,
) -> LauncherResult<Option<crate::advancements::WorldAdvancements>> {
    if !crate::advancements::valid_language(&language) {
        return Err(LauncherError::invalid_input(
            "This language does not exist.",
        ));
    }
    let root = state.require_data_root()?;
    if state.instance(instance_id).is_none() {
        return Err(LauncherError::instance_not_found());
    }
    let player = advancements_player(&launcher, instance_id)?;
    let known = known_players(&state);
    tauri::async_runtime::spawn_blocking(move || {
        let save = crate::worlds::saves::world_dir(&root.game_dir(instance_id), &world)?;
        let Some(inputs) = crate::advancements::inputs_for(&root, instance_id, &save, &language)
        else {
            return Ok(None);
        };
        let file = player.and_then(|uuid| crate::advancements::player_file(&save, &uuid));
        let mut found = crate::advancements::world(&inputs, file.as_deref());
        if let (Some(found), Some(player)) = (found.as_mut(), player) {
            found.other = crate::advancements::nick::other_player(&save, &player, &known)
                .map(|(_, name)| name.clone());
            found.player_name = known
                .iter()
                .find(|(uuid, _)| *uuid == player)
                .map(|(_, name)| name.clone());
        }
        Ok(found)
    })
    .await
    .map_err(|_| LauncherError::internal("Couldn’t finish reading the advancements."))?
    .inspect(|found| {
        if found.is_some() {
            crate::stats::event(&state, crate::stats::Area::Advancements, "shown");
        }
    })
}

/// The FTB Quests of the single-player world `world` of an installation for
/// the team of the player who plays it there; none when the
/// installation has no quest book or is not installed.
#[tauri::command]
pub async fn world_quests(
    state: State<'_, AppState>,
    launcher: State<'_, Launcher>,
    instance_id: crate::storage::paths::InstanceId,
    world: String,
    language: String,
    chosen: Option<String>,
) -> LauncherResult<Option<crate::quests::WorldQuests>> {
    if !crate::advancements::valid_language(&language) {
        return Err(LauncherError::invalid_input(
            "This language does not exist.",
        ));
    }
    if let Some(chosen) = &chosen {
        crate::worlds::identity::Nick::parse(chosen)?;
    }
    let root = state.require_data_root()?;
    if state.instance(instance_id).is_none() {
        return Err(LauncherError::instance_not_found());
    }
    let player = advancements_player(&launcher, instance_id)?;
    let known = known_players(&state);
    tauri::async_runtime::spawn_blocking(move || {
        let game_dir = root.game_dir(instance_id);
        let save = crate::worlds::saves::world_dir(&game_dir, &world)?;
        let Some(inputs) = crate::advancements::inputs_for(&root, instance_id, &save, &language)
        else {
            return Ok(None);
        };
        // A world played with friends: whose progress is chosen, the
        // player's own at first.
        let players = crate::quests::save_players(&game_dir, &save, &known);
        if players.len() > 1 {
            let own = player.and_then(|p| {
                players
                    .iter()
                    .find(|(_, uuids)| uuids.contains(&p))
                    .map(|(name, _)| name.clone())
            });
            let chosen = chosen.or(own).unwrap_or_else(|| players[0].0.clone());
            return Ok(
                crate::quests::shared(&game_dir, &inputs, &save, &players, &chosen).map(|found| {
                    crate::quests::WorldQuests {
                        players: found.players,
                        ..found.quests
                    }
                }),
            );
        }
        Ok(crate::quests::world(
            &game_dir,
            &inputs,
            &save,
            player.as_ref(),
        ))
    })
    .await
    .map_err(|_| LauncherError::internal("Couldn’t finish reading the quests."))?
}

/// The FTB Quests of a room's world kept on this computer, for each of the
/// members named by `nicks` and the whole book for `chosen`; none
/// when this computer does not keep the world or it has no quest book.
#[tauri::command]
pub async fn worlds_room_quests(
    state: State<'_, AppState>,
    of: crate::worlds::quests::QuestsOf,
    nicks: Vec<String>,
    chosen: String,
    language: String,
) -> LauncherResult<Option<crate::quests::SharedQuests>> {
    if !crate::advancements::valid_language(&language) {
        return Err(LauncherError::invalid_input(
            "This language does not exist.",
        ));
    }
    if nicks.len() > crate::quests::MAX_PLAYERS {
        return Err(LauncherError::invalid_input("Too many players."));
    }
    crate::worlds::identity::Nick::parse(&chosen)?;
    let root = state.require_data_root()?;
    let known = known_players(&state);
    let place = crate::worlds::quests::place(&root, &state, &of)?;
    let Some(place) = place else {
        return Ok(None);
    };
    tauri::async_runtime::spawn_blocking(move || {
        let players = crate::worlds::quests::players(&nicks, &known);
        crate::worlds::quests::read(&root, &place, &players, &chosen, &language)
    })
    .await
    .map_err(|_| LauncherError::internal("Couldn’t finish reading the quests."))
}

/// A room's FTB Quests as its host last sent them, for a member whose
/// computer does not keep the world: `members` are the room's active members
/// by nick, `chosen` the one whose progress the book shows.
#[tauri::command]
pub async fn worlds_room_quests_kept<R: Runtime>(
    app: AppHandle<R>,
    room: String,
    members: Vec<String>,
    chosen: String,
    minecraft: String,
    language: String,
) -> LauncherResult<Option<crate::quests::SharedQuests>> {
    if !crate::advancements::valid_language(&language) {
        return Err(LauncherError::invalid_input(
            "This language does not exist.",
        ));
    }
    if members.len() > crate::quests::MAX_PLAYERS {
        return Err(LauncherError::invalid_input("Too many players."));
    }
    for nick in members.iter().chain(std::iter::once(&chosen)) {
        crate::worlds::identity::Nick::parse(nick)?;
    }
    if minecraft.is_empty()
        || minecraft.len() > 64
        || !minecraft
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || b"._-+ ".contains(&b))
    {
        return Err(LauncherError::invalid_input("This is not a game version."));
    }
    let state = app.state::<AppState>();
    let root = state.require_data_root()?;
    let instance = state
        .instance_ids()
        .into_iter()
        .filter_map(|id| state.instance(id))
        .find(|i| i.world_room.as_deref() == Some(room.as_str()))
        .map(|i| i.id);
    let looks = crate::worlds::quests::Looks {
        root,
        instance,
        minecraft,
        language,
    };
    let worlds = worlds(&app);
    let kept = crate::worlds::quests::kept(&worlds.client, &room, &members, &chosen, looks).await?;
    if kept.is_some() {
        crate::stats::room_quests(crate::stats::RoomQuestsStep::Shown);
    }
    Ok(kept)
}

/// The UUID an installation's player has in its worlds: the Microsoft
/// profile's, or the offline one of the nick.
fn advancements_player(
    launcher: &Launcher,
    instance_id: crate::storage::paths::InstanceId,
) -> LauncherResult<Option<uuid::Uuid>> {
    Ok(match launcher.get()?.mode_for(instance_id) {
        crate::launch::service::LaunchMode::Account(id) => uuid::Uuid::parse_str(&id).ok(),
        crate::launch::service::LaunchMode::NoToken(profile) => {
            uuid::Uuid::parse_str(&profile.uuid()).ok()
        }
        crate::launch::service::LaunchMode::World(_) => None,
    })
}

fn known_players(state: &AppState) -> Vec<(uuid::Uuid, String)> {
    crate::worlds::quests::known_players(state)
}

#[derive(Debug, serde::Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct AdvancementsMovePayload {
    pub instance_id: crate::storage::paths::InstanceId,
    pub world: String,
    /// The nick the page offered (`WorldAdvancements::other`).
    pub from: String,
}

/// Moves the advancements and statistics a world holds under another nick
/// of this launcher to the installation's player, after a backup of
/// the world; refused while the installation runs, when the offer no longer
/// stands or when the player has files of their own there.
#[tauri::command]
pub async fn world_advancements_move(
    state: State<'_, AppState>,
    launcher: State<'_, Launcher>,
    request: MutationRequest<AdvancementsMovePayload>,
) -> LauncherResult<()> {
    crate::state::ledger::validate_request_id(&request.request_id)?;
    let AdvancementsMovePayload {
        instance_id,
        world,
        from,
    } = request.payload;
    let root = state.require_data_root()?;
    let instance = state.require_instance(instance_id)?;
    let player = advancements_player(&launcher, instance_id)?
        .ok_or_else(|| LauncherError::invalid_input("There’s nothing to move in this world."))?;
    let known = known_players(&state);
    let permit = state
        .activity()
        .hold_instance(crate::storage::models::OperationKind::Backup, instance_id)?;
    state.announce_runs();
    let moved = tauri::async_runtime::spawn_blocking(move || {
        let save = crate::worlds::saves::world_dir(&root.game_dir(instance_id), &world)?;
        // Only what the page was offered, as it stands now.
        let other = crate::advancements::nick::other_player(&save, &player, &known)
            .filter(|(_, name)| *name == from)
            .map(|(uuid, _)| *uuid)
            .ok_or_else(|| {
                LauncherError::invalid_input("There’s nothing to move in this world.")
            })?;
        crate::backup::snapshot(
            &root,
            &instance,
            crate::backup::store::Scope::World { name: world },
            crate::backup::store::Reason::BeforeNickMove,
        )?;
        crate::advancements::nick::move_player(&save, &other, &player)
    })
    .await
    .map_err(|_| LauncherError::internal("Moving the advancements was interrupted."));
    drop(permit);
    state.announce_runs();
    moved??;
    crate::stats::event(&state, crate::stats::Area::Advancements, "moved");
    Ok(())
}

/// The other installations a world of `instance_id` can be played in, each with
/// whether the world is from a newer game than it.
#[tauri::command]
pub async fn world_targets(
    state: State<'_, AppState>,
    instance_id: crate::storage::paths::InstanceId,
    save: String,
) -> LauncherResult<Vec<WorldTarget>> {
    let root = state.require_data_root()?;
    let instances = state.snapshot().instances;
    tauri::async_runtime::spawn_blocking(move || {
        let world = world_version(&root, instance_id, &save)?;
        Ok(instances
            .into_iter()
            .filter(|i| i.id != instance_id)
            .map(|i| WorldTarget {
                instance_id: i.id,
                newer: world_is_newer(
                    world,
                    crate::game_settings::data_version::of(&root, i.id, &i.version_id),
                ),
            })
            .collect())
    })
    .await
    .map_err(|_| LauncherError::internal("Couldn’t finish reading the world."))?
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct WorldCopyPayload {
    pub instance_id: crate::storage::paths::InstanceId,
    pub save: String,
    pub to: crate::storage::paths::InstanceId,
}

/// Copies a single-player world into another installation; the copy's
/// folder name. The original stays as it is; a world from a newer game is refused.
#[tauri::command]
pub async fn world_copy(
    state: State<'_, AppState>,
    request: MutationRequest<WorldCopyPayload>,
) -> LauncherResult<String> {
    crate::state::ledger::validate_request_id(&request.request_id)?;
    let WorldCopyPayload {
        instance_id,
        save,
        to,
    } = request.payload;
    let root = state.require_data_root()?;
    if state.instance(instance_id).is_none() {
        return Err(LauncherError::instance_not_found());
    }
    let target = state.require_instance(to)?;
    if to == instance_id {
        return Err(LauncherError::invalid_input("This world name is invalid."));
    }
    // Another installation's game may go on, but not the one this world is in, nor may
    // anything change the world while it is read.
    let from = state
        .activity()
        .hold_instance(crate::storage::models::OperationKind::Backup, instance_id)?;
    let permit = state
        .activity()
        .hold_instance(crate::storage::models::OperationKind::Backup, to)?;
    state.announce_runs();
    let copied = tauri::async_runtime::spawn_blocking(move || {
        let world = world_version(&root, instance_id, &save)?;
        let game = crate::game_settings::data_version::of(&root, to, &target.version_id);
        if world_is_newer(world, game) {
            return Err(LauncherError::invalid_input(
                "This world is from a newer version of the game than that installation uses.",
            ));
        }
        crate::worlds::safety::copy_save(&root, instance_id, &save, to)
    })
    .await
    .map_err(|_| LauncherError::internal("Copying the world was interrupted."));
    drop((from, permit));
    state.announce_runs();
    copied?
}

/// "Stop the broken thing" (variant C): the installation's guard on or off, or what
/// it stopped put away.
#[tauri::command(async)]
pub fn set_instance_guard(
    state: State<'_, AppState>,
    request: MutationRequest<crate::state::dto::SetInstanceGuardPayload>,
) -> LauncherResult<InstanceSummary> {
    state.set_instance_guard(request)
}

/// Saves an installation's notes.
#[tauri::command(async)]
pub fn set_instance_notes(
    state: State<'_, AppState>,
    request: MutationRequest<SetInstanceNotesPayload>,
) -> LauncherResult<InstanceSummary> {
    state.set_instance_notes(request)
}

/// Sets the picture an installation shows.
#[tauri::command(async)]
pub fn set_instance_icon(
    state: State<'_, AppState>,
    request: MutationRequest<SetInstanceIconPayload>,
) -> LauncherResult<InstanceSummary> {
    state.set_instance_icon(request)
}

/// Keeps the installation's picture as the interface draws it, for a phone's game
/// screen while the game starts (`crate::icons::save_cover`).
#[tauri::command(async)]
pub fn phone_game_cover(
    state: State<'_, AppState>,
    instance_id: crate::storage::paths::InstanceId,
    png: String,
) -> LauncherResult<()> {
    state.require_instance(instance_id)?;
    let root = state
        .data_root()
        .ok_or_else(|| LauncherError::internal("The launcher’s data folder isn’t ready yet."))?;
    crate::icons::save_cover(&root, instance_id, &png)
}

/// Puts an installation in a group and gives it labels.
#[tauri::command(async)]
pub fn set_instance_shelf(
    state: State<'_, AppState>,
    request: MutationRequest<crate::state::dto::SetInstanceShelfPayload>,
) -> LauncherResult<InstanceSummary> {
    state.set_instance_shelf(request)
}

/// Replaces the player's labels.
#[tauri::command(async)]
pub fn set_instance_labels(
    state: State<'_, AppState>,
    request: MutationRequest<crate::state::dto::SetInstanceLabelsPayload>,
) -> LauncherResult<crate::state::dto::SettingsView> {
    state.set_instance_labels(request)
}

/// Folds or opens a group in the list of installations.
#[tauri::command(async)]
pub fn set_group_collapsed(
    state: State<'_, AppState>,
    request: MutationRequest<crate::state::dto::SetGroupCollapsedPayload>,
) -> LauncherResult<crate::state::dto::SettingsView> {
    state.set_group_collapsed(request)
}

/// Modpacks' catalog icons and installations' own pictures.
#[tauri::command(async)]
pub fn instance_icon_extras(
    state: State<'_, AppState>,
) -> Vec<crate::state::dto::InstanceIconExtras> {
    state.instance_icon_extras()
}

/// The game's shared server list for "Favourites". Nothing of it is logged.
#[tauri::command(async)]
pub async fn game_servers(
    state: State<'_, AppState>,
) -> LauncherResult<crate::state::dto::GameServersView> {
    let choice = state.settings().game_settings;
    if !(choice.on && choice.servers) {
        return Ok(crate::state::dto::GameServersView {
            on: false,
            servers: Vec::new(),
            full: false,
        });
    }
    let root = state.data_root().ok_or_else(|| {
        crate::error::LauncherError::internal("The launcher's data folder has disappeared.")
    })?;
    tauri::async_runtime::spawn_blocking(move || {
        let seed = crate::game_settings::played_order(&root, chrono::Utc::now().timestamp());
        crate::state::dto::GameServersView {
            on: true,
            servers: crate::game_settings::servers::shown(&root, &seed),
            full: false,
        }
    })
    .await
    .map_err(|_| crate::error::LauncherError::internal("Couldn’t read the server list."))
}

/// Whether an installation keeps its own server list (stage 5): it does not
/// take the shared one, as `launch::service` decides before a start.
fn own_server_list(state: &AppState, instance: &crate::storage::models::InstanceFile) -> bool {
    let choice = state.settings().game_settings;
    !(choice.on && choice.servers && !instance.own_game_settings)
}

/// Whether the installation's game runs now.
fn instance_plays(state: &AppState, id: crate::storage::paths::InstanceId) -> bool {
    state
        .current_run()
        .is_some_and(|run| run.instance_id == Some(id) && run.ended_at.is_none())
}

/// An installation's own server list for its page (stage 5). Nothing of it is
/// logged.
#[tauri::command(async)]
pub async fn instance_servers(
    state: State<'_, AppState>,
    instance_id: crate::storage::paths::InstanceId,
) -> LauncherResult<crate::state::dto::InstanceServersView> {
    let (root, instance) = crate::mods::content::instance_of(&state, instance_id)?;
    let own = own_server_list(&state, &instance);
    let running = instance_plays(&state, instance_id);
    if !own {
        return Ok(crate::state::dto::InstanceServersView {
            own,
            running,
            servers: Vec::new(),
            full: false,
        });
    }
    let game = root.game_dir(instance_id);
    let servers = tauri::async_runtime::spawn_blocking(move || {
        crate::game_settings::servers::own_shown(&game)
    })
    .await
    .map_err(|_| crate::error::LauncherError::internal("Couldn’t read the server list."))?
    .map_err(|_| crate::error::LauncherError::internal("Couldn’t read the server list."))?;
    Ok(crate::state::dto::InstanceServersView {
        own,
        running,
        servers,
        full: false,
    })
}

/// Changes an installation's own server list (stage 5): its `servers.dat`,
/// only while its game does not run.
#[tauri::command(async)]
pub async fn edit_instance_servers(
    state: State<'_, AppState>,
    request: MutationRequest<crate::state::dto::InstanceServersPayload>,
) -> LauncherResult<crate::state::dto::InstanceServersView> {
    use crate::game_settings::servers::Edited;
    crate::state::ledger::validate_request_id(&request.request_id)?;
    let id = request.payload.instance_id;
    let change = server_change(request.payload.change)?;
    let (root, instance) = crate::mods::content::instance_of(&state, id)?;
    if !own_server_list(&state, &instance) {
        return Err(LauncherError::invalid_input(
            "This installation uses the game's shared server list.",
        ));
    }
    state.activity().ensure_instance_idle(id)?;
    if instance_plays(&state, id) {
        return Err(LauncherError::invalid_input(
            "The game for this installation is running. Change its servers after it closes.",
        ));
    }
    let game = root.game_dir(id);
    tauri::async_runtime::spawn_blocking(move || {
        let done = crate::game_settings::servers::edit_own(&game, &change).map_err(|e| {
            if e.kind() == std::io::ErrorKind::InvalidInput {
                LauncherError::invalid_input("This is not a server address.")
            } else {
                crate::error::LauncherError::internal("Couldn’t save the server list.")
            }
        })?;
        let servers = crate::game_settings::servers::own_shown(&game)
            .map_err(|_| crate::error::LauncherError::internal("Couldn’t read the server list."))?;
        Ok(crate::state::dto::InstanceServersView {
            own: true,
            running: false,
            servers,
            full: done == Edited::Full,
        })
    })
    .await
    .map_err(|_| crate::error::LauncherError::internal("Couldn’t save the server list."))?
}

/// The live status of a server of the game's shared list (stage 3), asked
/// from this computer as the game's menu asks it. Only a server of the list is
/// asked; neither the address nor the answer is logged.
#[tauri::command(async)]
pub async fn game_server_status(
    state: State<'_, AppState>,
    address: String,
    instance_id: Option<crate::storage::paths::InstanceId>,
) -> LauncherResult<crate::server_status::Status> {
    if address.len() > 512 {
        return Err(LauncherError::invalid_input(
            "This is not a server address.",
        ));
    }
    let wanted = address.trim().to_ascii_lowercase();
    // A server of an installation's own list (stage 5), or of the shared one.
    let own = match instance_id {
        Some(id) => {
            let (root, instance) = crate::mods::content::instance_of(&state, id)?;
            if !own_server_list(&state, &instance) {
                return Err(LauncherError::invalid_input(
                    "This installation uses the game's shared server list.",
                ));
            }
            Some(root.game_dir(id))
        }
        None => {
            let choice = state.settings().game_settings;
            if !(choice.on && choice.servers) {
                return Err(LauncherError::invalid_input(
                    "The shared server list for the game is turned off.",
                ));
            }
            None
        }
    };
    let root = state.data_root().ok_or_else(|| {
        crate::error::LauncherError::internal("The launcher's data folder has disappeared.")
    })?;
    let listed = tauri::async_runtime::spawn_blocking(move || {
        let list = match own {
            Some(game) => crate::game_settings::servers::own_shown(&game).unwrap_or_default(),
            None => {
                let seed =
                    crate::game_settings::played_order(&root, chrono::Utc::now().timestamp());
                crate::game_settings::servers::shown(&root, &seed)
            }
        };
        list.into_iter()
            .any(|one| one.address.trim().to_ascii_lowercase() == wanted)
    })
    .await
    .map_err(|_| crate::error::LauncherError::internal("Couldn’t read the server list."))?;
    if !listed {
        return Err(LauncherError::invalid_input(
            "This server is not in the game's server list.",
        ));
    }
    Ok(crate::server_status::statuses().of(&address).await)
}

/// The one change a server list payload names, bounded before it is parsed.
fn server_change(
    payload: crate::state::dto::GameServersPayload,
) -> LauncherResult<crate::game_settings::servers::Edit> {
    use crate::game_settings::servers::Edit;
    const MAX_ADDRESS: usize = 512;
    const MAX_NAME: usize = 1024;
    let one = || LauncherError::invalid_input("Pick one server to add or remove.");
    let bounded = |address: &str, name: Option<&str>| {
        if address.len() > MAX_ADDRESS || name.is_some_and(|n| n.len() > MAX_NAME) {
            Err(LauncherError::invalid_input(
                "This is not a server address.",
            ))
        } else {
            Ok(())
        }
    };
    let row = payload.row.map(usize::from);
    let change = match (payload.add, payload.remove, payload.rename, payload.move_to) {
        (Some(add), None, None, None) => {
            bounded(&add.address, Some(&add.name))?;
            Edit::Add {
                name: add.name,
                address: add.address,
            }
        }
        (None, Some(address), None, None) => {
            bounded(&address, None)?;
            Edit::Remove { address, row }
        }
        (None, None, Some(rename), None) => {
            bounded(&rename.address, Some(&rename.name))?;
            Edit::Rename {
                address: rename.address,
                name: rename.name,
                row,
            }
        }
        (None, None, None, Some(moved)) => {
            bounded(&moved.address, None)?;
            Edit::Move {
                address: moved.address,
                to: usize::from(moved.to),
                row,
            }
        }
        _ => return Err(one()),
    };
    Ok(change)
}

/// Changes the game's shared server list: the bookmark of "Favourites", add
/// by address, rename and order. A game that runs now gets it with its next start.
#[tauri::command(async)]
pub async fn edit_game_servers(
    state: State<'_, AppState>,
    request: MutationRequest<crate::state::dto::GameServersPayload>,
) -> LauncherResult<crate::state::dto::GameServersView> {
    use crate::game_settings::servers::Edited;
    crate::state::ledger::validate_request_id(&request.request_id)?;
    let change = server_change(request.payload)?;
    let choice = state.settings().game_settings;
    if !(choice.on && choice.servers) {
        return Err(LauncherError::invalid_input(
            "The shared server list for the game is turned off.",
        ));
    }
    let root = state.data_root().ok_or_else(|| {
        crate::error::LauncherError::internal("The launcher's data folder has disappeared.")
    })?;
    tauri::async_runtime::spawn_blocking(move || {
        let seed = crate::game_settings::played_order(&root, chrono::Utc::now().timestamp());
        let done = crate::game_settings::servers::edit(&root, &seed, &change).map_err(|e| {
            if e.kind() == std::io::ErrorKind::InvalidInput {
                LauncherError::invalid_input("This is not a server address.")
            } else {
                crate::error::LauncherError::internal("Couldn’t save the server list.")
            }
        })?;
        Ok(crate::state::dto::GameServersView {
            on: true,
            servers: crate::game_settings::servers::shown(&root, &seed),
            full: done == Edited::Full,
        })
    })
    .await
    .map_err(|_| crate::error::LauncherError::internal("Couldn’t save the server list."))?
}

/// Renames an installation.
#[tauri::command(async)]
pub fn rename_instance(
    state: State<'_, AppState>,
    request: MutationRequest<RenameInstancePayload>,
) -> LauncherResult<InstanceSummary> {
    state.rename_instance(request)
}

/// Java programs the player chose themself: picked in the native file dialog, said yes
/// to in the native question, or already saved for an installation. Nothing the window
/// sends confirms one: the launcher starts it outside the sandbox.
static CONFIRMED_JAVA: std::sync::LazyLock<
    std::sync::Mutex<std::collections::HashSet<std::path::PathBuf>>,
> = std::sync::LazyLock::new(Default::default);

fn confirmed_java() -> std::sync::MutexGuard<'static, std::collections::HashSet<std::path::PathBuf>>
{
    CONFIRMED_JAVA
        .lock()
        .unwrap_or_else(std::sync::PoisonError::into_inner)
}

/// The longest typed Java path the question shows; a longer one would push the
/// warning off the dialog, so it is refused like a path with hidden characters.
const JAVA_PATH_SHOWN_MAX: usize = 1024;

/// Held while the Java question is on screen.
struct JavaQuestion;

static JAVA_QUESTION_OPEN: std::sync::atomic::AtomicBool =
    std::sync::atomic::AtomicBool::new(false);

impl JavaQuestion {
    fn open() -> Option<Self> {
        use std::sync::atomic::Ordering;
        JAVA_QUESTION_OPEN
            .compare_exchange(false, true, Ordering::AcqRel, Ordering::Acquire)
            .is_ok()
            .then_some(Self)
    }
}

impl Drop for JavaQuestion {
    fn drop(&mut self) {
        JAVA_QUESTION_OPEN.store(false, std::sync::atomic::Ordering::Release);
    }
}

fn java_not_started() -> crate::error::LauncherError {
    crate::error::LauncherError::new(
        crate::error::ErrorCode::OperationCancelled,
        "This Java wasn’t started.",
    )
}

/// Asks the player, in a native dialog, before a typed Java path is ever started
/// a path from the file picker or one already saved needs no question. An
/// error when the player says no or the path holds characters that could hide part
/// of it.
async fn confirm_java<R: Runtime>(
    app: &AppHandle<R>,
    instance_id: crate::storage::paths::InstanceId,
    path: &std::path::Path,
) -> LauncherResult<()> {
    use tauri_plugin_dialog::{DialogExt, MessageDialogButtons, MessageDialogKind};
    let state = app.state::<AppState>();
    let instance = state.instance(instance_id);
    let saved = instance
        .as_ref()
        .and_then(|i| i.custom_java.as_ref())
        .is_some_and(|c| c.path == path);
    if saved || confirmed_java().contains(path) {
        return Ok(());
    }
    let shown = path.to_str().filter(|p| {
        p.chars().count() <= JAVA_PATH_SHOWN_MAX && !p.chars().any(crate::launch::advanced::hidden)
    });
    let Some(shown) = shown else {
        return Err(crate::error::LauncherError::invalid_input(
            "Enter the full path to Java.",
        ));
    };
    let language = state.settings().language.as_str().to_owned();
    let name: String = instance
        .map(|i| i.display_name)
        .unwrap_or_default()
        .chars()
        .filter(|c| !crate::launch::advanced::hidden(*c))
        .take(64)
        .collect();
    let lang = crate::i18n::tag(&language);
    // One question at a time: a window that asks again and again gets a refusal, not
    // a pile of dialogs that teaches the player to press "Run it".
    let Some(_asking) = JavaQuestion::open() else {
        return Err(java_not_started());
    };
    let message = format!(
        "{}\n\n{shown}\n\n{}",
        crate::i18n::fmt(
            lang,
            "customJava.intro",
            &[("name", crate::i18n::Arg::Text(&name))]
        ),
        crate::i18n::t(lang, "customJava.warning"),
    );
    #[cfg_attr(mobile, allow(unused_mut))]
    let mut dialog = app
        .dialog()
        .message(message)
        .title(crate::i18n::t(lang, "customJava.title"))
        .kind(MessageDialogKind::Warning)
        .buttons(MessageDialogButtons::OkCancelCustom(
            crate::i18n::t(lang, "customJava.run").to_owned(),
            crate::i18n::t(lang, "customJava.cancel").to_owned(),
        ));
    #[cfg(desktop)]
    if let Some(window) = app.get_webview_window("main") {
        dialog = dialog.parent(&window);
    }
    let yes = tauri::async_runtime::spawn_blocking(move || dialog.blocking_show())
        .await
        .unwrap_or(false);
    if !yes {
        return Err(java_not_started());
    }
    confirmed_java().insert(path.to_path_buf());
    state
        .console()
        .info("Your own Java: a typed path confirmed by the player");
    Ok(())
}

/// Starts a Java program and tells how it suits an installed version; a typed
/// path is confirmed in a native dialog first.
#[tauri::command]
pub async fn check_java<R: Runtime>(
    app: AppHandle<R>,
    state: State<'_, AppState>,
    payload: CheckJavaPayload,
) -> LauncherResult<crate::runtime::custom::JavaCheck> {
    let (major, arch) = state.required_java(payload.instance_id)?;
    confirm_java(&app, payload.instance_id, &payload.path).await?;
    let game_folders = state.require_data_root()?.game_folders();
    probe_java(payload.path, game_folders, major, arch).await
}

async fn probe_java(
    path: std::path::PathBuf,
    game_folders: [std::path::PathBuf; 2],
    major: u16,
    arch: crate::storage::paths::TargetArch,
) -> LauncherResult<crate::runtime::custom::JavaCheck> {
    tauri::async_runtime::spawn_blocking(move || {
        crate::runtime::custom::check(&path, &game_folders, major, arch)
    })
    .await
    .map_err(|_| crate::error::LauncherError::internal("A Java check stopped unexpectedly."))?
}

/// Chooses an installation's Java and JVM options. A custom Java is
/// checked again here; its warnings must have been accepted.
#[tauri::command]
pub async fn set_instance_java<R: Runtime>(
    app: AppHandle<R>,
    state: State<'_, AppState>,
    request: MutationRequest<SetInstanceJavaPayload>,
) -> LauncherResult<InstanceSummary> {
    let check = match &request.payload.java {
        JavaChoice::Custom { path } => {
            let (major, arch) = state.required_java(request.payload.instance_id)?;
            confirm_java(&app, request.payload.instance_id, path).await?;
            let game_folders = state.require_data_root()?.game_folders();
            Some(probe_java(path.clone(), game_folders, major, arch).await?)
        }
        JavaChoice::Managed { .. } => None,
    };
    state.set_instance_java(request, check)
}

/// The launcher's own Java again, of a newer major for the installation's
/// mods (the crash fix); a repair puts it in.
#[tauri::command(async)]
pub fn use_launcher_java(
    state: State<'_, AppState>,
    request: MutationRequest<crate::state::dto::UseLauncherJavaPayload>,
) -> LauncherResult<InstanceSummary> {
    state.use_launcher_java(request)
}

/// The phone's four Javas for Settings → Java; empty on a computer.
#[tauri::command(async)]
pub fn phone_javas(state: State<'_, AppState>) -> Vec<crate::state::phone_java::PhoneJava> {
    state.phone_javas()
}

/// "Java on the phone" of one installation; null on a computer or before install.
#[tauri::command(async)]
pub fn phone_java_choice(
    state: State<'_, AppState>,
    instance_id: crate::storage::paths::InstanceId,
) -> Option<crate::state::phone_java::PhoneJavaChoice> {
    state.phone_java_choice(instance_id)
}

/// Removes a downloaded phone Java; its installations download it again on repair.
#[tauri::command(async)]
pub fn remove_phone_java(
    state: State<'_, AppState>,
    payload: crate::state::phone_java::RemovePhoneJavaPayload,
) -> LauncherResult<Vec<crate::state::phone_java::PhoneJava>> {
    state.remove_phone_java(&payload)
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct SetAdvancedLaunchPayload {
    pub instance_id: crate::storage::paths::InstanceId,
    pub options: crate::launch::advanced::Options,
}

/// The data root of a computer with an existing installation: "Advanced launch" has no panel on a phone.
fn advanced_root(
    state: &AppState,
    instance_id: crate::storage::paths::InstanceId,
) -> LauncherResult<crate::storage::paths::DataRoot> {
    if crate::smooth::PHONE {
        return Err(crate::error::LauncherError::new(
            crate::error::ErrorCode::UnsupportedPlatform,
            "This is not available on a phone.",
        ));
    }
    state.require_instance(instance_id)?;
    state.require_data_root()
}

/// An installation's "Advanced launch", kept on this computer only.
#[tauri::command]
pub async fn advanced_launch<R: Runtime>(
    app: AppHandle<R>,
    instance_id: crate::storage::paths::InstanceId,
) -> LauncherResult<crate::launch::advanced::View> {
    blocking(app, move |state| {
        let root = advanced_root(state, instance_id)?;
        let parent = crate::parental::shared().has_pin();
        Ok(crate::launch::advanced::view(&root, instance_id, parent))
    })
    .await
}

/// Saves an installation's "Advanced launch" from its form: the only
/// way these options are set.
#[tauri::command]
pub async fn set_advanced_launch<R: Runtime>(
    app: AppHandle<R>,
    request: MutationRequest<SetAdvancedLaunchPayload>,
) -> LauncherResult<crate::launch::advanced::View> {
    crate::state::ledger::validate_request_id(&request.request_id)?;
    let payload = request.payload;
    blocking(app, move |state| {
        let root = advanced_root(state, payload.instance_id)?;
        state.activity().ensure_instance_idle(payload.instance_id)?;
        // Under the parental control what starts the game is the parent's,
        // as the JVM options and Java are (`set_instance_java`): a wrapper could
        // start it without its limits.
        let parental = crate::parental::shared();
        let current = crate::launch::advanced::load(&root, payload.instance_id).ok();
        let same = current
            .is_some_and(|c| c == crate::launch::advanced::normalized(payload.options.clone()));
        if !same && !parental.unlocked() {
            return Err(crate::error::LauncherError::invalid_input(
                "You need the parent's PIN to change this.",
            ));
        }
        let view = crate::launch::advanced::save(
            &root,
            payload.instance_id,
            payload.options,
            parental.has_pin(),
        )?;
        state.console().info(format!(
            "Advanced launch options of an installation saved; commands waiting for a yes: {}",
            view.unconfirmed.len()
        ));
        Ok(view)
    })
    .await
}

/// Asks the player, in the launcher's own native dialog, whether the commands
/// and variables of an installation that wait may run. The dialog shows
/// each program as a resolved absolute path with its arguments; only its Run keeps
/// the yes. Nothing the window sends can confirm anything. An `async fn`, as a
/// command that opens a native dialog must be.
#[tauri::command]
pub async fn confirm_advanced_launch<R: Runtime>(
    app: AppHandle<R>,
    instance_id: crate::storage::paths::InstanceId,
) -> LauncherResult<crate::launch::advanced::View> {
    use tauri_plugin_dialog::{DialogExt, MessageDialogButtons, MessageDialogKind};
    // Under the parental control only the parent says yes, with the PIN.
    let parental = crate::parental::shared();
    if !parental.unlocked() {
        return Err(crate::error::LauncherError::invalid_input(
            "You need the parent's PIN to change this.",
        ));
    }
    let parent = parental.has_pin();
    let (root, name, language) = {
        let state = app.state::<AppState>();
        let root = advanced_root(&state, instance_id)?;
        let name = state
            .instance(instance_id)
            .map(|i| i.display_name)
            .unwrap_or_default();
        (root, name, state.settings().language.as_str().to_owned())
    };
    let asked_root = root.clone();
    let questions = tauri::async_runtime::spawn_blocking(move || {
        crate::launch::advanced::questions(&asked_root, instance_id, parent)
    })
    .await
    .map_err(|_| {
        crate::error::LauncherError::internal("A file operation stopped unexpectedly.")
    })??;
    if questions.is_empty() {
        return Ok(crate::launch::advanced::view(&root, instance_id, parent));
    }
    let words = crate::launch::advanced::text::for_language(&language);
    let message = crate::launch::advanced::question_text(&words, &name, &questions);
    #[cfg_attr(mobile, allow(unused_mut))]
    let mut dialog = app
        .dialog()
        .message(message)
        .title(words.title)
        .kind(MessageDialogKind::Warning)
        .buttons(MessageDialogButtons::OkCancelCustom(
            words.run.to_owned(),
            words.not_now.to_owned(),
        ));
    // A phone has no parent window for it (and no advanced launch).
    #[cfg(desktop)]
    if let Some(window) = app.get_webview_window("main") {
        dialog = dialog.parent(&window);
    }
    let yes = tauri::async_runtime::spawn_blocking(move || dialog.blocking_show())
        .await
        .unwrap_or(false);
    let state = app.state::<AppState>();
    // The PIN may have closed while the dialog was open.
    if yes && !parental.unlocked() {
        return Err(crate::error::LauncherError::invalid_input(
            "You need the parent's PIN to change this.",
        ));
    }
    if yes {
        crate::launch::advanced::confirm(&root, instance_id, &questions, parent)?;
        state.console().info(format!(
            "Advanced launch: {} confirmed by the player",
            questions.len()
        ));
    }
    Ok(crate::launch::advanced::view(&root, instance_id, parent))
}

/// Switches an installation to another version of its mod loader.
#[tauri::command(async)]
pub fn set_instance_loader(
    state: State<'_, AppState>,
    request: MutationRequest<SetInstanceLoaderPayload>,
) -> LauncherResult<InstanceSummary> {
    // Another loader version, or Cleanroom in place of Forge, may
    // change the worlds as another mod version does: the worlds are copied and
    // the loader kept first.
    let id = request.payload.instance_id;
    if let Some(instance) = state.instance(id)
        && let Some(loader) = &instance.loader
        && (loader.version != request.payload.version
            || request.payload.kind.is_some_and(|kind| kind != loader.kind))
        && let Some(root) = state.data_root()
    {
        state.activity().ensure_instance_idle(id)?;
        crate::mods::content::rollback::save_game(&root, &instance, !request.payload.without_copy)?;
    }
    state.set_instance_loader(request)
}

/// Every backup, every installation's worlds and the space used.
#[tauri::command]
pub async fn list_backups<R: Runtime>(
    app: AppHandle<R>,
) -> LauncherResult<crate::backup::BackupOverview> {
    blocking(app, crate::backup::overview).await
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct CreateBackupPayload {
    pub instance_id: crate::storage::paths::InstanceId,
    pub scope: crate::backup::Scope,
}

/// Backs up a world or a whole installation now.
#[tauri::command]
pub async fn create_backup<R: Runtime>(
    app: AppHandle<R>,
    request: MutationRequest<CreateBackupPayload>,
) -> LauncherResult<crate::backup::SnapshotInfo> {
    crate::state::ledger::validate_request_id(&request.request_id)?;
    let payload = request.payload;
    blocking(app, move |state| {
        crate::backup::create(
            state,
            payload.instance_id,
            payload.scope,
            crate::backup::Reason::Manual,
        )
    })
    .await
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct RestoreBackupPayload {
    pub backup_id: String,
    /// Restore a world beside the current one instead of replacing it.
    #[serde(default)]
    pub as_copy: bool,
    /// A whole installation restored as a new installation with this name.
    #[serde(default)]
    pub display_name: Option<String>,
}

/// Restores a backup (the replaced state is backed up first).
#[tauri::command]
pub async fn restore_backup<R: Runtime>(
    app: AppHandle<R>,
    request: MutationRequest<RestoreBackupPayload>,
) -> LauncherResult<crate::backup::RestoreResult> {
    crate::state::ledger::validate_request_id(&request.request_id)?;
    let payload = request.payload;
    // Restored in place, the folder is swapped: no mod install or update may write in it
    // meanwhile, as for a duplicate.
    let mods = mods(&app);
    let _claim = match payload.display_name {
        Some(_) => None,
        None => {
            let id = crate::backup::instance_of(&app.state::<AppState>(), &payload.backup_id)?;
            Some(mods.content.claim(id)?)
        }
    };
    blocking(app, move |state| match &payload.display_name {
        Some(name) => crate::backup::restore_as_new(state, &payload.backup_id, name),
        None => crate::backup::restore(state, &payload.backup_id, payload.as_copy),
    })
    .await
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct BackupIdPayload {
    pub backup_id: String,
}

/// Deletes a backup; returns the bytes freed.
#[tauri::command]
pub async fn delete_backup<R: Runtime>(
    app: AppHandle<R>,
    request: MutationRequest<BackupIdPayload>,
) -> LauncherResult<u64> {
    crate::state::ledger::validate_request_id(&request.request_id)?;
    let id = request.payload.backup_id;
    blocking(app, move |state| crate::backup::delete(state, &id)).await
}

/// What deleting an installation would lose: worlds, mods, packs and
/// screenshots.
#[tauri::command]
pub async fn inspect_instance<R: Runtime>(
    app: AppHandle<R>,
    instance_id: crate::storage::paths::InstanceId,
) -> LauncherResult<crate::backup::UserData> {
    blocking(app, move |state| crate::backup::inspect(state, instance_id)).await
}

/// What duplicating an installation takes: worlds, screenshots, bytes and free
/// space.
#[tauri::command]
pub async fn instance_duplicate_preview<R: Runtime>(
    app: AppHandle<R>,
    instance_id: crate::storage::paths::InstanceId,
) -> LauncherResult<crate::duplicate::DuplicatePreview> {
    blocking(app, move |state| {
        crate::duplicate::preview(state, instance_id)
    })
    .await
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct DuplicateInstancePayload {
    pub instance_id: crate::storage::paths::InstanceId,
    pub display_name: String,
    #[serde(default)]
    pub worlds: bool,
    #[serde(default)]
    pub screenshots: bool,
    /// Select the duplicate once it is made; "First on a duplicate" keeps the
    /// original selected.
    #[serde(default = "selects")]
    pub select: bool,
}

fn selects() -> bool {
    true
}

/// Duplicates an installation; progress comes as
/// `instances://duplicate`, and `mods_cancel` of the original stops it.
#[tauri::command]
pub async fn instance_duplicate<R: Runtime>(
    app: AppHandle<R>,
    request: MutationRequest<DuplicateInstancePayload>,
) -> LauncherResult<InstanceSummary> {
    use tauri::Emitter;
    crate::state::ledger::validate_request_id(&request.request_id)?;
    let payload = request.payload;
    let id = payload.instance_id;
    // Nothing changes the original's mods while it is copied, and Stop has a token.
    let mods = mods(&app);
    let claim = mods.content.claim(id)?;
    let cancel = claim.cancel.clone();
    let emitter = app.clone();
    let result = blocking(app, move |state| {
        crate::duplicate::run(
            state,
            id,
            &payload.display_name,
            crate::duplicate::Choice {
                worlds: payload.worlds,
                screenshots: payload.screenshots,
                select: payload.select,
            },
            &cancel,
            &|progress| {
                let _ = emitter.emit(crate::duplicate::PROGRESS_EVENT, progress);
            },
        )
    })
    .await;
    drop(claim);
    result
}

/// Deletes an installation, after a backup of its game folder if asked
/// returns that backup.
#[tauri::command]
pub async fn delete_instance<R: Runtime>(
    app: AppHandle<R>,
    request: MutationRequest<DeleteInstancePayload>,
) -> LauncherResult<Option<crate::backup::SnapshotInfo>> {
    crate::state::ledger::validate_request_id(&request.request_id)?;
    let payload = request.payload;
    mods(&app).content.ensure_idle(payload.instance_id)?;
    // A pack by a code leaves its owner's list "Installed by" with the installation.
    let code = {
        let state = app.state::<AppState>();
        crate::mods::content::instance_of(&state, payload.instance_id)
            .ok()
            .and_then(|(root, _)| crate::mods::content::load_lock(&root, payload.instance_id).pack)
            .filter(|p| !p.unfollowed)
            .and_then(|p| p.share)
    };
    let handle = app.clone();
    let gone = payload.instance_id;
    let deleted = blocking(app, move |state| {
        let deleted = crate::backup::delete_instance(state, payload.instance_id, payload.backup)?;
        // Its "Advanced launch" goes with it, and its shortcuts' key.
        if let Some(root) = state.data_root() {
            crate::launch::advanced::forget(&root, payload.instance_id);
            crate::instance_link::forget(&root, payload.instance_id);
        }
        Ok(deleted)
    })
    .await?;
    if let Some(code) = code {
        crate::mods::share::say_left(&handle, code);
    }
    // An import it waited for goes with it, and the phone's copy once none waits.
    {
        let mods = mods(&handle);
        let left = {
            let mut queued = queued_imports(&mods);
            queued.remove(&gone).is_some() && queued.is_empty()
        };
        if left && picked_import(&mods).is_empty() {
            end_phone_move(&mods);
        }
    }
    Ok(deleted)
}

/// The memory recommended for an installation (counting its mods) or for a
/// new one of a version, with or without a mod loader.
#[tauri::command]
pub async fn recommend_memory<R: Runtime>(
    app: AppHandle<R>,
    instance_id: Option<crate::storage::paths::InstanceId>,
    version_id: Option<String>,
    modded: Option<bool>,
) -> LauncherResult<crate::validation::MemoryRecommendation> {
    blocking(app, move |state| match instance_id {
        Some(id) => state.recommend_memory_for(id),
        None => state.recommend_memory(
            version_id.as_deref().unwrap_or_default(),
            modded.unwrap_or(false),
            0,
        ),
    })
    .await
}

/// What each part of a reset would remove.
#[tauri::command]
pub async fn reset_preview<R: Runtime>(
    app: AppHandle<R>,
) -> LauncherResult<crate::reset::ResetPreview> {
    blocking(app, crate::reset::preview).await
}

/// Resets the chosen parts of the launcher; Microsoft accounts are
/// signed out last, through the auth service.
#[tauri::command]
pub async fn reset_launcher<R: Runtime>(
    app: AppHandle<R>,
    auth: State<'_, Arc<AuthService>>,
    request: MutationRequest<crate::reset::ResetChoice>,
) -> LauncherResult<crate::reset::ResetReport> {
    crate::state::ledger::validate_request_id(&request.request_id)?;
    let choice = request.payload;
    let accounts = choice.accounts;
    let state_app = app.clone();
    let mut report = blocking(app, move |state| crate::reset::run(state, &choice)).await?;
    if accounts {
        let profiles: Vec<String> = state_app
            .state::<AppState>()
            .accounts_file()
            .accounts
            .into_iter()
            .map(|a| a.profile_id)
            .collect();
        for profile in profiles {
            auth.sign_out(&profile).await?;
            report.signed_out += 1;
        }
    }
    Ok(report)
}

/// Every installation's screenshots.
#[tauri::command]
pub async fn list_screenshots<R: Runtime>(
    app: AppHandle<R>,
) -> LauncherResult<crate::gallery::Gallery> {
    blocking(app, crate::gallery::list).await
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct ScreenshotPayload {
    pub instance_id: crate::storage::paths::InstanceId,
    pub file: String,
}

/// Deletes a screenshot after the user confirmed it.
#[tauri::command]
pub async fn delete_screenshot<R: Runtime>(
    app: AppHandle<R>,
    request: MutationRequest<ScreenshotPayload>,
) -> LauncherResult<()> {
    crate::state::ledger::validate_request_id(&request.request_id)?;
    let payload = request.payload;
    blocking(app, move |state| {
        crate::gallery::delete(state, payload.instance_id, &payload.file)
    })
    .await
}

/// Puts a screenshot on the system clipboard ("Copy"). The path is
/// resolved and checked in Rust; the clipboard is written, never read.
#[tauri::command]
pub async fn copy_screenshot<R: Runtime>(
    app: AppHandle<R>,
    request: MutationRequest<ScreenshotPayload>,
) -> LauncherResult<()> {
    crate::state::ledger::validate_request_id(&request.request_id)?;
    let payload = request.payload;
    blocking(app, move |state| {
        crate::gallery::copy(state, payload.instance_id, &payload.file)
    })
    .await
}

/// Shares a screenshot through Android's share sheet: a copy of it, read only,
/// for the app the player picks. A computer has no share sheet.
#[tauri::command]
pub async fn share_screenshot<R: Runtime>(
    app: AppHandle<R>,
    request: MutationRequest<ScreenshotPayload>,
) -> LauncherResult<()> {
    crate::state::ledger::validate_request_id(&request.request_id)?;
    let payload = request.payload;
    let file = payload.file.clone();
    let opened = blocking(app, move |state| {
        crate::gallery::shot(state, payload.instance_id, &payload.file).map(|shot| shot.file)
    })
    .await?;
    crate::file_dialog::share_copy(opened, file)
        .await
        .map_err(crate::file_dialog::FileProblem::launcher_error)
}

/// Puts a screenshot in the phone's Gallery, Pictures/<the launcher's name>, with
/// no permission on Android 10 and newer; on Android 8 and 9 the share sheet opens
/// instead. Whether it went to the Gallery.
#[tauri::command]
pub async fn screenshot_to_gallery<R: Runtime>(
    app: AppHandle<R>,
    request: MutationRequest<ScreenshotPayload>,
) -> LauncherResult<bool> {
    crate::state::ledger::validate_request_id(&request.request_id)?;
    let payload = request.payload;
    let file = payload.file.clone();
    let opened = blocking(app, move |state| {
        crate::gallery::shot(state, payload.instance_id, &payload.file).map(|shot| shot.file)
    })
    .await?;
    crate::file_dialog::to_gallery(opened, file)
        .await
        .map_err(crate::file_dialog::FileProblem::launcher_error)
}

/// Opens a screenshot in the system image viewer, or (with `reveal`) shows it
/// in the file manager. The path is resolved and checked in Rust.
#[tauri::command(async)]
pub fn open_screenshot<R: Runtime>(
    app: AppHandle<R>,
    state: State<'_, AppState>,
    request: MutationRequest<OpenScreenshotPayload>,
) -> LauncherResult<()> {
    use tauri_plugin_opener::OpenerExt;
    crate::state::ledger::validate_request_id(&request.request_id)?;
    let payload = request.payload;
    let path = crate::gallery::shot(&state, payload.instance_id, &payload.file)?.path;
    let result = if payload.reveal {
        app.opener().reveal_item_in_dir(&path)
    } else {
        app.opener().open_path(path.to_string_lossy(), None::<&str>)
    };
    result.map_err(|_| crate::error::LauncherError::internal("Couldn’t open the screenshot."))
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct OpenScreenshotPayload {
    pub instance_id: crate::storage::paths::InstanceId,
    pub file: String,
    /// Show it in the file manager instead of opening it.
    #[serde(default)]
    pub reveal: bool,
}

/// Runs file work for a command off the async runtime.
async fn blocking<R: Runtime, T: Send + 'static>(
    app: AppHandle<R>,
    work: impl FnOnce(&AppState) -> LauncherResult<T> + Send + 'static,
) -> LauncherResult<T> {
    tauri::async_runtime::spawn_blocking(move || work(&app.state::<AppState>()))
        .await
        .map_err(|_| {
            crate::error::LauncherError::internal("A file operation stopped unexpectedly.")
        })?
}

/// The title of a native dialog or window, in the interface's language: what
/// the interface sent, as plain text of at most 120 characters, else
/// `fallback`.
pub(crate) fn window_title(title: Option<String>, fallback: &str) -> String {
    let title: String = title
        .unwrap_or_default()
        .chars()
        .filter(|c| !c.is_control())
        .take(120)
        .collect();
    let title = title.trim();
    if title.is_empty() {
        fallback.to_owned()
    } else {
        title.to_owned()
    }
}

/// Native file dialog for choosing a Java program.
#[tauri::command]
pub async fn pick_java_file<R: Runtime>(
    app: AppHandle<R>,
    title: Option<String>,
) -> LauncherResult<Option<String>> {
    use tauri_plugin_dialog::DialogExt;
    let title = window_title(title, "Choose the Java program (java or javaw.exe)");
    let picked = tauri::async_runtime::spawn_blocking(move || {
        app.dialog().file().set_title(title).blocking_pick_file()
    })
    .await
    .map_err(|_| crate::error::LauncherError::internal("Couldn’t open the file picker."))?;
    // Chosen in the native picker: confirmed by the player.
    let picked = picked
        .and_then(|p| p.into_path().ok())
        .and_then(|p| p.to_str().map(str::to_owned));
    if let Some(path) = &picked {
        confirmed_java().insert(std::path::PathBuf::from(path));
    }
    Ok(picked)
}

#[tauri::command(async)]
pub fn set_app_settings<R: Runtime>(
    app: AppHandle<R>,
    state: State<'_, AppState>,
    stats: State<'_, Arc<crate::stats::Stats>>,
    request: MutationRequest<SettingsPatch>,
) -> LauncherResult<SettingsView> {
    // The system's start entry first: the setting says what the system does.
    if let Some(on) = request.payload.start_with_system
        && crate::autostart::set(on).is_err()
    {
        return Err(LauncherError::new(
            ErrorCode::PermissionDenied,
            "The system didn’t let the launcher change whether it starts with your computer.",
        ));
    }
    let off = request.payload.stats == Some(false);
    // What the downloads counted while the statistics were off stays out.
    if request.payload.stats == Some(true) {
        stats.drop_pending();
    }
    let themed = request.payload.theme.is_some();
    let request_voice = request.payload.voice.is_some();
    let looks_before = request
        .payload
        .appearance
        .is_some()
        .then(|| state.settings().appearance);
    let discord = request.payload.discord_presence.is_some()
        || request.payload.discord_build_name.is_some()
        || request.payload.discord_server.is_some()
        || request.payload.discord_advancement.is_some();
    let friends_server = request.payload.friends_share_server.is_some();
    #[cfg(target_os = "android")]
    let push_words =
        request.payload.chat_notifications.is_some() || request.payload.language.is_some();
    // Shared game settings: "Change" takes the values from that
    // installation first; turning them off puts each installation's own back.
    let shared = request.payload.game_settings.clone();
    if let Some(from) = shared.as_ref().and_then(|p| p.from) {
        take_game_settings(&state, from)?;
    }
    let shared_was_on = state.settings().game_settings.on;
    let view = state.set_app_settings(request)?;
    if shared_was_on
        && !view.game_settings.on
        && let Some(root) = state.data_root()
    {
        for instance in state.snapshot().instances {
            let _ = crate::game_settings::restore_own(&root, instance.id);
            let _ = crate::game_settings::gamepad::restore_own(&root, instance.id);
        }
    }
    // A game running now shows the new choice at once.
    if discord && let Some(presence) = app.try_state::<Arc<crate::discord::Presence>>() {
        presence.refresh(&state);
    }
    if friends_server {
        crate::refresh_friends_presence(&app);
    }
    // A closed phone's pushes follow the choice and the language at once.
    #[cfg(target_os = "android")]
    if push_words {
        crate::friends::push::settings_changed(&app);
    }
    if let Some(before) = looks_before {
        count_theme(&state, &before, &view.appearance);
    }
    // The main window's title bar and WebView2's color scheme follow the theme.
    if themed && let Some(window) = app.get_webview_window(crate::lifecycle::MAIN_WINDOW) {
        let _ = window.set_theme(crate::lifecycle::look::window_theme(view.theme));
    }
    // A call going on takes new voice settings at once (devices next call).
    if request_voice && let Some(voice) = app.try_state::<Arc<crate::voice::call::Voice>>() {
        let (voice, setup) = (
            Arc::clone(&voice),
            crate::voice::call::Setup::of(&view.voice),
        );
        tauri::async_runtime::spawn(async move { voice.apply(&setup).await });
    }
    crate::journal::set_stats(view.stats);
    // Turning the statistics off erases what waits to go, and no failure
    // recorded so far counts once they are back on.
    if off && !view.stats {
        stats.forget(&state);
        crate::reports::forget_stats(&state);
        if let Some(root) = state.data_root() {
            crate::journal::settle_uncounted(&root.logs_dir());
        }
    }
    Ok(view)
}

/// Takes the shared game settings from one installation's `options.txt`.
fn take_game_settings(
    state: &AppState,
    id: crate::storage::paths::InstanceId,
) -> LauncherResult<()> {
    let instance = state.require_instance(id)?;
    let root = state.require_data_root()?;
    let modifiers = crate::game_settings::keeps_modifiers(instance.loader.as_ref().map(|l| l.kind));
    // The controller mod's settings come along where it has one.
    if let Some(record) = &instance.gamepad {
        let _ = crate::game_settings::gamepad::take_from(&root, id, &record.part);
    }
    match crate::game_settings::take_from(&root, id, modifiers) {
        Ok(true) => Ok(()),
        Ok(false) => Err(LauncherError::invalid_input(
            "This installation has no game settings yet. Play it first.",
        )),
        Err(_) => Err(LauncherError::invalid_input(
            "Couldn’t read this installation’s game settings.",
        )),
    }
}

/// The theme chosen, by a ready one's name or `own`, and an own theme made
/// (stage 4); never its colours or its name.
fn count_theme(
    state: &AppState,
    before: &crate::appearance::Appearance,
    after: &crate::appearance::Appearance,
) {
    use crate::stats::Area;
    if after.themes.len() > before.themes.len() {
        crate::stats::event(state, Area::Theme, "own_created");
    }
    if after.palette != before.palette {
        let word = if after.palette.starts_with("own:") {
            "own"
        } else {
            after.palette.as_str()
        };
        if crate::stats::usage::THEMES.contains(&word) {
            crate::stats::event(state, Area::Theme, word);
        }
    }
}

/// Settings → Privacy → What is sent: the last ping and ad counts as they
/// went, and today's ping before it goes.
#[tauri::command(async)]
pub fn stats_sent(
    state: State<'_, AppState>,
    stats: State<'_, Arc<crate::stats::Stats>>,
) -> crate::stats::SentView {
    stats.sent(&state)
}

/// A tab of the main window opened (stage 3): counted once a day, as
/// a word of `usage::TABS`; anything else is not counted.
#[tauri::command(async)]
pub fn stats_tab(state: State<'_, AppState>, view: String) {
    // The first call is the interface's first screen (stage 4).
    crate::stats::first_screen(&state);
    if crate::stats::usage::TABS.contains(&view.as_str()) {
        crate::stats::event(&state, crate::stats::Area::Tab, &view);
    }
}

/// A step of "What changed since the last good game" in the crash window:
/// counted as a word of `usage::CRASH_CHANGES`; anything else is not counted.
#[tauri::command(async)]
pub fn stats_crash_changes(state: State<'_, AppState>, step: String) {
    if crate::stats::usage::CRASH_CHANGES.contains(&step.as_str()) {
        crate::stats::event(&state, crate::stats::Area::CrashChanges, &step);
    }
}

/// A step of the "Links" dialog of an installed mod: counted as a word
/// of `usage::LINKS`; anything else is not counted.
#[tauri::command(async)]
pub fn stats_links(state: State<'_, AppState>, step: String) {
    if crate::stats::usage::LINKS.contains(&step.as_str()) {
        crate::stats::event(&state, crate::stats::Area::Links, &step);
    }
}

/// A step of a player's invite link, theirs or a friend's: counted as a word of
/// `usage::INVITES`; anything else is not counted.
#[tauri::command(async)]
pub fn stats_invite(state: State<'_, AppState>, step: String) {
    if crate::stats::usage::INVITES.contains(&step.as_str()) {
        crate::stats::event(&state, crate::stats::Area::Invite, &step);
    }
}

/// An anonymous Fenek AI assistant interaction in the launcher: counted as
/// a word of `usage::FENEK` and, when an action card succeeds, its kind in
/// `usage::FENEK_ACTS`. Any other word is dropped.
#[tauri::command(async)]
pub fn stats_fenek(state: State<'_, AppState>, step: String, act: Option<String>) {
    if crate::stats::usage::FENEK.contains(&step.as_str()) {
        crate::stats::event(&state, crate::stats::Area::Fenek, &step);
    }
    if step == "act_done"
        && let Some(kind) = act
    {
        let word = if crate::stats::usage::FENEK_ACTS.contains(&kind.as_str()) {
            kind.as_str()
        } else {
            "other"
        };
        crate::stats::event(&state, crate::stats::Area::FenekAct, word);
    }
}

/// The gamepad mode turned on: once a start at most, counted as `deck:pad_mode`.
#[tauri::command(async)]
pub fn stats_pad_mode(state: State<'_, AppState>) {
    crate::stats::deck(&state, crate::stats::DeckStep::PadMode);
}

/// A part of the gamepad interface opened: the big screen or the launcher's own
/// keyboard, counted as `deck:<part>`; any other word is dropped.
#[tauri::command(async)]
pub fn stats_pad_part(state: State<'_, AppState>, part: String) {
    if let Some(step) = crate::stats::DeckStep::of_interface(&part) {
        crate::stats::deck(&state, step);
    }
}

/// Opens (or focuses) the console window. A phone has no second window: a new
/// web view there takes the main screen with no way back, so the console is a screen of
/// the main window (App.tsx) and this does nothing.
#[tauri::command]
pub fn open_console<R: Runtime>(app: AppHandle<R>) {
    if cfg!(mobile) {
        return;
    }
    app.state::<LifecycleController>()
        .show_console_window(&app, true);
}

/// Console journal entries after `after`, and the game that runs now; the console
/// window polls this.
#[tauri::command(async)]
pub fn read_console(state: State<'_, AppState>, after: u64) -> ConsolePage {
    state.read_console(after)
}

/// What the launcher did, step by step, for the console's "Steps" view: `None`
/// when nothing changed since `after`; `whole` asks for all files of one step.
#[tauri::command(async)]
pub fn read_console_steps(
    state: State<'_, AppState>,
    after: Option<u64>,
    whole: Option<crate::steps::WholeStep>,
) -> Option<crate::steps::StepsPage> {
    state.steps().read(after, whole)
}

/// Cancel on an installation in the console's "Steps" view. The window names
/// only a task it was shown; the core knows what that is.
#[tauri::command]
pub fn console_cancel_task<R: Runtime>(app: AppHandle<R>, task: u64) -> LauncherResult<()> {
    use crate::steps::Cancels;
    let state = app.state::<AppState>();
    match state.steps().cancels(task) {
        Some(Cancels::Preparing(pack)) => {
            cancel_preparing(&app, &pack);
        }
        Some(Cancels::Queued(instance)) => {
            let installer = app.state::<Installer>();
            for queued in state.queue() {
                if queued.instance_id == instance {
                    installer.get()?.dequeue(&queued.queue_id);
                }
            }
        }
        Some(Cancels::Operation(operation)) => {
            app.state::<Installer>().get()?.cancel(&operation)?;
        }
        // Over already.
        None => {}
    }
    Ok(())
}

/// The fix of the last crash, pressed in the console: the main window comes to
/// the front with the window after the crash, and with `install` on the mod the game
/// needs. The console itself changes nothing.
#[tauri::command]
pub fn console_open_crash<R: Runtime>(app: AppHandle<R>, install: bool) {
    let crashed = app
        .state::<AppState>()
        .last_run()
        .is_some_and(|run| run.diagnosis.is_some());
    if crashed {
        crate::clicked::open(
            &app,
            if install {
                crate::clicked::Target::CrashInstall
            } else {
                crate::clicked::Target::Crash
            },
        );
    }
}

#[tauri::command]
pub fn show_main_window<R: Runtime>(app: AppHandle<R>) {
    app.state::<LifecycleController>().show_main_window(&app);
}

/// What the last click on a notification opens, taken once.
#[tauri::command]
pub fn notification_clicked<R: Runtime>(app: AppHandle<R>) -> Option<crate::clicked::Target> {
    app.try_state::<crate::clicked::Clicked>()
        .and_then(|clicked| clicked.take())
}

/// What the page asks the tray left for it.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum TrayQuestion {
    Update,
    Quit,
}

/// The tray asked for it; `hosting` says whether a world open to friends goes with Quit.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
pub struct TrayAnswer {
    pub hosting: bool,
}

/// Whether the tray asked the main window for the update dialog or the quit question,
/// taken once: a window the tray made anew takes it as its page starts.
#[tauri::command]
pub fn tray_asked<R: Runtime>(app: AppHandle<R>, what: TrayQuestion) -> Option<TrayAnswer> {
    let controller = app.state::<LifecycleController>();
    match what {
        TrayQuestion::Update => controller
            .take_tray_update()
            .then_some(TrayAnswer { hosting: false }),
        TrayQuestion::Quit => controller
            .take_tray_quit()
            .map(|hosting| TrayAnswer { hosting }),
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum QuitAction {
    /// Quit; when a run is active the user is asked to choose first.
    Quit,
    /// Close the window and keep supervising the active run (the default choice).
    KeepInBackground,
    /// Confirmed: stop the active run (unsaved progress may be lost), then quit.
    StopAndQuit,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct QuitPayload {
    pub action: QuitAction,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "snake_case", tag = "status")]
pub enum QuitResult {
    /// The launcher is exiting.
    Quitting,
    /// The window closes; supervision continues in the background.
    InBackground,
    /// A run is active or a world is open to friends; the user must choose an
    /// action.
    #[serde(rename_all = "camelCase")]
    ChoiceRequired {
        operation_id: String,
        /// A world server runs: quitting closes the world for its players.
        hosting: bool,
    },
}

/// Explicit Quit (doc 05 "Window and application states"). Idle: exit. With an
/// active run: ask; keep supervising in the background; or stop exactly that owned
/// process, wait (bounded) for its supervisor to finish cleanup, then exit.
#[tauri::command]
pub fn request_quit<R: Runtime>(
    app: AppHandle<R>,
    state: State<'_, AppState>,
    request: MutationRequest<QuitPayload>,
) -> LauncherResult<QuitResult> {
    crate::state::ledger::validate_request_id(&request.request_id)?;
    let controller = app.state::<LifecycleController>();
    let active = state.activity().current();
    let hosting = state.activity().hosting();
    let Some(operation_id) = active
        .as_ref()
        .map(|a| a.operation_id.clone())
        .or_else(|| hosting.as_ref().map(|h| h.operation_id.clone()))
    else {
        controller.set_quit_intent();
        app.exit(0);
        return Ok(QuitResult::Quitting);
    };
    match request.payload.action {
        QuitAction::Quit => Ok(QuitResult::ChoiceRequired {
            operation_id,
            hosting: hosting.is_some(),
        }),
        QuitAction::KeepInBackground => {
            controller.close_main_window(&app);
            Ok(QuitResult::InBackground)
        }
        QuitAction::StopAndQuit => {
            // Stop exactly the active owned work: a game process (or a game that
            // survived a restart), a launch still in preflight, or an install/repair.
            // A world server is closed for its players by the exit itself
            // (`Worlds::shutdown` saves and stops it).
            if let Some(active) = &active {
                let id = &active.operation_id;
                let mut stopped = app.state::<RunHandles>().kill(id);
                if let Some(launcher) = app.state::<Launcher>().0.as_ref() {
                    stopped |= launcher.cancel_pending(id).is_some() || launcher.stop(id);
                }
                if !stopped && let Some(installer) = app.state::<Installer>().0.as_ref() {
                    let _ = installer.cancel(id);
                }
            }
            controller.set_quit_intent();
            let handle = app.clone();
            std::thread::spawn(move || {
                // Bounded wait for the supervisor to record the result and release
                // the permit; OS shutdown paths must never hang here indefinitely.
                let deadline = std::time::Instant::now() + std::time::Duration::from_secs(30);
                while handle.state::<AppState>().activity().current().is_some()
                    && std::time::Instant::now() < deadline
                {
                    std::thread::sleep(std::time::Duration::from_millis(100));
                }
                handle.exit(0);
            });
            Ok(QuitResult::Quitting)
        }
    }
}

/// The close dialog's «Keep»: the window closes, the launcher stays in the tray
/// or keeps supervising what runs.
#[tauri::command]
pub fn window_to_background<R: Runtime>(app: AppHandle<R>) {
    app.state::<LifecycleController>().close_main_window(&app);
}

/// The settings screen holds changes not saved yet, or no longer: closing
/// the main window asks first while it does.
#[tauri::command]
pub fn set_unsaved_settings<R: Runtime>(app: AppHandle<R>, unsaved: bool) {
    app.state::<LifecycleController>().set_unsaved(unsaved);
}

/// Closes the main window as its close button does, after the unsaved settings were
/// saved or given up: what closing does is decided as for any close.
#[tauri::command]
pub async fn close_main_window<R: Runtime>(app: AppHandle<R>) -> LauncherResult<()> {
    if let Some(window) = app.get_webview_window(crate::lifecycle::MAIN_WINDOW) {
        window
            .close()
            .map_err(|_| LauncherError::internal("Couldn’t close the window."))?;
    }
    Ok(())
}

/// The launcher's own settings as a fresh install has them: what "Reset"
/// puts back. Read only; the values come from `Settings::default()`.
#[tauri::command]
pub fn settings_defaults() -> SettingsView {
    defaults_view()
}

pub(crate) fn defaults_view() -> SettingsView {
    SettingsView::new(&crate::storage::models::Settings::default(), true)
}

/// Debug builds only: starts the lifecycle test child.
#[cfg(debug_assertions)]
#[tauri::command]
pub fn start_lifecycle_test<R: Runtime>(
    app: AppHandle<R>,
    request: MutationRequest<crate::lifecycle::harness::Scenario>,
) -> LauncherResult<crate::state::dto::RunSummary> {
    crate::state::ledger::validate_request_id(&request.request_id)?;
    crate::lifecycle::harness::start(&app, request.payload)
}

/// Debug builds only: stops the running lifecycle test child.
#[cfg(debug_assertions)]
#[tauri::command]
pub fn stop_lifecycle_test<R: Runtime>(app: AppHandle<R>, run_id: String) -> bool {
    app.state::<RunHandles>().kill(&run_id)
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct EmptyPayload {}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct OperationPayload {
    pub operation_id: String,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct OperationStarted {
    pub operation_id: String,
}

/// Starts the system-browser Microsoft sign-in. The browser is opened by Rust.
#[tauri::command]
pub async fn begin_login(
    auth: State<'_, Arc<AuthService>>,
    request: MutationRequest<EmptyPayload>,
) -> LauncherResult<OperationStarted> {
    crate::state::ledger::validate_request_id(&request.request_id)?;
    let operation_id = auth.inner().begin_login().await?;
    Ok(OperationStarted { operation_id })
}

/// Starts a Microsoft sign-in from another device: returns the code and
/// what the QR code holds, for the launcher's own window only. Cancelled with
/// `cancel_login`, like the browser sign-in it can run beside.
#[tauri::command]
pub async fn begin_phone_login(
    auth: State<'_, Arc<AuthService>>,
    request: MutationRequest<EmptyPayload>,
) -> LauncherResult<crate::auth::service::PhoneLogin> {
    crate::state::ledger::validate_request_id(&request.request_id)?;
    auth.inner().begin_phone_login().await
}

#[tauri::command(async)]
pub fn cancel_login(
    auth: State<'_, Arc<AuthService>>,
    request: MutationRequest<OperationPayload>,
) -> LauncherResult<()> {
    crate::state::ledger::validate_request_id(&request.request_id)?;
    auth.cancel_login(&request.payload.operation_id)
}

/// Local sign-out of one account: clears its launch authorization and removes
/// its saved credentials (or retries a pending removal).
#[tauri::command]
pub async fn sign_out(
    auth: State<'_, Arc<AuthService>>,
    request: MutationRequest<ProfileIdPayload>,
) -> LauncherResult<()> {
    crate::state::ledger::validate_request_id(&request.request_id)?;
    auth.sign_out(&request.payload.profile_id).await
}

/// Re-checks one account's access with fresh service data (for "Check again").
/// The launch token is not exposed; launches re-verify independently.
#[tauri::command]
pub async fn verify_account(
    auth: State<'_, Arc<AuthService>>,
    request: MutationRequest<ProfileIdPayload>,
) -> LauncherResult<()> {
    crate::state::ledger::validate_request_id(&request.request_id)?;
    auth.verify_for_launch(&request.payload.profile_id)
        .await
        .map(|_| ())
}

/// Adds a named no-token profile for the demo.
#[tauri::command(async)]
pub fn add_notoken_profile(
    state: State<'_, AppState>,
    request: MutationRequest<AddNoTokenProfilePayload>,
) -> LauncherResult<NoTokenProfileView> {
    state.add_notoken_profile(request)
}

#[tauri::command(async)]
pub fn remove_notoken_profile(
    state: State<'_, AppState>,
    request: MutationRequest<ProfileIdPayload>,
) -> LauncherResult<()> {
    state.remove_notoken_profile(request)
}

/// Chooses the profile installations play as unless they name another one.
#[tauri::command(async)]
pub fn set_default_profile(
    state: State<'_, AppState>,
    request: MutationRequest<SetDefaultProfilePayload>,
) -> LauncherResult<()> {
    state.set_default_profile(request)
}

/// Chooses who plays one installation.
#[tauri::command(async)]
pub fn set_instance_profile(
    state: State<'_, AppState>,
    request: MutationRequest<SetInstanceProfilePayload>,
) -> LauncherResult<InstanceSummary> {
    state.set_instance_profile(request)
}

/// Starts the launcher again from the screen that stands when its data folder did not
/// open: the folder is opened only at start. With the folder open it does
/// nothing, so a restart never cuts off a game or a download.
#[tauri::command]
pub async fn restart_launcher<R: Runtime>(
    app: AppHandle<R>,
    state: State<'_, AppState>,
) -> LauncherResult<()> {
    if state.data_root().is_some() {
        return Ok(());
    }
    app.restart()
}

/// Opens one of the fixed official destinations in the system browser.
#[tauri::command(async)]
pub fn open_external<R: Runtime>(app: AppHandle<R>, link: ExternalLink) -> LauncherResult<()> {
    use tauri_plugin_opener::OpenerExt;
    let url = external::check_allowed(&link.resolve())?;
    app.opener()
        .open_url(url.as_str(), None::<&str>)
        .map_err(|_| crate::error::LauncherError::internal("Couldn’t open your browser."))
}

/// Opens the site's help page of a crash's cause ("More on the site" in
/// "Why the game stopped"), in the launcher's language when the site has it.
#[tauri::command(async)]
pub fn open_crash_help<R: Runtime>(
    app: AppHandle<R>,
    kind: crate::launch::crash::CrashKind,
    language: String,
) -> LauncherResult<()> {
    use tauri_plugin_opener::OpenerExt;
    let url = external::crash_help_url(kind, &language)?;
    app.opener()
        .open_url(url.as_str(), None::<&str>)
        .map_err(|_| crate::error::LauncherError::internal("Couldn’t open your browser."))
}

/// The error codes the site has a help page for: the launcher's own and those the update
/// server added since it was built. "More on the site" shows only for these.
#[tauri::command]
pub fn help_error_codes() -> Vec<crate::error::ErrorCode> {
    external::help_error_codes()
}

/// The languages the site serves: the launcher's own and those the update server added
/// since it was built.
#[tauri::command]
pub fn site_languages() -> Vec<String> {
    external::site_languages()
}

/// The game's languages for Settings → Game, sorted by their own names, and
/// the one the launcher's language means. Settings from before decide their
/// choice here once, as the next launch would.
#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct GameLanguages {
    pub languages: Vec<crate::game_settings::language::GameLanguage>,
    pub launcher: Option<String>,
}

#[tauri::command(async)]
pub fn game_languages(state: State<'_, AppState>) -> GameLanguages {
    use crate::game_settings::language;
    let settings = state.settings();
    let mut languages = language::table();
    let launcher = crate::launch::game_language::launcher_code(&settings);
    let chosen = settings.game_settings.language();
    if chosen == language::Choice::Unset
        && let Ok(root) = state.require_data_root()
    {
        let decided = chosen.decided(language::kept(&root).as_deref(), launcher.as_deref());
        let stored = decided.stored().map(str::to_owned);
        let _ = state.edit_settings(|s| s.game_settings.lang = stored);
    }
    languages.sort_by(|a, b| {
        (a.name.to_lowercase(), &a.region).cmp(&(b.name.to_lowercase(), &b.region))
    });
    GameLanguages {
        languages,
        launcher,
    }
}

/// Opens the site's help page of an error message's code (stage 2: "More on the
/// site" under a message), in the launcher's language when the site has it.
#[tauri::command(async)]
pub fn open_error_help<R: Runtime>(
    app: AppHandle<R>,
    code: crate::error::ErrorCode,
    language: String,
) -> LauncherResult<()> {
    use tauri_plugin_opener::OpenerExt;
    let url = external::error_help_url(code, &language)?;
    app.opener()
        .open_url(url.as_str(), None::<&str>)
        .map_err(|_| crate::error::LauncherError::internal("Couldn’t open your browser."))
}

/// Opens the site's help page on the phone's touch controls (stage 5, "How to
/// use it" in "Touch controls"), in the launcher's language when the site
/// has it.
#[tauri::command(async)]
pub fn open_touch_help<R: Runtime>(app: AppHandle<R>, language: String) -> LauncherResult<()> {
    use tauri_plugin_opener::OpenerExt;
    let url = external::touch_help_url(&language)?;
    app.opener()
        .open_url(url.as_str(), None::<&str>)
        .map_err(|_| crate::error::LauncherError::internal("Couldn’t open your browser."))
}

/// The metadata service, absent when DATA_ROOT is unavailable.
pub struct Metadata(pub Option<Arc<MetadataService<PublicClient>>>);

impl Metadata {
    fn get(&self) -> LauncherResult<Arc<MetadataService<PublicClient>>> {
        self.0
            .clone()
            .ok_or_else(LauncherError::storage_unavailable)
    }
}

/// Supported versions intersected with the Mojang catalog (read-only query).
#[tauri::command]
pub async fn list_supported_versions(
    metadata: State<'_, Metadata>,
    refresh: bool,
) -> LauncherResult<CatalogView> {
    Ok(metadata.get()?.supported_versions(refresh).await)
}

/// Resolves the real game plan for this computer and summarizes it. Downloads
/// only metadata; Java runtime size stays unknown until installation (P07).
#[tauri::command]
pub async fn preview_install_plan(
    sources: State<'_, Sources>,
    version_id: String,
    loader: Option<crate::loader::LoaderChoice>,
) -> LauncherResult<PlanSummary> {
    let source = sources.get()?;
    if let Some(loader) = &loader {
        loader.validate()?;
    }
    let plan = source.plan_game(&version_id, loader.as_ref()).await?;
    Ok(source.metadata().summarize(&plan))
}

/// Plan sources, absent when DATA_ROOT is unavailable.
pub struct Sources(pub Option<Arc<crate::install::service::LiveSource>>);

impl Sources {
    fn get(&self) -> LauncherResult<Arc<crate::install::service::LiveSource>> {
        self.0
            .clone()
            .ok_or_else(LauncherError::storage_unavailable)
    }
}

/// Game versions a mod loader supports (read-only query).
#[tauri::command]
pub async fn list_loader_game_versions(
    sources: State<'_, Sources>,
    kind: crate::loader::LoaderKind,
) -> LauncherResult<Vec<String>> {
    sources.get()?.loader_game_versions(kind).await
}

/// Versions of a mod loader for one game version, newest first.
#[tauri::command]
pub async fn list_loader_versions(
    sources: State<'_, Sources>,
    kind: crate::loader::LoaderKind,
    game_version: String,
) -> LauncherResult<Vec<crate::loader::meta::LoaderVersion>> {
    sources.get()?.loader_versions(kind, &game_version).await
}

/// The install service, absent when DATA_ROOT is unavailable.
pub struct Installer(pub Option<Arc<crate::install::service::InstallService>>);

impl Installer {
    pub(crate) fn get(&self) -> LauncherResult<&crate::install::service::InstallService> {
        self.0
            .as_deref()
            .ok_or_else(LauncherError::storage_unavailable)
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct InstancePayload {
    pub instance_id: crate::storage::paths::InstanceId,
}

/// Installs (or completes and verifies) an installation in the background.
#[tauri::command]
pub async fn install_instance(
    installer: State<'_, Installer>,
    request: MutationRequest<InstancePayload>,
) -> LauncherResult<crate::install::service::OperationStarted> {
    installer.get()?.enqueue(
        &request.request_id,
        crate::storage::models::OperationKind::Install,
        request.payload.instance_id,
    )
}

/// Fully re-verifies an installation against its lock and replaces bad files.
#[tauri::command]
pub async fn repair_instance(
    installer: State<'_, Installer>,
    request: MutationRequest<InstancePayload>,
) -> LauncherResult<crate::install::service::OperationStarted> {
    installer.get()?.enqueue(
        &request.request_id,
        crate::storage::models::OperationKind::Repair,
        request.payload.instance_id,
    )
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct AnswerDownloadPayload {
    pub operation_id: String,
    pub allow: bool,
}

/// Allows or declines a download that waits on a metered connection.
#[tauri::command(async)]
pub fn answer_download(
    installer: State<'_, Installer>,
    request: MutationRequest<AnswerDownloadPayload>,
) -> LauncherResult<()> {
    crate::state::ledger::validate_request_id(&request.request_id)?;
    installer
        .get()?
        .answer_download(&request.payload.operation_id, request.payload.allow)
}

/// Checks the internet connection now instead of at the next interval.
#[tauri::command(async)]
pub fn check_network(monitor: State<'_, Arc<crate::connectivity::Monitor>>) {
    monitor.check_soon();
}

/// Traffic the launcher downloaded this month and earlier.
#[tauri::command(async)]
pub fn get_traffic(state: State<'_, AppState>) -> LauncherResult<crate::traffic::TrafficSummary> {
    Ok(crate::traffic::summary(&state.require_data_root()?))
}

/// Starts counting traffic from zero.
#[tauri::command(async)]
pub fn reset_traffic(
    state: State<'_, AppState>,
    request: MutationRequest<EmptyPayload>,
) -> LauncherResult<crate::traffic::TrafficSummary> {
    crate::state::ledger::validate_request_id(&request.request_id)?;
    let root = state.require_data_root()?;
    crate::traffic::reset(&root)
        .map_err(|e| crate::error::LauncherError::from_io(&e, "Resetting the traffic count"))?;
    state.console().info("Traffic count reset");
    Ok(crate::traffic::summary(&root))
}

/// Requests cancellation of an install, a repair or a launch that has not
/// started Java yet. A running game is not stopped here; use `stop_game`.
#[tauri::command(async)]
pub fn cancel_operation(
    installer: State<'_, Installer>,
    launcher: State<'_, Launcher>,
    state: State<'_, AppState>,
    request: MutationRequest<OperationPayload>,
) -> LauncherResult<crate::install::service::CancelAck> {
    crate::state::ledger::validate_request_id(&request.request_id)?;
    let operation_id = &request.payload.operation_id;
    // A request still waiting in the queue is simply removed.
    if installer.get()?.dequeue(operation_id) {
        return Ok(crate::install::service::CancelAck {
            state: "removed".into(),
        });
    }
    match installer.get()?.cancel(operation_id) {
        Err(error) if error.code == crate::error::ErrorCode::OperationNotFound => {}
        other => return other,
    }
    if launcher.get()?.cancel_pending(operation_id).is_some() {
        return Ok(crate::install::service::CancelAck {
            state: "cancel_requested".into(),
        });
    }
    if let Some(run) = state.current_run().filter(|r| r.run_id == *operation_id) {
        // After spawn only the explicit Stop action ends the game.
        let value = serde_json::to_value(run.state).unwrap_or_default();
        return Ok(crate::install::service::CancelAck {
            state: value.as_str().unwrap_or_default().to_owned(),
        });
    }
    Err(crate::error::LauncherError::new(
        crate::error::ErrorCode::OperationNotFound,
        "This operation is not running.",
    ))
}

/// The launch service, absent when DATA_ROOT is unavailable.
pub struct Launcher(pub Option<Arc<crate::launch::service::LaunchService>>);

impl Launcher {
    pub(crate) fn get(&self) -> LauncherResult<&crate::launch::service::LaunchService> {
        self.0
            .as_deref()
            .ok_or_else(LauncherError::storage_unavailable)
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct LaunchPayload {
    pub instance_id: crate::storage::paths::InstanceId,
    /// A server to start the game straight into (a friend's invite).
    #[serde(default)]
    pub server: Option<String>,
    /// The server ad whose Play started it, for the statistics'
    /// counts; only an ad the feed was given, with its server.
    #[serde(default)]
    pub ad: Option<String>,
    /// Play of a server of the catalog started it: its way counts as
    /// words of the day (stage 4), and by the server's number for its
    /// owners (`catalog_server`, a server the catalog listed).
    #[serde(default)]
    pub catalog: bool,
    #[serde(default)]
    pub catalog_server: Option<String>,
    /// A single-player world of its saves to open at once.
    #[serde(default)]
    pub world: Option<String>,
}

/// Whether this system starts the game.
fn game_runs_here() -> LauncherResult<()> {
    // Android runs it in the app's game process; iOS allows no such engine.
    if cfg!(target_os = "ios") {
        return Err(LauncherError::new(
            ErrorCode::UnsupportedPlatform,
            "The game doesn’t run on this device.",
        ));
    }
    Ok(())
}

/// Refuses a launch of `id` while its game folder holds a file the catalog's harmful
/// list blocks: Play and the start after an update alike.
pub(crate) async fn harmful_before_launch(
    state: &AppState,
    mods: &Arc<crate::mods::Mods>,
    id: crate::storage::paths::InstanceId,
) -> LauncherResult<()> {
    let Some(root) = state.data_root() else {
        return Ok(());
    };
    let harmful = mods.harmful_best_effort(state).await;
    if harmful.is_empty() {
        return Ok(());
    }
    let jar_mods = state.require_instance(id)?.jar_mods;
    let gate = Arc::clone(mods);
    let blocked = tauri::async_runtime::spawn_blocking(move || {
        crate::mods::safety::inspect_installation_before_launch(
            &gate.safety,
            &root,
            id,
            &jar_mods,
            &harmful,
        )
        .map(|prompt| prompt.blocked_names())
        .unwrap_or_default()
    })
    .await
    .map_err(|_| LauncherError::internal("A file operation stopped unexpectedly."))?;
    if blocked.is_empty() {
        return Ok(());
    }
    Err(LauncherError::templated(
        ErrorCode::PermissionDenied,
        "The catalog blocks these mods as harmful: {files}. Remove them from the installation.",
        crate::error::params([("files", blocked.join(", ").into())]),
    ))
}

/// Checks the installation and the account of the installation's profile (or
/// uses a no-token profile), then starts Minecraft under supervision.
/// Debug builds started with `LAUNCHER_NOTOKEN_PROFILE` always play as that
/// test profile.
#[tauri::command]
#[allow(clippy::too_many_arguments)]
pub async fn launch_game(
    launcher: State<'_, Launcher>,
    mods: State<'_, Arc<crate::mods::Mods>>,
    ads: State<'_, Arc<crate::feed::ads::ServerAds>>,
    monitor: State<'_, Arc<crate::monitor::Monitor>>,
    stats: State<'_, Arc<crate::stats::Stats>>,
    state: State<'_, AppState>,
    connection: State<'_, Arc<crate::connectivity::Monitor>>,
    request: MutationRequest<LaunchPayload>,
) -> LauncherResult<crate::state::dto::RunSummary> {
    game_runs_here()?;
    // A game started as if offline cannot join servers later, so the connection that may
    // have just come back is looked at first.
    connection
        .look_again(&state, crate::connectivity::LOOK_AGAIN)
        .await;
    let launcher = launcher.get()?;
    let id = request.payload.instance_id;
    // Only a server the catalog listed counts by its number.
    let catalog_server = request
        .payload
        .catalog_server
        .as_deref()
        .filter(|server| crate::stats::server_id(server) && monitor.listed(server))
        .unwrap_or_default()
        .to_owned();
    let ad = request
        .payload
        .ad
        .as_deref()
        .filter(|ad| request.payload.server.is_some() && crate::stats::ad_id(ad) && ads.known(ad))
        .map(|ad| Arc::new(stats.ad_run(ad)))
        .or_else(|| {
            (request.payload.catalog && request.payload.server.is_some()).then(|| {
                let run = stats.catalog_run(&catalog_server);
                // The installation of one of the server's builds.
                let pack = state
                    .instance(id)
                    .and_then(|i| i.server_build)
                    .filter(|link| link.server == catalog_server)
                    .map(|link| link.build);
                Arc::new(match pack {
                    Some(n) => run.with_pack(n),
                    None => run,
                })
            })
        });
    // Not while mods are being put into its game folder.
    mods.content.ensure_idle(id)?;
    // A friend's file still being checked (stage 2): asked again at each
    // start; one found harmful is removed and the player told.
    if let Some(root) = state.data_root() {
        crate::mods::held::check_before_launch(
            &mods.client,
            &root,
            id,
            crate::parental::shared().has_pin(),
        )
        .await?;
    }
    // The catalog's harmful list is checked here too, not only by the screen's own
    // question before Play (find-bugs 2026-12-16 H-2): a file it blocks never starts.
    harmful_before_launch(&state, &mods, id).await?;
    #[cfg(debug_assertions)]
    let mode = crate::launch::notoken::NoTokenProfile::from_env()
        .map(crate::launch::service::LaunchMode::NoToken)
        .unwrap_or_else(|| launcher.mode_for(id));
    #[cfg(not(debug_assertions))]
    let mode = launcher.mode_for(id);
    let run = launcher
        .launch_from(
            &request.request_id,
            id,
            mode,
            request.payload.server.as_deref(),
            ad,
            request.payload.world.as_deref(),
        )
        .await?;
    // A world opened at once, for the anonymous statistics.
    if request.payload.world.is_some() {
        crate::stats::save(&state, crate::stats::SaveStep::Played);
    }
    Ok(run)
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct StopPayload {
    pub run_id: String,
    /// Without it, the game ends at once (the Stop of before).
    #[serde(default)]
    pub how: crate::launch::stop::StopHow,
}

/// Stops the owned game process of `runId`: `save` asks it to close with a
/// save, `now` ends it at once after the player confirmed it, `wait` keeps waiting for
/// a game that is closing.
#[tauri::command(async)]
pub fn stop_game(
    launcher: State<'_, Launcher>,
    request: MutationRequest<StopPayload>,
) -> LauncherResult<crate::launch::stop::StopAnswer> {
    crate::state::ledger::validate_request_id(&request.request_id)?;
    let launcher = launcher.get()?;
    Ok(stop_with(
        launcher,
        &request.payload.run_id,
        request.payload.how,
    ))
}

fn stop_with(
    launcher: &crate::launch::service::LaunchService,
    run_id: &str,
    how: crate::launch::stop::StopHow,
) -> crate::launch::stop::StopAnswer {
    use crate::launch::stop::{StopAnswer, StopHow};
    match how {
        StopHow::Save => launcher.stop_saving(run_id),
        StopHow::Now if launcher.stop(run_id) => StopAnswer::Stopped,
        StopHow::Wait if launcher.keep_waiting(run_id) => StopAnswer::Saving,
        StopHow::Now | StopHow::Wait => StopAnswer::None,
    }
}

/// "Stop game" in the console window. The window names no run or
/// process: the core takes the player's own game that runs now, never a crash search's
/// run or a world server.
#[tauri::command(async)]
pub fn console_stop_game(
    launcher: State<'_, Launcher>,
    state: State<'_, AppState>,
    how: crate::launch::stop::StopHow,
) -> LauncherResult<crate::launch::stop::StopAnswer> {
    use crate::launch::stop::StopAnswer;
    let Some(run) = state
        .current_run()
        .filter(|r| r.kind == crate::state::dto::RunKind::Game && r.probe.is_none())
    else {
        return Ok(StopAnswer::None);
    };
    let launcher = launcher.get()?;
    Ok(stop_with(launcher, &run.run_id, how))
}

/// A folder inside an installation's game folder that the launcher opens.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum GameFolder {
    Mods,
    Config,
    CrashReports,
    Logs,
    Saves,
    Resourcepacks,
    Shaderpacks,
    Screenshots,
}

impl GameFolder {
    fn name(self) -> &'static str {
        match self {
            Self::Mods => "mods",
            Self::Config => "config",
            Self::CrashReports => "crash-reports",
            Self::Logs => "logs",
            Self::Saves => "saves",
            Self::Resourcepacks => "resourcepacks",
            Self::Shaderpacks => "shaderpacks",
            Self::Screenshots => "screenshots",
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct FolderPayload {
    pub instance_id: crate::storage::paths::InstanceId,
    /// A known folder inside the game folder; the game folder itself if absent.
    #[serde(default)]
    pub folder: Option<GameFolder>,
}

fn jar_mods_root(
    state: &AppState,
    id: crate::storage::paths::InstanceId,
) -> LauncherResult<crate::storage::paths::DataRoot> {
    state.require_instance(id)?;
    state.require_data_root()
}

/// An installation's jar mods: the loader's parts, then the player's.
#[tauri::command(async)]
pub fn instance_jar_mods(
    state: State<'_, AppState>,
    instance_id: crate::storage::paths::InstanceId,
) -> LauncherResult<crate::jar_mods::JarModsView> {
    jar_mods_root(&state, instance_id)?;
    let instance = state.require_instance(instance_id)?;
    Ok(crate::jar_mods::view(&instance))
}

/// Adds a jar mod the player picks in the native dialog to the end of the list;
/// `Ok(None)` when the dialog was closed. The file is checked through the unified
/// safety gate (`harmful()`, structural archive check, sandbox offer) before being kept
/// in the installation's folder; the webview never supplies a path.
#[tauri::command]
pub async fn instance_jar_mods_add<R: Runtime>(
    app: AppHandle<R>,
    instance_id: crate::storage::paths::InstanceId,
    title: Option<String>,
) -> LauncherResult<Option<crate::jar_mods::JarModsView>> {
    let (root, sandbox_on, current_view) = {
        let state = app.state::<AppState>();
        let root = jar_mods_root(&state, instance_id)?;
        let instance = state.require_instance(instance_id)?;
        (root, instance.sandbox.on, crate::jar_mods::view(&instance))
    };
    let title = window_title(title, "Choose a jar mod (zip or jar)");
    let filter = crate::file_dialog::Filter {
        name: "Zip, Jar",
        extensions: &["zip", "jar"],
    };
    let picked =
        crate::file_dialog::pick_file(&app, title, filter, crate::jar_mods::MAX_FILE_BYTES)
            .await
            .map_err(crate::file_dialog::FileProblem::launcher_error)?;
    let Some(picked) = picked else {
        return Ok(None);
    };
    let (path, copy) = picked.into_parts();
    let name = path
        .file_name()
        .map(|n| crate::jar_mods::clean_name(&n.to_string_lossy()))
        .unwrap_or_else(|| "jar mod".to_owned());

    // Hash and inspect file metadata off the async runtime.
    let read_path = path.clone();
    let (bytes, sha1) = tauri::async_runtime::spawn_blocking(move || {
        let bytes = std::fs::metadata(&read_path).map(|m| m.len()).ok()?;
        let (sha1, _, _) = crate::mods::pack::hashes_of(&read_path).ok()?;
        Some((bytes, sha1))
    })
    .await
    .map_err(|_| LauncherError::internal("A file operation stopped unexpectedly."))?
    .ok_or_else(|| LauncherError::new(ErrorCode::StorageError, "Couldn’t read the file."))?;

    let mods_state = mods(&app);
    let harmful = mods_state.harmful().await.map_err(|_| {
        LauncherError::new(
            ErrorCode::ServiceUnavailable,
            "Couldn’t check the catalog to see if this mod is safe. Try again when you’re online.",
        )
    })?;

    let is_known_pinned = crate::storage::paths::Sha1::parse(&sha1)
        .ok()
        .and_then(|parsed| crate::jar_mods::known(&parsed))
        .is_some();

    let eval_path = path.clone();
    let eval_name = name.clone();
    let eval_sha1 = sha1.clone();
    let verdict = tauri::async_runtime::spawn_blocking(move || {
        crate::mods::safety::evaluate_file(
            &eval_path,
            &eval_name,
            bytes,
            &eval_sha1,
            true,
            &harmful,
            is_known_pinned,
            sandbox_on,
        )
    })
    .await
    .map_err(|_| LauncherError::internal("A file operation stopped unexpectedly."))?;

    match verdict.level {
        crate::mods::safety::SafetyLevel::Blocked => {
            let mut view = current_view;
            view.pending_safety = Some(crate::mods::safety::SafetyPrompt::new(
                String::new(),
                instance_id,
                vec![verdict],
            ));
            return Ok(Some(view));
        }
        crate::mods::safety::SafetyLevel::Unverified
        | crate::mods::safety::SafetyLevel::StructuralRisk => {
            let token = mods_state
                .safety
                .stage(crate::mods::safety::StagedBatch::JarMod {
                    instance_id,
                    path,
                    _guard: copy,
                    name,
                    sha1,
                });
            let mut view = current_view;
            view.pending_safety = Some(crate::mods::safety::SafetyPrompt::new(
                token,
                instance_id,
                vec![verdict],
            ));
            return Ok(Some(view));
        }
        crate::mods::safety::SafetyLevel::Safe => {}
    }

    let keep_root = root.clone();
    let kept = tauri::async_runtime::spawn_blocking(move || {
        let _keep_alive = copy;
        crate::jar_mods::keep(&keep_root, instance_id, &path, &name)
    })
    .await
    .map_err(|_| {
        crate::error::LauncherError::internal("A file operation stopped unexpectedly.")
    })??;
    let state = app.state::<AppState>();
    match state.try_update_instance(instance_id, |instance| {
        crate::jar_mods::add(&mut instance.jar_mods, kept)
    }) {
        Ok(((), instance)) => {
            state.console().info(format!(
                "Jar mod added: {} of {}",
                instance.jar_mods.len(),
                crate::jar_mods::MAX_OWN
            ));
            Ok(Some(crate::jar_mods::view(&instance)))
        }
        Err(error) => {
            if let Some(instance) = state.instance(instance_id) {
                crate::jar_mods::sweep(&root, instance_id, &instance.jar_mods);
            }
            Err(error)
        }
    }
}

/// Moves one of the player's jar mods a place up (earlier) or down.
#[tauri::command(async)]
pub fn instance_jar_mods_move(
    state: State<'_, AppState>,
    instance_id: crate::storage::paths::InstanceId,
    sha1: crate::storage::paths::Sha1,
    up: bool,
) -> LauncherResult<crate::jar_mods::JarModsView> {
    jar_mods_root(&state, instance_id)?;
    let ((), instance) = state.try_update_instance(instance_id, |instance| {
        crate::jar_mods::shift(&mut instance.jar_mods, &sha1, up)
    })?;
    Ok(crate::jar_mods::view(&instance))
}

/// Takes one of the player's jar mods out of the list and removes its file.
#[tauri::command(async)]
pub fn instance_jar_mods_remove(
    state: State<'_, AppState>,
    instance_id: crate::storage::paths::InstanceId,
    sha1: crate::storage::paths::Sha1,
) -> LauncherResult<crate::jar_mods::JarModsView> {
    let root = jar_mods_root(&state, instance_id)?;
    let ((), instance) = state.try_update_instance(instance_id, |instance| {
        crate::jar_mods::remove(&mut instance.jar_mods, &sha1)
    })?;
    crate::jar_mods::sweep(&root, instance_id, &instance.jar_mods);
    Ok(crate::jar_mods::view(&instance))
}

/// Returned only on Android when the device's firmware blocks launching the system
/// file manager directly into our SAF DocumentsProvider; desktop platforms and direct
/// Android opens return `None` (`null` in JSON).
#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct FolderFallback {
    pub instance_id: Option<crate::storage::paths::InstanceId>,
    pub world_id: Option<crate::storage::paths::WorldId>,
    pub target_name: String,
    pub folder: Option<GameFolder>,
    pub subpath: String,
}

/// Shows in the file manager a folder that a game or server may write in: only
/// a real folder, never a link the game left in its place, and on macOS revealed in
/// Finder, so LaunchServices never starts an app bundle the game wrote there. On Linux
/// the desktop's file manager is asked over D-Bus: `xdg-open` looks the path up again
/// later, when the game may have swapped a file of its own in, and opens a file with
/// the app its type names. A folder the game asked for goes no other way (`by_game`).
/// Returns `Ok(true)` when opened directly, or `Ok(false)` on Android when the device's
/// firmware refused direct launch and the UI should show the guided SAF fallback sheet.
pub(crate) fn show_folder<R: Runtime>(
    app: &AppHandle<R>,
    dir: &std::path::Path,
    by_game: bool,
) -> LauncherResult<bool> {
    #[cfg(not(target_os = "android"))]
    use tauri_plugin_opener::OpenerExt;
    if !std::fs::symlink_metadata(dir).is_ok_and(|m| m.is_dir()) {
        return Err(crate::error::LauncherError::internal(
            "This is not a regular folder.",
        ));
    }
    // Explorer takes a folder with a `desktop.ini` for a shell object it names, which
    // the game could have written: such a folder is not opened.
    #[cfg(windows)]
    if std::fs::symlink_metadata(dir.join("desktop.ini")).is_ok() {
        return Err(crate::error::LauncherError::internal(
            "This is not a regular folder.",
        ));
    }
    #[cfg(target_os = "android")]
    {
        let _ = app;
        match crate::file_dialog::phone::open_folder(dir) {
            Ok(crate::file_dialog::phone::FolderOpenStatus::Opened) => Ok(true),
            Ok(crate::file_dialog::phone::FolderOpenStatus::Fallback) => {
                if by_game {
                    Err(crate::error::LauncherError::internal(
                        "Couldn’t open the file manager.",
                    ))
                } else {
                    Ok(false)
                }
            }
            Err(_) => Err(crate::error::LauncherError::internal(
                "Couldn’t open the file manager.",
            )),
        }
    }
    #[cfg(not(target_os = "android"))]
    {
        #[cfg(target_os = "macos")]
        let opened = {
            let _ = by_game;
            app.opener().reveal_item_in_dir(dir).map_err(|_| ())
        };
        #[cfg(target_os = "linux")]
        let opened = file_manager_shows(dir).or_else(|()| {
            if by_game {
                Err(())
            } else {
                app.opener()
                    .open_path(dir.to_string_lossy(), None::<&str>)
                    .map_err(|_| ())
            }
        });
        #[cfg(not(any(target_os = "macos", target_os = "linux")))]
        let opened = {
            let _ = by_game;
            app.opener()
                .open_path(dir.to_string_lossy(), None::<&str>)
                .map_err(|_| ())
        };
        opened
            .map(|()| true)
            .map_err(|()| crate::error::LauncherError::internal("Couldn’t open the file manager."))
    }
}

/// Asks the desktop's file manager to show `dir` (`org.freedesktop.FileManager1`): a
/// file manager only shows what is there, it never starts a program.
#[cfg(target_os = "linux")]
fn file_manager_shows(dir: &std::path::Path) -> Result<(), ()> {
    use gio::prelude::*;
    let uri = url::Url::from_directory_path(dir).map_err(|_| ())?;
    let bus =
        gio::bus_get_sync(gio::BusType::Session, None::<&gio::Cancellable>).map_err(|_| ())?;
    bus.call_sync(
        Some("org.freedesktop.FileManager1"),
        "/org/freedesktop/FileManager1",
        "org.freedesktop.FileManager1",
        "ShowFolders",
        Some(&(vec![uri.to_string()], String::new()).to_variant()),
        None,
        gio::DBusCallFlags::NONE,
        5_000,
        None::<&gio::Cancellable>,
    )
    .map(|_| ())
    .map_err(|_| ())
}

/// The game folder of an installation, or one of its known folders, made if missing:
/// none when the game left a link or a file on the way.
fn game_folder(
    instance_dir: &std::path::Path,
    folder: Option<GameFolder>,
) -> LauncherResult<std::path::PathBuf> {
    let mut relative = std::path::PathBuf::from("game");
    if let Some(folder) = folder {
        relative.push(folder.name());
    }
    let refused = || crate::error::LauncherError::internal("This is not a regular folder.");
    if !crate::sandbox::plain_way(instance_dir, &relative.join("x")) {
        return Err(refused());
    }
    let dir = instance_dir.join(relative);
    std::fs::create_dir_all(&dir)
        .map_err(|e| crate::error::LauncherError::from_io(&e, "Opening the game folder"))?;
    if !std::fs::symlink_metadata(&dir).is_ok_and(|m| m.is_dir()) {
        return Err(refused());
    }
    Ok(dir)
}

/// Opens an installation's game folder, or one of its known folders, in the
/// system file manager. The path is resolved in Rust from the instance ID;
/// the webview never supplies a path.
#[tauri::command(async)]
pub fn open_instance_folder<R: Runtime>(
    app: AppHandle<R>,
    state: State<'_, AppState>,
    request: MutationRequest<FolderPayload>,
) -> LauncherResult<Option<FolderFallback>> {
    crate::state::ledger::validate_request_id(&request.request_id)?;
    let id = request.payload.instance_id;
    let instance = state.require_instance(id)?;
    let root = state.require_data_root()?;
    let dir = game_folder(&root.instance_dir(id), request.payload.folder)?;
    if show_folder(&app, &dir, false)? {
        Ok(None)
    } else {
        Ok(Some(FolderFallback {
            instance_id: Some(id),
            world_id: None,
            target_name: instance.display_name,
            folder: request.payload.folder,
            subpath: request
                .payload
                .folder
                .map(|f| f.name().to_owned())
                .unwrap_or_default(),
        }))
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct ExportPayload {
    #[serde(default)]
    pub run_id: Option<String>,
    /// The save dialog's title in the interface's language.
    #[serde(default)]
    pub title: Option<String>,
    /// On a phone: Android's share sheet instead of the save dialog.
    #[serde(default)]
    pub share: bool,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ExportResult {
    /// False when the user closed the save dialog.
    pub saved: bool,
    /// File name of the written archive (not the full path).
    pub file_name: Option<String>,
}

/// Builds the redacted diagnostic archive and saves it where the user chooses.
#[tauri::command]
pub async fn export_diagnostics<R: Runtime>(
    app: AppHandle<R>,
    request: MutationRequest<ExportPayload>,
) -> LauncherResult<ExportResult> {
    crate::state::ledger::validate_request_id(&request.request_id)?;
    let run = request.payload.run_id;
    let title = window_title(request.payload.title, "Save diagnostic export");
    let language = app.state::<AppState>().settings().language;
    let target = crate::file_dialog::save_or_share(
        &app,
        title,
        format!(
            "launcher-diagnostics-{}.zip",
            chrono::Utc::now().format("%Y%m%d-%H%M%S")
        ),
        zip_filter(language.as_str()),
        request.payload.share,
    )
    .await
    .map_err(export_location)?;
    let Some(target) = target else {
        return Ok(ExportResult {
            saved: false,
            file_name: None,
        });
    };
    let path = target.path().to_path_buf();
    let state = app.state::<AppState>();
    let root = state.require_data_root()?;
    let home = app.path().home_dir().ok();
    let bytes = crate::diagnostics::build(state.inner(), &root, run.as_deref(), home.as_deref())?;
    crate::storage::atomic::write(&path, &bytes)
        .map_err(|e| crate::error::LauncherError::from_io(&e, "Saving the diagnostic export"))?;
    let file_name = target.finish().await.map_err(export_location)?;
    Ok(ExportResult {
        saved: true,
        file_name,
    })
}

/// The PNG filter of the save dialogs.
pub(crate) const PNG_FILTER: crate::file_dialog::Filter = crate::file_dialog::Filter {
    name: "PNG",
    extensions: &["png"],
};

/// The zip filter of the save dialogs in the active launcher language.
pub(crate) fn zip_filter(language: &str) -> crate::file_dialog::Filter {
    crate::file_dialog::Filter {
        name: crate::i18n::t(language, "dialogs.filterZip"),
        extensions: &["zip"],
    }
}

/// The archive filter of the import dialog (`.zip` and `.mrpack`).
pub(crate) fn import_archive_filter(language: &str) -> crate::file_dialog::Filter {
    crate::file_dialog::Filter {
        name: crate::i18n::t(language, "dialogs.filterImportArchive"),
        extensions: &["zip", "mrpack"],
    }
}

/// A save dialog's problem as an export's error: a computer's dialog that gives no path
/// keeps its words.
pub(crate) fn export_location(
    problem: crate::file_dialog::FileProblem,
) -> crate::error::LauncherError {
    match problem {
        crate::file_dialog::FileProblem::Unreadable => crate::error::LauncherError::new(
            crate::error::ErrorCode::InvalidInput,
            "You can’t export to this location.",
        ),
        other => other.launcher_error(),
    }
}

/// The data folder in use.
pub struct Location {
    current: std::sync::Mutex<LauncherResult<crate::location::DataLocation>>,
    config_dir: Option<std::path::PathBuf>,
}

impl Location {
    pub fn new(found: LauncherResult<crate::location::DataLocation>) -> Self {
        Self {
            current: std::sync::Mutex::new(found),
            config_dir: None,
        }
    }

    pub fn with_config_dir(mut self, dir: Option<std::path::PathBuf>) -> Self {
        self.config_dir = dir;
        self
    }

    pub fn current(&self) -> LauncherResult<crate::location::DataLocation> {
        self.current
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner)
            .clone()
    }
}

/// Where the launcher keeps its data and how it was chosen.
#[tauri::command(async)]
pub fn get_data_location(
    location: State<'_, Location>,
) -> LauncherResult<crate::location::DataLocation> {
    location.current()
}

/// Where to move the launcher data.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum LocationTarget {
    /// The per-user default folder.
    Default,
    /// A folder the user chose.
    Custom,
    /// Beside the launcher, in portable mode.
    Portable,
}

#[derive(Debug, Clone, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct MoveDataPayload {
    pub target: LocationTarget,
    /// The folder for `custom`.
    #[serde(default)]
    pub path: Option<String>,
}

/// Copies the launcher data to another folder while nothing else runs and
/// records it for the next start. The old folder is kept.
#[tauri::command]
pub async fn move_data_location<R: Runtime>(
    app: AppHandle<R>,
    state: State<'_, AppState>,
    location: State<'_, Location>,
    request: MutationRequest<MoveDataPayload>,
) -> LauncherResult<crate::location::DataLocation> {
    use crate::location as loc;
    crate::state::ledger::validate_request_id(&request.request_id)?;
    let current = location.current()?;
    if current.pending_path.is_some() {
        return Err(crate::error::LauncherError::invalid_input(
            "The data folder was already moved. Restart the launcher to use it.",
        ));
    }
    let config_dir = location.config_dir.clone().ok_or_else(|| {
        crate::error::LauncherError::internal("Couldn’t find the system settings folder.")
    })?;
    let launcher_dir = loc::launcher_folder();
    let payload = request.payload;
    let target = match payload.target {
        LocationTarget::Default => current.default_path.clone(),
        LocationTarget::Portable => current.portable_path.clone().ok_or_else(|| {
            crate::error::LauncherError::internal("The launcher couldn’t find its own folder.")
        })?,
        LocationTarget::Custom => loc::apart_from_personal(
            std::path::PathBuf::from(
                payload
                    .path
                    .as_deref()
                    .map(str::trim)
                    .filter(|p| !p.is_empty())
                    .ok_or_else(|| {
                        crate::error::LauncherError::invalid_input("Choose a folder.")
                    })?,
            ),
            &personal_folders(&app),
        ),
    };
    relocate(
        &app,
        &state,
        &location,
        current,
        config_dir,
        launcher_dir,
        payload.target,
        target,
        None,
    )
    .await
}

/// Copies the data to `target` (or switches to launcher data already there) while nothing
/// else runs, and records it for the next start. With `total`, reports the bytes copied
/// to the interface as `data-place://progress`.
#[allow(clippy::too_many_arguments)]
async fn relocate<R: Runtime>(
    app: &AppHandle<R>,
    state: &AppState,
    location: &Location,
    current: crate::location::DataLocation,
    config_dir: std::path::PathBuf,
    launcher_dir: Option<std::path::PathBuf>,
    kind: LocationTarget,
    target: std::path::PathBuf,
    total: Option<u64>,
) -> LauncherResult<crate::location::DataLocation> {
    use crate::location::{self as loc, LocationMode};
    loc::prepare(&current, &target)?;
    let (target_root, target_state) = loc::check_target(&current.path, &target)?;
    let reuse = target_state == loc::TargetState::LauncherData;
    let operation_id = uuid::Uuid::new_v4().to_string();
    let permit = state.activity().try_acquire(
        crate::storage::models::OperationKind::Relocate,
        None,
        operation_id,
    )?;
    state.announce_runs();
    state.console().info(if reuse {
        format!("Switching to the launcher data in {}", target.display())
    } else {
        format!(
            "Copying launcher data from {} to {}",
            current.path.display(),
            target.display()
        )
    });
    // What the statistics counted is sealed into batches before the copy: both folders
    // then hold the same batch ids, which the service takes once, never an open count
    // each folder would seal under ids of its own.
    if !reuse && let Some(stats) = app.try_state::<std::sync::Arc<crate::stats::Stats>>() {
        stats.seal(state);
    }
    let (from, to) = (current.path.clone(), target_root.path().to_path_buf());
    let progress_app = app.clone();
    let copied = tauri::async_runtime::spawn_blocking(move || {
        let report = |files: u64, bytes: u64| {
            if let Some(total) = total {
                let _ = tauri::Emitter::emit(
                    &progress_app,
                    "data-place://progress",
                    serde_json::json!({ "bytes": bytes.min(total), "total": total }),
                );
            }
            progress_app.state::<AppState>().console().info(format!(
                "Copied {files} files ({} MiB)",
                bytes / (1024 * 1024)
            ));
        };
        if reuse {
            return Ok(None);
        }
        // Nothing half-copied stays, and nothing that was there before goes.
        loc::copy_or_undo(&from, &to, &report).map(Some)
    })
    .await
    .map_err(|_| crate::error::LauncherError::internal("Copying stopped unexpectedly."));
    let result = copied.and_then(|r| r).and_then(|made| {
        let switched = match kind {
            LocationTarget::Portable => launcher_dir
                .as_deref()
                .ok_or_else(|| {
                    crate::error::LauncherError::internal(
                        "The launcher couldn’t find its own folder.",
                    )
                })
                .and_then(|dir| loc::write_marker(dir, state.settings().language.as_str())),
            LocationTarget::Default | LocationTarget::Custom => {
                // The pointer first: a marker removed without it would leave the
                // launcher on the default folder.
                let pointer = (kind == LocationTarget::Custom).then_some(target.as_path());
                loc::write_pointer(&config_dir, pointer).and_then(|()| {
                    match launcher_dir.as_deref() {
                        Some(dir) if current.mode == LocationMode::Portable => {
                            std::fs::remove_file(dir.join(loc::PORTABLE_MARKER)).map_err(|e| {
                                crate::error::LauncherError::from_io(
                                    &e,
                                    "Turning portable mode off",
                                )
                            })
                        }
                        _ => Ok(()),
                    }
                })
            }
        };
        // A copy the launcher will not switch to goes: a try again copies afresh.
        if switched.is_err()
            && let Some(made) = &made
        {
            made.undo();
        }
        switched
    });
    drop(permit);
    state.announce_runs();
    match result {
        Ok(()) => {
            // A record of an older copy is wrong once the player switches folders by
            // hand: the folder they leave, or come back to, may since hold newer games
            // than that copy, and "Free" must not offer to delete them.
            let _ = std::fs::remove_file(current.path.join(crate::data_place::MOVED_FROM_FILE));
            if reuse {
                let _ = std::fs::remove_file(target.join(crate::data_place::MOVED_FROM_FILE));
            }
            state
                .console()
                .info("Launcher data copied; the new folder is used from the next start");
            let mut guard = location
                .current
                .lock()
                .unwrap_or_else(std::sync::PoisonError::into_inner);
            if let Ok(found) = guard.as_mut() {
                found.pending_path = Some(target);
                found.pending_reused = reuse;
            }
            guard.clone()
        }
        Err(error) => {
            state.console().warn(format!(
                "Moving the launcher data failed: {}",
                error.message
            ));
            Err(error)
        }
    }
}

/// The data folder's statistics are counted once a run.
static DATA_PLACE_COUNTED: std::sync::atomic::AtomicBool =
    std::sync::atomic::AtomicBool::new(false);

/// Whether the data folder is in a cloud, on a network drive or read-only, and the old
/// copy a move to safety left.
#[tauri::command(async)]
pub fn get_data_place(
    state: State<'_, AppState>,
    location: State<'_, Location>,
) -> LauncherResult<crate::data_place::PlaceView> {
    let current = location.current()?;
    if current.pending_path.is_some() {
        return Ok(crate::data_place::PlaceView {
            risk: None,
            leftover: None,
        });
    }
    let view = crate::data_place::view(&current.path);
    if !DATA_PLACE_COUNTED.swap(true, std::sync::atomic::Ordering::Relaxed)
        && let Some(risk) = crate::data_place::risk_of(&current.path, true)
    {
        crate::stats::event(
            &state,
            crate::stats::Area::DataPlace,
            crate::data_place::stats_word(risk),
        );
    }
    Ok(view)
}

/// Why a folder picked for the data is a poor place for it, or `None`.
#[tauri::command(async)]
pub fn assess_data_folder(path: String) -> LauncherResult<Option<crate::data_place::RiskView>> {
    let path = std::path::PathBuf::from(path.trim());
    if path.as_os_str().len() > 4096 || !path.is_absolute() {
        return Err(crate::error::LauncherError::invalid_input(
            "Enter a full folder path.",
        ));
    }
    Ok(crate::data_place::risk_of(&path, false).map(|r| crate::data_place::RiskView::of(r, false)))
}

/// "Keep": the home screen no longer warns about this data folder.
#[tauri::command(async)]
pub fn keep_data_place(
    state: State<'_, AppState>,
    location: State<'_, Location>,
    request: MutationRequest<EmptyPayload>,
) -> LauncherResult<bool> {
    crate::state::ledger::validate_request_id(&request.request_id)?;
    let current = location.current()?;
    crate::data_place::keep(&current.path)?;
    crate::stats::event(&state, crate::stats::Area::DataPlace, "kept");
    Ok(true)
}

/// "Move": copies the data out of a cloud, network or read-only folder into the
/// per-user default folder (a fresh one beside it when the default holds older data),
/// records where it came from, and restarts the launcher to use it.
#[tauri::command]
pub async fn move_data_to_safety<R: Runtime>(
    app: AppHandle<R>,
    state: State<'_, AppState>,
    location: State<'_, Location>,
    request: MutationRequest<EmptyPayload>,
) -> LauncherResult<()> {
    use crate::error::{ErrorCode, LauncherError};
    use crate::location as loc;
    crate::state::ledger::validate_request_id(&request.request_id)?;
    let current = location.current()?;
    if current.pending_path.is_some() {
        return Err(LauncherError::invalid_input(
            "The data folder was already moved. Restart the launcher to use it.",
        ));
    }
    let Some(risk) = crate::data_place::risk_of(&current.path, true) else {
        return Err(LauncherError::invalid_input(
            "The launcher data is already in a safe folder.",
        ));
    };
    let config_dir = location
        .config_dir
        .clone()
        .ok_or_else(|| LauncherError::internal("Couldn’t find the system settings folder."))?;
    let default = current.default_path.clone();
    if crate::data_place::risk_of(&default, true).is_some() {
        return Err(LauncherError::new(
            ErrorCode::UnsupportedDataPath,
            "The default data folder isn’t safe either. Choose another folder in Settings.",
        ));
    }
    if default.parent().is_none() {
        return Err(LauncherError::internal(
            "The default data folder has no parent folder.",
        ));
    }
    // The default folder, or a fresh one beside it when it holds data from before (the
    // player's newer data must not give way to older data).
    let fresh = |p: &std::path::Path| loc::check_target(&current.path, p).ok();
    let (kind, target) = match fresh(&default) {
        Some((_, loc::TargetState::Empty)) => (LocationTarget::Default, default.clone()),
        _ => loc::beside_default(&default)
            .find(|p| {
                matches!(fresh(p), Some((_, loc::TargetState::Empty)))
                    && loc::prepare(&current, p).is_ok()
            })
            .map(|p| (LocationTarget::Custom, p))
            .ok_or_else(|| {
                LauncherError::invalid_input("Couldn’t find a free folder for the launcher’s data.")
            })?,
    };
    let from = current.path.clone();
    let total = tauri::async_runtime::spawn_blocking(move || crate::data_place::tree_size(&from))
        .await
        .unwrap_or(0);
    let room = std::fs::create_dir_all(&target)
        .ok()
        .and_then(|()| crate::download::available_space(&target));
    if let Some(free) = room
        && free < total.saturating_add(256 * 1024 * 1024)
    {
        let _ = std::fs::remove_dir(&target);
        return Err(LauncherError::templated(
            ErrorCode::DiskFull,
            "There isn’t enough free space to move this. You need {mib} MiB.",
            crate::error::params([(
                "mib",
                (total.saturating_add(256 * 1024 * 1024) / (1024 * 1024)).into(),
            )]),
        ));
    }
    let old = current.path.clone();
    let launcher_dir = loc::launcher_folder();
    match relocate(
        &app,
        &state,
        &location,
        current,
        config_dir,
        launcher_dir,
        kind,
        target.clone(),
        Some(total),
    )
    .await
    {
        Ok(_) => {
            let cloud = match risk {
                data_place::Risk::Cloud(cloud) => Some(cloud),
                _ => None,
            };
            // Only "Free" needs it; a failure leaves the old copy where it is.
            let _ = crate::data_place::record_moved_from(&target, &old, cloud, false);
            crate::stats::event(&state, crate::stats::Area::DataPlace, "moved");
            state
                .console()
                .info("Launcher data moved to a safe folder; restarting to use it");
            crate::update::staged::mark_start_shown(&target);
            app.restart();
        }
        Err(error) => {
            crate::stats::event(&state, crate::stats::Area::DataPlace, "move_failed");
            Err(error)
        }
    }
}

#[derive(Debug, Clone, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct FreeOldDataPayload {
    /// "Not now": forget the old copy without deleting it.
    pub forget: bool,
}

/// "Free N GB": deletes the old copy a move to safety left, answering the bytes
/// freed; "Not now" only forgets it.
#[tauri::command]
pub async fn free_old_data(
    state: State<'_, AppState>,
    location: State<'_, Location>,
    request: MutationRequest<FreeOldDataPayload>,
) -> LauncherResult<u64> {
    crate::state::ledger::validate_request_id(&request.request_id)?;
    let root = location.current()?.path;
    let forget = request.payload.forget;
    let freed =
        tauri::async_runtime::spawn_blocking(move || crate::data_place::free(&root, forget))
            .await
            .map_err(|_| {
                crate::error::LauncherError::internal("Couldn’t finish clearing the old folder.")
            })??;
    if !forget {
        crate::stats::event(&state, crate::stats::Area::DataPlace, "freed");
    }
    Ok(freed)
}

/// The system's folder dialog. Phones have none: the pick reads as
/// cancelled there, and the interface does not offer it.
fn pick_folder<R: Runtime>(
    dialog: tauri_plugin_dialog::FileDialogBuilder<R>,
) -> Option<tauri_plugin_dialog::FilePath> {
    #[cfg(desktop)]
    return dialog.blocking_pick_folder();
    #[cfg(mobile)]
    {
        drop(dialog);
        None
    }
}

/// Lets the user pick a folder for the launcher data; `None` when cancelled.
#[tauri::command]
pub async fn pick_data_folder<R: Runtime>(
    app: AppHandle<R>,
    title: Option<String>,
) -> LauncherResult<Option<String>> {
    use tauri_plugin_dialog::DialogExt;
    let title = window_title(title, "Choose a folder for the launcher data");
    let picked = tauri::async_runtime::spawn_blocking(move || {
        pick_folder(app.dialog().file().set_title(title))
    })
    .await
    .map_err(|_| crate::error::LauncherError::internal("Couldn’t open the folder picker."))?;
    Ok(picked
        .and_then(|p| p.into_path().ok())
        .and_then(|p| p.to_str().map(str::to_owned)))
}

/// The window is alive, and whether its page is visible: a shown window that stops
/// saying so is recorded as hung and reloaded (`watchdog`).
#[tauri::command(async)]
pub fn window_alive(visible: bool) {
    crate::watchdog::window_alive(visible);
}
/// An error in the window's code: written to the console and kept in
/// the launcher's failure records. Gives the record's ID, so the window's
/// "something broke" screen can offer to send it.
#[tauri::command(async)]
pub fn report_frontend_error(
    state: State<'_, AppState>,
    message: String,
    stack: Option<String>,
) -> Option<String> {
    let first: String = message
        .lines()
        .next()
        .unwrap_or_default()
        .chars()
        .take(300)
        .collect();
    state
        .console()
        .error(format!("Error in the window: {first}"));
    crate::journal::frontend_error(&message, stack.as_deref())
}

/// Longest error text kept in the launcher log for one shown error.
const SHOWN_MESSAGE_CHARS: usize = 500;
/// Details of one shown error kept in the launcher log.
const SHOWN_DETAILS: usize = 12;

/// One line of text for the launcher log: control characters become spaces.
fn log_text(text: &str, max: usize) -> String {
    text.chars()
        .take(max)
        .map(|c| if c.is_control() { ' ' } else { c })
        .collect()
}

/// An error the window showed to the player: its code, diagnostic ID, text
/// and safe details go to the launcher log, so a report or a review that
/// names the ID shows what happened.
#[tauri::command(async)]
pub fn note_shown_error(
    state: State<'_, AppState>,
    command: String,
    code: String,
    diagnostic_id: String,
    message: Option<String>,
    details: Option<std::collections::BTreeMap<String, serde_json::Value>>,
) {
    let plain = |s: &str| {
        !s.is_empty()
            && s.len() <= 64
            && s.bytes()
                .all(|b| b.is_ascii_alphanumeric() || matches!(b, b'_' | b'-'))
    };
    if !(plain(&command) && plain(&code) && plain(&diagnostic_id)) {
        return;
    }
    let mut line = format!("{command} failed: {code} (diagnostic {diagnostic_id})");
    if let Some(message) = message.filter(|m| !m.trim().is_empty()) {
        line.push_str(": ");
        line.push_str(&log_text(message.trim(), SHOWN_MESSAGE_CHARS));
    }
    let details: Vec<String> = details
        .unwrap_or_default()
        .into_iter()
        .filter(|(key, _)| plain(key) && key.len() <= 32)
        .filter_map(|(key, value)| {
            let value = match value {
                serde_json::Value::String(s) => s,
                serde_json::Value::Number(n) => n.to_string(),
                serde_json::Value::Bool(b) => b.to_string(),
                _ => return None,
            };
            Some(format!("{key}={}", log_text(&value, 200)))
        })
        .take(SHOWN_DETAILS)
        .collect();
    if !details.is_empty() {
        line.push_str(&format!(" [{}]", details.join(", ")));
    }
    state.console().warn(line);
}

/// The launcher's own failures, newest first, for the "send a report" offer
///
#[derive(Debug, Clone, serde::Serialize)]
#[serde(rename_all = "camelCase")]
pub struct FailureSummary {
    pub id: String,
    pub kind: crate::journal::FailureKind,
    pub at: chrono::DateTime<chrono::Utc>,
    pub version: String,
    pub message: String,
    /// Where a panic happened: a source file and line.
    pub place: Option<String>,
    pub reported: bool,
}

#[tauri::command(async)]
pub fn list_launcher_failures(state: State<'_, AppState>) -> Vec<FailureSummary> {
    let Some(root) = state.data_root() else {
        return Vec::new();
    };
    crate::journal::failures(&root.logs_dir())
        .into_iter()
        .map(|f| FailureSummary {
            message: f
                .message
                .lines()
                .next()
                .unwrap_or_default()
                .chars()
                .take(300)
                .collect(),
            id: f.id,
            kind: f.kind,
            at: f.at,
            version: f.version,
            place: f.place,
            // A restart of the computer is counted, never offered.
            reported: f.reported || f.quiet,
        })
        .collect()
}

/// The player chose not to send this failure; it is no longer offered.
#[tauri::command(async)]
pub fn dismiss_launcher_failure(state: State<'_, AppState>, id: String) -> LauncherResult<()> {
    let root = state.require_data_root()?;
    crate::journal::mark_reported(&root.logs_dir(), &id)
        .map_err(|e| crate::error::LauncherError::from_io(&e, "Saving the error record"))?;
    crate::stats::event(&state, crate::stats::Area::Report, "declined");
    Ok(())
}

/// What a crash report would send, scrubbed, for the player to read first.
#[tauri::command]
pub async fn preview_crash_report<R: Runtime>(
    app: AppHandle<R>,
    subject: crate::reports::Subject,
) -> LauncherResult<crate::reports::Preview> {
    tauri::async_runtime::spawn_blocking(move || {
        let home = app.path().home_dir().ok();
        let reports = app.state::<Arc<crate::reports::Reports>>();
        reports.preview(&app.state::<AppState>(), &subject, home.as_deref())
    })
    .await
    .map_err(|_| {
        crate::error::LauncherError::internal("Preparing the report stopped unexpectedly.")
    })?
}

/// What a log link would show, scrubbed, for the player to read first.
#[tauri::command]
pub async fn preview_log_share<R: Runtime>(
    app: AppHandle<R>,
    subject: crate::log_share::Subject,
) -> LauncherResult<crate::log_share::Preview> {
    tauri::async_runtime::spawn_blocking(move || {
        let home = app.path().home_dir().ok();
        let shares = app.state::<Arc<crate::log_share::LogShares>>();
        shares.preview(&app.state::<AppState>(), &subject, home.as_deref())
    })
    .await
    .map_err(|_| crate::error::LauncherError::internal("Preparing the log stopped unexpectedly."))?
}

/// "Make a link": sends the chosen file of a preview to crashlog.dev. The
/// crash's cause goes with it in the words the player saw.
#[tauri::command]
pub async fn create_log_share(
    state: State<'_, AppState>,
    shares: State<'_, Arc<crate::log_share::LogShares>>,
    preview_id: String,
    file: String,
    language: String,
    cause: Option<crate::log_share::CauseWords>,
) -> LauncherResult<crate::log_share::Link> {
    if preview_id.len() > 64 || file.len() > 200 || language.len() > 20 {
        return Err(crate::error::LauncherError::invalid_input(
            "That value isn’t valid.",
        ));
    }
    let shares = Arc::clone(&shares);
    shares
        .create(&state, &preview_id, &file, &language, cause)
        .await
}

/// The player's log links still alive (Settings → Privacy).
#[tauri::command]
pub fn list_log_shares(
    state: State<'_, AppState>,
    shares: State<'_, Arc<crate::log_share::LogShares>>,
) -> LauncherResult<Vec<crate::log_share::Link>> {
    shares.list(&state)
}

/// "Delete now".
#[tauri::command]
pub async fn delete_log_share(
    state: State<'_, AppState>,
    shares: State<'_, Arc<crate::log_share::LogShares>>,
    id: String,
) -> LauncherResult<()> {
    let shares = Arc::clone(&shares);
    shares.delete(&state, &id).await
}

/// Opens one of the player's own links in the browser; no other address.
#[tauri::command]
pub fn open_log_share<R: Runtime>(app: AppHandle<R>, id: String) -> LauncherResult<()> {
    use tauri_plugin_opener::OpenerExt;
    let url = app
        .state::<Arc<crate::log_share::LogShares>>()
        .url_of(&app.state::<AppState>(), &id)?;
    app.opener()
        .open_url(url.as_str(), None::<&str>)
        .map_err(|_| crate::error::LauncherError::internal("Couldn’t open your browser."))
}

/// Sends the files the player kept, with their note.
#[tauri::command]
pub async fn send_crash_report<R: Runtime>(
    app: AppHandle<R>,
    preview_id: String,
    files: Vec<String>,
    note: String,
) -> LauncherResult<crate::reports::Delivery> {
    let home = app.path().home_dir().ok();
    let reports = Arc::clone(&app.state::<Arc<crate::reports::Reports>>());
    reports
        .send(
            &app.state::<AppState>(),
            &preview_id,
            &files,
            &note,
            home.as_deref(),
        )
        .await
}

/// "Did this explanation help?" (stage 3), or the helper's answer
/// (`helper`).
#[tauri::command]
pub async fn send_explanation_feedback(
    state: State<'_, AppState>,
    reports: State<'_, Arc<crate::reports::Reports>>,
    kind: String,
    signature: String,
    helpful: bool,
    helper: Option<bool>,
) -> LauncherResult<()> {
    let plain = kind.len() <= 40 && kind.bytes().all(|b| b.is_ascii_lowercase() || b == b'_');
    if !plain || signature.len() > 300 {
        return Err(crate::error::LauncherError::invalid_input(
            "This answer isn’t valid.",
        ));
    }
    reports
        .feedback(&state, &kind, &signature, helpful, helper.unwrap_or(false))
        .await
}

/// The owner's known solution of this crash, when there is one: the
/// launcher downloads the whole list and looks for the crash in it here, so
/// nothing about the crash is sent for it.
#[tauri::command]
pub async fn crash_solution(
    state: State<'_, AppState>,
    instance_id: crate::storage::paths::InstanceId,
    kind: String,
    signature: String,
    language: String,
) -> LauncherResult<crate::reports::solutions::CrashSolution> {
    let plain = kind.len() <= 40 && kind.bytes().all(|b| b.is_ascii_lowercase() || b == b'_');
    let lang_ok = language.len() <= 16
        && language
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || b == b'-');
    if !plain || signature.is_empty() || signature.len() > 300 || !lang_ok {
        return Err(crate::error::LauncherError::invalid_input(
            "This crash doesn’t exist.",
        ));
    }
    let Some(root) = state.data_root() else {
        return Ok(crate::reports::solutions::CrashSolution::default());
    };
    let running = state.app_version().to_owned();
    let update = state.update();
    // Only an update the launcher can take now counts as reaching the fix.
    let offered = matches!(
        update.phase,
        crate::update::Phase::Available
            | crate::update::Phase::Downloading
            | crate::update::Phase::Ready
            | crate::update::Phase::Notice
    )
    .then_some(update.version)
    .flatten();
    let mods = state
        .instance(instance_id)
        .filter(|i| i.loader.is_some())
        .map(|_| root.game_dir(instance_id).join("mods"));
    let client =
        crate::net::PublicClient::new(crate::net::SourcePolicy::CrashReports, state.app_version())?;
    let lang = crate::i18n::tag(&language);
    let list =
        crate::reports::solutions::list(&client, &root, lang, chrono::Utc::now().timestamp()).await;
    tauri::async_runtime::spawn_blocking(move || crate::reports::solutions::CrashSolution {
        known: crate::reports::solutions::find(
            &list.solutions,
            &kind,
            &signature,
            lang,
            mods.as_deref(),
        ),
        fixed_in: crate::reports::solutions::fixed_in(
            &list.fixed,
            &kind,
            &signature,
            &running,
            offered.as_deref(),
        ),
        enough: list
            .enough
            .contains(&crate::reports::solutions::short_name(&kind, &signature)),
    })
    .await
    .map_err(|_| {
        crate::error::LauncherError::internal("The search for a solution was interrupted.")
    })
}

/// "Ask the helper" (stage 3): sends the error's lines of this run
/// and the installation's mod list to the crash helper, only on the player's
/// press, and checks its answer.
#[tauri::command]
pub async fn crash_ask<R: Runtime>(
    app: AppHandle<R>,
    instance_id: crate::storage::paths::InstanceId,
    run_id: String,
    kind: String,
    signature: String,
    language: String,
) -> LauncherResult<crate::reports::help::Helped> {
    use crate::reports::help;
    let signature_ok = signature.len() <= 300 && !signature.chars().any(char::is_control);
    let run = uuid::Uuid::parse_str(&run_id).ok();
    if !help::KINDS.contains(&kind.as_str()) || !signature_ok || run.is_none() {
        return Err(crate::error::LauncherError::invalid_input(
            "This crash doesn’t exist.",
        ));
    }
    // The launcher's language, its region or script kept: the helper answers in any of them.
    let lang = crate::i18n::tag(&language).to_owned();
    let (Some(run), Some(root)) = (run, app.state::<AppState>().data_root()) else {
        return Err(crate::error::LauncherError::invalid_input(
            "This crash doesn’t exist.",
        ));
    };
    let instance = app.state::<AppState>().instance(instance_id);
    let mods_dir = instance
        .as_ref()
        .filter(|i| i.loader.is_some())
        .map(|_| root.game_dir(instance_id).join("mods"));
    let home = app.path().home_dir().ok();
    let worker = app.clone();
    let (moddable, at) = (mods_dir.is_some(), root.clone());
    let question = tauri::async_runtime::spawn_blocking(move || {
        let state = worker.state::<AppState>();
        let cx = crate::reports::scrub_context(&state, &at, home.as_deref());
        let log = help::log_of(&at.run_logs(run), &cx);
        let mods = if moddable {
            help::mods_of(&at, instance_id)
        } else {
            Vec::new()
        };
        (log, mods)
    })
    .await
    .map_err(|_| {
        crate::error::LauncherError::internal("Couldn’t finish reading the crash report.")
    })?;
    let (log, mods) = question;
    if log.trim().is_empty() {
        return Ok(help::Helped::Report);
    }
    let question = help::Question {
        schema: help::SCHEMA,
        lang,
        kind,
        signature,
        log,
        mods,
        loader: instance
            .as_ref()
            .and_then(|i| i.loader.as_ref())
            .map(|l| crate::console::name(&l.kind))
            .unwrap_or_default(),
        game: instance
            .as_ref()
            .map(|i| i.version_id.chars().take(40).collect())
            .unwrap_or_default(),
        leaving: None,
    };
    // A launcher account with a confirmed email asks more a day.
    let state = app.state::<AppState>();
    let verified = state
        .accounts_file()
        .launcher_account
        .as_ref()
        .is_some_and(|a| a.email_verified);
    let token = if verified {
        launcher_account_of(&app)
            .access_token(&state)
            .await
            .ok()
            .map(|t| t.expose().to_owned())
    } else {
        None
    };
    let client =
        crate::net::PublicClient::new(crate::net::SourcePolicy::CrashReports, state.app_version())?;
    help::ask(&client, &question, token, mods_dir).await
}

fn reviews_of<R: Runtime>(app: &AppHandle<R>) -> Arc<crate::reviews::Reviews> {
    Arc::clone(&app.state::<Arc<crate::reviews::Reviews>>())
}

fn launcher_account_of<R: Runtime>(
    app: &AppHandle<R>,
) -> Arc<crate::launcher_account::LauncherAccount> {
    Arc::clone(&app.state::<Arc<crate::launcher_account::LauncherAccount>>())
}

/// The latest logs for a review, scrubbed, for the player to read
/// and pick from: of an installation, or of one game run.
#[tauri::command]
pub async fn reviews_logs<R: Runtime>(
    app: AppHandle<R>,
    instance_id: Option<String>,
    run_id: Option<String>,
) -> LauncherResult<crate::reviews::Found> {
    tauri::async_runtime::spawn_blocking(move || {
        let home = app.path().home_dir().ok();
        reviews_of(&app).logs(
            &app.state::<AppState>(),
            instance_id.as_deref(),
            run_id.as_deref(),
            home.as_deref(),
        )
    })
    .await
    .map_err(|_| crate::error::LauncherError::internal("Log collection stopped unexpectedly."))?
}

/// A text file the player attached to a review, scrubbed like the logs.
#[tauri::command]
pub async fn reviews_text_file<R: Runtime>(
    app: AppHandle<R>,
    name: String,
    text: String,
) -> LauncherResult<crate::reviews::Found> {
    if text.len() > 4 * crate::reviews::MAX_TEXT_BYTES || name.len() > 1024 {
        return Err(crate::error::LauncherError::invalid_input(
            "This file is too big to attach.",
        ));
    }
    tauri::async_runtime::spawn_blocking(move || {
        let home = app.path().home_dir().ok();
        reviews_of(&app).text_file(&app.state::<AppState>(), &name, &text, home.as_deref())
    })
    .await
    .map_err(|_| crate::error::LauncherError::internal("The file stopped loading unexpectedly."))?
}

/// A screenshot from the gallery for a review: scaled to 2560 pixels and
/// written again as PNG (nothing but pixels), base64.
#[tauri::command]
pub async fn reviews_screenshot<R: Runtime>(
    app: AppHandle<R>,
    instance_id: String,
    file: String,
) -> LauncherResult<String> {
    let id: crate::storage::paths::InstanceId = instance_id.parse().map_err(|_| {
        crate::error::LauncherError::invalid_input("This screenshot does not exist.")
    })?;
    blocking(app, move |state| {
        let shot = crate::gallery::shot(state, id, &file)?;
        let png = crate::gallery::make_thumbnail(shot.file, 2560)?;
        Ok(base64::Engine::encode(
            &base64::engine::general_purpose::STANDARD,
            png,
        ))
    })
    .await
}

/// Sends a review, or keeps it to send once the service can be reached.
#[tauri::command]
pub async fn reviews_send<R: Runtime>(
    app: AppHandle<R>,
    draft: crate::reviews::Draft,
) -> LauncherResult<crate::reviews::Delivery> {
    let home = app.path().home_dir().ok();
    let accounts = launcher_account_of(&app);
    reviews_of(&app)
        .send(&app.state::<AppState>(), &*accounts, draft, home.as_deref())
        .await
}

/// The player's reviews and the answers; `refresh` asks the service now.
#[tauri::command]
pub async fn reviews_mine<R: Runtime>(
    app: AppHandle<R>,
    refresh: bool,
) -> LauncherResult<crate::reviews::Mine> {
    let accounts = launcher_account_of(&app);
    reviews_of(&app)
        .mine(&app.state::<AppState>(), &*accounts, refresh)
        .await
}

/// Whether the launcher already has what the review just sent asks for; none also when
/// the service does not answer.
#[tauri::command]
pub async fn reviews_hint<R: Runtime>(app: AppHandle<R>) -> Option<crate::reviews::Hint> {
    reviews_of(&app).hint(&app.state::<AppState>()).await
}

/// The player saw the place shown under the sent review.
#[tauri::command]
pub async fn reviews_hints_seen<R: Runtime>(app: AppHandle<R>) -> LauncherResult<()> {
    reviews_of(&app).hints_seen(&app.state::<AppState>()).await
}

/// The player has read the answers to their reviews.
#[tauri::command]
pub async fn reviews_seen<R: Runtime>(app: AppHandle<R>) -> LauncherResult<()> {
    reviews_of(&app).seen(&app.state::<AppState>()).await
}

/// Deletes one of the player's reviews, on the service too.
#[tauri::command]
pub async fn reviews_delete<R: Runtime>(app: AppHandle<R>, id: i64) -> LauncherResult<()> {
    let accounts = launcher_account_of(&app);
    reviews_of(&app)
        .delete(&app.state::<AppState>(), &*accounts, id)
        .await
}

fn earn_of<R: Runtime>(app: &AppHandle<R>) -> Arc<crate::earn::Earn> {
    Arc::clone(&app.state::<Arc<crate::earn::Earn>>())
}

/// The creator program's rules and the player's cabinet; `refresh`
/// asks the service even when the last answer is fresh.
#[tauri::command]
pub async fn earn_view<R: Runtime>(app: AppHandle<R>, refresh: bool) -> crate::earn::EarnView {
    let accounts = launcher_account_of(&app);
    earn_of(&app)
        .view(&app.state::<AppState>(), &*accounts, refresh)
        .await
}

/// Joins the creator program with the version of the rules the player read.
#[tauri::command]
pub async fn earn_join<R: Runtime>(
    app: AppHandle<R>,
    terms: i64,
    adult: bool,
) -> crate::earn::Joined {
    let accounts = launcher_account_of(&app);
    earn_of(&app)
        .join(&app.state::<AppState>(), &*accounts, terms, adult)
        .await
}

/// Sends a video link to the creator program (stage 2).
#[tauri::command]
pub async fn earn_add_video<R: Runtime>(app: AppHandle<R>, url: String) -> crate::earn::VideoDone {
    let accounts = launcher_account_of(&app);
    earn_of(&app)
        .add_video(&app.state::<AppState>(), &*accounts, &url)
        .await
}

/// Asks for a new check of a video the player fixed.
#[tauri::command]
pub async fn earn_recheck<R: Runtime>(app: AppHandle<R>, id: i64) -> crate::earn::VideoDone {
    let accounts = launcher_account_of(&app);
    earn_of(&app)
        .recheck(&app.state::<AppState>(), &*accounts, id)
        .await
}

/// Opens one of the player's videos on its platform.
#[tauri::command(async)]
pub fn earn_open_video<R: Runtime>(
    app: AppHandle<R>,
    platform: String,
    url: String,
) -> LauncherResult<()> {
    use tauri_plugin_opener::OpenerExt;
    if !crate::earn::video_url(&platform, &url) {
        return Err(crate::error::LauncherError::new(
            crate::error::ErrorCode::PermissionDenied,
            "This isn’t a supported video link.",
        ));
    }
    let url = external::check_allowed(&url)?;
    app.opener()
        .open_url(url.as_str(), None::<&str>)
        .map_err(|_| crate::error::LauncherError::internal("Couldn’t open your browser."))
}

/// Asks the creator program for a payout in a coin (stage 3).
#[tauri::command]
pub async fn earn_payout<R: Runtime>(
    app: AppHandle<R>,
    rail: String,
    address: String,
    memo: String,
    amount_micro: i64,
) -> crate::earn::PayoutDone {
    let accounts = launcher_account_of(&app);
    earn_of(&app)
        .payout(
            &app.state::<AppState>(),
            &*accounts,
            &rail,
            &address,
            &memo,
            amount_micro,
        )
        .await
}

/// Cancels a payout no one has started sending.
#[tauri::command]
pub async fn earn_cancel_payout<R: Runtime>(app: AppHandle<R>, id: i64) -> crate::earn::PayoutDone {
    let accounts = launcher_account_of(&app);
    earn_of(&app)
        .cancel_payout(&app.state::<AppState>(), &*accounts, id)
        .await
}

/// Opens a payout's transaction on its network's explorer.
#[tauri::command(async)]
pub fn earn_open_tx<R: Runtime>(app: AppHandle<R>, url: String) -> LauncherResult<()> {
    use tauri_plugin_opener::OpenerExt;
    if !crate::earn::any_tx_url(&url) {
        return Err(crate::error::LauncherError::new(
            crate::error::ErrorCode::PermissionDenied,
            "This isn’t a supported transaction link.",
        ));
    }
    let url = external::check_allowed(&url)?;
    app.opener()
        .open_url(url.as_str(), None::<&str>)
        .map_err(|_| crate::error::LauncherError::internal("Couldn’t open your browser."))
}

/// Looks for a launcher update now.
#[tauri::command]
pub async fn check_for_update<R: Runtime>(app: AppHandle<R>) -> crate::update::UpdateView {
    let updates = Arc::clone(&app.state::<Arc<crate::update::Updates>>());
    updates.check(&app, true).await;
    crate::update::refresh_skins_mod(&app.state::<AppState>(), true).await;
    app.state::<AppState>().update()
}

/// Downloads the offered update (notify mode, metered connection).
#[tauri::command]
pub async fn download_update<R: Runtime>(app: AppHandle<R>) -> crate::update::UpdateView {
    let updates = Arc::clone(&app.state::<Arc<crate::update::Updates>>());
    updates.download(&app).await;
    app.state::<AppState>().update()
}

/// What an update stopped by a full disk still waits for; with room, it goes on.
#[tauri::command]
pub async fn update_space<R: Runtime>(
    app: AppHandle<R>,
) -> LauncherResult<Option<crate::update::space::UpdateSpace>> {
    let updates = Arc::clone(&app.state::<Arc<crate::update::Updates>>());
    let handle = app.clone();
    blocking(app, move |_| Ok(updates.room_again(&handle))).await
}

/// Installs the downloaded update and starts the new version. Off the main
/// thread: Windows' installer takes many seconds to start and then ends this
/// process, which the watchdog took for a hung launcher.
#[tauri::command(async)]
pub fn restart_to_update<R: Runtime>(app: AppHandle<R>) -> LauncherResult<()> {
    let updates = Arc::clone(&app.state::<Arc<crate::update::Updates>>());
    updates.restart_now(&app)
}

/// "What's new" was read.
#[tauri::command(async)]
pub fn dismiss_whats_new(state: State<'_, AppState>) {
    crate::update::Updates::dismiss_whats_new(&state);
}

/// "Faster" in Downloads: what downloads now goes at full speed although the
/// game runs. Whether it was slowed.
#[tauri::command(async)]
pub fn faster_downloads(state: State<'_, AppState>) -> bool {
    let lifted = crate::download::quiet::shared().boost();
    if lifted {
        state
            .console()
            .info("Downloads: full speed while the game runs");
        crate::stats::event(&state, crate::stats::Area::Quiet, "faster");
    }
    lifted
}

/// Where this launcher runs from when it should be moved into «Applications»
/// (macOS): its disk image or a translocated copy; elsewhere nothing.
#[tauri::command(async)]
pub fn app_place() -> Option<crate::app_place::Place> {
    crate::app_place::place()
}

/// "Move and open": puts the launcher into «Applications» (or finds it
/// there), and on success quits so that one opens.
#[tauri::command(async)]
pub fn move_to_applications<R: Runtime>(app: AppHandle<R>) -> crate::app_place::Moved {
    #[cfg(target_os = "macos")]
    {
        use crate::app_place::Moved;
        let state = app.state::<AppState>();
        let busy = state.current_run().is_some() || state.activity().is_busy();
        let moved = crate::app_place::move_to_applications(busy);
        if moved == Moved::Opening {
            state
                .console()
                .info("Moved to Applications: opening it there");
            let handle = app.clone();
            // The answer reaches the window first.
            std::thread::spawn(move || {
                std::thread::sleep(std::time::Duration::from_millis(300));
                handle.state::<LifecycleController>().set_quit_intent();
                handle.exit(0);
            });
        }
        moved
    }
    #[cfg(not(target_os = "macos"))]
    {
        let _ = app;
        crate::app_place::Moved::NotMisplaced
    }
}

/// The AppImage's places on Linux, with the launcher's name and description for
/// the menu entry.
fn app_menu_places<R: Runtime>(
    app: &AppHandle<R>,
) -> Option<(crate::app_menu::Places, String, String)> {
    let config = app.path().app_config_dir().ok()?;
    let places = crate::app_menu::places(config)?;
    let name = app.package_info().name.clone();
    let language = app.state::<AppState>().settings().language;
    let comment = crate::i18n::t(language.as_str(), "packaging.desktopComment").to_owned();
    Some((places, name, comment))
}

/// The screenshot the game's [To a friend] asked the friends window for, once.
#[tauri::command]
pub fn game_shot_take<R: Runtime>(app: AppHandle<R>) -> Option<crate::gallery::game::ForFriend> {
    app.state::<crate::gallery::game::GameShots>().take()
}

/// Whether the game's menu asked for "Invite friends" just now, once.
#[tauri::command]
pub fn game_invite_take<R: Runtime>(app: AppHandle<R>) -> bool {
    app.state::<crate::gallery::game::GameShots>()
        .take_invite(std::time::Instant::now())
}

/// The website link that waits for the interface, once. On a phone a server's
/// page on our site or an invite that opened the app comes first; a short name in it is asked
/// for the server's number.
#[tauri::command]
pub async fn site_link_take<R: Runtime>(app: AppHandle<R>) -> Option<crate::site_link::SiteLink> {
    if let Some(text) = crate::launch::wanted_site().await {
        let link = match crate::site_link::play_name(&text) {
            Some(name) => {
                let monitor = Arc::clone(&app.state::<Arc<crate::monitor::Monitor>>());
                match monitor.number_of(name).await {
                    Some(number) => crate::site_link::with_number(&text, name, &number),
                    None => None,
                }
            }
            None => crate::site_link::parse(&text),
        };
        if let Some(link) = link {
            app.state::<crate::site_link::SiteLinks>()
                .offer(link, std::time::Instant::now());
        }
    }
    let link = app.state::<crate::site_link::SiteLinks>().take();
    if link
        .as_ref()
        .is_some_and(crate::site_link::SiteLink::is_invite)
        && let Some(dir) = crate::setup_choices::folder(&app)
    {
        crate::setup_choices::invite_taken(&dir);
    }
    link
}

/// Whether to offer the application menu entry (Linux AppImage): `ask` when
/// there is none and this AppImage was not declined; also follows a moved AppImage.
#[tauri::command(async)]
pub fn app_menu<R: Runtime>(app: AppHandle<R>) -> Option<crate::app_menu::Offer> {
    let (places, name, comment) = app_menu_places(&app)?;
    crate::app_menu::offer(&places, &name, &comment)
}

/// "Add": puts the AppImage into the application menu.
#[tauri::command(async)]
pub fn add_to_app_menu<R: Runtime>(app: AppHandle<R>) -> crate::app_menu::Added {
    let Some((places, name, comment)) = app_menu_places(&app) else {
        return crate::app_menu::Added::Failed;
    };
    let added = crate::app_menu::add(&places, &name, &comment);
    if added == crate::app_menu::Added::Added {
        app.state::<AppState>()
            .console()
            .info("Added the AppImage to the application menu");
    }
    added
}

/// "Don't ask": this AppImage is not offered again.
#[tauri::command(async)]
pub fn decline_app_menu<R: Runtime>(app: AppHandle<R>) {
    if let Some((places, _, _)) = app_menu_places(&app) {
        let _ = crate::app_menu::decline(&places);
    }
}

/// The interface has shown: this start of a new version can count as good.
#[tauri::command(async)]
pub fn interface_ready<R: Runtime>(app: AppHandle<R>) {
    app.state::<Arc<crate::update::Updates>>()
        .interface_shown(&app);
}

/// Opens the launcher account's sign-in window on `screen`: `login` or
/// `register`.
#[tauri::command]
pub fn launcher_account_open<R: Runtime>(
    app: AppHandle<R>,
    screen: String,
    title: Option<String>,
    theme: Option<String>,
) {
    let account = Arc::clone(&app.state::<Arc<crate::launcher_account::LauncherAccount>>());
    let handle = app.clone();
    let fallback = if screen == "register" {
        "Launcher account: create"
    } else {
        "Launcher account: sign in"
    };
    let title = window_title(title, fallback);
    // Only a look of the one shape goes on; anything else opens the pages in
    // their own look.
    let look = theme
        .as_deref()
        .and_then(crate::launcher_account::PageLook::parse);
    // The tickets of this device's kept keys first: the pages offer
    // this device as the way back when the email is lost. Then the window,
    // queued, never inline: this command runs on the main thread, where a new
    // window would stay empty and hang on Windows.
    tauri::async_runtime::spawn(async move {
        let known = if screen == "login" {
            account.tickets().await
        } else {
            String::new()
        };
        let app = handle.clone();
        crate::lifecycle::queue_on_main_thread(&app, move || {
            account.open(&handle, &screen, &title, look, &known)
        });
    });
}

/// Stops waiting for the sign-in in the account's window or the browser.
#[tauri::command]
pub async fn launcher_account_cancel<R: Runtime>(app: AppHandle<R>) {
    app.state::<Arc<crate::launcher_account::LauncherAccount>>()
        .cancel_sign_in(&app);
}

/// Starts a sign-in to the launcher account from a phone: the code and its
/// QR code, for the window that asked only.
#[tauri::command]
pub async fn launcher_account_phone_begin<R: Runtime>(
    app: AppHandle<R>,
) -> Result<crate::launcher_account::PhoneCode, crate::launcher_account::AccountProblem> {
    let account = Arc::clone(&app.state::<Arc<crate::launcher_account::LauncherAccount>>());
    account.begin_phone(&app).await
}

/// Stops a sign-in from a phone: its window closed.
#[tauri::command]
pub async fn launcher_account_phone_cancel<R: Runtime>(app: AppHandle<R>, operation_id: String) {
    if operation_id.len() > 64 {
        return;
    }
    let account = Arc::clone(&app.state::<Arc<crate::launcher_account::LauncherAccount>>());
    account.cancel_phone(&app.state::<AppState>(), &operation_id);
}

#[tauri::command]
pub async fn launcher_account_sign_out<R: Runtime>(app: AppHandle<R>, forget: Option<bool>) {
    let account = Arc::clone(&app.state::<Arc<crate::launcher_account::LauncherAccount>>());
    account
        .sign_out(&app.state::<AppState>(), forget == Some(true))
        .await;
    crate::launcher_account::account_left(&app).await;
}

/// Debug builds only: the phone lab signs in its test account with a refresh token
/// it got with the lab's key.
#[cfg(debug_assertions)]
#[tauri::command]
pub async fn lab_launcher_sign_in<R: Runtime>(
    app: AppHandle<R>,
    refresh: String,
) -> Option<crate::launcher_account::AccountProblem> {
    let account = Arc::clone(&app.state::<Arc<crate::launcher_account::LauncherAccount>>());
    let problem = account
        .lab_sign_in(&app.state::<AppState>(), &refresh)
        .await
        .err();
    if problem.is_none() {
        friends(&app).wake();
    }
    problem
}

/// Changes the nick; what went wrong comes back as a problem code.
#[tauri::command]
pub async fn launcher_account_set_nick<R: Runtime>(
    app: AppHandle<R>,
    nick: String,
) -> Option<crate::launcher_account::AccountProblem> {
    if nick.len() > 64 {
        return Some(crate::launcher_account::AccountProblem::NickInvalid);
    }
    let account = Arc::clone(&app.state::<Arc<crate::launcher_account::LauncherAccount>>());
    account
        .set_nick(&app.state::<AppState>(), nick.trim())
        .await
        .err()
}

/// The launcher account's own address, shown while it is put right.
#[tauri::command]
pub async fn launcher_account_email<R: Runtime>(
    app: AppHandle<R>,
) -> Result<crate::launcher_account::AccountEmail, crate::launcher_account::AccountProblem> {
    let account = Arc::clone(&app.state::<Arc<crate::launcher_account::LauncherAccount>>());
    account.email(&app.state::<AppState>()).await
}

/// Puts a new address on the launcher account (one typed wrong at
/// registration): without the password first, then with it when the service
/// wants it (`password_needed`). What went wrong comes back as a problem code.
#[tauri::command]
pub async fn launcher_account_set_email<R: Runtime>(
    app: AppHandle<R>,
    email: String,
    password: String,
) -> Option<crate::launcher_account::AccountProblem> {
    if email.len() > 1024 {
        return Some(crate::launcher_account::AccountProblem::EmailInvalid);
    }
    let account = Arc::clone(&app.state::<Arc<crate::launcher_account::LauncherAccount>>());
    let problem = account
        .set_email(&app.state::<AppState>(), &email, &password)
        .await
        .err();
    if problem.is_none() {
        friends(&app).wake();
    }
    problem
}

/// Reads the account from the server again (after the player confirmed the
/// email in a browser); friends tries again with the fresh token. Whether the
/// email is confirmed now, or what went wrong.
#[tauri::command]
pub async fn launcher_account_recheck<R: Runtime>(
    app: AppHandle<R>,
) -> Result<bool, crate::launcher_account::AccountProblem> {
    let account = Arc::clone(&app.state::<Arc<crate::launcher_account::LauncherAccount>>());
    let result = account.recheck(&app.state::<AppState>()).await;
    friends(&app).wake();
    result
}

/// "Account protection" of the launcher account.
#[tauri::command]
pub async fn account_safety<R: Runtime>(
    app: AppHandle<R>,
) -> Result<crate::launcher_account::SafetyView, crate::launcher_account::AccountProblem> {
    let account = Arc::clone(&app.state::<Arc<crate::launcher_account::LauncherAccount>>());
    account.safety(&app.state::<AppState>()).await
}

#[tauri::command]
pub async fn account_safety_adult_email<R: Runtime>(
    app: AppHandle<R>,
    email: String,
    password: String,
) -> Result<crate::launcher_account::SafetyView, crate::launcher_account::AccountProblem> {
    let account = Arc::clone(&app.state::<Arc<crate::launcher_account::LauncherAccount>>());
    account
        .safety_adult(&app.state::<AppState>(), email.trim(), &password)
        .await
}

#[tauri::command]
pub async fn account_safety_remove_adult<R: Runtime>(
    app: AppHandle<R>,
    password: String,
) -> Result<crate::launcher_account::SafetyView, crate::launcher_account::AccountProblem> {
    let account = Arc::clone(&app.state::<Arc<crate::launcher_account::LauncherAccount>>());
    account
        .safety_remove_adult(&app.state::<AppState>(), &password)
        .await
}

/// Forgets a device of the account: its launcher can no longer bring it back.
#[tauri::command]
pub async fn account_safety_forget_device<R: Runtime>(
    app: AppHandle<R>,
    id: String,
) -> Result<crate::launcher_account::SafetyView, crate::launcher_account::AccountProblem> {
    let account = Arc::clone(&app.state::<Arc<crate::launcher_account::LauncherAccount>>());
    account
        .safety_forget_device(&app.state::<AppState>(), &id)
        .await
}

/// "It's not me": stops a recovery of the account waiting to finish.
#[tauri::command]
pub async fn account_safety_stop_recovery<R: Runtime>(
    app: AppHandle<R>,
    id: String,
) -> Result<crate::launcher_account::SafetyView, crate::launcher_account::AccountProblem> {
    let account = Arc::clone(&app.state::<Arc<crate::launcher_account::LauncherAccount>>());
    account
        .safety_stop_recovery(&app.state::<AppState>(), &id)
        .await
}

#[tauri::command]
pub async fn account_safety_new_code<R: Runtime>(
    app: AppHandle<R>,
    password: String,
) -> Result<String, crate::launcher_account::AccountProblem> {
    let account = Arc::clone(&app.state::<Arc<crate::launcher_account::LauncherAccount>>());
    account
        .safety_new_code(&app.state::<AppState>(), &password)
        .await
}

/// Saves the picture of the recovery code the page drew (base64 of a PNG, without the
/// `data:` prefix) where the player picks, or shares it on a phone. The code
/// never passes through here as text. `Ok(None)` when the dialog was closed.
#[tauri::command]
pub async fn account_safety_save_code<R: Runtime>(
    app: AppHandle<R>,
    data: String,
    title: Option<String>,
    share: Option<bool>,
) -> Result<Option<String>, crate::launcher_account::AccountProblem> {
    use crate::launcher_account::AccountProblem;
    let png = tauri::async_runtime::spawn_blocking(move || crate::skins::picture(&data))
        .await
        .map_err(|_| AccountProblem::NotSaved)?
        .map_err(|_| AccountProblem::NotSaved)?;
    let title = window_title(title, "Save the recovery code");
    save_png(&app, png, "recovery-code", title, share.unwrap_or(false))
        .await
        .map_err(|_| AccountProblem::NotSaved)
}

/// Opens the account's security hub (2FA, passkeys, connected sign-in methods,
/// protection settings) on our server in the system browser.
#[tauri::command]
pub async fn account_safety_open_security<R: Runtime>(
    app: AppHandle<R>,
    section: Option<String>,
    look: Option<String>,
) -> Result<(), crate::launcher_account::AccountProblem> {
    use crate::launcher_account::{AccountProblem, LauncherAccount, PageLook};
    use tauri_plugin_opener::OpenerExt;

    let lang = app
        .state::<AppState>()
        .settings()
        .language
        .as_str()
        .to_owned();
    let look = look.as_deref().and_then(PageLook::parse);
    let url = LauncherAccount::security_url(section.as_deref(), &lang, look.as_ref())?;
    app.opener()
        .open_url(url.as_str(), None::<&str>)
        .map_err(|_| AccountProblem::Server)
}

#[tauri::command]
pub async fn launcher_account_resend_confirmation<R: Runtime>(
    app: AppHandle<R>,
) -> Option<crate::launcher_account::AccountProblem> {
    let account = Arc::clone(&app.state::<Arc<crate::launcher_account::LauncherAccount>>());
    account
        .resend_confirmation(&app.state::<AppState>())
        .await
        .err()
}

/// Saves what the account service and friends keep about the launcher
/// account as one JSON file where the player chooses. `Ok(None)` when the
/// save dialog was closed; else the file's name.
#[tauri::command]
pub async fn launcher_account_export<R: Runtime>(
    app: AppHandle<R>,
    title: Option<String>,
) -> Result<Option<String>, crate::launcher_account::AccountProblem> {
    use crate::launcher_account::AccountProblem;
    let account = Arc::clone(&app.state::<Arc<crate::launcher_account::LauncherAccount>>());
    let state = app.state::<AppState>();
    let nick = state
        .accounts_file()
        .launcher_account
        .map(|a| a.nick)
        .unwrap_or_default();
    let mut data = serde_json::json!({
        "exported": chrono::Utc::now().to_rfc3339(),
        "account": account.export(&state).await?,
    });
    // A service may be down; what the others keep still comes.
    let account_sync = Arc::clone(&app.state::<Arc<crate::account_sync::service::AccountSync>>());
    let (
        friends_data,
        worlds_data,
        mods_data,
        reviews_data,
        earn_data,
        skins_data,
        sync_data,
        monitor_data,
        cabinet_data,
    ) = tokio::join!(
        async { friends(&app).export(&app).await.ok() },
        async { worlds(&app).client.export().await.ok() },
        async { mods(&app).client.export(&app).await.ok() },
        async { reviews_of(&app).export(&state, account.as_ref()).await },
        async { earn_of(&app).export(&state, account.as_ref()).await },
        async { skins(&app).export(&app).await },
        async { account_sync.export(&app).await },
        async { monitor_writes(&app).export(&state, account.as_ref()).await },
        async { account.export_cabinet(&state).await },
    );
    for (name, value) in [
        ("friends", friends_data),
        ("worlds", worlds_data),
        ("mods", mods_data),
        ("reviews", reviews_data),
        ("earn", earn_data),
        ("skins", skins_data),
        ("sync", sync_data),
        ("monitor", monitor_data),
        ("cabinet", cabinet_data),
    ] {
        data[name] = value.unwrap_or(serde_json::Value::Null);
    }
    let title = window_title(title, "Save my launcher account data");
    let name = format!(
        "launcher-account-{nick}-{}.json",
        chrono::Utc::now().format("%Y%m%d")
    );
    let filter = crate::file_dialog::Filter {
        name: "JSON",
        extensions: &["json"],
    };
    let target = crate::file_dialog::save_file(&app, title, name, filter)
        .await
        .map_err(|_| AccountProblem::NotSaved)?;
    let Some(target) = target else {
        return Ok(None);
    };
    let text = serde_json::to_vec_pretty(&data).map_err(|_| AccountProblem::NotSaved)?;
    std::fs::write(target.path(), text).map_err(|_| AccountProblem::NotSaved)?;
    let saved = target
        .finish()
        .await
        .map_err(|_| AccountProblem::NotSaved)?;
    state
        .console()
        .info("Launcher account: the data export was saved");
    Ok(saved)
}

// Friends and chats. What went wrong comes back as a problem code.

fn friends<R: Runtime>(app: &AppHandle<R>) -> Arc<crate::friends::Friends> {
    Arc::clone(&app.state::<Arc<crate::friends::Friends>>())
}

type FriendsResult<T> = Result<T, crate::friends::FriendsProblem>;

#[tauri::command]
pub fn friends_state<R: Runtime>(app: AppHandle<R>) -> crate::friends::FriendsView {
    friends(&app).view()
}

#[tauri::command]
pub async fn friends_request<R: Runtime>(app: AppHandle<R>, nick: String) -> FriendsResult<String> {
    if nick.len() > 64 {
        return Err(crate::friends::FriendsProblem::Invalid);
    }
    friends(&app).request(&app, nick.trim()).await
}

/// The player's own invite link with its numbers and the messengers to send it
/// through; `renew` changes it.
#[tauri::command]
pub async fn friends_invite<R: Runtime>(
    app: AppHandle<R>,
    renew: bool,
) -> FriendsResult<crate::friends::invite::Invite> {
    let language = app
        .state::<AppState>()
        .settings()
        .language
        .as_str()
        .to_owned();
    friends(&app).invite(&app, renew, &language).await
}

/// Who invites by a code the player came with.
#[tauri::command]
pub async fn friends_invite_look<R: Runtime>(
    app: AppHandle<R>,
    code: String,
) -> FriendsResult<crate::friends::invite::Host> {
    friends(&app).invite_look(&app, &code).await
}

/// "Add as a friend" in the question of [`friends_invite_look`].
#[tauri::command]
pub async fn friends_invite_join<R: Runtime>(app: AppHandle<R>, code: String) -> FriendsResult<()> {
    friends(&app).invite_join(&app, &code).await
}

/// Opens a messenger's own page with the invite written, or a phone's share sheet when
/// no messenger is named. `text` is what the player reads as the message.
#[tauri::command(async)]
pub fn friends_invite_send<R: Runtime>(
    app: AppHandle<R>,
    code: String,
    text: String,
    place: Option<crate::friends::invite::Place>,
) -> FriendsResult<()> {
    crate::friends::invite::send(&app, &code, &text, place)
}

#[tauri::command]
pub async fn friends_act<R: Runtime>(
    app: AppHandle<R>,
    action: String,
    id: String,
) -> FriendsResult<()> {
    friends(&app).act(&app, &action, &id).await
}

#[tauri::command]
pub async fn friends_open_direct<R: Runtime>(
    app: AppHandle<R>,
    id: String,
) -> FriendsResult<String> {
    if uuid::Uuid::parse_str(&id).is_err() {
        return Err(crate::friends::FriendsProblem::Invalid);
    }
    friends(&app).open_direct(&app, &id).await
}

#[tauri::command]
pub async fn friends_create_group<R: Runtime>(
    app: AppHandle<R>,
    name: String,
    members: Vec<String>,
) -> FriendsResult<String> {
    if name.len() > 200 || members.len() > 20 {
        return Err(crate::friends::FriendsProblem::Invalid);
    }
    friends(&app).create_group(&app, &name, &members).await
}

#[tauri::command]
pub async fn friends_change_room<R: Runtime>(
    app: AppHandle<R>,
    room: String,
    action: String,
    value: String,
) -> FriendsResult<()> {
    if value.len() > 200 {
        return Err(crate::friends::FriendsProblem::Invalid);
    }
    friends(&app)
        .change_room(&app, &room, &action, &value)
        .await
}

#[tauri::command]
pub async fn friends_messages<R: Runtime>(
    app: AppHandle<R>,
    room: String,
    before: Option<i64>,
) -> FriendsResult<Vec<crate::friends::ChatMessage>> {
    friends(&app).messages(&app, &room, before).await
}

#[tauri::command]
pub async fn friends_send<R: Runtime>(
    app: AppHandle<R>,
    room: String,
    body: String,
    reply_to: Option<i64>,
) -> FriendsResult<crate::friends::ChatMessage> {
    friends(&app).send(&app, &room, &body, reply_to).await
}

#[tauri::command]
pub async fn friends_read<R: Runtime>(
    app: AppHandle<R>,
    room: String,
    upto: i64,
) -> FriendsResult<()> {
    friends(&app).read(&app, &room, upto).await
}

/// Declines every friend request waiting for the account.
#[tauri::command]
pub async fn friends_decline_all<R: Runtime>(app: AppHandle<R>) -> FriendsResult<()> {
    friends(&app).decline_all(&app).await
}

/// Reports a waiting friend request as spam.
#[tauri::command]
pub async fn friends_report_request<R: Runtime>(
    app: AppHandle<R>,
    id: String,
) -> FriendsResult<()> {
    friends(&app).report_request(&app, &id).await
}

/// Shows or hides the account's online status from its friends.
#[tauri::command]
pub async fn friends_set_visible<R: Runtime>(
    app: AppHandle<R>,
    visible: bool,
) -> FriendsResult<()> {
    friends(&app).set_visible(&app, visible).await
}

/// Sets the account's presence mode ("online", "dnd", or "invisible").
#[tauri::command]
pub async fn friends_set_status<R: Runtime>(
    app: AppHandle<R>,
    status: String,
) -> FriendsResult<()> {
    friends(&app).set_status(&app, &status).await
}

#[tauri::command]
pub async fn friends_report<R: Runtime>(
    app: AppHandle<R>,
    message: i64,
    reason: String,
) -> FriendsResult<()> {
    friends(&app).report(&app, message, &reason).await
}

// Fenek, the AI helper, as a contact in Friends. The conversation stays in the
// interface on this device; these only ask, report and open a help page.

type FenekResult<T> = Result<T, crate::fenek::FenekProblem>;

/// Whether Fenek answers now.
#[tauri::command]
pub async fn fenek_status<R: Runtime>(app: AppHandle<R>) -> FenekResult<bool> {
    crate::fenek::status(&friends(&app), &app).await
}

/// Asks Fenek, with the conversation's latest turns: the answer, checked.
#[tauri::command]
pub async fn fenek_ask<R: Runtime>(
    app: AppHandle<R>,
    text: String,
    lang: String,
    earlier: Vec<crate::fenek::FenekTurn>,
) -> FenekResult<crate::fenek::FenekAnswer> {
    if text.len() > 8 * 1024 || lang.len() > 32 || earlier.len() > 200 {
        return Err(crate::fenek::FenekProblem::Invalid);
    }
    if let Some(state) = app.try_state::<AppState>() {
        crate::stats::event(&state, crate::stats::Area::Fenek, "asked");
    }
    let latest = &earlier[earlier.len().saturating_sub(crate::fenek::MAX_TURNS * 2)..];
    crate::fenek::ask(&friends(&app), &app, &text, &lang, latest).await
}

/// Reports one of Fenek's answers to the team, with the question before it and what was
/// wrong.
#[tauri::command]
pub async fn fenek_report<R: Runtime>(
    app: AppHandle<R>,
    question: String,
    answer: crate::fenek::FenekAnswer,
    reason: String,
    lang: String,
) -> FenekResult<()> {
    if question.len() > 8 * 1024 || answer.text.len() > 8 * 1024 || lang.len() > 64 {
        return Err(crate::fenek::FenekProblem::Invalid);
    }
    let result =
        crate::fenek::report(&friends(&app), &app, &question, &answer, &reason, &lang).await;
    if result.is_ok()
        && let Some(state) = app.try_state::<AppState>()
    {
        crate::stats::event(&state, crate::stats::Area::Fenek, "report");
    }
    result
}

/// Sends one question Fenek could not answer to the help's list, on the
/// player's press.
#[tauri::command]
pub async fn fenek_suggest<R: Runtime>(
    app: AppHandle<R>,
    question: String,
    lang: String,
) -> FenekResult<()> {
    if question.len() > 8 * 1024 || lang.len() > 64 {
        return Err(crate::fenek::FenekProblem::Invalid);
    }
    let result = crate::fenek::suggest(&friends(&app), &app, &question, &lang).await;
    if result.is_ok()
        && let Some(state) = app.try_state::<AppState>()
    {
        crate::stats::event(&state, crate::stats::Area::Fenek, "suggest");
    }
    result
}

/// The player saw the team's replies to their complaints written up to `at`.
#[tauri::command]
pub async fn fenek_replies_seen<R: Runtime>(app: AppHandle<R>, at: i64) -> FenekResult<()> {
    crate::fenek::replies_seen(&friends(&app), &app, at).await
}

/// The way to the launcher's screen one of Fenek's answers shows, and the part to ring
/// there; None for one the launcher does not show (`help_guide`).
#[tauri::command]
pub fn fenek_show_way(shot: crate::help_guide::Shot) -> Option<crate::help_guide::Way> {
    crate::help_guide::way(&shot)
}

/// Opens a help page of our site that one of Fenek's answers named.
#[tauri::command(async)]
pub fn fenek_open_help<R: Runtime>(app: AppHandle<R>, path: String) -> LauncherResult<()> {
    use tauri_plugin_opener::OpenerExt;
    let url = crate::fenek::help_url(&path)
        .ok_or_else(|| crate::error::LauncherError::internal("Couldn’t open your browser."))?;
    let opened = app
        .opener()
        .open_url(url.as_str(), None::<&str>)
        .map_err(|_| crate::error::LauncherError::internal("Couldn’t open your browser."));
    if opened.is_ok()
        && let Some(state) = app.try_state::<AppState>()
    {
        crate::stats::event(&state, crate::stats::Area::Fenek, "help");
    }
    opened
}

// Screenshots to friends ("Screenshot to a friend", variant A). The picture goes
// launcher to launcher; the interface only ever sees the copy the core made.

fn shots<R: Runtime>(app: &AppHandle<R>) -> Arc<crate::shots::service::Shots> {
    Arc::clone(&app.state::<Arc<crate::shots::service::Shots>>())
}

type ShotResult<T> = Result<T, crate::shots::ShotProblem>;

/// Sends a screenshot from the gallery to a chat: the message, as the chat
/// shows it.
#[tauri::command]
pub async fn shot_send<R: Runtime>(
    app: AppHandle<R>,
    room: String,
    instance_id: String,
    file: String,
) -> ShotResult<crate::friends::ChatMessage> {
    let id: crate::storage::paths::InstanceId = instance_id
        .parse()
        .map_err(|_| crate::shots::ShotProblem::Invalid)?;
    let message = shots(&app).send(&app, &room, id, &file).await?;
    // From the game when its [To a friend] opened the friends window for this shot.
    let from = app
        .try_state::<crate::gallery::game::GameShots>()
        .map_or(crate::stats::ShotFrom::Gallery, |game| {
            game.sent_from(id, &file, std::time::Instant::now())
        });
    crate::stats::screenshot(&app.state::<AppState>(), crate::stats::ShotStep::Sent, from);
    Ok(message)
}

/// Fetches a friend's screenshot, unless it is here already.
#[tauri::command]
pub async fn shot_fetch<R: Runtime>(
    app: AppHandle<R>,
    message: i64,
) -> ShotResult<crate::shots::service::Fetched> {
    shots(&app).fetch(&app, message).await
}

/// A received screenshot as the core made it again, as a `data:` URL.
#[tauri::command]
pub async fn shot_picture<R: Runtime>(app: AppHandle<R>, message: i64) -> ShotResult<String> {
    let path =
        crate::shots::service::received(&app, message).ok_or(crate::shots::ShotProblem::Invalid)?;
    let bytes = tokio::fs::read(&path)
        .await
        .map_err(|_| crate::shots::ShotProblem::Invalid)?;
    if bytes.len() as u64 > crate::shots::MAX_BYTES * 4 {
        return Err(crate::shots::ShotProblem::Unreadable);
    }
    Ok(format!(
        "data:image/png;base64,{}",
        base64::Engine::encode(&base64::engine::general_purpose::STANDARD, bytes)
    ))
}

/// Puts a received screenshot on the clipboard ("Copy"): the copy the
/// core made, never the bytes that came.
#[tauri::command]
pub async fn shot_copy<R: Runtime>(app: AppHandle<R>, message: i64) -> ShotResult<()> {
    let source = crate::shots::service::received(&app, message)
        .filter(|p| p.is_file())
        .ok_or(crate::shots::ShotProblem::Invalid)?;
    tauri::async_runtime::spawn_blocking(move || {
        let opened = std::fs::File::open(&source)
            .map_err(|e| crate::error::LauncherError::from_io(&e, "Reading a screenshot"))?;
        let (width, height, rgba) = crate::gallery::rgba(opened)?;
        crate::clipboard::put_image(width, height, rgba)
    })
    .await
    .map_err(|_| crate::shots::ShotProblem::Server)?
    .map_err(|_| crate::shots::ShotProblem::Unreadable)
}

/// Reports a screenshot in a chat to the owner, with this launcher's copy
/// of the picture.
#[tauri::command]
pub async fn shot_report<R: Runtime>(
    app: AppHandle<R>,
    message: i64,
    reason: String,
) -> ShotResult<()> {
    shots(&app).report(&app, message, &reason).await
}

/// Saves a received screenshot where the player picks; nothing is saved
/// otherwise. The file's name, when saved.
#[tauri::command]
pub async fn shot_save<R: Runtime>(
    app: AppHandle<R>,
    message: i64,
    title: Option<String>,
    share: Option<bool>,
) -> ShotResult<Option<String>> {
    let source = crate::shots::service::received(&app, message)
        .filter(|p| p.is_file())
        .ok_or(crate::shots::ShotProblem::Invalid)?;
    let title = window_title(title, "Save the screenshot");
    let name = format!(
        "screenshot-{}.png",
        chrono::Utc::now().format("%Y-%m-%d_%H.%M.%S")
    );
    let target =
        crate::file_dialog::save_or_share(&app, title, name, PNG_FILTER, share.unwrap_or(false))
            .await
            .map_err(|_| crate::shots::ShotProblem::Server)?;
    let Some(target) = target else {
        return Ok(None);
    };
    tokio::fs::copy(&source, target.path())
        .await
        .map_err(|_| crate::shots::ShotProblem::Server)?;
    target
        .finish()
        .await
        .map_err(|_| crate::shots::ShotProblem::Server)
}

// Voice calls with friends. The sound runs in the core; the
// interface hears how the call stands in `voice://state`.

pub const VOICE_EVENT: &str = "voice://state";

fn voice<R: Runtime>(app: &AppHandle<R>) -> Arc<crate::voice::call::Voice> {
    Arc::clone(&app.state::<Arc<crate::voice::call::Voice>>())
}

fn voice_tell<R: Runtime>(app: &AppHandle<R>) -> crate::voice::call::Tell {
    let app = app.clone();
    Arc::new(move |state| {
        crate::tray::note_call(state.room.is_some());
        let _ = tauri::Emitter::emit(&app, VOICE_EVENT, state);
    })
}

type VoiceResult<T> = Result<T, crate::voice::call::VoiceProblem>;

/// The microphones and speakers there are now.
#[tauri::command]
pub async fn voice_devices() -> crate::voice::device::Devices {
    tokio::task::spawn_blocking(crate::voice::device::list)
        .await
        .unwrap_or_default()
}

/// How the call (or the microphone check) stands now.
#[tauri::command]
pub fn voice_state<R: Runtime>(app: AppHandle<R>) -> crate::voice::call::VoiceState {
    voice(&app).state()
}

/// The calls going on in the account's rooms, as the server shows them.
#[tauri::command]
pub fn voice_calls<R: Runtime>(app: AppHandle<R>) -> Vec<serde_json::Value> {
    friends(&app).calls()
}

/// Starts the room's call or sits in it (taking a ringing call is sitting
/// in it). Any other call or the microphone check ends first.
#[tauri::command]
pub async fn voice_join<R: Runtime>(app: AppHandle<R>, room: String) -> VoiceResult<()> {
    use crate::voice::call::VoiceProblem;
    if uuid::Uuid::parse_str(&room).is_err() {
        return Err(VoiceProblem::Invalid);
    }
    let (friends, voice) = (friends(&app), voice(&app));
    let result = join_call(&app, &friends, &voice, room).await;
    let state = app.state::<AppState>();
    match result {
        Ok(()) => crate::stats::event(&state, crate::stats::Area::Voice, "started"),
        Err(problem) => {
            crate::stats::event(&state, crate::stats::Area::VoiceProblem, &problem.word())
        }
    }
    result
}

async fn join_call<R: Runtime>(
    app: &AppHandle<R>,
    friends: &crate::friends::Friends,
    voice: &crate::voice::call::Voice,
    room: String,
) -> VoiceResult<()> {
    use crate::voice::call::{CallEnd, Setup, Voice, VoiceProblem, key_text};
    let app = app.clone();
    let me = friends.me().ok_or(VoiceProblem::SignedOut)?;
    voice.stop_for(CallEnd::Switched).await;
    let setup = Setup::of(&app.state::<AppState>().settings().voice);
    let endpoint = Voice::endpoint(setup.relay_only).await?;
    let key = key_text(endpoint.id());
    let call = match friends.join_call(&app, &room, &key).await {
        Ok(call) => call,
        Err(problem) => {
            endpoint.close().await;
            return Err(problem.into());
        }
    };
    let started = voice
        .start_call(
            room.clone(),
            endpoint,
            Voice::relay_addr(),
            setup,
            true,
            voice_tell(&app),
        )
        .await;
    if let Err(problem) = started {
        let _ = friends.leave_call(&app, &room).await;
        return Err(problem);
    }
    voice.on_call(&room, Some(&call), &me).await;
    // A friend who joined or left while the devices opened came as an event
    // the call could not take yet: take the newest view, when it is one made
    // after this join.
    if let Some(latest) = friends.call_of(&room)
        && crate::voice::call::seated_with(&latest, &me, &key)
    {
        voice.on_call(&room, Some(&latest), &me).await;
    }
    Ok(())
}

/// Leaves the room's call, or turns down one that rings.
#[tauri::command]
pub async fn voice_leave<R: Runtime>(app: AppHandle<R>, room: String) -> VoiceResult<()> {
    let voice = voice(&app);
    if voice.room().await.as_deref() == Some(room.as_str()) {
        voice.stop().await;
    }
    friends(&app).leave_call(&app, &room).await?;
    Ok(())
}

/// Turns the microphone or the friends' sound off or on.
#[tauri::command]
pub async fn voice_set<R: Runtime>(app: AppHandle<R>, muted: Option<bool>, deafened: Option<bool>) {
    let voice = voice(&app);
    if let Some(muted) = muted {
        voice.set_muted(muted).await;
    }
    if let Some(deafened) = deafened {
        voice.set_deafened(deafened).await;
    }
}

/// The push-to-talk key went down or up.
#[tauri::command]
pub async fn voice_hold<R: Runtime>(app: AppHandle<R>, held: bool) {
    voice(&app).hold(held);
}

/// One friend's volume in this call, in percent (0 to 200).
#[tauri::command]
pub async fn voice_peer_volume<R: Runtime>(
    app: AppHandle<R>,
    id: String,
    volume: u32,
) -> VoiceResult<()> {
    if id.len() > 64 || volume > 200 {
        return Err(crate::voice::call::VoiceProblem::Invalid);
    }
    voice(&app)
        .set_peer_volume(&id, volume as f32 / 100.0)
        .await;
    Ok(())
}

/// Starts or ends the microphone check; not during a call.
#[tauri::command]
pub async fn voice_test<R: Runtime>(app: AppHandle<R>, on: bool) -> VoiceResult<()> {
    let voice = voice(&app);
    if voice.room().await.is_some() {
        return Err(crate::voice::call::VoiceProblem::Invalid);
    }
    if !on {
        voice.stop().await;
        return Ok(());
    }
    let setup = crate::voice::call::Setup::of(&app.state::<AppState>().settings().voice);
    voice.start_test(setup, voice_tell(&app)).await
}

// The launcher account's skin and cape. What went wrong comes back as
// a problem code. The interface never names a file: it picks one in the
// dialog or sends the bytes of one dropped on it, and uploads what was picked
// for a kind.

fn skins<R: Runtime>(app: &AppHandle<R>) -> Arc<crate::skins::Skins> {
    Arc::clone(&app.state::<Arc<crate::skins::Skins>>())
}

type SkinsResult<T> = Result<T, crate::skins::SkinsProblem>;

/// What the account wears.
#[tauri::command]
pub async fn skins_mine<R: Runtime>(app: AppHandle<R>) -> SkinsResult<crate::skins::Wardrobe> {
    skins(&app).mine(&app).await
}

/// A worn texture by its hash, as a `data:` URL for the preview.
#[tauri::command]
pub async fn skins_texture<R: Runtime>(app: AppHandle<R>, hash: String) -> SkinsResult<String> {
    skins(&app).texture(&hash).await
}

/// The cosmetics' catalog: anyone may look.
#[tauri::command]
pub async fn skins_decor_catalog<R: Runtime>(
    app: AppHandle<R>,
) -> SkinsResult<crate::skins::decor::DecorCatalog> {
    skins(&app).decor_catalog().await
}

/// A cosmetic's picture for its card, as a `data:` URL.
#[tauri::command]
pub async fn skins_decor_preview<R: Runtime>(
    app: AppHandle<R>,
    hash: String,
) -> SkinsResult<String> {
    skins(&app).decor_preview(&hash).await
}

/// A cosmetic's model, for the stage.
#[tauri::command]
pub async fn skins_decor_model<R: Runtime>(
    app: AppHandle<R>,
    hash: String,
) -> SkinsResult<serde_json::Value> {
    skins(&app).decor_model(&hash).await
}

/// A cosmetic's texture as a `data:` URL, coloured for the skin on the stage.
#[tauri::command]
pub async fn skins_decor_texture<R: Runtime>(
    app: AppHandle<R>,
    id: String,
    skin: Option<String>,
) -> SkinsResult<String> {
    skins(&app).decor_texture(&id, skin.as_deref()).await
}

/// The cosmetics the account wears, and those opened for it.
#[tauri::command]
pub async fn skins_decor_mine<R: Runtime>(
    app: AppHandle<R>,
) -> SkinsResult<crate::skins::decor::DecorMine> {
    skins(&app).decor_mine(&app).await
}

/// Wears these cosmetics and nothing else, and these trophies when given.
#[tauri::command]
pub async fn skins_decor_wear<R: Runtime>(
    app: AppHandle<R>,
    ids: Vec<String>,
    trophies: Option<Vec<crate::skins::decor::Trophy>>,
) -> SkinsResult<crate::skins::decor::DecorMine> {
    skins(&app)
        .decor_wear(&app, &ids, trophies.as_deref())
        .await
}

/// Other players' heads by nick, for friends, rooms and chats: a square PNG
/// as a `data:` URL each, or none.
#[tauri::command]
pub async fn skins_heads<R: Runtime>(
    app: AppHandle<R>,
    nicks: Vec<String>,
) -> SkinsResult<std::collections::BTreeMap<String, Option<String>>> {
    if nicks.len() > crate::skins::MAX_HEAD_NICKS {
        return Err(crate::skins::SkinsProblem::Invalid);
    }
    skins(&app).heads(&nicks).await
}

/// The heads of the Microsoft accounts signed in on this computer, by
/// profile ID: the skin Mojang serves for each, or none (the default skin).
#[tauri::command]
pub async fn skins_microsoft_heads<R: Runtime>(
    app: AppHandle<R>,
) -> SkinsResult<std::collections::BTreeMap<String, Option<String>>> {
    let ids: Vec<String> = app
        .state::<AppState>()
        .accounts_file()
        .accounts
        .into_iter()
        .map(|a| a.profile_id)
        .collect();
    Ok(skins(&app).microsoft_heads(&ids).await)
}

/// Takes the skin or cape another player wears, by nick, as a picked one to
/// try on and upload.
#[tauri::command]
pub async fn skins_by_nick<R: Runtime>(
    app: AppHandle<R>,
    kind: crate::skins::Kind,
    nick: String,
) -> SkinsResult<crate::skins::PickedView> {
    let picked = skins(&app).by_nick(kind, &nick).await?;
    skin_event(&app, "by_nick");
    Ok(picked)
}

/// A word of `usage::SKINS` (stage 4); never which skin or whose.
fn skin_event<R: Runtime>(app: &AppHandle<R>, word: &str) {
    crate::stats::event(&app.state::<AppState>(), crate::stats::Area::Skin, word);
}

/// Picks a picture for the skin or cape in the native dialog and gives it back
/// as it is: the page fixes what it can (fixFile.ts) and hands it to
/// `skins_take`, which checks it. `Ok(None)` when the dialog was closed.
#[tauri::command]
pub async fn skins_pick<R: Runtime>(
    app: AppHandle<R>,
    kind: crate::skins::Kind,
    title: Option<String>,
) -> SkinsResult<Option<crate::skins::PickedFile>> {
    use crate::file_dialog::FileProblem;
    use crate::skins::SkinsProblem;
    let fallback = match kind {
        crate::skins::Kind::Skin => "Choose a skin (PNG, GIF, APNG, JPEG, WebP or BMP)",
        crate::skins::Kind::Cape => "Choose a cape (PNG, GIF, APNG, JPEG, WebP or BMP)",
    };
    let title = window_title(title, fallback);
    let filter = crate::file_dialog::Filter {
        name: "PNG, GIF, APNG, JPEG, WebP, BMP",
        extensions: &["png", "gif", "apng", "jpg", "jpeg", "webp", "bmp"],
    };
    let limit = crate::skins_import::IMPORT_MAX_BYTES as u64;
    let picked = crate::file_dialog::pick_file(&app, title, filter, limit)
        .await
        .map_err(|problem| match problem {
            FileProblem::TooLarge => SkinsProblem::TooLarge,
            _ => SkinsProblem::Unreadable,
        })?;
    let Some(picked) = picked else {
        return Ok(None);
    };
    let (path, _copy) = picked.into_parts();
    crate::skins::read_picked(path).await.map(Some)
}

/// Checks a file dropped on the page as a picked one: its name and its bytes
/// as base64 (the window takes no drops itself, so no path ever comes).
#[tauri::command]
pub async fn skins_take<R: Runtime>(
    app: AppHandle<R>,
    kind: crate::skins::Kind,
    name: String,
    data: String,
    based_on: Option<String>,
) -> SkinsResult<crate::skins::PickedView> {
    use crate::skins::SkinsProblem;
    use base64::Engine as _;
    if name.len() > crate::skins::DROPPED_NAME_BYTES {
        return Err(SkinsProblem::Invalid);
    }
    if data.len() > crate::skins::base64_len(crate::skins_import::IMPORT_MAX_BYTES) {
        return Err(SkinsProblem::TooLarge);
    }
    let bytes = base64::engine::general_purpose::STANDARD
        .decode(data.as_bytes())
        .map_err(|_| SkinsProblem::BadPng)?;
    drop(data);
    skins(&app)
        .take(kind, &name, bytes, based_on.as_deref())
        .await
}

// "Create" (stage 3): recipes drawn here, without a model.

/// Four recipes from nothing, for "Random".
#[tauri::command]
pub fn skins_create_random() -> Vec<skin_recipe::skin::Recipe> {
    crate::skins_create::random(crate::skins_create::seed())
}

/// Four recipes like this one, for "Similar".
#[tauri::command]
pub fn skins_create_similar(
    recipe: skin_recipe::skin::Recipe,
) -> SkinsResult<Vec<skin_recipe::skin::Recipe>> {
    recipe
        .check()
        .map_err(|_| crate::skins::SkinsProblem::Invalid)?;
    Ok(skin_recipe::make::similar(
        &recipe,
        crate::skins_create::seed(),
    ))
}

/// A recipe drawn, for a card or the fitting room.
#[tauri::command]
pub async fn skins_create_draw(
    recipe: skin_recipe::skin::Recipe,
) -> SkinsResult<crate::skins_create::Drawn> {
    tauri::async_runtime::spawn_blocking(move || crate::skins_create::draw(&recipe))
        .await
        .map_err(|_| crate::skins::SkinsProblem::Invalid)?
}

/// A recipe drawn at the size and with the animation the player picked, for
/// the fitting room (stage 5).
#[tauri::command]
pub async fn skins_create_finish(
    recipe: skin_recipe::skin::Recipe,
    finish: crate::skins_create::Finish,
) -> SkinsResult<crate::skins_create::Finished> {
    tauri::async_runtime::spawn_blocking(move || crate::skins_create::finished(&recipe, &finish))
        .await
        .map_err(|_| crate::skins::SkinsProblem::Invalid)?
}

/// Every choice of a part, each drawn into the recipe, for "By parts".
#[tauri::command]
pub async fn skins_create_choices(
    recipe: skin_recipe::skin::Recipe,
    field: String,
) -> SkinsResult<Vec<crate::skins_create::PartChoice>> {
    tauri::async_runtime::spawn_blocking(move || crate::skins_create::choices(&recipe, &field))
        .await
        .map_err(|_| crate::skins::SkinsProblem::Invalid)?
}

/// A recipe drawn and kept as the picked skin, to wear or keep as an
/// ordinary upload (`skins_upload`, `skins_keep`).
#[tauri::command]
pub async fn skins_create_take<R: Runtime>(
    app: AppHandle<R>,
    recipe: skin_recipe::skin::Recipe,
    title: String,
    finish: Option<crate::skins_create::Finish>,
) -> SkinsResult<crate::skins::PickedView> {
    if title.len() > crate::skins_create::TITLE_MAX_BYTES {
        return Err(crate::skins::SkinsProblem::Invalid);
    }
    let title = crate::skins_create::title(&title);
    let (imported, slim, own) = tauri::async_runtime::spawn_blocking(move || {
        let finish = finish.unwrap_or_default();
        let (imported, slim) = crate::skins_create::picked(&recipe, &finish)?;
        Ok::<_, crate::skins::SkinsProblem>((
            imported,
            slim,
            crate::skins_create::OwnRecipe::of(recipe, &finish),
        ))
    })
    .await
    .map_err(|_| crate::skins::SkinsProblem::Invalid)??;
    Ok(skins(&app).keep_drawn(title, imported, slim, own))
}

/// Four random cape recipes from nothing.
#[tauri::command]
pub fn skins_create_cape_random() -> Vec<skin_recipe::cape::Recipe> {
    crate::skins_create::cape_random(crate::skins_create::seed())
}

/// Four cape recipes like this one, for "Similar".
#[tauri::command]
pub fn skins_create_cape_similar(
    recipe: skin_recipe::cape::Recipe,
) -> SkinsResult<Vec<skin_recipe::cape::Recipe>> {
    crate::skins_create::cape_similar(&recipe, crate::skins_create::seed())
}

/// A matching cape recipe for a skin recipe.
#[tauri::command]
pub fn skins_create_cape_for_skin(
    recipe: skin_recipe::skin::Recipe,
) -> SkinsResult<skin_recipe::cape::Recipe> {
    crate::skins_create::cape_for_skin(&recipe, crate::skins_create::seed())
}

/// A cape recipe drawn at its optional size and animation, for cards or the fitting room.
#[tauri::command]
pub async fn skins_create_cape_draw(
    recipe: skin_recipe::cape::Recipe,
    finish: Option<crate::skins_create::CapeFinish>,
) -> SkinsResult<crate::skins_create::DrawnCape> {
    tauri::async_runtime::spawn_blocking(move || {
        crate::skins_create::cape_draw(&recipe, finish.as_ref())
    })
    .await
    .map_err(|_| crate::skins::SkinsProblem::Invalid)?
}

/// Every choice of a cape part drawn static into the recipe, for "By parts".
#[tauri::command]
pub async fn skins_create_cape_choices(
    recipe: skin_recipe::cape::Recipe,
    field: String,
) -> SkinsResult<Vec<crate::skins_create::PartChoice>> {
    tauri::async_runtime::spawn_blocking(move || crate::skins_create::cape_choices(&recipe, &field))
        .await
        .map_err(|_| crate::skins::SkinsProblem::Invalid)?
}

/// A cape recipe drawn and kept as the picked cape, ready for `skins_upload` or `skins_keep`.
#[tauri::command]
pub async fn skins_create_cape_take<R: Runtime>(
    app: AppHandle<R>,
    recipe: skin_recipe::cape::Recipe,
    title: String,
    finish: Option<crate::skins_create::CapeFinish>,
) -> SkinsResult<crate::skins::PickedView> {
    if title.len() > crate::skins_create::TITLE_MAX_BYTES {
        return Err(crate::skins::SkinsProblem::Invalid);
    }
    let title = crate::skins_create::title(&title);
    let (imported, own) = tauri::async_runtime::spawn_blocking(move || {
        let (imported, effective, size) =
            crate::skins_create::cape_picked(&recipe, finish.as_ref())?;
        Ok::<_, crate::skins::SkinsProblem>((
            imported,
            crate::skins_create::OwnRecipe::of_cape(effective, size),
        ))
    })
    .await
    .map_err(|_| crate::skins::SkinsProblem::Invalid)??;
    Ok(skins(&app).keep_drawn_cape(title, imported, own))
}

/// Whether words are taken now and from this account, and how many are
/// left today (stage 3).
#[tauri::command]
pub async fn skins_create_state<R: Runtime>(
    app: AppHandle<R>,
) -> SkinsResult<crate::skins_create::CreateState> {
    let (status, value) = skins(&app).create_call(&app, None, "/v1/me/create").await?;
    crate::skins_create::state_of(status, &value)
}

/// "Come up with 4 variants": the player's words to the skins service, checked
/// here first; the ask to follow, or why not now.
#[tauri::command]
pub async fn skins_create_ask<R: Runtime>(
    app: AppHandle<R>,
    words: crate::skins_create::Words,
) -> SkinsResult<crate::skins_create::Asked> {
    let body = crate::skins_create::ask_body(&words)?;
    let (status, value) = skins(&app)
        .create_call(&app, Some(body), "/v1/me/create")
        .await?;
    crate::skins_create::asked_of(status, &value)
}

/// Where an ask is: the skins made, each checked again here, when done.
#[tauri::command]
pub async fn skins_create_result<R: Runtime>(
    app: AppHandle<R>,
    id: String,
) -> SkinsResult<crate::skins_create::Outcome> {
    if !crate::skins_create::is_ask_id(&id) {
        return Err(crate::skins::SkinsProblem::Invalid);
    }
    let (status, value) = skins(&app)
        .create_call(&app, None, &format!("/v1/me/create/{id}"))
        .await?;
    crate::skins_create::outcome_of(status, &value)
}

/// Uploads the PNG picked for `kind`: a skin with its model, an animation
/// with one frame duration or one per frame.
#[tauri::command]
pub async fn skins_upload<R: Runtime>(
    app: AppHandle<R>,
    kind: crate::skins::Kind,
    slim: bool,
    frame_ms: Option<Vec<u32>>,
) -> SkinsResult<crate::skins::Wardrobe> {
    if frame_ms
        .as_ref()
        .is_some_and(|list| list.len() > crate::skins::MAX_FRAMES as usize)
    {
        return Err(crate::skins::SkinsProblem::BadFrameMs);
    }
    let wardrobe = skins(&app)
        .upload(&app, kind, slim, frame_ms.as_deref())
        .await?;
    app.state::<AppState>().console().info(format!(
        "Launcher account: the {} was uploaded",
        kind.as_str()
    ));
    skin_event(
        &app,
        match kind {
            crate::skins::Kind::Skin => "skin_uploaded",
            crate::skins::Kind::Cape => "cape_uploaded",
        },
    );
    if frame_ms.is_some() {
        skin_event(&app, "animated");
    }
    Ok(wardrobe)
}

/// The account's wardrobe: what it wears, keeps and may keep.
#[tauri::command]
pub async fn skins_wardrobe<R: Runtime>(app: AppHandle<R>) -> SkinsResult<crate::skins::Closet> {
    skins(&app).closet(&app).await
}

/// Uploads the PNG picked for `kind` into the wardrobe without wearing it,
/// as `skins_upload` does, with a name (up to 32 characters; empty lets the
/// interface name it).
#[tauri::command]
pub async fn skins_keep<R: Runtime>(
    app: AppHandle<R>,
    kind: crate::skins::Kind,
    slim: bool,
    frame_ms: Option<Vec<u32>>,
    name: String,
) -> SkinsResult<crate::skins::Closet> {
    if frame_ms
        .as_ref()
        .is_some_and(|list| list.len() > crate::skins::MAX_FRAMES as usize)
    {
        return Err(crate::skins::SkinsProblem::BadFrameMs);
    }
    let closet = skins(&app)
        .keep_picked(&app, kind, slim, frame_ms.as_deref(), &name)
        .await?;
    app.state::<AppState>().console().info(format!(
        "Launcher account: the {} was kept in the wardrobe",
        kind.as_str()
    ));
    skin_event(&app, "kept");
    Ok(closet)
}

/// Keeps what is worn, renames, marks, removes or puts on a wardrobe item
/// or set; the wardrobe as it is then.
#[tauri::command]
pub async fn skins_wardrobe_change<R: Runtime>(
    app: AppHandle<R>,
    change: crate::skins::WardrobeChange,
) -> SkinsResult<crate::skins::Closet> {
    let closet = skins(&app).change(&app, &change).await?;
    app.state::<AppState>()
        .console()
        .info(format!("Launcher account: wardrobe {}", change.word()));
    if matches!(
        change,
        crate::skins::WardrobeChange::Wear { .. }
            | crate::skins::WardrobeChange::CatalogWear { .. }
    ) {
        skin_event(&app, "wore");
    }
    Ok(closet)
}

/// A page of the catalog: the shown skins or capes, newest first.
#[tauri::command]
pub async fn skins_catalog<R: Runtime>(
    app: AppHandle<R>,
    query: crate::skins::CatalogQuery,
) -> SkinsResult<crate::skins::CatalogPage> {
    skins(&app).catalog(&query).await
}

/// What the account sent to the catalog, after sending a wardrobe
/// item or set, or taking one back, when that is asked.
#[tauri::command]
pub async fn skins_catalog_mine<R: Runtime>(
    app: AppHandle<R>,
    change: Option<crate::skins::CatalogMineChange>,
) -> SkinsResult<Vec<crate::skins::SentEntry>> {
    skins(&app).catalog_mine(&app, change.as_ref()).await
}

/// Reports a shown catalog entry of someone else's.
#[tauri::command]
pub async fn skins_catalog_report<R: Runtime>(
    app: AppHandle<R>,
    id: String,
    reason: String,
) -> SkinsResult<()> {
    skins(&app).catalog_report(&app, &id, &reason).await
}

/// Takes the skin or cape off.
#[tauri::command]
pub async fn skins_remove<R: Runtime>(
    app: AppHandle<R>,
    kind: crate::skins::Kind,
) -> SkinsResult<crate::skins::Wardrobe> {
    let wardrobe = skins(&app).remove(&app, kind).await?;
    app.state::<AppState>().console().info(format!(
        "Launcher account: the {} was removed",
        kind.as_str()
    ));
    skin_event(&app, "removed");
    Ok(wardrobe)
}

/// Reports the skin or cape another player is seen in. The console
/// says only that one was reported, never whose.
#[tauri::command]
pub async fn skins_report<R: Runtime>(
    app: AppHandle<R>,
    kind: crate::skins::Kind,
    nick: String,
) -> SkinsResult<()> {
    skins(&app).report(&app, kind, &nick).await?;
    app.state::<AppState>().console().info(format!(
        "Launcher account: a player's {} was reported",
        kind.as_str()
    ));
    Ok(())
}

/// Saves a picture of the character the page drew (a PNG as base64, without
/// the `data:` prefix) where the player chooses. `Ok(None)` when the save
/// dialog was closed; else the file's name.
#[tauri::command]
pub async fn skins_save_picture<R: Runtime>(
    app: AppHandle<R>,
    data: String,
    name: String,
    title: Option<String>,
    share: Option<bool>,
) -> SkinsResult<Option<String>> {
    if name.len() > crate::skins::DROPPED_NAME_BYTES {
        return Err(crate::skins::SkinsProblem::Invalid);
    }
    let png = tauri::async_runtime::spawn_blocking(move || crate::skins::picture(&data))
        .await
        .map_err(|_| crate::skins::SkinsProblem::Invalid)??;
    let title = window_title(title, "Save a picture of the skin");
    let saved = save_png(&app, png, &name, title, share.unwrap_or(false)).await?;
    if saved.is_some() {
        app.state::<AppState>()
            .console()
            .info("Launcher account: a picture of the skin was saved");
        skin_event(&app, "picture");
    }
    Ok(saved)
}

/// Saves a skin or cape file as it is, without drawing it (a PNG as base64,
/// without the `data:` prefix), where the player chooses. It must pass the
/// checks of its kind. `Ok(None)` when the save dialog was closed; else the
/// file's name.
#[tauri::command]
pub async fn skins_save_texture<R: Runtime>(
    app: AppHandle<R>,
    kind: crate::skins::Kind,
    data: String,
    name: String,
    title: Option<String>,
    share: Option<bool>,
) -> SkinsResult<Option<String>> {
    if name.len() > crate::skins::DROPPED_NAME_BYTES {
        return Err(crate::skins::SkinsProblem::Invalid);
    }
    let png = tauri::async_runtime::spawn_blocking(move || crate::skins::texture(kind, &data))
        .await
        .map_err(|_| crate::skins::SkinsProblem::Invalid)??;
    let title = window_title(title, "Save the skin file");
    let saved = save_png(&app, png, &name, title, share.unwrap_or(false)).await?;
    if saved.is_some() {
        app.state::<AppState>().console().info(format!(
            "Launcher account: the {} file was saved",
            kind.as_str()
        ));
    }
    Ok(saved)
}

/// Asks where to save a checked PNG and writes it there; `Ok(None)` when the
/// dialog was closed, else the file's name.
async fn save_png<R: Runtime>(
    app: &AppHandle<R>,
    png: Vec<u8>,
    name: &str,
    title: String,
    share: bool,
) -> SkinsResult<Option<String>> {
    use crate::skins::SkinsProblem;
    let file_name = crate::skins::picture_file_name(name);
    let target = crate::file_dialog::save_or_share(app, title, file_name, PNG_FILTER, share)
        .await
        .map_err(|_| SkinsProblem::NotSaved)?;
    let Some(target) = target else {
        return Ok(None);
    };
    let path = target.path().to_path_buf();
    tauri::async_runtime::spawn_blocking(move || std::fs::write(&path, png))
        .await
        .map_err(|_| SkinsProblem::NotSaved)?
        .map_err(|_| SkinsProblem::NotSaved)?;
    target.finish().await.map_err(|_| SkinsProblem::NotSaved)
}

/// Opens where to get the update by hand (a `.deb`, or after installing
/// failed); only addresses on upd.lapi.sh.
#[tauri::command(async)]
pub fn open_update_page<R: Runtime>(app: AppHandle<R>) -> LauncherResult<()> {
    use tauri_plugin_opener::OpenerExt;
    let url = app
        .state::<AppState>()
        .update()
        .download_url
        .and_then(|u| url::Url::parse(&u).ok())
        .filter(|u| u.scheme() == "https" && u.host_str() == Some("upd.lapi.sh"))
        .ok_or_else(|| crate::error::LauncherError::invalid_input("There’s no update page."))?;
    app.opener()
        .open_url(url.as_str(), None::<&str>)
        .map_err(|_| crate::error::LauncherError::internal("Couldn’t open your browser."))
}

// ----- the catalog of mods -----

pub(crate) fn mods<R: Runtime>(app: &AppHandle<R>) -> Arc<crate::mods::Mods> {
    Arc::clone(&app.state::<Arc<crate::mods::Mods>>())
}

/// Projects of the catalog.
#[tauri::command]
pub async fn mods_search<R: Runtime>(
    app: AppHandle<R>,
    mut query: crate::mods::SearchQuery,
) -> LauncherResult<crate::mods::SearchPage> {
    let state = app.state::<AppState>();
    query.device = crate::mods::phone_word(state.physical_mib());
    mods(&app).client.search(&players_hidden(query)).await
}

/// A catalog search without players' projects when a parent chose so.
fn players_hidden(mut query: crate::mods::SearchQuery) -> crate::mods::SearchQuery {
    query.no_players =
        crate::parental::shared().players_mods() != crate::parental::PlayersMods::All;
    query
}

/// How many projects a search finds in each category of its kind, the
/// categories it asks for aside.
#[tauri::command]
pub async fn mods_categories<R: Runtime>(
    app: AppHandle<R>,
    query: crate::mods::SearchQuery,
) -> LauncherResult<Vec<crate::mods::CategoryCount>> {
    mods(&app).client.categories(&players_hidden(query)).await
}

/// Up to five projects like one, for a game version and a loader.
#[tauri::command]
pub async fn mods_similar<R: Runtime>(
    app: AppHandle<R>,
    project: String,
    game: Option<String>,
    loader: Option<String>,
) -> LauncherResult<Vec<crate::mods::Hit>> {
    mods(&app)
        .client
        .similar(&project, game.as_deref(), loader.as_deref())
        .await
}

/// Our released review of a project, in the interface's language when a review
/// is written in it, else in the source language.
#[tauri::command]
pub async fn mods_review<R: Runtime>(
    app: AppHandle<R>,
    project: String,
    lang: Option<String>,
) -> LauncherResult<Option<crate::mods::review::Review>> {
    mods(&app).client.review(&project, lang.as_deref()).await
}

/// The catalog's collections for a kind, a game version and a loader.
#[tauri::command]
pub async fn mods_collections<R: Runtime>(
    app: AppHandle<R>,
    kind: String,
    game: Option<String>,
    loader: Option<String>,
) -> LauncherResult<Vec<crate::mods::Collection>> {
    let state = app.state::<AppState>();
    let lang = crate::i18n::tag(state.settings().language.as_str());
    mods(&app)
        .client
        .collections(
            &kind,
            game.as_deref(),
            loader.as_deref(),
            lang,
            crate::parental::shared().players_mods() != crate::parental::PlayersMods::All,
        )
        .await
}

/// A page of a project's versions, newest first, with what they are for.
#[tauri::command]
pub async fn mods_versions_page<R: Runtime>(
    app: AppHandle<R>,
    project: String,
    query: crate::mods::VersionsQuery,
) -> LauncherResult<crate::mods::VersionPage> {
    mods(&app).client.versions_page(&project, &query).await
}

/// A project's page, by our ID or its slug, with its machine translation into
/// the interface's language when there is one.
#[tauri::command]
pub async fn mods_project<R: Runtime>(
    app: AppHandle<R>,
    project: String,
    lang: Option<String>,
) -> LauncherResult<crate::mods::Project> {
    let state = app.state::<AppState>();
    let mut found = mods(&app)
        .client
        .project_in(
            &project,
            lang.as_deref(),
            crate::mods::phone_word(state.physical_mib()),
        )
        .await?;
    if let Some(pack) = &mut found.pack_needs
        && let Some(memory) = state.pack_memory(pack.mods)
    {
        pack.weigh(&memory);
    }
    // A player's project the parent hid from the catalog opens no
    // page, even by a link.
    crate::mods::refuse_hidden_player(found.sources.iter().map(|s| s.source.as_str()))?;
    Ok(found)
}

/// A project's versions for a game version and loader, newest first.
#[tauri::command]
pub async fn mods_versions<R: Runtime>(
    app: AppHandle<R>,
    project: String,
    game: Option<String>,
    loader: Option<String>,
) -> LauncherResult<Vec<crate::mods::Version>> {
    use crate::mods::Catalog;
    mods(&app)
        .client
        .versions(&project, game.as_deref(), loader.as_deref())
        .await
}

/// One version with its changelog.
#[tauri::command]
pub async fn mods_version<R: Runtime>(
    app: AppHandle<R>,
    version: String,
) -> LauncherResult<crate::mods::Version> {
    use crate::mods::Catalog;
    mods(&app).client.version(&version).await
}

/// Asks the catalog to keep an older version's files.
#[tauri::command]
pub async fn mods_fetch_version<R: Runtime>(
    app: AppHandle<R>,
    version: String,
) -> LauncherResult<()> {
    use crate::mods::Catalog;
    mods(&app).client.fetch(&version).await
}

/// The launcher account's requests to add to the catalog.
#[tauri::command]
pub async fn mods_imports<R: Runtime>(
    app: AppHandle<R>,
) -> LauncherResult<Vec<crate::mods::ImportRequest>> {
    mods(&app).client.imports(&app).await
}

/// "Add to the catalog": an address or a name.
#[tauri::command]
pub async fn mods_import<R: Runtime>(
    app: AppHandle<R>,
    input: String,
) -> LauncherResult<crate::mods::ImportRequest> {
    mods(&app).client.import(&app, &input).await
}

#[tauri::command]
pub async fn mods_import_state<R: Runtime>(
    app: AppHandle<R>,
    request: String,
) -> LauncherResult<crate::mods::ImportRequest> {
    mods(&app).client.import_state(&app, &request).await
}

/// The project a name found that the player picked.
#[tauri::command]
pub async fn mods_choose<R: Runtime>(
    app: AppHandle<R>,
    request: String,
    source: String,
    id: String,
) -> LauncherResult<crate::mods::ImportRequest> {
    mods(&app).client.choose(&app, &request, &source, &id).await
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct ModsInstallPayload {
    pub instance_id: crate::storage::paths::InstanceId,
    pub version: String,
    /// The world a data pack goes into.
    pub world: Option<String>,
    /// A file of the player's that this replaces (an update).
    pub replaces: Option<String>,
    /// An update goes on without copying the worlds.
    #[serde(default)]
    pub without_copy: bool,
}

async fn mods_plan_for<R: Runtime>(
    app: &AppHandle<R>,
    payload: &ModsInstallPayload,
) -> LauncherResult<(crate::storage::paths::DataRoot, crate::mods::content::Plan)> {
    use crate::mods::content;
    let state = app.state::<AppState>();
    let (root, instance) = content::instance_of(&state, payload.instance_id)?;
    let target = content::Target::of(&instance);
    let mut lock = content::load_lock(&root, payload.instance_id);
    let game = root.game_dir(payload.instance_id);
    let wanted = content::Wanted {
        version: &payload.version,
        world: payload.world.as_deref(),
        replaces: payload.replaces.as_deref(),
    };
    // The player's own files the catalog knows: a mod they put there is not
    // brought again.
    // And what the jars there say, to check the set as a whole.
    let mods = mods(app);
    let (files, local) = {
        let (mods, root) = (Arc::clone(&mods), root.clone());
        let id = payload.instance_id;
        tauri::async_runtime::spawn_blocking(move || {
            (
                mods.content.unknown_files(&root, id),
                mods.content.local_jars(&root, id),
            )
        })
        .await
        .map_err(|_| {
            crate::error::LauncherError::internal("A file operation stopped unexpectedly.")
        })?
    };
    let identified = content::identify(&mods.client, &files).await?;
    content::follow_joins(&mods.client, &mut lock).await;
    let mut plan = content::checked_plan(
        &mods.client,
        &game,
        &target,
        &lock,
        &wanted,
        &identified,
        &local,
    )
    .await?;
    // A metered connection: the plan says why it asks first.
    let settings = state.settings();
    let month_bytes = crate::traffic::month_total(&root);
    plan.approval = crate::traffic::caution(
        settings.metered,
        settings.metered_warn_mib,
        settings.monthly_limit_mib,
        month_bytes,
        plan.total_bytes,
    )
    .map(|reason| crate::state::dto::ApprovalRequest {
        bytes: plan.total_bytes,
        files: plan.items.iter().filter(|i| !i.present).count() as u64,
        reason,
        month_bytes,
        monthly_limit_mib: settings.monthly_limit_mib,
    });
    Ok((root, plan))
}

/// What installing a version into an installation would add.
#[tauri::command]
pub async fn mods_plan<R: Runtime>(
    app: AppHandle<R>,
    payload: ModsInstallPayload,
) -> LauncherResult<crate::mods::content::Plan> {
    let plan = mods_plan_for(&app, &payload).await.map(|(_, plan)| plan)?;
    let state = app.state::<AppState>();
    let found = plan
        .conflicts
        .iter()
        .map(|c| c.reason.as_str())
        .chain((!plan.missing.is_empty()).then_some("unavailable"))
        .chain(plan.problems.iter().map(|p| p.kind.as_str()));
    count_checks(&state, found);
    Ok(plan)
}

/// What a check of mods found, each kind once a day (stage 3).
fn count_checks<'a>(state: &AppState, found: impl Iterator<Item = &'a str>) {
    for kind in found {
        crate::stats::event(state, crate::stats::Area::Check, kind);
    }
}

/// The code of an error of the catalog or a modpack the player sees.
fn count_mods_error<T>(state: &AppState, result: &crate::error::LauncherResult<T>) {
    if let Err(error) = result
        && error.code != crate::error::ErrorCode::OperationCancelled
    {
        crate::stats::note(
            state,
            &crate::stats::Note::Error {
                section: crate::stats::Section::Mods,
                code: error.code,
            },
        );
    }
}

/// The catalog's mod that puts in or updates a mod the game said is
/// missing or too old, for the crash window's "Update <mod>":
/// `None` when it has nothing better.
#[tauri::command]
pub async fn mods_fix<R: Runtime>(
    app: AppHandle<R>,
    instance_id: crate::storage::paths::InstanceId,
    mod_id: String,
) -> LauncherResult<Option<crate::mods::content::ModFix>> {
    use crate::mods::content;
    let state = app.state::<AppState>();
    crate::mods::online(&state)?;
    let (root, instance) = content::instance_of(&state, instance_id)?;
    let target = content::Target::of(&instance);
    let lock = content::load_lock(&root, instance_id);
    let pinned = content::pinned_now(&root.game_dir(instance_id), &lock);
    let mods = mods(&app);
    let (files, local) = {
        let mods = Arc::clone(&mods);
        tauri::async_runtime::spawn_blocking(move || {
            (
                mods.content.unknown_files(&root, instance_id),
                mods.content.local_jars(&root, instance_id),
            )
        })
        .await
        .map_err(|_| {
            crate::error::LauncherError::internal("A file operation stopped unexpectedly.")
        })?
    };
    let identified = content::identify(&mods.client, &files).await?;
    let mut fix =
        content::mod_fix(&mods.client, &target, &lock, &local, &identified, &mod_id).await?;
    // A pinned mod is unpinned first: the crash window says so.
    if let Some(fix) = &mut fix {
        fix.pinned = fix
            .installed
            .as_deref()
            .is_some_and(|path| pinned.contains(content::enabled_form(path)));
    }
    Ok(fix)
}

/// What the mods' own jars in an installation say may stop the game from
/// starting, asked before a launch: the jars only, offline too.
#[tauri::command]
pub async fn mods_check<R: Runtime>(
    app: AppHandle<R>,
    instance_id: crate::storage::paths::InstanceId,
) -> LauncherResult<Vec<crate::mods::content::SetProblem>> {
    Ok(read_mods_folder(&app, instance_id).await?.problems)
}

/// The same for the list of an installation's files, with the version each
/// jar the launcher did not install gives itself.
#[tauri::command]
pub async fn mods_folder_check<R: Runtime>(
    app: AppHandle<R>,
    instance_id: crate::storage::paths::InstanceId,
) -> LauncherResult<crate::mods::content::FolderCheck> {
    read_mods_folder(&app, instance_id).await
}

async fn read_mods_folder<R: Runtime>(
    app: &AppHandle<R>,
    instance_id: crate::storage::paths::InstanceId,
) -> LauncherResult<crate::mods::content::FolderCheck> {
    use crate::mods::content;
    let (root, instance) = content::instance_of(&app.state::<AppState>(), instance_id)?;
    let target = content::Target::of(&instance);
    if target.setup().is_none() {
        return Ok(content::FolderCheck::default());
    }
    let lock = content::load_lock(&root, instance_id);
    let mods = mods(app);
    // The Java the game was installed with (an Intel one under Rosetta 2 on a Mac).
    let java = match crate::storage::reconcile::read_lock(&root.install_lock(instance_id)) {
        Ok(crate::storage::reconcile::LockState::Complete(lock)) => Some((lock.os, lock.arch)),
        _ => None,
    };
    // The catalog's list of clashes when it answers quickly; else the one last
    // read, so a launch never waits on the network.
    let clashes = if crate::mods::online(&app.state::<AppState>()).is_ok() {
        use crate::mods::Catalog as _;
        tokio::time::timeout(CLASHES_WAIT, mods.client.clashes())
            .await
            .ok()
            .and_then(Result::ok)
            .unwrap_or_else(|| mods.client.known_clashes())
    } else {
        mods.client.known_clashes()
    };
    let local = {
        let mods = Arc::clone(&mods);
        tauri::async_runtime::spawn_blocking(move || mods.content.local_jars(&root, instance_id))
            .await
            .map_err(|_| {
                crate::error::LauncherError::internal("A file operation stopped unexpectedly.")
            })?
    };
    let problems = content::check_folder(
        &target,
        &lock,
        &local,
        &clashes,
        content::game_host(cfg!(target_os = "android"), java),
    );
    count_checks(
        &app.state::<AppState>(),
        problems.iter().map(|p| p.kind.as_str()),
    );
    let jars = crate::mods::links::jars_of(&local, target.setup().as_ref());
    Ok(content::FolderCheck {
        problems,
        own: content::own_mods(&lock, &local),
        unused: crate::mods::links::unused(&jars, &lock),
    })
}

/// How long the check before a launch waits for the catalog's list of clashes.
const CLASHES_WAIT: std::time::Duration = std::time::Duration::from_secs(3);

/// Installs a version (and the mods it needs) into an installation, as a job of
/// the content queue; progress goes to `emit`. Returns how many files
/// are in place.
async fn install_mods<R: Runtime>(
    app: &AppHandle<R>,
    payload: &ModsInstallPayload,
    cancel: &crate::download::CancelToken,
    emit: &(dyn Fn(crate::mods::content::Progress) + Send + Sync),
) -> LauncherResult<usize> {
    let id = payload.instance_id;
    let mods = mods(app);
    let claim = mods.content.claim_with_cancel(id, cancel.clone())?;
    app.state::<AppState>()
        .activity()
        .ensure_instance_idle(id)?;
    let (root, plan) = mods_plan_for(app, payload).await?;
    crate::mods::refuse_hidden_player(plan.items.iter().filter_map(|i| i.source.as_deref()))?;
    // An update keeps what it replaces and copies the worlds first.
    let replaced: Vec<String> = plan
        .items
        .iter()
        .filter_map(|i| i.replaces.clone())
        .collect();
    if !replaced.is_empty() {
        let without_copy = payload.without_copy;
        blocking(app.clone(), move |state| {
            keep_before_change(state, id, &replaced, without_copy)
        })
        .await?;
    }
    // What the player asked for, by kind and the catalog's source.
    let asked: Vec<(String, Option<String>)> = plan
        .items
        .iter()
        .filter(|i| !i.dependency && !i.present)
        .map(|i| (i.kind.clone(), i.source.clone()))
        .collect();
    // And which projects, when new to the installation (not an update), for
    // their pages on the site.
    let taken: Vec<String> = plan
        .items
        .iter()
        .filter(|i| !i.dependency && !i.present && i.replaces.is_none())
        .map(|i| i.project_id.clone())
        .collect();
    let packs_on = plan.packs_on.clone();
    let result = mods
        .content
        .install(&mods.client, &root, id, plan, &claim.cancel, emit)
        .await;
    let state = app.state::<AppState>();
    // An add-on goes on over the base pack it brought, as the game would need them.
    if result.is_ok() && !packs_on.is_empty() {
        let turned = blocking(app.clone(), move |state| {
            let (root, instance) = crate::mods::content::instance_of(state, id)?;
            let data = crate::game_settings::data_version::of(&root, id, &instance.version_id);
            crate::game_settings::packs::turn_on(&root, id, data, &packs_on).map_err(|_| {
                crate::error::LauncherError::internal("A file operation stopped unexpectedly.")
            })
        })
        .await;
        if turned.is_err() {
            state
                .console()
                .warn("Resource packs: options.txt was left as it is");
        }
    }
    if result.is_ok() {
        for (kind, source) in &asked {
            crate::stats::note(
                &state,
                &crate::stats::Note::Catalog {
                    kind,
                    source: source.as_deref(),
                },
            );
        }
        for id in &taken {
            crate::stats::note(&state, &crate::stats::Note::Project { id });
        }
    }
    count_mods_error(&state, &result);
    if let Err(error) = &result {
        let phase = if error.code == crate::error::ErrorCode::OperationCancelled {
            "cancelled"
        } else {
            "failed"
        };
        emit(crate::mods::content::Progress {
            instance_id: id.to_string(),
            phase,
            files: 0,
            total_files: 0,
            bytes: 0,
            total_bytes: 0,
        });
    }
    drop(claim);
    result
}

/// A file operation on a blocking thread.
pub(crate) async fn run_blocking<T: Send + 'static>(
    work: impl FnOnce() -> T + Send + 'static,
) -> crate::error::LauncherResult<T> {
    tauri::async_runtime::spawn_blocking(work)
        .await
        .map_err(|_| {
            crate::error::LauncherError::internal("A file operation stopped unexpectedly.")
        })
}

/// Puts one speed mod in from the catalog: the files it added, or why
/// it was left out.
pub(crate) async fn smooth_mod<R: Runtime>(
    app: &AppHandle<R>,
    root: &crate::storage::paths::DataRoot,
    id: crate::storage::paths::InstanceId,
    projects: &[impl AsRef<str>],
    identified: &[crate::mods::content::Identified],
    cancel: &crate::download::CancelToken,
) -> crate::error::LauncherResult<Result<Vec<crate::smooth::AddedMod>, &'static str>> {
    use crate::mods::content;
    let state = app.state::<AppState>();
    let mods = mods(app);
    let instance = state.require_instance(id)?;
    let target = content::Target::of(&instance);
    let mut version = None;
    let mut unchecked = false;
    for project in projects {
        let found = match content::fitting(&mods.client, project.as_ref(), "mod", &target).await {
            Ok(found) => found,
            // A project the catalog does not have: the next one.
            Err(e) if e.code == crate::error::ErrorCode::InvalidInput => continue,
            Err(e) => return Err(e),
        };
        // A phone takes only a version the phone lab ran for this game and loader
        // (stage 11, marks per exact version).
        let pick = if crate::smooth::PHONE {
            unchecked |= !found.is_empty();
            content::phone_checked(&found, &target)
        } else {
            content::best(&found)
        };
        if let Some(pick) = pick {
            version = Some(pick.id.clone());
            break;
        }
    }
    let Some(version) = version else {
        return Ok(Err(if unchecked {
            "not_on_phone"
        } else {
            "no_version"
        }));
    };
    catalog_version_in(app, root, id, &target, &version, identified, cancel).await
}

/// Puts one catalog version in with what it needs, for `target` (which may be
/// the installation with a loader it does not have yet): the files it added, or
/// `there` / `in_the_way` (`content::version_in`), with progress as
/// `mods://progress`.
async fn catalog_version_in<R: Runtime>(
    app: &AppHandle<R>,
    root: &crate::storage::paths::DataRoot,
    id: crate::storage::paths::InstanceId,
    target: &crate::mods::content::Target,
    version: &str,
    identified: &[crate::mods::content::Identified],
    cancel: &crate::download::CancelToken,
) -> crate::error::LauncherResult<Result<Vec<crate::smooth::AddedMod>, &'static str>> {
    let mods = mods(app);
    let local = {
        let (mods, root) = (Arc::clone(&mods), root.clone());
        run_blocking(move || mods.content.local_jars(&root, id)).await?
    };
    let emitter = app.clone();
    let emit = move |progress: crate::mods::content::Progress| {
        use tauri::Emitter;
        let _ = emitter.emit(crate::mods::PROGRESS_EVENT, progress);
    };
    crate::mods::content::version_in(
        &mods.client,
        &mods.content,
        root,
        id,
        target,
        version,
        identified,
        &local,
        cancel,
        &emit,
    )
    .await
}

/// Takes out files "Smooth play" added; one already gone or turned off by
/// the player is taken as it is.
fn smooth_remove(
    root: &crate::storage::paths::DataRoot,
    id: crate::storage::paths::InstanceId,
    added: &[crate::smooth::AddedMod],
) {
    for item in added {
        for path in [item.path.clone(), format!("{}.disabled", item.path)] {
            if crate::mods::content::remove(root, id, &path).is_ok() {
                break;
            }
        }
    }
}

/// Takes out what parts of "Smooth play" put in: their settings, the last part first, and
/// their files. False when the settings file could not be read or written: it stays as it
/// is, and everything else goes all the same.
fn smooth_undo(
    root: &crate::storage::paths::DataRoot,
    id: crate::storage::paths::InstanceId,
    parts: &[crate::smooth::PartIn],
) -> bool {
    let restored = crate::smooth::restore_parts(&root.game_dir(id), parts).is_ok();
    for part in parts.iter().rev() {
        smooth_remove(root, id, &part.mods);
    }
    restored
}

/// The console's line for settings [`smooth_undo`] left as they are.
const SMOOTH_NOT_RESTORED: &str =
    "Smooth play: the video settings could not be put back, the settings file is not readable";

/// The parts' files that a mod the player has (not one "Smooth play" put in) needs:
/// they stay when the parts are taken out, and become the player's.
async fn smooth_needed<R: Runtime>(
    app: &AppHandle<R>,
    root: &crate::storage::paths::DataRoot,
    id: crate::storage::paths::InstanceId,
    parts: &[crate::smooth::PartIn],
    all: &[crate::smooth::PartIn],
) -> std::collections::HashSet<String> {
    let installer = mods(app);
    let ours: std::collections::HashSet<&str> = all
        .iter()
        .flat_map(|p| p.mods.iter().map(|m| m.title.as_str()))
        .collect();
    let mut needed = std::collections::HashSet::new();
    for added in parts.iter().flat_map(|p| p.mods.iter()) {
        let found = installer
            .content
            .needed_by_many(
                None::<&crate::mods::Client>,
                root,
                id,
                &[],
                std::slice::from_ref(&added.path),
            )
            .await;
        if found.needed_by.iter().any(|t| !ours.contains(t.as_str())) {
            needed.insert(added.path.clone());
        }
    }
    needed
}

/// [`smooth_undo`] that leaves the files the player's mods need ([`smooth_needed`]);
/// the titles left, by part, and whether the settings were put back.
async fn smooth_undo_keeping<R: Runtime>(
    app: &AppHandle<R>,
    root: &crate::storage::paths::DataRoot,
    id: crate::storage::paths::InstanceId,
    parts: &[crate::smooth::PartIn],
    all: &[crate::smooth::PartIn],
) -> LauncherResult<(std::collections::HashMap<String, Vec<String>>, bool)> {
    let needed = smooth_needed(app, root, id, parts, all).await;
    let mut kept: std::collections::HashMap<String, Vec<String>> = std::collections::HashMap::new();
    let going: Vec<crate::smooth::PartIn> = parts
        .iter()
        .cloned()
        .map(|mut part| {
            let (stay, out): (Vec<_>, Vec<_>) = part
                .mods
                .into_iter()
                .partition(|m| needed.contains(&m.path));
            if !stay.is_empty() {
                kept.insert(
                    part.name.clone(),
                    stay.into_iter().map(|m| m.title).collect(),
                );
            }
            part.mods = out;
            part
        })
        .collect();
    let files = root.clone();
    let restored = run_blocking(move || smooth_undo(&files, id, &going)).await?;
    Ok((kept, restored))
}

/// Puts in step `step` of the plan for `need`: what it put in and the parts it
/// left out, and why. Nothing half done stays on an error.
#[allow(clippy::too_many_arguments)]
async fn smooth_step_in<R: Runtime>(
    app: &AppHandle<R>,
    root: &crate::storage::paths::DataRoot,
    instance: &crate::storage::models::InstanceFile,
    plan: &crate::smooth_plan::Plan,
    need: crate::smooth_plan::Bottleneck,
    step: u8,
    tier: crate::smooth::Tier,
    added_before: usize,
    cancel: &crate::download::CancelToken,
) -> LauncherResult<(Vec<crate::smooth::PartIn>, Vec<crate::smooth::Skipped>)> {
    let mut parts = Vec::new();
    let mut skipped = Vec::new();
    let names = plan
        .step(need, usize::from(step))
        .unwrap_or_default()
        .to_vec();
    let result = smooth_parts_in(
        app,
        root,
        instance,
        plan,
        (&names, step),
        tier,
        added_before,
        cancel,
        (&mut parts, &mut skipped),
    )
    .await;
    if let Err(error) = result {
        let (root, id) = (root.clone(), instance.id);
        let _ = run_blocking(move || smooth_undo(&root, id, &parts)).await;
        return Err(error);
    }
    Ok((parts, skipped))
}

/// Whether speed mods can go into the installation: it has a mod loader (OptiFine on its
/// own takes none).
fn smooth_takes_mods(instance: &crate::storage::models::InstanceFile) -> bool {
    let loader = instance.loader.as_ref().map(|l| l.kind);
    !matches!(loader, None | Some(crate::loader::LoaderKind::OptiFine))
}

#[allow(clippy::too_many_arguments)]
async fn smooth_parts_in<R: Runtime>(
    app: &AppHandle<R>,
    root: &crate::storage::paths::DataRoot,
    instance: &crate::storage::models::InstanceFile,
    plan: &crate::smooth_plan::Plan,
    (names, step): (&[String], u8),
    tier: crate::smooth::Tier,
    added_before: usize,
    cancel: &crate::download::CancelToken,
    (parts, skipped): (
        &mut Vec<crate::smooth::PartIn>,
        &mut Vec<crate::smooth::Skipped>,
    ),
) -> LauncherResult<()> {
    use crate::mods::content;
    use crate::smooth::{self, PartIn, Skipped};
    use crate::smooth_plan::Part;
    let id = instance.id;
    let state = app.state::<AppState>();
    let mods = mods(app);
    let modded = smooth_takes_mods(instance);
    // The folder as it is, read once a step when a part brings mods.
    let mut folder: Option<(Vec<content::Identified>, Vec<content::LocalJar>)> = None;
    // The worlds are copied before the first speed mod goes in, as before any change of
    // mods: a mod such as C2ME changes how worlds are saved. Without the copy no
    // mod goes in.
    let mut copied: Option<bool> = None;
    let mut added = added_before;
    let game = root.game_dir(id);
    for name in names {
        let new = |name: &str| PartIn {
            name: name.to_owned(),
            step,
            mods: Vec::new(),
            options: Vec::new(),
            gc: false,
            retina: false,
        };
        match plan.part(name) {
            None => skipped.push(Skipped::new(name, "unknown")),
            Some(Part::Mods { projects, has }) => {
                if !modded {
                    skipped.push(Skipped::new(name, "no_loader"));
                    continue;
                }
                if crate::mods::online(&state).is_err() {
                    skipped.push(Skipped::new(name, "offline"));
                    continue;
                }
                if folder.is_none() {
                    let (files, local) = {
                        let (mods, root) = (Arc::clone(&mods), root.clone());
                        run_blocking(move || {
                            (
                                mods.content.unknown_files(&root, id),
                                mods.content.local_jars(&root, id),
                            )
                        })
                        .await?
                    };
                    let identified = content::identify(&mods.client, &files).await?;
                    folder = Some((identified, local));
                }
                let Some((identified, local)) = folder.as_ref() else {
                    continue;
                };
                if smooth::has_already(local, has) {
                    skipped.push(Skipped::new(name, "there"));
                    continue;
                }
                if copied.is_none() {
                    let (root, kept) = (root.clone(), instance.clone());
                    let saved = run_blocking(move || {
                        content::rollback::save(&root, &kept, &[], true).is_ok()
                    })
                    .await?;
                    copied = Some(saved);
                }
                if copied == Some(false) {
                    skipped.push(Skipped::new(name, "no_copy"));
                    continue;
                }
                match smooth_mod(app, root, id, projects, identified, cancel).await? {
                    Ok(files) if added + files.len() <= smooth::MAX_ADDED => {
                        added += files.len();
                        parts.push(PartIn {
                            mods: files,
                            ..new(name)
                        });
                    }
                    Ok(files) => {
                        // Over the bound: what this one brought goes again.
                        let root = root.clone();
                        run_blocking(move || smooth_remove(&root, id, &files)).await?;
                        skipped.push(Skipped::new(name, "in_the_way"));
                    }
                    Err(reason) => skipped.push(Skipped::new(name, reason)),
                }
            }
            // The window at fewer pixels: nothing on a computer without the setting,
            // on a game before LWJGL 3, or with it off already; nothing to undo but the part.
            Some(Part::Retina) => {
                if plan.offered(name, &instance.version_id) && !crate::retina::off(instance) {
                    parts.push(PartIn {
                        retina: true,
                        ..new(name)
                    });
                }
            }
            Some(Part::Video | Part::Options(_)) => {
                let (game, part) = (game.clone(), plan.part(name).cloned());
                let options = run_blocking(move || match part {
                    Some(Part::Options(lines)) => smooth::hold_options(&game, &lines),
                    _ => smooth::apply_options(&game, tier),
                })
                .await?;
                // A settings file the launcher cannot read or replace stays as it is; the
                // other parts go in without it.
                let Ok(options) = options else {
                    skipped.push(Skipped::new(name, "options_unreadable"));
                    continue;
                };
                if options.is_empty() {
                    skipped.push(Skipped::new(name, "light_already"));
                } else {
                    parts.push(PartIn {
                        options,
                        ..new(name)
                    });
                }
            }
        }
    }
    Ok(())
}

/// Turns "Smooth play" on: finds what slows this computer down the most
/// and puts in the first step of its plan, all kept so that turning it off takes back
/// exactly that.
#[tauri::command]
pub async fn smooth_on<R: Runtime>(
    app: AppHandle<R>,
    request: MutationRequest<crate::state::dto::SmoothPayload>,
) -> LauncherResult<InstanceSummary> {
    crate::state::ledger::validate_request_id(&request.request_id)?;
    let id = request.payload.instance_id;
    let state = app.state::<AppState>();
    let mods = mods(&app);
    let claim = mods.content.claim(id)?;
    state.activity().ensure_instance_idle(id)?;
    let result = smooth_turn_on(&app, &claim, id, false).await;
    drop(claim);
    result
}

/// Puts in the first step of "Smooth play" under `claim`: by the player's switch, or by
/// itself after a slow game (`auto`).
async fn smooth_turn_on<R: Runtime>(
    app: &AppHandle<R>,
    claim: &crate::mods::content::Claim<'_>,
    id: crate::storage::paths::InstanceId,
    auto: bool,
) -> LauncherResult<InstanceSummary> {
    use crate::smooth;
    let state = app.state::<AppState>();
    let (root, instance) = crate::mods::content::instance_of(&state, id)?;
    if instance.smooth.is_some() {
        return Ok(InstanceSummary::new(&instance, false));
    }
    // Its speed mods change rendering, which RTX Remix does not run beside.
    if instance.rtx.is_some() {
        return Err(LauncherError::invalid_input(
            "Smooth play isn’t available for RTX Remix installations.",
        ));
    }
    let (mib, threads) = (state.physical_mib(), smooth_threads());
    let tier = smooth::device_tier(mib, threads);
    let need = smooth::bottleneck(instance.compat.on, mib, threads, instance.frames.as_ref());
    let plan = crate::smooth_plan::current();
    let mut record = smooth::SmoothRecord {
        since: chrono::Utc::now(),
        tier,
        need,
        slow: smooth::drawing_slow(instance.frames.as_ref()),
        parts: Vec::new(),
        next: 0,
        upcoming: Vec::new(),
        trial: None,
        gpu: false,
        skipped: Vec::new(),
        removed: Vec::new(),
        before: instance.frames.filter(|sample| !sample.smooth),
        after: None,
        auto,
        told: false,
    };
    let stepped = smooth_next_step(app, &root, &instance, &plan, &mut record, &claim.cancel).await;
    if let Err(error) = stepped {
        let _ = run_blocking(move || smooth_undo(&root, id, &record.parts)).await;
        return Err(error);
    }
    let result = state.set_smooth(id, Some(record.clone()));
    if result.is_err() {
        let _ = run_blocking(move || smooth_undo(&root, id, &record.parts)).await;
    }
    result
}

/// Puts in the next step of the plan that changes anything, and starts its check; steps
/// with nothing to put in on this installation are passed at once, so no check counts
/// minutes of play for a step that changed nothing. A step with speed mods waits for the
/// network (the catalog); settings go in offline. The parts put in on an error are taken
/// back by the caller with the record's.
async fn smooth_next_step<R: Runtime>(
    app: &AppHandle<R>,
    root: &crate::storage::paths::DataRoot,
    instance: &crate::storage::models::InstanceFile,
    plan: &crate::smooth_plan::Plan,
    record: &mut crate::smooth::SmoothRecord,
    cancel: &crate::download::CancelToken,
) -> LauncherResult<()> {
    let state = app.state::<AppState>();
    let modded = smooth_takes_mods(instance);
    let mut result = Ok(());
    while plan.step(record.need, usize::from(record.next)).is_some() {
        let step = record.next;
        if plan.needs_catalog(record.need, usize::from(step), modded)
            && crate::mods::online(&state).is_err()
        {
            break;
        }
        let already = record.mods().count();
        match smooth_step_in(
            app,
            root,
            instance,
            plan,
            record.need,
            step,
            record.tier,
            already,
            cancel,
        )
        .await
        {
            Ok((parts, skipped)) => {
                record.next = step.saturating_add(1);
                record.skipped.extend(skipped);
                if !parts.is_empty() {
                    record.parts.extend(parts);
                    let mut trial = crate::smooth::Trial::new(step);
                    trial.mods = crate::smooth::mods_now(&root.game_dir(instance.id));
                    record.trial = Some(trial);
                    state
                        .console()
                        .info(format!("Smooth play: step {} put in", step + 1));
                    break;
                }
            }
            Err(error) => {
                result = Err(error);
                break;
            }
        }
    }
    record.upcoming = plan.shown(record.need, usize::from(record.next), &instance.version_id);
    result
}

/// The player answered the window that says "Smooth play" turned itself on:
/// it is not shown again.
#[tauri::command]
pub async fn smooth_told<R: Runtime>(
    app: AppHandle<R>,
    request: MutationRequest<crate::state::dto::SmoothPayload>,
) -> LauncherResult<InstanceSummary> {
    crate::state::ledger::validate_request_id(&request.request_id)?;
    let id = request.payload.instance_id;
    blocking(app, move |state| {
        let instance = state.require_instance(id)?;
        match instance.smooth.clone() {
            Some(mut record) if !record.told => {
                record.told = true;
                state.set_smooth(id, Some(record))
            }
            _ => Ok(InstanceSummary::new(&instance, false)),
        }
    })
    .await
}

fn smooth_threads() -> usize {
    std::thread::available_parallelism().map_or(0, usize::from)
}

/// What "Smooth play" would find slows this computer down the most, and the parts its
/// first step puts in, for the card while it is off.
#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct SmoothPreview {
    pub need: crate::smooth_plan::Bottleneck,
    /// The last game drew slowly ([`crate::smooth::drawing_slow`]).
    pub slow: bool,
    pub first: Vec<String>,
}

#[tauri::command]
pub async fn smooth_need<R: Runtime>(
    app: AppHandle<R>,
    instance_id: crate::storage::paths::InstanceId,
) -> LauncherResult<SmoothPreview> {
    blocking(app, move |state| {
        let instance = state.require_instance(instance_id)?;
        let need = crate::smooth::bottleneck(
            instance.compat.on,
            state.physical_mib(),
            smooth_threads(),
            instance.frames.as_ref(),
        );
        let slow = crate::smooth::drawing_slow(instance.frames.as_ref());
        let first = crate::smooth_plan::current().shown(need, 0, &instance.version_id);
        Ok(SmoothPreview { need, slow, first })
    })
    .await
}

/// Before Play: this computer's graphics driver when the signed list names it as
/// one the game crashes in, for the installation's game; none when the game draws with
/// Mesa (compatibility mode, never under RTX Remix) and so never touches the driver, or
/// outside Windows.
#[tauri::command]
pub async fn broken_driver_before_launch<R: Runtime>(
    app: AppHandle<R>,
    instance_id: crate::storage::paths::InstanceId,
) -> LauncherResult<Option<crate::broken_drivers::Warning>> {
    blocking(app, move |state| {
        let instance = state.require_instance(instance_id)?;
        if instance.compat.on && instance.rtx.is_none() {
            return Ok(None);
        }
        Ok(crate::broken_drivers::here())
    })
    .await
}

/// "Install the driver" in Smooth play: whether this computer's graphics card
/// runs on Windows' own basic driver, and whose page the button opens (Windows only).
#[tauri::command]
pub async fn driver_offer() -> LauncherResult<Option<crate::compat::driver::Offer>> {
    Ok(tokio::task::spawn_blocking(crate::compat::driver::current)
        .await
        .unwrap_or(None))
}

/// Opens the card maker's driver page from the signed plan, or Windows Update's optional
/// updates; `crash`: the vendor of the driver a game crashed in. The destination is worked
/// out here, never taken from the page.
#[tauri::command]
pub async fn open_driver_page<R: Runtime>(
    app: AppHandle<R>,
    crash: Option<String>,
) -> LauncherResult<()> {
    use tauri_plugin_opener::OpenerExt;
    let plan = crate::smooth_plan::current();
    let page = match crash {
        // After a crash in a driver: the vendor the analyser named, a short word.
        Some(vendor) if vendor.len() <= 16 => {
            crate::compat::driver::crash_destination(&vendor, &plan)
        }
        Some(_) => None,
        None => tokio::task::spawn_blocking(crate::compat::driver::current)
            .await
            .unwrap_or(None)
            .and_then(|offer| crate::compat::driver::destination(offer, &plan)),
    };
    let page = page.ok_or_else(|| {
        crate::error::LauncherError::new(
            crate::error::ErrorCode::UnsupportedPlatform,
            "There’s no suitable graphics driver for this computer.",
        )
    })?;
    app.opener()
        .open_url(page.as_str(), None::<&str>)
        .map_err(|_| crate::error::LauncherError::internal("Couldn’t open the driver page."))
}

/// After a game with "Smooth play": once the last step's check has its
/// minutes, or the game `crashed` with the mods of that step, the step stays or goes
/// out again, and the next step of the plan goes in. Waits a minute at most for the
/// game's run to let go of the installation; an installation still busy is checked
/// after the next game.
pub async fn smooth_after_game<R: Runtime>(
    app: AppHandle<R>,
    id: crate::storage::paths::InstanceId,
    crashed: bool,
) -> LauncherResult<()> {
    use crate::smooth::{self, Verdict};
    let state = app.state::<AppState>();
    let plan = crate::smooth_plan::current();
    let due = |record: &smooth::SmoothRecord| {
        smooth::verdict(record, crashed) != Verdict::Wait
            || (record.trial.is_none()
                && plan.step(record.need, usize::from(record.next)).is_some())
    };
    // A slow game without it, where the player never turned it off: it turns itself on
    // Not after a crash, whose frames say little.
    let auto = |i: &crate::storage::models::InstanceFile| {
        !crashed
            && i.smooth.is_none()
            && !i.smooth_declined
            && i.rtx.is_none()
            && i.frames.as_ref().is_some_and(smooth::auto_due)
    };
    if !state
        .instance(id)
        .is_some_and(|i| auto(&i) || i.smooth.as_ref().is_some_and(&due))
    {
        return Ok(());
    }
    let mods = mods(&app);
    let mut waited = 0;
    let claim = loop {
        match mods
            .content
            .claim(id)
            .and_then(|claim| state.activity().ensure_instance_idle(id).map(|()| claim))
        {
            Ok(claim) => break claim,
            Err(_) if waited < 30 => {
                waited += 1;
                tokio::time::sleep(std::time::Duration::from_secs(2)).await;
            }
            Err(error) => return Err(error),
        }
    };
    if state.instance(id).is_some_and(|i| auto(&i)) {
        let result = smooth_turn_on(&app, &claim, id, true).await;
        if result.is_ok() {
            state
                .console()
                .info("Smooth play: turned on by itself after a slow game");
        }
        drop(claim);
        return result.map(|_| ());
    }
    let (root, instance) = crate::mods::content::instance_of(&state, id)?;
    let Some(mut record) = instance.smooth.clone().filter(|r| due(r)) else {
        return Ok(());
    };
    let console = state.console();
    if let Some(trial) = record.trial.clone() {
        match smooth::verdict(&record, crashed) {
            Verdict::Keep(sample) => {
                record.after = Some(sample);
                console.info(format!("Smooth play: step {} kept", trial.step + 1));
            }
            // The player changed the mods since the step went in: a slower game or a
            // crash may be theirs, so the step stays.
            Verdict::Undo { .. }
                if !trial.mods.is_empty() && trial.mods != smooth::mods_now(&root.game_dir(id)) =>
            {
                console.info(format!(
                    "Smooth play: step {} kept, the mods changed during its check",
                    trial.step + 1
                ));
            }
            Verdict::Undo { percent, crashed } => {
                let all = record.parts.clone();
                let (out, kept): (Vec<_>, Vec<_>) = std::mem::take(&mut record.parts)
                    .into_iter()
                    .partition(|p| p.step == trial.step);
                record.parts = kept;
                let (mut left, restored) = smooth_undo_keeping(&app, &root, id, &out, &all).await?;
                if !restored {
                    console.warn(SMOOTH_NOT_RESTORED);
                }
                record.removed.extend(out.into_iter().map(|p| {
                    let kept = left.remove(&p.name).unwrap_or_default();
                    smooth::Removed {
                        mods: p
                            .mods
                            .into_iter()
                            .map(|m| m.title)
                            .filter(|t| !kept.contains(t))
                            .collect(),
                        part: p.name,
                        kept,
                        percent,
                        crashed,
                    }
                }));
                console.info(if crashed {
                    format!(
                        "Smooth play: step {} taken back after a crash",
                        trial.step + 1
                    )
                } else {
                    format!(
                        "Smooth play: step {} taken back, {percent}% slower",
                        trial.step + 1
                    )
                });
            }
            Verdict::Wait => {}
        }
        record.trial = None;
    }
    // The next step that puts anything in; steps with nothing to add are passed.
    let kept = record.parts.len();
    let result = smooth_next_step(&app, &root, &instance, &plan, &mut record, &claim.cancel).await;
    let added: Vec<_> = record.parts[kept..].to_vec();
    if state.set_smooth(id, Some(record)).is_err() {
        let _ = run_blocking(move || smooth_undo(&root, id, &added)).await;
    }
    drop(claim);
    result
}

/// Turns "Smooth play" off: the files it added go, and each video
/// setting it lowered comes back unless the player changed it since.
#[tauri::command]
pub async fn smooth_off<R: Runtime>(
    app: AppHandle<R>,
    request: MutationRequest<crate::state::dto::SmoothPayload>,
) -> LauncherResult<InstanceSummary> {
    crate::state::ledger::validate_request_id(&request.request_id)?;
    let id = request.payload.instance_id;
    let state = app.state::<AppState>();
    let mods = mods(&app);
    let claim = mods.content.claim(id)?;
    state.activity().ensure_instance_idle(id)?;
    let (root, instance) = crate::mods::content::instance_of(&state, id)?;
    let Some(record) = instance.smooth.clone() else {
        return Ok(InstanceSummary::new(&instance, false));
    };
    // A file a mod of the player's needs stays, as theirs.
    let (kept, restored) =
        smooth_undo_keeping(&app, &root, id, &record.parts, &record.parts).await?;
    if !restored {
        state.console().warn(SMOOTH_NOT_RESTORED);
    }
    if !kept.is_empty() {
        state.console().info(format!(
            "Smooth play: off, {} of its mods stay as other mods need them",
            kept.values().map(Vec::len).sum::<usize>()
        ));
    }
    let result = state.set_smooth(id, None);
    drop(claim);
    result
}

fn gamepad_none() -> crate::error::LauncherError {
    crate::error::LauncherError::invalid_input(
        "There’s no gamepad mod for this version of the game yet.",
    )
}

/// Starts the install of an installation whose mod loader the switch changed;
/// left to the player's Install button when it cannot start.
fn gamepad_install<R: Runtime>(app: &AppHandle<R>, id: crate::storage::paths::InstanceId) {
    let installer = app.state::<Installer>();
    let Ok(installer) = installer.get() else {
        return;
    };
    let request = uuid::Uuid::new_v4().to_string();
    if installer
        .enqueue(&request, crate::storage::models::OperationKind::Install, id)
        .is_err()
    {
        app.state::<AppState>()
            .console()
            .warn("Gamepad: the installation waits for Install");
    }
}

/// Turns "Gamepad" on: the first controller mod our catalog has for the
/// installation, with what it needs; Fabric first where there is no mod loader.
/// What was added is kept so that turning it off takes back exactly that.
#[tauri::command]
pub async fn gamepad_on<R: Runtime>(
    app: AppHandle<R>,
    sources: State<'_, Sources>,
    request: MutationRequest<crate::state::dto::GamepadPayload>,
) -> LauncherResult<InstanceSummary> {
    use crate::gamepad::{self, GamepadRecord};
    use crate::mods::content;
    crate::state::ledger::validate_request_id(&request.request_id)?;
    let id = request.payload.instance_id;
    let state = app.state::<AppState>();
    let mods = mods(&app);
    let claim = mods.content.claim(id)?;
    state.activity().ensure_instance_idle(id)?;
    let (root, instance) = content::instance_of(&state, id)?;
    if instance.gamepad.is_some() {
        return Ok(InstanceSummary::new(&instance, false));
    }
    let kind = instance.loader.as_ref().map(|l| l.kind);
    if !gamepad::usable(kind) {
        return Err(crate::error::LauncherError::invalid_input(
            "A gamepad mod needs Fabric, Quilt, Forge or NeoForge. It won’t work with OptiFine alone.",
        ));
    }
    crate::mods::online(&state)?;
    let local = {
        let (mods, root) = (Arc::clone(&mods), root.clone());
        run_blocking(move || mods.content.local_jars(&root, id)).await?
    };
    if let Some(there) = gamepad::present(&local) {
        let record = GamepadRecord {
            since: chrono::Utc::now(),
            part: there,
            there: true,
            mods: Vec::new(),
            loader_added: false,
        };
        let result = state.set_gamepad(id, Some(record), None);
        drop(claim);
        if result.is_ok() {
            crate::stats::event(&state, crate::stats::Area::Gamepad, "had_mod");
        }
        return result;
    }
    // Without a loader: Fabric's suggested build for this game (variant A).
    let added_loader = match kind {
        Some(_) => None,
        None => {
            let list = sources
                .get()?
                .loader_versions(crate::loader::LoaderKind::Fabric, &instance.version_id)
                .await
                .map_err(|_| gamepad_none())?;
            let version =
                crate::mods::import::pick_loader_version(&list, None).ok_or_else(gamepad_none)?;
            Some(crate::loader::LoaderChoice {
                kind: crate::loader::LoaderKind::Fabric,
                version,
            })
        }
    };
    let mut target = content::Target::of(&instance);
    if let Some(choice) = &added_loader {
        target.loader = Some(choice.kind);
        target.loader_version = Some(choice.version.clone());
    }
    let phone = gamepad::OnPhone::in_use();
    let (entry, version) = gamepad::pick(&mods.client, &target, phone.as_ref())
        .await?
        .ok_or_else(gamepad_none)?;
    let files = {
        let (mods, root) = (Arc::clone(&mods), root.clone());
        run_blocking(move || mods.content.unknown_files(&root, id)).await?
    };
    let identified = content::identify(&mods.client, &files).await?;
    let added = match catalog_version_in(
        &app,
        &root,
        id,
        &target,
        &version,
        &identified,
        &claim.cancel,
    )
    .await?
    {
        Ok(added) if added.len() <= gamepad::MAX_ADDED => added,
        Ok(added) => {
            let root = root.clone();
            run_blocking(move || smooth_remove(&root, id, &added)).await?;
            return Err(gamepad_in_the_way());
        }
        Err(_) => return Err(gamepad_in_the_way()),
    };
    // A phone's game plays a gamepad without a mod too, but not with one that stops it.
    if let Some(phone) = &phone {
        let (mods, folder) = (Arc::clone(&mods), root.clone());
        let local = run_blocking(move || mods.content.local_jars(&folder, id))
            .await
            .unwrap_or_default();
        if phone.stopped_by(entry.project, &local) {
            run_blocking(move || smooth_remove(&root, id, &added)).await?;
            return Err(gamepad_none());
        }
    }
    let record = GamepadRecord {
        since: chrono::Utc::now(),
        part: entry.project.to_owned(),
        there: false,
        mods: added,
        loader_added: added_loader.is_some(),
    };
    let loader_change = added_loader.clone().map(Some);
    let result = state.set_gamepad(id, Some(record.clone()), loader_change);
    if result.is_err() {
        let _ = run_blocking(move || smooth_remove(&root, id, &record.mods)).await;
    }
    drop(claim);
    if result.is_ok() {
        let word = if request.payload.asked {
            "on_asked"
        } else {
            "on"
        };
        crate::stats::event(&state, crate::stats::Area::Gamepad, word);
        if added_loader.is_some() {
            crate::stats::event(&state, crate::stats::Area::Gamepad, "fabric_added");
            gamepad_install(&app, id);
        }
    }
    result
}

fn gamepad_in_the_way() -> crate::error::LauncherError {
    crate::error::LauncherError::invalid_input(
        "The gamepad mod wasn’t added so it wouldn’t break this installation’s mods.",
    )
}

/// Turns "Gamepad" off: the files it added go, and the Fabric it put in
/// goes too when the mods folder holds nothing else.
#[tauri::command]
pub async fn gamepad_off<R: Runtime>(
    app: AppHandle<R>,
    request: MutationRequest<crate::state::dto::GamepadPayload>,
) -> LauncherResult<InstanceSummary> {
    crate::state::ledger::validate_request_id(&request.request_id)?;
    let id = request.payload.instance_id;
    let state = app.state::<AppState>();
    let mods = mods(&app);
    let claim = mods.content.claim(id)?;
    state.activity().ensure_instance_idle(id)?;
    let (root, instance) = crate::mods::content::instance_of(&state, id)?;
    let Some(record) = instance.gamepad.clone() else {
        return Ok(InstanceSummary::new(&instance, false));
    };
    let fabric = instance
        .loader
        .as_ref()
        .is_some_and(|l| l.kind == crate::loader::LoaderKind::Fabric);
    let game = root.game_dir(id);
    let files = root.clone();
    let others = run_blocking(move || {
        smooth_remove(&files, id, &record.mods);
        crate::gamepad::others_in_mods(&game)
    })
    .await?;
    let take_loader = record.loader_added && fabric && !others;
    let result = state.set_gamepad(id, None, take_loader.then_some(None));
    drop(claim);
    if result.is_ok() {
        crate::stats::event(&state, crate::stats::Area::Gamepad, "off");
    }
    if result.is_ok() && take_loader {
        gamepad_install(&app, id);
    }
    result
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct ModsWorldPayload {
    pub instance_id: crate::storage::paths::InstanceId,
    pub version: String,
}

/// What adding a map from the catalog to an installation would do.
#[tauri::command]
pub async fn mods_world_plan<R: Runtime>(
    app: AppHandle<R>,
    payload: ModsWorldPayload,
) -> LauncherResult<crate::mods::world::WorldPlan> {
    let state = app.state::<AppState>();
    let (root, _) = crate::mods::content::instance_of(&state, payload.instance_id)?;
    let game = root.game_dir(payload.instance_id);
    let mut plan = crate::mods::world::plan(&mods(&app).client, &game, &payload.version).await?;
    // A metered connection: the plan says why it asks first.
    let settings = state.settings();
    let month_bytes = crate::traffic::month_total(&root);
    plan.approval = crate::traffic::caution(
        settings.metered,
        settings.metered_warn_mib,
        settings.monthly_limit_mib,
        month_bytes,
        plan.size,
    )
    .map(|reason| crate::state::dto::ApprovalRequest {
        bytes: plan.size,
        files: 1,
        reason,
        month_bytes,
        monthly_limit_mib: settings.monthly_limit_mib,
    });
    Ok(plan)
}

/// Adds a map from the catalog to an installation as a new world, as a job of
/// the content queue; progress goes to `emit`. Returns the world's
/// folder name.
async fn install_world<R: Runtime>(
    app: &AppHandle<R>,
    id: crate::storage::paths::InstanceId,
    version: &str,
    cancel: &crate::download::CancelToken,
    emit: &(dyn Fn(crate::mods::content::Progress) + Send + Sync),
) -> LauncherResult<String> {
    let mods = mods(app);
    let claim = mods.content.claim_with_cancel(id, cancel.clone())?;
    let state = app.state::<AppState>();
    state.activity().ensure_instance_idle(id)?;
    let (root, _) = crate::mods::content::instance_of(&state, id)?;
    let result = mods
        .content
        .install_world(&mods.client, &root, id, version, &claim.cancel, emit)
        .await;
    if result.is_ok() {
        crate::stats::note(
            &state,
            &crate::stats::Note::Catalog {
                kind: "world",
                source: None,
            },
        );
    }
    count_mods_error(&state, &result);
    if let Err(error) = &result {
        let phase = if error.code == crate::error::ErrorCode::OperationCancelled {
            "cancelled"
        } else {
            "failed"
        };
        emit(crate::mods::content::Progress {
            instance_id: id.to_string(),
            phase,
            files: 0,
            total_files: 0,
            bytes: 0,
            total_bytes: 0,
        });
    }
    drop(claim);
    result
}

fn picked_import(
    mods: &crate::mods::Mods,
) -> std::sync::MutexGuard<'_, Vec<crate::mods::import::Picked>> {
    mods.import
        .lock()
        .unwrap_or_else(std::sync::PoisonError::into_inner)
}

fn queued_imports(
    mods: &crate::mods::Mods,
) -> std::sync::MutexGuard<
    '_,
    std::collections::HashMap<crate::storage::paths::InstanceId, crate::mods::import::Picked>,
> {
    mods.queued_imports
        .lock()
        .unwrap_or_else(std::sync::PoisonError::into_inner)
}

fn nothing_picked() -> crate::error::LauncherError {
    crate::error::LauncherError::invalid_input("Choose what to move first.")
}

/// Picks a Prism Launcher or MultiMC instance or a folder of them, a game
/// or mods folder, or a zip of one in the native dialog, and reads what it
/// holds. The core keeps it for `mods_enqueue_import`. `Ok(None)` when the
/// dialog was closed. With `hand_over`, a world, mod or pack goes to the "Open file" sheet.
#[tauri::command]
pub async fn mods_import_pick<R: Runtime>(
    app: AppHandle<R>,
    folder: bool,
    title: Option<String>,
    hand_over: Option<bool>,
) -> LauncherResult<Option<crate::mods::import::BatchView>> {
    use tauri_plugin_dialog::DialogExt;
    let fallback = if folder {
        "Choose the instance or mods folder"
    } else {
        "Choose an archive (.zip or .mrpack)"
    };
    let title = window_title(title, fallback);
    if !folder {
        let filter = import_archive_filter(app.state::<AppState>().settings().language.as_str());
        let picked = crate::file_dialog::pick_file(&app, title, filter, IMPORT_ZIP_MAX)
            .await
            .map_err(crate::file_dialog::FileProblem::launcher_error)?;
        let Some(picked) = picked else {
            return Ok(None);
        };
        let (path, copy) = picked.into_parts();
        let view = match read_import(&app, path.clone()).await {
            Err(e) if hand_over == Some(true) => {
                return hand_to_sheet(&app, path, copy, e).await.map(Some);
            }
            read => read?,
        };
        // A phone's copy is read again by `mods_import_create`: it stays until the next pick.
        *import_copy() = Some(copy);
        return Ok(Some(view));
    }
    let handle = app.clone();
    let picked = tauri::async_runtime::spawn_blocking(move || {
        pick_folder(handle.dialog().file().set_title(title))
    })
    .await
    .map_err(|_| crate::error::LauncherError::internal("Couldn’t open the file picker."))?;
    let Some(path) = picked.and_then(|p| p.into_path().ok()) else {
        return Ok(None);
    };
    read_import(&app, path).await.map(Some)
}

/// The largest exported instance or world zip a phone copies from another app.
pub(crate) const IMPORT_ZIP_MAX: u64 = 8 * 1024 * 1024 * 1024;

/// A phone's copy of the zip picked last for the import.
fn import_copy() -> std::sync::MutexGuard<'static, Option<crate::file_dialog::PickedGuard>> {
    static COPY: std::sync::Mutex<Option<crate::file_dialog::PickedGuard>> =
        std::sync::Mutex::new(None);
    COPY.lock()
        .unwrap_or_else(std::sync::PoisonError::into_inner)
}

/// Reads the one folder or zip dropped on the window, as `mods_import_pick`
/// reads a picked one.
#[tauri::command]
pub async fn mods_import_dropped<R: Runtime>(
    app: AppHandle<R>,
) -> LauncherResult<crate::mods::import::BatchView> {
    let path = crate::dropped::take_one(&app.state::<crate::dropped::Dropped>())?;
    match read_import(&app, path.clone()).await {
        Err(e) => hand_to_sheet(&app, path, crate::file_dialog::PickedGuard::none(), e).await,
        read => read,
    }
}

/// A file that is no installation (`error`): the "Open file" sheet takes a world, a mod or a
/// pack, so the player is not turned away with a file the launcher can use.
async fn hand_to_sheet<R: Runtime>(
    app: &AppHandle<R>,
    path: std::path::PathBuf,
    copy: crate::file_dialog::PickedGuard,
    error: crate::error::LauncherError,
) -> LauncherResult<crate::mods::import::BatchView> {
    if error.code != crate::error::ErrorCode::InvalidInput {
        return Err(error);
    }
    let handle = app.clone();
    let taken = tauri::async_runtime::spawn_blocking(move || {
        path.is_file()
            && handle
                .state::<crate::opened::Opened>()
                .hand_over(path, copy)
    })
    .await
    .unwrap_or(false);
    if taken {
        Ok(crate::mods::import::BatchView::handed_over())
    } else {
        Err(error)
    }
}

/// A usual place of another launcher's instances, without its path.
#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ModsImportPlace {
    pub key: u32,
    pub launcher: &'static str,
    pub count: u32,
}

/// Looks where Prism Launcher and MultiMC keep their instances by default;
/// the core keeps the places for `mods_import_place`.
#[tauri::command]
pub async fn mods_import_places<R: Runtime>(
    app: AppHandle<R>,
) -> LauncherResult<Vec<ModsImportPlace>> {
    let data = app.path().data_dir().ok();
    let home = app.path().home_dir().ok();
    let places = tauri::async_runtime::spawn_blocking(move || {
        crate::mods::import::places(data.as_deref(), home.as_deref())
    })
    .await
    .map_err(|_| crate::error::LauncherError::internal("A file operation stopped unexpectedly."))?;
    let views: Vec<ModsImportPlace> = places
        .iter()
        .zip(0u32..)
        .map(|(place, key)| ModsImportPlace {
            key,
            launcher: place.launcher,
            count: place.count,
        })
        .collect();
    // The phone launchers installed here: their folders are read only once the
    // player allows it, so they come without a count (`mods_import_phone`).
    #[cfg(target_os = "android")]
    let views = {
        let mut views = views;
        let found = tauri::async_runtime::spawn_blocking(crate::file_dialog::phone_move::launchers)
            .await
            .unwrap_or_default();
        views.extend(
            found
                .iter()
                .copied()
                .zip(PHONE_KEYS..)
                .map(|(launcher, key)| ModsImportPlace {
                    key,
                    launcher,
                    count: 0,
                }),
        );
        *phone_places() = found;
        views
    };
    *mods(&app)
        .import_places
        .lock()
        .unwrap_or_else(std::sync::PoisonError::into_inner) =
        places.into_iter().map(|p| p.path).collect();
    Ok(views)
}

/// Reads the instances of a place `mods_import_places` found.
#[tauri::command]
pub async fn mods_import_place<R: Runtime>(
    app: AppHandle<R>,
    key: u32,
) -> LauncherResult<crate::mods::import::BatchView> {
    let path = mods(&app)
        .import_places
        .lock()
        .unwrap_or_else(std::sync::PoisonError::into_inner)
        .get(key as usize)
        .cloned()
        .ok_or_else(nothing_picked)?;
    read_import(&app, path).await
}

/// The keys of the phone launchers among the places.
#[cfg_attr(not(target_os = "android"), allow(dead_code))]
const PHONE_KEYS: u32 = 1_000_000;

/// The phone launchers `mods_import_places` found, by their key's order.
#[cfg_attr(not(target_os = "android"), allow(dead_code))]
fn phone_places() -> std::sync::MutexGuard<'static, Vec<&'static str>> {
    static PLACES: std::sync::Mutex<Vec<&'static str>> = std::sync::Mutex::new(Vec::new());
    PLACES
        .lock()
        .unwrap_or_else(std::sync::PoisonError::into_inner)
}

/// The copy of a phone launcher's folder the builds read last come from.
fn phone_mirror() -> std::sync::MutexGuard<'static, Option<crate::mods::import::phone::Mirror>> {
    static MIRROR: std::sync::Mutex<Option<crate::mods::import::phone::Mirror>> =
        std::sync::Mutex::new(None);
    MIRROR
        .lock()
        .unwrap_or_else(std::sync::PoisonError::into_inner)
}

/// Ends a move from a phone launcher: its copy leaves the cache, unless builds read
/// from it still wait in "Downloads" to be brought in.
fn end_phone_move(mods: &crate::mods::Mods) {
    if !queued_imports(mods).is_empty() {
        return;
    }
    if let Some(mirror) = phone_mirror().take() {
        mirror.remove();
        #[cfg(target_os = "android")]
        crate::file_dialog::phone_move::forget();
    }
}

/// Reads the builds of a phone launcher `mods_import_places` found: Android's
/// folder window opens on its folder, and once the player allows it the first pass
/// copies what tells the builds apart. `Ok(None)` when the player cancelled or chose
/// another folder.
#[tauri::command]
pub async fn mods_import_phone<R: Runtime>(
    app: AppHandle<R>,
    key: u32,
) -> LauncherResult<Option<crate::mods::import::BatchView>> {
    #[cfg(target_os = "android")]
    {
        use crate::file_dialog::phone_move::{Read, read};
        let launcher = key
            .checked_sub(PHONE_KEYS)
            .and_then(|i| phone_places().get(i as usize).copied())
            .ok_or_else(nothing_picked)?;
        let ours = mods(&app);
        // An import whose installation is gone (removed after it failed or was
        // stopped) waits for nothing.
        {
            let state = app.state::<AppState>();
            queued_imports(&ours).retain(|id, _| state.instance(*id).is_some());
        }
        // Builds read from the copy now may still wait in "Downloads": a new read would
        // take that copy away from them.
        if phone_mirror().is_some() && !queued_imports(&ours).is_empty() {
            return Err(crate::error::LauncherError::invalid_input(
                "Wait until the builds in Downloads are imported.",
            ));
        }
        end_phone_move(&ours);
        let answer = tauri::async_runtime::spawn_blocking(move || read(launcher))
            .await
            .map_err(|_| crate::error::LauncherError::internal("Couldn’t open the file picker."))?
            .map_err(crate::file_dialog::FileProblem::launcher_error)?;
        let Read::Copied { mirror, game, free } = answer else {
            return Ok(None);
        };
        let held = mirror.clone();
        let read = tauri::async_runtime::spawn_blocking(move || {
            let mut batch = crate::mods::import::read_all(&game)?;
            held.confine(&mut batch);
            if batch.picked.is_empty() {
                return Err(crate::error::LauncherError::invalid_input(
                    "No modpacks were found in this launcher’s folder.",
                ));
            }
            Ok(batch)
        })
        .await
        .map_err(|_| {
            crate::error::LauncherError::internal("A file operation stopped unexpectedly.")
        })?;
        let batch = match read {
            Ok(batch) => batch,
            Err(e) => {
                mirror.remove();
                crate::file_dialog::phone_move::forget();
                return Err(e);
            }
        };
        let mut view = batch.view();
        view.free_bytes = Some(free);
        *picked_import(&mods(&app)) = batch.picked;
        *phone_mirror() = Some(mirror);
        Ok(Some(view))
    }
    #[cfg(not(target_os = "android"))]
    {
        let _ = (app, key);
        Err(nothing_picked())
    }
}

async fn read_import<R: Runtime>(
    app: &AppHandle<R>,
    path: std::path::PathBuf,
) -> LauncherResult<crate::mods::import::BatchView> {
    // Another pick ends a move from a phone launcher.
    end_phone_move(&mods(app));
    let read = tauri::async_runtime::spawn_blocking(move || crate::mods::import::read_all(&path))
        .await
        .map_err(|_| {
            crate::error::LauncherError::internal("A file operation stopped unexpectedly.")
        })??;
    let view = read.view();
    *picked_import(&mods(app)) = read.picked;
    Ok(view)
}

/// The files dropped on a field of the window, read by the core: a
/// file up to `max_bytes` whole, a larger one its last `tail_bytes` or
/// nothing. The core bounds both and the number of files.
#[tauri::command]
pub async fn dropped_files<R: Runtime>(
    app: AppHandle<R>,
    max_bytes: u64,
    tail_bytes: u64,
) -> LauncherResult<Vec<crate::dropped::DroppedFile>> {
    let handle = app.clone();
    tauri::async_runtime::spawn_blocking(move || {
        crate::dropped::take_files(
            &handle.state::<crate::dropped::Dropped>(),
            max_bytes,
            tail_bytes,
        )
    })
    .await
    .map_err(|_| crate::error::LauncherError::internal("A file operation stopped unexpectedly."))?
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct ModsImportCreatePayload {
    /// Which of the picked instances.
    pub key: u32,
    pub display_name: String,
    pub game_version: String,
    pub loader: Option<crate::loader::LoaderKind>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct ModsImportApplyPayload {
    pub instance_id: crate::storage::paths::InstanceId,
}

/// Runs an imported build's `.mrpack` download + local file copy + jar-mod
/// registration inside `InstallService`, forwarding live progress to `phase`.
async fn run_import_apply_with_phase<R: Runtime>(
    app: &AppHandle<R>,
    mods: &crate::mods::Mods,
    root: &crate::storage::paths::DataRoot,
    id: crate::storage::paths::InstanceId,
    picked: crate::mods::import::Picked,
    cancel: &crate::download::CancelToken,
    phase: &crate::install::service::PhaseCallback<'_>,
) -> LauncherResult<crate::mods::import::Report> {
    use tauri::Emitter;
    let state = app.state::<AppState>();
    let game = root.game_dir(id);
    let emitter = app.clone();
    let mrpack_files = picked.mrpack_files().to_vec();
    let dl_summary = if !mrpack_files.is_empty() {
        crate::mods::online(&state)?;
        let harmful = mods.harmful().await.map_err(|_| {
            crate::error::LauncherError::new(
                ErrorCode::ServiceUnavailable,
                "Couldn’t check the catalog to see if this mod is safe. Try again when you’re online.",
            )
        })?;
        let dl_emitter = emitter.clone();
        let emit_dl = |progress: crate::mods::content::Progress| {
            phase(
                crate::state::dto::InstallState::DownloadingMods,
                Some((progress.files, progress.total_files)),
            );
            let _ = dl_emitter.emit(crate::mods::PROGRESS_EVENT, progress);
        };
        crate::mods::import::mrpack::download(
            &mods.client,
            &mods.content,
            root,
            id,
            &mrpack_files,
            &harmful,
            cancel,
            &emit_dl,
        )
        .await?
    } else {
        crate::mods::import::mrpack::DownloadSummary::default()
    };

    // Builds of a phone launcher that share one game folder share its worlds and
    // packs: the copy of them stays until the last of those builds is in.
    let shared_later = queued_imports(mods)
        .iter()
        .any(|(other, queued)| *other != id && queued.path() == picked.path());
    let (tx, mut rx) = tokio::sync::mpsc::unbounded_channel::<(u64, u64)>();
    let copy_root = root.clone();
    let copy_cancel = cancel.clone();
    let copy_emitter = emitter.clone();
    let copy_task = tauri::async_runtime::spawn_blocking(move || -> LauncherResult<_> {
        let emit = move |progress: crate::mods::content::Progress| {
            let _ = tx.send((progress.files, progress.total_files));
            let _ = copy_emitter.emit(crate::mods::PROGRESS_EVENT, progress);
        };
        // A build from a phone launcher: its worlds, screenshots and packs come from
        // that launcher's folder now.
        let mirror = phone_mirror().clone().filter(|m| m.holds(picked.path()));
        if let Some(mirror) = &mirror {
            #[cfg(target_os = "android")]
            crate::file_dialog::phone_move::fill(&mirror.second_pass(picked.path()))
                .map_err(crate::file_dialog::FileProblem::launcher_error)?;
            #[cfg(not(target_os = "android"))]
            let _ = mirror;
        }
        let picked = if mirror.is_some() {
            crate::mods::import::listed_again(picked)?
        } else {
            crate::mods::import::listed(picked)?
        };
        let mut report = crate::mods::import::copy(&picked, &game, id, &copy_cancel, &emit)?;
        if let Some(mirror) = mirror.as_ref().filter(|_| !shared_later) {
            mirror.moved(picked.path());
        }
        let (jar_mods, left) =
            crate::mods::import::take_jar_mods(&picked, &copy_root, id, &copy_cancel)?;
        report.left_out += left;
        let _ = crate::mods::import::report::save_record(&copy_root, id, &picked);
        Ok((report, jar_mods))
    });
    while let Some((done, total)) = rx.recv().await {
        phase(
            crate::state::dto::InstallState::UnpackingPack,
            Some((done, total)),
        );
    }
    let (mut report, jar_mods) = copy_task.await.map_err(|_| {
        crate::error::LauncherError::internal("A file operation stopped unexpectedly.")
    })??;
    report.files += dl_summary.files;
    report.kept += dl_summary.kept;
    report.left_out += dl_summary.left_out;
    if !jar_mods.is_empty() {
        let ((), instance) = state.try_update_instance(id, |instance| {
            for item in jar_mods {
                if crate::jar_mods::add(&mut instance.jar_mods, item).is_ok() {
                    report.jar_mods += 1;
                }
            }
            Ok(())
        })?;
        crate::jar_mods::sweep(root, id, &instance.jar_mods);
    }
    Ok(report)
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct ModsEnqueueImportPayload {
    pub builds: Vec<ModsImportCreatePayload>,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ModsImportQueued {
    pub instances: Vec<InstanceSummary>,
    pub operations: Vec<crate::install::service::OperationStarted>,
    /// Builds not brought in because one of them failed after others were: their
    /// keys, to pick again, and why.
    pub left: Vec<u32>,
    pub error: Option<LauncherError>,
}

/// One picked build, checked and ready to be made.
struct ImportBuild {
    key: u32,
    name: String,
    game: String,
    loader: Option<crate::loader::LoaderChoice>,
    count: u32,
    group: Option<String>,
}

/// Creates installations for one or more picked imports, records `PendingSetup::Import`,
/// moves their source descriptors into `queued_imports`, and enqueues them in order
/// in `InstallService` so files + Minecraft/loader/Java install in the background.
/// Every build is checked before the first is made; when making one fails after
/// others were, the answer says which are in and which are left.
#[tauri::command]
pub async fn mods_enqueue_import<R: Runtime>(
    app: AppHandle<R>,
    sources: State<'_, Sources>,
    installer: State<'_, Installer>,
    request: MutationRequest<ModsEnqueueImportPayload>,
) -> LauncherResult<ModsImportQueued> {
    crate::state::ledger::validate_request_id(&request.request_id)?;
    let builds = request.payload.builds;
    if builds.is_empty() {
        return Err(nothing_picked());
    }
    let mods = mods(&app);
    let root = app
        .state::<AppState>()
        .data_root()
        .ok_or_else(|| LauncherError::internal("The data folder isn’t ready yet."))?;
    let service = installer.get()?;

    let mut checked = Vec::with_capacity(builds.len());
    for build in builds {
        let key = build.key;
        let (hint_kind, hint, count, group) = {
            let picked = picked_import(&mods);
            let picked = picked
                .iter()
                .find(|p| p.found.key == key)
                .ok_or_else(nothing_picked)?;
            if picked.instance.is_some() {
                return Err(crate::error::LauncherError::invalid_input(
                    "There’s already an installation for this.",
                ));
            }
            (
                picked.found.loader,
                picked.loader_hint.clone(),
                picked.found.mods,
                picked.group.clone(),
            )
        };
        let name = crate::validation::validate_display_name(&build.display_name)?;
        if !crate::loader::valid_version(&build.game_version) {
            return Err(crate::error::LauncherError::invalid_input(
                "Choose a Minecraft version.",
            ));
        }
        let loader = match build.loader {
            Some(kind) => {
                let kind = kind.for_game(&build.game_version);
                let hint_kind = hint_kind.map(|k| k.for_game(&build.game_version));
                let list = sources
                    .get()?
                    .loader_versions(kind, &build.game_version)
                    .await?;
                let hint = hint.as_deref().filter(|_| hint_kind == Some(kind));
                let version =
                    crate::mods::import::pick_loader_version(&list, hint).ok_or_else(|| {
                        crate::error::LauncherError::invalid_input(
                            "This mod loader has no version for this Minecraft version.",
                        )
                    })?;
                Some(crate::loader::LoaderChoice { kind, version })
            }
            None => None,
        };
        checked.push(ImportBuild {
            key,
            name,
            game: build.game_version,
            loader,
            count,
            group,
        });
    }

    let mut queued = ModsImportQueued {
        instances: Vec::with_capacity(checked.len()),
        operations: Vec::with_capacity(checked.len()),
        left: Vec::new(),
        error: None,
    };
    let keys: Vec<u32> = checked.iter().map(|b| b.key).collect();
    for (idx, build) in checked.into_iter().enumerate() {
        let request_id = if idx == 0 {
            request.request_id.clone()
        } else {
            uuid::Uuid::new_v4().to_string()
        };
        match enqueue_one_import(&app, &mods, service, &root, request_id, build).await {
            Ok((summary, op)) => {
                queued.instances.push(summary);
                queued.operations.push(op);
            }
            Err(error) if idx > 0 => {
                queued.left = keys[idx..].to_vec();
                queued.error = Some(error);
                break;
            }
            Err(error) => return Err(error),
        }
    }
    Ok(queued)
}

/// Makes one checked build's installation and puts it in the install queue.
async fn enqueue_one_import<R: Runtime>(
    app: &AppHandle<R>,
    mods: &crate::mods::Mods,
    service: &crate::install::service::InstallService,
    root: &crate::storage::paths::DataRoot,
    request_id: String,
    build: ImportBuild,
) -> LauncherResult<(InstanceSummary, crate::install::service::OperationStarted)> {
    let ImportBuild {
        key,
        name,
        game,
        loader,
        count,
        group,
    } = build;
    let create = MutationRequest {
        request_id,
        payload: CreateInstancePayload {
            liteloader: false,
            display_name: name,
            version_id: game,
            loader,
        },
    };
    let summary = blocking(app.clone(), move |state| {
        let summary = state.create_instance_with(create, count)?;
        if let Some(group) = group {
            state.place_imported(summary.id, &group);
            return Ok(state
                .snapshot()
                .instances
                .into_iter()
                .find(|i| i.id == summary.id)
                .unwrap_or(summary));
        }
        Ok(summary)
    })
    .await?;

    let taken = {
        let mut list = picked_import(mods);
        let pos = list
            .iter()
            .position(|p| p.found.key == key)
            .ok_or_else(nothing_picked)?;
        let mut item = list.remove(pos);
        item.instance = Some(summary.id);
        item
    };
    queued_imports(mods).insert(summary.id, taken);
    let op = enqueue_with_setup(
        service,
        root,
        &uuid::Uuid::new_v4().to_string(),
        summary.id,
        &crate::mods::pending::PendingSetup::Import,
    )
    .inspect_err(|_| {
        queued_imports(mods).remove(&summary.id);
    })?;
    Ok((summary, op))
}

/// What the catalog knows of a picked source's mods, resource packs and
/// shaders, before anything is copied. `deep` also asks the catalog
/// to look for what it lacks and each mod by its ID, for `game` and
/// `loader`; without, only what it knows is counted (the list of many
/// builds). A harmful file found is turned off when it is copied.
#[tauri::command]
pub async fn mods_import_check<R: Runtime>(
    app: AppHandle<R>,
    key: u32,
    deep: bool,
    game: Option<String>,
    loader: Option<crate::loader::LoaderKind>,
) -> LauncherResult<crate::mods::import::report::ImportReport> {
    use crate::mods::import::{self, report};
    crate::mods::online(&app.state::<AppState>())?;
    let mods = mods(&app);
    let (picked, scanned) = {
        let all = picked_import(&mods);
        let picked = all
            .iter()
            .find(|p| p.found.key == key)
            .cloned()
            .ok_or_else(nothing_picked)?;
        let scanned = picked.scanned.clone();
        (picked, scanned)
    };
    let left = picked.found.left;
    let source = picked.source().to_path_buf();
    let same = |p: &crate::mods::import::Picked| p.found.key == key && p.source() == source;
    let scanned = match scanned {
        Some(scanned) => scanned,
        None => {
            let scanned = tauri::async_runtime::spawn_blocking(move || {
                import::listed(picked).map(|p| report::scan_source(&p))
            })
            .await
            .map_err(|_| {
                crate::error::LauncherError::internal("A file operation stopped unexpectedly.")
            })??;
            if let Some(p) = picked_import(&mods).iter_mut().find(|p| same(p)) {
                p.scanned = Some(scanned.clone());
            }
            scanned
        }
    };
    let harmful = mods.harmful().await.unwrap_or_default();
    if let Some(p) = picked_import(&mods).iter_mut().find(|p| same(p)) {
        p.off = report::harmful_paths(&scanned, &harmful);
    }
    let target = game
        .filter(|g| crate::loader::valid_version(g))
        .map(|game| crate::mods::content::Target {
            game,
            loader,
            loader_version: None,
        });
    let total = u32::try_from(scanned.len()).unwrap_or(u32::MAX);
    let mut found = report::build(
        &mods.client,
        total,
        &scanned,
        &harmful,
        target.as_ref(),
        deep,
    )
    .await?;
    found.left = left;
    Ok(found)
}

/// What came over when the installation was brought in, for the
/// band in its Installed tab: `None` when it was not brought in, or the
/// player closed the band.
#[tauri::command]
pub async fn mods_import_report<R: Runtime>(
    app: AppHandle<R>,
    instance_id: crate::storage::paths::InstanceId,
) -> LauncherResult<Option<crate::mods::import::report::ImportReport>> {
    use crate::mods::import::report;
    let state = app.state::<AppState>();
    let (root, instance) = crate::mods::content::instance_of(&state, instance_id)?;
    let Some(record) = report::load_record(&root, instance_id).filter(|r| !r.closed) else {
        return Ok(None);
    };
    crate::mods::online(&state)?;
    let mods = mods(&app);
    let target = crate::mods::content::Target::of(&instance);
    let (total, scanned) = {
        let mods = Arc::clone(&mods);
        let record = record.clone();
        tauri::async_runtime::spawn_blocking(move || {
            report::scan_instance(&mods.content, &root, instance_id, &record)
        })
        .await
        .map_err(|_| {
            crate::error::LauncherError::internal("A file operation stopped unexpectedly.")
        })?
    };
    let harmful = mods.harmful().await.unwrap_or_default();
    let mut found =
        report::build(&mods.client, total, &scanned, &harmful, Some(&target), true).await?;
    found.from = report::from_of(&record);
    found.left = record.left.into();
    Ok(Some(found))
}

/// Closes the band of an installation brought in.
#[tauri::command]
pub async fn mods_import_close<R: Runtime>(
    app: AppHandle<R>,
    instance_id: crate::storage::paths::InstanceId,
) -> LauncherResult<()> {
    blocking(app, move |state| {
        let (root, _) = crate::mods::content::instance_of(state, instance_id)?;
        crate::mods::import::report::close_record(&root, instance_id)
    })
    .await
}

/// A modpack version as the catalog has it (stage 3). `prepare` asks the
/// catalog to keep its files; the interface does that once, then looks
/// without it every few seconds until the pack is ready.
#[tauri::command]
pub async fn mods_pack<R: Runtime>(
    app: AppHandle<R>,
    version: String,
    prepare: bool,
) -> LauncherResult<crate::mods::pack::PackInfo> {
    let state = app.state::<AppState>();
    let mut info = mods(&app).client.pack(&version, prepare).await?;
    // A metered connection: the pack says why it asks first.
    if info.ready()
        && let Some(root) = state.data_root()
    {
        let settings = state.settings();
        let month_bytes = crate::traffic::month_total(&root);
        info.approval = crate::traffic::caution(
            settings.metered,
            settings.metered_warn_mib,
            settings.monthly_limit_mib,
            month_bytes,
            info.total_bytes,
        )
        .map(|reason| crate::state::dto::ApprovalRequest {
            bytes: info.total_bytes,
            files: info.total + 1,
            reason,
            month_bytes,
            monthly_limit_mib: settings.monthly_limit_mib,
        });
    }
    Ok(info)
}

/// The files of a ready modpack version the player may untick before it
/// goes in, for the list "Pack mods".
#[tauri::command]
pub async fn mods_pack_items<R: Runtime>(
    app: AppHandle<R>,
    version: String,
) -> LauncherResult<Vec<crate::mods::pack::PackItem>> {
    let info = mods(&app).client.pack(&version, false).await?;
    if !info.ready() {
        return Err(crate::error::LauncherError::invalid_input(
            "The catalog is still preparing this modpack. Try again soon.",
        ));
    }
    Ok(crate::mods::pack::items(&info))
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct ModsPackInstancePayload {
    pub version: String,
    pub display_name: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct ModsApplyPackPayload {
    pub instance_id: crate::storage::paths::InstanceId,
    pub version: String,
    /// The code the pack was shared by (`mods::share`): a pack never shown
    /// in the catalog, named as the code names it.
    #[serde(default)]
    pub share: Option<String>,
    /// Files the player unticked in "Pack mods": put in turned
    /// off. Without it the ones the pack marks optional are.
    #[serde(default)]
    pub off: Option<Vec<String>>,
    /// The player chose to update without the copy of the installation.
    #[serde(default)]
    pub without_copy: bool,
}

/// A ready modpack version checked against an installation: the same
/// Minecraft version and kind of loader. Returns the pack, its loader and who
/// it is.
/// The parent wants their PIN before another player's file goes in,
/// and it is not entered yet.
fn parent_pin_needed() -> bool {
    let parental = crate::parental::shared();
    parental.players_mods() == crate::parental::PlayersMods::Pin && !parental.unlocked()
}

/// The refusal the interface answers by asking for the parent's PIN.
fn parent_pin_refusal() -> LauncherError {
    LauncherError::new(
        crate::error::ErrorCode::PermissionDenied,
        "A parent’s PIN is needed to install a file another player made.",
    )
    .with_detail("parental", "pin")
}

/// A pack that brings files players shared as their own goes in only as the
/// parent allows other players' files, as one such file does.
fn players_files_allowed(info: &crate::mods::pack::PackInfo) -> LauncherResult<()> {
    if info.files.iter().any(|f| f.players) && parent_pin_needed() {
        return Err(parent_pin_refusal());
    }
    Ok(())
}

async fn pack_for(
    client: &crate::mods::Client,
    instance: &crate::storage::models::InstanceFile,
    version: &str,
    share: Option<&str>,
    follow: bool,
) -> LauncherResult<(
    crate::mods::pack::PackInfo,
    Option<crate::loader::LoaderChoice>,
    crate::mods::pack::PackMeta,
)> {
    use crate::mods::Catalog;
    let info = client.pack(version, false).await?;
    if !info.ready() {
        return Err(crate::error::LauncherError::invalid_input(
            "The catalog is still preparing this modpack. Try again soon.",
        ));
    }
    players_files_allowed(&info)?;
    let loader = info.loader_choice()?;
    // A pack updated by its code may move to another Minecraft version or
    // loader: the installation follows it (stage 3), to a version
    // checked before any file changes.
    if follow
        && !info
            .game
            .as_deref()
            .is_some_and(crate::loader::valid_version)
    {
        return Err(crate::error::LauncherError::invalid_input(
            "This modpack uses a Minecraft version the launcher doesn’t know.",
        ));
    }
    if !follow
        && (info.game.as_deref() != Some(instance.version_id.as_str())
            || loader.as_ref().map(|l| l.kind) != instance.loader.as_ref().map(|l| l.kind))
    {
        return Err(crate::error::LauncherError::invalid_input(
            "This modpack needs a different Minecraft version or mod loader than this installation has.",
        ));
    }
    let found = client.version(version).await?;
    let meta = pack_meta(client, &found, share).await?;
    Ok((info, loader, meta))
}

/// Who a pack version is: from the catalog's page, or as the code it was
/// shared by names it.
async fn pack_meta(
    client: &crate::mods::Client,
    found: &crate::mods::Version,
    share: Option<&str>,
) -> LauncherResult<crate::mods::pack::PackMeta> {
    use crate::mods::Catalog;
    Ok(match share {
        // Shared by a code: the pack is not in the catalog's pages.
        Some(code) => {
            let shared = client.shared(code).await?;
            if shared.version != found.id || shared.project != found.project_id {
                return Err(crate::error::LauncherError::invalid_input(
                    "This code is now for a different version of the pack. Enter the code again.",
                ));
            }
            crate::mods::pack::PackMeta {
                project_id: found.project_id.clone(),
                version_id: found.id.clone(),
                title: crate::mods::line(&shared.title, 256),
                version_number: crate::mods::line(&found.number, 128),
                icon: None,
                share: crate::mods::share::read_code(code),
            }
        }
        None => {
            let project = client.project(&found.project_id).await?;
            crate::mods::pack::PackMeta::new(&project, found)?
        }
    })
}

/// Takes a pack's graphics into its installation: what its author set,
/// or for a pack of another launcher the game's own `preferredGraphicsBackend` in
/// the `options.txt` it brought. Vulkan that crashed on this device is not taken.
fn take_pack_graphics(
    state: &AppState,
    root: &crate::storage::paths::DataRoot,
    id: crate::storage::paths::InstanceId,
    info: &crate::mods::pack::PackInfo,
    phone_refused: bool,
) {
    let mut pack = info.graphics;
    if pack == crate::graphics::PackGraphics::default() {
        let brought = crate::mods::content::load_lock(root, id)
            .pack
            .is_some_and(|p| p.overrides.iter().any(|e| e.path == "options.txt"));
        if brought {
            let preferred = crate::graphics::folder(&root.game_dir(id)).preferred;
            pack = crate::graphics::PackGraphics {
                pc: preferred,
                phone: preferred,
            };
        }
    }
    let (here, other) = pack.here();
    let vulkan_failed = state.instance_ids().into_iter().any(|other| {
        state
            .instance(other)
            .is_some_and(|i| i.graphics.vulkan_crashed)
    });
    // On a phone a pack's Vulkan goes only where "Smoothest" would pick it: the
    // phone's driver has all the game needs, its chip is verified and Vulkan did not
    // fail here.
    let vulkan_failed =
        vulkan_failed || (here == Some(crate::graphics::Backend::Vulkan) && phone_refused);
    let _ = state.update_instance(id, |i| {
        i.graphics.take_pack(here, other, vulkan_failed);
    });
}

/// Applies the catalog's recorded self-fix (memory and Java major) to an
/// installation after installing or updating a modpack version.
/// Never lowers a player's higher memory setting or overwrites an explicit
/// Java major choice.
fn take_pack_fix(
    state: &AppState,
    id: crate::storage::paths::InstanceId,
    info: &crate::mods::pack::PackInfo,
) {
    let Some(fix) = info.check_fix() else {
        return;
    };
    if fix.memory_mib.is_none() && fix.java_major.is_none() {
        return;
    }
    let bounds = crate::validation::MemoryPolicy::detect().ok();
    let _ = state.update_instance(id, |i| {
        if let Some(mib) = fix.memory_mib {
            let clamped = match &bounds {
                Some(policy) => mib.clamp(policy.min_heap_mib, policy.max_heap_mib),
                None => mib,
            };
            if i.max_heap_mib < clamped {
                crate::state::shared::own_memory(i, clamped);
            }
        }
        if let Some(major) = fix.java_major
            && i.java_major.is_none()
        {
            i.java_major = Some(major);
        }
    });
}

/// Puts a pack's files in with progress as `mods://progress`, and says when
/// it stopped.
#[allow(clippy::too_many_arguments)]
async fn run_pack<R: Runtime>(
    app: &AppHandle<R>,
    mods: &crate::mods::Mods,
    root: &crate::storage::paths::DataRoot,
    id: crate::storage::paths::InstanceId,
    info: &crate::mods::pack::PackInfo,
    meta: crate::mods::pack::PackMeta,
    picks: crate::mods::pack::PackPicks,
    cancel: &crate::download::CancelToken,
) -> LauncherResult<crate::mods::pack::PackReport> {
    let (report, _) =
        run_pack_with_sink(app, mods, root, id, info, meta, picks, cancel, None, None).await?;
    Ok(report)
}

#[allow(clippy::too_many_arguments)]
async fn run_pack_with_sink<R: Runtime>(
    app: &AppHandle<R>,
    mods: &crate::mods::Mods,
    root: &crate::storage::paths::DataRoot,
    id: crate::storage::paths::InstanceId,
    info: &crate::mods::pack::PackInfo,
    meta: crate::mods::pack::PackMeta,
    picks: crate::mods::pack::PackPicks,
    cancel: &crate::download::CancelToken,
    sink: Option<&dyn crate::download::ProgressSink>,
    phase: Option<&crate::install::service::PhaseCallback<'_>>,
) -> LauncherResult<(
    crate::mods::pack::PackReport,
    crate::download::DownloadReport,
)> {
    use tauri::Emitter;
    let emitter = app.clone();
    let emit = move |progress: crate::mods::content::Progress| {
        if let Some(report_phase) = phase
            && progress.phase == "unpacking"
        {
            report_phase(
                crate::state::dto::InstallState::UnpackingPack,
                Some((progress.files, progress.total_files)),
            );
        }
        let _ = emitter.emit(crate::mods::PROGRESS_EVENT, progress);
    };
    let result = mods
        .content
        .apply_pack_with_sink(root, id, info, meta, &picks, cancel, sink, &emit)
        .await;
    if result.is_ok() {
        // The phone's check may run the first time on a system build and wait up to its
        // own time limit, so it runs off the async workers.
        let phone_refused = if crate::smooth::PHONE {
            let version = app
                .state::<AppState>()
                .instance(id)
                .map(|i| i.version_id.clone());
            let root = root.clone();
            tauri::async_runtime::spawn_blocking(move || {
                version.is_none_or(|v| crate::phone_vulkan::for_phone(&root, &v).verdict.is_err())
            })
            .await
            .unwrap_or(true)
        } else {
            false
        };
        let state = app.state::<AppState>();
        take_pack_graphics(&state, root, id, info, phone_refused);
        take_pack_fix(&state, id, info);
    }
    if let Err(error) = &result {
        let phase_name = if error.code == crate::error::ErrorCode::OperationCancelled {
            "cancelled"
        } else {
            "failed"
        };
        emit(crate::mods::content::Progress {
            instance_id: id.to_string(),
            phase: phase_name,
            files: 0,
            total_files: 0,
            bytes: 0,
            total_bytes: 0,
        });
    }
    result
}

#[derive(Debug, Clone, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct ModsEnqueuePackPayload {
    /// Existing installation when updating a pack; `None` creates a new one.
    #[serde(default)]
    pub instance_id: Option<crate::storage::paths::InstanceId>,
    /// Name for a new installation (used when `instance_id` is `None`).
    #[serde(default)]
    pub display_name: Option<String>,
    pub version: String,
    #[serde(default)]
    pub share: Option<String>,
    #[serde(default)]
    pub off: Option<Vec<String>>,
    #[serde(default)]
    pub update: bool,
    #[serde(default)]
    pub without_copy: bool,
    #[serde(default)]
    pub launch_after: bool,
    /// An update's picks for the player's own mods.
    #[serde(default)]
    pub yours: Option<Vec<crate::mods::changes::YoursPick>>,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ModsPackQueued {
    pub instance: InstanceSummary,
    pub operation: crate::install::service::OperationStarted,
}

/// Non-blocking modpack install or update: creates the installation when needed,
/// persists `pending-setup.json` for crash/cancel resumability, and queues a
/// single-pass `Install` operation in [`crate::install::service::InstallService`].
#[tauri::command]
pub async fn mods_enqueue_pack_install<R: Runtime>(
    app: AppHandle<R>,
    request: MutationRequest<ModsEnqueuePackPayload>,
) -> LauncherResult<ModsPackQueued> {
    crate::state::ledger::validate_request_id(&request.request_id)?;
    let payload = request.payload;
    let state = app.state::<AppState>();
    crate::mods::online(&state)?;
    let installer_state = app.state::<Installer>();
    let installer = installer_state.get()?;
    let root = state.require_data_root()?;

    let (instance, created_now) = if payload.update {
        let id = payload
            .instance_id
            .ok_or_else(|| LauncherError::invalid_input("Choose an installation to update."))?;
        let summary = state
            .snapshot()
            .instances
            .into_iter()
            .find(|i| i.id == id)
            .ok_or_else(|| {
                LauncherError::new(
                    ErrorCode::InstanceNotFound,
                    "This installation no longer exists.",
                )
            })?;
        // Ensure this installation is actually a modpack before queueing.
        if crate::mods::content::load_lock(&root, id).pack.is_none() {
            return Err(LauncherError::invalid_input(
                "This installation was not made from a modpack.",
            ));
        }
        // Asked here, not once the update runs in the queue: the dialog asks for it.
        if parent_pin_needed() {
            players_files_allowed(&mods(&app).client.pack(&payload.version, false).await?)?;
        }
        (summary, false)
    } else {
        let display_name = payload.display_name.unwrap_or_default().trim().to_owned();
        let info = mods(&app).client.pack(&payload.version, false).await?;
        if !info.ready() {
            return Err(LauncherError::invalid_input(
                "The catalog is still preparing this modpack. Try again soon.",
            ));
        }
        players_files_allowed(&info)?;
        let loader = info.loader_choice()?;
        let game = info.game.clone().unwrap_or_default();
        let create = MutationRequest {
            request_id: request.request_id.clone(),
            payload: CreateInstancePayload {
                liteloader: false,
                display_name,
                version_id: game,
                loader,
            },
        };
        blocking(app.clone(), move |state| {
            let before: std::collections::HashSet<_> = state.instance_ids().into_iter().collect();
            let summary = state.create_instance_with(create, info.mods)?;
            let created_now = !before.contains(&summary.id);
            Ok((summary, created_now))
        })
        .await?
    };

    if let Some(picks) = &payload.yours {
        crate::mods::changes::check_picks(picks)?;
    }
    let setup = crate::mods::pending::PendingSetup::Pack {
        version: payload.version,
        share: payload.share,
        off: payload.off,
        update: payload.update,
        without_copy: payload.without_copy,
        launch_after: payload.launch_after,
        yours: payload.yours.filter(|_| payload.update),
    };
    // The install queue keeps its own record of requests, apart from the ledger that
    // made the installation, so the same request ID serves both and a retry stays one.
    let operation =
        match enqueue_with_setup(installer, &root, &request.request_id, instance.id, &setup) {
            Ok(operation) => operation,
            Err(error) => {
                if created_now {
                    // Only remove a brand-new installation that has no active or queued work.
                    let id = instance.id;
                    let _ = blocking(app.clone(), move |state| {
                        let busy = state
                            .activity()
                            .current()
                            .is_some_and(|a| a.instance_id == Some(id))
                            || state.queue().iter().any(|q| q.instance_id == id);
                        if !busy {
                            let _ = state.remove_instance(id);
                        }
                        Ok(())
                    })
                    .await;
                }
                return Err(error);
            }
        };
    Ok(ModsPackQueued {
        instance,
        operation,
    })
}

#[derive(Debug, Clone, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct ModsRetryWithoutCopyPayload {
    pub instance_id: crate::storage::paths::InstanceId,
}

/// Retries a pending modpack update whose pre-update backup failed with
/// `without_copy = true`, re-queueing it in `InstallService`.
#[tauri::command]
pub async fn mods_retry_pack_without_copy<R: Runtime>(
    app: AppHandle<R>,
    request: MutationRequest<ModsRetryWithoutCopyPayload>,
) -> LauncherResult<crate::install::service::OperationStarted> {
    crate::state::ledger::validate_request_id(&request.request_id)?;
    let id = request.payload.instance_id;
    let state = app.state::<AppState>();
    let root = state.require_data_root()?;
    let installer_state = app.state::<Installer>();
    let installer = installer_state.get()?;
    let Some(mut setup) = crate::mods::pending::load(&root, id) else {
        return Err(LauncherError::invalid_input(
            "There is no pending modpack update to retry.",
        ));
    };
    match &mut setup {
        crate::mods::pending::PendingSetup::Pack { without_copy, .. } => {
            *without_copy = true;
        }
        _ => {
            return Err(LauncherError::invalid_input(
                "There is no pending modpack update to retry.",
            ));
        }
    }
    enqueue_with_setup(installer, &root, &request.request_id, id, &setup)
}

/// Saves an installation's pending setup and queues its install: replays a seen
/// request ID before checking busy state, refuses while the installation is already
/// being installed or waits in the queue, and drops the setup if the queue refuses.
pub(crate) fn enqueue_with_setup(
    installer: &crate::install::service::InstallService,
    root: &crate::storage::paths::DataRoot,
    request_id: &str,
    id: crate::storage::paths::InstanceId,
    setup: &crate::mods::pending::PendingSetup,
) -> LauncherResult<crate::install::service::OperationStarted> {
    if let Some(started) = installer.seen_request(request_id, id) {
        return Ok(started);
    }
    installer.ensure_not_queued(id)?;
    crate::mods::pending::save(root, id, setup)?;
    let started = installer.enqueue(
        request_id,
        crate::storage::models::OperationKind::Install,
        id,
    );
    if started.is_err() {
        crate::mods::pending::clear(root, id);
    }
    started
}

/// Queues the installation made for a modpack the catalog has prepared. Its task in the
/// console waits for the turn first: with nothing else going on the installation starts
/// right here and goes on in that task.
pub(crate) fn enqueue_prepared(
    installer: &crate::install::service::InstallService,
    state: &AppState,
    root: &crate::storage::paths::DataRoot,
    pack: &str,
    made: crate::storage::paths::InstanceId,
    setup: &crate::mods::pending::PendingSetup,
) -> LauncherResult<()> {
    if let Some(instance) = state.instance(made) {
        state.steps().prepared(pack, &instance, chrono::Utc::now());
    }
    let request_id = uuid::Uuid::new_v4().to_string();
    enqueue_with_setup(installer, root, &request_id, made, setup)
        .map(|_| ())
        .inspect_err(|error| {
            state.steps().not_started(made, error, chrono::Utc::now());
        })
}

#[derive(Debug, Clone, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct ModsQueuePreparingPackPayload {
    pub version: String,
    pub title: String,
    pub display_name: String,
    #[serde(default)]
    pub share: Option<String>,
}

/// Moves a modpack that the catalog is still preparing (`preparing`/`fetching`)
/// into the background `Downloads` panel: polls the catalog every 3s, and once
/// `ready` creates the installation and queues it into `InstallService`.
#[tauri::command]
pub async fn mods_queue_preparing_pack<R: Runtime>(
    app: AppHandle<R>,
    request: MutationRequest<ModsQueuePreparingPackPayload>,
) -> LauncherResult<crate::state::dto::PreparingPackView> {
    crate::state::ledger::validate_request_id(&request.request_id)?;
    let payload = request.payload;
    let state = app.state::<AppState>();
    crate::mods::online(&state)?;
    let _ = app.state::<Installer>().get()?;
    let display_name = payload.display_name.trim().to_owned();
    if display_name.is_empty() || display_name.chars().count() > 64 {
        return Err(LauncherError::invalid_input(
            "Choose a name for the installation.",
        ));
    }
    if let Some(existing) = state
        .preparing_packs()
        .into_iter()
        .find(|p| p.version == payload.version && p.state == "preparing")
    {
        return Ok(existing);
    }
    let id = uuid::Uuid::new_v4().to_string();
    let cancel = crate::download::CancelToken::new();
    let view = crate::state::dto::PreparingPackView {
        id: id.clone(),
        version: payload.version.clone(),
        title: payload.title.clone(),
        display_name: display_name.clone(),
        kept: 0,
        total: 0,
        state: "preparing".to_owned(),
        error: None,
    };
    {
        let m = mods(&app);
        m.preparing
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner)
            .insert(id.clone(), cancel.clone());
    }
    state.upsert_preparing_pack(view.clone());

    let app_bg = app.clone();
    let prep_id = id.clone();
    let version = payload.version;
    let title = payload.title;
    let share = payload.share;
    tauri::async_runtime::spawn(async move {
        let mut first = true;
        loop {
            if cancel.is_cancelled() {
                break;
            }
            let fetched = {
                let m = mods(&app_bg);
                tokio::select! {
                    res = m.client.pack(&version, first) => res,
                    () = cancel.cancelled() => break,
                }
            };
            first = false;
            match fetched {
                // Stopped while the catalog answered: nothing is made.
                _ if cancel.is_cancelled() => break,
                Ok(info) if info.ready() => {
                    let state = app_bg.state::<AppState>();
                    let root = match state.require_data_root() {
                        Ok(r) => r,
                        Err(e) => {
                            state.upsert_preparing_pack(crate::state::dto::PreparingPackView {
                                id: prep_id.clone(),
                                version: version.clone(),
                                title: title.clone(),
                                display_name: display_name.clone(),
                                kept: info.kept,
                                total: info.total,
                                state: "failed".to_owned(),
                                error: Some(e.message),
                            });
                            break;
                        }
                    };
                    let created = async {
                        let loader = info.loader_choice()?;
                        let game = info.game.clone().unwrap_or_default();
                        let create = MutationRequest {
                            request_id: uuid::Uuid::new_v4().to_string(),
                            payload: CreateInstancePayload {
                                liteloader: false,
                                display_name: display_name.clone(),
                                version_id: game,
                                loader,
                            },
                        };
                        let made = blocking(app_bg.clone(), move |state| {
                            state.create_instance_with(create, info.mods)
                        })
                        .await?;
                        let setup = crate::mods::pending::PendingSetup::Pack {
                            version: version.clone(),
                            share: share.clone(),
                            off: None,
                            update: false,
                            without_copy: false,
                            launch_after: false,
                            yours: None,
                        };
                        let installer_state = app_bg.state::<Installer>();
                        let installer = installer_state.get()?;
                        enqueue_prepared(installer, &state, &root, &prep_id, made.id, &setup)
                    }
                    .await;
                    match created {
                        Ok(()) => {
                            state.remove_preparing_pack(&prep_id);
                        }
                        Err(e) => {
                            state.upsert_preparing_pack(crate::state::dto::PreparingPackView {
                                id: prep_id.clone(),
                                version: version.clone(),
                                title: title.clone(),
                                display_name: display_name.clone(),
                                kept: info.kept,
                                total: info.total,
                                state: "failed".to_owned(),
                                error: Some(e.message),
                            });
                        }
                    }
                    break;
                }
                Ok(info) if info.state == "failed" => {
                    app_bg.state::<AppState>().upsert_preparing_pack(
                        crate::state::dto::PreparingPackView {
                            id: prep_id.clone(),
                            version: version.clone(),
                            title: title.clone(),
                            display_name: display_name.clone(),
                            kept: info.kept,
                            total: info.total,
                            state: "failed".to_owned(),
                            error: info.error.or_else(|| Some("other".to_owned())),
                        },
                    );
                    break;
                }
                Ok(info) => {
                    app_bg.state::<AppState>().upsert_preparing_pack(
                        crate::state::dto::PreparingPackView {
                            id: prep_id.clone(),
                            version: version.clone(),
                            title: title.clone(),
                            display_name: display_name.clone(),
                            kept: info.kept,
                            total: info.total,
                            state: "preparing".to_owned(),
                            error: None,
                        },
                    );
                }
                Err(e) => {
                    app_bg.state::<AppState>().upsert_preparing_pack(
                        crate::state::dto::PreparingPackView {
                            id: prep_id.clone(),
                            version: version.clone(),
                            title: title.clone(),
                            display_name: display_name.clone(),
                            kept: 0,
                            total: 0,
                            state: "failed".to_owned(),
                            error: Some(e.message),
                        },
                    );
                    break;
                }
            }
            tokio::select! {
                () = tokio::time::sleep(std::time::Duration::from_secs(3)) => {}
                () = cancel.cancelled() => break,
            }
        }
        mods(&app_bg)
            .preparing
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner)
            .remove(&prep_id);
        if cancel.is_cancelled() {
            app_bg.state::<AppState>().remove_preparing_pack(&prep_id);
        }
    });

    Ok(view)
}

#[derive(Debug, Clone, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct ModsCancelPreparingPackPayload {
    pub id: String,
}

/// Cancels or dismisses a background preparing-pack entry from `Downloads`.
#[tauri::command]
pub fn mods_cancel_preparing_pack<R: Runtime>(
    app: AppHandle<R>,
    request: MutationRequest<ModsCancelPreparingPackPayload>,
) -> LauncherResult<bool> {
    crate::state::ledger::validate_request_id(&request.request_id)?;
    Ok(cancel_preparing(&app, &request.payload.id))
}

fn cancel_preparing<R: Runtime>(app: &AppHandle<R>, id: &str) -> bool {
    let token = mods(app)
        .preparing
        .lock()
        .unwrap_or_else(std::sync::PoisonError::into_inner)
        .remove(id);
    if let Some(cancel) = token {
        cancel.cancel();
    }
    app.state::<AppState>().remove_preparing_pack(id)
}

/// Executes any pending setup (`instances/<id>/pending-setup.json`) inside
/// [`crate::install::service::InstallService`] before Minecraft, the loader and
/// Java are installed.
///
/// A setup that failed or was stopped is dropped, so no later install of the
/// installation carries it out unasked; only a failed copy before an update stays,
/// for "Try again without a copy".
pub async fn run_pending_setup<R: Runtime>(
    app: &AppHandle<R>,
    ctx: crate::install::service::PrepareContext<'_>,
) -> LauncherResult<Option<crate::install::service::PreparedInstance>> {
    let (root, id) = (ctx.root.clone(), ctx.instance_id);
    let result = pending_setup(app, ctx).await;
    if let Err(error) = &result
        && !crate::mods::content::rollback::is_copy_failure(error)
    {
        crate::mods::pending::clear(&root, id);
    }
    result
}

async fn pending_setup<R: Runtime>(
    app: &AppHandle<R>,
    ctx: crate::install::service::PrepareContext<'_>,
) -> LauncherResult<Option<crate::install::service::PreparedInstance>> {
    let Some(setup) = crate::mods::pending::load(ctx.root, ctx.instance_id) else {
        return Ok(None);
    };
    let id = ctx.instance_id;
    let mods = mods(app);
    let state = app.state::<AppState>();
    let claim = mods.content.claim_with_cancel(id, ctx.cancel.clone())?;
    let (root, instance) = crate::mods::content::instance_of(&state, id)?;

    match setup {
        crate::mods::pending::PendingSetup::Pack {
            version,
            share,
            off,
            update,
            without_copy,
            launch_after,
            yours,
        } => {
            crate::mods::online(&state)?;
            if update {
                let Some(installed) = crate::mods::content::load_lock(&root, id).pack else {
                    crate::mods::pending::clear(&root, id);
                    return Err(LauncherError::invalid_input(
                        "This installation was not made from a modpack.",
                    ));
                };
                let share = share.or_else(|| installed.share.clone());
                let (info, loader, meta) = pack_for(
                    &mods.client,
                    &instance,
                    &version,
                    share.as_deref(),
                    share.is_some(),
                )
                .await?;
                if meta.project_id != installed.project_id {
                    crate::mods::pending::clear(&root, id);
                    return Err(LauncherError::invalid_input(
                        "This is a different modpack, not the one the installation was made from.",
                    ));
                }
                let chosen = off
                    .as_deref()
                    .map(|paths| crate::mods::pack::unticked(&info, paths))
                    .transpose()?;
                if !without_copy {
                    (ctx.phase)(crate::state::dto::InstallState::BackingUp, None);
                }
                copy_whole(app, id, without_copy, true).await?;
                // The player's own mods, after the copy: turned off or taken
                // out now, updated for the new Minecraft once it is there.
                let own_updates = {
                    let picks = match yours {
                        Some(picks) => picks,
                        None => default_own_picks(
                            own_mods_fate(
                                &mods.client,
                                &root,
                                id,
                                &instance,
                                &installed,
                                &info,
                                &pack_entries(&info),
                            )
                            .await
                            .unwrap_or_default(),
                        ),
                    };
                    let root = root.clone();
                    blocking(app.clone(), move |_| apply_own_picks(&root, id, &picks)).await?
                };
                let moves = pack_moves(&instance, info.game.as_deref(), loader.as_ref());
                let (lock, unpinned) = lock_for_pack(&root, id, moves);
                let before = lock.pack.clone();
                let removed = match &before {
                    Some(before) => {
                        crate::mods::pack::removed_by_player(
                            &mods.client,
                            &root.game_dir(id),
                            before,
                            &info,
                        )
                        .await
                    }
                    None => Default::default(),
                };
                let off_set = crate::mods::pack::turned_off(
                    &mods.client,
                    &root.game_dir(id),
                    before.as_ref(),
                    &info,
                    chosen.as_ref(),
                )
                .await;
                let held =
                    crate::mods::pack::held_by_pins(&mods.client, &root.game_dir(id), &lock, &info)
                        .await;
                let picks = crate::mods::pack::PackPicks {
                    removed,
                    off: off_set,
                    held,
                    moves,
                    listed_only: false,
                };
                let res = run_pack_with_sink(
                    app,
                    &mods,
                    &root,
                    id,
                    &info,
                    meta,
                    picks,
                    &claim.cancel,
                    Some(ctx.sink),
                    Some(ctx.phase),
                )
                .await;
                drop(claim);
                count_pack(&state, &res, "updated");
                let (report, downloads) = res?;
                say_unpinned(&state, unpinned);
                follow_pack_in_own_install(&state, &instance, info.game.as_deref(), loader)?;
                update_own_mods(app, id, &own_updates, ctx.cancel).await?;
                crate::mods::pending::clear(&root, id);
                if crate::mods::content::load_lock(&root, id)
                    .pack
                    .is_some_and(|p| p.share.is_some())
                {
                    crate::stats::event(&state, crate::stats::Area::Pack, "code_updated");
                    crate::mods::share::say_listed(app, id);
                }
                // Skip Minecraft/loader install if the installation is already Ready
                // and the existing lock still matches the updated version/loader.
                let now_instance = state.instance(id);
                let skip_game_install = now_instance.as_ref().is_some_and(|inst| {
                    inst.health == crate::storage::models::InstallationHealth::Ready
                        && matches!(
                            crate::storage::reconcile::read_lock(&root.install_lock(id)),
                            Ok(crate::storage::reconcile::LockState::Complete(lock))
                                if lock.instance_id == id
                                    && lock.version_id == inst.version_id
                                    && lock.loader.as_ref().map(crate::storage::models::LockedLoader::choice) == inst.loader
                                    && inst.java_major.is_none_or(|j| j == lock.java_major)
                        )
                });
                Ok(Some(crate::install::service::PreparedInstance {
                    skip_game_install,
                    downloads,
                    pack: Some(crate::state::dto::PackOutcome {
                        left_out: report.left_out,
                        kept_yours: report.kept_yours,
                        removed_by_you: report.removed_by_you,
                        pinned: report.pinned,
                        updated: true,
                    }),
                    launch_after,
                }))
            } else {
                let (info, _, meta) =
                    pack_for(&mods.client, &instance, &version, share.as_deref(), false).await?;
                let chosen = off
                    .as_deref()
                    .map(|paths| crate::mods::pack::unticked(&info, paths))
                    .transpose()?;
                let before = crate::mods::content::load_lock(&root, id).pack;
                let off_set = crate::mods::pack::turned_off(
                    &mods.client,
                    &root.game_dir(id),
                    before.as_ref(),
                    &info,
                    chosen.as_ref(),
                )
                .await;
                let held = crate::mods::pack::held_by_pins(
                    &mods.client,
                    &root.game_dir(id),
                    &crate::mods::content::load_lock(&root, id),
                    &info,
                )
                .await;
                let project = meta.project_id.clone();
                let res = run_pack_with_sink(
                    app,
                    &mods,
                    &root,
                    id,
                    &info,
                    meta,
                    crate::mods::pack::PackPicks {
                        off: off_set,
                        held,
                        ..Default::default()
                    },
                    &claim.cancel,
                    Some(ctx.sink),
                    Some(ctx.phase),
                )
                .await;
                drop(claim);
                count_pack(&state, &res, "installed");
                let (report, downloads) = res?;
                crate::mods::pending::clear(&root, id);
                if share.is_none() {
                    crate::stats::note(&state, &crate::stats::Note::Project { id: &project });
                } else {
                    crate::mods::share::say_listed(app, id);
                }
                Ok(Some(crate::install::service::PreparedInstance {
                    skip_game_install: false,
                    downloads,
                    pack: Some(crate::state::dto::PackOutcome {
                        left_out: report.left_out,
                        kept_yours: report.kept_yours,
                        removed_by_you: report.removed_by_you,
                        pinned: report.pinned,
                        updated: false,
                    }),
                    launch_after,
                }))
            }
        }
        crate::mods::pending::PendingSetup::Mood { mood, game, blocks } => {
            use crate::mods::{content, mood as mood_mod};
            crate::mods::online(&state)?;
            let set = mods.client.mood_set(&mood, &game, &blocks).await?;
            let target = content::Target::of(&instance);
            if target.game != set.game || target.loader != Some(set.loader) {
                crate::mods::pending::clear(&root, id);
                return Err(LauncherError::invalid_input(
                    "This mood needs a different Minecraft version or mod loader than this installation has.",
                ));
            }
            let total = u64::try_from(set.picks.len()).unwrap_or(0);
            (ctx.phase)(
                crate::state::dto::InstallState::DownloadingMods,
                Some((0, total)),
            );
            let result = mood_work_with_phase(
                app,
                &mods,
                &root,
                id,
                &target,
                MoodWork::Put(&set.picks),
                &claim.cancel,
                Some(ctx.phase),
            )
            .await;
            drop(claim);
            let report = result?;
            let installed = installed_now(&root, id).await?;
            let before = mood_mod::load_memory(&root, id).filter(|m| m.mood == mood);
            let projects = mood_mod::remembered(
                before.as_ref().map_or(&[][..], |m| &m.projects),
                &set,
                &installed,
            );
            let mut memory = mood_mod::MoodMemory::new(
                &mood,
                &set,
                &blocks,
                projects,
                chrono::Utc::now().timestamp(),
            );
            if let Some(before) = before {
                memory.declined = before.declined;
            }
            mood_mod::save_memory(&root, id, &memory)?;
            crate::stats::event(&state, crate::stats::Area::MoodStep, "installed");
            crate::mods::pending::clear(&root, id);
            Ok(Some(crate::install::service::PreparedInstance {
                skip_game_install: false,
                downloads: crate::download::DownloadReport {
                    downloaded_files: u64::from(report.added),
                    ..crate::download::DownloadReport::default()
                },
                pack: None,
                launch_after: false,
            }))
        }
        crate::mods::pending::PendingSetup::RoomPack {
            version,
            sha256,
            title,
        } => {
            use crate::mods::Catalog;
            crate::mods::online(&state)?;
            let changed = || {
                crate::mods::pending::clear(&root, id);
                room_pack_changed()
            };
            let info = mods.client.pack(&version, false).await?;
            players_files_allowed(&info)?;
            if !info.ready()
                || info.archive.as_ref().map(|a| a.sha256.as_str()) != Some(sha256.as_str())
                || info.game.as_deref() != Some(instance.version_id.as_str())
            {
                return Err(changed());
            }
            let loader = info.loader_choice()?.ok_or_else(changed)?;
            if instance.loader.as_ref().map(|l| l.kind) != Some(loader.kind) {
                return Err(changed());
            }
            let found = mods.client.version(&version).await?;
            if found.id != version {
                return Err(changed());
            }
            let meta = crate::mods::pack::PackMeta {
                project_id: found.project_id.clone(),
                version_id: found.id.clone(),
                title,
                version_number: crate::mods::line(&found.number, 128),
                icon: None,
                share: None,
            };
            let res = run_pack_with_sink(
                app,
                &mods,
                &root,
                id,
                &info,
                meta,
                crate::mods::pack::PackPicks {
                    listed_only: true,
                    ..Default::default()
                },
                &claim.cancel,
                Some(ctx.sink),
                Some(ctx.phase),
            )
            .await;
            drop(claim);
            count_pack(&state, &res, "installed");
            if res.as_ref().is_err_and(crate::mods::pack::is_unlisted) {
                crate::mods::pending::clear(&root, id);
            }
            let (report, downloads) = res?;
            crate::mods::pending::clear(&root, id);
            Ok(Some(crate::install::service::PreparedInstance {
                skip_game_install: false,
                downloads,
                pack: Some(crate::state::dto::PackOutcome {
                    left_out: report.left_out,
                    kept_yours: report.kept_yours,
                    removed_by_you: report.removed_by_you,
                    pinned: report.pinned,
                    updated: false,
                }),
                launch_after: false,
            }))
        }
        crate::mods::pending::PendingSetup::Filming {
            slug,
            place,
            world_name,
        } => {
            let result = filming::set_up(
                app,
                &ctx,
                &instance,
                &claim.cancel,
                (&slug, &place, &world_name),
            )
            .await;
            drop(claim);
            let prepared = result?;
            crate::mods::pending::clear(&root, id);
            Ok(Some(prepared))
        }
        crate::mods::pending::PendingSetup::Import => {
            // What to bring in is known only to this run of the launcher: after a
            // restart the build is picked again, and the empty installation never
            // passes for brought in.
            let Some(picked) = queued_imports(&mods).get(&id).cloned() else {
                return Err(LauncherError::invalid_input(
                    "The launcher was restarted before this modpack’s files were copied. Import it again.",
                ));
            };
            let result = run_import_apply_with_phase(
                app,
                &mods,
                &root,
                id,
                picked,
                &claim.cancel,
                ctx.phase,
            )
            .await;
            drop(claim);
            let report = result?;
            {
                let mut queued = queued_imports(&mods);
                queued.remove(&id);
                let none_queued = queued.is_empty();
                drop(queued);
                let none_picked = picked_import(&mods).is_empty();
                if none_queued && none_picked {
                    end_phone_move(&mods);
                }
            }
            crate::mods::pending::clear(&root, id);
            Ok(Some(crate::install::service::PreparedInstance {
                skip_game_install: false,
                downloads: crate::download::DownloadReport {
                    downloaded_files: report.files,
                    reused_files: report.kept,
                    ..crate::download::DownloadReport::default()
                },
                pack: None,
                launch_after: false,
            }))
        }
    }
}

// ----- installations by mood -----

/// The moods, their blocks and the pairs that do not go together for a game
/// version, the catalog's first one when none is asked.
#[tauri::command]
pub async fn mods_moods<R: Runtime>(
    app: AppHandle<R>,
    game: Option<String>,
) -> LauncherResult<crate::mods::mood::Moods> {
    let state = app.state::<AppState>();
    let lang = crate::i18n::tag(state.settings().language.as_str());
    mods(&app).client.moods(game.as_deref(), lang).await
}

/// What an installation by mood is made of: a mood, a game version and the
/// blocks chosen besides the base.
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct ModsMoodChoice {
    pub mood: String,
    pub game: String,
    pub blocks: Vec<String>,
}

/// What a chosen set would download, and on a metered connection why it asks
/// first; asked before an installation is made.
#[tauri::command]
pub async fn mods_mood_plan<R: Runtime>(
    app: AppHandle<R>,
    payload: ModsMoodChoice,
) -> LauncherResult<crate::mods::mood::MoodPlan> {
    let state = app.state::<AppState>();
    let set = mods(&app)
        .client
        .mood_set(&payload.mood, &payload.game, &payload.blocks)
        .await?;
    let files = u32::try_from(set.picks.len()).unwrap_or(u32::MAX);
    let approval = state.data_root().and_then(|root| {
        let settings = state.settings();
        let month_bytes = crate::traffic::month_total(&root);
        crate::traffic::caution(
            settings.metered,
            settings.metered_warn_mib,
            settings.monthly_limit_mib,
            month_bytes,
            set.total_bytes,
        )
        .map(|reason| crate::state::dto::ApprovalRequest {
            bytes: set.total_bytes,
            files: u64::from(files),
            reason,
            month_bytes,
            monthly_limit_mib: settings.monthly_limit_mib,
        })
    });
    Ok(crate::mods::mood::MoodPlan {
        game: set.game,
        loader: set.loader,
        mods: set.mods,
        files,
        total_bytes: set.total_bytes,
        approval,
    })
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct ModsMoodInstancePayload {
    pub mood: String,
    pub game: String,
    pub blocks: Vec<String>,
    pub display_name: String,
    /// The blocks came from "Surprise me" (only counted).
    #[serde(default)]
    pub surprise: bool,
}

/// The loader version a new installation takes, as the new-installation form
/// picks it: the recommended one, else the newest stable, else the newest.
pub(crate) fn preferred_loader(
    kind: crate::loader::LoaderKind,
    versions: &[crate::loader::meta::LoaderVersion],
) -> LauncherResult<crate::loader::LoaderChoice> {
    let found = versions
        .iter()
        .find(|v| v.recommended)
        .or_else(|| versions.iter().find(|v| v.stable))
        .or_else(|| versions.first())
        .ok_or_else(|| {
            LauncherError::invalid_input(
                "This mod loader has no version for this Minecraft version.",
            )
        })?;
    let choice = crate::loader::LoaderChoice {
        kind,
        version: found.id.clone(),
    };
    choice.validate()?;
    Ok(choice)
}

/// Creates a mood installation, writes `PendingSetup::Mood`, and enqueues
/// `OperationKind::Install` in `InstallService` so mods + Minecraft/loader/Java
/// download together in the background Downloads panel.
#[tauri::command]
pub async fn mods_enqueue_mood_install<R: Runtime>(
    app: AppHandle<R>,
    installer: State<'_, Installer>,
    request: MutationRequest<ModsMoodInstancePayload>,
) -> LauncherResult<ModsPackQueued> {
    crate::state::ledger::validate_request_id(&request.request_id)?;
    let payload = request.payload;
    let set = mods(&app)
        .client
        .mood_set(&payload.mood, &payload.game, &payload.blocks)
        .await?;
    let versions = app
        .state::<Sources>()
        .get()?
        .loader_versions(set.loader, &set.game)
        .await?;
    let loader = preferred_loader(set.loader, &versions)?;
    let create = MutationRequest {
        request_id: request.request_id,
        payload: CreateInstancePayload {
            liteloader: false,
            display_name: payload.display_name,
            version_id: set.game,
            loader: Some(loader),
        },
    };
    let instance = blocking(app.clone(), move |state| {
        state.create_instance_with(create, set.mods)
    })
    .await?;
    count_mood_choice(
        &app.state::<AppState>(),
        &payload.mood,
        payload.blocks.len(),
        payload.surprise,
    );
    let root = app
        .state::<AppState>()
        .data_root()
        .ok_or_else(|| LauncherError::internal("The data folder isn’t ready yet."))?;
    let service = installer.get()?;
    let operation = enqueue_with_setup(
        service,
        &root,
        &uuid::Uuid::new_v4().to_string(),
        instance.id,
        &crate::mods::pending::PendingSetup::Mood {
            mood: payload.mood,
            game: payload.game,
            blocks: payload.blocks,
        },
    )?;
    Ok(ModsPackQueued {
        instance,
        operation,
    })
}

/// The choice an installation by mood was made with: the mood by
/// its key (`other` for one the counts do not list), how many blocks, and
/// whether "Surprise me" chose them. Never the blocks.
fn count_mood_choice(state: &AppState, mood: &str, blocks: usize, surprise: bool) {
    use crate::stats::usage::{mood_blocks_word, mood_word};
    use crate::stats::{Area, event};
    event(state, Area::Mood, mood_word(mood));
    if let Some(count) = mood_blocks_word(blocks) {
        event(state, Area::MoodBlocks, count);
    }
    if surprise {
        event(state, Area::MoodStep, "surprise");
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct ModsApplyMoodPayload {
    pub instance_id: crate::storage::paths::InstanceId,
    pub mood: String,
    pub game: String,
    pub blocks: Vec<String>,
}

/// What goes into an installation by mood: a whole set, or what a newer set
/// changes.
enum MoodWork<'a> {
    Put(&'a [crate::mods::mood::MoodPick]),
    Update(&'a crate::mods::mood::SetChanges),
}

/// The catalog's projects the launcher put into an installation that are
/// there now.
async fn installed_now(
    root: &crate::storage::paths::DataRoot,
    id: crate::storage::paths::InstanceId,
) -> LauncherResult<std::collections::HashMap<String, crate::mods::mood::Installed>> {
    let root = root.clone();
    run_blocking(move || crate::mods::mood::installed_of(&crate::mods::content::list(&root, id)))
        .await
}

/// Puts a mood's versions in, with progress as `mods://progress` for each
/// and `mods://mood` for the whole; an error says so on `mods://progress`.
#[allow(clippy::too_many_arguments)]
async fn mood_work_with_phase<R: Runtime>(
    app: &AppHandle<R>,
    mods: &Arc<crate::mods::Mods>,
    root: &crate::storage::paths::DataRoot,
    id: crate::storage::paths::InstanceId,
    target: &crate::mods::content::Target,
    work: MoodWork<'_>,
    cancel: &crate::download::CancelToken,
    phase: Option<&crate::install::service::PhaseCallback<'_>>,
) -> LauncherResult<crate::mods::mood::MoodReport> {
    use crate::mods::{content, mood};
    use tauri::Emitter;
    let state = app.state::<AppState>();
    let files = {
        let (mods, root) = (Arc::clone(mods), root.clone());
        run_blocking(move || mods.content.unknown_files(&root, id)).await?
    };
    let identified = content::identify(&mods.client, &files).await?;
    let emitter = app.clone();
    let emit = move |progress: content::Progress| {
        let _ = emitter.emit(crate::mods::PROGRESS_EVENT, progress);
    };
    let emitter = app.clone();
    let each = move |done: u32, total: u32| {
        if let Some(report_phase) = phase {
            report_phase(
                crate::state::dto::InstallState::DownloadingMods,
                Some((u64::from(done), u64::from(total))),
            );
        }
        let _ = emitter.emit(
            mood::MOOD_EVENT,
            mood::MoodProgress {
                instance_id: id.to_string(),
                done,
                total,
            },
        );
    };
    let local = || {
        let (mods, root) = (Arc::clone(mods), root.clone());
        async move { run_blocking(move || mods.content.local_jars(&root, id)).await }
    };
    let result = match work {
        MoodWork::Put(set) => {
            mood::put_set(
                &mods.client,
                &mods.content,
                root,
                id,
                target,
                set,
                &identified,
                local,
                cancel,
                &emit,
                &each,
            )
            .await
        }
        MoodWork::Update(found) => {
            mood::update_set(
                &mods.client,
                &mods.content,
                root,
                id,
                target,
                found,
                &identified,
                local,
                cancel,
                &emit,
                &each,
            )
            .await
        }
    };
    match &result {
        // Each project put in, for its page on the site (as `mods_install`).
        Ok(report) => {
            for project in &report.projects {
                crate::stats::note(&state, &crate::stats::Note::Project { id: project });
            }
        }
        Err(error) => {
            count_mods_error(&state, &result);
            let phase = if error.code == ErrorCode::OperationCancelled {
                "cancelled"
            } else {
                "failed"
            };
            emit(content::Progress {
                instance_id: id.to_string(),
                phase,
                files: 0,
                total_files: 0,
                bytes: 0,
                total_bytes: 0,
            });
        }
    }
    result
}

/// The installation's mood, for a change to it: made by mood, still on the
/// game version and loader its mood is for.
fn mood_of(
    root: &crate::storage::paths::DataRoot,
    instance: &crate::storage::models::InstanceFile,
) -> LauncherResult<crate::mods::mood::MoodMemory> {
    let target = crate::mods::content::Target::of(instance);
    crate::mods::mood::load_memory(root, instance.id)
        .filter(|m| target.game == m.game && target.loader == Some(m.loader))
        .ok_or_else(|| {
            LauncherError::invalid_input(
                "This installation was not made from a mood, or it now has a different Minecraft version or mod loader.",
            )
        })
}

/// What the installation's page shows of its mood (stage 5): a block of its
/// mood to add, at most once a week, and whether its set has other versions
/// than it has. Nothing for an installation without a mood; offline, an
/// error the page keeps to itself.
#[tauri::command]
pub async fn mods_mood_news<R: Runtime>(
    app: AppHandle<R>,
    instance_id: crate::storage::paths::InstanceId,
) -> LauncherResult<crate::mods::mood::MoodNews> {
    use crate::mods::{content, mood};
    let state = app.state::<AppState>();
    let (root, instance) = content::instance_of(&state, instance_id)?;
    let Ok(memory) = mood_of(&root, &instance) else {
        return Ok(mood::MoodNews::default());
    };
    let mods = mods(&app);
    let lang = crate::i18n::tag(state.settings().language.as_str());
    let moods = mods.client.moods(Some(&memory.game), lang).await?;
    let now = chrono::Utc::now().timestamp();
    let addon = match mood::offer(&memory, &moods, now) {
        Some((block, false)) => Some(block.clone()),
        // A new offer is shown only once it is kept (or the week would not
        // hold), under the installation's claim and over the very file read
        // above: a block or "No, thanks" that went in meanwhile is not undone,
        // and while something changes the installation nothing is offered.
        Some((block, true)) => mods.content.claim(instance_id).ok().and_then(|claim| {
            let kept = mood::load_memory(&root, instance_id)
                .filter(|now_there| *now_there == memory)
                .is_some_and(|mut memory| {
                    memory.offered_at = now;
                    memory.offered = Some(block.key.clone());
                    mood::save_memory(&root, instance_id, &memory).is_ok()
                });
            drop(claim);
            kept.then(|| block.clone())
        }),
        None => None,
    };
    // A set the catalog refuses now (a block not checked any more) has
    // nothing to update.
    let updates = match mods
        .client
        .mood_set(&memory.mood, &memory.game, &memory.blocks)
        .await
    {
        Ok(set) => {
            let installed = installed_now(&root, instance_id).await?;
            let found = mood::changes(&set, &memory, &installed);
            u32::try_from(found.newer.len()).unwrap_or(u32::MAX)
        }
        Err(_) => 0,
    };
    Ok(mood::MoodNews { addon, updates })
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct ModsMoodBlockPayload {
    pub instance_id: crate::storage::paths::InstanceId,
    pub block: String,
    /// The player chose to go on without the copy.
    #[serde(default)]
    pub without_copy: bool,
}

/// "Add" (stage 5): a block of the installation's own mood goes in, as the content
/// queue runs it. The whole installation is backed up first, as
/// before a pack's update; then of the set of its blocks and the new one, as the
/// catalog checked them together, what is new to the installation goes in: not what
/// is there in another version (that is the set's update) nor what the player removed.
pub(crate) async fn mood_add<R: Runtime>(
    app: &AppHandle<R>,
    id: crate::storage::paths::InstanceId,
    block: &str,
    without_copy: bool,
    cancel: &crate::download::CancelToken,
    phase: &crate::install::service::PhaseCallback<'_>,
) -> LauncherResult<crate::mods::mood::MoodReport> {
    use crate::mods::{content, mood};
    let mods = mods(app);
    let claim = mods.content.claim_with_cancel(id, cancel.clone())?;
    let state = app.state::<AppState>();
    state.activity().ensure_instance_idle(id)?;
    let (root, instance) = content::instance_of(&state, id)?;
    let mut memory = mood_of(&root, &instance)?;
    let lang = crate::i18n::tag(state.settings().language.as_str());
    let moods = mods.client.moods(Some(&memory.game), lang).await?;
    mood::check_addon(&memory, &moods, block)?;
    let mut blocks = memory.blocks.clone();
    blocks.push(block.to_owned());
    let set = mods
        .client
        .mood_set(&memory.mood, &memory.game, &blocks)
        .await?;
    let target = content::Target::of(&instance);
    if target.game != set.game || target.loader != Some(set.loader) {
        return Err(LauncherError::invalid_input(
            "This mood needs a different Minecraft version or mod loader than this installation has.",
        ));
    }
    copy_whole(app, id, without_copy, false).await?;
    let installed = installed_now(&root, id).await?;
    let kept = mood::new_to(&set, &memory, &installed);
    let result = mood_work_with_phase(
        app,
        &mods,
        &root,
        id,
        &target,
        MoodWork::Put(&kept.picks),
        &claim.cancel,
        Some(phase),
    )
    .await;
    if result.is_ok() {
        let installed = installed_now(&root, id).await?;
        memory.projects = mood::remembered(&memory.projects, &set, &installed);
        memory.blocks = blocks;
        memory.offered = None;
        mood::save_memory(&root, id, &memory)?;
        crate::stats::event(&state, crate::stats::Area::MoodStep, "addon_added");
    }
    drop(claim);
    result
}

/// "No, thanks" (stage 5): the block is never offered to this installation
/// again.
#[tauri::command]
pub async fn mods_mood_decline<R: Runtime>(
    app: AppHandle<R>,
    request: MutationRequest<ModsMoodBlockPayload>,
) -> LauncherResult<()> {
    use crate::mods::{collection_key, content, mood};
    crate::state::ledger::validate_request_id(&request.request_id)?;
    let payload = request.payload;
    if !collection_key(&payload.block) {
        return Err(LauncherError::invalid_input(
            "This block can’t be added to this installation.",
        ));
    }
    let id = payload.instance_id;
    // Not while a block or an update goes in: it writes the same file.
    let mods = mods(&app);
    let claim = mods.content.claim(id)?;
    let declined = blocking(app.clone(), move |state| {
        let (root, instance) = content::instance_of(state, id)?;
        let mut memory = mood_of(&root, &instance)?;
        if memory.declined.contains(&payload.block) {
            return Ok(false);
        }
        // As many as the catalog has blocks: one more pushes the oldest out.
        if memory.declined.len() >= mood::MAX_DECLINED {
            memory.declined.remove(0);
        }
        memory.declined.push(payload.block.clone());
        if memory.offered.as_deref() == Some(payload.block.as_str()) {
            memory.offered = None;
        }
        mood::save_memory(&root, id, &memory)?;
        Ok(true)
    })
    .await;
    drop(claim);
    if declined? {
        crate::stats::event(
            &app.state::<AppState>(),
            crate::stats::Area::MoodStep,
            "addon_declined",
        );
    }
    Ok(())
}

/// "Update" (stage 5): the catalog's set of the installation's blocks
/// goes in as a pack's update, as a job of the content queue.
/// The whole installation is backed up first; each mod with another
/// version in the set is replaced the way a single update replaces it, only the
/// launcher's own files and none the player pinned; mods the player removed do
/// not come back; mods new to the set go in. `phase` hears versions done.
async fn mood_update<R: Runtime>(
    app: &AppHandle<R>,
    id: crate::storage::paths::InstanceId,
    without_copy: bool,
    cancel: &crate::download::CancelToken,
    phase: &crate::install::service::PhaseCallback<'_>,
) -> LauncherResult<crate::mods::mood::MoodReport> {
    use crate::mods::{content, mood};
    let mods = mods(app);
    let claim = mods.content.claim_with_cancel(id, cancel.clone())?;
    let state = app.state::<AppState>();
    state.activity().ensure_instance_idle(id)?;
    let (root, instance) = content::instance_of(&state, id)?;
    let mut memory = mood_of(&root, &instance)?;
    let set = mods
        .client
        .mood_set(&memory.mood, &memory.game, &memory.blocks)
        .await?;
    let target = content::Target::of(&instance);
    if target.game != set.game || target.loader != Some(set.loader) {
        return Err(LauncherError::invalid_input(
            "This mood needs a different Minecraft version or mod loader than this installation has.",
        ));
    }
    let installed = installed_now(&root, id).await?;
    let found = mood::changes(&set, &memory, &installed);
    if !found.due() && found.new.is_empty() {
        return Ok(mood::MoodReport::default());
    }
    copy_whole(app, id, without_copy, false).await?;
    let result = mood_work_with_phase(
        app,
        &mods,
        &root,
        id,
        &target,
        MoodWork::Update(&found),
        &claim.cancel,
        Some(phase),
    )
    .await;
    if result.is_ok() {
        let installed = installed_now(&root, id).await?;
        memory.projects = mood::remembered(&memory.projects, &set, &installed);
        mood::save_memory(&root, id, &memory)?;
        crate::stats::event(&state, crate::stats::Area::MoodStep, "updated");
    }
    drop(claim);
    result
}

/// Before a pack's or mood's update: the whole installation backed up
/// and kept as the point "Put back as it was" goes back to,
/// unless the player chose to go on without it. A failed copy carries the
/// copy step, so the interface offers that choice.
async fn copy_whole<R: Runtime>(
    app: &AppHandle<R>,
    id: crate::storage::paths::InstanceId,
    without_copy: bool,
    own_install: bool,
) -> LauncherResult<()> {
    if without_copy {
        return Ok(());
    }
    blocking(app.clone(), move |state| {
        let mark =
            |e: LauncherError| e.with_detail("step", crate::mods::content::rollback::COPY_STEP);
        let (root, instance) = crate::mods::content::instance_of(state, id)?;
        let game = root.game_dir(id);
        let latest =
            crate::backup::Store::new(root.path()).latest(id, &crate::backup::Scope::Installation);
        let need = crate::backup::Store::new_bytes_at_most(&game, latest.as_ref()).map_err(mark)?;
        crate::worlds::safety::ensure_space(root.path(), need).map_err(mark)?;
        let scope = crate::backup::Scope::Installation;
        let reason = crate::backup::Reason::BeforeUpdate;
        // Inside the installation's own install (a pending pack update) the
        // install already holds the main permit.
        let made = if own_install {
            crate::backup::create_in_own_install(state, id, scope, reason)
        } else {
            crate::backup::create(state, id, scope, reason)
        }
        .map_err(mark)?;
        crate::mods::content::rollback::save_whole(&root, &instance, &made)
    })
    .await
}

/// A modpack put in or updated, or why it failed (stage 3).
fn count_pack<T>(state: &AppState, result: &crate::error::LauncherResult<T>, done: &str) {
    match result {
        Ok(_) => crate::stats::event(state, crate::stats::Area::Pack, done),
        Err(error) if error.code != crate::error::ErrorCode::OperationCancelled => {
            crate::stats::event(state, crate::stats::Area::Pack, "failed");
            count_mods_error(state, result);
        }
        Err(_) => {}
    }
}

/// Another version of the pack into its installation: the whole
/// installation backed up first, and the loader following the pack.
#[allow(clippy::too_many_arguments)]
async fn pack_update<R: Runtime>(
    app: &AppHandle<R>,
    mods: &crate::mods::Mods,
    root: &crate::storage::paths::DataRoot,
    instance: &crate::storage::models::InstanceFile,
    info: &crate::mods::pack::PackInfo,
    loader: Option<crate::loader::LoaderChoice>,
    meta: crate::mods::pack::PackMeta,
    // The player's pick: None for a server's or room's pack, which
    // goes in whole, as the server has it.
    pick: Option<Option<std::collections::HashSet<String>>>,
    without_copy: bool,
    cancel: &crate::download::CancelToken,
) -> LauncherResult<crate::mods::pack::PackReport> {
    let id = instance.id;
    copy_whole(app, id, without_copy, false).await?;
    let moves = pack_moves(instance, info.game.as_deref(), loader.as_ref());
    let (lock, unpinned) = lock_for_pack(root, id, moves);
    // Mods the player removed from the previous version stay out.
    let before = lock.pack.clone();
    let removed = match &before {
        Some(before) => {
            crate::mods::pack::removed_by_player(&mods.client, &root.game_dir(id), before, info)
                .await
        }
        None => Default::default(),
    };
    // Off stays off, and new optional mods come in off.
    let off = match pick {
        Some(chosen) => {
            crate::mods::pack::turned_off(
                &mods.client,
                &root.game_dir(id),
                before.as_ref(),
                info,
                chosen.as_ref(),
            )
            .await
        }
        None => Default::default(),
    };
    let held = crate::mods::pack::held_by_pins(&mods.client, &root.game_dir(id), &lock, info).await;
    let picks = crate::mods::pack::PackPicks {
        removed,
        off,
        held,
        moves,
        listed_only: false,
    };
    let report = run_pack(app, mods, root, id, info, meta, picks, cancel).await?;
    say_unpinned(&app.state::<AppState>(), unpinned);
    match info.game.as_deref() {
        Some(game)
            if game != instance.version_id
                || loader.as_ref().map(|l| l.kind) != instance.loader.as_ref().map(|l| l.kind) =>
        {
            follow_game(app, instance, game, loader)?;
        }
        _ => follow_loader(app, instance, loader).await?,
    }
    Ok(report)
}

/// Whether a pack version takes the installation to another Minecraft version or
/// another loader.
fn pack_moves(
    instance: &crate::storage::models::InstanceFile,
    game: Option<&str>,
    loader: Option<&crate::loader::LoaderChoice>,
) -> bool {
    let kind = instance.loader.as_ref().map(|l| l.kind);
    match game {
        Some(game) => game != instance.version_id || loader.map(|l| l.kind) != kind,
        // A pack that names no Minecraft version still brings its loader.
        None => loader.is_some_and(|l| Some(l.kind) != kind),
    }
}

/// The installation's lock as a pack's version meets it, and how many pins it leaves
/// out: before a move to another Minecraft or loader the mods' pins hold nothing
/// The saved lock keeps them until the pack is in ([`PackPicks::moves`]).
///
/// [`PackPicks::moves`]: crate::mods::pack::PackPicks::moves
fn lock_for_pack(
    root: &crate::storage::paths::DataRoot,
    id: crate::storage::paths::InstanceId,
    moves: bool,
) -> (crate::mods::content::ContentLock, usize) {
    let mut lock = crate::mods::content::load_lock(root, id);
    let unpinned = if moves {
        crate::mods::content::unpin_mods(&mut lock)
    } else {
        0
    };
    (lock, unpinned)
}

fn say_unpinned(state: &AppState, unpinned: usize) {
    if unpinned > 0 {
        state.console().info(
            "Mods: pinned mods were unpinned, the modpack moved to another Minecraft or loader",
        );
    }
}

/// LiteLoader stays next to Forge only, and only with a build for the game version.
fn liteloader_after_move(
    liteloader: Option<String>,
    game: &str,
    loader: Option<&crate::loader::LoaderChoice>,
) -> Option<String> {
    liteloader.filter(|version| {
        loader.is_some_and(|l| l.kind == crate::loader::LoaderKind::Forge)
            && crate::loader::liteloader::build(game, version).is_ok()
    })
}

/// The installation moved to the pack's Minecraft version and loader
/// (stage 3): it needs an install then, as after a loader change; the
/// backup made before the update keeps the old one.
fn follow_game<R: Runtime>(
    app: &AppHandle<R>,
    instance: &crate::storage::models::InstanceFile,
    game: &str,
    loader: Option<crate::loader::LoaderChoice>,
) -> LauncherResult<()> {
    if !crate::loader::valid_version(game) {
        return Err(crate::error::LauncherError::invalid_input(
            "This modpack uses a Minecraft version the launcher doesn’t know.",
        ));
    }
    if let Some(loader) = &loader {
        loader.validate()?;
    }
    let state = app.state::<AppState>();
    state.activity().ensure_instance_idle(instance.id)?;
    state.update_instance(instance.id, |i| {
        i.version_id = game.to_owned();
        i.liteloader = liteloader_after_move(i.liteloader.take(), game, loader.as_ref());
        i.loader = loader;
        i.manifest_sha1 = None;
        i.health = crate::storage::models::InstallationHealth::NotInstalled;
    })?;
    state
        .console()
        .info("Mods: an installation moved to its pack's Minecraft version; install to apply");
    Ok(())
}

/// The installation moved to the pack's Minecraft version and loader inside its own
/// install (a pending pack update): that install holds the installation, so no
/// check for another operation, and it installs the new version right after.
fn follow_pack_in_own_install(
    state: &AppState,
    instance: &crate::storage::models::InstanceFile,
    game: Option<&str>,
    loader: Option<crate::loader::LoaderChoice>,
) -> LauncherResult<()> {
    let kind_moved = loader.as_ref().map(|l| l.kind) != instance.loader.as_ref().map(|l| l.kind);
    match game {
        Some(game) if game != instance.version_id || kind_moved => {
            if !crate::loader::valid_version(game) {
                return Err(crate::error::LauncherError::invalid_input(
                    "This modpack uses a Minecraft version the launcher doesn’t know.",
                ));
            }
            if let Some(loader) = &loader {
                loader.validate()?;
            }
            state.update_instance(instance.id, |i| {
                i.version_id = game.to_owned();
                i.liteloader = liteloader_after_move(i.liteloader.take(), game, loader.as_ref());
                i.loader = loader;
                i.manifest_sha1 = None;
                i.health = crate::storage::models::InstallationHealth::NotInstalled;
            })?;
        }
        _ => {
            let Some(loader) = loader.filter(|l| instance.loader.as_ref() != Some(l)) else {
                return Ok(());
            };
            loader.validate()?;
            state.update_instance(instance.id, |i| {
                // LiteLoader goes next to Forge only.
                if loader.kind != crate::loader::LoaderKind::Forge {
                    i.liteloader = None;
                }
                i.loader = Some(loader);
                i.health = crate::storage::models::InstallationHealth::NotInstalled;
            })?;
        }
    }
    state
        .console()
        .info("Mods: an installation follows its pack's Minecraft version and loader");
    Ok(())
}

/// The installation's loader version set to the pack's.
async fn follow_loader<R: Runtime>(
    app: &AppHandle<R>,
    instance: &crate::storage::models::InstanceFile,
    loader: Option<crate::loader::LoaderChoice>,
) -> LauncherResult<()> {
    if let Some(loader) = loader
        && instance.loader.as_ref() != Some(&loader)
    {
        let change = MutationRequest {
            request_id: uuid::Uuid::new_v4().to_string(),
            payload: crate::state::dto::SetInstanceLoaderPayload {
                instance_id: instance.id,
                version: loader.version,
                without_copy: false,
                kind: Some(loader.kind),
            },
        };
        blocking(app.clone(), move |state| state.set_instance_loader(change)).await?;
    }
    Ok(())
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct ModsExportPackPayload {
    pub instance_id: crate::storage::paths::InstanceId,
    pub choice: crate::mods::pack::ExportChoice,
    pub title: Option<String>,
    /// On a phone: Android's share sheet instead of the save dialog.
    #[serde(default)]
    pub share: bool,
    /// `.mrpack` unless the CurseForge app's zip is asked for.
    #[serde(default)]
    pub format: crate::mods::pack::ExportFormat,
}

/// What an export wrote.
#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ModsExportResult {
    /// False when the player closed the save dialog.
    pub saved: bool,
    /// File name of the written archive (not the full path).
    pub file_name: Option<String>,
    /// The archive written.
    pub format: crate::mods::pack::ExportFormat,
    pub report: Option<crate::mods::pack::ExportReport>,
}

/// A file name for a modpack export: `.mrpack`, or `.zip` for the
/// CurseForge app.
fn pack_file_name(name: &str, format: crate::mods::pack::ExportFormat) -> String {
    let base = export_file_name(name);
    let base = base.strip_suffix(".zip").unwrap_or(&base);
    let base = if base == "world" { "modpack" } else { base };
    match format {
        crate::mods::pack::ExportFormat::Mrpack => format!("{base}.mrpack"),
        crate::mods::pack::ExportFormat::Curseforge => format!("{base}.zip"),
    }
}

/// Saves an installation as a Modrinth modpack (`.mrpack`) or a CurseForge
/// app zip where the player chooses: mods the catalog knows
/// from Modrinth (or CurseForge) named, the rest copied in.
#[tauri::command]
pub async fn mods_export_pack<R: Runtime>(
    app: AppHandle<R>,
    payload: ModsExportPackPayload,
) -> LauncherResult<ModsExportResult> {
    let id = payload.instance_id;
    let mods = mods(&app);
    let claim = mods.content.claim(id)?;
    let state = app.state::<AppState>();
    state.activity().ensure_instance_idle(id)?;
    let (root, instance) = crate::mods::content::instance_of(&state, id)?;
    let lock = crate::mods::content::load_lock(&root, id);
    let title = window_title(payload.title, "Export the modpack");
    let format = payload.format;
    if format == crate::mods::pack::ExportFormat::Curseforge
        && !instance.loader.as_ref().is_some_and(|l| {
            crate::mods::pack::curseforge_loader(&instance.version_id, l).is_some()
        })
    {
        return Err(LauncherError::invalid_input(
            "The CurseForge app can’t open installations with this loader.",
        ));
    }
    let file_name = pack_file_name(&instance.display_name, format);
    let language = state.settings().language;
    let filter = match format {
        crate::mods::pack::ExportFormat::Mrpack => crate::file_dialog::Filter {
            name: crate::i18n::t(language.as_str(), "dialogs.filterModrinthPack"),
            extensions: &["mrpack"],
        },
        crate::mods::pack::ExportFormat::Curseforge => crate::file_dialog::Filter {
            name: crate::i18n::t(language.as_str(), "dialogs.filterCurseforgePack"),
            extensions: &["zip"],
        },
    };
    let target = crate::file_dialog::save_or_share(&app, title, file_name, filter, payload.share)
        .await
        .map_err(export_location)?;
    let Some(target) = target else {
        return Ok(ModsExportResult {
            saved: false,
            file_name: None,
            format,
            report: None,
        });
    };
    let path = target.path().to_path_buf();
    // The dialog took a while; the game may have started meanwhile.
    state.activity().ensure_instance_idle(id)?;
    let info = crate::mods::pack::ExportInfo {
        name: instance.display_name.clone(),
        version_number: lock
            .pack
            .as_ref()
            .map_or_else(|| "1.0.0".to_owned(), |p| p.version_number.clone()),
        game: instance.version_id.clone(),
        loader: instance.loader.clone(),
        graphics: crate::graphics::PackGraphics::of(&instance.graphics),
    };
    let report = match format {
        crate::mods::pack::ExportFormat::Mrpack => {
            crate::mods::pack::export(
                &mods.client,
                &root.game_dir(id),
                info,
                payload.choice,
                path,
                &claim.cancel,
            )
            .await?
        }
        crate::mods::pack::ExportFormat::Curseforge => {
            crate::mods::pack::export_curseforge(
                &mods.client,
                &root.game_dir(id),
                info,
                payload.choice,
                path,
                &claim.cancel,
            )
            .await?
        }
    };
    drop(claim);
    let file_name = target.finish().await.map_err(export_location)?;
    Ok(ModsExportResult {
        saved: true,
        file_name,
        format,
        report: Some(report),
    })
}

/// What sharing an installation would take: its files sorted, the
/// pack and the code it went out as before, and the next version numbers.
#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ModsPublishCheck {
    pub check: crate::mods::publish::PublishCheck,
    /// The account's pack in the catalog's lists this installation became.
    pub pack: Option<crate::mods::OwnPack>,
    /// The code it was shared by with friends or a link, as the player sees it.
    pub code: Option<String>,
    /// Who it last went to: friends, link or all.
    pub who: Option<String>,
    /// The next version for everyone in the catalog, and for friends and a link.
    pub next_for_all: String,
    pub next_for_code: String,
    /// The installation's name, for the title.
    pub name: String,
    /// The player is a co-author of the pack this installation came by
    /// its update goes to the owner's code.
    pub author: Option<crate::mods::share::AuthorSide>,
    /// The words the pack's page has now, which an update keeps unless the
    /// player writes new ones; `None` without a live pack or when the catalog
    /// cannot say.
    pub words: Option<crate::mods::OwnWords>,
}

/// A co-author's installation: one that came by a code whose owner
/// made the player a co-author. Its record names the owner's pack and the
/// version the code led to when this installation last had it; a player who
/// is no longer a co-author loses the record. `None` for the owner's own
/// installation, any other, or when the catalog cannot say.
async fn author_record<R: Runtime>(
    app: &AppHandle<R>,
    root: &crate::storage::paths::DataRoot,
    id: crate::storage::paths::InstanceId,
    lock: &crate::mods::content::ContentLock,
) -> Option<(crate::mods::share::Record, crate::mods::share::AuthorSide)> {
    use crate::mods::share;
    let record = share::record(root, id);
    if record.as_ref().is_some_and(|r| !r.author) {
        return None;
    }
    let pack = lock.pack.as_ref().filter(|p| !p.unfollowed)?;
    let code = pack.share.as_deref().and_then(share::read_code)?;
    let client = &mods(app).client;
    let state = app.state::<AppState>();
    let me = state.accounts_file().launcher_account.map(|a| a.id);
    let friends = friends_named(app);
    let authors = match client.authors(app, &code, me.as_deref(), &friends).await {
        Ok(authors) => Some(authors),
        // Taken off the pack's authors (or the pack is gone): the installation is
        // the player's own again, to share as theirs.
        Err(e) if e.message == share::not_found_message() => {
            if record.is_some() {
                share::forget_record(root, id);
            }
            return None;
        }
        Err(_) => None,
    };
    if authors.as_ref().is_some_and(|a| a.me != "author") || authors.is_none() && record.is_none() {
        if authors.is_some() && record.is_some() {
            share::forget_record(root, id);
        }
        return None;
    }
    let mut record = match record.filter(|r| r.code == code && r.project == pack.project_id) {
        Some(record) => record,
        None => share::Record::author(
            &pack.project_id,
            &code,
            &pack.version_number,
            &pack.version_id,
        ),
    };
    let history = client
        .history(app, &code, me.as_deref(), &friends)
        .await
        .ok()?;
    // The installation took the version the code leads to now: on top of it.
    if pack.version_id == history.version {
        record.base.clone_from(&history.version);
        record.version.clone_from(&pack.version_number);
    }
    let _ = share::save_record(root, id, &record);
    let behind = if record.base == history.version {
        None
    } else {
        history.steps.into_iter().find(|s| s.current)
    };
    Some((
        record,
        share::AuthorSide {
            behind,
            next: history.next,
        },
    ))
}

#[tauri::command]
pub async fn mods_publish_check<R: Runtime>(
    app: AppHandle<R>,
    instance_id: crate::storage::paths::InstanceId,
    choice: crate::mods::pack::ExportChoice,
) -> LauncherResult<ModsPublishCheck> {
    use crate::mods::{publish, share};
    crate::mods::online(&app.state::<AppState>())?;
    let mods = mods(&app);
    let state = app.state::<AppState>();
    let (root, instance) = crate::mods::content::instance_of(&state, instance_id)?;
    // Told before anything is gathered or sent: the catalog takes no other loader.
    publish::shareable_loader(instance.loader.as_ref())?;
    let lock = crate::mods::content::load_lock(&root, instance_id);
    let sorted = publish::sort(&mods.client, &root.game_dir(instance_id), choice).await?;
    let mut check = sorted.check;
    check.published.clone_from(&lock.published);
    let pack = match &lock.published {
        Some(id) => mods
            .client
            .own_packs(&app)
            .await?
            .into_iter()
            .find(|p| &p.id == id),
        None => None,
    };
    let author = author_record(&app, &root, instance_id, &lock).await;
    let record = match &author {
        Some((record, _)) => Some(record.clone()),
        None => share::record(&root, instance_id).filter(|r| !r.author),
    };
    let live = pack.as_ref().filter(|p| p.status != "removed");
    let words = match live {
        Some(p) if p.kind == "modpack" => mods.client.own_words(&p.id).await.ok(),
        _ => None,
    };
    let who = if live.is_some() {
        Some("all".to_owned())
    } else {
        record.as_ref().map(|r| r.who.clone())
    };
    Ok(ModsPublishCheck {
        check,
        next_for_all: publish::next_version(live.and_then(|p| p.latest.as_deref())),
        next_for_code: match &author {
            Some((_, side)) => side.next.clone(),
            None => publish::next_version(record.as_ref().map(|r| r.version.as_str())),
        },
        code: record.as_ref().map(|r| share::shown(&r.code)),
        who,
        pack,
        name: instance.display_name,
        author: author.map(|(_, side)| side),
        words,
    })
}

/// A picture the player picked for what they share, checked.
#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ModsPickedIcon {
    /// `data:` address of the picture, for the form to show.
    pub preview: String,
}

/// Picks a pack's icon in the native dialog. `Ok(None)` when it was closed.
#[tauri::command]
pub async fn mods_publish_icon<R: Runtime>(
    app: AppHandle<R>,
    title: Option<String>,
    screenshot: Option<bool>,
) -> LauncherResult<Option<ModsPickedIcon>> {
    use base64::Engine as _;
    let title = window_title(title, "Choose the pack's icon");
    // A screenshot for the page may be larger than an icon.
    let most = if screenshot == Some(true) {
        crate::mods::own_file::MAX_SHOT as u64
    } else {
        crate::mods::publish::MAX_ICON
    };
    let filter = crate::file_dialog::Filter {
        name: "PNG, JPEG, WebP",
        extensions: &["png", "jpg", "jpeg", "webp"],
    };
    let picked = crate::file_dialog::pick_file(&app, title, filter, most)
        .await
        .map_err(crate::file_dialog::FileProblem::launcher_error)?;
    let Some(picked) = picked else {
        return Ok(None);
    };
    let (name, bytes) = tauri::async_runtime::spawn_blocking(move || {
        crate::mods::publish::read_picture(picked.path(), most)
    })
    .await
    .map_err(|_| crate::error::LauncherError::internal("Couldn’t read the icon."))??;
    let media_type = match name {
        "icon.png" => "image/png",
        "icon.jpg" => "image/jpeg",
        _ => "image/webp",
    };
    let preview = format!(
        "data:{media_type};base64,{}",
        base64::engine::general_purpose::STANDARD.encode(&bytes)
    );
    Ok(Some(ModsPickedIcon { preview }))
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct ModsPublishPayload {
    pub instance_id: crate::storage::paths::InstanceId,
    pub form: crate::mods::publish::PublishForm,
    /// friends, link or all.
    pub who: String,
    /// The pack's picture: a `data:` address of a PNG, JPEG or WebP picture.
    #[serde(default)]
    pub picture: Option<String>,
    /// A new pack even when this installation was shared before.
    #[serde(default)]
    pub as_new: bool,
}

/// Shares an installation: with everyone as the player's own pack
/// of the catalog, or with friends and a link as a pack only a code leads
/// to. The player's own mods go first, as their own files for the same
/// people; a pack shared before gets a new version.
#[tauri::command]
pub async fn mods_publish<R: Runtime>(
    app: AppHandle<R>,
    payload: ModsPublishPayload,
) -> LauncherResult<crate::mods::publish::Published> {
    let icon = payload
        .picture
        .as_deref()
        .map(crate::mods::own_file::picture_bytes)
        .transpose()?
        .map(|(bytes, name)| (name, bytes));
    share_installation(
        &app,
        payload.instance_id,
        payload.form,
        &payload.who,
        icon,
        payload.as_new,
        false,
    )
    .await
}

/// The heart of "Share", for the screen and for Fenek's quick code
/// (`reuse`: an installation whose files did not change keeps its version).
#[allow(clippy::too_many_lines)]
async fn share_installation<R: Runtime>(
    app: &AppHandle<R>,
    id: crate::storage::paths::InstanceId,
    mut form: crate::mods::publish::PublishForm,
    who: &str,
    icon: Option<(&'static str, Vec<u8>)>,
    as_new: bool,
    reuse: bool,
) -> LauncherResult<crate::mods::publish::Published> {
    use crate::mods::{own_file, publish, share};
    crate::mods::online(&app.state::<AppState>())?;
    let who = match who {
        "friends" => "friends",
        "link" => "link",
        "all" => "all",
        _ => {
            return Err(crate::error::LauncherError::invalid_input(
                "Choose who gets it.",
            ));
        }
    };
    let listed = who == "all";
    let mods = mods(app);
    let claim = mods.content.claim(id)?;
    let state = app.state::<AppState>();
    state.activity().ensure_instance_idle(id)?;
    let (root, instance) = crate::mods::content::instance_of(&state, id)?;
    crate::mods::publish::shareable_loader(instance.loader.as_ref())?;
    let lock = crate::mods::content::load_lock(&root, id);
    let record = share::record(&root, id);
    // A co-author's update: to the owner's code only, and only on top
    // of the version it leads to now; checked again when the code moves.
    let author = record.as_ref().filter(|r| r.author);
    if let Some(author) = author {
        if listed || as_new {
            // The owner chooses who gets the pack; the screen never offers it.
            return Err(crate::error::LauncherError::invalid_input(
                "Choose who gets it.",
            ));
        }
        if let Some(lead) = mods.client.lead(&author.code).await?
            && lead.version != author.base
        {
            return Ok(publish::Published::Behind {
                version: lead.version,
            });
        }
    }
    if form.version.trim().is_empty() {
        form.version = if listed {
            let pack = match &lock.published {
                Some(p) if !as_new => mods
                    .client
                    .own_packs(app)
                    .await?
                    .into_iter()
                    .find(|o| &o.id == p),
                _ => None,
            };
            publish::next_version(
                pack.as_ref()
                    .filter(|p| p.status != "removed")
                    .and_then(|p| p.latest.as_deref()),
            )
        } else {
            publish::next_version(record.as_ref().map(|r| r.version.as_str()))
        };
    }
    let meta = publish::meta(&form)?;
    let game_dir = root.game_dir(id);
    let mut sorted = publish::sort(&mods.client, &game_dir, form.choice.clone()).await?;
    if !sorted.check.ready() {
        return Err(crate::error::LauncherError::invalid_input(
            "Some mods in this installation can’t be included. Check the list.",
        ));
    }
    if sorted.check.linked == 0 && sorted.check.own.is_empty() {
        return Err(crate::error::LauncherError::invalid_input(
            "This installation has no mods, resource packs or shaders to share.",
        ));
    }
    // The dialog's rows; without them, what the installation itself passes on.
    let graphics = form.graphics.map_or_else(
        || crate::graphics::PackGraphics::of(&instance.graphics),
        crate::graphics::PackGraphics::from,
    );
    let target = publish::Target {
        game: instance.version_id.clone(),
        loader: instance.loader.clone(),
        graphics,
    };
    // Unchanged since the last code: it still leads to it.
    if reuse
        && let Some(record) = record.as_ref()
        && sorted.check.own.is_empty()
        && record.digest == sorted.digest(&target)
        && let Ok(found) = mods.client.shared(&record.code).await
        && found.project == record.project
    {
        return Ok(publish::Published::Published {
            project_id: found.project,
            slug: String::new(),
            version_id: found.version,
            code: Some(found.code),
        });
    }
    // The player's own mods first, as their own files for the same people.
    let target_of = own_file::For {
        dir: root.instance_dir(id),
        game_dir: game_dir.clone(),
        game: instance.version_id.clone(),
        loader: instance.loader.as_ref().map(|l| l.kind.as_str()),
    };
    for path in sorted.check.own.clone() {
        let (title, shared) =
            own_file::share_as_is(app, &mods.client, &target_of, &path, who, None, &|| true)
                .await?;
        if let Some(own_file::Uploaded::Answered(own_file::Shared::Refused { code, paths })) =
            shared
        {
            return Ok(publish::Published::OwnRefused {
                file: path,
                title,
                code,
                paths,
            });
        }
    }
    sorted.take_own_along();
    let digest = sorted.digest(&target);
    // What "Mine" compares with later for "Changed".
    let print = {
        let (mods, root) = (Arc::clone(&mods), root.clone());
        tauri::async_runtime::spawn_blocking(move || {
            crate::mods::mine::local(&mods.content, &root, id, "").print
        })
        .await
        .map_err(|_| crate::error::LauncherError::internal("Couldn’t read the installation."))?
    };
    let part = publish::part_path(&root.instance_dir(id));
    {
        let part = part.clone();
        let cancel = claim.cancel.clone();
        tauri::async_runtime::spawn_blocking(move || {
            publish::write(&part, &sorted, &target, &meta, icon, &cancel)
        })
        .await
        .map_err(|_| crate::error::LauncherError::internal("Couldn’t save the modpack."))??;
    }
    let emitter = app.clone();
    let instance_key = id.to_string();
    let sent = move |bytes: u64, total: u64| {
        let _ = tauri::Emitter::emit(
            &emitter,
            crate::mods::PROGRESS_EVENT,
            crate::mods::content::Progress {
                instance_id: instance_key.clone(),
                phase: "uploading",
                files: 0,
                total_files: 0,
                bytes,
                total_bytes: total,
            },
        );
    };
    let earlier = match (listed, as_new) {
        (_, true) => None,
        (true, false) => lock.published.as_deref(),
        (false, false) => record.as_ref().map(|r| r.project.as_str()),
    };
    let mut published = mods
        .client
        .publish(app, &part, earlier, !listed, &claim.cancel, &sent)
        .await;
    // The earlier pack is gone (removed, or of another account now): a new one.
    // Never for a co-author, whose update belongs to the owner's pack.
    if author.is_none() && earlier.is_some() && published.as_ref().is_err_and(share::earlier_gone) {
        published = mods
            .client
            .publish(app, &part, None, !listed, &claim.cancel, &sent)
            .await;
    }
    let _ = std::fs::remove_file(&part);
    let published = published?;
    let publish::Published::Published {
        project_id,
        slug,
        version_id,
        ..
    } = published
    else {
        return Ok(published);
    };
    // The other kind of device's row is kept for the next share.
    let (_, other) = graphics.here();
    let _ = state.update_instance(id, |i| i.graphics.for_other = other);
    if listed {
        let mut lock = crate::mods::content::load_lock(&root, id);
        lock.published = Some(project_id.clone());
        lock.published_print = Some(print);
        crate::mods::content::save_published(&root, id, &lock)?;
        state
            .console()
            .info("Mods: an installation was published as a pack");
        drop(claim);
        return Ok(publish::Published::Published {
            project_id,
            slug,
            version_id,
            code: None,
        });
    }
    if let Some(author) = author {
        let moved = mods
            .client
            .move_code(app, &version_id, &author.code, &author.base)
            .await?;
        let found = match moved {
            share::Moved::Behind { version } => return Ok(publish::Published::Behind { version }),
            share::Moved::Moved(found) => found,
        };
        let mut saved = share::Record::author(&project_id, &found.code, &form.version, &version_id);
        saved.digest = digest;
        saved.print = print;
        share::save_record(&root, id, &saved)?;
        // The installation is the version everyone gets now: no update to it.
        let mut lock = crate::mods::content::load_lock(&root, id);
        if let Some(pack) = lock.pack.as_mut() {
            pack.version_id.clone_from(&version_id);
            pack.version_number.clone_from(&form.version);
        }
        crate::mods::content::save_published(&root, id, &lock)?;
        state
            .console()
            .info("Mods: a co-author updated a shared pack");
        tell_pack_updated(app, found.code.clone());
        drop(claim);
        return Ok(publish::Published::Published {
            project_id,
            slug,
            version_id,
            code: Some(found.code),
        });
    }
    let same_pack = record.as_ref().filter(|r| r.project == project_id);
    let found = match same_pack {
        // The installation's code, unless the player took it back.
        Some(r) => match mods.client.share(app, &version_id, Some(&r.code)).await {
            Err(e) if e.message == share::not_found_message() => {
                mods.client.share(app, &version_id, None).await
            }
            other => other,
        },
        None => mods.client.share(app, &version_id, None).await,
    }?;
    let mut saved = share::Record::new(&found.project, &found.code, &digest, who, &form.version);
    saved.print = print;
    share::save_record(&root, id, &saved)?;
    state
        .console()
        .info("Mods: an installation was shared by a code");
    // "Update for friends": the same code leads to the new version now, and
    // the friends online who have the pack hear of it at once.
    if same_pack.is_some_and(|r| r.code == found.code) {
        tell_pack_updated(app, found.code.clone());
    }
    drop(claim);
    Ok(publish::Published::Published {
        project_id,
        slug,
        version_id,
        code: Some(found.code),
    })
}

/// One jar of an installation as the share screen shows it: the
/// name the mod gives itself and its logo, as Fenek reads them.
#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ModsShareLook {
    pub path: String,
    pub title: String,
    /// A `data:` address of the mod's logo.
    pub picture: Option<String>,
}

/// Jars read for one share screen at most.
const MAX_LOOKS: usize = 16;

/// The names and logos of some jars of an installation: the
/// player's own mods for their rows, and pictures for the pack's icon.
#[tauri::command]
pub async fn mods_share_looks<R: Runtime>(
    app: AppHandle<R>,
    instance_id: crate::storage::paths::InstanceId,
    paths: Vec<String>,
) -> LauncherResult<Vec<ModsShareLook>> {
    let state = app.state::<AppState>();
    let (root, _) = crate::mods::content::instance_of(&state, instance_id)?;
    let game_dir = root.game_dir(instance_id);
    tauri::async_runtime::spawn_blocking(move || {
        paths
            .into_iter()
            .take(MAX_LOOKS)
            .filter_map(|path| {
                let (file, kind, name) = crate::mods::own_file::resolve(&game_dir, &path).ok()?;
                let draft = crate::mods::own_file::draft(file, kind, &name).ok()?;
                Some(ModsShareLook {
                    path,
                    title: draft.title,
                    picture: draft.pictures.into_iter().next(),
                })
            })
            .collect()
    })
    .await
    .map_err(|_| crate::error::LauncherError::internal("Couldn’t read the files."))
}

/// What the share form of a player's own file starts with: the name,
/// words and pictures Fenek found in the file.
#[tauri::command]
pub async fn mods_own_file_draft<R: Runtime>(
    app: AppHandle<R>,
    instance_id: crate::storage::paths::InstanceId,
    path: String,
) -> LauncherResult<crate::mods::own_file::Draft> {
    let state = app.state::<AppState>();
    let (root, _) = crate::mods::content::instance_of(&state, instance_id)?;
    let game_dir = root.game_dir(instance_id);
    tauri::async_runtime::spawn_blocking(move || {
        if let Some(folder) = crate::mods::own_file::world_of(&path) {
            return world_draft(&game_dir, folder);
        }
        let (file, kind, name) = crate::mods::own_file::resolve(&game_dir, &path)?;
        crate::mods::own_file::draft(file, kind, &name)
    })
    .await
    .map_err(|_| crate::error::LauncherError::internal("Couldn’t read the file."))?
}

/// The share form of a world as a map: its name and icon, its size,
/// and what stays out of it.
fn world_draft(
    game_dir: &std::path::Path,
    folder: &str,
) -> LauncherResult<crate::mods::own_file::Draft> {
    let details = crate::worlds::saves::details(game_dir, folder)?;
    let dir = crate::worlds::saves::world_dir(game_dir, folder)?;
    Ok(crate::mods::own_file::Draft {
        kind: "world".to_owned(),
        file_name: folder.to_owned(),
        size: details.bytes.unwrap_or_default(),
        title: details.summary.name,
        summary: String::new(),
        pictures: details.summary.icon.into_iter().collect(),
        left_out: crate::worlds::saves::map_left_out(&dir)?,
    })
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct ModsOwnFileSharePayload {
    pub instance_id: crate::storage::paths::InstanceId,
    pub path: String,
    pub form: crate::mods::own_file::ShareForm,
}

/// Shares a player's own file with friends, by a link or with everyone
/// the catalog checks it and answers with its code, the catalog's
/// own project for a file it has, or why it refused.
#[tauri::command]
pub async fn mods_own_file_share<R: Runtime>(
    app: AppHandle<R>,
    payload: ModsOwnFileSharePayload,
) -> LauncherResult<crate::mods::own_file::Shared> {
    use crate::mods::own_file;
    crate::mods::online(&app.state::<AppState>())?;
    let state = app.state::<AppState>();
    let id = payload.instance_id;
    let (root, instance) = crate::mods::content::instance_of(&state, id)?;
    let game_dir = root.game_dir(id);
    let shots = {
        let (root, wanted) = (root.clone(), payload.form.shots.clone());
        tauri::async_runtime::spawn_blocking(move || own_file::shots_bytes_of(&root, id, &wanted))
            .await
            .map_err(|_| {
                crate::error::LauncherError::internal("Couldn’t read the screenshots.")
            })??
    };
    // A world goes as a map: packed first, without its players' data.
    let packed_map = match own_file::world_of(&payload.path) {
        Some(folder) => {
            let dir = crate::worlds::saves::world_dir(&game_dir, folder)?;
            if crate::worlds::level_rules::in_use(&dir) {
                return Err(crate::error::LauncherError::invalid_input(
                    "This world is open in the game. Close it and try again.",
                ));
            }
            let zip = own_file::PartFile::unique(&root.instance_dir(id));
            let out = zip.path().to_path_buf();
            let name = folder.to_owned();
            tauri::async_runtime::spawn_blocking(move || {
                crate::worlds::saves::pack_map(&dir, &name, &out, own_file::MAX_FILE)
            })
            .await
            .map_err(|_| crate::error::LauncherError::internal("Couldn’t prepare the world."))??;
            Some((zip, folder.to_owned()))
        }
        None => None,
    };
    let (file, kind, name) = match &packed_map {
        Some((zip, folder)) => (
            std::fs::File::open(zip.path()).map_err(|_| {
                crate::error::LauncherError::internal("Couldn’t prepare the world.")
            })?,
            "world",
            crate::worlds::saves::zip_name(folder),
        ),
        None => own_file::resolve(&game_dir, &payload.path)?,
    };
    let loader = instance.loader.as_ref().map(|l| l.kind.as_str());
    let meta = own_file::meta(&payload.form, kind, &instance.version_id, loader)?;
    let icon = payload
        .form
        .picture
        .as_deref()
        .map(own_file::picture_bytes)
        .transpose()?;
    let envelope = own_file::PartFile::unique(&root.instance_dir(id));
    {
        let out_path = envelope.path().to_path_buf();
        let upload = own_file::upload_name(&name, kind);
        tauri::async_runtime::spawn_blocking(move || {
            own_file::envelope(
                &out_path,
                file,
                &upload,
                &meta,
                icon.as_ref().map(|(b, n)| (b.as_slice(), *n)),
                &shots,
            )
        })
        .await
        .map_err(|_| crate::error::LauncherError::internal("Couldn’t prepare the file."))??;
    }
    drop(packed_map);
    let shared = mods(&app)
        .client
        .share_own_file(&app, envelope.path())
        .await?;
    if matches!(shared, own_file::Shared::Shared { .. }) {
        state.console().info("Mods: a player's own file was shared");
    }
    Ok(shared)
}

/// Fenek's quick code for an installation: shared by a link,
/// with its name; unchanged, the code still leads to it.
#[tauri::command]
pub async fn mods_share<R: Runtime>(
    app: AppHandle<R>,
    instance_id: crate::storage::paths::InstanceId,
) -> LauncherResult<crate::mods::share::Share> {
    let state = app.state::<AppState>();
    let (_, instance) = crate::mods::content::instance_of(&state, instance_id)?;
    let form = crate::mods::publish::PublishForm {
        title: crate::mods::share::title_of(&instance.display_name),
        ..crate::mods::publish::PublishForm::default()
    };
    match share_installation(&app, instance_id, form, "link", None, false, true).await? {
        crate::mods::publish::Published::Published {
            code: Some(code), ..
        } => mods(&app).client.shared(&code).await,
        _ => Err(crate::error::LauncherError::invalid_input(
            "Some files in this installation are being held back by the catalog’s check or aren’t in the catalog. Check the mods.",
        )),
    }
}

/// Where a code a friend gave leads: the pack's version to install.
#[tauri::command]
pub async fn mods_shared<R: Runtime>(
    app: AppHandle<R>,
    code: String,
) -> LauncherResult<crate::mods::share::Share> {
    mods(&app).client.shared(&code).await
}

#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct ModsInstallSharedPayload {
    pub instance_id: crate::storage::paths::InstanceId,
    pub code: String,
    /// The friend's nick, as the chat shows it.
    pub from: String,
}

/// Puts a player's own file a friend shared by code into an
/// installation; returns its path in the game folder.
#[tauri::command]
pub async fn mods_install_shared<R: Runtime>(
    app: AppHandle<R>,
    payload: ModsInstallSharedPayload,
) -> LauncherResult<String> {
    crate::mods::online(&app.state::<AppState>())?;
    // The parent asked for the PIN before another player's file: the
    // interface asks for it and tries again.
    if parent_pin_needed() {
        return Err(parent_pin_refusal());
    }
    let id = payload.instance_id;
    let mods = mods(&app);
    let claim = mods.content.claim(id)?;
    app.state::<AppState>()
        .activity()
        .ensure_instance_idle(id)?;
    let shared = mods.client.shared(&payload.code).await?;
    let (root, instance) = crate::mods::content::instance_of(&app.state::<AppState>(), id)?;
    if let Some(file) = &shared.file
        && file.kind == "mod"
    {
        let target = crate::mods::content::Target::of(&instance);
        let fits = shared
            .loader
            .as_deref()
            .is_none_or(|l| target.mod_loaders().contains(&l));
        if !fits {
            return Err(LauncherError::invalid_input(
                "This mod is made for a different mod loader than this installation’s.",
            ));
        }
    }
    // A file still being checked (stage 2): only where the sandbox closes the
    // network, never under parental controls, by the catalog's grant to a friend.
    let held = match &shared.file {
        Some(file) if file.checking => {
            crate::mods::held::may_install(crate::parental::shared().has_pin())?;
            Some(
                mods.client
                    .held_file(&app, &payload.code, file.size)
                    .await?,
            )
        }
        _ => None,
    };
    let path = mods
        .content
        .install_shared(&root, id, &shared, &payload.from, held, &claim.cancel)
        .await?;
    drop(claim);
    Ok(path)
}

/// The newest version of the pack an installation was made from: by the
/// code it came by, or among the catalog's versions.
#[tauri::command]
pub async fn mods_pack_newest<R: Runtime>(
    app: AppHandle<R>,
    instance_id: crate::storage::paths::InstanceId,
) -> LauncherResult<crate::mods::pack::Newest> {
    let state = app.state::<AppState>();
    let (root, instance) = crate::mods::content::instance_of(&state, instance_id)?;
    let Some(pack) = crate::mods::content::load_lock(&root, instance_id).pack else {
        return Err(crate::error::LauncherError::invalid_input(
            "This installation was not made from a modpack.",
        ));
    };
    crate::mods::pack::newest(&mods(&app).client, &pack, &instance.version_id).await
}

/// Gives an installation made from a pack the code it was shared by, for
/// one installed before installations kept it: only a code that leads to
/// this same pack.
#[tauri::command]
pub async fn mods_pack_code<R: Runtime>(
    app: AppHandle<R>,
    instance_id: crate::storage::paths::InstanceId,
    code: String,
) -> LauncherResult<crate::mods::pack::PackSummary> {
    use crate::mods::share::read_code;
    let state = app.state::<AppState>();
    let unknown = || {
        crate::error::LauncherError::invalid_input(
            "There’s no pack with this code. Check the code and try again.",
        )
    };
    let code = read_code(&code).ok_or_else(unknown)?;
    let (root, _) = crate::mods::content::instance_of(&state, instance_id)?;
    let mods = mods(&app);
    let Some(pack) = crate::mods::content::load_lock(&root, instance_id).pack else {
        return Err(crate::error::LauncherError::invalid_input(
            "This installation was not made from a modpack.",
        ));
    };
    let lead = mods.client.lead(&code).await?.ok_or_else(unknown)?;
    if lead.project != pack.project_id {
        return Err(crate::error::LauncherError::invalid_input(
            "This code is for a different pack, not the one this installation was made from.",
        ));
    }
    let claim = mods.content.claim(instance_id)?;
    let summary = crate::mods::pack::keep_code(&root, instance_id, &pack.project_id, &code)?;
    drop(claim);
    crate::mods::share::say_listed(&app, instance_id);
    Ok(summary)
}

/// The new version by the code to ask about at Play (stage 3); none
/// offline, for a pack that came another way, or when nothing is new.
#[tauri::command]
pub async fn mods_pack_due<R: Runtime>(
    app: AppHandle<R>,
    instance_id: crate::storage::paths::InstanceId,
) -> LauncherResult<Option<crate::mods::pack::PackDue>> {
    let state = app.state::<AppState>();
    let (root, instance) = crate::mods::content::instance_of(&state, instance_id)?;
    let Some(pack) = crate::mods::content::load_lock(&root, instance_id)
        .pack
        .filter(|p| p.share.is_some())
    else {
        return Ok(None);
    };
    if crate::mods::online(&state).is_err() {
        return Ok(None);
    }
    let client = &mods(&app).client;
    let found = match crate::mods::pack::newest(client, &pack, &instance.version_id).await? {
        // A version the catalog is still keeping, or holds back, is offered once it can
        // go in: an update that can't would keep a friend with "Update without asking"
        // from playing at all.
        crate::mods::pack::Newest::Newer { version }
            if !client
                .pack(&version.id, false)
                .await
                .is_ok_and(|p| p.ready()) =>
        {
            crate::mods::pack::Newest::Latest
        }
        found => found,
    };
    let revoked = found == crate::mods::pack::Newest::Revoked;
    let due = crate::mods::pack::due_of(&pack, found);
    // What Play found (stage 4): a version to offer, or the code taken
    // back; never which pack or code.
    if due.is_some() {
        crate::stats::event(&state, crate::stats::Area::Pack, "code_offered");
    } else if revoked {
        crate::stats::event(&state, crate::stats::Area::Pack, "code_revoked");
    }
    Ok(due)
}

/// The loader as the player reads it: `Fabric 0.16.9`.
fn loader_line(loader: Option<&crate::loader::LoaderChoice>) -> Option<String> {
    loader.map(|l| format!("{} {}", l.kind.name(), l.version))
}

/// What another version of an installation's pack changes: the projects it
/// adds, updates and removes, and another Minecraft version or loader.
#[tauri::command]
pub async fn mods_pack_changes<R: Runtime>(
    app: AppHandle<R>,
    instance_id: crate::storage::paths::InstanceId,
    version: String,
) -> LauncherResult<crate::mods::changes::Changes> {
    use crate::mods::Catalog;
    let state = app.state::<AppState>();
    if !crate::mods::our_id(&version) {
        return Err(crate::error::LauncherError::invalid_input(
            "This version is not in the catalog.",
        ));
    }
    let (root, instance) = crate::mods::content::instance_of(&state, instance_id)?;
    let Some(pack) = crate::mods::content::load_lock(&root, instance_id).pack else {
        return Err(crate::error::LauncherError::invalid_input(
            "This installation was not made from a modpack.",
        ));
    };
    let client = &mods(&app).client;
    let found = client.version(&version).await?;
    if found.project_id != pack.project_id {
        return Err(crate::error::LauncherError::invalid_input(
            "This is a different modpack, not the one the installation was made from.",
        ));
    }
    let info = client.pack(&version, false).await?;
    if !info.ready() {
        return Err(crate::error::LauncherError::invalid_input(
            "The catalog is still preparing this modpack. Try again soon.",
        ));
    }
    let after = pack_entries(&info);
    let loader = info.loader_choice()?;
    let mut changes = crate::mods::changes::between(
        client,
        &pack.files,
        &after,
        (Some(instance.version_id.as_str()), info.game.as_deref()),
        (
            loader_line(instance.loader.as_ref()),
            loader_line(loader.as_ref()),
        ),
    )
    .await?;
    // What the pack marks optional comes unticked in the update window.
    let optional: std::collections::HashSet<&str> = info
        .files
        .iter()
        .filter(|f| f.optional)
        .map(|f| f.path.as_str())
        .collect();
    for added in &mut changes.added {
        added.optional =
            !added.paths.is_empty() && added.paths.iter().all(|p| optional.contains(p.as_str()));
    }
    changes.yours =
        own_mods_fate(client, &root, instance_id, &instance, &pack, &info, &after).await?;
    Ok(changes)
}

/// What a pack's update does to the player's own mods in `mods/`,
/// for the update window and, picked by itself, for an update without asking.
async fn own_mods_fate<C: crate::mods::Catalog>(
    catalog: &C,
    root: &crate::storage::paths::DataRoot,
    id: crate::storage::paths::InstanceId,
    instance: &crate::storage::models::InstanceFile,
    pack: &crate::mods::pack::PackLock,
    info: &crate::mods::pack::PackInfo,
    after: &[crate::mods::pack::PackEntry],
) -> LauncherResult<Vec<crate::mods::changes::Yours>> {
    let game = root.game_dir(id);
    let own = {
        let (game, pack, after) = (game.clone(), pack.clone(), after.to_vec());
        tokio::task::spawn_blocking(move || {
            crate::mods::changes::own_jars(&game, Some(&pack), &after)
        })
        .await
        .unwrap_or_default()
    };
    // Another Minecraft or loader: the installation as the update leaves it.
    let loader = info.loader_choice()?;
    let target = info
        .game
        .as_deref()
        .filter(|game| {
            *game != instance.version_id
                || loader.as_ref().map(|l| l.kind) != instance.loader.as_ref().map(|l| l.kind)
        })
        .map(|game| crate::mods::content::Target {
            game: game.to_owned(),
            loader: loader.as_ref().map(|l| l.kind),
            loader_version: loader.as_ref().map(|l| l.version.clone()),
        });
    let lock = crate::mods::content::load_lock(root, id);
    crate::mods::changes::yours(catalog, &own, after, &lock, target.as_ref()).await
}

/// What the update window picks at first, for an update without asking.
fn default_own_picks(
    yours: Vec<crate::mods::changes::Yours>,
) -> Vec<crate::mods::changes::YoursPick> {
    yours
        .into_iter()
        .filter(|y| y.pick != "keep" || y.to.is_some())
        .map(|y| crate::mods::changes::YoursPick {
            path: y.path,
            pick: y.pick.to_owned(),
            to: y.to,
        })
        .collect()
}

/// Turns off and takes out the own mods the player picked so; the ones to
/// update for the new Minecraft come back, as (path, version). A file no
/// longer there is passed over.
fn apply_own_picks(
    root: &crate::storage::paths::DataRoot,
    id: crate::storage::paths::InstanceId,
    picks: &[crate::mods::changes::YoursPick],
) -> LauncherResult<Vec<(String, String)>> {
    crate::mods::changes::check_picks(picks)?;
    let game = root.game_dir(id);
    let there = |path: &str| {
        std::fs::symlink_metadata(game.join(path)).is_ok_and(|m| m.file_type().is_file())
    };
    let paths = |word: &str| -> Vec<String> {
        picks
            .iter()
            .filter(|p| p.pick == word && there(&p.path))
            .map(|p| p.path.clone())
            .collect()
    };
    let (off, out) = (paths("off"), paths("remove"));
    if !off.is_empty() {
        crate::mods::content::set_enabled_many(root, id, &off, false)?;
    }
    if !out.is_empty() {
        crate::mods::content::remove_many(root, id, &out)?;
    }
    Ok(picks
        .iter()
        .filter(|p| p.pick == "keep" && there(&p.path))
        .filter_map(|p| Some((p.path.clone(), p.to.clone()?)))
        .collect())
}

/// Puts in the versions for the new Minecraft of the player's own mods; one
/// that cannot go in is turned off, so the game still starts. A cancel stops.
async fn update_own_mods<R: Runtime>(
    app: &AppHandle<R>,
    id: crate::storage::paths::InstanceId,
    updates: &[(String, String)],
    cancel: &crate::download::CancelToken,
) -> LauncherResult<()> {
    if updates.is_empty() {
        return Ok(());
    }
    let mods = mods(app);
    let claim = mods.content.claim_with_cancel(id, cancel.clone())?;
    for (path, to) in updates {
        let payload = ModsInstallPayload {
            instance_id: id,
            version: to.clone(),
            world: None,
            replaces: Some(path.clone()),
            without_copy: true,
        };
        let plan = match mods_plan_for(app, &payload).await {
            Ok((_, plan)) if plan.ready() && plan.approval.is_none() => Some(plan),
            _ => None,
        };
        let went = match plan {
            Some(plan) => {
                let root = app.state::<AppState>().require_data_root()?;
                match mods
                    .content
                    .install(&mods.client, &root, id, plan, &claim.cancel, &|_| {})
                    .await
                {
                    Ok(_) => true,
                    Err(e) if e.code == crate::error::ErrorCode::OperationCancelled => {
                        return Err(e);
                    }
                    Err(_) => false,
                }
            }
            None => false,
        };
        if !went {
            let (path, root) = (path.clone(), app.state::<AppState>().require_data_root()?);
            let _ = blocking(app.clone(), move |_| {
                crate::mods::content::set_enabled(&root, id, &path, false)
            })
            .await;
        }
    }
    Ok(())
}

/// The files a pack version lists, by their SHA-256.
fn pack_entries(info: &crate::mods::pack::PackInfo) -> Vec<crate::mods::pack::PackEntry> {
    info.files
        .iter()
        .filter_map(|f| {
            Some(crate::mods::pack::PackEntry {
                path: f.path.clone(),
                sha256: f.sha256.clone()?,
            })
        })
        .collect()
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct ModsPackAnswerPayload {
    pub instance_id: crate::storage::paths::InstanceId,
    /// The version the player chose "Play as it is" for.
    #[serde(default)]
    pub declined: Option<String>,
    /// "Update without asking".
    pub auto: bool,
    /// "Do not get updates" turned on or off (stage 5).
    #[serde(default)]
    pub unfollowed: Option<bool>,
}

/// Keeps the player's answer about a pack's update by its code (stage
/// 3): the version played without is not asked about again.
#[tauri::command]
pub async fn mods_pack_answer<R: Runtime>(
    app: AppHandle<R>,
    payload: ModsPackAnswerPayload,
) -> LauncherResult<crate::mods::pack::PackSummary> {
    let id = payload.instance_id;
    let mods = mods(&app);
    let claim = mods.content.claim(id)?;
    let state = app.state::<AppState>();
    let (root, _) = crate::mods::content::instance_of(&state, id)?;
    let summary = crate::mods::pack::answer(
        &root,
        id,
        payload.declined.as_deref(),
        payload.auto,
        payload.unfollowed,
    )?;
    drop(claim);
    // Off the owner's list "Installed by", or on it again.
    match payload.unfollowed {
        Some(true) => {
            if let Some(code) = crate::mods::content::load_lock(&root, id)
                .pack
                .and_then(|p| p.share)
            {
                crate::mods::share::say_left(&app, code);
            }
        }
        Some(false) => crate::mods::share::say_listed(&app, id),
        None => {}
    }
    if payload.declined.is_some() {
        crate::stats::event(&state, crate::stats::Area::Pack, "code_as_is");
    }
    Ok(summary)
}

/// Who has the pack of the account's code ("Installed by"): friends of the
/// launcher account by nick, the rest counted. Only friends' accounts are
/// sent; nicks stay on this computer.
#[tauri::command]
pub async fn mods_share_members<R: Runtime>(
    app: AppHandle<R>,
    code: String,
) -> LauncherResult<crate::mods::share::Members> {
    let friends: Vec<(String, String)> = app
        .try_state::<std::sync::Arc<crate::friends::Friends>>()
        .map(|friends| {
            friends
                .view()
                .friends
                .into_iter()
                .map(|p| (p.id, p.nick))
                .collect()
        })
        .unwrap_or_default();
    mods(&app).client.members(&app, &code, &friends).await
}

/// The launcher account's friends by id and nick, as this computer has them.
fn friends_named<R: Runtime>(app: &AppHandle<R>) -> Vec<(String, String)> {
    app.try_state::<std::sync::Arc<crate::friends::Friends>>()
        .map(|friends| {
            friends
                .view()
                .friends
                .into_iter()
                .map(|p| (p.id, p.nick))
                .collect()
        })
        .unwrap_or_default()
}

/// The last versions of a code's pack, each publisher named by this
/// computer: the player, a friend, or no one.
#[tauri::command]
pub async fn mods_share_history<R: Runtime>(
    app: AppHandle<R>,
    code: String,
) -> LauncherResult<crate::mods::share::History> {
    let state = app.state::<AppState>();
    let me = state.accounts_file().launcher_account.map(|a| a.id);
    let friends = friends_named(&app);
    mods(&app)
        .client
        .history(&app, &code, me.as_deref(), &friends)
        .await
}

/// Brings an earlier version of a code's pack back for everyone: a
/// new version with its files, numbered after the newest one, which friends
/// get as an ordinary update. `base` is the version the player saw as current.
#[tauri::command]
pub async fn mods_share_restore<R: Runtime>(
    app: AppHandle<R>,
    code: String,
    version: String,
    base: String,
) -> LauncherResult<crate::mods::share::Restored> {
    let client = &mods(&app).client;
    let history = client.history(&app, &code, None, &[]).await?;
    if history.version != base {
        return Ok(crate::mods::share::Restored::Behind {
            version: history.version,
        });
    }
    let restored = client
        .restore(&app, &code, &version, &history.next, &base)
        .await?;
    if matches!(restored, crate::mods::share::Restored::Done { .. }) {
        let code = crate::mods::share::read_code(&code).unwrap_or(code);
        tell_pack_updated(&app, code);
    }
    Ok(restored)
}

/// Who changes a code's pack: the owner and the co-authors, named by
/// this computer.
#[tauri::command]
pub async fn mods_share_authors<R: Runtime>(
    app: AppHandle<R>,
    code: String,
) -> LauncherResult<crate::mods::share::Authors> {
    let state = app.state::<AppState>();
    let me = state.accounts_file().launcher_account.map(|a| a.id);
    let friends = friends_named(&app);
    mods(&app)
        .client
        .authors(&app, &code, me.as_deref(), &friends)
        .await
}

/// The owner makes a friend who installed the pack a co-author.
#[tauri::command]
pub async fn mods_share_author_add<R: Runtime>(
    app: AppHandle<R>,
    code: String,
    account: String,
) -> LauncherResult<crate::mods::share::AuthorAdded> {
    mods(&app).client.add_author(&app, &code, &account).await
}

/// The owner takes a co-author's right to change the pack away.
#[tauri::command]
pub async fn mods_share_author_remove<R: Runtime>(
    app: AppHandle<R>,
    code: String,
    account: String,
) -> LauncherResult<()> {
    mods(&app).client.remove_author(&app, &code, &account).await
}

/// What going from one version of a pack in the catalog to another changes
/// (a row of a code's history, and bringing a version back).
#[tauri::command]
pub async fn mods_versions_changes<R: Runtime>(
    app: AppHandle<R>,
    before: String,
    after: String,
) -> LauncherResult<crate::mods::changes::Changes> {
    use crate::mods::Catalog;
    if !crate::mods::our_id(&before) || !crate::mods::our_id(&after) {
        return Err(crate::error::LauncherError::invalid_input(
            "This version is not in the catalog.",
        ));
    }
    let client = &mods(&app).client;
    let (one, two, old, new) = tokio::try_join!(
        client.version(&before),
        client.version(&after),
        client.pack(&before, false),
        client.pack(&after, false)
    )?;
    if one.project_id != two.project_id {
        return Err(crate::error::LauncherError::invalid_input(
            "This is a different modpack, not the one the installation was made from.",
        ));
    }
    let (old_loader, new_loader) = (old.loader_choice()?, new.loader_choice()?);
    crate::mods::changes::between(
        client,
        &pack_entries(&old),
        &pack_entries(&new),
        (old.game.as_deref(), new.game.as_deref()),
        (
            loader_line(old_loader.as_ref()),
            loader_line(new_loader.as_ref()),
        ),
    )
    .await
}

/// Tells the friends of the account who have a code's pack that it was
/// updated (stage 6). Only their accounts go to the friends service;
/// those offline learn at the next check.
fn tell_pack_updated<R: Runtime>(app: &AppHandle<R>, code: String) {
    let Some(friends) = app
        .try_state::<std::sync::Arc<crate::friends::Friends>>()
        .map(|f| f.inner().clone())
    else {
        return;
    };
    let app = app.clone();
    tauri::async_runtime::spawn(async move {
        let asked: Vec<(String, String)> = friends
            .view()
            .friends
            .into_iter()
            .map(|p| (p.id, p.nick))
            .collect();
        if asked.is_empty() {
            return;
        }
        let Ok(members) = mods(&app).client.members(&app, &code, &asked).await else {
            return;
        };
        let told: Vec<String> = members.friends.into_iter().map(|f| f.id).collect();
        if friends.pack_updated(&app, &code, told).await.is_err() {
            app.state::<AppState>()
                .console()
                .info("Mods: friends could not be told of a pack's update");
        }
    });
}

/// Sends a pack's card into a friend's or a group's chat (stage 6,
/// "Invite friends"): only its code; the friend's launcher reads the rest
/// from the catalog. The friends service lets it only into rooms with
/// friends, at most 20 a day.
#[tauri::command]
pub async fn friends_send_pack<R: Runtime>(
    app: AppHandle<R>,
    room: String,
    code: String,
) -> FriendsResult<crate::friends::ChatMessage> {
    friends(&app).send_pack(&app, &room, &code).await
}

/// Toggles a curated reaction (safe Unicode emoji or built-in Fenek emote ID)
/// on a chat message.
#[tauri::command]
pub async fn friends_react<R: Runtime>(
    app: AppHandle<R>,
    message: i64,
    emoji: String,
) -> FriendsResult<crate::friends::Reacted> {
    friends(&app).react(&app, message, &emoji).await
}

/// Sends a built-in Fenek sticker emote (`kind = "emote"`) to a chat room.
#[tauri::command]
pub async fn friends_send_emote<R: Runtime>(
    app: AppHandle<R>,
    room: String,
    emote: String,
) -> FriendsResult<crate::friends::ChatMessage> {
    friends(&app).send_emote(&app, &room, &emote).await
}

/// Sets per-room notification mute (`0` = unmuted, `-1` = forever, `>0` = Unix seconds).
#[tauri::command]
pub async fn friends_set_room_mute<R: Runtime>(
    app: AppHandle<R>,
    room: String,
    until: i64,
) -> FriendsResult<()> {
    friends(&app).set_room_mute(&app, &room, until).await
}

/// Edits one's own plain-text message within the 15-minute window.
#[tauri::command]
pub async fn friends_edit<R: Runtime>(
    app: AppHandle<R>,
    message: i64,
    body: String,
) -> FriendsResult<crate::friends::ChatMessage> {
    friends(&app).edit(&app, message, &body).await
}

/// Deletes one's own message (excluding ended call records).
#[tauri::command]
pub async fn friends_delete<R: Runtime>(app: AppHandle<R>, message: i64) -> FriendsResult<()> {
    friends(&app).delete(&app, message).await
}

/// The owner takes a friend off the code's list "Installed by": they keep the
/// pack and get no more word of its updates.
#[tauri::command]
pub async fn mods_share_member_remove<R: Runtime>(
    app: AppHandle<R>,
    code: String,
    account: String,
) -> LauncherResult<()> {
    mods(&app).client.remove_member(&app, &code, &account).await
}

/// What sharing an installation again would change for the friends who
/// have it (stage 3): none when it is not shared, its code leads
/// nowhere now, or nothing changed since the last share.
#[tauri::command]
pub async fn mods_share_changes<R: Runtime>(
    app: AppHandle<R>,
    instance_id: crate::storage::paths::InstanceId,
    listed: bool,
) -> LauncherResult<Option<crate::mods::changes::Changes>> {
    use crate::mods::{publish, share};
    let state = app.state::<AppState>();
    let (root, instance) = crate::mods::content::instance_of(&state, instance_id)?;
    let lock = crate::mods::content::load_lock(&root, instance_id);
    // Compared with what this update replaces: the pack shown to everyone, or
    // the version the installation's code leads friends to.
    let published = lock.published.clone().filter(|_| listed);
    let record = share::record(&root, instance_id).filter(|_| !listed);
    if published.is_none() && record.is_none() {
        return Ok(None);
    }
    let client = &mods(&app).client;
    let mut sorted = publish::sort(
        client,
        &root.game_dir(instance_id),
        crate::mods::pack::ExportChoice::default(),
    )
    .await?;
    sorted.take_own_along();
    let shown = match &published {
        Some(id) => client
            .own_packs(&app)
            .await?
            .into_iter()
            .find(|p| &p.id == id && p.status != "removed")
            .and_then(|p| p.version),
        None => None,
    };
    let version = match (shown, &record) {
        (Some(version), _) => version,
        (None, Some(record)) => {
            let target = publish::Target {
                game: instance.version_id.clone(),
                loader: instance.loader.clone(),
                graphics: crate::graphics::PackGraphics::of(&instance.graphics),
            };
            if sorted.digest(&target) == record.digest {
                return Ok(None);
            }
            let Some(lead) = client
                .lead(&record.code)
                .await?
                .filter(|l| l.project == record.project)
            else {
                return Ok(None);
            };
            lead.version
        }
        (None, None) => return Ok(None),
    };
    let info = client.pack(&version, false).await?;
    let before = pack_entries(&info);
    let loader = info.loader_choice()?;
    let changes = crate::mods::changes::between(
        client,
        &before,
        &sorted.linked_entries(),
        (info.game.as_deref(), Some(instance.version_id.as_str())),
        (
            loader_line(loader.as_ref()),
            loader_line(instance.loader.as_ref()),
        ),
    )
    .await?;
    Ok((!changes.none()).then_some(changes))
}

/// The account's codes: its installations to install on this computer.
#[tauri::command]
pub async fn mods_shares<R: Runtime>(
    app: AppHandle<R>,
) -> LauncherResult<Vec<crate::mods::share::Share>> {
    mods(&app).client.shares(&app).await
}

/// "Mine": what the player shared, matched with this computer's
/// installations and files, and what they could share next.
#[tauri::command]
pub async fn mods_mine<R: Runtime>(app: AppHandle<R>) -> LauncherResult<crate::mods::mine::Mine> {
    use crate::mods::mine;
    let state = app.state::<AppState>();
    let mods = mods(&app);
    let own = mods.client.own_packs(&app).await?;
    let codes = mods.client.shares(&app).await?;
    let root = state.require_data_root()?;
    let installations = mine::installations(&state.snapshot().instances);
    let installer = std::sync::Arc::clone(&mods);
    let locals = tauri::async_runtime::spawn_blocking(move || {
        installations
            .iter()
            .map(|(id, name)| mine::local(&installer.content, &root, *id, name))
            .collect::<Vec<_>>()
    })
    .await
    .map_err(|_| crate::error::LauncherError::internal("Couldn’t read the installations."))?;
    Ok(mine::join(own, codes, &locals))
}

/// Takes a code back: it leads nowhere from then on.
#[tauri::command]
pub async fn mods_unshare<R: Runtime>(app: AppHandle<R>, code: String) -> LauncherResult<()> {
    mods(&app).client.unshare(&app, &code).await
}

/// Hides the player's own pack from the catalog, or shows it again.
#[tauri::command]
pub async fn mods_pack_hidden<R: Runtime>(
    app: AppHandle<R>,
    project: String,
    hidden: bool,
) -> LauncherResult<String> {
    mods(&app).client.set_hidden(&app, &project, hidden).await
}

/// Reports a player's own pack to the catalog's owner.
#[tauri::command]
pub async fn mods_report<R: Runtime>(
    app: AppHandle<R>,
    project: String,
    reason: String,
    text: String,
) -> LauncherResult<()> {
    mods(&app)
        .client
        .report(&app, &project, &reason, &text)
        .await
}

/// Stops an install into an installation.
#[tauri::command]
pub fn mods_cancel<R: Runtime>(
    app: AppHandle<R>,
    instance_id: crate::storage::paths::InstanceId,
) -> bool {
    mods(&app).content.cancel(instance_id)
}

/// The mods, resource packs, shaders and data packs of an installation.
#[tauri::command]
pub async fn mods_content<R: Runtime>(
    app: AppHandle<R>,
    instance_id: crate::storage::paths::InstanceId,
) -> LauncherResult<crate::mods::content::ContentView> {
    blocking(app, move |state| {
        let (root, instance) = crate::mods::content::instance_of(state, instance_id)?;
        let mut view = crate::mods::content::list(&root, instance_id);
        // The launcher's own skins mod is on as the installation's switch is.
        for item in view.items.iter_mut().filter(|i| i.launcher_mod) {
            item.enabled = instance.launcher_skins;
        }
        Ok(view)
    })
    .await
}

/// Mods, packs and shaders in every installation whose title or file name
/// has the player's words, or that are a catalog project: where it
/// is installed, for the search.
#[tauri::command]
pub async fn mods_find_installed<R: Runtime>(
    app: AppHandle<R>,
    text: String,
    project: Option<String>,
) -> LauncherResult<Vec<crate::mods::content::InstalledMatch>> {
    let Some(query) = crate::mods::content::InstalledQuery::new(&text, project.as_deref())? else {
        return Ok(Vec::new());
    };
    blocking(app, move |state| {
        crate::mods::content::find_in_all(state, &query)
    })
    .await
}

/// Files of an installation the catalog holds back as harmful
/// (stage 6): their paths, to warn and offer to turn them off.
#[tauri::command]
pub async fn mods_harmful<R: Runtime>(
    app: AppHandle<R>,
    instance_id: crate::storage::paths::InstanceId,
) -> LauncherResult<Vec<String>> {
    let mods = mods(&app);
    let harmful = mods.harmful().await?;
    blocking(app, move |state| {
        let (root, _) = crate::mods::content::instance_of(state, instance_id)?;
        Ok(mods.content.harmful_files(&root, instance_id, &harmful))
    })
    .await
}

/// The player's own files the catalog recognizes by their hash, and where
/// the launcher's own came from when its lock does not say.
#[tauri::command]
pub async fn mods_identify<R: Runtime>(
    app: AppHandle<R>,
    instance_id: crate::storage::paths::InstanceId,
) -> LauncherResult<Vec<crate::mods::content::Identified>> {
    crate::mods::online(&app.state::<AppState>())?;
    let mods = mods(&app);
    let files = {
        let mods = Arc::clone(&mods);
        blocking(app, move |state| {
            let (root, _) = crate::mods::content::instance_of(state, instance_id)?;
            // And where older installs of the launcher's came from.
            let mut files = mods.content.unknown_files(&root, instance_id);
            files.extend(crate::mods::content::unsourced_files(&root, instance_id));
            Ok(files)
        })
        .await?
    };
    crate::mods::content::identify(&mods.client, &files).await
}

/// Newer versions of what is in an installation.
#[tauri::command]
pub async fn mods_updates<R: Runtime>(
    app: AppHandle<R>,
    instance_id: crate::storage::paths::InstanceId,
) -> LauncherResult<Vec<crate::mods::content::UpdateOffer>> {
    use crate::mods::content;
    let state = app.state::<AppState>();
    crate::mods::online(&state)?;
    let (root, instance) = content::instance_of(&state, instance_id)?;
    let mods = mods(&app);
    let files = {
        let (mods, root) = (Arc::clone(&mods), root.clone());
        tauri::async_runtime::spawn_blocking(move || mods.content.unknown_files(&root, instance_id))
            .await
            .map_err(|_| {
                crate::error::LauncherError::internal("A file operation stopped unexpectedly.")
            })?
    };
    let identified = content::identify(&mods.client, &files).await?;
    let mut lock = content::load_lock(&root, instance_id);
    content::follow_joins(&mods.client, &mut lock).await;
    content::updates(
        &mods.client,
        &content::Target::of(&instance),
        &lock,
        &identified,
        &root.game_dir(instance_id),
    )
    .await
}

/// The feed's cards for the player's installations with newer mods or
/// modpacks, as last found; a round of checks starts in the
/// background and its cards come as `feed://mod-updates`.
#[tauri::command]
pub async fn feed_mod_updates<R: Runtime>(
    app: AppHandle<R>,
) -> LauncherResult<Vec<crate::mods::feed_updates::UpdatesCard>> {
    let cards = blocking(app.clone(), |state| {
        Ok(crate::mods::feed_updates::cards(state))
    })
    .await?;
    crate::mods::feed_updates::refresh(&app);
    // What the favourites wait for is asked with the same refresh.
    crate::mods::fav_waits::refresh(&app);
    Ok(cards)
}

/// How the week before this one went, early in a new week: counted
/// on this computer from its play history; none when that card is off or
/// under half an hour was played. Some languages' weeks start on Saturday.
#[tauri::command]
pub async fn feed_week<R: Runtime>(
    app: AppHandle<R>,
) -> LauncherResult<Option<crate::play_history::WeekSummary>> {
    blocking(app, |state| {
        let settings = state.settings();
        if !settings.feed.enabled || !settings.feed.week {
            return Ok(None);
        }
        let Some(root) = state.data_root() else {
            return Ok(None);
        };
        let first = if settings.language.as_str().starts_with("ar") {
            chrono::Weekday::Sat
        } else {
            chrono::Weekday::Mon
        };
        let now = chrono::Local::now();
        let day_of = |t: i64| {
            chrono::DateTime::from_timestamp(t, 0)
                .map(|d| d.with_timezone(&chrono::Local).date_naive())
        };
        let today = now.date_naive();
        let entries = crate::play_history::read(&root, now.timestamp());
        // Screenshots of that week, of the installations there now.
        let first_day = crate::play_history::week_start(today, first) - chrono::Days::new(7);
        let last_day = first_day + chrono::Days::new(6);
        let screenshots = state
            .instance_ids()
            .into_iter()
            .flat_map(|id| crate::gallery::screenshots(&root, id))
            .filter(|shot| {
                let day = shot.taken_at.with_timezone(&chrono::Local).date_naive();
                day >= first_day && day <= last_day
            })
            .count();
        Ok(crate::play_history::last_week(
            &entries,
            today,
            first,
            day_of,
            u32::try_from(screenshots).unwrap_or(u32::MAX),
        ))
    })
    .await
}

/// Parental control's answer after a change: the run state goes out again, so every
/// window sees the new rules and today's time.
fn parental_changed<T>(state: &AppState, value: T) -> T {
    state.announce_runs();
    value
}

fn game_open(state: &AppState) -> Option<i64> {
    crate::state::game_start(state.current_run().as_ref())
}

#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct ParentalPinPayload {
    pin: String,
}

#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct ParentalSetPinPayload {
    proof: String,
    pin: String,
}

#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct ParentalRulesPayload {
    rules: crate::parental::Rules,
}

#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct ParentalMoreTimePayload {
    pin: String,
    minutes: u32,
}

/// The recovery code, shown once after a PIN is set.
#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ParentalRecovery {
    code: String,
}

/// The longest PIN or recovery code taken in (with dashes and spaces).
const MAX_PROOF: usize = 64;

fn proof(text: String) -> LauncherResult<crate::secrets::SecretString> {
    if text.len() > MAX_PROOF {
        return Err(LauncherError::invalid_input("A PIN must be 4 to 6 digits."));
    }
    Ok(crate::secrets::SecretString::new(text))
}

/// Sets the parent's PIN: the first freely, a new one with the PIN or the
/// recovery code. Answers the new recovery code.
#[tauri::command]
pub async fn parental_set_pin<R: Runtime>(
    app: AppHandle<R>,
    request: MutationRequest<ParentalSetPinPayload>,
) -> LauncherResult<ParentalRecovery> {
    crate::state::ledger::validate_request_id(&request.request_id)?;
    let ParentalSetPinPayload { proof: given, pin } = request.payload;
    let (given, pin) = (proof(given)?, proof(pin)?);
    blocking(app, move |state| {
        use crate::stats::{ParentalStep, parental};
        let was_on = crate::parental::shared().view(None).on;
        let code = crate::parental::shared().set_pin(&given, &pin)?;
        if !was_on {
            parental(state, ParentalStep::On);
        } else if crate::parental::pin::normal_code(given.expose()).is_some() {
            parental(state, ParentalStep::Recovered);
        }
        Ok(parental_changed(
            state,
            ParentalRecovery {
                code: code.expose().to_owned(),
            },
        ))
    })
    .await
}

/// Opens the rules for ten minutes with the parent's PIN.
#[tauri::command]
pub async fn parental_unlock<R: Runtime>(
    app: AppHandle<R>,
    request: MutationRequest<ParentalPinPayload>,
) -> LauncherResult<crate::parental::Answer> {
    crate::state::ledger::validate_request_id(&request.request_id)?;
    let pin = proof(request.payload.pin)?;
    blocking(app, move |state| {
        let answer = crate::parental::shared().unlock(&pin, game_open(state));
        Ok(parental_changed(state, answer))
    })
    .await
}

/// Closes the rules again.
#[tauri::command]
pub async fn parental_lock<R: Runtime>(
    app: AppHandle<R>,
    request: MutationRequest<serde_json::Map<String, serde_json::Value>>,
) -> LauncherResult<crate::parental::ParentalView> {
    crate::state::ledger::validate_request_id(&request.request_id)?;
    blocking(app, move |state| {
        let view = crate::parental::shared().relock(game_open(state));
        Ok(parental_changed(state, view))
    })
    .await
}

/// Changes the rules while they are open.
#[tauri::command]
pub async fn parental_set_rules<R: Runtime>(
    app: AppHandle<R>,
    request: MutationRequest<ParentalRulesPayload>,
) -> LauncherResult<crate::parental::ParentalView> {
    crate::state::ledger::validate_request_id(&request.request_id)?;
    let rules = request.payload.rules;
    blocking(app, move |state| {
        use crate::stats::{ParentalStep, parental};
        let old = crate::parental::shared().view(None).rules;
        let view = crate::parental::shared().set_rules(rules, game_open(state))?;
        let new = &view.rules;
        let limited =
            |r: &crate::parental::Rules| r.weekday_minutes.is_some() || r.weekend_minutes.is_some();
        if limited(new) && !limited(&old) {
            parental(state, ParentalStep::Limit);
        }
        if new.bedtime.is_some() && old.bedtime.is_none() {
            parental(state, ParentalStep::Bedtime);
        }
        if old.safe_chat && !new.safe_chat {
            parental(state, ParentalStep::ChatOff);
        }
        Ok(parental_changed(state, view))
    })
    .await
}

/// Gives 15, 30 or 60 more minutes today with the parent's PIN.
#[tauri::command]
pub async fn parental_more_time<R: Runtime>(
    app: AppHandle<R>,
    request: MutationRequest<ParentalMoreTimePayload>,
) -> LauncherResult<crate::parental::Answer> {
    crate::state::ledger::validate_request_id(&request.request_id)?;
    let ParentalMoreTimePayload { pin, minutes } = request.payload;
    let pin = proof(pin)?;
    blocking(app, move |state| {
        let answer = crate::parental::shared().more_time(&pin, minutes, game_open(state))?;
        if answer.ok {
            crate::stats::parental(state, crate::stats::ParentalStep::MoreTime);
        }
        Ok(parental_changed(state, answer))
    })
    .await
}

/// Turns parental control off with the parent's PIN.
#[tauri::command]
pub async fn parental_off<R: Runtime>(
    app: AppHandle<R>,
    request: MutationRequest<ParentalPinPayload>,
) -> LauncherResult<crate::parental::Answer> {
    crate::state::ledger::validate_request_id(&request.request_id)?;
    let pin = proof(request.payload.pin)?;
    blocking(app, move |state| {
        let answer = crate::parental::shared().turn_off(&pin, game_open(state));
        if answer.ok {
            crate::stats::parental(state, crate::stats::ParentalStep::Off);
        }
        Ok(parental_changed(state, answer))
    })
    .await
}

/// One installation's time in game: today, the last 7 days and all time,
/// counted on this device from its play history and the game open now.
#[tauri::command]
pub async fn instance_playtime<R: Runtime>(
    app: AppHandle<R>,
    instance_id: crate::storage::paths::InstanceId,
) -> LauncherResult<crate::play_history::PlaytimeView> {
    blocking(app, move |state| {
        let instance = state.require_instance(instance_id)?;
        let now = chrono::Local::now();
        let entries = state
            .data_root()
            .map(|root| crate::play_history::read(&root, now.timestamp()))
            .unwrap_or_default();
        let running = state
            .current_run()
            .filter(|run| run.instance_id == Some(instance_id) && run.ended_at.is_none())
            .map(|run| run.started_at.timestamp());
        Ok(crate::play_history::playtime(
            &entries,
            instance_id,
            now.date_naive(),
            now.timestamp(),
            running,
            instance.played_seconds,
            crate::parental::local_day,
        ))
    })
    .await
}

/// The worlds the feed reminds about: played lately, without a recent backup
/// None when that card is off or worlds are backed up after each game.
#[tauri::command]
pub async fn feed_world_backups<R: Runtime>(
    app: AppHandle<R>,
) -> LauncherResult<Vec<crate::backup::reminders::WorldReminder>> {
    blocking(app, crate::backup::reminders::reminders).await
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct FeedHideUpdatesPayload {
    pub instance_id: crate::storage::paths::InstanceId,
    pub scope: crate::mods::feed_updates::HideScope,
}

/// Hides an installation's update card: the versions it offers now, or for
/// good.
#[tauri::command]
pub async fn feed_hide_mod_updates<R: Runtime>(
    app: AppHandle<R>,
    request: MutationRequest<FeedHideUpdatesPayload>,
) -> LauncherResult<()> {
    crate::state::ledger::validate_request_id(&request.request_id)?;
    let payload = request.payload;
    blocking(app, move |state| {
        crate::mods::feed_updates::hide(state, payload.instance_id, payload.scope)
    })
    .await
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct ModsKeepPayload {
    pub instance_id: crate::storage::paths::InstanceId,
    /// The files an update is about to replace, relative to the game folder.
    pub paths: Vec<String>,
    /// The player chose to go on without copying the worlds.
    #[serde(default)]
    pub without_copy: bool,
}

/// Keeps the files a change is about to replace or remove, after copying
/// the installation's worlds unless the player chose not to.
fn keep_before_change(
    state: &AppState,
    id: crate::storage::paths::InstanceId,
    paths: &[String],
    without_copy: bool,
) -> LauncherResult<()> {
    if paths.len() > crate::mods::content::rollback::MAX_FILES
        || paths.iter().any(|p| p.len() > 1024)
    {
        return Err(crate::error::LauncherError::invalid_input(
            "Too many files to update at once.",
        ));
    }
    state.activity().ensure_instance_idle(id)?;
    let (root, instance) = crate::mods::content::instance_of(state, id)?;
    crate::mods::content::rollback::save(&root, &instance, paths, !without_copy)
}

/// Keeps the files "Update all" is about to replace and copies the worlds,
/// until the change is a week old or the next one.
#[tauri::command]
pub async fn mods_keep_old<R: Runtime>(
    app: AppHandle<R>,
    request: MutationRequest<ModsKeepPayload>,
) -> LauncherResult<()> {
    crate::state::ledger::validate_request_id(&request.request_id)?;
    let payload = request.payload;
    let mods = mods(&app);
    let _claim = mods.content.claim(payload.instance_id)?;
    blocking(app, move |state| {
        keep_before_change(
            state,
            payload.instance_id,
            &payload.paths,
            payload.without_copy,
        )
    })
    .await
}

/// Since when the files before a change are kept (seconds), while the game
/// has not run well since: the feed's card offers to put them back.
#[tauri::command]
pub async fn mods_kept_at<R: Runtime>(
    app: AppHandle<R>,
    instance_id: crate::storage::paths::InstanceId,
) -> LauncherResult<Option<i64>> {
    blocking(app, move |state| {
        let (root, _) = crate::mods::content::instance_of(state, instance_id)?;
        Ok(crate::mods::content::rollback::kept(&root, instance_id))
    })
    .await
}

/// The point "Put back as it was" goes back to, while it is offered:
/// the installation's page and the crash window show it.
#[tauri::command]
pub async fn mods_restore_point<R: Runtime>(
    app: AppHandle<R>,
    instance_id: crate::storage::paths::InstanceId,
) -> LauncherResult<Option<crate::mods::content::rollback::Point>> {
    blocking(app, move |state| {
        let (root, _) = crate::mods::content::instance_of(state, instance_id)?;
        Ok(crate::mods::content::rollback::point(&root, instance_id))
    })
    .await
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct ModsInstancePayload {
    pub instance_id: crate::storage::paths::InstanceId,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct ModsUndoPayload {
    pub instance_id: crate::storage::paths::InstanceId,
    /// The worlds go back too; without, only the mods.
    #[serde(default)]
    pub worlds: bool,
}

/// "Put back as it was": the mods as before the change and, when
/// asked, the worlds from their copies.
#[tauri::command]
pub async fn mods_restore_old<R: Runtime>(
    app: AppHandle<R>,
    request: MutationRequest<ModsUndoPayload>,
) -> LauncherResult<crate::backup::Undone> {
    crate::state::ledger::validate_request_id(&request.request_id)?;
    let ModsUndoPayload {
        instance_id: id,
        worlds,
    } = request.payload;
    let mods = mods(&app);
    let _claim = mods.content.claim(id)?;
    blocking(app, move |state| {
        state.activity().ensure_instance_idle(id)?;
        crate::backup::undo_change(state, id, worlds)
    })
    .await
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct ModsFilePayload {
    pub instance_id: crate::storage::paths::InstanceId,
    /// Relative to the game folder.
    pub path: String,
    #[serde(default)]
    pub enabled: bool,
    /// A removal goes on without copying the worlds.
    #[serde(default)]
    pub without_copy: bool,
}

/// Turns a file of an installation on or off.
#[tauri::command]
pub async fn mods_set_enabled<R: Runtime>(
    app: AppHandle<R>,
    request: MutationRequest<ModsFilePayload>,
) -> LauncherResult<()> {
    crate::state::ledger::validate_request_id(&request.request_id)?;
    let payload = request.payload;
    let mods = mods(&app);
    let _claim = mods.content.claim(payload.instance_id)?;
    blocking(app, move |state| {
        state.activity().ensure_instance_idle(payload.instance_id)?;
        // The launcher's own skins mod is the installation's switch.
        if crate::mods::content::is_launcher_mod(&payload.path) {
            return state.set_launcher_skins(payload.instance_id, payload.enabled);
        }
        let (root, _) = crate::mods::content::instance_of(state, payload.instance_id)?;
        crate::mods::content::set_enabled(
            &root,
            payload.instance_id,
            &payload.path,
            payload.enabled,
        )
    })
    .await
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct ModsManyEnabledPayload {
    pub instance_id: crate::storage::paths::InstanceId,
    pub paths: Vec<String>,
    pub enabled: bool,
}

/// Turns multiple files of an installation on or off in one validated batch.
#[tauri::command]
pub async fn mods_set_enabled_many<R: Runtime>(
    app: AppHandle<R>,
    request: MutationRequest<ModsManyEnabledPayload>,
) -> LauncherResult<usize> {
    crate::state::ledger::validate_request_id(&request.request_id)?;
    let payload = request.payload;
    if payload.paths.len() > crate::mods::content::MAX_LISTED {
        return Err(LauncherError::invalid_input("Too many files selected."));
    }
    if payload
        .paths
        .iter()
        .any(|p| crate::mods::content::is_launcher_mod(p))
    {
        return Err(LauncherError::invalid_input(
            "Fenek Skins goes on and off with the installation’s Launcher skins setting.",
        ));
    }
    let mods = mods(&app);
    let _claim = mods.content.claim(payload.instance_id)?;
    blocking(app, move |state| {
        state.activity().ensure_instance_idle(payload.instance_id)?;
        let (root, _) = crate::mods::content::instance_of(state, payload.instance_id)?;
        crate::mods::content::set_enabled_many(
            &root,
            payload.instance_id,
            &payload.paths,
            payload.enabled,
        )
    })
    .await
}

// ----- "Find the culprit" -----

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct BisectStartPayload {
    pub instance_id: crate::storage::paths::InstanceId,
    /// The run that crashed: the installation's last.
    pub run_id: String,
    /// "Find the culprit in this world": the world folder each run plays a copy of.
    #[serde(default)]
    pub world: Option<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct BisectAnswerPayload {
    pub instance_id: crate::storage::paths::InstanceId,
    /// "Yes, close it" or "No" to "Did the game open?".
    pub opened: bool,
}

fn bisect_launcher(
    launcher: &Launcher,
) -> LauncherResult<Arc<crate::launch::service::LaunchService>> {
    launcher.get()?;
    launcher
        .0
        .clone()
        .ok_or_else(|| LauncherError::internal("The launcher isn’t ready yet."))
}

/// Where the crash search of an installation is.
#[tauri::command]
pub fn bisect_status<R: Runtime>(
    app: AppHandle<R>,
    instance_id: crate::storage::paths::InstanceId,
) -> LauncherResult<crate::bisect::Status> {
    crate::bisect::game::status(&app, instance_id)
}

/// What a search for the crash of `run_id` would take, or `None` when none can start.
#[tauri::command]
pub async fn bisect_offer<R: Runtime>(
    app: AppHandle<R>,
    instance_id: crate::storage::paths::InstanceId,
    run_id: String,
    world: Option<String>,
) -> LauncherResult<Option<crate::bisect::game::Offer>> {
    crate::bisect::game::offer(&app, instance_id, &run_id, world.as_deref()).await
}

/// Starts "Find the culprit" for the installation's last crash.
#[tauri::command]
pub async fn bisect_start<R: Runtime>(
    app: AppHandle<R>,
    launcher: State<'_, Launcher>,
    request: MutationRequest<BisectStartPayload>,
) -> LauncherResult<crate::bisect::Status> {
    crate::state::ledger::validate_request_id(&request.request_id)?;
    game_runs_here()?;
    let run_id = request.payload.run_id;
    if uuid::Uuid::parse_str(&run_id).is_err() {
        return Err(LauncherError::invalid_input("This isn’t a game session."));
    }
    let launcher = bisect_launcher(&launcher)?;
    bisect_refuses_harmful(&app, request.payload.instance_id).await?;
    crate::bisect::game::start(
        &app,
        launcher,
        request.payload.instance_id,
        &run_id,
        request.payload.world.as_deref(),
    )
    .await
}

/// Goes on with a search a closed launcher left.
#[tauri::command]
pub async fn bisect_resume<R: Runtime>(
    app: AppHandle<R>,
    launcher: State<'_, Launcher>,
    request: MutationRequest<ModsInstancePayload>,
) -> LauncherResult<crate::bisect::Status> {
    crate::state::ledger::validate_request_id(&request.request_id)?;
    game_runs_here()?;
    let launcher = bisect_launcher(&launcher)?;
    bisect_refuses_harmful(&app, request.payload.instance_id).await?;
    crate::bisect::game::resume(&app, launcher, request.payload.instance_id)
}

/// A search starts the game again and again: a file the catalog blocks stops it
/// as it stops Play.
async fn bisect_refuses_harmful<R: Runtime>(
    app: &AppHandle<R>,
    id: crate::storage::paths::InstanceId,
) -> LauncherResult<()> {
    let Some(mods) = app.try_state::<Arc<crate::mods::Mods>>() else {
        return Ok(());
    };
    harmful_before_launch(&app.state::<AppState>(), &mods, id).await
}

/// Puts back the files of a search a closed launcher left, without going on.
#[tauri::command]
pub async fn bisect_put_back<R: Runtime>(
    app: AppHandle<R>,
    request: MutationRequest<ModsInstancePayload>,
) -> LauncherResult<crate::bisect::Status> {
    crate::state::ledger::validate_request_id(&request.request_id)?;
    crate::bisect::game::put_back(&app, request.payload.instance_id).await
}

/// "Stop and put back": the game closes and every file comes back.
#[tauri::command]
pub fn bisect_stop<R: Runtime>(
    app: AppHandle<R>,
    request: MutationRequest<ModsInstancePayload>,
) -> LauncherResult<bool> {
    crate::state::ledger::validate_request_id(&request.request_id)?;
    Ok(crate::bisect::game::stop(&app, request.payload.instance_id))
}

/// The answer to "Did the game open?"; false when nothing was asked.
#[tauri::command]
pub fn bisect_answer<R: Runtime>(
    app: AppHandle<R>,
    request: MutationRequest<BisectAnswerPayload>,
) -> LauncherResult<bool> {
    crate::state::ledger::validate_request_id(&request.request_id)?;
    Ok(crate::bisect::game::answer(
        &app,
        request.payload.instance_id,
        request.payload.opened,
    ))
}

/// Forgets a finished search's result, or a damaged record of one.
#[tauri::command]
pub fn bisect_dismiss<R: Runtime>(
    app: AppHandle<R>,
    request: MutationRequest<ModsInstancePayload>,
) -> LauncherResult<crate::bisect::Status> {
    crate::state::ledger::validate_request_id(&request.request_id)?;
    crate::bisect::game::dismiss(&app, request.payload.instance_id)
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct ModsPinPayload {
    pub instance_id: crate::storage::paths::InstanceId,
    pub path: String,
    pub pinned: bool,
}

/// Pins a file of an installation so that updates leave it as it is, or
/// unpins it.
#[tauri::command]
pub async fn mods_pin<R: Runtime>(
    app: AppHandle<R>,
    request: MutationRequest<ModsPinPayload>,
) -> LauncherResult<bool> {
    crate::state::ledger::validate_request_id(&request.request_id)?;
    let payload = request.payload;
    let mods = mods(&app);
    let _claim = mods.content.claim(payload.instance_id)?;
    blocking(app, move |state| {
        let (root, _) = crate::mods::content::instance_of(state, payload.instance_id)?;
        crate::mods::content::pin(&root, payload.instance_id, &payload.path, payload.pinned)
    })
    .await
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct ModsManyPinPayload {
    pub instance_id: crate::storage::paths::InstanceId,
    pub paths: Vec<String>,
    pub pinned: bool,
}

/// Pins or unpins multiple files of an installation in a single lock pass.
#[tauri::command]
pub async fn mods_pin_many<R: Runtime>(
    app: AppHandle<R>,
    request: MutationRequest<ModsManyPinPayload>,
) -> LauncherResult<usize> {
    crate::state::ledger::validate_request_id(&request.request_id)?;
    let payload = request.payload;
    if payload.paths.len() > crate::mods::content::MAX_LISTED {
        return Err(LauncherError::invalid_input("Too many files selected."));
    }
    let mods = mods(&app);
    let _claim = mods.content.claim(payload.instance_id)?;
    blocking(app, move |state| {
        let (root, _) = crate::mods::content::instance_of(state, payload.instance_id)?;
        crate::mods::content::pin_many(&root, payload.instance_id, &payload.paths, payload.pinned)
    })
    .await
}

/// Which mods need a mod about to be turned off or removed, and what only it
/// needed; without the catalog, what the launcher noted when it installed
/// them.
#[tauri::command]
pub async fn mods_needed_by<R: Runtime>(
    app: AppHandle<R>,
    instance_id: crate::storage::paths::InstanceId,
    path: String,
) -> LauncherResult<crate::mods::content::NeededBy> {
    mods_needed_by_many(app, instance_id, vec![path]).await
}

/// Which remaining enabled mods need any of `paths` about to be turned off or removed,
/// which launcher-installed libraries outside `paths` go unused, and which worlds hold
/// blocks from them.
#[tauri::command]
pub async fn mods_needed_by_many<R: Runtime>(
    app: AppHandle<R>,
    instance_id: crate::storage::paths::InstanceId,
    paths: Vec<String>,
) -> LauncherResult<crate::mods::content::NeededBy> {
    use crate::mods::content;
    if paths.len() > content::MAX_LISTED {
        return Err(LauncherError::invalid_input("Too many files selected."));
    }
    let state = app.state::<AppState>();
    let (root, _) = content::instance_of(&state, instance_id)?;
    let game = root.game_dir(instance_id);
    for path in &paths {
        content::content_path(&game, path)?;
    }
    if paths.is_empty() {
        return Ok(content::NeededBy::default());
    }
    let online = crate::mods::online(&state).is_ok();
    let mods = mods(&app);
    let identified = if online {
        let files = {
            let (mods, root) = (Arc::clone(&mods), root.clone());
            tauri::async_runtime::spawn_blocking(move || {
                mods.content.unknown_files(&root, instance_id)
            })
            .await
            .map_err(|_| {
                crate::error::LauncherError::internal("A file operation stopped unexpectedly.")
            })?
        };
        content::identify(&mods.client, &files)
            .await
            .unwrap_or_default()
    } else {
        Vec::new()
    };
    let mut needed = mods
        .content
        .needed_by_many(
            online.then_some(&mods.client),
            &root,
            instance_id,
            &identified,
            &paths,
        )
        .await;
    let mod_paths: Vec<String> = paths
        .into_iter()
        .filter(|p| p.starts_with("mods/"))
        .collect();
    if !mod_paths.is_empty() {
        let found = tauri::async_runtime::spawn_blocking(move || {
            use crate::worlds::blocks;
            let mut ids = std::collections::BTreeSet::new();
            for path in &mod_paths {
                ids.extend(blocks::jar_ids(&game, std::path::Path::new(path)));
            }
            if ids.is_empty() {
                return blocks::Found {
                    worlds: Vec::new(),
                    complete: true,
                };
            }
            let deadline = std::time::Instant::now() + blocks::BUDGET;
            blocks::worlds_holding(&game.join("saves"), &ids, deadline)
        })
        .await
        .unwrap_or_default();
        needed.worlds = found.worlds;
        needed.worlds_unchecked = !found.complete;
    }
    Ok(needed)
}

/// What a mod in an installation's `mods/` needs and which mods need it, with
/// how each stands: read from the jars, offline, changing nothing.
#[tauri::command]
pub async fn mods_links<R: Runtime>(
    app: AppHandle<R>,
    instance_id: crate::storage::paths::InstanceId,
    path: String,
) -> LauncherResult<crate::mods::links::Links> {
    use crate::mods::content;
    let (root, instance) = content::instance_of(&app.state::<AppState>(), instance_id)?;
    content::content_path(&root.game_dir(instance_id), &path)?;
    if !path.starts_with("mods/") {
        return Err(crate::error::LauncherError::invalid_input(
            "Only mods have links.",
        ));
    }
    let target = content::Target::of(&instance);
    tauri::async_runtime::spawn_blocking(move || {
        let lock = content::load_lock(&root, instance_id);
        crate::mods::links::in_folder(&root, instance_id, &target, &lock, &path)
    })
    .await
    .map_err(|_| crate::error::LauncherError::internal("A file operation stopped unexpectedly."))
}

/// Deletes a file from an installation's content folders.
#[tauri::command]
pub async fn mods_remove<R: Runtime>(
    app: AppHandle<R>,
    request: MutationRequest<ModsFilePayload>,
) -> LauncherResult<()> {
    crate::state::ledger::validate_request_id(&request.request_id)?;
    let payload = request.payload;
    if crate::mods::content::is_launcher_mod(&payload.path) {
        return Err(LauncherError::invalid_input(
            "Fenek Skins goes on and off with the installation’s Launcher skins setting.",
        ));
    }
    let mods = mods(&app);
    let _claim = mods.content.claim(payload.instance_id)?;
    blocking(app, move |state| {
        state.activity().ensure_instance_idle(payload.instance_id)?;
        // Kept with the worlds first: "Put back as it was" brings it back.
        keep_before_change(
            state,
            payload.instance_id,
            std::slice::from_ref(&payload.path),
            payload.without_copy,
        )?;
        let (root, _) = crate::mods::content::instance_of(state, payload.instance_id)?;
        crate::mods::content::remove(&root, payload.instance_id, &payload.path)
    })
    .await
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct ModsManyRemovePayload {
    pub instance_id: crate::storage::paths::InstanceId,
    pub paths: Vec<String>,
    /// A removal goes on without copying the worlds.
    #[serde(default)]
    pub without_copy: bool,
}

/// Deletes multiple files from an installation's content folders with a single
/// pre-change world snapshot and a single lock update.
#[tauri::command]
pub async fn mods_remove_many<R: Runtime>(
    app: AppHandle<R>,
    request: MutationRequest<ModsManyRemovePayload>,
) -> LauncherResult<usize> {
    crate::state::ledger::validate_request_id(&request.request_id)?;
    let payload = request.payload;
    if payload.paths.len() > crate::mods::content::MAX_LISTED {
        return Err(LauncherError::invalid_input("Too many files selected."));
    }
    if payload
        .paths
        .iter()
        .any(|p| crate::mods::content::is_launcher_mod(p))
    {
        return Err(LauncherError::invalid_input(
            "Fenek Skins goes on and off with the installation’s Launcher skins setting.",
        ));
    }
    let mods = mods(&app);
    let _claim = mods.content.claim(payload.instance_id)?;
    blocking(app, move |state| {
        state.activity().ensure_instance_idle(payload.instance_id)?;
        if payload.paths.is_empty() {
            return Ok(0);
        }
        // Kept with the worlds once for the whole batch: "Put back as it was" brings them all back.
        keep_before_change(
            state,
            payload.instance_id,
            &payload.paths,
            payload.without_copy,
        )?;
        let (root, _) = crate::mods::content::instance_of(state, payload.instance_id)?;
        crate::mods::content::remove_many(&root, payload.instance_id, &payload.paths)
    })
    .await
}

/// Opens a link from a project's page in the system browser: `https:` only;
/// the interface asks the player first.
#[tauri::command(async)]
pub fn mods_open_link<R: Runtime>(app: AppHandle<R>, url: String) -> LauncherResult<()> {
    use tauri_plugin_opener::OpenerExt;
    let url = crate::mods::markdown::link(&url)
        .ok_or_else(|| crate::error::LauncherError::invalid_input("This link can’t be opened."))?;
    app.opener()
        .open_url(url.as_str(), None::<&str>)
        .map_err(|_| crate::error::LauncherError::internal("Couldn’t open your browser."))
}

// ---- The start page feed ----------------------------------------------

use crate::feed::model::{FeedPage, OwnChannel, OwnStreamer, Stream, Video};
use crate::feed::{FeedProblem, FeedResult, FeedService, FeedView, Languages, NoteView};

fn feed_service<R: Runtime>(app: &AppHandle<R>) -> Arc<FeedService> {
    Arc::clone(&app.state::<Arc<FeedService>>())
}

/// The languages of the feed's parts, or `Disabled` when the feed is off.
fn feed_languages<R: Runtime>(
    app: &AppHandle<R>,
) -> FeedResult<(Languages, crate::storage::models::FeedSettings)> {
    let settings = app.state::<AppState>().settings();
    if !settings.feed.enabled {
        return Err(FeedProblem::Disabled);
    }
    Ok((
        Languages::of(settings.language.as_str(), &settings.feed),
        settings.feed,
    ))
}

fn feed_root<R: Runtime>(app: &AppHandle<R>) -> FeedResult<crate::storage::paths::DataRoot> {
    app.state::<AppState>()
        .data_root()
        .ok_or(FeedProblem::Unavailable)
}

/// The feed in the languages the settings ask for; `refresh` asks the
/// service again even when it answered a moment ago, and `early` takes the
/// copy on disk at once when there is one (the interface asks again).
#[tauri::command]
pub async fn feed_get<R: Runtime>(
    app: AppHandle<R>,
    refresh: bool,
    early: Option<bool>,
) -> FeedResult<FeedView> {
    let (languages, _) = feed_languages(&app)?;
    let root = app.state::<AppState>().data_root();
    feed_service(&app)
        .view(root.as_ref(), languages, refresh, early.unwrap_or(false))
        .await
}

/// The services a player needs that are down now: none when the feed
/// or its outages are off; `refresh` asks the service again.
#[tauri::command]
pub async fn feed_outages<R: Runtime>(
    app: AppHandle<R>,
    refresh: bool,
) -> FeedResult<Vec<crate::feed::model::Outage>> {
    let (_, settings) = feed_languages(&app)?;
    if !settings.alerts {
        return Ok(Vec::new());
    }
    feed_service(&app).outages(refresh).await
}

/// The feed's events the player asked to be reminded of, by id.
#[tauri::command]
pub fn feed_reminders<R: Runtime>(app: AppHandle<R>) -> Vec<String> {
    feed_root(&app)
        .map(|root| {
            crate::feed::reminders::list(&root)
                .into_iter()
                .map(|r| r.id)
                .collect()
        })
        .unwrap_or_default()
}

/// Remind me: a notification 10 minutes before the feed's event `id`
/// starts, or none (`on` false). Only an event the feed has, by its own title
/// and time; the ids reminded of after.
#[tauri::command]
pub fn feed_remind<R: Runtime>(app: AppHandle<R>, id: String, on: bool) -> FeedResult<Vec<String>> {
    let (languages, _) = feed_languages(&app)?;
    let root = feed_root(&app)?;
    let event = feed_service(&app)
        .event(&root, languages.interface, &id)
        .ok_or(FeedProblem::BadInput)?;
    crate::feed::reminders::set(&root, &event, on)
}

/// A view or a press in a server ad's tile, for the anonymous statistics
/// with where the ad was (a surface and its place in the list).
/// Only ads the feed was given count; nothing is said back.
#[tauri::command(async)]
pub fn feed_server_ad_event(
    state: State<'_, AppState>,
    ads: State<'_, Arc<crate::feed::ads::ServerAds>>,
    stats: State<'_, Arc<crate::stats::Stats>>,
    ad: String,
    event: crate::stats::AdEvent,
    spot: Option<crate::stats::AdSpot>,
) -> LauncherResult<()> {
    if !crate::stats::ad_id(&ad) {
        return Err(crate::error::LauncherError::invalid_input(
            "This is not an ad from the feed.",
        ));
    }
    if ads.known(&ad) {
        stats.ad_event_at(&state, &ad, event, spot);
    }
    Ok(())
}

/// The server ads of `place` showing now, in the interface's
/// language; `refresh` asks the service again.
#[tauri::command]
pub async fn feed_server_ads<R: Runtime>(
    app: AppHandle<R>,
    place: String,
    refresh: bool,
) -> FeedResult<crate::feed::ads::ServerAdsView> {
    let (languages, _) = feed_languages(&app)?;
    let root = app.state::<AppState>().data_root();
    let ads = Arc::clone(&app.state::<Arc<crate::feed::ads::ServerAds>>());
    ads.get(root.as_ref(), &place, languages.interface, refresh)
        .await
}

/// A page of the catalog of servers players add, with up to two
/// fitting server ads over the first one while the feed is on;
/// `refresh` asks the services again.
#[tauri::command]
pub async fn monitor_page<R: Runtime>(
    app: AppHandle<R>,
    query: crate::monitor::MonitorQuery,
    refresh: bool,
) -> FeedResult<crate::monitor::MonitorPage> {
    let root = app.state::<AppState>().data_root();
    let monitor = Arc::clone(&app.state::<Arc<crate::monitor::Monitor>>());
    let page = monitor.page(root.as_ref(), &query, refresh).await?;
    count_catalog_use(&app.state::<AppState>(), &query);
    if page.page != 1 {
        return Ok(page);
    }
    let Ok((languages, _)) = feed_languages(&app) else {
        return Ok(page);
    };
    let ads = Arc::clone(&app.state::<Arc<crate::feed::ads::ServerAds>>());
    // The catalog opens without its ads when their service does not answer.
    match ads
        .get(root.as_ref(), "servers", languages.interface, refresh)
        .await
    {
        Ok(view) => Ok(crate::monitor::with_ads(page, &view.ads, &query)),
        Err(_) => Ok(page),
    }
}

/// What the player used of the catalog (stage 4): flags of the day
/// for a list, a search, a filter or an order, and the category; never what
/// was searched.
fn count_catalog_use(state: &AppState, query: &crate::monitor::MonitorQuery) {
    use crate::stats::Area;
    crate::stats::event(state, Area::ServersUsed, "listed");
    if !query.search.trim().is_empty() {
        crate::stats::event(state, Area::ServersUsed, "searched");
    }
    if !query.version.is_empty()
        || !query.lang.is_empty()
        || query.licensed.is_some()
        || query.online
        || query.verified
    {
        crate::stats::event(state, Area::ServersUsed, "filtered");
    }
    if !query.sort.is_empty() && query.sort != "online" {
        crate::stats::event(state, Area::ServersUsed, "sorted");
    }
    let category = if query.category.is_empty() {
        "all"
    } else {
        query.category.as_str()
    };
    if crate::stats::usage::SERVER_CATEGORIES.contains(&category) {
        crate::stats::event(state, Area::ServerCategory, category);
    }
}

/// The catalog's menu: each category with how many servers it holds.
#[tauri::command]
pub async fn monitor_categories<R: Runtime>(
    app: AppHandle<R>,
    refresh: bool,
) -> FeedResult<Vec<crate::monitor::MonitorCategory>> {
    let monitor = Arc::clone(&app.state::<Arc<crate::monitor::Monitor>>());
    monitor.categories(refresh).await
}

/// One server of the catalog opened in full.
#[tauri::command]
pub async fn monitor_server<R: Runtime>(
    app: AppHandle<R>,
    id: String,
) -> FeedResult<crate::monitor::MonitorDetails> {
    let root = app.state::<AppState>().data_root();
    let monitor = Arc::clone(&app.state::<Arc<crate::monitor::Monitor>>());
    let details = monitor.server(root.as_ref(), &id).await?;
    let state = app.state::<AppState>();
    crate::stats::event(&state, crate::stats::Area::Servers, "opened");
    if monitor.listed(&id) {
        app.state::<Arc<crate::stats::Stats>>().server_event(
            &state,
            &id,
            crate::stats::ServerEvent::Open,
        );
    }
    Ok(details)
}

/// The installation that plays a server's build, and what it waits for.
#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct MonitorBuildInstance {
    pub instance_id: Option<crate::storage::paths::InstanceId>,
    /// Its game files are installed.
    pub ready: bool,
    /// The build waits for the player's word: nothing was installed.
    pub consent: Option<crate::monitor::build::BuildConsent>,
    /// The catalog is still preparing the build's files: ask again soon.
    pub preparing: bool,
}

/// Pinned files that keep a server's installation from its build,
/// named by their file names (at most three, then how many more).
fn pinned_for_server(paths: &[String]) -> LauncherError {
    let names: Vec<String> = paths
        .iter()
        .take(3)
        .map(|p| crate::mods::line(p.rsplit('/').next().unwrap_or(p), 64))
        .collect();
    let more = paths.len().saturating_sub(names.len());
    let mods = if more > 0 {
        format!("{} +{more}", names.join(", "))
    } else {
        names.join(", ")
    };
    LauncherError::templated(
        ErrorCode::InvalidInput,
        "These mods are pinned, so the installation won’t match the server: {mods}. Unpin them in Mods → Installed, then press Play again.",
        crate::error::params([("mods", mods.as_str().into())]),
    )
}

/// What a server's build downloads now, as the catalog has it.
#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct MonitorBuildFacts {
    pub n: u8,
    /// The pack version it plays now.
    pub version: String,
    /// None while the catalog prepares the pack.
    pub mods: Option<u32>,
    pub bytes: Option<u64>,
    /// The mod IDs it installs, sorted; None until the catalog has read them
    /// (stage 5).
    pub mod_ids: Option<Vec<String>>,
}

/// What each build of a catalog server downloads now: a build the
/// catalog cannot name is left out.
#[tauri::command]
pub async fn monitor_build_facts<R: Runtime>(
    app: AppHandle<R>,
    id: String,
) -> LauncherResult<Vec<MonitorBuildFacts>> {
    if !crate::monitor::listing_id(&id) {
        return Err(crate::error::LauncherError::invalid_input(
            "This is not a server pack from the catalog.",
        ));
    }
    let state = app.state::<AppState>();
    crate::mods::online(&state)?;
    let root = state.data_root();
    let monitor = Arc::clone(&app.state::<Arc<crate::monitor::Monitor>>());
    let details = monitor
        .server(root.as_ref(), &id)
        .await
        .map_err(|_| build_changed())?;
    let mods = mods(&app);
    let mut facts = Vec::with_capacity(details.builds.len());
    for build in &details.builds {
        let Ok((_, version)) = build_version(&mods.client, build).await else {
            continue;
        };
        let ready = mods
            .client
            .pack(&version, false)
            .await
            .ok()
            .filter(crate::mods::pack::PackInfo::ready);
        facts.push(MonitorBuildFacts {
            n: build.n,
            version,
            mods: ready.as_ref().map(|i| i.mods),
            bytes: ready.as_ref().map(|i| i.total_bytes),
            mod_ids: ready.and_then(|i| i.mod_ids),
        });
    }
    Ok(facts)
}

/// The project and version a server's build plays now: the version the
/// server stays on, or the newest of the pack for the build's game and
/// loader; for a code, the newest share of its pack.
async fn build_version(
    client: &crate::mods::Client,
    build: &crate::monitor::ServerBuild,
) -> LauncherResult<(String, String)> {
    use crate::mods::Catalog;
    match build.kind {
        crate::monitor::BuildKind::Code => {
            let shared = client.shared(&build.source).await?;
            Ok((shared.project, shared.version))
        }
        crate::monitor::BuildKind::Pack => {
            let project = client.project(&build.source).await?;
            if project.kind != "modpack" {
                return Err(build_changed());
            }
            if let Some(version) = &build.version {
                return Ok((project.id, version.clone()));
            }
            let versions = client
                .versions(&project.id, Some(&build.game), Some(build.loader.as_str()))
                .await?;
            let live = || versions.iter().filter(|v| v.gone_at.is_none());
            // The newest release, else the newest of any channel.
            let newest = live()
                .filter(|v| v.channel == "release")
                .max_by_key(|v| v.published)
                .or_else(|| live().max_by_key(|v| v.published))
                .ok_or_else(build_changed)?;
            Ok((project.id, newest.id.clone()))
        }
    }
}

/// Our IDs of the projects a server bans, named by slug or ID; a name the
/// catalog does not know is left out.
/// The catalog's ids of the projects a server bans, and the names the catalog
/// could not be asked about just now (a lost connection, too many requests):
/// those go off by their files' names.
async fn banned_projects(
    client: &crate::mods::Client,
    refs: &[String],
) -> (Vec<String>, Vec<String>) {
    use crate::mods::Catalog;
    let mut ids = Vec::with_capacity(refs.len());
    let mut names = Vec::new();
    for name in refs {
        if crate::mods::our_id(name) {
            ids.push(name.to_ascii_lowercase());
            continue;
        }
        match client.project(name).await {
            Ok(project) => ids.push(project.id),
            // Not in the catalog: nothing of it can be told by its hash.
            Err(e) if e.message == crate::mods::not_found().message => {}
            Err(_) => names.push(name.clone()),
        }
    }
    (ids, names)
}

fn build_changed() -> crate::error::LauncherError {
    crate::error::LauncherError::invalid_input(
        "The server’s modpack has changed or isn’t ready yet. Try again in a moment.",
    )
}

/// Play of a catalog server with its build `n`: the installation
/// linked to that build, made on first use, brought to the build's version
/// and with the mods the server bans turned off. What the player has not
/// agreed to waits for their word: `accept` is the version they were shown.
/// The build comes from the server's card as the service gives it, never
/// from the interface. `from` says where the Play began, for the server's
/// owners: `catalog`, `shortcut`, `friend` or a link's word.
#[tauri::command]
pub async fn monitor_build_instance<R: Runtime>(
    app: AppHandle<R>,
    id: String,
    n: u8,
    accept: Option<String>,
    from: Option<String>,
) -> LauncherResult<MonitorBuildInstance> {
    use crate::mods::Catalog;
    use crate::monitor::build::{self as pack_build, Step};
    if !crate::monitor::listing_id(&id) || !(1..=crate::monitor::MAX_BUILDS as u8).contains(&n) {
        return Err(crate::error::LauncherError::invalid_input(
            "This is not a server pack from the catalog.",
        ));
    }
    let accept = accept.filter(|a| crate::mods::our_id(a));
    let state = app.state::<AppState>();
    crate::mods::online(&state)?;
    let root = state.data_root();
    let monitor = Arc::clone(&app.state::<Arc<crate::monitor::Monitor>>());
    let details = monitor
        .server(root.as_ref(), &id)
        .await
        .map_err(|_| build_changed())?;
    let build = details
        .builds
        .iter()
        .find(|b| b.n == n)
        .cloned()
        .ok_or_else(build_changed)?;
    let stats = Arc::clone(&app.state::<Arc<crate::stats::Stats>>());
    let count = |event| stats.server_event(&state, &id, event);
    // Once a Play: its first ask, before the player's word.
    if accept.is_none() {
        use crate::stats::PackFrom;
        count(crate::stats::ServerEvent::From(match from.as_deref() {
            Some("catalog") => PackFrom::Catalog,
            Some("shortcut") => PackFrom::Shortcut,
            Some("friend") => PackFrom::Friend,
            word => PackFrom::of_link(word),
        }));
    }
    let mods = mods(&app);
    let (project, version) = build_version(&mods.client, &build).await?;
    let info = mods.client.pack(&version, false).await?;
    if info.state == "failed" {
        return Err(build_changed());
    }
    if !info.ready() {
        if info.state != "working" {
            mods.client.pack(&version, true).await?;
        }
        return Ok(MonitorBuildInstance {
            instance_id: None,
            ready: false,
            consent: None,
            preparing: true,
        });
    }
    // A server's pack with a file a player shared as their own asks for the
    // parent's PIN as any such pack does.
    players_files_allowed(&info)?;
    let loader = info.loader_choice()?.ok_or_else(build_changed)?;
    if info.game.as_deref() != Some(build.game.as_str()) || loader.kind != build.loader {
        return Err(build_changed());
    }
    let found = mods.client.version(&version).await?;
    if found.id != version || found.project_id != project {
        return Err(build_changed());
    }
    let offer = pack_build::Offer {
        version: version.clone(),
        game: build.game.clone(),
        loader: build.loader,
        mods: info.mods,
        bytes: info.total_bytes,
    };
    let link = crate::storage::models::ServerBuildLink {
        server: id.clone(),
        build: n,
        agreed: None,
    };
    let root = state.data_root().ok_or_else(|| {
        crate::error::LauncherError::internal("The launcher’s data folder isn’t ready yet.")
    })?;
    let mut current = state
        .instance_ids()
        .into_iter()
        .filter_map(|i| state.instance(i))
        .find(|i| {
            i.server_build
                .as_ref()
                .is_some_and(|l| l.server == link.server && l.build == n)
        });
    let mut installed = current
        .as_ref()
        .and_then(|i| crate::mods::content::load_lock(&root, i.id).pack);
    // The build is another pack now: its installation is let go, kept as an
    // ordinary one, and the new pack gets its own.
    if let Some(old) = &current
        && installed.as_ref().is_some_and(|p| p.project_id != project)
    {
        state.set_server_build(old.id, None)?;
        current = None;
        installed = None;
    }
    let linked = current.as_ref().map(|i| pack_build::Linked {
        game: i.version_id.clone(),
        loader: i.loader.as_ref().map(|l| l.kind),
        installed: installed.map(|p| p.version_id),
        agreed: i.server_build.as_ref().and_then(|l| l.agreed.clone()),
    });
    let step = pack_build::step(&offer, linked.as_ref(), accept.as_deref());
    if let Step::Ask(consent) = step {
        count(crate::stats::ServerEvent::Pack(
            crate::stats::PackStep::Asked,
        ));
        return Ok(MonitorBuildInstance {
            instance_id: current.map(|i| i.id),
            ready: false,
            consent: Some(consent),
            preparing: false,
        });
    }
    if step == Step::Move
        && let Some(old) = &current
    {
        state.set_server_build(old.id, None)?;
    }
    let name = format!(
        "{} · {}",
        crate::mods::line(&details.server.name, 40),
        build.name
    );
    let instance = state.server_instance(&link, &name, &build.game, loader.clone(), info.mods)?;
    let iid = instance.id;
    // What the player says yes to is what later versions are weighed
    // against, kept before the files so that a stopped install goes on; a
    // quiet update keeps the earlier word.
    if accept.as_deref() == Some(offer.version.as_str()) {
        state.set_server_build(
            iid,
            Some(crate::storage::models::ServerBuildLink {
                agreed: Some(offer.agreed()),
                ..link
            }),
        )?;
    }
    if step != Step::Ready {
        let claim = mods.content.claim(iid)?;
        state.activity().ensure_instance_idle(iid)?;
        let share =
            (build.kind == crate::monitor::BuildKind::Code).then_some(build.source.as_str());
        let meta = pack_meta(&mods.client, &found, share).await?;
        let project = meta.project_id.clone();
        // A pinned mod would keep the installation from matching the server:
        // the player is told which, and unpins it first.
        if step == Step::Update {
            let lock = crate::mods::content::load_lock(&root, iid);
            let in_the_way =
                crate::mods::pack::pins_in_the_way(&mods.client, &root.game_dir(iid), &lock, &info)
                    .await;
            if !in_the_way.is_empty() {
                drop(claim);
                return Err(pinned_for_server(&in_the_way));
            }
        }
        let result = if step == Step::Update {
            pack_update(
                &app,
                &mods,
                &root,
                &instance,
                &info,
                Some(loader),
                meta,
                None,
                false,
                &claim.cancel,
            )
            .await
        } else {
            match run_pack(
                &app,
                &mods,
                &root,
                iid,
                &info,
                meta,
                Default::default(),
                &claim.cancel,
            )
            .await
            {
                Ok(report) => follow_loader(&app, &instance, Some(loader))
                    .await
                    .map(|()| report),
                Err(error) => Err(error),
            }
        };
        drop(claim);
        count_pack(
            &state,
            &result,
            if step == Step::Update {
                "updated"
            } else {
                "installed"
            },
        );
        result?;
        if step != Step::Update && share.is_none() {
            crate::stats::note(&state, &crate::stats::Note::Project { id: &project });
        }
        count(crate::stats::ServerEvent::Pack(if step == Step::Update {
            crate::stats::PackStep::Updated
        } else {
            crate::stats::PackStep::Installed
        }));
    }
    let (banned, by_name) = banned_projects(&mods.client, &details.join.banned).await;
    pack_build::keep_banned_off(&mods.client, &root, iid, &banned, &by_name).await?;
    let ready = state
        .instance(iid)
        .is_some_and(|i| i.health == crate::storage::models::InstallationHealth::Ready);
    Ok(MonitorBuildInstance {
        instance_id: Some(iid),
        ready,
        consent: None,
        preparing: false,
    })
}

/// A step of a join with a server's build its owners count: the player
/// gave "Join right away from now on" (`trusted`) or cancelled the countdown
/// (`cancelled`). Only a server the catalog listed; nothing is said back.
#[tauri::command]
pub fn monitor_build_step(
    state: State<'_, AppState>,
    monitor: State<'_, Arc<crate::monitor::Monitor>>,
    stats: State<'_, Arc<crate::stats::Stats>>,
    id: String,
    step: String,
) -> LauncherResult<()> {
    let step = match step.as_str() {
        "trusted" => crate::stats::PackStep::Trusted,
        "cancelled" => crate::stats::PackStep::Cancelled,
        _ => {
            return Err(crate::error::LauncherError::invalid_input(
                "This isn’t a step in joining a server.",
            ));
        }
    };
    if !crate::stats::server_id(&id) {
        return Err(crate::error::LauncherError::invalid_input(
            "This is not a server from the catalog.",
        ));
    }
    if monitor.listed(&id) {
        stats.server_event(&state, &id, crate::stats::ServerEvent::Pack(step));
    }
    Ok(())
}

/// The player's own folders, as the system names them, with the usual names in the home
/// for a system that names none: the data never lies right in one, and none is erased.
fn personal_folders<R: Runtime>(app: &AppHandle<R>) -> Vec<std::path::PathBuf> {
    let path = app.path();
    let home = path.home_dir().ok();
    let named = [
        desktop_dir(app),
        path.document_dir().ok(),
        path.download_dir().ok(),
        path.audio_dir().ok(),
        path.picture_dir().ok(),
        path.video_dir().ok(),
        path.public_dir().ok(),
        path.data_dir().ok(),
        path.local_data_dir().ok(),
        path.config_dir().ok(),
        path.cache_dir().ok(),
    ];
    let usual = ["Desktop", "Documents", "Downloads", "Music", "Pictures"]
        .into_iter()
        .chain(["Videos", "Movies", "Public"])
        .filter_map(|name| home.as_ref().map(|h| h.join(name)));
    named
        .into_iter()
        .flatten()
        .chain(usual)
        .chain(home.clone())
        .collect()
}

/// The player's desktop folder; phones have none.
fn desktop_dir<R: Runtime>(app: &AppHandle<R>) -> Option<std::path::PathBuf> {
    #[cfg(desktop)]
    return app.path().desktop_dir().ok();
    #[cfg(mobile)]
    {
        let _ = app;
        None
    }
}

/// A shortcut on the desktop that plays the catalog server `id` with its build
/// `n` (`shortcut`). The name comes from the server's card as the service
/// gives it, never from the interface. The file's name is said back.
#[tauri::command]
pub async fn monitor_build_shortcut<R: Runtime>(
    app: AppHandle<R>,
    id: String,
    n: u8,
) -> LauncherResult<String> {
    if !crate::monitor::listing_id(&id) || !(1..=crate::monitor::MAX_BUILDS as u8).contains(&n) {
        return Err(crate::error::LauncherError::invalid_input(
            "This is not a server pack from the catalog.",
        ));
    }
    let state = app.state::<AppState>();
    let root = state.data_root();
    let monitor = Arc::clone(&app.state::<Arc<crate::monitor::Monitor>>());
    let details = monitor
        .server(root.as_ref(), &id)
        .await
        .map_err(|_| build_changed())?;
    if !details.builds.iter().any(|b| b.n == n) {
        return Err(build_changed());
    }
    let failed =
        || crate::error::LauncherError::invalid_input("Couldn’t create the desktop shortcut.");
    let desktop = desktop_dir(&app).ok_or_else(failed)?;
    let program = crate::autostart::program();
    let name = details.server.name.clone();
    let path = tauri::async_runtime::spawn_blocking(move || {
        crate::shortcut::make(
            &desktop,
            crate::shortcut::Kind::here(),
            &id,
            n,
            &name,
            program.as_deref(),
        )
        .map(|path| (id, path))
    })
    .await
    .map_err(|_| failed())?
    .map_err(|_| failed())
    .map(|(id, path)| {
        if monitor.listed(&id) {
            app.state::<Arc<crate::stats::Stats>>().server_event(
                &state,
                &id,
                crate::stats::ServerEvent::Pack(crate::stats::PackStep::Shortcut),
            );
        }
        path
    })?;
    Ok(path
        .file_name()
        .and_then(|name| name.to_str())
        .unwrap_or_default()
        .to_owned())
}

/// Where an installation's shortcut goes.
#[derive(Debug, Clone, Copy, PartialEq, Eq, serde::Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum ShortcutPlace {
    /// The desktop, on every computer.
    Desktop,
    /// The Start menu on Windows, the applications menu on Linux; none on macOS.
    Menu,
}

/// The menu folder that holds the player's own shortcuts: the Start menu's programs
/// on Windows, the applications folder on Linux.
fn menu_dir<R: Runtime>(app: &AppHandle<R>) -> Option<std::path::PathBuf> {
    #[cfg(windows)]
    return app
        .path()
        .data_dir()
        .ok()
        .map(|roaming| roaming.join(r"Microsoft\Windows\Start Menu\Programs"));
    #[cfg(target_os = "linux")]
    return app
        .path()
        .data_dir()
        .ok()
        .map(|data| data.join("applications"));
    #[cfg(not(any(windows, target_os = "linux")))]
    {
        let _ = app;
        None
    }
}

/// A shortcut that starts the installation's game (`shortcut`, `instance_link`):
/// on the desktop, or in the Start or applications menu. The name comes from the
/// installation, never from the interface. The file's name is said back.
#[tauri::command]
pub async fn instance_shortcut<R: Runtime>(
    app: AppHandle<R>,
    instance_id: crate::storage::paths::InstanceId,
    place: ShortcutPlace,
) -> LauncherResult<String> {
    let failed = || crate::error::LauncherError::invalid_input("Couldn’t create the shortcut.");
    let state = app.state::<AppState>();
    let (root, instance) = crate::mods::content::instance_of(&state, instance_id)?;
    let folder = match place {
        ShortcutPlace::Desktop => desktop_dir(&app),
        ShortcutPlace::Menu => menu_dir(&app),
    }
    .ok_or_else(failed)?;
    let program = crate::autostart::program();
    let name = instance.display_name.clone();
    let id = instance_id.to_string();
    let path = tauri::async_runtime::spawn_blocking(move || {
        let key = crate::instance_link::key_for(&root, instance_id)?;
        let kind = crate::shortcut::Kind::here();
        // A Linux menu entry is known by its file name: one per installation.
        let stem = if place == ShortcutPlace::Menu && kind == crate::shortcut::Kind::Desktop {
            std::fs::create_dir_all(&folder)?;
            format!("launcher-instance-{id}")
        } else {
            name.clone()
        };
        crate::shortcut::make_instance(&folder, kind, &stem, &id, &key, &name, program.as_deref())
    })
    .await
    .map_err(|_| failed())?
    .map_err(|_| failed())?;
    crate::stats::deck(
        &state,
        match place {
            ShortcutPlace::Desktop => crate::stats::DeckStep::ShortcutDesktop,
            ShortcutPlace::Menu => crate::stats::DeckStep::ShortcutMenu,
        },
    );
    Ok(path
        .file_name()
        .and_then(|name| name.to_str())
        .unwrap_or_default()
        .to_owned())
}

/// The launcher's own folders as Tauri names them, for the removal.
fn own_dirs<R: Runtime>(app: &AppHandle<R>) -> Vec<std::path::PathBuf> {
    let path = app.path();
    [
        path.app_local_data_dir(),
        path.app_data_dir(),
        path.app_config_dir(),
        path.app_cache_dir(),
        path.app_log_dir(),
    ]
    .into_iter()
    .filter_map(Result::ok)
    .collect()
}

/// What "Remove the launcher from this computer" would erase: where the
/// launcher runs from, and its data folder with its size.
#[tauri::command]
pub async fn leave_preview<R: Runtime>(app: AppHandle<R>) -> LauncherResult<crate::leave::Preview> {
    let location = app.state::<Location>().current()?;
    let personal = personal_folders(&app);
    tauri::async_runtime::spawn_blocking(move || {
        let data = location.path;
        let erasable = crate::leave::erasable_data(&data, &personal);
        crate::leave::Preview {
            place: crate::leave::app_place(),
            data_bytes: if erasable {
                crate::leave::folder_bytes(&data)
            } else {
                0
            },
            data_path: data.to_string_lossy().into_owned(),
            data_erasable: erasable,
        }
    })
    .await
    .map_err(|_| crate::error::LauncherError::internal("A file operation stopped unexpectedly."))
}

/// "Remove the launcher from this computer". On Windows with our uninstaller it
/// opens that, which asks and does it all. Elsewhere it takes away what the launcher
/// made outside its data folder and its secrets in the credential store now, and erases
/// the data and its own folders once the launcher has quit. Never while a game or other
/// work runs. Says how the application itself goes.
#[tauri::command]
pub async fn leave_computer<R: Runtime>(app: AppHandle<R>) -> LauncherResult<crate::leave::Done> {
    let state = app.state::<AppState>();
    if state.activity().is_busy() {
        return Err(crate::error::LauncherError::invalid_input(
            "Wait for the game or the current task to finish.",
        ));
    }
    let failed =
        || crate::error::LauncherError::internal("The launcher couldn’t uninstall itself.");
    let place = crate::leave::app_place();
    if place == crate::leave::AppPlace::Uninstaller {
        let uninstaller = std::env::current_exe()
            .ok()
            .and_then(|exe| exe.parent().map(|d| d.join(crate::leave::UNINSTALLER)))
            .ok_or_else(failed)?;
        std::process::Command::new(uninstaller)
            .arg("--uninstall")
            .spawn()
            .map_err(|_| failed())?;
        return Ok(crate::leave::Done {
            place,
            erasing: false,
        });
    }
    let location = app.state::<Location>().current()?;
    let personal = personal_folders(&app);
    let own = crate::leave::own_folders(&own_dirs(&app));
    let profiles: Vec<String> = state
        .accounts_file()
        .accounts
        .into_iter()
        .map(|a| a.profile_id)
        .collect();
    let account = state.accounts_file().launcher_account.map(|a| a.id);
    tauri::async_runtime::spawn_blocking(move || {
        let mut places = crate::leave::system_places();
        places.data = Some(location.path.clone());
        crate::leave::leave(&places);
        crate::leave::forget_secrets(&profiles, account.as_deref());
        #[cfg(unix)]
        {
            let portable = location.mode == crate::location::LocationMode::Portable;
            let list = crate::leave::erase_list(&location.path, portable, &own, &personal);
            crate::leave::erase_after(std::process::id(), &list).map_err(|_| failed())?;
            Ok(crate::leave::Done {
                place,
                erasing: !list.is_empty(),
            })
        }
        #[cfg(not(unix))]
        {
            let _ = (own, personal);
            Ok(crate::leave::Done {
                place,
                erasing: false,
            })
        }
    })
    .await
    .map_err(|_| failed())?
}

/// The last screen's "Quit the launcher" after the removal.
#[tauri::command]
pub fn leave_quit<R: Runtime>(app: AppHandle<R>) {
    app.state::<LifecycleController>().set_quit_intent();
    app.exit(0);
}

/// Steam on this computer and our tiles in it (`steam`).
#[tauri::command]
pub async fn steam_state<R: Runtime>(app: AppHandle<R>) -> crate::steam::State {
    let _ = app;
    tauri::async_runtime::spawn_blocking(|| {
        crate::steam::state(crate::autostart::program().as_deref())
    })
    .await
    .unwrap_or_default()
}

/// Covers of a tile as the interface drew them: PNG files in base64. The core checks
/// each one's size and writes it again (`steam::cover_png`).
#[derive(Debug, Default, serde::Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct SteamCovers {
    #[serde(default)]
    pub portrait: Option<String>,
    #[serde(default)]
    pub wide: Option<String>,
    #[serde(default)]
    pub hero: Option<String>,
    #[serde(default)]
    pub logo: Option<String>,
    #[serde(default)]
    pub icon: Option<String>,
}

impl SteamCovers {
    fn decoded(&self) -> crate::steam::Covers {
        use base64::Engine as _;
        // About 8 MB of picture at most each, as the core checks again.
        let one = |text: &Option<String>| {
            text.as_deref()
                .filter(|t| t.len() <= 11 * 1024 * 1024)
                .and_then(|t| base64::engine::general_purpose::STANDARD.decode(t).ok())
        };
        crate::steam::Covers {
            portrait: one(&self.portrait),
            wide: one(&self.wide),
            hero: one(&self.hero),
            logo: one(&self.logo),
            icon: one(&self.icon),
        }
    }
}

/// The tile's target: an installation the player has, or the launcher itself.
fn steam_target<R: Runtime>(
    app: &AppHandle<R>,
    instance_id: Option<crate::storage::paths::InstanceId>,
) -> LauncherResult<(crate::steam::Target, String)> {
    match instance_id {
        Some(id) => {
            let (_, instance) = crate::mods::content::instance_of(&app.state::<AppState>(), id)?;
            Ok((crate::steam::Target::Instance(id), instance.display_name))
        }
        // The brand as the interface shows it (src/locales `brand`).
        None => Ok((
            crate::steam::Target::Launcher,
            crate::steam::LAUNCHER_NAME.to_owned(),
        )),
    }
}

/// Adds an installation (or, without one, the launcher) to Steam as a tile.
/// While Steam runs, only with `close`: Steam is closed by its own command and started
/// again after.
#[tauri::command]
pub async fn steam_add<R: Runtime>(
    app: AppHandle<R>,
    instance_id: Option<crate::storage::paths::InstanceId>,
    covers: Option<SteamCovers>,
    close: bool,
) -> LauncherResult<crate::steam::Outcome> {
    let (target, name) = steam_target(&app, instance_id)?;
    let covers = covers.unwrap_or_default().decoded();
    let outcome = tauri::async_runtime::spawn_blocking(move || {
        crate::steam::change(
            crate::autostart::program().as_deref(),
            &crate::steam::Change::Add {
                target,
                name: &name,
                covers: &covers,
            },
            close,
        )
    })
    .await
    .unwrap_or(crate::steam::Outcome::Failed);
    if outcome == crate::steam::Outcome::Done {
        crate::stats::deck(
            &app.state::<AppState>(),
            match target {
                crate::steam::Target::Launcher => crate::stats::DeckStep::SteamLauncher,
                crate::steam::Target::Instance(_) => crate::stats::DeckStep::SteamAdded,
            },
        );
    }
    Ok(outcome)
}

/// Takes an installation's tile (or, without one, the launcher's) out of Steam.
#[tauri::command]
pub async fn steam_remove<R: Runtime>(
    app: AppHandle<R>,
    instance_id: Option<crate::storage::paths::InstanceId>,
    close: bool,
) -> LauncherResult<crate::steam::Outcome> {
    // A deleted installation's tile can go too: its id is enough.
    let target = match instance_id {
        Some(id) => crate::steam::Target::Instance(id),
        None => crate::steam::Target::Launcher,
    };
    let outcome = tauri::async_runtime::spawn_blocking(move || {
        crate::steam::change(
            crate::autostart::program().as_deref(),
            &crate::steam::Change::Remove(target),
            close,
        )
    })
    .await
    .unwrap_or(crate::steam::Outcome::Failed);
    if outcome == crate::steam::Outcome::Done && instance_id.is_some() {
        crate::stats::deck(
            &app.state::<AppState>(),
            crate::stats::DeckStep::SteamRemoved,
        );
    }
    Ok(outcome)
}

/// Points our tiles at this launcher after its AppImage moved.
#[tauri::command]
pub async fn steam_fix(close: bool) -> crate::steam::Outcome {
    tauri::async_runtime::spawn_blocking(move || {
        crate::steam::change(
            crate::autostart::program().as_deref(),
            &crate::steam::Change::Fix,
            close,
        )
    })
    .await
    .unwrap_or(crate::steam::Outcome::Failed)
}

/// Whether to offer the launcher's own tile once (SteamOS, Steam here, no tile yet, not
/// declined), or to say that it was declined.
#[tauri::command]
pub async fn steam_offer<R: Runtime>(app: AppHandle<R>, decline: bool) -> bool {
    let root = app.state::<AppState>().data_root();
    tauri::async_runtime::spawn_blocking(move || {
        let Some(root) = root else {
            return false;
        };
        let flag = root.path().join(crate::steam::DECLINED);
        if decline {
            let _ = std::fs::create_dir_all(root.path());
            let _ = crate::storage::atomic::write(&flag, b"1\n");
            return false;
        }
        if flag.exists() || !crate::steam::steamos() {
            return false;
        }
        let state = crate::steam::state(crate::autostart::program().as_deref());
        state.found && !state.launcher && !state.unreadable
    })
    .await
    .unwrap_or(false)
}

/// A row of the catalog in sight, for its owners' "Statistics":
/// only a server the catalog listed; nothing is said back.
#[tauri::command]
pub fn monitor_server_shown(
    state: State<'_, AppState>,
    monitor: State<'_, Arc<crate::monitor::Monitor>>,
    stats: State<'_, Arc<crate::stats::Stats>>,
    id: String,
) -> LauncherResult<()> {
    if !crate::stats::server_id(&id) {
        return Err(crate::error::LauncherError::invalid_input(
            "This is not a server from the catalog.",
        ));
    }
    if monitor.listed(&id) {
        stats.server_event(&state, &id, crate::stats::ServerEvent::Shown);
    }
    Ok(())
}

fn monitor_writes<R: Runtime>(app: &AppHandle<R>) -> Arc<crate::monitor::write::Writes> {
    Arc::clone(&app.state::<Arc<crate::monitor::write::Writes>>())
}

/// Asks an address now, the first step of adding a server.
#[tauri::command]
pub async fn monitor_check<R: Runtime>(
    app: AppHandle<R>,
    address: String,
) -> crate::monitor::write::WriteResult<crate::monitor::write::CheckAnswer> {
    let accounts = launcher_account_of(&app);
    monitor_writes(&app)
        .check(&app.state::<AppState>(), &*accounts, &address)
        .await
}

/// A code that proves the address is the player's, for 48 hours.
#[tauri::command]
pub async fn monitor_claim<R: Runtime>(
    app: AppHandle<R>,
    address: String,
) -> crate::monitor::write::WriteResult<crate::monitor::write::MonitorClaim> {
    let accounts = launcher_account_of(&app);
    monitor_writes(&app)
        .claim(&app.state::<AppState>(), &*accounts, &address)
        .await
}

/// Looks for the code in the server's MOTD (`motd`) or DNS (`dns`).
#[tauri::command]
pub async fn monitor_verify<R: Runtime>(
    app: AppHandle<R>,
    id: String,
    method: String,
) -> crate::monitor::write::WriteResult<crate::monitor::write::MonitorClaim> {
    let accounts = launcher_account_of(&app);
    monitor_writes(&app)
        .verify(&app.state::<AppState>(), &*accounts, &id, &method)
        .await
}

/// Sends a proved server to the moderators.
#[tauri::command]
pub async fn monitor_submit<R: Runtime>(
    app: AppHandle<R>,
    claim: String,
    form: crate::monitor::write::ServerForm,
) -> crate::monitor::write::WriteResult<crate::monitor::write::Submitted> {
    let accounts = launcher_account_of(&app);
    let submitted = monitor_writes(&app)
        .submit(&app.state::<AppState>(), &*accounts, &claim, &form)
        .await;
    if submitted.is_ok() {
        crate::stats::event(
            &app.state::<AppState>(),
            crate::stats::Area::Servers,
            "added",
        );
    }
    submitted
}

/// "My servers": the servers the player runs and the codes they hold.
#[tauri::command]
pub async fn monitor_mine<R: Runtime>(
    app: AppHandle<R>,
) -> crate::monitor::write::WriteResult<crate::monitor::write::Mine> {
    let accounts = launcher_account_of(&app);
    let state = app.state::<AppState>();
    let root = state.data_root();
    monitor_writes(&app)
        .mine(&state, &*accounts, root.as_ref())
        .await
}

/// Edits one of the player's servers; only the fields given change.
#[tauri::command]
pub async fn monitor_edit<R: Runtime>(
    app: AppHandle<R>,
    id: String,
    form: crate::monitor::write::ServerForm,
) -> crate::monitor::write::WriteResult<crate::monitor::write::Waiting> {
    let accounts = launcher_account_of(&app);
    monitor_writes(&app)
        .edit(&app.state::<AppState>(), &*accounts, &id, &form)
        .await
}

/// Picks a PNG or JPEG of at most 2 MB; None when the player closed the dialog.
async fn monitor_pick_picture<R: Runtime>(
    app: &AppHandle<R>,
    title: String,
) -> crate::monitor::write::WriteResult<Option<Vec<u8>>> {
    use crate::monitor::write::{MAX_BANNER, WriteProblem};
    use std::io::Read as _;
    let filter = crate::file_dialog::Filter {
        name: "PNG, JPEG",
        extensions: &["png", "jpg", "jpeg"],
    };
    let picked = crate::file_dialog::pick_file(app, title, filter, MAX_BANNER as u64)
        .await
        .map_err(|_| WriteProblem::Banner)?;
    let Some(picked) = picked else {
        return Ok(None);
    };
    tauri::async_runtime::spawn_blocking(move || {
        let file = std::fs::File::open(picked.path()).map_err(|_| WriteProblem::Banner)?;
        let mut bytes = Vec::new();
        file.take(MAX_BANNER as u64 + 1)
            .read_to_end(&mut bytes)
            .map_err(|_| WriteProblem::Banner)?;
        if bytes.len() > MAX_BANNER {
            return Err(WriteProblem::Banner);
        }
        Ok(Some(bytes))
    })
    .await
    .map_err(|_| WriteProblem::Banner)?
}

/// Picks a PNG or JPEG of at most 2 MB and sends it as the server's banner;
/// None when the player closed the dialog.
#[tauri::command]
pub async fn monitor_banner_pick<R: Runtime>(
    app: AppHandle<R>,
    id: String,
    title: Option<String>,
) -> crate::monitor::write::WriteResult<Option<crate::monitor::write::Waiting>> {
    let title = window_title(title, "Choose a banner (PNG or JPEG, up to 2 MB)");
    let Some(bytes) = monitor_pick_picture(&app, title).await? else {
        return Ok(None);
    };
    let accounts = launcher_account_of(&app);
    monitor_writes(&app)
        .banner(&app.state::<AppState>(), &*accounts, &id, Some(&bytes))
        .await
        .map(Some)
}

/// Saves a server's builds and their rules, the whole set.
#[tauri::command]
pub async fn monitor_builds_save<R: Runtime>(
    app: AppHandle<R>,
    id: String,
    builds: Vec<crate::monitor::builds::BuildForm>,
    join: crate::monitor::builds::JoinRules,
) -> crate::monitor::write::WriteResult<crate::monitor::write::Waiting> {
    let accounts = launcher_account_of(&app);
    monitor_writes(&app)
        .builds(&app.state::<AppState>(), &*accounts, &id, &builds, &join)
        .await
}

/// Picks a picture for one of a server's builds and sends it; None when the
/// player closed the dialog.
#[tauri::command]
pub async fn monitor_build_picture_pick<R: Runtime>(
    app: AppHandle<R>,
    id: String,
    n: i64,
    title: Option<String>,
) -> crate::monitor::write::WriteResult<Option<crate::monitor::write::Waiting>> {
    let title = window_title(title, "Choose a picture (PNG or JPEG, up to 2 MB)");
    let Some(bytes) = monitor_pick_picture(&app, title).await? else {
        return Ok(None);
    };
    let accounts = launcher_account_of(&app);
    monitor_writes(&app)
        .build_picture(&app.state::<AppState>(), &*accounts, &id, n, Some(&bytes))
        .await
        .map(Some)
}

/// Takes a build's picture away.
#[tauri::command]
pub async fn monitor_build_picture_remove<R: Runtime>(
    app: AppHandle<R>,
    id: String,
    n: i64,
) -> crate::monitor::write::WriteResult<crate::monitor::write::Waiting> {
    let accounts = launcher_account_of(&app);
    monitor_writes(&app)
        .build_picture(&app.state::<AppState>(), &*accounts, &id, n, None)
        .await
}

/// Saves the picture of a server's QR code the page drew (a PNG as base64, without the
/// `data:` prefix) where the player picks, or shares it on a phone. `Ok(None)`
/// when the dialog was closed; else the file's name.
#[tauri::command]
pub async fn monitor_save_qr<R: Runtime>(
    app: AppHandle<R>,
    data: String,
    title: Option<String>,
    share: Option<bool>,
) -> SkinsResult<Option<String>> {
    let png = tauri::async_runtime::spawn_blocking(move || crate::skins::picture(&data))
        .await
        .map_err(|_| crate::skins::SkinsProblem::Invalid)??;
    let title = window_title(title, "Save the QR code");
    save_png(&app, png, "server-qr", title, share.unwrap_or(false)).await
}

/// A new Fenek Link key for the player's server, shown this once.
#[tauri::command]
pub async fn monitor_link_key<R: Runtime>(
    app: AppHandle<R>,
    id: String,
) -> crate::monitor::write::WriteResult<String> {
    let accounts = launcher_account_of(&app);
    monitor_writes(&app)
        .make_link_key(&app.state::<AppState>(), &*accounts, &id)
        .await
}

/// Takes the server's Fenek Link key away, with its list.
#[tauri::command]
pub async fn monitor_link_key_drop<R: Runtime>(
    app: AppHandle<R>,
    id: String,
) -> crate::monitor::write::WriteResult<()> {
    let accounts = launcher_account_of(&app);
    monitor_writes(&app)
        .drop_link_key(&app.state::<AppState>(), &*accounts, &id)
        .await
}

/// The jar filter of the Fenek Link save dialog.
const JAR_FILTER: crate::file_dialog::Filter = crate::file_dialog::Filter {
    name: "Java",
    extensions: &["jar"],
};

/// Saves the Fenek Link server mod where the owner picks, or shares it on a
/// phone: the jar of the mod version the skins mod list names, checked against its
/// release's sums. `Ok(None)` when the dialog was closed; else the file's name.
#[tauri::command]
pub async fn monitor_link_mod_save<R: Runtime>(
    app: AppHandle<R>,
    title: Option<String>,
    share: Option<bool>,
) -> crate::monitor::write::WriteResult<Option<String>> {
    use crate::monitor::link_mod;
    use crate::monitor::write::WriteProblem;
    let version = crate::skins_mod::list::active(None)
        .map(|l| l.version)
        .unwrap_or_else(|| crate::skins_mod::MOD_VERSION.to_owned());
    let app_version = app.package_info().version.to_string();
    let (name, jar) =
        link_mod::fetch(&app_version, &version)
            .await
            .map_err(|problem| match problem {
                link_mod::Problem::Unknown => WriteProblem::NotFound,
                link_mod::Problem::Unavailable => WriteProblem::Offline,
            })?;
    let title = window_title(title, "Save Fenek Link");
    let target =
        crate::file_dialog::save_or_share(&app, title, name, JAR_FILTER, share.unwrap_or(false))
            .await
            .map_err(|_| WriteProblem::Offline)?;
    let Some(target) = target else {
        return Ok(None);
    };
    let path = target.path().to_path_buf();
    tauri::async_runtime::spawn_blocking(move || std::fs::write(&path, jar))
        .await
        .map_err(|_| WriteProblem::Offline)?
        .map_err(|_| WriteProblem::Offline)?;
    target.finish().await.map_err(|_| WriteProblem::Offline)
}

/// "Upload the mods": one of a server's mods the catalog lacks, picked from the
/// owner's disk, shared by link as the owner's own mod for the server's game and
/// loader. The server's pack takes it once its sum is the server's and the check passes
/// (the monitor asks the catalog again). `Ok(None)` when the dialog was closed.
#[tauri::command]
pub async fn monitor_link_mod_upload<R: Runtime>(
    app: AppHandle<R>,
    title: Option<String>,
    game: String,
    loader: String,
) -> LauncherResult<Option<crate::mods::own_file::Shared>> {
    use crate::mods::own_file;
    crate::mods::online(&app.state::<AppState>())?;
    if !matches!(loader.as_str(), "fabric" | "neoforge")
        || game.is_empty()
        || game.len() > 32
        || !game
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || matches!(b, b'.' | b'-' | b'_'))
    {
        return Err(crate::error::LauncherError::invalid_input(
            "This server's game version isn't known yet.",
        ));
    }
    let title = window_title(title, "Upload a mod");
    let picked = crate::file_dialog::pick_file(&app, title, JAR_FILTER, own_file::MAX_FILE)
        .await
        .map_err(crate::file_dialog::FileProblem::launcher_error)?;
    let Some(picked) = picked else {
        return Ok(None);
    };
    let (path, _guard) = picked.into_parts();
    let name = path
        .file_name()
        .map(|n| n.to_string_lossy().into_owned())
        .unwrap_or_else(|| "mod.jar".to_owned());
    // The launcher's own folder: the system's temporary folder is shared with
    // every user on a computer and closed to apps on Android.
    let folder = app.state::<AppState>().require_data_root()?.downloads_dir();
    std::fs::create_dir_all(&folder)
        .map_err(|_| crate::error::LauncherError::internal("Couldn’t prepare the file."))?;
    let envelope = own_file::PartFile::unique(&folder);
    {
        let out = envelope.path().to_path_buf();
        tauri::async_runtime::spawn_blocking(move || -> LauncherResult<()> {
            let open = || {
                std::fs::File::open(&path).map_err(|_| {
                    crate::error::LauncherError::invalid_input("Couldn’t read the file.")
                })
            };
            if open()?.metadata().map(|m| m.len()).unwrap_or(u64::MAX) > own_file::MAX_FILE {
                return Err(crate::error::LauncherError::invalid_input(
                    "This file is too large to share.",
                ));
            }
            let draft = own_file::draft(open()?, "mod", &name)?;
            let form = own_file::ShareForm {
                title: draft.title,
                who: "link".to_owned(),
                ..own_file::ShareForm::default()
            };
            let meta = own_file::meta(&form, "mod", &game, Some(&loader))?;
            let upload = own_file::upload_name(&name, "mod");
            own_file::envelope(&out, open()?, &upload, &meta, None, &[]).map(drop)
        })
        .await
        .map_err(|_| crate::error::LauncherError::internal("Couldn’t prepare the file."))??;
    }
    let shared = mods(&app)
        .client
        .share_own_file(&app, envelope.path())
        .await?;
    if matches!(shared, own_file::Shared::Shared { .. }) {
        app.state::<AppState>()
            .console()
            .info("Monitor: a server's mod was uploaded as the owner's own");
    }
    Ok(Some(shared))
}

/// Takes a server's banner away.
#[tauri::command]
pub async fn monitor_banner_remove<R: Runtime>(
    app: AppHandle<R>,
    id: String,
) -> crate::monitor::write::WriteResult<crate::monitor::write::Waiting> {
    let accounts = launcher_account_of(&app);
    monitor_writes(&app)
        .banner(&app.state::<AppState>(), &*accounts, &id, None)
        .await
}

/// Takes the player's server out of the catalog for good (the owner only).
#[tauri::command]
pub async fn monitor_remove<R: Runtime>(
    app: AppHandle<R>,
    id: String,
) -> crate::monitor::write::WriteResult<()> {
    let accounts = launcher_account_of(&app);
    monitor_writes(&app)
        .remove(&app.state::<AppState>(), &*accounts, &id)
        .await
}

/// Configures or updates a Discord webhook for downtime/recovery alerts (owner only).
#[tauri::command]
pub async fn monitor_set_alerts<R: Runtime>(
    app: AppHandle<R>,
    id: String,
    webhook: String,
) -> crate::monitor::write::WriteResult<crate::monitor::write::ServerAlerts> {
    let accounts = launcher_account_of(&app);
    monitor_writes(&app)
        .set_alerts(&app.state::<AppState>(), &*accounts, &id, &webhook)
        .await
}

/// Disables and removes the configured Discord alert webhook (owner only).
#[tauri::command]
pub async fn monitor_delete_alerts<R: Runtime>(
    app: AppHandle<R>,
    id: String,
) -> crate::monitor::write::WriteResult<crate::monitor::write::ServerAlerts> {
    let accounts = launcher_account_of(&app);
    monitor_writes(&app)
        .delete_alerts(&app.state::<AppState>(), &*accounts, &id)
        .await
}

/// Sends a rate-limited test notification to the configured Discord webhook (owner only).
#[tauri::command]
pub async fn monitor_test_alerts<R: Runtime>(
    app: AppHandle<R>,
    id: String,
) -> crate::monitor::write::WriteResult<()> {
    let accounts = launcher_account_of(&app);
    monitor_writes(&app)
        .test_alerts(&app.state::<AppState>(), &*accounts, &id)
        .await
}

/// A vote for a server of the catalog: once a day, never for one's own.
#[tauri::command]
pub async fn monitor_vote<R: Runtime>(
    app: AppHandle<R>,
    id: String,
) -> crate::monitor::write::WriteResult<crate::monitor::write::Voted> {
    let accounts = launcher_account_of(&app);
    let voted = monitor_writes(&app)
        .vote(&app.state::<AppState>(), &*accounts, &id)
        .await;
    if voted.is_ok() {
        crate::stats::event(
            &app.state::<AppState>(),
            crate::stats::Area::Servers,
            "voted",
        );
    }
    voted
}

/// A page of the endless list: `filter` one part or all of them, or
/// `shorts_only` the Shorts alone; `before` the cursor the page before ended
/// with.
#[tauri::command]
pub async fn feed_page<R: Runtime>(
    app: AppHandle<R>,
    filter: Option<crate::storage::models::FeedBlock>,
    shorts_only: Option<bool>,
    before: Option<String>,
) -> FeedResult<FeedPage> {
    let (languages, settings) = feed_languages(&app)?;
    feed_service(&app)
        .page(
            languages,
            &settings,
            filter,
            shorts_only.unwrap_or(false),
            before.as_deref(),
        )
        .await
}

/// A whole patch note or news article; `original` asks for the source text
/// instead of the translation.
#[tauri::command]
pub async fn feed_note<R: Runtime>(
    app: AppHandle<R>,
    id: String,
    original: bool,
) -> FeedResult<NoteView> {
    let (languages, _) = feed_languages(&app)?;
    if !crate::feed::model::note_id(&id) {
        return Err(FeedProblem::NotFound);
    }
    // Our own articles are written in the interface's languages, never
    // translated by a machine.
    let lang = if id.starts_with("l-") {
        languages.interface
    } else if original {
        crate::feed::model::Lang::En
    } else {
        languages.notes
    };
    let root = app.state::<AppState>().data_root();
    let note = feed_service(&app).note(root.as_ref(), &id, lang).await?;
    // A patch note's id starts with `j-`, a news article's with `n-`.
    crate::stats::event(
        &app.state::<AppState>(),
        crate::stats::Area::Feed,
        if id.starts_with("j-") {
            "java_note"
        } else {
            "news"
        },
    );
    Ok(note)
}

/// Plays a video (`yt`) or stream (`twitch`) where the settings say: the
/// player window (made through the queue, never inline) or the browser.
#[tauri::command(async)]
pub fn feed_play<R: Runtime>(
    app: AppHandle<R>,
    kind: String,
    id: String,
    title: Option<String>,
) -> FeedResult<()> {
    // Also with the feed turned off: a mod's trailer in the catalog plays here too.
    let all = app.state::<AppState>().settings();
    let (languages, settings) = (Languages::of(all.language.as_str(), &all.feed), all.feed);
    let target = crate::feed::player::Target::parse(&kind, &id).ok_or(FeedProblem::BadInput)?;
    let feed = |word: &str| {
        crate::stats::event(&app.state::<AppState>(), crate::stats::Area::Feed, word);
    };
    feed(match &target {
        crate::feed::player::Target::Video(_) => "video",
        crate::feed::player::Target::Stream(_) => "stream",
    });
    feed(match settings.player {
        crate::storage::models::PlayerMode::Browser => "browser",
        crate::storage::models::PlayerMode::Window => "window",
    });
    match settings.player {
        crate::storage::models::PlayerMode::Browser => {
            if !crate::feed::player::open_in_browser(&app, target.browser_url().as_str()) {
                return Err(FeedProblem::Server);
            }
        }
        crate::storage::models::PlayerMode::Window => {
            crate::feed::player::show_player_window(
                &app,
                target.player_url(languages.interface),
                window_title(title, "Player"),
            );
        }
    }
    // A video played is shown dimmed in the feed after; a list that cannot
    // be written only loses that.
    if let crate::feed::player::Target::Video(video) = &target
        && let Ok(root) = feed_root(&app)
    {
        let _ = crate::feed::remember_watched(&root, video);
    }
    Ok(())
}

/// The videos the player played from the feed, oldest first.
#[tauri::command(async)]
pub fn feed_watched<R: Runtime>(app: AppHandle<R>) -> Vec<String> {
    feed_root(&app)
        .map(|root| crate::feed::watched(&root))
        .unwrap_or_default()
}

/// Opens a link of the feed in the browser: only addresses the launcher may
/// open (external::check_allowed).
#[tauri::command(async)]
pub fn feed_open_link<R: Runtime>(app: AppHandle<R>, url: String) -> FeedResult<()> {
    if !crate::feed::model::link(&url) {
        return Err(FeedProblem::BadInput);
    }
    if crate::feed::player::open_in_browser(&app, &url) {
        crate::stats::event(&app.state::<AppState>(), crate::stats::Area::Feed, "link");
        Ok(())
    } else {
        Err(FeedProblem::Server)
    }
}

/// Opens a link of our card or article `id` in the browser: any
/// https site on a public domain (`model::web_link`), and only a link that card
/// or article carries in the copies kept on disk.
#[tauri::command(async)]
pub fn feed_open_our_link<R: Runtime>(
    app: AppHandle<R>,
    id: String,
    url: String,
) -> FeedResult<()> {
    if !id.starts_with("l-")
        || !crate::feed::model::note_id(&id)
        || !crate::feed::model::web_link(&url)
    {
        return Err(FeedProblem::BadInput);
    }
    let (languages, _) = feed_languages(&app)?;
    let root = feed_root(&app)?;
    let feed = crate::feed::cached_feed(&root, languages.interface);
    let card = feed
        .as_ref()
        .and_then(|feed| feed.ours.iter().find(|card| card.id == id));
    let note = crate::feed::cached_note(&root, &id, languages.interface);
    if !crate::feed::model::our_link(card, note.as_ref(), &url) {
        return Err(FeedProblem::BadInput);
    }
    if crate::feed::player::open_web_link(&app, &url) {
        crate::stats::event(&app.state::<AppState>(), crate::stats::Area::Feed, "link");
        Ok(())
    } else {
        Err(FeedProblem::Server)
    }
}

/// The YouTube channels the player added to the feed.
#[tauri::command(async)]
pub fn feed_channels<R: Runtime>(app: AppHandle<R>) -> Vec<OwnChannel> {
    feed_root(&app)
        .map(|root| crate::feed::own_channels(&root))
        .unwrap_or_default()
}

/// Looks a channel up by its link, @handle or id and adds it; the list after.
#[tauri::command]
pub async fn feed_add_channel<R: Runtime>(
    app: AppHandle<R>,
    input: String,
) -> FeedResult<Vec<OwnChannel>> {
    if input.len() > crate::feed::MAX_CHANNEL_INPUT * 4 {
        return Err(FeedProblem::BadInput);
    }
    let root = feed_root(&app)?;
    let channels = feed_service(&app).add_channel(&root, &input).await?;
    crate::stats::event(
        &app.state::<AppState>(),
        crate::stats::Area::Feed,
        "channel_added",
    );
    Ok(channels)
}

/// Removes one of the player's channels; the list after.
#[tauri::command(async)]
pub fn feed_remove_channel<R: Runtime>(
    app: AppHandle<R>,
    channel_id: String,
) -> FeedResult<Vec<OwnChannel>> {
    if !crate::feed::model::channel_id(&channel_id) {
        return Err(FeedProblem::BadInput);
    }
    crate::feed::remove_own_channel(&feed_root(&app)?, &channel_id)
}

/// The newest videos of the player's own channels.
#[tauri::command]
pub async fn feed_own_videos<R: Runtime>(app: AppHandle<R>) -> FeedResult<Vec<Video>> {
    feed_languages(&app)?;
    let root = feed_root(&app)?;
    feed_service(&app).own_videos(&root).await
}

/// The Twitch channels the player added to the feed.
#[tauri::command(async)]
pub fn feed_streamers<R: Runtime>(app: AppHandle<R>) -> Vec<OwnStreamer> {
    feed_root(&app)
        .map(|root| crate::feed::own_streamers(&root))
        .unwrap_or_default()
}

/// Looks a Twitch channel up by its link or login and adds it; the list after.
#[tauri::command]
pub async fn feed_add_streamer<R: Runtime>(
    app: AppHandle<R>,
    input: String,
) -> FeedResult<Vec<OwnStreamer>> {
    if input.len() > crate::feed::MAX_CHANNEL_INPUT * 4 {
        return Err(FeedProblem::BadInput);
    }
    let root = feed_root(&app)?;
    let streamers = feed_service(&app).add_streamer(&root, &input).await?;
    crate::stats::event(
        &app.state::<AppState>(),
        crate::stats::Area::Feed,
        "streamer_added",
    );
    Ok(streamers)
}

/// Removes one of the player's Twitch channels; the list after.
#[tauri::command(async)]
pub fn feed_remove_streamer<R: Runtime>(
    app: AppHandle<R>,
    login: String,
) -> FeedResult<Vec<OwnStreamer>> {
    if !crate::feed::model::twitch_login(&login) {
        return Err(FeedProblem::BadInput);
    }
    crate::feed::remove_own_streamer(&feed_root(&app)?, &login)
}

/// The live streams of the player's own Twitch channels.
#[tauri::command]
pub async fn feed_own_streams<R: Runtime>(app: AppHandle<R>) -> FeedResult<Vec<Stream>> {
    feed_languages(&app)?;
    let root = feed_root(&app)?;
    feed_service(&app).own_streams(&root).await
}

/// The channels the player hid from the feed and the ones they put first.
#[tauri::command(async)]
pub fn feed_marks<R: Runtime>(app: AppHandle<R>) -> crate::feed::FeedMarks {
    feed_root(&app)
        .map(|root| crate::feed::marks(&root))
        .unwrap_or_default()
}

/// Puts a channel (`youtube` or `twitch`) on a list (`hidden` or
/// `favorite`), or with no list takes it off both; the marks after.
#[tauri::command(async)]
pub fn feed_mark<R: Runtime>(
    app: AppHandle<R>,
    kind: String,
    id: String,
    name: String,
    list: Option<String>,
) -> FeedResult<crate::feed::FeedMarks> {
    let kind = crate::feed::model::MarkKind::parse(&kind).ok_or(FeedProblem::BadInput)?;
    if !kind.id(&id) || name.len() > crate::feed::MAX_CHANNEL_INPUT * 4 {
        return Err(FeedProblem::BadInput);
    }
    let name = crate::feed::model::mark_name(&name).unwrap_or_else(|| id.clone());
    let list = match list.as_deref() {
        None => None,
        Some(list) => Some(crate::feed::MarkList::parse(list).ok_or(FeedProblem::BadInput)?),
    };
    let channel = crate::feed::model::ChannelMark { kind, id, name };
    crate::feed::mark(&feed_root(&app)?, channel, list)
}

/// The newest videos and live streams of the favourite channels.
#[tauri::command]
pub async fn feed_favorites<R: Runtime>(
    app: AppHandle<R>,
) -> FeedResult<crate::feed::FavoriteFeed> {
    feed_languages(&app)?;
    let root = feed_root(&app)?;
    feed_service(&app).favorites(&root).await
}

// ----- worlds with friends -----

fn worlds<R: Runtime>(app: &AppHandle<R>) -> Arc<crate::worlds::app::Worlds> {
    Arc::clone(&app.state::<Arc<crate::worlds::app::Worlds>>())
}

/// A room's page: the room and its members.
#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct WorldsRoomPage {
    pub room: crate::worlds::service::Room,
    pub members: Vec<crate::worlds::service::Member>,
}

/// The installation a room plays and whether it is installed.
#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct WorldsInstance {
    pub instance_id: crate::storage::paths::InstanceId,
    pub ready: bool,
    /// The room's mods wait for the player's word: nothing was installed.
    pub consent: Option<crate::worlds::pack::RoomConsent>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct WorldsCreatePayload {
    pub name: String,
    #[serde(default)]
    pub description: String,
    pub minecraft: String,
    #[serde(default)]
    pub settings: crate::worlds::properties::WorldSettings,
    /// An installation with a mod loader whose mods the world takes (W12).
    #[serde(default)]
    pub instance_id: Option<crate::storage::paths::InstanceId>,
}

/// An update of a world's mods (W12): what [`worlds_update_preview`] showed,
/// and the host's answer to each changed setting.
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct WorldsUpdatePayload {
    pub room: String,
    pub world: crate::storage::paths::WorldId,
    pub instance_id: crate::storage::paths::InstanceId,
    pub fingerprint: String,
    #[serde(default)]
    pub choices: std::collections::HashMap<String, crate::worlds::update::Keep>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct WorldsRoomPayload {
    pub room: String,
    /// Guest's own installation when joining a single-player room opened with
    /// manual/custom mods (no room pack published).
    #[serde(default)]
    pub instance_id: Option<crate::storage::paths::InstanceId>,
}

/// What this computer does for a room now.
#[tauri::command]
pub fn worlds_state<R: Runtime>(app: AppHandle<R>) -> crate::worlds::app::WorldsView {
    worlds(&app).view()
}

/// The connection check of a room: our relays with where they stand and this
/// computer's time to each, the guest's tunnel and what the network allows.
/// `again` measures the times anew ("Check again"), at most every 15 s.
#[tauri::command]
pub async fn worlds_connection<R: Runtime>(
    app: AppHandle<R>,
    again: bool,
) -> crate::worlds::app::Connection {
    worlds(&app).connection(again).await
}

/// The Minecraft versions a world can be made for, newest first; snapshots
/// and the versions of our own list too when the player turned them
/// on.
#[tauri::command]
pub async fn worlds_versions<R: Runtime>(
    app: AppHandle<R>,
    snapshots: bool,
    special: Option<bool>,
) -> Vec<crate::worlds::app::VersionChoice> {
    worlds(&app)
        .versions(snapshots, special.unwrap_or(false))
        .await
}

/// The worlds kept on this computer.
#[tauri::command]
pub async fn worlds_local<R: Runtime>(
    app: AppHandle<R>,
) -> LauncherResult<Vec<crate::worlds::app::LocalWorld>> {
    let worlds = worlds(&app);
    tauri::async_runtime::spawn_blocking(move || worlds.local())
        .await
        .map_err(|_| crate::error::LauncherError::internal("Couldn’t finish reading the worlds."))?
}

/// The rooms the launcher account is in.
#[tauri::command]
pub async fn worlds_rooms<R: Runtime>(
    app: AppHandle<R>,
) -> LauncherResult<Vec<crate::worlds::service::Room>> {
    Ok(worlds(&app).client.rooms().await?)
}

#[tauri::command]
pub async fn worlds_room<R: Runtime>(
    app: AppHandle<R>,
    room: String,
) -> LauncherResult<WorldsRoomPage> {
    let worlds = worlds(&app);
    let (found, members) = tokio::join!(worlds.client.room(&room), worlds.client.members(&room));
    Ok(WorldsRoomPage {
        room: found?,
        members: members?,
    })
}

/// What happened lately in the account's rooms, or in one of them. The
/// game's own advancements are named in `language` when an installation's
/// jar here knows them; others keep the title the host's launcher gave
///
#[tauri::command]
pub async fn worlds_activity<R: Runtime>(
    app: AppHandle<R>,
    room: Option<String>,
    language: Option<String>,
) -> LauncherResult<Vec<crate::worlds::service::Activity>> {
    let mut events = worlds(&app).client.activity(room.as_deref()).await?;
    let language = language.filter(|l| crate::advancements::valid_language(l));
    let Some(language) = language.filter(|_| events.iter().any(|e| e.advancement.is_some())) else {
        return Ok(events);
    };
    let state = app.state::<AppState>();
    let root = state.require_data_root()?;
    // A mod's advancement is named from the installation this computer plays
    // its room in; the game's ones from any installed game.
    let modded: std::collections::HashSet<&str> = events
        .iter()
        .filter(|e| {
            e.advancement
                .as_deref()
                .is_some_and(|id| !id.starts_with("minecraft:"))
        })
        .map(|e| e.room.as_str())
        .collect();
    let rooms: Vec<(String, crate::storage::paths::InstanceId)> = state
        .instance_ids()
        .into_iter()
        .filter_map(|id| state.instance(id))
        .filter_map(|i| {
            let room = i.world_room?;
            modded.contains(room.as_str()).then_some((room, i.id))
        })
        .take(ROOMS_NAMED)
        .collect();
    let (game, by_room) = tokio::task::spawn_blocking(move || {
        let game = crate::advancements::version_inputs(&root, None, None, None, &language)
            .and_then(|inputs| crate::advancements::titles(&inputs))
            .unwrap_or_default();
        let by_room: std::collections::HashMap<String, std::collections::BTreeMap<String, String>> =
            rooms
                .into_iter()
                .filter_map(|(room, id)| {
                    let game_dir = root.game_dir(id);
                    let mut inputs =
                        crate::advancements::inputs_for(&root, id, &game_dir, &language)?;
                    inputs.datapacks.clear();
                    Some((room, crate::advancements::titles(&inputs)?))
                })
                .collect();
        (game, by_room)
    })
    .await
    .unwrap_or_default();
    for event in &mut events {
        let Some(id) = event.advancement.as_deref() else {
            continue;
        };
        let known = by_room
            .get(&event.room)
            .and_then(|titles| titles.get(id))
            .or_else(|| game.get(id).filter(|_| id.starts_with("minecraft:")));
        if let Some(title) = known {
            event.title = Some(title.clone());
        }
    }
    Ok(events)
}

/// Rooms whose mods name a feed's advancements at most: each reads its
/// installation's mod jars once, then the catalog keeps them.
const ROOMS_NAMED: usize = 3;

/// A new world on this computer and its room; none while it waits for mods the catalog
/// is looking for (`waiting` of the state).
#[tauri::command]
pub async fn worlds_create<R: Runtime>(
    app: AppHandle<R>,
    mods: State<'_, Arc<crate::mods::Mods>>,
    payload: WorldsCreatePayload,
) -> LauncherResult<Option<crate::worlds::service::Room>> {
    let result = worlds(&app)
        .make(
            &app.state::<AppState>(),
            &mods,
            crate::worlds::waiting::NewWorld::Create {
                name: payload.name,
                description: payload.description,
                minecraft: payload.minecraft,
                settings: payload.settings,
                from: payload.instance_id,
            },
        )
        .await;
    // One that waits is counted once it is made.
    if !matches!(result, Ok(None)) {
        count_world(&app.state::<AppState>(), &result, "created");
    }
    result
}

/// Calls off a world waiting for its mods, or puts away one that was not made.
#[tauri::command]
pub async fn worlds_waiting_drop<R: Runtime>(app: AppHandle<R>, id: String) {
    worlds(&app).forget_waiting(&id);
}

/// "Pass the mod": sends the mods nobody has, of a waiting world (`id`) or of the game
/// that runs now, to the player's friends with the world.
#[tauri::command]
pub async fn worlds_pass_mods<R: Runtime>(
    app: AppHandle<R>,
    mods: State<'_, Arc<crate::mods::Mods>>,
    id: Option<String>,
) -> LauncherResult<()> {
    worlds(&app).pass_mods(&app, &mods, id.as_deref()).await
}

/// What kept this computer from a world, as a word of the statistics.
fn busy_with(error: &LauncherError) -> &'static str {
    let said = error
        .safe_details
        .as_ref()
        .and_then(|d| d.get(crate::worlds::app::BUSY_WITH))
        .map(ToString::to_string);
    crate::stats::usage::WORLD_BUSY
        .into_iter()
        .find(|word| said.as_deref() == Some(*word))
        .unwrap_or("other")
}

/// A world created, hosted or joined, or the code of why not (stage
/// 3); never which world.
fn count_world<T>(state: &AppState, result: &LauncherResult<T>, done: &str) {
    match result {
        Ok(_) => crate::stats::event(state, crate::stats::Area::World, done),
        Err(error) if error.code != crate::error::ErrorCode::OperationCancelled => {
            crate::stats::note(
                state,
                &crate::stats::Note::Error {
                    section: crate::stats::Section::Worlds,
                    code: error.code,
                },
            );
            if error.code == crate::error::ErrorCode::AppBusy {
                crate::stats::event(state, crate::stats::Area::WorldBusy, busy_with(error));
            }
        }
        Err(_) => {}
    }
}

/// What updating a world's mods from an installation would change (W12).
#[tauri::command]
pub async fn worlds_update_preview<R: Runtime>(
    app: AppHandle<R>,
    mods: State<'_, Arc<crate::mods::Mods>>,
    world: crate::storage::paths::WorldId,
    instance_id: crate::storage::paths::InstanceId,
) -> LauncherResult<crate::worlds::update::Preview> {
    worlds(&app)
        .update_preview(&app.state::<AppState>(), &mods, world, instance_id)
        .await
}

/// Updates a stopped world's mods: backed up, tried on a copy, then kept
/// with the way back (W12).
#[tauri::command]
pub async fn worlds_update<R: Runtime>(
    app: AppHandle<R>,
    mods: State<'_, Arc<crate::mods::Mods>>,
    payload: WorldsUpdatePayload,
) -> LauncherResult<()> {
    worlds(&app)
        .update(
            &app.state::<AppState>(),
            &mods,
            &payload.room,
            payload.world,
            payload.instance_id,
            &payload.fingerprint,
            payload.choices,
        )
        .await
}

/// The player's installations for a world with mods (W12): the ones it can be
/// made from, and the others with the reason.
#[tauri::command]
pub fn worlds_mod_sources<R: Runtime>(app: AppHandle<R>) -> crate::worlds::app::ModSources {
    crate::worlds::app::mod_sources(&app.state::<AppState>())
}

/// The rooms whose world opening is told in a notification.
#[tauri::command]
pub fn worlds_watched<R: Runtime>(app: AppHandle<R>) -> Vec<String> {
    app.state::<AppState>().settings().worlds_watch
}

/// Tells, or stops telling, when a room's world opens; the rooms watched after.
#[tauri::command]
pub fn worlds_watch<R: Runtime>(
    app: AppHandle<R>,
    room: String,
    on: bool,
) -> LauncherResult<Vec<String>> {
    let state = app.state::<AppState>();
    let next = crate::worlds::watch::with_watch(&state.settings().worlds_watch, &room, on)?;
    state.edit_settings(|s| s.worlds_watch = next.clone())?;
    Ok(next)
}

/// The player accepted the Minecraft EULA for a world.
#[tauri::command]
pub fn worlds_accept_eula<R: Runtime>(
    app: AppHandle<R>,
    world: crate::storage::paths::WorldId,
) -> LauncherResult<crate::worlds::app::LocalWorld> {
    worlds(&app).accept_eula(world)
}

/// The installations whose single-player worlds can be brought in.
#[tauri::command]
pub async fn worlds_importable<R: Runtime>(
    app: AppHandle<R>,
) -> LauncherResult<Vec<crate::worlds::safety::Importable>> {
    tauri::async_runtime::spawn_blocking(move || worlds(&app).importable(&app.state::<AppState>()))
        .await
        .map_err(|_| crate::error::LauncherError::internal("Couldn’t finish reading the worlds."))?
}

/// A save seen from above as a `data:image/png` URL; none when it shows too
/// little.
#[tauri::command]
pub async fn worlds_map<R: Runtime>(
    app: AppHandle<R>,
    of: crate::worlds::app::MapOf,
) -> LauncherResult<Option<String>> {
    tauri::async_runtime::spawn_blocking(move || worlds(&app).map(&app.state::<AppState>(), &of))
        .await
        .map_err(|_| crate::error::LauncherError::internal("The map stopped rendering."))?
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct WorldsImportPayload {
    pub instance_id: crate::storage::paths::InstanceId,
    pub save: String,
    pub name: String,
    pub description: String,
}

/// A new world from a copy of a single-player world, and its room; none while it waits for
/// its mods, as a created one.
#[tauri::command]
pub async fn worlds_import<R: Runtime>(
    app: AppHandle<R>,
    mods: State<'_, Arc<crate::mods::Mods>>,
    payload: WorldsImportPayload,
) -> LauncherResult<Option<crate::worlds::service::Room>> {
    worlds(&app)
        .make(
            &app.state::<AppState>(),
            &mods,
            crate::worlds::waiting::NewWorld::Import {
                instance: payload.instance_id,
                save: payload.save,
                name: payload.name,
                description: payload.description,
            },
        )
        .await
}

/// The mods of a world on this computer, by name, for its room page.
#[tauri::command]
pub async fn worlds_world_mods<R: Runtime>(
    app: AppHandle<R>,
    world: crate::storage::paths::WorldId,
) -> LauncherResult<Vec<crate::worlds::pack::WorldMod>> {
    let worlds = worlds(&app);
    tauri::async_runtime::spawn_blocking(move || worlds.world_mods(world))
        .await
        .map_err(|_| {
            crate::error::LauncherError::internal("Couldn’t finish reading the world’s mods.")
        })?
}

/// A world's backups, newest first.
#[tauri::command]
pub async fn worlds_backups<R: Runtime>(
    app: AppHandle<R>,
    world: crate::storage::paths::WorldId,
) -> LauncherResult<Vec<crate::backup::store::SnapshotInfo>> {
    let worlds = worlds(&app);
    tauri::async_runtime::spawn_blocking(move || worlds.backups(world))
        .await
        .map_err(|_| {
            crate::error::LauncherError::internal("Couldn’t finish reading the backups.")
        })?
}

/// Backs up a stopped world now.
#[tauri::command]
pub async fn worlds_back_up<R: Runtime>(
    app: AppHandle<R>,
    world: crate::storage::paths::WorldId,
) -> LauncherResult<crate::backup::store::SnapshotInfo> {
    worlds(&app).back_up(world).await
}

/// Puts a backup in place of a stopped world; the world is backed up first.
#[tauri::command]
pub async fn worlds_restore<R: Runtime>(
    app: AppHandle<R>,
    world: crate::storage::paths::WorldId,
    backup: String,
) -> LauncherResult<()> {
    worlds(&app).restore(world, backup).await
}

/// Turns a server-only mod of a stopped world off on its server, or on again
///
#[tauri::command]
pub async fn worlds_server_mod<R: Runtime>(
    app: AppHandle<R>,
    world: crate::storage::paths::WorldId,
    name: String,
    on: bool,
) -> LauncherResult<()> {
    if name.is_empty() || name.len() > 200 {
        return Err(crate::error::LauncherError::invalid_input("Mod name"));
    }
    worlds(&app).server_mod(world, name, on).await
}

/// What the server pack window shows.
#[tauri::command]
pub async fn server_pack_preview<R: Runtime>(
    app: AppHandle<R>,
    source: crate::worlds::server_pack::run::Source,
) -> LauncherResult<crate::worlds::server_pack::run::Preview> {
    let state = app.state::<AppState>();
    worlds(&app)
        .server_pack_preview(&state, &mods(&app), source)
        .await
}

#[derive(Debug, Clone, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct ServerPackPayload {
    pub request: crate::worlds::server_pack::run::Request,
    /// A folder rather than a zip.
    #[serde(default)]
    pub folder: bool,
    /// The last pack's target, to make it again there without a dialog.
    #[serde(default)]
    pub again: Option<String>,
    pub title: Option<String>,
}

/// What a server pack export did.
#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ServerPackResult {
    /// False when the player closed the dialog.
    pub saved: bool,
    /// The file's or folder's name (not its path).
    pub file_name: Option<String>,
    /// Makes the pack again at the same place.
    pub again: Option<String>,
    pub made: Option<crate::worlds::server_pack::run::Made>,
}

/// Where the server pack window hears how far the pack is.
pub const SERVER_PACK_EVENT: &str = "server-pack://stage";

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
struct ServerPackStage {
    stage: &'static str,
    downloaded_bytes: u64,
    total_bytes: u64,
}

/// Tells the window the bytes downloaded, at most four times a second.
struct ServerPackProgress<R: Runtime> {
    app: AppHandle<R>,
    last: std::sync::Mutex<Option<std::time::Instant>>,
}

impl<R: Runtime> crate::download::ProgressSink for ServerPackProgress<R> {
    fn progress(&self, progress: &crate::download::DownloadProgress) {
        use tauri::Emitter;
        let mut last = self
            .last
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner);
        if last.is_some_and(|at| at.elapsed() < std::time::Duration::from_millis(250)) {
            return;
        }
        *last = Some(std::time::Instant::now());
        let _ = self.app.emit(
            SERVER_PACK_EVENT,
            ServerPackStage {
                stage: "downloading",
                downloaded_bytes: progress.downloaded_bytes,
                total_bytes: progress.total_download_bytes,
            },
        );
    }
}

/// The cancel of the server pack being made.
static SERVER_PACK_CANCEL: std::sync::Mutex<Option<crate::download::CancelToken>> =
    std::sync::Mutex::new(None);

/// Stops the server pack being made.
#[tauri::command]
pub fn server_pack_cancel() {
    if let Some(cancel) = SERVER_PACK_CANCEL
        .lock()
        .unwrap_or_else(std::sync::PoisonError::into_inner)
        .as_ref()
    {
        cancel.cancel();
    }
}

/// A folder name not taken yet in `parent`: `name`, else «name (2)» and on.
fn free_folder(parent: &std::path::Path, name: &str) -> Option<std::path::PathBuf> {
    (1..100)
        .map(|n| {
            if n == 1 {
                parent.join(name)
            } else {
                parent.join(format!("{name} ({n})"))
            }
        })
        .find(|p| std::fs::symlink_metadata(p).is_err())
}

/// Makes a server pack where the player chooses: a zip, or a new
/// folder in the chosen one, then checks it.
#[tauri::command]
pub async fn server_pack_export<R: Runtime>(
    app: AppHandle<R>,
    payload: ServerPackPayload,
) -> LauncherResult<ServerPackResult> {
    use crate::worlds::server_pack::run::{self, Target};
    use tauri::Emitter;
    use tauri_plugin_dialog::DialogExt;
    let state = app.state::<AppState>();
    let target = match &payload.again {
        Some(id) => Some(run::remembered(id).ok_or_else(|| {
            crate::error::LauncherError::invalid_input("Choose where to save the server again.")
        })?),
        None => {
            let name = match payload.request.source {
                run::Source::Instance(id) => state
                    .instance(id)
                    .map(|i| i.display_name)
                    .unwrap_or_default(),
                run::Source::World(id) => {
                    let root = state.require_data_root()?;
                    crate::worlds::world::load(&root, id)?.name
                }
            };
            let base = run::file_name(&name);
            let handle = app.clone();
            let title = window_title(payload.title.clone(), "Export as a server");
            let folder = payload.folder;
            let zip_label = crate::i18n::t(state.settings().language.as_str(), "dialogs.filterZip");
            let picked = tauri::async_runtime::spawn_blocking(move || {
                let dialog = handle.dialog().file().set_title(title);
                if folder {
                    pick_folder(dialog)
                } else {
                    dialog
                        .set_file_name(format!("{base}.zip"))
                        .add_filter(zip_label, &["zip"])
                        .blocking_save_file()
                }
            })
            .await
            .map_err(|_| crate::error::LauncherError::internal("Couldn’t open the save window."))?;
            match picked {
                None => None,
                Some(picked) => {
                    let path = picked.into_path().map_err(|_| {
                        crate::error::LauncherError::invalid_input(
                            "You can’t export to this location.",
                        )
                    })?;
                    Some(if folder {
                        Target::Folder(free_folder(&path, &run::file_name(&name)).ok_or_else(
                            || {
                                crate::error::LauncherError::invalid_input(
                                    "This folder already has too many server packs.",
                                )
                            },
                        )?)
                    } else {
                        Target::Zip(path)
                    })
                }
            }
        }
    };
    let Some(target) = target else {
        return Ok(ServerPackResult {
            saved: false,
            file_name: None,
            again: None,
            made: None,
        });
    };
    let from_world = matches!(payload.request.source, run::Source::World(_));
    let again = payload.again.is_some();
    let cancel = crate::download::CancelToken::new();
    *SERVER_PACK_CANCEL
        .lock()
        .unwrap_or_else(std::sync::PoisonError::into_inner) = Some(cancel.clone());
    let sink = ServerPackProgress {
        app: app.clone(),
        last: std::sync::Mutex::new(None),
    };
    let stage_app = app.clone();
    let on_stage: Arc<dyn Fn(&'static str) + Send + Sync> = Arc::new(move |stage| {
        let _ = stage_app.emit(
            SERVER_PACK_EVENT,
            ServerPackStage {
                stage,
                downloaded_bytes: 0,
                total_bytes: 0,
            },
        );
    });
    let made = worlds(&app)
        .server_pack(
            &state,
            &mods(&app),
            payload.request,
            target.clone(),
            &cancel,
            &sink,
            on_stage,
        )
        .await;
    SERVER_PACK_CANCEL
        .lock()
        .unwrap_or_else(std::sync::PoisonError::into_inner)
        .take();
    let made = made?;
    {
        use crate::stats::{ServerPackStep as Step, server_pack as count};
        use crate::worlds::server_pack::run::CheckResult;
        count(
            &state,
            if matches!(target, Target::Folder(_)) {
                Step::Folder
            } else {
                Step::Zip
            },
        );
        count(
            &state,
            match made.loader {
                None => Step::Vanilla,
                Some(crate::loader::LoaderKind::Fabric) => Step::Fabric,
                Some(crate::loader::LoaderKind::Quilt) => Step::Quilt,
                Some(crate::loader::LoaderKind::NeoForge) => Step::NeoForge,
                Some(_) => Step::Forge,
            },
        );
        if from_world {
            count(&state, Step::World);
        }
        if again {
            count(&state, Step::Again);
        }
        count(
            &state,
            match &made.check {
                None => Step::Unchecked,
                Some(CheckResult::Started { .. }) => Step::Started,
                Some(CheckResult::Failed { .. }) => Step::Failed,
            },
        );
    }
    let file_name = match &target {
        Target::Zip(path) | Target::Folder(path) => {
            path.file_name().map(|n| n.to_string_lossy().into_owned())
        }
    };
    Ok(ServerPackResult {
        saved: true,
        file_name,
        again: Some(run::remember(target)),
        made: Some(made),
    })
}

/// Saves a stopped world as a zip where the player chooses.
#[tauri::command]
pub async fn worlds_export<R: Runtime>(
    app: AppHandle<R>,
    world: crate::storage::paths::WorldId,
    title: Option<String>,
    share: Option<bool>,
) -> LauncherResult<ExportResult> {
    let worlds = worlds(&app);
    let name = {
        let root = app.state::<AppState>().require_data_root()?;
        crate::worlds::world::load(&root, world)?.name
    };
    let language = app.state::<AppState>().settings().language;
    let title = window_title(title, "Export the world");
    let target = crate::file_dialog::save_or_share(
        &app,
        title,
        export_file_name(&name),
        zip_filter(language.as_str()),
        share.unwrap_or(false),
    )
    .await
    .map_err(export_location)?;
    let Some(target) = target else {
        return Ok(ExportResult {
            saved: false,
            file_name: None,
        });
    };
    worlds.export(world, target.path().to_path_buf()).await?;
    let file_name = target.finish().await.map_err(export_location)?;
    Ok(ExportResult {
        saved: true,
        file_name,
    })
}

/// Removes, bans or unbans a member.
#[tauri::command]
pub async fn worlds_moderate<R: Runtime>(
    app: AppHandle<R>,
    room: String,
    account: String,
    action: String,
) -> LauncherResult<()> {
    Ok(worlds(&app)
        .client
        .moderate(&room, &account, &action)
        .await?)
}

/// Leaves a room the account is a member of.
#[tauri::command]
pub async fn worlds_leave_room<R: Runtime>(app: AppHandle<R>, room: String) -> LauncherResult<()> {
    Ok(worlds(&app).client.leave(&room).await?)
}

/// Renames or describes a room (its managers and owner), if `revision` is
/// still the current one.
#[tauri::command]
pub async fn worlds_update_room<R: Runtime>(
    app: AppHandle<R>,
    room: String,
    revision: i64,
    name: String,
    description: String,
) -> LauncherResult<crate::worlds::service::Room> {
    Ok(worlds(&app)
        .client
        .update_room(&room, revision, &name, &description)
        .await?)
}

/// The owner shows the room's FTB Quests to its members, or keeps them to the
/// host's launcher: the service drops what it kept of them.
#[tauri::command]
pub async fn worlds_share_quests<R: Runtime>(
    app: AppHandle<R>,
    room: String,
    shared: bool,
) -> LauncherResult<()> {
    Ok(worlds(&app).client.share_quests(&room, shared).await?)
}

/// Sets or takes away a room's picture (its managers).
#[tauri::command]
pub async fn worlds_set_icon<R: Runtime>(
    app: AppHandle<R>,
    room: String,
    revision: i64,
    icon: Option<crate::worlds::service::RoomIcon>,
) -> LauncherResult<crate::worlds::service::Room> {
    Ok(worlds(&app)
        .client
        .set_room_icon(&room, revision, icon.as_ref())
        .await?)
}

/// Deletes a room for everyone, with its world and backups on this computer;
/// the world is kept as a zip in the deleted worlds' folder first.
#[tauri::command]
pub async fn worlds_delete_room<R: Runtime>(
    app: AppHandle<R>,
    room: String,
) -> LauncherResult<crate::worlds::app::DeletedRoom> {
    worlds(&app).delete_room(&room).await
}

/// Opens the folder of the deleted rooms' worlds.
#[tauri::command]
pub fn worlds_open_deleted<R: Runtime>(
    app: AppHandle<R>,
    state: State<'_, AppState>,
) -> LauncherResult<()> {
    use tauri_plugin_opener::OpenerExt;
    let root = state.require_data_root()?;
    let dir = root.deleted_worlds_dir();
    std::fs::create_dir_all(&dir)
        .map_err(|e| crate::error::LauncherError::from_io(&e, "Opening the folder"))?;
    app.opener()
        .open_path(dir.to_string_lossy(), None::<&str>)
        .map_err(|_| crate::error::LauncherError::internal("Couldn’t open the file manager."))
}

/// Changes a world's difficulty, game mode, PvP and players at once; applies
/// the next time it opens.
#[tauri::command(async)]
pub fn worlds_change_settings<R: Runtime>(
    app: AppHandle<R>,
    world: crate::storage::paths::WorldId,
    change: crate::worlds::app::SettingsChange,
) -> LauncherResult<crate::worlds::app::LocalWorld> {
    let worlds = worlds(&app);
    let before = worlds.keep_open(world);
    let changed = worlds.change_settings(world, change)?;
    let after = changed.settings.keep_open;
    if before.is_some_and(|was| was != after) {
        let step = if after {
            crate::stats::Duty::On
        } else {
            crate::stats::Duty::Off
        };
        crate::stats::duty(&app.state::<AppState>(), step);
        // Stands by for it, or stops, at once.
        crate::duty::nudge(&app);
    }
    Ok(changed)
}

/// Sets who of the room may use commands in a world kept here:
/// nobody, the owner, or the owner and the friends chosen by account. Applies
/// at once to the world open now.
#[tauri::command(async)]
pub fn worlds_set_commands<R: Runtime>(
    app: AppHandle<R>,
    world: crate::storage::paths::WorldId,
    commands: crate::worlds::ops::Commands,
) -> LauncherResult<crate::worlds::app::LocalWorld> {
    worlds(&app).set_commands(world, commands)
}

/// The console of the world hosted here for `room`: lines numbered above
/// `after`, or none when this computer does not host it.
#[tauri::command]
pub fn worlds_console<R: Runtime>(
    app: AppHandle<R>,
    room: String,
    after: u64,
) -> Option<crate::worlds::console::ConsoleLines> {
    worlds(&app).console(&room, after)
}

/// One command into the console of the world hosted here for `room`.
#[tauri::command]
pub fn worlds_console_send<R: Runtime>(
    app: AppHandle<R>,
    room: String,
    command: String,
) -> LauncherResult<()> {
    worlds(&app).console_command(&room, &command)
}

/// Shows a world kept here in the file manager: its save, or its folder
/// before the first game.
#[tauri::command(async)]
pub fn worlds_open_folder<R: Runtime>(
    app: AppHandle<R>,
    state: State<'_, AppState>,
    world: crate::storage::paths::WorldId,
) -> LauncherResult<Option<FolderFallback>> {
    let root = state.require_data_root()?;
    let record = crate::worlds::world::load(&root, world)?;
    // The server may write in its folder: never through a link it left there.
    let played = crate::worlds::safety::played(&root, world);
    // A phone shows only a world's save to the file manager (LauncherDocumentsProvider):
    // before the first game there is none to show.
    if cfg!(target_os = "android") && !played {
        return Err(LauncherError::new(
            ErrorCode::InvalidInput,
            "This world hasn’t been played yet, so it has no files.",
        )
        .with_detail("worldsProblem", "no_files_yet".to_owned()));
    }
    let dir = if played {
        crate::worlds::safety::save_dir(&root, world)
    } else {
        root.world_dir(world)
    };
    if show_folder(&app, &dir, false)? {
        Ok(None)
    } else {
        Ok(Some(FolderFallback {
            instance_id: None,
            world_id: Some(world),
            target_name: record.name,
            folder: None,
            subpath: String::new(),
        }))
    }
}

/// A computer of the account, for the device list.
#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct WorldsDevice {
    pub id: String,
    pub name: String,
    pub created: i64,
    /// This computer.
    pub current: bool,
}

/// The account's computers for worlds, this one first.
#[tauri::command]
pub async fn worlds_devices<R: Runtime>(app: AppHandle<R>) -> LauncherResult<Vec<WorldsDevice>> {
    let (devices, current) = worlds(&app).client.devices().await?;
    let mut list: Vec<WorldsDevice> = devices
        .into_iter()
        .map(|d| WorldsDevice {
            current: current.as_deref() == Some(d.id.as_str()),
            id: d.id,
            name: d.name,
            created: d.created,
        })
        .collect();
    list.sort_by_key(|d| !d.current);
    Ok(list)
}

/// Signs another computer out of worlds; the worlds it hosts close.
#[tauri::command]
pub async fn worlds_revoke_device<R: Runtime>(
    app: AppHandle<R>,
    device: String,
) -> LauncherResult<()> {
    Ok(worlds(&app).client.revoke_device(&device).await?)
}

/// A new invite code: valid for `hours` (1–168) and `uses` (1–10).
#[tauri::command]
pub async fn worlds_invite<R: Runtime>(
    app: AppHandle<R>,
    room: String,
    hours: u32,
    uses: u32,
) -> LauncherResult<crate::worlds::service::NewInvite> {
    if !(1..=168).contains(&hours) || !(1..=10).contains(&uses) {
        return Err(crate::worlds::service::Problem::Invalid.into());
    }
    Ok(worlds(&app)
        .client
        .create_invite(&room, hours, uses)
        .await?)
}

/// What an invite code leads to, before joining.
#[tauri::command]
pub async fn worlds_preview<R: Runtime>(
    app: AppHandle<R>,
    code: String,
) -> LauncherResult<crate::worlds::service::Preview> {
    if code.len() > 512 {
        return Err(crate::worlds::service::Problem::InviteInvalid.into());
    }
    Ok(worlds(&app).client.preview(&code).await?)
}

/// Becomes a member of the room an invite code leads to.
#[tauri::command]
pub async fn worlds_redeem<R: Runtime>(
    app: AppHandle<R>,
    code: String,
) -> LauncherResult<crate::worlds::service::Room> {
    if code.len() > 512 {
        return Err(crate::worlds::service::Problem::InviteInvalid.into());
    }
    Ok(worlds(&app).client.redeem(&code).await?)
}

/// Hosts a room from its world on this computer; returns once friends can
/// join. Stages and download progress come in `worlds://state`. A world with
/// mods publishes its room pack to the catalog first, as this account.
#[tauri::command]
pub async fn worlds_host<R: Runtime>(app: AppHandle<R>, room: String) -> LauncherResult<()> {
    host_room(&app, &room).await
}

/// Hosts `room` as the player's press of "Open" does; also a world kept
/// open that started again after its server crashed.
pub(crate) async fn host_room<R: Runtime>(app: &AppHandle<R>, room: &str) -> LauncherResult<()> {
    let publish = room_publisher(app);
    let result = worlds(app)
        .host(&app.state::<AppState>(), room, publish)
        .await;
    count_world(&app.state::<AppState>(), &result, "hosted");
    result
}

/// Publishes a world's room pack to the catalog as this account, never shown
/// there.
fn room_publisher<R: Runtime>(app: &AppHandle<R>) -> crate::worlds::pack::PublishRoom {
    let (mods, handle) = (mods(app), app.clone());
    Box::new(move |archive, project| {
        Box::pin(async move {
            crate::mods::online(&handle.state::<AppState>())?;
            let cancel = crate::download::CancelToken::new();
            mods.client
                .publish(
                    &handle,
                    &archive,
                    project.as_deref(),
                    true,
                    &cancel,
                    &|_, _| {},
                )
                .await
        })
    })
}

/// Stops hosting; the world is saved.
#[tauri::command]
pub async fn worlds_stop_hosting<R: Runtime>(app: AppHandle<R>) {
    worlds(&app).stop_hosting().await;
}

/// Opens the world the player's game plays for the room's members:
/// saved, backed up, then the tunnel in front of the game; the room's ID. A
/// game with mods publishes its room pack to the catalog first, as this
/// account, when its mods changed.
#[tauri::command]
pub async fn worlds_solo_open<R: Runtime>(
    app: AppHandle<R>,
    manual_mods: Option<bool>,
) -> LauncherResult<String> {
    let publish = room_publisher(&app);
    let result = worlds(&app)
        .solo_open(
            &app.state::<AppState>(),
            &mods(&app),
            publish,
            manual_mods.unwrap_or(false),
        )
        .await;
    // Openings are counted with their own counter; failures as errors.
    if result.is_err() {
        count_world(&app.state::<AppState>(), &result, "");
    }
    result
}

/// Closes the player's own world for friends; its guests are disconnected.
#[tauri::command]
pub async fn worlds_solo_close<R: Runtime>(app: AppHandle<R>) {
    worlds(&app).solo_close().await;
}

/// Starts a stopped-world host handoff from the current room owner to `target_account`.
#[tauri::command]
pub async fn worlds_handoff_start<R: Runtime>(
    app: AppHandle<R>,
    room: String,
    target_account: String,
) -> LauncherResult<crate::worlds::service::HandoffSummary> {
    worlds(&app)
        .handoff_start(&app.state::<AppState>(), &room, &target_account)
        .await
}

/// Accepts an offered stopped-world host handoff, downloads and verifies all
/// world files, and commits ownership on worlds.lapi.sh.
#[tauri::command]
pub async fn worlds_handoff_accept<R: Runtime>(
    app: AppHandle<R>,
    room: String,
    handoff: String,
) -> LauncherResult<crate::worlds::app::LocalWorld> {
    worlds(&app)
        .handoff_accept(&app.state::<AppState>(), &mods(&app), &room, &handoff)
        .await
}

/// Cancels an active stopped-world host handoff (either side).
#[tauri::command]
pub async fn worlds_handoff_cancel<R: Runtime>(
    app: AppHandle<R>,
    room: String,
    handoff: String,
) -> LauncherResult<()> {
    worlds(&app).handoff_cancel(&room, &handoff).await
}

/// Current local stopped-world host handoff progress, if any.
#[tauri::command]
pub fn worlds_handoff_state<R: Runtime>(
    app: AppHandle<R>,
) -> Option<crate::worlds::handoff::HandoffStatus> {
    worlds(&app).handoff_state()
}

/// A computer's sign-in code this phone was opened with (stage 6), asked once;
/// None on a computer and when there was none.
#[tauri::command]
pub async fn phone_link_code() -> Option<String> {
    crate::launch::wanted_link().await
}

/// Which computer a code asks for, for the phone's confirmation screen (stage 6).
#[tauri::command]
pub async fn launcher_account_computer_look<R: Runtime>(
    app: AppHandle<R>,
    code: String,
) -> Result<crate::launcher_account::ComputerAsking, crate::launcher_account::AccountProblem> {
    let account = Arc::clone(&app.state::<Arc<crate::launcher_account::LauncherAccount>>());
    account
        .computer_asking(&app.state::<AppState>(), &code)
        .await
}

/// The player's press on that screen: sign the computer in, or "Not me".
#[tauri::command]
pub async fn launcher_account_computer_decide<R: Runtime>(
    app: AppHandle<R>,
    code: String,
    approve: bool,
    anyway: Option<bool>,
) -> Result<(), crate::launcher_account::AccountProblem> {
    let account = Arc::clone(&app.state::<Arc<crate::launcher_account::LauncherAccount>>());
    account
        .decide_computer(
            &app.state::<AppState>(),
            &code,
            approve,
            anyway.unwrap_or(false),
        )
        .await
}

/// The launcher's tab the game screen asked for when it brought the launcher back
/// (stage 15: "Invite friends" in the game's menus opens `worlds`), asked once; None
/// on a computer and when nothing was asked.
#[tauri::command]
pub async fn phone_wanted_screen() -> Option<&'static str> {
    crate::launch::wanted_screen().await
}

/// Brings the game screen back to the front after the launcher did what one of its link
/// windows asked (adding a pack or a mod from the phone:),
/// only while a game runs; false on a computer and when no game screen is there.
#[tauri::command]
pub async fn phone_back_to_game<R: Runtime>(app: AppHandle<R>) -> bool {
    if app.state::<AppState>().current_run().is_none() {
        return false;
    }
    crate::launch::back_to_game().await
}

/// Joins a hosted room as a guest.
#[tauri::command]
pub async fn worlds_join<R: Runtime>(app: AppHandle<R>, room: String) -> LauncherResult<()> {
    let result = worlds(&app).join(&app.state::<AppState>(), &room).await;
    count_world(&app.state::<AppState>(), &result, "joined");
    result
}

/// Joins a world kept open that sleeps: wakes it, waits until its
/// host opens it, then joins as [`worlds_join`].
#[tauri::command]
pub async fn worlds_wake_join<R: Runtime>(app: AppHandle<R>, room: String) -> LauncherResult<()> {
    crate::duty::wake_and_wait(&app, &room).await?;
    worlds_join(app, room).await
}

/// Stops waiting for a sleeping world to wake.
#[tauri::command]
pub fn worlds_wake_cancel() {
    crate::duty::cancel_wake();
}

/// Leaves the room this computer is a guest in.
#[tauri::command]
pub async fn worlds_disconnect<R: Runtime>(app: AppHandle<R>) {
    worlds(&app).disconnect().await;
}

/// Stops getting a room ready.
#[tauri::command]
pub fn worlds_cancel<R: Runtime>(app: AppHandle<R>) {
    worlds(&app).cancel();
}

/// The host plays mods the catalog does not have: the guest joins with an installation
/// of their own.
fn host_mods_needed() -> LauncherError {
    LauncherError::invalid_input(
        "Choose one of your installations with the host’s mods to join this world.",
    )
}

/// Before the room's installation follows its host to another Minecraft version or
/// loader: work on its mods ends first, or nothing changes.
fn room_mods_idle<R: Runtime>(
    app: &AppHandle<R>,
    room: &str,
    version: &str,
    loader: Option<&crate::loader::LoaderChoice>,
) -> LauncherResult<()> {
    let state = app.state::<AppState>();
    let moved = state
        .instance_ids()
        .into_iter()
        .filter_map(|id| state.instance(id))
        .find(|i| i.world_room.as_deref() == Some(room))
        .filter(|i| i.version_id != version || i.loader.as_ref() != loader);
    match moved {
        Some(instance) => mods(app).content.ensure_idle(instance.id),
        None => Ok(()),
    }
}

/// The installation a room plays, made on first use. A guest of a world
/// with mods gets the room pack in it, once they agreed: `accept` is the
/// SHA-256 of the room pack they were shown.
#[tauri::command]
pub async fn worlds_instance<R: Runtime>(
    app: AppHandle<R>,
    room: String,
    accept: Option<String>,
) -> LauncherResult<WorldsInstance> {
    let worlds = worlds(&app);
    let found = worlds.client.room(&room).await?;
    let state = app.state::<AppState>();
    // The host's own world with mods: the installation runs its loader and
    // holds its client mods.
    let local = worlds.local_world_of(&found);
    if local.is_none()
        && let Some(pack) = found.guest_pack()
    {
        return room_pack_instance(&app, &found, pack, accept.as_deref()).await;
    }
    if local.is_none() && found.custom_mods {
        return Err(host_mods_needed());
    }
    let generation = local.as_ref().and_then(|w| w.pack.as_ref());
    room_mods_idle(
        &app,
        &found.id,
        &found.minecraft,
        generation.map(|p| &p.loader),
    )?;
    let instance = state.room_instance(
        &found.id,
        &found.name,
        &found.minecraft,
        generation.map(|p| p.loader.clone()),
        generation.map_or(0, |p| u32::try_from(p.mods().count()).unwrap_or(u32::MAX)),
    )?;
    if local.is_none()
        && let Some(root) = state.data_root()
        && crate::mods::content::load_lock(&root, instance.id)
            .pack
            .is_some()
    {
        // The host opened the world without mods since: the room's pack goes.
        mods(&app).content.ensure_idle(instance.id)?;
        state.activity().ensure_instance_idle(instance.id)?;
        crate::mods::pending::clear(&root, instance.id);
        let id = instance.id;
        tauri::async_runtime::spawn_blocking(move || crate::mods::pack::take_out(&root, id))
            .await
            .map_err(|_| LauncherError::internal("A file check stopped unexpectedly."))??;
    }
    if let Some(world) = local.filter(|w| w.pack.is_some()) {
        worlds.place_client(&world, instance.id).await?;
    }
    Ok(WorldsInstance {
        instance_id: instance.id,
        ready: instance.health == crate::storage::models::InstallationHealth::Ready,
        consent: None,
    })
}

/// Whether everything the room plays is on this computer already: its
/// installation is installed for the room's Minecraft version and, for a
/// guest of a world with mods, holds the pack the room plays now or played
/// last. Download ahead shows done from it, not only after its own press.
#[tauri::command]
pub async fn worlds_prepared<R: Runtime>(app: AppHandle<R>, room: String) -> LauncherResult<bool> {
    let worlds = worlds(&app);
    let found = worlds.client.room(&room).await?;
    if found.custom_mods {
        return Ok(false);
    }
    let state = app.state::<AppState>();
    let Some(instance) = state
        .instance_ids()
        .into_iter()
        .filter_map(|id| state.instance(id))
        .find(|i| i.world_room.as_deref() == Some(found.id.as_str()))
    else {
        return Ok(false);
    };
    if instance.health != crate::storage::models::InstallationHealth::Ready
        || instance.version_id != found.minecraft
    {
        return Ok(false);
    }
    if worlds.local_world_of(&found).is_some() {
        return Ok(true);
    }
    let Some(root) = state.data_root() else {
        return Ok(false);
    };
    let installed = crate::mods::content::load_lock(&root, instance.id).pack;
    Ok(match found.guest_pack() {
        Some(pack) => installed.is_some_and(|p| p.version_id == pack.version),
        None => installed.is_none() && instance.loader.is_none(),
    })
}

fn room_pack_changed() -> crate::error::LauncherError {
    crate::error::LauncherError::invalid_input(
        "The room’s mods have changed or aren’t ready yet. Try again in a moment.",
    )
}

/// A guest's room installation with the room pack in it (W12): the pack the
/// session names, checked against its SHA-256, the loader and Minecraft
/// version the room plays, and a loader the live test covers. Mods the
/// installation does not have yet wait for the player's word; then the pack
/// goes in as any catalog pack does, every file checked by SHA-256.
async fn room_pack_instance<R: Runtime>(
    app: &AppHandle<R>,
    room: &crate::worlds::service::Room,
    pack: &crate::worlds::service::SessionPack,
    accept: Option<&str>,
) -> LauncherResult<WorldsInstance> {
    use crate::mods::Catalog;
    let state = app.state::<AppState>();
    if !pack.valid() {
        return Err(room_pack_changed());
    }
    let mods = mods(app);
    let info = mods.client.pack(&pack.version, false).await?;
    if !info.ready() || info.archive.as_ref().map(|a| a.sha256.as_str()) != Some(&pack.sha256) {
        return Err(room_pack_changed());
    }
    let loader = info.loader_choice()?.ok_or_else(room_pack_changed)?;
    if info.game.as_deref() != Some(room.minecraft.as_str()) {
        return Err(room_pack_changed());
    }
    crate::worlds::pack::check_loader(&loader)?;
    let version = mods.client.version(&pack.version).await?;
    if version.id != pack.version {
        return Err(room_pack_changed());
    }
    room_mods_idle(app, &room.id, &room.minecraft, Some(&loader))?;
    let instance = state.room_instance(
        &room.id,
        &room.name,
        &room.minecraft,
        Some(loader),
        info.mods,
    )?;
    let id = instance.id;
    let ready = instance.health == crate::storage::models::InstallationHealth::Ready;
    let (root, _) = crate::mods::content::instance_of(&state, id)?;
    let installed = crate::mods::content::load_lock(&root, id).pack;
    match crate::worlds::pack::room_step(&info, installed.as_ref(), pack, accept) {
        crate::worlds::pack::RoomStep::Installed => {
            return Ok(WorldsInstance {
                instance_id: id,
                ready,
                consent: None,
            });
        }
        crate::worlds::pack::RoomStep::Ask(consent) => {
            return Ok(WorldsInstance {
                instance_id: id,
                ready: false,
                consent: Some(consent),
            });
        }
        crate::worlds::pack::RoomStep::Install => {}
    }
    players_files_allowed(&info)?;
    mods.content.ensure_idle(id)?;
    state.activity().ensure_instance_idle(id)?;
    // The pack goes in with Minecraft, the loader and Java in the queue of
    // installs: the interface queues the installation next.
    crate::mods::pending::save(
        &root,
        id,
        &crate::mods::pending::PendingSetup::RoomPack {
            version: version.id,
            sha256: pack.sha256.clone(),
            title: crate::mods::line(&room.name, 256),
        },
    )?;
    let _ = ready;
    Ok(WorldsInstance {
        instance_id: id,
        ready: false,
        consent: None,
    })
}

/// Starts the game into the room this computer hosts or is a guest in,
/// playing the launcher account's nick.
#[tauri::command]
pub async fn worlds_play<R: Runtime>(
    app: AppHandle<R>,
    launcher: State<'_, Launcher>,
    mods: State<'_, Arc<crate::mods::Mods>>,
    request: MutationRequest<WorldsRoomPayload>,
) -> LauncherResult<crate::state::dto::RunSummary> {
    let launcher = launcher.get()?;
    let state = app.state::<AppState>();
    let room = request.payload.room;
    let port = worlds(&app).play_port(&room).ok_or_else(|| {
        crate::error::LauncherError::new(
            crate::error::ErrorCode::InvalidInput,
            "This computer is not in that room now.",
        )
    })?;
    let nick = crate::worlds::app::nick_of(&state)?;
    let found = worlds(&app).client.room(&room).await?;
    let instance = if found.custom_mods && worlds(&app).local_world_of(&found).is_none() {
        let id = request.payload.instance_id.ok_or_else(host_mods_needed)?;
        let chosen = state
            .instance(id)
            .ok_or_else(crate::error::LauncherError::instance_not_found)?;
        if chosen.world_room.is_some() {
            return Err(crate::error::LauncherError::invalid_input(
                "Choose one of your own installations.",
            ));
        }
        if chosen.version_id != found.minecraft {
            return Err(crate::error::LauncherError::invalid_input(
                "That installation uses a different Minecraft version than the world.",
            ));
        }
        if chosen.health != crate::storage::models::InstallationHealth::Ready {
            return Err(crate::error::LauncherError::invalid_input(
                "Finish installing that installation before playing.",
            ));
        }
        mods.content.ensure_idle(chosen.id)?;
        chosen
    } else {
        let instance = state
            .instance_ids()
            .into_iter()
            .filter_map(|id| state.instance(id))
            .find(|i| i.world_room.as_deref() == Some(room.as_str()))
            .ok_or_else(|| {
                crate::error::LauncherError::new(
                    crate::error::ErrorCode::InstanceNotFound,
                    "The room's installation no longer exists.",
                )
            })?;
        mods.content.ensure_idle(instance.id)?;
        // A guest plays the mods the room plays now, never an older set.
        if worlds(&app).local_world_of(&found).is_none()
            && let Some(root) = state.data_root()
        {
            let installed = crate::mods::content::load_lock(&root, instance.id)
                .pack
                .map(|p| p.version_id);
            if instance.version_id != found.minecraft
                || installed.as_deref() != found.pack.as_ref().map(|p| p.version.as_str())
            {
                return Err(crate::error::LauncherError::invalid_input(
                    "The host changed the room's mods. Press Play again to get them.",
                ));
            }
        }
        instance
    };
    if let Some(root) = state.data_root() {
        crate::mods::held::check_before_launch(
            &mods.client,
            &root,
            instance.id,
            crate::parental::shared().has_pin(),
        )
        .await?;
    }
    harmful_before_launch(&state, &mods, instance.id).await?;
    let mode = crate::launch::service::LaunchMode::World(crate::launch::service::WorldPlay {
        nick,
        port,
        room: room.clone(),
    });
    launcher
        .launch_joining(&request.request_id, instance.id, mode, None)
        .await
}

/// Installs Apple's Rosetta 2 on Apple silicon through macOS's own password window
/// Waits off the main thread for as long as the player and the download take.
#[tauri::command]
pub async fn install_rosetta() -> LauncherResult<()> {
    tauri::async_runtime::spawn_blocking(crate::runtime::rosetta::install)
        .await
        .map_err(|_| LauncherError::internal("The Rosetta 2 install stopped."))?
}

/// Opens macOS's Software Update, where an old Safari is updated: `false` where
/// there is none (another system) or it did not open.
#[tauri::command]
pub fn open_software_update<R: Runtime>(app: AppHandle<R>) -> bool {
    use tauri_plugin_opener::OpenerExt;
    cfg!(target_os = "macos")
        && app
            .opener()
            .open_url(
                "x-apple.systempreferences:com.apple.preferences.softwareupdate",
                None::<&str>,
            )
            .is_ok()
}

/// The Mac's Safari version, as its app names it ("15.6.1"), for the window that asks
/// to update it; `None` elsewhere or when it can't be read.
#[tauri::command(async)]
pub fn safari_version() -> Option<String> {
    if !cfg!(target_os = "macos") {
        return None;
    }
    let out = std::process::Command::new("/usr/libexec/PlistBuddy")
        .args([
            "-c",
            "Print :CFBundleShortVersionString",
            "/Applications/Safari.app/Contents/Info.plist",
        ])
        .stdin(std::process::Stdio::null())
        .stderr(std::process::Stdio::null())
        .output()
        .ok()?;
    plain_version(&String::from_utf8_lossy(&out.stdout))
}

/// A version of digits and dots only, at most 16 long.
fn plain_version(text: &str) -> Option<String> {
    let text = text.trim();
    (!text.is_empty()
        && text.len() <= 16
        && text.starts_with(|c: char| c.is_ascii_digit())
        && text.chars().all(|c| c.is_ascii_digit() || c == '.'))
    .then(|| text.to_owned())
}

#[cfg(test)]
mod tests {
    use super::{export_file_name, window_title};

    #[test]
    fn a_pack_moves_by_its_minecraft_or_its_loader() {
        use crate::loader::{LoaderChoice, LoaderKind};
        let loader = |kind| LoaderChoice {
            kind,
            version: "1.0".to_owned(),
        };
        let (forge, fabric) = (loader(LoaderKind::Forge), loader(LoaderKind::Fabric));
        let mut on = crate::storage::reconcile::tests::summary(
            crate::storage::models::InstallationHealth::Ready,
        );
        on.loader = Some(forge.clone());
        let moves = |game, loader| super::pack_moves(&on, game, loader);
        assert!(!moves(Some("1.21.1"), Some(&forge)));
        assert!(moves(Some("1.21.4"), Some(&forge)));
        assert!(moves(Some("1.21.1"), Some(&fabric)));
        assert!(moves(Some("1.21.1"), None));
        // Without a Minecraft version of its own the loader alone tells.
        assert!(moves(None, Some(&fabric)));
        assert!(!moves(None, Some(&forge)));
        assert!(!moves(None, None));
    }

    #[test]
    fn liteloader_follows_a_pack_only_to_forge_with_a_build_for_its_game() {
        use crate::loader::{LoaderChoice, LoaderKind};
        let forge = LoaderChoice {
            kind: LoaderKind::Forge,
            version: "1.12.2-14.23.5.2860".to_owned(),
        };
        let fabric = LoaderChoice {
            kind: LoaderKind::Fabric,
            version: "0.16.5".to_owned(),
        };
        let lite = || Some("1.12.2-SNAPSHOT".to_owned());
        assert_eq!(
            super::liteloader_after_move(lite(), "1.12.2", Some(&forge)),
            lite()
        );
        // Another game with no such build, another loader, or none: it goes.
        assert_eq!(
            super::liteloader_after_move(lite(), "1.20.1", Some(&forge)),
            None
        );
        assert_eq!(
            super::liteloader_after_move(lite(), "1.12.2", Some(&fabric)),
            None
        );
        assert_eq!(super::liteloader_after_move(lite(), "1.12.2", None), None);
        assert_eq!(
            super::liteloader_after_move(None, "1.12.2", Some(&forge)),
            None
        );
    }

    #[test]
    fn a_safari_version_is_digits_and_dots() {
        assert_eq!(super::plain_version("15.6.1\n").as_deref(), Some("15.6.1"));
        for junk in ["", "abc", "15.6; rm", ".1", "1234567890.1234567"] {
            assert_eq!(super::plain_version(junk), None, "{junk}");
        }
    }

    /// The question before a typed Java path is started has its words in both original
    /// languages, and a picked path counts as the player's own choice.
    #[test]
    fn the_java_question_has_its_words_and_a_picked_path_is_confirmed() {
        for language in ["en", "ru"] {
            for key in ["title", "warning", "run", "cancel"] {
                assert!(!crate::i18n::t(language, &format!("customJava.{key}")).is_empty());
            }
            let intro = crate::i18n::fmt(
                language,
                "customJava.intro",
                &[("name", crate::i18n::Arg::Text("Survival"))],
            );
            assert!(intro.contains("Survival"), "{intro}");
        }
        let picked = std::path::PathBuf::from("/picked/by/the/player/java");
        assert!(!super::confirmed_java().contains(&picked));
        super::confirmed_java().insert(picked.clone());
        assert!(super::confirmed_java().contains(&picked));
    }

    /// Only one Java question is on screen at a time, and closing it lets the next one in.
    #[test]
    fn only_one_java_question_is_open_at_a_time() {
        let first = super::JavaQuestion::open().expect("no question is open yet");
        assert!(super::JavaQuestion::open().is_none());
        drop(first);
        assert!(super::JavaQuestion::open().is_some());
    }

    /// A folder the player opens is never reached through a link or file the game left
    /// on the way, in place of the game folder or of one of its known folders.
    #[cfg(unix)]
    #[test]
    fn a_game_folder_opens_only_as_a_real_folder() {
        use super::{GameFolder, game_folder};
        let instance = tempfile::tempdir().unwrap();
        let away = tempfile::tempdir().unwrap();
        let dir = game_folder(instance.path(), Some(GameFolder::Mods)).unwrap();
        assert_eq!(dir, instance.path().join("game/mods"));
        assert!(dir.is_dir());
        std::fs::remove_dir(&dir).unwrap();
        std::os::unix::fs::symlink(away.path(), &dir).unwrap();
        assert!(game_folder(instance.path(), Some(GameFolder::Mods)).is_err());
        std::fs::remove_file(&dir).unwrap();
        std::fs::write(&dir, "x").unwrap();
        assert!(game_folder(instance.path(), Some(GameFolder::Mods)).is_err());
        let game = instance.path().join("game");
        std::fs::remove_file(&dir).unwrap();
        std::fs::remove_dir(&game).unwrap();
        std::os::unix::fs::symlink(away.path(), &game).unwrap();
        assert!(game_folder(instance.path(), None).is_err());
        assert!(game_folder(instance.path(), Some(GameFolder::Saves)).is_err());
        assert_eq!(std::fs::read_dir(away.path()).unwrap().count(), 0);
    }

    #[test]
    fn settings_defaults_are_a_fresh_install_s() {
        let defaults = super::defaults_view();
        let fresh = crate::storage::models::Settings::default();
        assert_eq!(
            defaults,
            crate::state::dto::SettingsView::new(&fresh, true),
            "one source: impl Default"
        );
        // What "Reset" puts back.
        assert_eq!(defaults.default_max_heap_mib, None, "memory per kind");
        assert_eq!(defaults.default_resolution.width, 1280);
        assert_eq!(defaults.default_resolution.height, 720);
        assert!(!defaults.default_fullscreen);
        assert_eq!(defaults.metered_warn_mib, crate::traffic::DEFAULT_WARN_MIB);
        assert_eq!(defaults.monthly_limit_mib, 0);
        // Nothing of this computer's own goes along.
        assert_eq!(defaults.install_id, None);
        assert_eq!(defaults.selected_instance_id, None);
    }

    #[test]
    fn export_names_are_plain_file_names() {
        assert_eq!(export_file_name("Our base"), "Our base.zip");
        assert_eq!(export_file_name("../../etc/passwd"), "etc_passwd.zip");
        assert_eq!(export_file_name("a\\b:c*?"), "a_b_c.zip");
        assert_eq!(export_file_name("   "), "world.zip");
        assert_eq!(export_file_name("Мир 1"), "Мир 1.zip");
        assert_eq!(export_file_name(&"x".repeat(200)).len(), 64);
    }

    #[test]
    fn titles_from_the_interface_are_plain_and_short() {
        assert_eq!(
            window_title(Some(" Выберите папку ".into()), "Choose"),
            "Выберите папку"
        );
        assert_eq!(
            window_title(Some("a\u{0}b\nc\u{1b}[2J".into()), "x"),
            "abc[2J"
        );
        assert_eq!(
            window_title(Some("x".repeat(500)), "f").chars().count(),
            120
        );
        assert_eq!(window_title(Some("  \n ".into()), "Choose"), "Choose");
        assert_eq!(window_title(None, "Choose"), "Choose");
    }
}
