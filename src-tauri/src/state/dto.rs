//! IPC data transfer objects. Mirrored in `src/lib/contracts.ts`.
//!
//! These types are the only state the webview receives. They never contain tokens,
//! OAuth parameters, credential-vault contents or launch command lines; a test
//! serializes a full snapshot and checks for secret-looking field names.

use std::time::Instant;

use chrono::{DateTime, Utc};
use serde::{Deserialize, Serialize};

use super::activity::ActiveActivity;
use crate::auth::client_id::ClientIdStatus;
use crate::catalog::compatibility::SupportedVersion;
use crate::error::LauncherError;
use crate::storage::StorageIssue;
use crate::storage::models::{
    DuringGameMode, InstallationHealth, InstalledJava, InstanceFile, Language, LastResult,
    OperationKind, Outcome, ProfileRef, Resolution, Settings, StartView, Theme,
};
use crate::storage::paths::{InstanceId, JavaProvider, Sha1};
use crate::validation::{MemoryPolicy, ResolutionBounds};

/// Bumped on any incompatible change to the snapshot or event shapes.
pub const API_SCHEMA_VERSION: u32 = 1;

/// Envelope for every mutating command (doc 06 "Commands").
#[derive(Debug, Clone, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct MutationRequest<T> {
    pub request_id: String,
    pub payload: T,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct CreateInstancePayload {
    pub display_name: String,
    pub version_id: String,
    /// A mod loader to install on top of the game.
    #[serde(default)]
    pub loader: Option<crate::loader::LoaderChoice>,
    /// LiteLoader next to Forge, where a build runs there.
    #[serde(default)]
    pub liteloader: bool,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct SetInstanceIconPayload {
    pub instance_id: InstanceId,
    pub icon: IconChoice,
}

/// An installation's group and labels.
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct SetInstanceShelfPayload {
    pub instance_id: InstanceId,
    /// Empty is no group.
    pub group: String,
    /// The ids of the player's labels, at most three.
    pub labels: Vec<String>,
}

/// The player's labels as a whole: ones left out are taken off
/// every installation.
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct SetInstanceLabelsPayload {
    pub labels: Vec<crate::shelf::LabelDraft>,
}

/// A group folded or opened in the list; `""` is the section without
/// a group.
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct SetGroupCollapsedPayload {
    pub group: String,
    pub collapsed: bool,
}

/// What an installation shows in lists.
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "camelCase", deny_unknown_fields)]
pub enum IconChoice {
    /// The launcher chooses from the version and the loader.
    Auto,
    /// One of the launcher's pixel pictures on a ground colour (`#rrggbb`).
    Art { key: String, ground: String },
    /// A picture the page made square: a PNG, as base64.
    Picture { png: String },
}

/// What the lists need beside the snapshot to draw an installation's picture.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct InstanceIconExtras {
    pub instance_id: InstanceId,
    /// The catalog's icon of the modpack the installation was made from.
    pub pack: Option<String>,
    /// That modpack's project in the catalog, to open it there.
    pub pack_project: Option<String>,
    /// The installation's own picture as a `data:image/png` URL.
    pub picture: Option<String>,
}

/// "Stop the broken thing" (variant C): turn the installation's guard on or off,
/// or put away what it stopped once the player has seen it.
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct SetInstanceGuardPayload {
    pub instance_id: InstanceId,
    /// On or off; left as it is when omitted.
    #[serde(default)]
    pub on: Option<bool>,
    /// Put away what the guard stopped in the last game.
    #[serde(default)]
    pub seen: bool,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct SetInstanceNotesPayload {
    pub instance_id: InstanceId,
    pub notes: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct RenameInstancePayload {
    pub instance_id: InstanceId,
    pub display_name: String,
}

/// Which Java an installation runs.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum JavaChoice {
    /// A private runtime from this provider; a change takes effect at the next repair.
    Managed { provider: JavaProvider },
    /// The user's own Java program.
    Custom { path: std::path::PathBuf },
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct SetInstanceJavaPayload {
    pub instance_id: InstanceId,
    pub java: JavaChoice,
    #[serde(default)]
    pub jvm_arguments: String,
    /// The user saw the compatibility warnings of a custom Java and chose it anyway.
    #[serde(default)]
    pub accept_issues: bool,
}

/// The launcher's own Java again, of a newer major when the installation's
/// mods need one (the crash fix); the next repair puts it in.
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct UseLauncherJavaPayload {
    pub instance_id: InstanceId,
    /// None: the Java the version itself asks for.
    pub major: Option<u16>,
}

/// What "Smooth play" keeps for an installation; made by the core only.
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct SetSmooth {
    pub instance_id: InstanceId,
    pub record: Option<crate::smooth::SmoothRecord>,
}

/// The installation's "Launcher skins" switch, turned from its Installed tab;
/// made by the core only.
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct SetLauncherSkins {
    pub instance_id: InstanceId,
    pub on: bool,
}

/// What RTX Remix keeps for an installation; made by the core only. A
/// record set also gives the installation its own memory, `heap_mib`.
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct SetRtx {
    pub instance_id: InstanceId,
    pub record: Option<crate::rtx::Record>,
    pub heap_mib: Option<u32>,
}

/// The player's choice about NVIDIA's reports on an RTX Remix installation.
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct RtxReportsPayload {
    pub instance_id: InstanceId,
    pub reports: bool,
}

/// Makes a new 1.21.1 Fabric installation RTX Remix's: the release, and
/// whether NVIDIA's pack and world go in where it has them.
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct RtxSetUpPayload {
    pub instance_id: InstanceId,
    /// A pinned version; the newest when none.
    #[serde(default)]
    pub version: Option<String>,
    #[serde(default)]
    pub materials: bool,
    #[serde(default)]
    pub world: bool,
}

/// Moves an RTX Remix installation to a pinned release, with NVIDIA's pack and world
/// on or off.
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct RtxSwitchPayload {
    pub instance_id: InstanceId,
    pub version: String,
    pub materials: bool,
    pub world: bool,
}

/// What "Gamepad" keeps for an installation; made by the core only.
/// `loader` changes the installation's mod loader with it: `Some(None)` takes
/// it out.
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct SetGamepad {
    pub instance_id: InstanceId,
    pub record: Option<crate::gamepad::GamepadRecord>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub loader: Option<Option<crate::loader::LoaderChoice>>,
}

/// A ready touch layout for an installation's phone controls by its name
/// (`touch_layout::PRESETS`), or none to take its own away (stage 5).
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct TouchLayoutPayload {
    pub instance_id: InstanceId,
    pub preset: Option<String>,
}

/// A change of the game's shared server list from "Favourites": a server to
/// add at the end, or the address of one to take out.
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct GameServersPayload {
    #[serde(default)]
    pub add: Option<GameServerAdd>,
    #[serde(default)]
    pub remove: Option<String>,
    #[serde(default)]
    pub rename: Option<GameServerRename>,
    #[serde(default, rename = "move")]
    pub move_to: Option<GameServerMove>,
    /// The row picked, counted from 0 among the servers shown: one address can
    /// be in the list twice.
    #[serde(default)]
    pub row: Option<u16>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct GameServerRename {
    pub address: String,
    pub name: String,
}

/// The server at `address` to place `to` among the list's servers, counted from 0.
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct GameServerMove {
    pub address: String,
    pub to: u16,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct GameServerAdd {
    pub name: String,
    pub address: String,
}

/// A change of an installation's own server list (stage 5).
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct InstanceServersPayload {
    pub instance_id: crate::storage::paths::InstanceId,
    pub change: GameServersPayload,
}

/// An installation's own server list (stage 5). `own`: it does not take the
/// shared list, so the list is its own; else `servers` is empty. `running`: its
/// game runs, and the list is not changed now.
#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct InstanceServersView {
    pub own: bool,
    pub running: bool,
    pub servers: Vec<crate::game_settings::servers::Shown>,
    /// The last change found the list full.
    pub full: bool,
}

/// The game's shared server list as "Favourites" show it. `on`: the list is
/// shared (Settings → Game, "Servers"); without it the list is empty.
#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct GameServersView {
    pub on: bool,
    pub servers: Vec<crate::game_settings::servers::Shown>,
    /// The last change found the list full.
    pub full: bool,
}

/// Turns "Gamepad" on or off for an installation.
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct GamepadPayload {
    pub instance_id: InstanceId,
    /// Turned on from the question at Play, for the statistics.
    #[serde(default)]
    pub asked: bool,
}

/// Turns "Smooth play" on or off for an installation.
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct SmoothPayload {
    pub instance_id: InstanceId,
}

/// Deletes an installation, after a backup of its game folder if asked.
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct DeleteInstancePayload {
    pub instance_id: InstanceId,
    pub backup: bool,
}

/// A new version of the installation's mod loader; the loader itself stays.
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct SetInstanceLoaderPayload {
    pub instance_id: InstanceId,
    pub version: String,
    /// Another loader in place of the installation's: only Forge and Cleanroom
    /// on 1.12.2 trade places. Absent keeps the loader.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub kind: Option<crate::loader::LoaderKind>,
    /// The change goes on without copying the worlds first.
    #[serde(default)]
    pub without_copy: bool,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct CheckJavaPayload {
    pub instance_id: InstanceId,
    pub path: std::path::PathBuf,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct UpdateInstanceSettingsPayload {
    pub instance_id: InstanceId,
    pub max_heap_mib: u32,
    pub resolution: Resolution,
    /// Choose the memory before each launch; left unchanged when
    /// omitted.
    #[serde(default)]
    pub memory_auto: Option<bool>,
    /// Left unchanged when omitted.
    #[serde(default)]
    pub fullscreen: Option<bool>,
    /// Open the console window when the game starts; left unchanged when
    /// omitted.
    #[serde(default)]
    pub open_console: Option<bool>,
    /// Extra Minecraft arguments; left unchanged when omitted.
    #[serde(default)]
    pub game_arguments: Option<String>,
    /// Fenek Skins in the game; left unchanged when omitted.
    #[serde(default)]
    pub launcher_skins: Option<bool>,
    /// LiteLoader next to Forge, on or off.
    #[serde(default)]
    pub liteloader: Option<bool>,
    /// Keep this installation's own game settings; left unchanged when
    /// omitted.
    #[serde(default)]
    pub own_game_settings: Option<bool>,
    /// OpenGL or Vulkan for 26.2+; left unchanged when omitted.
    #[serde(default)]
    pub graphics: Option<crate::graphics::Choice>,
    /// Compatibility mode: the player's switch; left unchanged when omitted.
    /// Turning it on starts from the fast driver again.
    #[serde(default)]
    pub compat: Option<bool>,
    /// The mod sandbox: the player's switch; left unchanged when omitted.
    #[serde(default)]
    pub sandbox: Option<bool>,
    /// "No network" in the sandbox; left unchanged when omitted.
    #[serde(default)]
    pub offline: Option<bool>,
    /// Zink on an Adreno phone (stage 8); left unchanged when omitted, and on a
    /// computer.
    #[serde(default)]
    pub zink: Option<bool>,
    /// Built-in OpenGL renderer on a phone (`auto`, `mobileglues`, `gl4es`, `zink`);
    /// left unchanged when omitted, and ignored on a computer.
    #[serde(default)]
    pub phone_renderer: Option<crate::launch::phone::PhoneRendererChoice>,
    /// "Retina sharpness" on a Mac, "Full screen sharpness" on a scaled Windows screen
    /// left unchanged when omitted, and where neither is offered.
    #[serde(default)]
    pub retina: Option<bool>,
    /// The game's resolution on a phone; left unchanged when omitted. Anything
    /// but "auto" or 50 to 100 in steps of 5 is refused.
    #[serde(default)]
    pub phone_resolution: Option<crate::phone_resolution::PhoneResolution>,
}

/// "Make shared": every installation with its own value of the setting
/// follows the shared one from now on.
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct MakeSharedPayload {
    pub setting: super::shared::SharedSetting,
}

/// What "Make shared" did: installations changed, and busy ones left as they were.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct MakeSharedResult {
    pub changed: u32,
    pub busy: u32,
}

/// Fields omitted from the patch are left unchanged.
#[derive(Debug, Clone, Default, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct SettingsPatch {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub theme: Option<Theme>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub during_game_mode: Option<DuringGameMode>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub selected_instance_id: Option<InstanceId>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub default_max_heap_mib: Option<u32>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub default_resolution: Option<Resolution>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub default_fullscreen: Option<bool>,
    /// Compatibility mode shared by installations; ignored where the
    /// computer cannot take it.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub default_compat: Option<bool>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub default_open_console: Option<bool>,
    /// The game's resolution on a phone shared by installations: "auto" or 50
    /// to 100 in steps of 5, anything else refused.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub default_phone_resolution: Option<crate::phone_resolution::PhoneResolution>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub java_provider: Option<JavaProvider>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub language: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub backup_after_play: Option<bool>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub backup_keep: Option<u32>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub metered: Option<bool>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub metered_warn_mib: Option<u32>,
    /// 0 removes the limit.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub monthly_limit_mib: Option<u32>,
    /// Anonymous statistics; false also erases what waits to go.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub stats: Option<bool>,
    /// The line about the statistics was read.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub stats_notice_seen: Option<bool>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub chat_sound: Option<bool>,
    /// The game in the Discord status, and what more it names.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub discord_presence: Option<bool>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub discord_build_name: Option<bool>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub discord_server: Option<bool>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub discord_advancement: Option<bool>,
    /// Skip Minecraft's first-start accessibility screen without a screen reader.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub skip_accessibility_screen: Option<bool>,
    /// Shared game settings between installations.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub game_settings: Option<crate::game_settings::ChoicePatch>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub chat_notifications: Option<bool>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub friends_share_server: Option<bool>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub wake_notifications: Option<bool>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub launcher_account_offline: Option<bool>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub notoken_offline: Option<bool>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub download_source: Option<crate::mirror::DownloadSource>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub public_mirrors: Option<bool>,
    /// `automatic`, `cloudflare` or an edge's id; the core checks it.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub server_route: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub update_mode: Option<crate::update::UpdateMode>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub update_channel: Option<crate::update::UpdateChannel>,
    /// True replaces the crash report install ID with a new one.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub new_install_id: Option<bool>,
    /// One of `StartView`'s names; the core checks it.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub start_view: Option<String>,
    /// The screen just opened, remembered for `StartView::Last`; never `last`.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub last_view: Option<String>,
    /// The feed's settings; fields omitted are left unchanged.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub feed: Option<FeedSettingsPatch>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub worlds_relay_only: Option<bool>,
    /// The theme and what holds for every theme; fields omitted stay.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub appearance: Option<crate::appearance::AppearancePatch>,
    /// The first start; fields omitted stay.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub onboarding: Option<OnboardingPatch>,
    /// Voice calls; fields omitted stay.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub voice: Option<VoiceSettingsPatch>,
    /// One of `CloseWindow`'s names; the core checks it.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub close_window: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub ask_when_hosting: Option<bool>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub start_with_system: Option<bool>,
}

/// Changes to [`crate::storage::models::VoiceSettings`]; omitted fields stay.
/// A device of `""` goes back to the system's default.
#[derive(Debug, Clone, Default, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct VoiceSettingsPatch {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub input: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub output: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub activation: Option<crate::voice::capture::Activation>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub threshold_db: Option<i32>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub noise_suppression: Option<bool>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub auto_gain: Option<bool>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub input_volume: Option<u32>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub output_volume: Option<u32>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub relay_only: Option<bool>,
    /// The push-to-talk key's name; empty clears it.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub push_key: Option<String>,
    /// The mute hotkey's name; empty clears it.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub mute_key: Option<String>,
    /// The deafen hotkey's name; empty clears it.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub deafen_key: Option<String>,
}

/// Changes to [`crate::storage::models::Onboarding`]; omitted fields stay. A step
/// or a hint is only ever added: nothing marks it undone.
#[derive(Debug, Clone, Default, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct OnboardingPatch {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub welcome_done: Option<bool>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub checklist: Option<bool>,
    /// One step done.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub done: Option<crate::storage::models::OnboardingTask>,
    /// One screen's hint read.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub hint_seen: Option<crate::storage::models::HintScreen>,
}

/// Changes to [`crate::storage::models::FeedSettings`]; omitted fields stay.
#[derive(Debug, Clone, Default, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct FeedSettingsPatch {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub enabled: Option<bool>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub start_tab: Option<crate::storage::models::FeedStartTab>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub last_tab: Option<crate::storage::models::FeedTab>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub snapshots: Option<bool>,
    /// Selected video and stream languages (empty = interface language; at most 8 valid tags).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub video_languages: Option<Vec<String>>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub shorts: Option<bool>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub machine_translation: Option<bool>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub player: Option<crate::storage::models::PlayerMode>,
    /// The whole list of hidden blocks; at most one of each.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub hidden: Option<Vec<crate::storage::models::FeedBlock>>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub live_notifications: Option<bool>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub mod_updates: Option<bool>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub friends: Option<bool>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub friends_sign_in: Option<bool>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub world_backups: Option<bool>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub memories: Option<bool>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub alerts: Option<bool>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub week: Option<bool>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub for_you_resume: Option<bool>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub for_you_mods: Option<bool>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub for_you_servers: Option<bool>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub for_you_channels: Option<bool>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub for_you_tip: Option<bool>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct SettingsView {
    pub theme: Theme,
    pub during_game_mode: DuringGameMode,
    pub selected_instance_id: Option<InstanceId>,
    pub default_max_heap_mib: Option<u32>,
    pub default_resolution: Resolution,
    pub default_fullscreen: bool,
    /// Installations open the console when the game starts.
    pub default_open_console: bool,
    /// Compatibility mode shared by installations; `None` where this
    /// computer cannot take it.
    pub default_compat: Option<bool>,
    /// The game's resolution on a phone shared by installations.
    pub default_phone_resolution: crate::phone_resolution::PhoneResolution,
    pub java_provider: JavaProvider,
    pub language: Language,
    pub backup_after_play: bool,
    pub backup_keep: u32,
    pub metered: bool,
    pub metered_warn_mib: u32,
    pub monthly_limit_mib: u32,
    pub stats: bool,
    pub stats_notice_seen: bool,
    pub chat_sound: bool,
    pub chat_notifications: bool,
    pub friends_share_server: bool,
    pub wake_notifications: bool,
    pub launcher_account_offline: bool,
    pub notoken_offline: bool,
    pub download_source: crate::mirror::DownloadSource,
    pub public_mirrors: bool,
    pub server_route: String,
    pub update_mode: crate::update::UpdateMode,
    pub update_channel: crate::update::UpdateChannel,
    /// The crash report install ID, once a report made one.
    pub install_id: Option<String>,
    pub start_view: StartView,
    pub last_view: StartView,
    pub feed: crate::storage::models::FeedSettings,
    pub worlds_relay_only: bool,
    /// The theme and what holds for every theme.
    pub appearance: crate::appearance::Appearance,
    /// The first start.
    pub onboarding: crate::storage::models::Onboarding,
    /// Voice calls.
    pub voice: crate::storage::models::VoiceSettings,
    /// What closing the main window does.
    pub close_window: crate::storage::models::CloseWindow,
    pub ask_when_hosting: bool,
    pub start_with_system: bool,
    /// The game in the Discord status.
    pub discord_presence: bool,
    pub discord_build_name: bool,
    pub discord_server: bool,
    pub discord_advancement: bool,
    /// Whether this build can show a Discord status at all: it has the
    /// Discord application's ID.
    pub discord_available: bool,
    /// Minecraft's first-start accessibility screen is skipped without a screen reader.
    pub skip_accessibility_screen: bool,
    /// Shared game settings between installations.
    pub game_settings: crate::game_settings::Choice,
    /// Whether this system shows the launcher's tray icon: without one, closing
    /// the window cannot keep the launcher in the background.
    pub tray: bool,
    /// The player's labels for installations.
    pub instance_labels: Vec<crate::shelf::InstanceLabel>,
    /// The groups folded in the list of installations.
    pub collapsed_groups: Vec<String>,
    /// False when settings were written by a newer launcher or could not be read.
    pub writable: bool,
}

impl SettingsView {
    pub fn new(settings: &Settings, writable: bool) -> Self {
        Self {
            theme: settings.theme,
            during_game_mode: settings.during_game_mode,
            selected_instance_id: settings.selected_instance_id,
            default_max_heap_mib: settings.default_max_heap_mib,
            default_resolution: settings.default_resolution,
            default_fullscreen: settings.default_fullscreen,
            default_open_console: settings.default_open_console,
            default_compat: crate::compat::OFFERED.then_some(settings.default_compat),
            default_phone_resolution: settings.default_phone_resolution,
            java_provider: settings.java_provider,
            language: settings.language.clone(),
            backup_after_play: settings.backup_after_play,
            backup_keep: settings.backup_keep,
            metered: settings.metered,
            metered_warn_mib: settings.metered_warn_mib,
            monthly_limit_mib: settings.monthly_limit_mib,
            stats: settings.stats,
            stats_notice_seen: settings.stats_notice_read >= crate::stats::STATS_NOTICE,
            chat_sound: settings.chat_sound,
            chat_notifications: settings.chat_notifications,
            friends_share_server: settings.friends_share_server,
            wake_notifications: settings.wake_notifications,
            launcher_account_offline: settings.launcher_account_offline,
            notoken_offline: settings.notoken_offline,
            download_source: settings.download_source,
            public_mirrors: settings.public_mirrors,
            server_route: settings.server_route.clone(),
            update_mode: settings.update_mode,
            update_channel: settings.update_channel,
            install_id: settings.install_id.clone(),
            start_view: settings.start_view,
            last_view: settings.last_view,
            feed: settings.feed.clone(),
            worlds_relay_only: settings.worlds_relay_only,
            appearance: settings.appearance.clone(),
            onboarding: settings.onboarding.clone(),
            voice: settings.voice.clone(),
            close_window: settings.close_window,
            ask_when_hosting: settings.ask_when_hosting,
            start_with_system: settings.start_with_system,
            discord_presence: settings.discord_presence,
            discord_build_name: settings.discord_build_name,
            discord_server: settings.discord_server,
            discord_advancement: settings.discord_advancement,
            discord_available: crate::discord::app_id().is_some(),
            skip_accessibility_screen: settings.skip_accessibility_screen,
            game_settings: settings.game_settings.clone(),
            tray: crate::tray::available(),
            instance_labels: settings.instance_labels.clone(),
            collapsed_groups: settings.collapsed_groups.clone(),
            writable,
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct InstanceSummary {
    pub id: InstanceId,
    pub display_name: String,
    pub version_id: String,
    pub manifest_sha1: Option<Sha1>,
    pub created_at: DateTime<Utc>,
    pub last_played_at: Option<DateTime<Utc>>,
    pub max_heap_mib: u32,
    /// The memory is chosen before each launch.
    pub memory_auto: bool,
    pub resolution: Resolution,
    pub health: InstallationHealth,
    pub last_result: Option<LastResult>,
    /// True while an operation holds this instance.
    pub busy: bool,
    pub java: Option<InstalledJava>,
    pub loader: Option<crate::loader::LoaderChoice>,
    pub notes: String,
    /// A provider the next repair switches the private runtime to.
    pub java_provider: Option<JavaProvider>,
    pub custom_java: Option<crate::storage::models::CustomJava>,
    /// A newer Java chosen for the installation's mods.
    pub java_major: Option<u16>,
    /// What "Smooth play" changed; none while it is off.
    pub smooth: Option<crate::smooth::SmoothRecord>,
    /// What "Gamepad" added; none while it is off.
    pub gamepad: Option<crate::gamepad::GamepadRecord>,
    /// A phone's game no controller mod starts in: nothing to turn on.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub gamepad_none: bool,
    /// An installation made for NVIDIA's RTX Remix.
    pub rtx: Option<crate::rtx::Record>,
    /// How the last counted game ran.
    pub frames: Option<crate::frames::FrameSample>,
    /// The percent of a phone's screen that game was drawn at; none on a computer.
    pub frames_resolution: Option<u8>,
    /// Minutes this installation's games were open, all together.
    pub played_minutes: u64,
    /// OpenGL or Vulkan for 26.2+.
    pub graphics: crate::graphics::Record,
    /// Compatibility mode; `None` where this computer cannot take it.
    pub compat: Option<crate::compat::Record>,
    /// The mod sandbox; `None` on a phone.
    pub sandbox: Option<crate::sandbox::View>,
    /// Zink on an Adreno phone (stage 8): whether it is chosen; `None` where this
    /// phone or this game's Java does not get it.
    pub zink: Option<bool>,
    /// Built-in OpenGL renderer choice on a phone; `None` on a computer or on 26.2+
    /// where the OpenGL/Vulkan backend selector is used instead.
    pub phone_renderer: Option<crate::launch::phone::PhoneRendererChoice>,
    /// "Retina sharpness" on a Mac, "Full screen sharpness" on a scaled Windows screen
    /// whether the game's window draws at the screen's full pixels, the player's
    /// choice and Smooth play's together; `None` where neither is offered.
    pub retina: Option<bool>,
    /// The Windows screen's scale in percent, with `retina` on Windows (the card's "1920x1080
    /// instead of 3840x2160"); `None` on a Mac, which draws two by two.
    pub retina_scale: Option<u32>,
    pub jvm_arguments: String,
    /// Who plays this installation; `None` is the default profile.
    pub profile: Option<ProfileRef>,
    pub game_arguments: String,
    pub fullscreen: bool,
    /// Opens the console window when the game starts.
    pub open_console: bool,
    /// The game's resolution on a phone.
    pub phone_resolution: crate::phone_resolution::PhoneResolution,
    /// Fenek Skins is added to the game where a jar exists for it.
    pub launcher_skins: bool,
    /// The launcher leaves the mod out after its crash, though it is on.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub skins_away: bool,
    /// "Stop the broken thing" (variant C): the guard is on, whether this game and
    /// loader can have it now, and what it stopped in the last game that stopped anything.
    pub guard: bool,
    pub guard_offered: bool,
    pub guarded: Option<crate::guard::Guarded>,
    /// The LiteLoader build kept next to Forge.
    pub liteloader: Option<String>,
    /// The installation keeps its own game settings.
    pub own_game_settings: bool,
    /// The installation's own picture; `None` lets the launcher choose.
    pub icon: Option<crate::storage::models::InstanceIcon>,
    /// The catalog server's build it plays, when Play of a server made it.
    pub server_build: Option<crate::storage::models::ServerBuildLink>,
    /// The room it was made for: such an installation plays only that
    /// room, so it is never offered for another.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub world_room: Option<String>,
    /// The group the list shows it in; empty is none.
    pub group: String,
    /// The ids of the player's labels it carries.
    pub labels: Vec<String>,
    /// Which of memory, window size and fullscreen follow the shared ones.
    pub shared: crate::storage::models::SharedSettings,
}

impl InstanceSummary {
    pub fn new(instance: &InstanceFile, busy: bool) -> Self {
        Self {
            id: instance.id,
            display_name: instance.display_name.clone(),
            version_id: instance.version_id.clone(),
            manifest_sha1: instance.manifest_sha1.clone(),
            created_at: instance.created_at,
            last_played_at: instance.last_played_at,
            max_heap_mib: instance.max_heap_mib,
            memory_auto: instance.memory_auto,
            resolution: instance.resolution,
            health: instance.health,
            last_result: instance.last_result.clone(),
            busy,
            java: instance.java.clone(),
            loader: instance.loader.clone(),
            notes: instance.notes.clone(),
            java_provider: instance.java_provider,
            custom_java: instance.custom_java.clone(),
            java_major: instance.java_major,
            smooth: instance.smooth.clone(),
            rtx: instance.rtx.clone(),
            gamepad: instance.gamepad.clone(),
            gamepad_none: crate::gamepad::OnPhone::in_use().is_some_and(|phone| {
                phone.none_for(
                    &instance.version_id,
                    instance.loader.as_ref().map(|loader| loader.kind),
                )
            }),
            frames: instance.frames,
            frames_resolution: instance.frames_resolution,
            played_minutes: instance.played_seconds / 60,
            graphics: instance.graphics,
            compat: crate::compat::OFFERED.then_some(instance.compat),
            sandbox: crate::sandbox::view(instance.sandbox),
            zink: (crate::phone_mesa::shown(
                instance
                    .java_major
                    .or(instance.java.as_ref().map(|java| java.major)),
            ) && !crate::launch::phone::through_sdl(
                instance.loader.as_ref().map(|loader| loader.kind),
            ))
            .then_some(
                instance.effective_phone_renderer()
                    == crate::launch::phone::PhoneRendererChoice::Zink,
            ),
            phone_renderer: crate::launch::phone::PhoneRendererChoice::offered(
                instance
                    .java_major
                    .or(instance.java.as_ref().map(|java| java.major)),
                instance.graphics,
            )
            .then_some(
                instance.effective_phone_renderer().for_game(
                    instance
                        .java_major
                        .or(instance.java.as_ref().map(|java| java.major)),
                    instance.loader.as_ref().map(|loader| loader.kind),
                ),
            ),
            retina: crate::retina::offered().then(|| !crate::retina::off(instance)),
            retina_scale: crate::retina::windows_scale().filter(|_| crate::retina::offered()),
            jvm_arguments: instance.jvm_arguments.clone(),
            profile: instance.profile.clone(),
            game_arguments: instance.game_arguments.clone(),
            fullscreen: instance.fullscreen,
            open_console: instance.open_console,
            phone_resolution: instance.phone_resolution,
            launcher_skins: instance.launcher_skins,
            skins_away: instance.without_skins_mod(),
            guard: instance.guard,
            guard_offered: crate::skins_mod::guards(
                &instance.version_id,
                instance.loader.as_ref().map(|l| l.kind),
            ),
            guarded: instance.guarded.clone(),
            liteloader: instance.liteloader.clone(),
            own_game_settings: instance.own_game_settings,
            icon: instance.icon.clone(),
            server_build: instance.server_build.clone(),
            world_room: instance.world_room.clone(),
            group: instance.group.clone(),
            labels: instance.labels.clone(),
            shared: instance.shared.unwrap_or_default(),
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum AccountState {
    SignedOut,
    SigningIn,
    Refreshing,
    VerifiedAccess,
    NoAccess,
    ProfileSetupRequired,
    ReauthRequired,
    ServiceUnavailable,
    AppNotApproved,
    Restricted,
    ProtocolError,
    SignOutPending,
}

/// One Microsoft account as the interface shows it. Never contains tokens.
#[derive(Debug, Clone, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct MicrosoftAccount {
    pub profile_id: String,
    pub profile_name: String,
    pub state: AccountState,
    /// The last verification failure, if the state is an error state.
    pub error: Option<LauncherError>,
    /// What the account's Microsoft family closed, only when it closed something
    ///
    #[serde(skip_serializing_if = "Option::is_none")]
    pub family: Option<FamilyView>,
}

/// What a Microsoft family allows a child's account.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct FamilyView {
    /// Playing on servers and Realms.
    pub multiplayer: bool,
    /// Chat in the game.
    pub chat: bool,
}

/// An account whose saved credential could not be deleted yet.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct PendingSignOut {
    pub profile_id: String,
    pub profile_name: String,
}

/// What the auth service reports: Microsoft accounts and the browser sign-in.
#[derive(Debug, Clone, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct AuthStatus {
    pub accounts: Vec<MicrosoftAccount>,
    /// The active browser sign-in attempt, cancellable with `cancel_login`.
    pub login_operation_id: Option<String>,
    /// `signing_in` during a browser sign-in; after a failed one, the state its
    /// error stands for; otherwise `signed_out`.
    pub login_state: AccountState,
    /// Why the last sign-in did not add an account.
    pub login_error: Option<LauncherError>,
    /// Why the sign-in from another device ended while the browser leg of the same
    /// attempt still runs (the code expired or was declined). Cleared by a new code.
    pub login_phone_error: Option<LauncherError>,
    /// True when credentials are kept in memory only (no usable OS vault).
    pub session_only: bool,
    pub pending_sign_outs: Vec<PendingSignOut>,
    /// The last sign-in owns Minecraft but waits for one more step before it is
    /// saved: a nick, or first an Xbox profile.
    pub nick_setup: Option<NickSetup>,
}

/// What a sign-in that owns Minecraft still needs.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum NickSetup {
    /// No Minecraft profile yet: the nick window makes one.
    Nick,
    /// No Xbox profile yet, made once at xbox.com.
    Xbox,
}

impl AuthStatus {
    pub fn signed_out() -> Self {
        Self {
            accounts: Vec::new(),
            login_operation_id: None,
            login_state: AccountState::SignedOut,
            login_error: None,
            login_phone_error: None,
            session_only: false,
            pending_sign_outs: Vec::new(),
            nick_setup: None,
        }
    }

    /// Adds or updates one account.
    pub fn upsert(&mut self, account: MicrosoftAccount) {
        match self
            .accounts
            .iter_mut()
            .find(|a| a.profile_id == account.profile_id)
        {
            Some(existing) => *existing = account,
            None => self.accounts.push(account),
        }
    }
}

/// A no-token profile as the interface shows it.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct NoTokenProfileView {
    pub id: String,
    pub name: String,
}

/// Everything about accounts and profiles. Never contains tokens or vault
/// contents.
#[derive(Debug, Clone, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct AccountSummary {
    #[serde(flatten)]
    pub auth: AuthStatus,
    pub notoken_profiles: Vec<NoTokenProfileView>,
    /// The profile installations play as unless they name another one.
    pub default_profile: Option<ProfileRef>,
    /// The launcher account.
    pub launcher_account: crate::launcher_account::LauncherAccountView,
    /// A Microsoft account with play access is signed in here: profiles without
    /// an account may then play offline in the full game.
    pub full_game_allowed: bool,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct ProfileIdPayload {
    pub profile_id: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct AddNoTokenProfilePayload {
    pub name: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct SetDefaultProfilePayload {
    pub profile: Option<ProfileRef>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct SetInstanceProfilePayload {
    pub instance_id: InstanceId,
    /// `None` plays as the default profile.
    pub profile: Option<ProfileRef>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum DataRootStatus {
    Ready,
    Unavailable,
}

#[derive(Debug, Clone, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct DataRootInfo {
    pub status: DataRootStatus,
    /// Shown read-only in Settings; `None` when it could not be determined.
    pub path: Option<String>,
    pub error: Option<LauncherError>,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct MemoryLimits {
    pub policy: Option<MemoryPolicy>,
    pub error: Option<LauncherError>,
    pub resolution: ResolutionBounds,
    /// The percent "auto" picks for the game's resolution on this phone; 100 on
    /// a computer.
    pub phone_resolution_auto: u8,
}

/// Lifecycle of one supervised process (doc 06 "Snapshot and control details").
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum RunState {
    Preflight,
    Spawning,
    Running,
    Stopping,
    Exited,
    Failed,
    Cancelled,
    /// Ended by the user's Stop; not an error of the game.
    Stopped,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum RunKind {
    /// Harmless child used to prove window lifecycle behaviour (debug builds only).
    LifecycleTest,
    Game,
}

/// A supervised run. Output lines are redacted before they reach this type.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct RunSummary {
    pub run_id: String,
    pub kind: RunKind,
    pub instance_id: Option<InstanceId>,
    pub state: RunState,
    pub started_at: DateTime<Utc>,
    pub ended_at: Option<DateTime<Utc>>,
    pub exit_code: Option<i32>,
    pub duration_ms: Option<u64>,
    /// True when output pipes stayed open after exit and capture was closed.
    pub drain_timed_out: bool,
    pub output_tail: Vec<String>,
    pub output_lines_dropped: u64,
    pub error: Option<LauncherError>,
    /// True when the run's output log could not be written (disk full,
    /// permissions); output was still drained and kept in memory.
    #[serde(default)]
    pub logging_degraded: bool,
    /// The Unix signal that ended the game, if any.
    #[serde(default)]
    pub signal: Option<i32>,
    /// Why the game stopped, when it crashed.
    #[serde(default)]
    pub diagnosis: Option<crate::launch::crash::CrashDiagnosis>,
    /// The server the game last joined (`host:port`), from its own log: what
    /// the player may invite friends to.
    #[serde(default)]
    pub server: Option<String>,
    /// A snapshot of the game's threads was taken when the player stopped it: the
    /// run can be reported as frozen (`launch::hang`).
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub thread_snapshot: bool,
    /// A run of "Find the culprit": the game goes to its menu only, and
    /// nothing else of a game happens around it.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub probe: Option<ProbeRun>,
    /// The installation's command before the launch runs now: the play
    /// button says so.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub running_command: bool,
    /// The game was asked to close with a save and has been quiet too long since
    /// (`launch::stop`): the player is asked whether to stop it without saving.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub stop_overdue: bool,
    /// The game's log said Java could not check a site's certificate: an
    /// antivirus or a network filter replaces its secure connections. Only the flag.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub untrusted: bool,
    /// A phone's game on Vulkan crashed or stayed black: the next start is on
    /// OpenGL, and the interface starts it once by itself.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub graphics_retry: bool,
    /// This run is the one that started again after [`Self::graphics_retry`]: the
    /// installation's card says the game was restarted in another graphics mode.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub graphics_restarted: bool,
    /// A Mac's game on LWJGL 2 crashed in macOS's own code before its window opened, a
    /// fault of old LWJGL under Rosetta that comes and goes: the interface starts it once
    /// more by itself, with no crash to explain.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub window_retry: bool,
    /// This run is the one that started again after [`Self::window_retry`]: its crash shows.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub window_restarted: bool,
    /// A game on LWJGL 2 on a Mac whose window is not open yet ([`crate::launch::logs::MacWindow`];
    /// the core's own note, never sent).
    #[serde(skip)]
    pub mac_window_ahead: bool,
    /// The backend this game was told to draw with, else the one it said it draws with
    /// (the core's own note, never sent).
    #[serde(skip)]
    pub drew: Option<crate::graphics::Backend>,
    /// True once the game's window has appeared (by OS window detection or log marker).
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub window_opened: bool,
    /// How the start goes until the window opens: the launch bar's steps.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub startup: Option<crate::launch::startup::Startup>,
}

/// What a run of a crash search showed besides its end.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ProbeRun {
    /// The skins mod in the game says when the menu is shown
    /// (`-Dfenekskins.probe`); without it the player is asked.
    pub armed: bool,
    /// The mod wrote that the menu was shown, or for a run in a world, that the world
    /// played its time without a crash.
    pub menu: bool,
    /// A run of "Find the culprit in this world".
    #[serde(default)]
    pub world: bool,
}

/// The game the launcher runs now, as the console window's status line shows it
/// its state and how long it has run. Nothing about the player, the
/// server or the output.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct GameRun {
    pub state: RunState,
    /// Since the game started, by the core's steady clock; absent before it runs
    /// or when its start is not known.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub running_ms: Option<u64>,
    /// A crash search's run: the console offers no Stop for it.
    #[serde(skip_serializing_if = "std::ops::Not::not")]
    pub probe: bool,
    /// See [`RunSummary::stop_overdue`].
    #[serde(skip_serializing_if = "std::ops::Not::not")]
    pub stop_overdue: bool,
}

/// What a [`GameRun`] is made from. The state keeps it apart from the rest, so the
/// console's poll never waits on a store write.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct GameMark {
    state: RunState,
    probe: bool,
    stop_overdue: bool,
    /// When the game first ran. A steady clock: setting the system clock does not
    /// move it.
    since: Option<Instant>,
}

impl GameMark {
    /// The mark of a run that begins: `None` unless it is a game that has not
    /// ended. A game found running after a restart counts from its start on record.
    pub fn begin(run: &RunSummary, now: Instant, wall: DateTime<Utc>) -> Option<Self> {
        Self::next(None, run, || {
            let age = wall.signed_duration_since(run.started_at).to_std().ok()?;
            now.checked_sub(age)
        })
    }

    /// The mark after `run` changed: it counts from when the game first ran.
    pub fn update(before: Option<Self>, run: &RunSummary, now: Instant) -> Option<Self> {
        Self::next(before, run, || Some(now))
    }

    fn next(
        before: Option<Self>,
        run: &RunSummary,
        start: impl FnOnce() -> Option<Instant>,
    ) -> Option<Self> {
        let runs = |state| matches!(state, RunState::Running | RunState::Stopping);
        let starting = matches!(run.state, RunState::Preflight | RunState::Spawning);
        if run.kind != RunKind::Game || !(starting || runs(run.state)) {
            return None;
        }
        let since = match before {
            Some(before) if runs(before.state) => before.since,
            _ if runs(run.state) => start(),
            _ => None,
        };
        Some(Self {
            state: run.state,
            probe: run.probe.is_some(),
            stop_overdue: run.stop_overdue,
            since,
        })
    }

    /// The run as it stands at `now`.
    pub fn at(self, now: Instant) -> GameRun {
        GameRun {
            state: self.state,
            probe: self.probe,
            stop_overdue: self.stop_overdue,
            running_ms: self.since.map(|since| {
                u64::try_from(now.saturating_duration_since(since).as_millis()).unwrap_or(u64::MAX)
            }),
        }
    }
}

/// What the console window reads: journal entries after a point, and the
/// game that runs now.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ConsolePage {
    #[serde(flatten)]
    pub page: crate::console::Page,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub run: Option<GameRun>,
}

/// The complete state a freshly created webview needs (doc 06 "Bootstrap").
#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct AppSnapshot {
    pub api_schema_version: u32,
    pub session_epoch: String,
    pub revision: u64,
    pub app_version: String,
    pub data_root: DataRootInfo,
    pub settings: SettingsView,
    pub account: AccountSummary,
    pub microsoft_client_id: ClientIdStatus,
    pub instances: Vec<InstanceSummary>,
    pub active_operation: Option<ActiveActivity>,
    /// Installs and repairs waiting their turn, first first.
    pub queue: Vec<QueuedOperation>,
    /// Modpacks waiting in the background while the catalog prepares their files.
    pub preparing_packs: Vec<PreparingPackView>,
    /// Content work on installations: waiting, running, and the last ones over.
    pub content_jobs: Vec<ContentJobView>,
    /// Whether the internet can be reached.
    pub network: NetworkStatus,
    /// Download hosts served by the mirror now.
    pub mirrored_hosts: Vec<String>,
    /// A public mirror of game files served files lately: the
    /// download manager names it.
    pub public_mirror: bool,
    /// Our community Discord server is open: its card and button show.
    pub discord_community: bool,
    /// Downloads go quieter while the game runs.
    pub quiet: crate::download::quiet::QuietView,
    /// The ways to our servers and the one in use.
    pub route: crate::routes::RouteView,
    /// A launcher update and where it stands.
    pub update: crate::update::UpdateView,
    pub current_run: Option<RunSummary>,
    pub last_run: Option<RunSummary>,
    /// Parental control: its rules and where today stands.
    pub parental: crate::parental::ParentalView,
    /// True in debug builds, which include the lifecycle test harness.
    pub lifecycle_harness_available: bool,
    pub supported_versions: &'static [SupportedVersion],
    pub memory: MemoryLimits,
    pub storage_issues: Vec<StorageIssue>,
    /// Latest progress of the running install/repair operation, if any.
    pub operation_progress: Option<OperationProgress>,
    /// Terminal outcomes of recent install/repair operations, newest first.
    pub recent_operations: Vec<OperationResult>,
}

/// A modpack being prepared on the catalog server in the background before its
/// installation is queued in [`crate::install::service::InstallService`].
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct PreparingPackView {
    pub id: String,
    pub version: String,
    pub title: String,
    pub display_name: String,
    pub kept: u64,
    pub total: u64,
    /// `preparing` or `failed`.
    pub state: String,
    pub error: Option<String>,
}

/// A job of the content queue (`mods::queue`) as "Downloads" shows it.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ContentJobView {
    pub id: String,
    pub instance_id: String,
    /// `mods`, `world`, `update_all`, `mood_update`, `mood_add` or `fav_install`.
    pub kind: String,
    /// What it adds or updates, as the player saw it.
    pub title: String,
    /// `waiting`, `running`, `done` or `failed`.
    pub state: String,
    /// While running: `fetching`, `downloading` or `unpacking`, else none.
    pub phase: Option<String>,
    pub bytes: u64,
    pub total_bytes: u64,
    /// Steps of "Update all" or versions of a mood: done, of how many, and how
    /// many could not go.
    pub done: u64,
    pub total: u64,
    pub failed: u64,
    /// A map's world folder once it is in.
    pub world: Option<String>,
    /// Why it failed; one failed at copying the worlds carries the copy step and
    /// may go on without the copy.
    pub error: Option<crate::error::LauncherError>,
    /// The files a folder's job put in, for "Take out what went in".
    #[serde(default)]
    pub paths: Vec<String>,
    /// How many of them came out again, once taken out.
    #[serde(default)]
    pub undone: Option<u64>,
}

/// Phase of an install or repair operation (doc 06 `InstallState`).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum InstallState {
    Resolving,
    /// Waiting for the catalog to prepare a modpack's files.
    PreparingPack,
    /// Backing up an installation before applying a modpack update.
    BackingUp,
    /// Downloading modpack / mood files into the installation.
    DownloadingMods,
    /// Unpacking modpack settings and overrides.
    UnpackingPack,
    CheckingFiles,
    Downloading,
    ExtractingRuntime,
    /// Running a mod loader's installer step.
    PreparingLoader,
    Finalizing,
    CancelRequested,
    /// Waiting for the user to allow a download on a metered connection.
    AwaitingApproval,
}

/// A download that waits for the user's answer on a metered connection.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ApprovalRequest {
    pub bytes: u64,
    pub files: u64,
    pub reason: crate::traffic::Caution,
    /// Downloaded this month before this download.
    pub month_bytes: u64,
    /// 0 is no limit.
    pub monthly_limit_mib: u32,
}

/// Coalesced progress of one install/repair operation. Published without a new
/// state revision; `sequence` increases per operation.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct OperationProgress {
    pub session_epoch: String,
    pub operation_id: String,
    pub instance_id: Option<InstanceId>,
    pub kind: OperationKind,
    pub sequence: u64,
    pub revision: u64,
    pub phase: InstallState,
    pub downloaded_bytes: u64,
    pub total_download_bytes: Option<u64>,
    pub verified_files: u64,
    pub total_files: Option<u64>,
    pub bytes_per_second: Option<u64>,
    /// Names of the files being downloaded right now.
    pub current_files: Vec<String>,
    /// Set while the operation waits for the user's answer.
    pub approval: Option<ApprovalRequest>,
    pub timestamp: DateTime<Utc>,
}

/// Extra summary of a modpack install or update attached to [`OperationResult`].
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct PackOutcome {
    pub left_out: u64,
    pub kept_yours: u64,
    pub removed_by_you: u64,
    pub pinned: u64,
    pub updated: bool,
}

/// The one terminal outcome of an install/repair operation.
#[derive(Debug, Clone, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct OperationResult {
    pub operation_id: String,
    pub instance_id: Option<InstanceId>,
    pub kind: OperationKind,
    pub outcome: Outcome,
    pub error: Option<LauncherError>,
    pub finished_at: DateTime<Utc>,
    /// Files downloaded and network bytes received (including retries).
    pub downloaded_files: u64,
    pub network_bytes: u64,
    pub reused_files: u64,
    /// Summary of a modpack step when the operation installed or updated one.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub pack: Option<PackOutcome>,
}

/// Events pushed to the webview. Each carries the epoch and the revision it
/// produced so clients can detect gaps and refetch the snapshot.
#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct EventEnvelope<T: Serialize> {
    pub session_epoch: String,
    pub revision: u64,
    pub timestamp: DateTime<Utc>,
    #[serde(flatten)]
    pub body: T,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct InstanceChanged {
    pub instance: InstanceSummary,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct InstanceRemoved {
    pub instance_id: InstanceId,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct SettingsChanged {
    pub settings: SettingsView,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct AccountStateChanged {
    pub account: AccountSummary,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct GameStateChanged {
    pub current_run: Option<RunSummary>,
    pub last_run: Option<RunSummary>,
    pub active_operation: Option<ActiveActivity>,
    /// Every installation kept busy, also beside the active operation.
    pub busy_instances: Vec<InstanceId>,
    pub queue: Vec<QueuedOperation>,
    pub preparing_packs: Vec<PreparingPackView>,
    pub content_jobs: Vec<ContentJobView>,
    pub network: NetworkStatus,
    pub mirrored_hosts: Vec<String>,
    pub public_mirror: bool,
    pub quiet: crate::download::quiet::QuietView,
    pub route: crate::routes::RouteView,
    pub update: crate::update::UpdateView,
    /// Parental control: today's time and whether play is closed.
    pub parental: crate::parental::ParentalView,
}

/// Whether the launcher can reach the internet.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum NetworkStatus {
    /// Not checked yet.
    #[default]
    Unknown,
    Online,
    Offline,
}

/// An install or repair waiting for the running operation to end.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct QueuedOperation {
    pub queue_id: String,
    pub instance_id: InstanceId,
    pub kind: OperationKind,
    pub queued_at: DateTime<Utc>,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct OperationFinished {
    pub result: OperationResult,
    pub active_operation: Option<ActiveActivity>,
    /// Every installation kept busy, also beside the active operation.
    pub busy_instances: Vec<InstanceId>,
}

/// Backend events, named as in doc 06.
#[derive(Debug, Clone)]
pub enum BackendEvent {
    InstanceChanged(Box<EventEnvelope<InstanceChanged>>),
    InstanceRemoved(Box<EventEnvelope<InstanceRemoved>>),
    SettingsChanged(Box<EventEnvelope<SettingsChanged>>),
    GameStateChanged(Box<EventEnvelope<GameStateChanged>>),
    AccountStateChanged(Box<EventEnvelope<AccountStateChanged>>),
    /// Carries the current revision; does not advance it.
    OperationProgress(Box<OperationProgress>),
    OperationFinished(Box<EventEnvelope<OperationFinished>>),
}

impl BackendEvent {
    pub fn name(&self) -> &'static str {
        match self {
            Self::InstanceChanged(_) => "instance_changed",
            Self::InstanceRemoved(_) => "instance_removed",
            Self::SettingsChanged(_) => "settings_changed",
            Self::GameStateChanged(_) => "game_state_changed",
            Self::AccountStateChanged(_) => "account_state_changed",
            Self::OperationProgress(_) => "operation_progress",
            Self::OperationFinished(_) => "operation_finished",
        }
    }

    pub fn revision(&self) -> u64 {
        match self {
            Self::InstanceChanged(e) => e.revision,
            Self::InstanceRemoved(e) => e.revision,
            Self::SettingsChanged(e) => e.revision,
            Self::GameStateChanged(e) => e.revision,
            Self::AccountStateChanged(e) => e.revision,
            Self::OperationProgress(e) => e.revision,
            Self::OperationFinished(e) => e.revision,
        }
    }

    pub fn payload(&self) -> serde_json::Value {
        match self {
            Self::InstanceChanged(e) => serde_json::to_value(e),
            Self::InstanceRemoved(e) => serde_json::to_value(e),
            Self::SettingsChanged(e) => serde_json::to_value(e),
            Self::GameStateChanged(e) => serde_json::to_value(e),
            Self::AccountStateChanged(e) => serde_json::to_value(e),
            Self::OperationProgress(e) => serde_json::to_value(e),
            Self::OperationFinished(e) => serde_json::to_value(e),
        }
        .unwrap_or(serde_json::Value::Null)
    }
}
