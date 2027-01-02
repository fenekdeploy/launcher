//! Worlds with friends in the running launcher (plan W8). One [`Worlds`]
//! keeps what this computer does for a room: getting a world ready to host
//! (its server and Java), hosting it, or being a guest in someone's room. The
//! interface gets a [`WorldsView`] in the `worlds://state` event and asks for
//! rooms, members and invites with commands; the game is started into the
//! room with `worlds_play`.
//!
//! Only one room at a time: hosting and being a guest exclude each other, as
//! one hosting permit allows one world server.

use std::path::PathBuf;
use std::sync::{Arc, Mutex, PoisonError};
use std::time::{Duration, Instant};

use iroh::RelayMode;
#[cfg(not(target_os = "android"))]
use iroh::{EndpointAddr, EndpointId, SecretKey};
use serde::{Deserialize, Serialize};

use super::console::ConsoleLines;
use super::handoff::HandoffStatus;
#[cfg(not(target_os = "android"))]
use super::handoff::{self, HandoffPhase, HandoffRole};
use super::hosting::{self, Ending, RoomHost, Served, WorldServer};
use super::identity::Nick;
use super::joining::{self, RoomGuest, Route, Visit};
use super::ops::Commands;
use super::properties::{Difficulty, GameMode, WorldSettings};
use super::relays::{self, Place, Places, Relay, RelayTimes, Times};
use super::service::{self, Problem, Room, Token, WorldsClient};
use super::{health, host, install, pack, safety, tuple, update, world};
use crate::backup::store::{Reason, SnapshotInfo};
use crate::catalog::source::MetadataService;
use crate::download::{CancelToken, DownloadProgress, Executor, ExecutorConfig, ProgressSink};
use crate::error::{ErrorCode, LauncherError, LauncherResult};
use crate::install::service::{BoxFuture, LiveSource};
use crate::net::PublicClient;
use crate::runtime::RuntimeInstaller;
use crate::secrets::SecretString;
use crate::state::AppState;
use crate::storage::models::OperationKind;
use crate::storage::paths::{DataRoot, InstanceId, WorldId};
use crate::sync::lock;
#[cfg(not(target_os = "android"))]
use crate::tunnel::endpoint::bind_for;
use crate::tunnel::endpoint::{Reach, bind};
use crate::tunnel::frame::Refusal;

pub const STATE_EVENT: &str = "worlds://state";
/// Progress is told at most this often.
const PROGRESS_EVERY: Duration = Duration::from_millis(250);

/// What getting ready does now.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum Stage {
    /// Downloading or checking the world's server and its Java.
    Server,
    /// The world server starts and loads the world.
    Starting,
    /// The room's session starts and the tunnel opens.
    Opening,
    /// A guest asks for a place and connects to the host.
    Joining,
    /// The world is backed up before its mods are updated.
    BackingUp,
    /// The world's new mods start on a copy of that backup.
    Trying,
}

/// Whose save a map shows.
#[derive(Debug, Clone, serde::Deserialize)]
#[serde(tag = "kind", rename_all = "camelCase", deny_unknown_fields)]
pub enum MapOf {
    #[serde(rename_all = "camelCase")]
    Save {
        instance_id: InstanceId,
        save: String,
    },
    World {
        world: WorldId,
    },
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Preparing {
    pub room: String,
    pub stage: Stage,
    pub downloaded_bytes: u64,
    pub total_bytes: u64,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct HostingView {
    pub room: String,
    pub world: WorldId,
    pub phase: host::Phase,
    /// Players on the server now, the host included.
    pub players: Vec<String>,
    /// How each guest reaches this computer, by nick, once a path is chosen.
    pub paths: std::collections::BTreeMap<String, joining::PathKind>,
    /// Each guest's ping in milliseconds, by nick.
    pub pings: std::collections::BTreeMap<String, u32>,
    /// A guest who would host with a clearly smaller largest ping.
    pub better_host: Option<hosting::BetterHost>,
    pub ended: Option<Ending>,
    /// The lease lapsed (sleep, the service out of reach) while the server
    /// runs; a new session is being opened and guests will reconnect.
    pub reopening: bool,
    /// Whether the last stop saved the world cleanly, once the server exited.
    pub clean: Option<bool>,
    /// How the server keeps up, for the owner; None until looked at.
    pub health: Option<health::Health>,
    /// Its last restart by itself in this session.
    pub restart: Option<RestartView>,
    /// What the owner can do after too many crashes, with the ending
    /// [`Ending::GaveUp`].
    pub rescue: Option<RescueView>,
    /// Whether a game in a friend's world fits beside this one.
    pub beside: Beside,
}

/// Whether this computer has the memory for a game in a friend's world beside its own open
/// one, by whether that world has mods.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Beside {
    pub plain: bool,
    pub modded: bool,
}

/// Why the server restarted by itself.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum RestartWhy {
    Crashed,
    Hung,
}

/// The hosted server's last restart by itself.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct RestartView {
    /// When it crashed or was found hung, in Unix seconds.
    pub at: i64,
    pub why: RestartWhy,
    /// The mod its crash report names.
    #[serde(rename = "mod")]
    pub blamed: Option<String>,
    /// Restarts within the last hour, this one included.
    pub count: u32,
    pub limit: u32,
}

/// A backup the owner can go back to.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct RescueBackup {
    pub id: String,
    pub at: i64,
}

/// After too many crashes within the hour.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct RescueView {
    pub crashes: u32,
    #[serde(rename = "mod")]
    pub blamed: Option<String>,
    /// The blamed mod runs only on the server: it can be turned off here.
    pub mod_server_only: bool,
    pub backup: Option<RescueBackup>,
}

/// The connection check (variant 2 "Route", 2026-11-02).
#[derive(Debug, Clone, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Connection {
    /// The relays in the service's order, the first one the default.
    pub relays: Vec<RelayLook>,
    /// How long ago the times were measured, in seconds.
    pub measured_secs: Option<u64>,
    pub guest: Option<GuestLink>,
    pub network: Option<joining::Network>,
}

#[derive(Debug, Clone, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct RelayLook {
    /// The relay's listed address: the key, never shown.
    pub name: String,
    pub place: Option<Place>,
    /// This computer's round trip to it; none when it did not answer.
    pub ms: Option<u32>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct GuestLink {
    pub room: String,
    #[serde(flatten)]
    pub link: joining::Link,
}

#[derive(Debug, Clone, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct GuestView {
    pub room: String,
    pub connected: bool,
    /// Why the host refused the last login, if it did.
    pub refused: Option<Refusal>,
    /// Straight to the host or through the relay, once chosen.
    pub path: Option<joining::PathKind>,
    /// Where the relay of the host's gate stands, when the service said.
    pub relay_place: Option<Place>,
    /// The tunnel was lost and is being opened again.
    pub reconnecting: bool,
    /// The room no longer lets this computer in (closed, not a member).
    pub gave_up: bool,
}

/// What the interface shows about this computer's room.
#[derive(Debug, Clone, Default, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct WorldsView {
    pub preparing: Option<Preparing>,
    pub hosting: Option<HostingView>,
    pub guest: Option<GuestView>,
    /// Why the last start or join failed, as a problem name or error code.
    pub failed: Option<String>,
    /// A world is being backed up, restored, imported or exported.
    pub maintenance: bool,
    /// The game that runs now, as "Invite friends" sees it.
    pub solo: Option<super::solo::SoloView>,
    /// New worlds waiting for mods the catalog is still looking for.
    pub waiting: Vec<super::waiting::WaitingView>,
    /// Active or recently finished stopped-world host handoff on this computer.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub handoff: Option<HandoffStatus>,
}

/// A world kept on this computer.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct LocalWorld {
    pub id: WorldId,
    pub name: String,
    pub minecraft: String,
    pub eula_accepted: bool,
    pub server_installed: bool,
    pub settings: WorldSettings,
    pub created_at: chrono::DateTime<chrono::Utc>,
    pub last_run: Option<world::LastRun>,
    /// Whether the world has been played: only then is there a save to back
    /// up or export.
    pub played: bool,
    /// The mod loader of a world with mods, and how many mods it has.
    pub loader: Option<crate::loader::LoaderChoice>,
    pub mods: u32,
    /// Its generation of mods, and the installation they came from.
    pub generation: Option<u32>,
    pub source: Option<InstanceId>,
    /// Its mods were updated and it has not started with them yet.
    pub update_pending: bool,
    /// What the mod sandbox closes on this computer for its server; `None`
    /// where there is none to switch (a phone). The switch never claims more.
    pub sandbox_support: Option<crate::sandbox::Support>,
}

impl From<world::WorldFile> for LocalWorld {
    fn from(world: world::WorldFile) -> Self {
        let update_pending = update::pending(&world);
        Self {
            id: world.id,
            name: world.name,
            minecraft: world.minecraft,
            eula_accepted: world.eula_accepted_at.is_some(),
            server_installed: world.server.is_some(),
            settings: world.settings,
            created_at: world.created_at,
            last_run: world.last_run,
            played: false,
            loader: world.pack.as_ref().map(|p| p.loader.clone()),
            mods: world
                .pack
                .as_ref()
                .map_or(0, |p| u32::try_from(p.mods().count()).unwrap_or(u32::MAX)),
            generation: world.pack.as_ref().map(|p| p.generation),
            source: world.pack.as_ref().and_then(|p| p.source),
            update_pending,
            sandbox_support: crate::sandbox::OFFERED.then(crate::sandbox::support),
        }
    }
}

/// A deleted room: the file name of its world's final copy in the deleted
/// worlds' folder, None when it had no world played here.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct DeletedRoom {
    pub kept: Option<String>,
}

/// What the owner can change of a world kept here; the seed, its type and
/// hardcore are chosen once, when it is made. Applies the next time it opens.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct SettingsChange {
    pub difficulty: Difficulty,
    pub game_mode: GameMode,
    pub pvp: bool,
    pub max_players: u8,
    #[serde(default)]
    pub view_distance: Option<u8>,
    #[serde(default)]
    pub simulation_distance: Option<u8>,
    #[serde(default)]
    pub allow_flight: Option<bool>,
    /// "Keep the world open"; applies at once.
    #[serde(default)]
    pub keep_open: bool,
    /// The mod sandbox for its server; applies the next time it opens.
    #[serde(default)]
    pub sandbox: bool,
}

/// The hosted world, for keeping it open. Nicks stay out.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct DutyLook {
    pub room: String,
    pub name: String,
    pub keep_open: bool,
    /// This run of its server.
    pub run: String,
    /// Friends can play in it now.
    pub open: bool,
    /// Players on the server now, the host's own game included.
    pub players: usize,
    /// The server exited by itself.
    pub crashed: bool,
    /// The room is still open: a restart keeps it.
    pub room_open: bool,
}

/// A Minecraft version a world can be made for.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct VersionChoice {
    pub id: String,
    /// The name of a version of our own list: `Combat Test 8c`.
    pub name: Option<String>,
}

/// An installation a world with mods can be made from (W12).
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ModSource {
    pub instance_id: InstanceId,
    pub name: String,
    pub minecraft: String,
    pub loader: crate::loader::LoaderChoice,
    /// Mod files in its `mods` folder, enabled or not.
    pub mods: u32,
}

/// Why an installation of the player's cannot make a world with mods.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum Unfit {
    /// It has no mod loader: a world from it is a world without mods.
    NoLoader,
    /// OptiFine has no server.
    NoServer,
    /// Worlds with its loader do not work on this release, or it is a snapshot.
    Untested,
}

/// An installation of the player's that cannot make a world with mods, and why.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct UnfitSource {
    pub instance_id: InstanceId,
    pub name: String,
    pub minecraft: String,
    pub loader: Option<crate::loader::LoaderKind>,
    pub reason: Unfit,
}

/// The player's installations for a world with mods: the ones it can be made
/// from and the others with the reason, each by name.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ModSources {
    pub fit: Vec<ModSource>,
    pub unfit: Vec<UnfitSource>,
}

/// Why `loader` on `minecraft` cannot make a world with mods, if it cannot.
pub fn unfit(loader: Option<&crate::loader::LoaderChoice>, minecraft: &str) -> Option<Unfit> {
    let Some(loader) = loader else {
        return Some(Unfit::NoLoader);
    };
    if pack::tested_releases(loader.kind).is_none() {
        Some(Unfit::NoServer)
    } else if pack::offered(loader.kind, minecraft) {
        None
    } else {
        Some(Unfit::Untested)
    }
}

/// The player's installations, split by whether a world with mods can be made
/// from them; room installations are not theirs to pick.
pub fn mod_sources(state: &AppState) -> ModSources {
    let mut sources = ModSources::default();
    for instance in state
        .instance_ids()
        .into_iter()
        .filter_map(|id| state.instance(id))
        .filter(|i| i.world_room.is_none())
    {
        match unfit(instance.loader.as_ref(), &instance.version_id) {
            None => {
                if let Some(loader) = instance.loader.clone() {
                    sources.fit.push(ModSource {
                        instance_id: instance.id,
                        name: instance.display_name.clone(),
                        minecraft: instance.version_id.clone(),
                        loader,
                        mods: state.mod_count(instance.id),
                    });
                }
            }
            Some(reason) => sources.unfit.push(UnfitSource {
                instance_id: instance.id,
                name: instance.display_name.clone(),
                minecraft: instance.version_id.clone(),
                loader: instance.loader.as_ref().map(|l| l.kind),
                reason,
            }),
        }
    }
    sources.fit.sort_by_key(|s| s.name.to_lowercase());
    sources.unfit.sort_by_key(|s| s.name.to_lowercase());
    sources
}

struct Hosting {
    room: String,
    /// What a restart starts the server with again.
    java: install::ServerJava,
    server_heap_mib: u32,
    physical_memory_bytes: u64,
    /// The memory counted for the host's game beside the server (zero when it plays
    /// nowhere here), the same for a restart.
    game_heap_mib: u32,
    /// Holds the host's game to its share of the memory until the world closes.
    _game_limit: Vec<Arc<crate::state::RoomHeap>>,
    owner: Nick,
    restart: Mutex<Option<RestartView>>,
    rescue: Mutex<Option<RescueView>>,
    /// The room's view of the server, which keeps its operators.
    served: Arc<Served>,
    /// The way this computer's game reaches the server (finding 48).
    door: crate::tunnel::door::Door,
    host: RoomHost,
    /// How the server kept up at the last look ([`Worlds::look_at_health`]).
    health: Mutex<Option<health::Health>>,
}

impl Hosting {
    /// The world server now: a restart replaces it.
    fn server(&self) -> Arc<host::HostedServer> {
        self.served.current()
    }
}

#[derive(Default)]
struct Inner {
    preparing: Option<Preparing>,
    cancel: Option<CancelToken>,
    hosting: Option<Arc<Hosting>>,
    guest: Option<Arc<RoomGuest>>,
    /// Holds games to what the open world here leaves them while this computer is a guest
    /// too; none once either ends.
    guest_limit: Option<Arc<crate::state::RoomHeap>>,
    failed: Option<String>,
    told: Option<Instant>,
    /// A backup, restore, import or export runs ([`Worlds::claim`]).
    maintenance: bool,
    /// The relays the service listed last, with where they stand.
    listed: Option<(Vec<Relay>, Places)>,
    /// Active or recently finished host handoff status and its cancel token.
    handoff: Option<HandoffStatus>,
    handoff_cancel: Option<CancelToken>,
    /// A world server started and not yet the room's: one opening a room, or
    /// the new server of a restart. Stopping hosting and quitting stop
    /// it too, so it never runs on alone, holding the hosting permit.
    starting: Option<Arc<host::HostedServer>>,
}

/// Holds `server` as [`Inner::starting`] while it gets ready; lets go of it
/// when dropped, unless something else already took it.
struct Starting<'a> {
    worlds: &'a Worlds,
    server: Arc<host::HostedServer>,
}

impl<'a> Starting<'a> {
    fn hold(worlds: &'a Worlds, server: &Arc<host::HostedServer>) -> Self {
        lock(&worlds.inner).starting = Some(Arc::clone(server));
        Self {
            worlds,
            server: Arc::clone(server),
        }
    }

    /// Whether the server is still this one's: false once hosting was
    /// stopped (or the launcher quits) while it got ready.
    fn kept(inner: &Inner, server: &Arc<host::HostedServer>) -> bool {
        inner
            .starting
            .as_ref()
            .is_some_and(|s| Arc::ptr_eq(s, server))
    }
}

impl Drop for Starting<'_> {
    fn drop(&mut self) {
        let mut inner = lock(&self.worlds.inner);
        if Self::kept(&inner, &self.server) {
            inner.starting = None;
        }
    }
}

/// How long a receiver keeps the files of a handoff that did not finish, so
/// accepting it again goes on from them: as long as an offer lives.
#[cfg(not(target_os = "android"))]
const HANDOFF_FILES_KEPT: Duration = Duration::from_secs(2 * 60 * 60);

/// Ends a task when dropped, on every way out of the work that started it.
#[cfg(not(target_os = "android"))]
struct AbortOnDrop(tokio::task::JoinHandle<()>);

#[cfg(not(target_os = "android"))]
impl Drop for AbortOnDrop {
    fn drop(&mut self) {
        self.0.abort();
    }
}

fn stopped_while_starting() -> LauncherError {
    LauncherError::new(
        ErrorCode::OperationInterrupted,
        "Hosting was stopped while the world started.",
    )
}

type Emit = Box<dyn Fn(&WorldsView) + Send + Sync>;

pub struct Worlds {
    pub client: Arc<WorldsClient>,
    root: Option<DataRoot>,
    metadata: Option<Arc<MetadataService<PublicClient>>>,
    source: Option<Arc<LiveSource>>,
    runtimes: Option<RuntimeInstaller>,
    executor: Option<Executor>,
    /// This computer's round trips to the relays.
    relay_times: RelayTimes,
    inner: Mutex<Inner>,
    emit: Emit,
    /// The player's own single-player game opened for friends.
    pub(super) solo: super::solo::Solo,
    /// New worlds that wait for their mods.
    pub(super) waiting: super::waiting::Waiting,
}

/// The detail of a refusal that names what this computer is busy with, a word of
/// [`crate::stats::usage::WORLD_BUSY`].
pub const BUSY_WITH: &str = "busyWith";

pub(super) fn busy(with: &str) -> LauncherError {
    LauncherError::new(
        ErrorCode::AppBusy,
        "This computer is already in a room. Leave it first.",
    )
    .with_detail(BUSY_WITH, with)
}

/// The room this computer is in or getting ready for, or the change of a world's files
/// that runs: why it cannot be in another one now.
fn taken(inner: &Inner) -> Option<LauncherError> {
    if inner.preparing.is_some() || inner.handoff_cancel.is_some() {
        Some(busy("preparing"))
    } else if inner.hosting.is_some() {
        Some(busy("hosting"))
    } else if inner.guest.is_some() {
        Some(busy("guest"))
    } else if inner.maintenance {
        Some(changing())
    } else {
        None
    }
}

/// Whether `stage` of `room` goes beside the room hosted here or the one this computer is a
/// guest in: the player's own open world, whose server runs apart from the game, and one
/// friend's world go together.
fn goes_beside(stage: Stage, room: &str, hosting: Option<&str>, guest: Option<&str>) -> bool {
    match (stage, hosting, guest) {
        (Stage::Joining, Some(here), None) | (Stage::Server, None, Some(here)) => here != room,
        _ => false,
    }
}

/// Why this computer cannot begin `stage` for `room` now.
fn in_the_way(inner: &Inner, room: &str, stage: Stage) -> Option<LauncherError> {
    let hosting = inner.hosting.as_ref().map(|h| h.room.as_str());
    let guest = inner.guest.as_ref().map(|g| g.room());
    let idle = inner.preparing.is_none() && inner.handoff_cancel.is_none() && !inner.maintenance;
    if idle && goes_beside(stage, room, hosting, guest) {
        None
    } else {
        taken(inner)
    }
}

pub(super) fn changing() -> LauncherError {
    LauncherError::new(
        ErrorCode::AppBusy,
        "A world is being copied. Wait for it to finish.",
    )
    .with_detail(BUSY_WITH, "changing")
}

pub(super) fn called_off() -> LauncherError {
    LauncherError::new(
        ErrorCode::OperationCancelled,
        "The world change was interrupted.",
    )
}

fn hosted() -> LauncherError {
    LauncherError::new(
        ErrorCode::AppBusy,
        "This world is open right now. Close it first.",
    )
    .with_detail(BUSY_WITH, "world_open")
}

/// Runs file work off the async threads.
pub(super) async fn blocking<T: Send + 'static>(
    work: impl FnOnce() -> LauncherResult<T> + Send + 'static,
) -> LauncherResult<T> {
    tokio::task::spawn_blocking(work)
        .await
        .map_err(|_| LauncherError::internal("The world change was interrupted."))?
}

/// The one backup, restore, import or export at a time; released on drop.
/// A quiet one (tidying up while listing) is not shown.
struct Claim<'a> {
    worlds: &'a Worlds,
    quiet: bool,
}

impl Drop for Claim<'_> {
    fn drop(&mut self) {
        lock(&self.worlds.inner).maintenance = false;
        if !self.quiet {
            self.worlds.tell();
        }
    }
}

/// The name a failure is shown by: the service's problem, else the error code.
pub(super) fn failure_name(error: &LauncherError) -> String {
    let problem = error
        .safe_details
        .as_ref()
        .and_then(|d| d.get("worldsProblem"))
        .and_then(|p| match p {
            crate::error::SafeValue::Text(name) => Some(name.as_str()),
            _ => None,
        });
    problem.map_or_else(
        || {
            serde_json::to_value(error.code)
                .ok()
                .and_then(|v| v.as_str().map(str::to_owned))
                .unwrap_or_default()
        },
        str::to_owned,
    )
}

/// Where an endpoint reaches peers when no direct path is found: through
/// `relays`; `relay_only` keeps every path on them, so the other side never
/// learns this computer's addresses (A13).
fn relay_reach(relays: &[Relay], relay_only: bool) -> Reach {
    let relays = RelayMode::custom(relays.iter().map(|r| r.url.clone()));
    if relay_only {
        Reach::RelayOnly(relays)
    } else {
        Reach::Network(relays)
    }
}

/// The host's gates: an endpoint on each relay, the default relay's first.
pub(super) async fn bind_gates(
    relays: &[Relay],
    times: &Times,
    relay_only: bool,
) -> LauncherResult<Vec<hosting::Gate>> {
    let mut gates = Vec::with_capacity(relays.len());
    for relay in relays {
        let endpoint = bind(relay_reach(std::slice::from_ref(relay), relay_only), true).await;
        let endpoint = match endpoint {
            Ok(endpoint) => endpoint,
            Err(error) => {
                for gate in gates {
                    let hosting::Gate { endpoint, .. } = gate;
                    endpoint.close().await;
                }
                return Err(error);
            }
        };
        gates.push(hosting::Gate {
            endpoint,
            relay: Some(relay.name.clone()),
            rtt_ms: times.get(&relay.name).copied(),
        });
    }
    Ok(gates)
}

/// The game name of the signed-in launcher account.
pub fn nick_of(state: &AppState) -> Result<Nick, Problem> {
    let account = state
        .accounts_file()
        .launcher_account
        .ok_or(Problem::SignedOut)?;
    Nick::parse(&account.nick).map_err(|_| Problem::NickUnfit)
}

impl Worlds {
    pub fn new(
        app_version: &str,
        root: Option<DataRoot>,
        metadata: Option<Arc<MetadataService<PublicClient>>>,
        source: Option<Arc<LiveSource>>,
        token: Arc<dyn Token>,
        emit: Emit,
    ) -> Result<Self, String> {
        let client = WorldsClient::new(
            app_version,
            super::service::base(),
            crate::auth::vault::system_store(),
            token,
            &device_name(),
        )?;
        let (runtimes, executor) = match &root {
            Some(root) => {
                let transport = crate::download::transport::HttpTransport::public(app_version)
                    .map_err(|e| e.message)?;
                (
                    Some(RuntimeInstaller::new(
                        root.clone(),
                        transport.clone(),
                        ExecutorConfig::patient(),
                    )),
                    Some(Executor::new(
                        transport,
                        root.clone(),
                        ExecutorConfig::patient(),
                    )),
                )
            }
            None => (None, None),
        };
        Ok(Self {
            client: Arc::new(client),
            root,
            metadata,
            source,
            runtimes,
            executor,
            relay_times: RelayTimes::new(app_version)?,
            inner: Mutex::new(Inner::default()),
            emit,
            solo: super::solo::Solo::default(),
            waiting: super::waiting::Waiting::default(),
        })
    }

    /// The relays from the service (the default one when it cannot say, or
    /// a test build's own), with this computer's times to them.
    pub(super) async fn relays(&self) -> (Vec<Relay>, Times) {
        let relays = self.listed().await;
        let times = self.relay_times.times(&relays).await;
        (relays, times)
    }

    /// The relays from the service, kept with their places for the
    /// interface; the ones it listed before, or the default, when it cannot
    /// say.
    async fn listed(&self) -> Vec<Relay> {
        if relays::test_build() {
            return relays::default_list();
        }
        match self.client.relays().await {
            Ok((listed, places)) => {
                let relays = relays::parse(&listed);
                let places = relays::places(&relays, &places);
                lock(&self.inner).listed = Some((relays.clone(), places));
                relays
            }
            Err(_) => lock(&self.inner)
                .listed
                .as_ref()
                .map_or_else(relays::default_list, |(relays, _)| relays.clone()),
        }
    }

    /// What the connection check shows: each relay with where it stands and
    /// this computer's time to it, the guest's tunnel and what the network
    /// allows. `again` measures the times anew (not more often than
    /// [`relays::AGAIN_EVERY`]).
    pub async fn connection(&self, again: bool) -> Connection {
        let relays = self.listed().await;
        let (times, measured) = if again {
            self.relay_times.again(&relays).await
        } else {
            self.relay_times.times_and_age(&relays).await
        };
        let (places, guest) = {
            let inner = lock(&self.inner);
            let places = inner
                .listed
                .as_ref()
                .map(|(_, p)| p.clone())
                .unwrap_or_default();
            (places, inner.guest.clone())
        };
        Connection {
            relays: relays
                .into_iter()
                .map(|relay| RelayLook {
                    place: places.get(&relay.name).cloned(),
                    ms: times.get(&relay.name).copied(),
                    name: relay.name,
                })
                .collect(),
            measured_secs: measured.map(|age| age.as_secs()),
            guest: guest.as_ref().map(|g| GuestLink {
                room: g.room().to_owned(),
                link: g.link(),
            }),
            network: guest.as_ref().and_then(|g| g.network()),
        }
    }

    pub(super) fn root(&self) -> LauncherResult<&DataRoot> {
        self.root
            .as_ref()
            .ok_or_else(LauncherError::storage_unavailable)
    }

    /// The Minecraft versions a world can be made for, newest first: the
    /// catalog's releases from 1.7.6 on, and its snapshots from 14w17a when
    /// `snapshots`; then, when `special`, the versions of our own list
    /// with a server from 1.7.6's day on, in the list's order. Empty
    /// without a catalog.
    pub async fn versions(&self, snapshots: bool, special: bool) -> Vec<VersionChoice> {
        let Some(metadata) = &self.metadata else {
            return Vec::new();
        };
        let (catalog, ..) = metadata.catalog(false).await;
        let entries = catalog.map(|c| c.versions).unwrap_or_default();
        let (ours, mojang): (Vec<_>, Vec<_>) = entries
            .into_iter()
            .filter(|e| tuple::of_entry(e).is_some())
            .partition(|e| e.special.is_some());
        let mojang = mojang
            .into_iter()
            .filter(|e| match e.version_type.as_str() {
                "release" => true,
                "snapshot" => snapshots,
                _ => false,
            });
        let ours = ours.into_iter().filter(|_| special);
        mojang
            .chain(ours)
            .map(|e| VersionChoice {
                name: e.special.map(|s| s.name),
                id: e.id,
            })
            .collect()
    }

    /// Whether `minecraft` is a version of our own list a world can be made
    /// for, which only the catalog says.
    async fn special(&self, minecraft: &str) -> bool {
        let Some(metadata) = &self.metadata else {
            return false;
        };
        let (catalog, ..) = metadata.catalog(false).await;
        catalog
            .as_ref()
            .and_then(|c| c.find(minecraft))
            .is_some_and(|e| e.special.is_some() && tuple::of_entry(e).is_some())
    }

    pub fn view(&self) -> WorldsView {
        // The game's view first: its lock is never held with this one.
        let (solo, waiting) = (self.solo.view(), self.waiting.view());
        view_of(&lock(&self.inner), solo, waiting)
    }

    pub(super) fn tell(&self) {
        let (solo, waiting) = (self.solo.view(), self.waiting.view());
        let view = {
            let mut inner = lock(&self.inner);
            inner.told = Some(Instant::now());
            view_of(&inner, solo, waiting)
        };
        (self.emit)(&view);
    }

    /// Why this computer cannot open a room now: it is in one, getting
    /// ready for one, or changing a world.
    pub(super) fn occupied(&self) -> Option<LauncherError> {
        taken(&lock(&self.inner))
    }

    pub(super) fn on_change(self: &Arc<Self>) -> Arc<dyn Fn() + Send + Sync> {
        let worlds = Arc::downgrade(self);
        Arc::new(move || {
            if let Some(worlds) = worlds.upgrade() {
                worlds.tell();
            }
        })
    }

    fn set_stage(&self, room: &str, stage: Stage) {
        lock(&self.inner).preparing = Some(Preparing {
            room: room.to_owned(),
            stage,
            downloaded_bytes: 0,
            total_bytes: 0,
        });
        self.tell();
    }

    /// Claims the one room this computer may be in, for getting ready.
    fn begin(&self, room: &str, stage: Stage) -> LauncherResult<CancelToken> {
        let cancel = CancelToken::new();
        // The player's own world opened for friends is a room too.
        if self.solo.busy() {
            return Err(busy("own_world"));
        }
        {
            let mut inner = lock(&self.inner);
            if let Some(error) = in_the_way(&inner, room, stage) {
                return Err(error);
            }
            if inner.starting.is_some() {
                return Err(busy("preparing"));
            }
            inner.preparing = Some(Preparing {
                room: room.to_owned(),
                stage,
                downloaded_bytes: 0,
                total_bytes: 0,
            });
            inner.cancel = Some(cancel.clone());
            inner.failed = None;
        }
        self.tell();
        Ok(cancel)
    }

    fn finish(&self, result: &LauncherResult<()>) {
        {
            let mut inner = lock(&self.inner);
            inner.preparing = None;
            inner.cancel = None;
            inner.failed = result.as_ref().err().map(failure_name);
        }
        self.tell();
    }

    /// Claims the one change of a world's files. Refused while a room gets
    /// ready (its world may be the one) and while `world` is hosted.
    fn claim(&self, world: Option<WorldId>) -> LauncherResult<Claim<'_>> {
        self.claim_as(world, false)
    }

    fn claim_as(&self, world: Option<WorldId>, quiet: bool) -> LauncherResult<Claim<'_>> {
        {
            let mut inner = lock(&self.inner);
            // A handoff backs up, reads or writes a world without a claim of
            // its own, so no other change of a world runs beside it.
            if inner.maintenance || inner.preparing.is_some() || inner.handoff_cancel.is_some() {
                return Err(changing());
            }
            // A server that outlived the previous launcher writes its world.
            if world.is_some_and(host::survivor_writes) {
                return Err(hosted());
            }
            // A server still starting writes its world, whoever hosts it now.
            if let (Some(world), Some(server)) = (world, inner.starting.as_ref())
                && server.world_id() == world
            {
                return Err(hosted());
            }
            if let (Some(world), Some(hosting)) = (world, inner.hosting.as_ref()) {
                let server = hosting.server().status();
                // `clean` is set once the exit is written down. A room still
                // open waits for a restart, whose server writes the world.
                if server.world_id == world
                    && (server.clean.is_none()
                        || hosting.served.is_restarting()
                        || hosting.host.ended().is_none())
                {
                    return Err(hosted());
                }
            }
            inner.maintenance = true;
        }
        if !quiet {
            self.tell();
        }
        Ok(Claim {
            worlds: self,
            quiet,
        })
    }

    /// Stops getting ready (a download in progress ends at once).
    pub fn cancel(&self) {
        if let Some(cancel) = lock(&self.inner).cancel.as_ref() {
            cancel.cancel();
        }
    }

    /// The worlds kept on this computer, newest first.
    /// A backup, restore or import an exit cut short is finished first.
    pub fn local(&self) -> LauncherResult<Vec<LocalWorld>> {
        let root = self.root()?;
        let claim = self.claim_as(None, true).ok();
        if claim.is_some() {
            // Copies an update was tried on when the launcher exited.
            for trial in world::trials(root) {
                let _ = std::fs::remove_dir_all(root.world_dir(trial.id));
            }
            // Files of handoffs that ended without a world: none runs now, and
            // after two hours none can go on.
            #[cfg(not(target_os = "android"))]
            handoff::manifest::remove_stale(root, HANDOFF_FILES_KEPT);
        }
        let mut worlds: Vec<LocalWorld> = world::list(root)
            .into_iter()
            .filter_map(|mut found| {
                if claim.is_some()
                    && found.mutation.is_some()
                    && let Ok(false) = safety::recover(root, &mut found)
                {
                    return None;
                }
                let played = safety::played(root, found.id);
                Some(LocalWorld {
                    played,
                    ..LocalWorld::from(found)
                })
            })
            .collect();
        drop(claim);
        worlds.sort_by_key(|w| std::cmp::Reverse(w.created_at));
        Ok(worlds)
    }

    /// Changes what the owner may of a world kept here (see [`SettingsChange`]).
    /// Not while a backup, restore or update changes it.
    pub fn change_settings(
        &self,
        world: WorldId,
        change: SettingsChange,
    ) -> LauncherResult<LocalWorld> {
        let root = self.root()?;
        let _claim = self.claim_as(None, true)?;
        let mut found = world::load(root, world)?;
        let settings = WorldSettings {
            difficulty: change.difficulty,
            game_mode: change.game_mode,
            pvp: change.pvp,
            max_players: change.max_players,
            view_distance: change
                .view_distance
                .filter(|&v| v != super::properties::DEFAULT_VIEW_DISTANCE),
            simulation_distance: change
                .simulation_distance
                .filter(|&v| v != super::properties::DEFAULT_SIMULATION_DISTANCE),
            allow_flight: change.allow_flight,
            keep_open: change.keep_open,
            sandbox: change.sandbox,
            ..found.settings.clone()
        };
        settings.validate()?;
        found.settings = settings;
        world::save(root, &found)?;
        let played = safety::played(root, world);
        Ok(LocalWorld {
            played,
            ..LocalWorld::from(found)
        })
    }

    /// Sets who of the room may use commands in a world kept here:
    /// saved with the world for its next opening, and applied at once to the
    /// world open now. Not while a backup, restore or update changes it.
    pub fn set_commands(&self, world: WorldId, commands: Commands) -> LauncherResult<LocalWorld> {
        commands.validate()?;
        let root = self.root()?;
        let _claim = self.claim_as(None, true)?;
        let mut found = world::load(root, world)?;
        found.settings.commands = commands.clone();
        found.settings.validate()?;
        world::save(root, &found)?;
        let hosting = lock(&self.inner).hosting.clone();
        if let Some(hosting) = hosting.filter(|h| h.server().world_id() == world) {
            // A server that stopped meanwhile takes the choice at its next start.
            let _ = hosting.served.set_commands(commands);
        }
        let played = safety::played(root, world);
        Ok(LocalWorld {
            played,
            ..LocalWorld::from(found)
        })
    }

    /// The console of the world this computer hosts for `room`: its lines
    /// numbered above `after`. None when it hosts no world of that room.
    pub fn console(&self, room: &str, after: u64) -> Option<ConsoleLines> {
        let inner = lock(&self.inner);
        let hosting = inner.hosting.as_ref().filter(|h| h.room == room)?;
        Some(hosting.server().console(after))
    }

    /// A command into the console of the world hosted here for `room`.
    pub fn console_command(&self, room: &str, text: &str) -> LauncherResult<()> {
        let server = {
            let inner = lock(&self.inner);
            let hosting = inner
                .hosting
                .as_ref()
                .filter(|h| h.room == room && h.server().status().phase != host::Phase::Exited)
                .ok_or_else(|| {
                    LauncherError::invalid_input("The world isn’t open on this computer.")
                })?;
            hosting.server()
        };
        server.console_command(text)
    }

    /// Deletes a room for everyone, and its world and backups on this
    /// computer: the owner's step, never while the world is open or changing.
    /// The world is first kept as a zip in the deleted worlds' folder; when
    /// that fails, nothing is deleted.
    pub async fn delete_room(&self, room: &str) -> LauncherResult<DeletedRoom> {
        let found = self.client.room(room).await?;
        if found.role != "owner" {
            return Err(Problem::Forbidden.into());
        }
        if lock(&self.inner)
            .hosting
            .as_ref()
            .is_some_and(|h| h.room == room)
        {
            return Err(hosted());
        }
        let local = self.local_world_of(&found).map(|w| w.id);
        let claim = self.claim(local)?;
        // The final copy first: a room that stays is better than a world lost.
        let kept = match local {
            Some(world) => {
                let root = self.root()?.clone();
                blocking(move || safety::keep_final(&root, world)).await?
            }
            None => None,
        };
        self.client.delete_room(room).await?;
        if let Some(world) = local {
            let root = self.root()?.clone();
            blocking(move || safety::forget(&root, world)).await?;
        }
        drop(claim);
        Ok(DeletedRoom {
            kept: kept
                .as_deref()
                .and_then(|p| p.file_name())
                .map(|n| n.to_string_lossy().into_owned()),
        })
    }

    /// The world's backups, newest first.
    /// The mods of a world on this computer, by name (blocking).
    pub fn world_mods(&self, world: WorldId) -> LauncherResult<Vec<pack::WorldMod>> {
        let root = self.root()?;
        Ok(pack::world_mods(root, &world::load(root, world)?))
    }

    pub fn backups(&self, world: WorldId) -> LauncherResult<Vec<SnapshotInfo>> {
        let root = self.root()?;
        world::load(root, world)?;
        Ok(safety::list(root, world))
    }

    /// Backs up the stopped world now.
    pub async fn back_up(&self, world: WorldId) -> LauncherResult<SnapshotInfo> {
        let _claim = self.claim(Some(world))?;
        let root = self.root()?.clone();
        blocking(move || safety::backup(&root, world, Reason::Manual))
            .await?
            .ok_or_else(|| LauncherError::internal("The backup wasn’t made."))
    }

    /// Puts a backup in place of the stopped world, backing it up first.
    pub async fn restore(&self, world: WorldId, backup: String) -> LauncherResult<()> {
        let _claim = self.claim(Some(world))?;
        let root = self.root()?.clone();
        blocking(move || safety::restore(&root, world, &backup)).await
    }

    /// Turns a server-only mod of the stopped world off on its server, or on
    /// again: the mod named `name` as the room page or a crash report
    /// names it. Guests keep their mods, so only server-only mods are taken.
    pub async fn server_mod(&self, world: WorldId, name: String, on: bool) -> LauncherResult<()> {
        let _claim = self.claim(Some(world))?;
        let root = self.root()?.clone();
        blocking(move || {
            let mut found = world::load(&root, world)?;
            let jar = pack::server_only_jar(&found, &name).ok_or_else(|| {
                LauncherError::invalid_input("This world doesn’t have that server mod.")
            })?;
            found.server_off.retain(|o| *o != jar);
            if !on {
                found.server_off.push(jar);
            }
            world::save(&root, &found)?;
            pack::place_server(&root, &found)
        })
        .await
    }

    /// Writes the stopped world as a zip; returns its size.
    pub async fn export(&self, world: WorldId, destination: PathBuf) -> LauncherResult<u64> {
        let _claim = self.claim(Some(world))?;
        let root = self.root()?.clone();
        blocking(move || safety::export(&root, world, &destination)).await
    }

    /// What the server pack window shows for `source`.
    pub async fn server_pack_preview(
        &self,
        state: &AppState,
        mods: &crate::mods::Mods,
        source: super::server_pack::run::Source,
    ) -> LauncherResult<super::server_pack::run::Preview> {
        let root = self.root()?.clone();
        super::server_pack::run::preview(state, mods, &root, source).await
    }

    /// Makes a server pack at `target` and checks it. A world with
    /// friends is held as for an export: not while it is hosted, backed up or
    /// changed. `on_stage` hears "preparing", "writing" and "checking".
    #[allow(clippy::too_many_arguments)]
    pub async fn server_pack(
        &self,
        state: &AppState,
        mods: &crate::mods::Mods,
        request: super::server_pack::run::Request,
        target: super::server_pack::run::Target,
        cancel: &CancelToken,
        sink: &dyn ProgressSink,
        on_stage: Arc<dyn Fn(&'static str) + Send + Sync>,
    ) -> LauncherResult<super::server_pack::run::Made> {
        use super::server_pack::run;
        let world = match request.source {
            run::Source::World(id) => Some(id),
            run::Source::Instance(_) => None,
        };
        let _claim = self.claim(world)?;
        let root = self.root()?.clone();
        let (Some(metadata), Some(source), Some(runtimes), Some(executor)) =
            (&self.metadata, &self.source, &self.runtimes, &self.executor)
        else {
            return Err(LauncherError::storage_unavailable());
        };
        let tidy_root = root.clone();
        blocking(move || {
            run::tidy(&tidy_root);
            Ok(())
        })
        .await?;
        on_stage("preparing");
        let gathered = run::gather(state, mods, &root, &request).await?;
        let tools = run::Tools {
            root: &root,
            metadata,
            source,
            runtimes,
            executor,
        };
        let ready = run::ready(&tools, state, &gathered, &request, cancel, sink).await?;
        on_stage("writing");
        let cancel = cancel.clone();
        let made = blocking(move || {
            let checking = || on_stage("checking");
            let made = run::write_and_check(&root, &ready, &target, &cancel, &checking);
            drop(gathered);
            made
        })
        .await?;
        Ok(made)
    }

    /// The installations whose single-player worlds can be imported.
    pub fn importable(&self, state: &AppState) -> LauncherResult<Vec<safety::Importable>> {
        let instances: Vec<_> = state
            .instance_ids()
            .into_iter()
            .filter_map(|id| state.instance(id))
            .collect();
        Ok(safety::importable(self.root()?, &instances))
    }

    /// A save seen from above (see [`super::map`]): a single-player one of an
    /// installation, or a world's own. None when it shows too little.
    pub fn map(&self, state: &AppState, of: &MapOf) -> LauncherResult<Option<String>> {
        let root = self.root()?;
        let dir = match of {
            MapOf::Save { instance_id, save } => {
                if !crate::backup::store::valid_world_name(save)
                    || state.instance(*instance_id).is_none()
                {
                    return Err(LauncherError::invalid_input("This world name is invalid."));
                }
                root.game_dir(*instance_id).join("saves").join(save)
            }
            MapOf::World { world } => {
                world::load(root, *world)?;
                safety::save_dir(root, *world)
            }
        };
        Ok(super::map::render(&dir))
    }

    /// Makes a world from a copy of a single-player world and its room. The
    /// installation must not be running; the original stays as it is. A world
    /// of an installation with a mod loader takes its mods (W12). A room the
    /// service refuses leaves no world behind.
    #[allow(clippy::too_many_arguments)]
    pub(super) async fn import(
        &self,
        state: &AppState,
        mods: &crate::mods::Mods,
        instance: InstanceId,
        save: String,
        name: String,
        description: &str,
        wanted: &(dyn Fn() -> bool + Sync),
    ) -> Result<Room, pack::Unbuilt> {
        check_description(description)?;
        let root = self.root()?.clone();
        let instance = state
            .instance(instance)
            .ok_or_else(LauncherError::instance_not_found)?;
        let created = {
            let _claim = self.claim(None)?;
            let permit = state
                .activity()
                .hold_instance(OperationKind::Backup, instance.id)?;
            let built = match &instance.loader {
                Some(loader) => {
                    Some(build_pack(&self.client, state, mods, &root, &instance, loader).await?)
                }
                None => None,
            };
            let root = root.clone();
            let created = blocking(move || {
                let created = safety::import(&root, &instance, &save, &name)?;
                with_pack(&root, created, built)
            })
            .await;
            drop(permit);
            created?
        };
        Ok(self.open_room(&root, &created, description, wanted).await?)
    }

    /// Creates a world on this computer and its room; with `from`, a world
    /// with the mods of that installation, on its Minecraft version (W12). A
    /// room the service refuses leaves no world behind.
    #[allow(clippy::too_many_arguments)]
    pub(super) async fn create(
        &self,
        state: &AppState,
        mods: &crate::mods::Mods,
        name: &str,
        description: &str,
        minecraft: &str,
        settings: WorldSettings,
        from: Option<InstanceId>,
        wanted: &(dyn Fn() -> bool + Sync),
    ) -> Result<Room, pack::Unbuilt> {
        let root = self.root()?.clone();
        check_description(description)?;
        let created = match from {
            None => {
                let special = self.special(minecraft).await;
                let (root, name, minecraft) = (root.clone(), name.to_owned(), minecraft.to_owned());
                blocking(move || world::create_as(&root, &name, &minecraft, special, settings))
                    .await?
            }
            Some(id) => {
                let instance = state
                    .instance(id)
                    .ok_or_else(LauncherError::instance_not_found)?;
                let loader = instance.loader.clone().ok_or_else(|| {
                    LauncherError::invalid_input("This installation has no mod loader.")
                })?;
                // Its files are read while the world is made: not while it runs.
                let permit = state
                    .activity()
                    .hold_instance(OperationKind::Backup, instance.id)?;
                let built =
                    build_pack(&self.client, state, mods, &root, &instance, &loader).await?;
                let (root, name) = (root.clone(), name.to_owned());
                let created = blocking(move || {
                    let created = world::create(&root, &name, &instance.version_id, settings)?;
                    with_pack(&root, created, Some(built))
                })
                .await;
                drop(permit);
                created?
            }
        };
        Ok(self.open_room(&root, &created, description, wanted).await?)
    }

    /// The room of a world just made here. Refused, or not `wanted` any more (called off,
    /// or another player signed in, while its files were made), the world goes again.
    async fn open_room(
        &self,
        root: &DataRoot,
        created: &world::WorldFile,
        description: &str,
        wanted: &(dyn Fn() -> bool + Sync),
    ) -> LauncherResult<Room> {
        let made = if wanted() {
            self.client
                .create_room(
                    &created.name,
                    description.trim(),
                    &created.id.to_string(),
                    &created.minecraft,
                    super::service::RoomKind::World,
                )
                .await
                .map_err(LauncherError::from)
        } else {
            Err(called_off())
        };
        let refused = match made {
            Ok(room) if wanted() => return Ok(room),
            Ok(room) => {
                // A room that cannot be taken back keeps its world.
                if self.client.delete_room(&room.id).await.is_err() {
                    return Ok(room);
                }
                called_off()
            }
            Err(error) => error,
        };
        let _ = std::fs::remove_dir_all(root.world_dir(created.id));
        Err(refused)
    }

    /// The world of a room this computer keeps, if any.
    pub fn local_world_of(&self, room: &Room) -> Option<world::WorldFile> {
        let id = room.world.as_deref()?.parse::<WorldId>().ok()?;
        world::load(self.root().ok()?, id).ok()
    }

    /// Puts a world's client mods into the host's room installation.
    pub async fn place_client(
        &self,
        world: &world::WorldFile,
        instance: InstanceId,
    ) -> LauncherResult<()> {
        let root = self.root()?.clone();
        let world = world.clone();
        blocking(move || pack::place_client(&root, &world, &root.game_dir(instance))).await
    }

    pub fn accept_eula(&self, world: WorldId) -> LauncherResult<LocalWorld> {
        world::accept_eula(self.root()?, world).map(LocalWorld::from)
    }

    /// The installation and the world a mods update of `world` would use:
    /// the world must have mods and be kept here; the installation must be
    /// the player's, on the world's Minecraft version.
    fn update_source(
        &self,
        state: &AppState,
        world: WorldId,
        instance: InstanceId,
    ) -> LauncherResult<(world::WorldFile, crate::storage::models::InstanceFile)> {
        let found = world::load(self.root()?, world)?;
        if found.pack.is_none() {
            return Err(LauncherError::invalid_input(
                "This world has no mods. Make a new world from the installation.",
            ));
        }
        let instance = state
            .instance(instance)
            .ok_or_else(LauncherError::instance_not_found)?;
        if instance.world_room.is_some() || instance.loader.is_none() {
            return Err(LauncherError::invalid_input(
                "This installation has no mod loader.",
            ));
        }
        if instance.version_id != found.minecraft {
            return Err(LauncherError::invalid_input(
                "The installation uses a different Minecraft version than the world.",
            ));
        }
        Ok((found, instance))
    }

    /// What updating `world`'s mods from the installation `instance` would
    /// change (W12). Nothing changes yet.
    pub async fn update_preview(
        &self,
        state: &AppState,
        mods: &crate::mods::Mods,
        world: WorldId,
        instance: InstanceId,
    ) -> LauncherResult<update::Preview> {
        let (found, instance) = self.update_source(state, world, instance)?;
        let root = self.root()?.clone();
        let loader = instance
            .loader
            .clone()
            .ok_or_else(LauncherError::instance_not_found)?;
        let permit = state
            .activity()
            .hold_instance(OperationKind::Backup, instance.id)?;
        let built = build_pack(&self.client, state, mods, &root, &instance, &loader).await?;
        let preview = blocking(move || update::preview(&root, &found, &built)).await;
        drop(permit);
        preview
    }

    /// Updates the mods of `room`'s stopped world from the installation
    /// `instance`, when it is still the change `expected` names (W12): the
    /// world is backed up, the new generation tried on a copy of that backup,
    /// then kept with the way back. `choices` answers each changed setting.
    /// The next start confirms it, or puts the earlier mods and the backup
    /// back.
    #[allow(clippy::too_many_arguments)]
    pub async fn update(
        self: &Arc<Self>,
        state: &AppState,
        mods: &crate::mods::Mods,
        room: &str,
        world: WorldId,
        instance: InstanceId,
        expected: &str,
        choices: std::collections::HashMap<String, update::Keep>,
    ) -> LauncherResult<()> {
        // An update also tries the world on a second server: nothing else goes beside it.
        if let Some(error) = self.occupied() {
            return Err(error);
        }
        let cancel = self.begin(room, Stage::Server)?;
        let result = self
            .update_inner(
                state, mods, room, world, instance, expected, choices, &cancel,
            )
            .await;
        self.finish(&result);
        result
    }

    #[allow(clippy::too_many_arguments)]
    async fn update_inner(
        self: &Arc<Self>,
        state: &AppState,
        mods: &crate::mods::Mods,
        room: &str,
        world_id: WorldId,
        instance: InstanceId,
        expected: &str,
        choices: std::collections::HashMap<String, update::Keep>,
        cancel: &CancelToken,
    ) -> LauncherResult<()> {
        let found = self.client.room(room).await?;
        if found.role != "owner" {
            return Err(Problem::Forbidden.into());
        }
        if found.world.as_deref() != Some(world_id.to_string().as_str()) {
            return Err(elsewhere());
        }
        let (current, instance) = self.update_source(state, world_id, instance)?;
        let root = self.root()?.clone();
        let (metadata, source, runtimes, executor) =
            match (&self.metadata, &self.source, &self.runtimes, &self.executor) {
                (Some(m), Some(s), Some(r), Some(e)) => (m, s, r, e),
                _ => return Err(LauncherError::storage_unavailable()),
            };
        let loader = instance
            .loader
            .clone()
            .ok_or_else(LauncherError::instance_not_found)?;
        let staged = {
            let permit = state
                .activity()
                .hold_instance(OperationKind::Backup, instance.id)?;
            let built = build_pack(&self.client, state, mods, &root, &instance, &loader).await?;
            let (root, expected) = (root.clone(), expected.to_owned());
            let staged =
                blocking(move || update::stage(&root, &current, built, &expected, &choices)).await;
            drop(permit);
            staged?
        };

        self.set_stage(room, Stage::BackingUp);
        let backup = if safety::played(&root, world_id) {
            let to = root.clone();
            let made = blocking(move || safety::backup(&to, world_id, Reason::BeforeUpdate)).await;
            match made {
                Ok(made) => made.map(|b| b.id),
                Err(error) => {
                    let root = root.clone();
                    let _ = blocking(move || update::abandon(&root, world_id)).await;
                    return Err(error);
                }
            }
        } else {
            None
        };
        {
            let root = root.clone();
            blocking(move || update::begin(&root, world_id)).await?;
        }

        self.set_stage(room, Stage::Server);
        let sink = Progress {
            worlds: Arc::clone(self),
        };
        let starting = {
            let (worlds, room) = (Arc::downgrade(self), room.to_owned());
            move || {
                if let Some(worlds) = worlds.upgrade() {
                    worlds.set_stage(&room, Stage::Trying);
                }
            }
        };
        let trial = update::Trial {
            root: &root,
            metadata,
            source: source.as_ref(),
            runtimes,
            executor,
            activity: state.activity(),
            java: state.java_provider(),
            game_heap_mib: self.room_game_heap(state, room),
            physical_memory_bytes: physical_memory(),
            cancel,
            sink: &sink,
            starting: &starting,
        };
        let tried = update::try_on_copy(&trial, world_id, &staged, backup.as_deref()).await;
        let manifest = match tried {
            Ok(manifest) => manifest,
            Err(error) => {
                let root = root.clone();
                let _ = blocking(move || update::abandon(&root, world_id)).await;
                // Stopped by the player, the copy said nothing about the mods.
                if cancel.is_cancelled() {
                    return Err(error);
                }
                return Err(error.with_detail("worldsTrialFailed", true));
            }
        };
        let root = root.clone();
        blocking(move || update::commit(&root, world_id, staged, manifest, backup).map(|_| ()))
            .await
    }

    /// A start that failed: a world waiting for its first start after an
    /// update of its mods gets its earlier mods and its backup back, and the
    /// error says so. A failure the mods cannot cause changes nothing.
    async fn after_failed_start(
        &self,
        root: &DataRoot,
        world: WorldId,
        error: LauncherError,
    ) -> LauncherError {
        let by_mods = matches!(
            error.code,
            ErrorCode::GameExitedWithError | ErrorCode::OperationInterrupted
        );
        let waiting = world::load(root, world).is_ok_and(|w| update::pending(&w));
        if !by_mods || !waiting {
            return error;
        }
        let root = root.clone();
        match blocking(move || update::roll_back(&root, world)).await {
            Ok(true) => error.with_detail("worldsRolledBack", true),
            Ok(false) => error,
            Err(rolled) => rolled,
        }
    }

    /// The heap of the host's own game in the room's installation.
    fn room_game_heap(&self, state: &AppState, room: &str) -> u32 {
        state
            .instance_ids()
            .into_iter()
            .filter_map(|id| state.instance(id))
            .find(|i| i.world_room.as_deref() == Some(room))
            .map_or(0, |i| state.heap_for_launch(&i))
    }

    /// The heap of the game this computer plays, or may start, as a guest of `room`: an
    /// installation of the player's own, or one not made yet, counts as one with mods.
    fn guest_game_heap(&self, state: &AppState, room: &str) -> u32 {
        match self.room_game_heap(state, room) {
            0 => u32::try_from(super::memory::LEAST_MODDED_GAME_HEAP.get()).unwrap_or(u32::MAX),
            mib => mib,
        }
    }

    /// Whether the player's own world could open on this computer now: also beside a
    /// friend's world it is a guest in, where the memory is enough for both.
    pub fn can_open(&self, state: &AppState) -> bool {
        if !self.busy() {
            return true;
        }
        let guest = {
            let inner = lock(&self.inner);
            if in_the_way(&inner, "", Stage::Server).is_some() {
                return false;
            }
            inner.guest.as_ref().map(|g| g.room().to_owned())
        };
        guest.is_some_and(|room| {
            !self.solo.busy()
                && super::memory::server_beside(
                    physical_memory(),
                    self.guest_game_heap(state, &room),
                    true,
                )
                .is_ok()
        })
    }

    /// Hosts `room` from its world on this computer: gets the server and Java
    /// ready, starts the server, then the room's session and the tunnel. A
    /// world with mods publishes its room pack with `publish` first, once per
    /// generation.
    pub async fn host(
        self: &Arc<Self>,
        state: &AppState,
        room: &str,
        publish: pack::PublishRoom,
    ) -> LauncherResult<()> {
        let cancel = self.begin(room, Stage::Server)?;
        let result = self.host_inner(state, room, publish, &cancel).await;
        self.finish(&result);
        result
    }

    async fn host_inner(
        self: &Arc<Self>,
        state: &AppState,
        room: &str,
        publish: pack::PublishRoom,
        cancel: &CancelToken,
    ) -> LauncherResult<()> {
        let nick = nick_of(state)?;
        let room = self.client.room(room).await?;
        if room.role != "owner" {
            return Err(Problem::Forbidden.into());
        }
        let world_id = room
            .world
            .as_deref()
            .and_then(|w| w.parse::<WorldId>().ok())
            .ok_or_else(elsewhere)?;
        let root = self.root()?.clone();
        if world::load(&root, world_id).is_err() {
            return Err(elsewhere());
        }
        let (metadata, source, runtimes, executor) =
            match (&self.metadata, &self.source, &self.runtimes, &self.executor) {
                (Some(m), Some(s), Some(r), Some(e)) => (m, s, r, e),
                _ => return Err(LauncherError::storage_unavailable()),
            };
        let sink = Progress {
            worlds: Arc::clone(self),
        };
        let (prepared, java) = install::prepare(
            &root,
            metadata,
            source.as_ref(),
            runtimes,
            executor,
            world_id,
            state.java_provider(),
            cancel,
            &sink,
        )
        .await?;
        let room_pack = pack::publish_room(&root, world_id, publish).await?;

        self.set_stage(&room.id, Stage::Starting);
        let operation_id = uuid::Uuid::new_v4().to_string();
        let permit = state
            .activity()
            .try_acquire_hosting(world_id.uuid(), operation_id.clone())?;
        // The owner's own game plays without an admission: its files are
        // tied to its account like a member's (a member who takes the
        // owner's old nick gets nothing of it).
        if let Some(owner) = state.accounts_file().launcher_account {
            let (root, nick) = (root.clone(), nick.clone());
            let now = chrono::Utc::now().timestamp();
            blocking(move || super::players::admitted(&root, world_id, &owner.id, &nick, now))
                .await?;
        }
        let physical = physical_memory();
        let modded = prepared.pack.is_some();
        let guest = lock(&self.inner)
            .guest
            .as_ref()
            .map(|g| g.room().to_owned());
        // The memory counted for the host's game beside the server: a restart counts the
        // same, and the game takes no more while the world is open.
        let (share, game_counted) = match self.room_game_heap(state, &room.id) {
            // A game in a friend's world has its memory already.
            _ if let Some(guest) = &guest => {
                let game = self.guest_game_heap(state, guest);
                let server = super::memory::server_beside(physical, game, modded)?;
                let share = super::memory::Share {
                    game_heap_mib: 0,
                    server_heap_mib: server,
                };
                (share, game)
            }
            // The room's installation is made when the host first plays: what such a game
            // would get. Only a count that failed leaves the game out; too little memory is
            // refused as on every later opening.
            0 => {
                let mods = prepared
                    .pack
                    .as_ref()
                    .map_or(0, |p| u32::try_from(p.mods().count()).unwrap_or(u32::MAX));
                let wish = state
                    .recommend_memory(&room.minecraft, modded, mods)
                    .map_or(0, |r| r.mib);
                let share = super::memory::share(physical, wish, modded)?;
                (share, share.game_heap_mib)
            }
            game => {
                let share = super::memory::share(physical, game, modded)?;
                (share, share.game_heap_mib)
            }
        };
        // The host's game takes no more than its share while the world is open. Beside a
        // friend's world it may be any game here (this room's, the friend's room's or one of
        // no room), each up to all that is left beside the server.
        let game_limit = match &guest {
            Some(_) => vec![state.limit_room_heap(
                None,
                super::memory::left_for_game(physical, share.server_heap_mib),
            )],
            None if game_counted > 0 => vec![state.limit_room_heap(Some(&room.id), game_counted)],
            None => Vec::new(),
        };
        let members = [nick];
        let launch = host::Launch {
            root: &root,
            world_id,
            java: &java,
            server_heap_mib: share.server_heap_mib,
            game_heap_mib: share.game_heap_mib,
            physical_memory_bytes: physical,
            members: &members,
            owner: Some(&members[0]),
            operation_id,
        };
        let server = Arc::new(host::start(&launch, permit, self.on_change())?);
        let _starting = Starting::hold(self, &server);
        let ready = {
            let server = Arc::clone(&server);
            tokio::task::spawn_blocking(move || server.wait_ready(host::STARTUP_SILENCE)).await
        };
        let Ok(ready) = ready else {
            stop_server(Arc::clone(&server)).await;
            return Err(LauncherError::internal(
                "Stopped waiting for the world to load.",
            ));
        };
        if cancel.is_cancelled() || !Starting::kept(&lock(&self.inner), &server) {
            stop_server(Arc::clone(&server)).await;
            return Err(stopped_while_starting());
        }
        if let Err(error) = ready {
            stop_server(Arc::clone(&server)).await;
            return Err(self.after_failed_start(&root, world_id, error).await);
        }
        if update::pending(&prepared) {
            let root = root.clone();
            if let Err(error) = blocking(move || update::confirm(&root, world_id)).await {
                stop_server(Arc::clone(&server)).await;
                return Err(error);
            }
        }

        self.set_stage(&room.id, Stage::Opening);
        let relay_only = state.settings().worlds_relay_only;
        let language = state.settings().language.as_str().to_owned();
        let quests = super::quests::Sender::for_room(
            &root,
            state,
            &super::quests::QuestsOf {
                room: room.id.clone(),
                world: world_id.to_string(),
                single: false,
            },
            &language,
        );
        let served = Arc::new(
            Served::new(Arc::clone(&server), root.clone(), language.clone())
                .with_quests(quests)
                .with_operators(members[0].clone(), server.commands().clone()),
        );
        let door = crate::tunnel::door::open(crate::tunnel::door::Way {
            server_port: {
                let served = Arc::clone(&served);
                Arc::new(move || {
                    let server = served.current();
                    if server.status().phase == host::Phase::Exited {
                        0
                    } else {
                        server.port()
                    }
                })
            },
            nick: members[0].clone(),
            first: {
                let served = Arc::clone(&served);
                Arc::new(move |who: &str| served.current().mark(who))
            },
        })
        .await;
        let door = match door {
            Ok(door) => door,
            Err(error) => {
                stop_server(Arc::clone(&server)).await;
                return Err(LauncherError::from_io(
                    &error,
                    "Opening the world to players",
                ));
            }
        };
        let opened = async {
            let (relays, times) = self.relays().await;
            let gates = bind_gates(&relays, &times, relay_only).await?;
            let served = Arc::clone(&served) as Arc<dyn WorldServer>;
            let rebind: hosting::Rebind = Arc::new(move || {
                let (relays, times) = (relays.clone(), times.clone());
                Box::pin(async move { bind_gates(&relays, &times, relay_only).await })
            });
            hosting::start(
                Arc::clone(&self.client),
                served,
                gates,
                rebind,
                &room.id,
                u32::from(prepared.settings.max_players),
                room_pack,
                self.on_change(),
            )
            .await
        }
        .await;
        let room_host = match opened {
            Ok(room_host) => room_host,
            Err(error) => {
                stop_server(Arc::clone(&server)).await;
                return Err(error);
            }
        };
        let hosting = Arc::new(Hosting {
            room: room.id.clone(),
            java: java.clone(),
            server_heap_mib: launch.server_heap_mib,
            physical_memory_bytes: physical,
            game_heap_mib: game_counted,
            _game_limit: game_limit,
            owner: members[0].clone(),
            restart: Mutex::new(None),
            rescue: Mutex::new(None),
            served,
            door,
            host: room_host,
            health: Mutex::new(None),
        });
        let kept = {
            let mut inner = lock(&self.inner);
            let kept = Starting::kept(&inner, &server);
            if kept {
                inner.starting = None;
                inner.hosting = Some(Arc::clone(&hosting));
            }
            kept
        };
        if !kept {
            hosting.host.stop().await;
            stop_server(Arc::clone(&server)).await;
            return Err(stopped_while_starting());
        }
        tokio::spawn(watch_hosting(Arc::downgrade(self), hosting));
        Ok(())
    }

    /// Stops hosting: the session ends, the tunnel closes and the server
    /// saves the world and exits; then the world is backed up.
    pub async fn stop_hosting(&self) {
        self.stop_hosting_and(true).await;
    }

    /// Lets go of a hosted world whose server ended and will not start again
    /// (gave up, or the restart failed): no server ran it since its last
    /// copy, so none is made. A world kept open stands by after it.
    pub async fn let_go_of_ended(&self) {
        self.stop_hosting_and(false).await;
    }

    async fn stop_hosting_and(&self, back_up: bool) {
        let (hosting, starting) = {
            let mut inner = lock(&self.inner);
            (inner.hosting.clone(), inner.starting.take())
        };
        if let Some(starting) = starting {
            stop_server(starting).await;
        }
        if let Some(hosting) = hosting {
            hosting.host.stop().await;
            stop_server(hosting.server()).await;
            {
                let mut inner = lock(&self.inner);
                if inner
                    .hosting
                    .as_ref()
                    .is_some_and(|h| Arc::ptr_eq(h, &hosting))
                {
                    inner.hosting = None;
                    inner.guest_limit = None;
                }
            }
            if back_up {
                self.back_up_after_play(hosting.server().status().world_id)
                    .await;
            }
        }
        self.tell();
    }

    /// The hosted world as a world kept open sees it; None when this
    /// computer hosts none.
    pub fn duty_look(&self) -> Option<DutyLook> {
        let hosting = lock(&self.inner).hosting.clone()?;
        let status = hosting.server().status();
        let world = world::load(self.root.as_ref()?, status.world_id).ok()?;
        let ended = hosting.host.ended();
        Some(DutyLook {
            room: hosting.room.clone(),
            name: world.name,
            keep_open: world.settings.keep_open,
            run: status.operation_id,
            open: ended.is_none() && status.phase == host::Phase::Ready,
            players: status.players.len(),
            // The room waits for the restart; without one it ended.
            room_open: ended.is_none(),
            crashed: matches!(ended, None | Some(Ending::ServerExited))
                && !hosting.served.is_restarting()
                && hosting.server().crashed(),
        })
    }

    /// Starts the hosted world's server again after it crashed or hung
    /// with the room kept open: its tunnel takes no login until the
    /// new server is ready, then sends them there. Gives up after `hold`,
    /// and the room then ends with the server. A hung server is stopped
    /// first, with a thread dump in its log folder.
    pub async fn restart_hosted(
        self: &Arc<Self>,
        state: &AppState,
        why: RestartWhy,
        count: u32,
        limit: u32,
        hold: Duration,
    ) -> LauncherResult<()> {
        let hosting = lock(&self.inner).hosting.clone().ok_or_else(|| {
            LauncherError::new(ErrorCode::InvalidInput, "There’s no world open here.")
        })?;
        let old = hosting.server();
        hosting.served.restarting();
        *lock(&hosting.restart) = Some(RestartView {
            at: chrono::Utc::now().timestamp(),
            why,
            blamed: old.crash_mod(),
            count,
            limit,
        });
        self.tell();
        let deadline = tokio::time::Instant::now() + hold;
        match self.start_again(state, &hosting, old, deadline).await {
            Ok(server) => {
                // Taken on under the same lock as the look: a stop between the two
                // would stop the old server and leave this one running alone.
                let current = {
                    let inner = lock(&self.inner);
                    let current = inner
                        .hosting
                        .as_ref()
                        .is_some_and(|h| Arc::ptr_eq(h, &hosting))
                        && hosting.host.ended().is_none();
                    if current {
                        hosting.served.took_over(Arc::clone(&server));
                    }
                    current
                };
                // The whitelist and the server's console outside the lock: a stop from
                // now on stops this server, and a write to it then just fails.
                // A stop that came after the swap ends the room: the restart is over
                // either way, so the room never stays marked as restarting.
                if current {
                    if hosting.host.ended().is_none() {
                        hosting.served.restarted();
                    } else {
                        hosting.served.not_restarted();
                    }
                }
                if !current {
                    // Hosting stopped while the server started again.
                    stop_server(server).await;
                    hosting.served.not_restarted();
                    self.tell();
                    return Err(stopped_while_starting());
                }
                self.tell();
                Ok(())
            }
            Err(error) => {
                hosting.served.not_restarted();
                self.tell();
                Err(error)
            }
        }
    }

    /// Starts the world's server again and waits until `deadline` for it. A server
    /// still loading then is stopped here: a dropped wait would leave it running beside
    /// the room's end, holding the hosting permit and writing the world.
    async fn start_again(
        self: &Arc<Self>,
        state: &AppState,
        hosting: &Arc<Hosting>,
        old: Arc<host::HostedServer>,
        deadline: tokio::time::Instant,
    ) -> LauncherResult<Arc<host::HostedServer>> {
        let world_id = old.world_id();
        // A hung server still runs: stopped (and killed when it does not
        // answer) so its permit and port go.
        stop_server(Arc::clone(&old)).await;
        // Closed (or the launcher quit) while the old server stopped: nothing
        // starts again.
        let still_hosted = |worlds: &Self| {
            lock(&worlds.inner)
                .hosting
                .as_ref()
                .is_some_and(|h| Arc::ptr_eq(h, hosting))
                && hosting.host.ended().is_none()
        };
        if !still_hosted(self) {
            return Err(stopped_while_starting());
        }
        let root = self.root()?.clone();
        let operation_id = uuid::Uuid::new_v4().to_string();
        let permit = state
            .activity()
            .try_acquire_hosting(world_id.uuid(), operation_id.clone())?;
        let members = [hosting.owner.clone()];
        let launch = host::Launch {
            root: &root,
            world_id,
            java: &hosting.java,
            server_heap_mib: hosting.server_heap_mib,
            game_heap_mib: hosting.game_heap_mib,
            physical_memory_bytes: physical_memory(),
            members: &members,
            owner: Some(&members[0]),
            operation_id,
        };
        let server = Arc::new(host::start(&launch, permit, self.on_change())?);
        let _starting = Starting::hold(self, &server);
        // A stop between the look above and the hold saw no server starting.
        if !still_hosted(self) {
            stop_server(Arc::clone(&server)).await;
            return Err(stopped_while_starting());
        }
        let ready = {
            let server = Arc::clone(&server);
            tokio::time::timeout_at(
                deadline,
                tokio::task::spawn_blocking(move || server.wait_ready(host::STARTUP_SILENCE)),
            )
            .await
        };
        let ready = match ready {
            Ok(Ok(ready)) => ready,
            Ok(Err(_)) => Err(LauncherError::internal(
                "Stopped waiting for the world to load.",
            )),
            Err(_) => Err(LauncherError::new(
                ErrorCode::OperationInterrupted,
                "The world server didn’t restart in time.",
            )),
        };
        if let Err(error) = ready {
            stop_server(Arc::clone(&server)).await;
            return Err(error);
        }
        if !Starting::kept(&lock(&self.inner), &server) {
            stop_server(Arc::clone(&server)).await;
            return Err(stopped_while_starting());
        }
        Ok(server)
    }

    /// Whether the hosted server froze: ready, silent for `quiet`
    /// and deaf to a status ping. A thread dump goes into its log first.
    pub async fn hung(&self, quiet: Duration) -> bool {
        let Some(hosting) = lock(&self.inner).hosting.clone() else {
            return false;
        };
        if hosting.served.is_restarting() {
            return false;
        }
        let server = hosting.server();
        let Ok(root) = self.root().cloned() else {
            return false;
        };
        tokio::task::spawn_blocking(move || {
            if !server.hung(quiet) {
                return false;
            }
            if server.thread_dump(&root) {
                std::thread::sleep(crate::launch::hang::DUMP_WAIT);
            }
            true
        })
        .await
        .unwrap_or(false)
    }

    /// The server crashed or froze too often within the hour: no
    /// restart comes, a frozen server is stopped, and the view keeps what the
    /// owner can do about it until hosting is cleared.
    pub async fn give_up(&self, crashes: u32, first_crash: chrono::DateTime<chrono::Utc>) {
        let Some(hosting) = lock(&self.inner).hosting.clone() else {
            return;
        };
        hosting.served.not_restarted();
        let server = hosting.server();
        let blamed = server.crash_mod();
        stop_server(Arc::clone(&server)).await;
        let world = server.world_id();
        let server_only = blamed.as_deref().is_some_and(|name| {
            self.root().is_ok_and(|root| {
                world::load(root, world).is_ok_and(|w| pack::server_only_jar(&w, name).is_some())
            })
        });
        let backup = self.backups(world).ok().and_then(|list| {
            list.into_iter()
                .filter(|b| b.created_at < first_crash)
                .max_by_key(|b| b.created_at)
                .map(|b| RescueBackup {
                    id: b.id,
                    at: b.created_at.timestamp(),
                })
        });
        *lock(&hosting.rescue) = Some(RescueView {
            crashes,
            blamed,
            mod_server_only: server_only,
            backup,
        });
        self.tell();
    }

    /// Looks at how the hosted world's server keeps up and tells the view
    /// when it changed.
    pub async fn look_at_health(&self) {
        let Some(hosting) = lock(&self.inner).hosting.clone() else {
            return;
        };
        let server = hosting.server();
        let Ok(now) = tokio::task::spawn_blocking(move || server.health()).await else {
            return;
        };
        let changed = {
            let mut kept = hosting
                .health
                .lock()
                .unwrap_or_else(PoisonError::into_inner);
            let changed = kept.as_ref() != Some(&now);
            *kept = Some(now);
            changed
        };
        if changed {
            self.tell();
        }
    }

    /// Whether the world kept here is kept open; None when it is not
    /// here.
    pub fn keep_open(&self, world: WorldId) -> Option<bool> {
        world::load(self.root.as_ref()?, world)
            .ok()
            .map(|w| w.settings.keep_open)
    }

    /// The name of the world kept here as `world` (a room's text) when it is
    /// kept open and can be opened: its EULA accepted. None otherwise.
    pub fn kept_open(&self, world: &str) -> Option<String> {
        let id: WorldId = world.parse().ok()?;
        let found = world::load(self.root.as_ref()?, id).ok()?;
        (found.settings.keep_open && found.eula_accepted_at.is_some()).then_some(found.name)
    }

    /// Whether this computer has at least one local world configured to stay
    /// open with its EULA accepted.
    pub fn has_kept_open(&self) -> bool {
        let Some(root) = self.root.as_ref() else {
            return false;
        };
        world::list(root)
            .into_iter()
            .any(|w| w.settings.keep_open && w.eula_accepted_at.is_some())
    }

    /// This computer prepares, hosts or plays in a room, has the player's own
    /// world open for friends, or changes a world.
    pub fn busy(&self) -> bool {
        self.occupied().is_some() || lock(&self.inner).maintenance || self.solo.busy()
    }

    /// The mod the hosted server's crash reports blame, by name.
    pub fn crash_mod(&self) -> Option<String> {
        let hosting = lock(&self.inner).hosting.clone()?;
        hosting.server().crash_mod()
    }

    /// Backs up the hosted world while it plays, with the server's saves held
    /// False when nothing changed since the last backup.
    pub async fn back_up_while_hosting(&self) -> LauncherResult<bool> {
        let hosting = lock(&self.inner).hosting.clone().ok_or_else(|| {
            LauncherError::new(ErrorCode::InvalidInput, "There’s no world open here.")
        })?;
        let root = self.root()?.clone();
        let claim = self.claim(None)?;
        let server = hosting.server();
        let made = blocking(move || {
            let world = server.world_id();
            server.with_saves_held(host::SAVE_WAIT, || {
                safety::backup_while_hosting(&root, world)
            })?
        })
        .await;
        drop(claim);
        Ok(made?.is_some())
    }

    /// The backup after a hosting session; an unchanged world makes none. A
    /// failure keeps the world as it is and the earlier backups.
    async fn back_up_after_play(&self, world: WorldId) {
        let (Ok(claim), Ok(root)) = (self.claim(None), self.root().cloned()) else {
            return;
        };
        let _ = blocking(move || safety::backup(&root, world, Reason::AfterPlay)).await;
        drop(claim);
    }

    /// Joins `room` as a guest: a place is asked for and the tunnel to the
    /// host opened; then the game can be started with [`Self::play_port`].
    pub async fn join(self: &Arc<Self>, state: &AppState, room: &str) -> LauncherResult<()> {
        let _cancel = self.begin(room, Stage::Joining)?;
        let result = self.join_inner(state, room).await;
        self.finish(&result);
        result
    }

    async fn join_inner(self: &Arc<Self>, state: &AppState, room: &str) -> LauncherResult<()> {
        let nick = nick_of(state)?;
        let room = self.client.room(room).await?;
        if tuple::version(&room.minecraft).is_none() && !self.special(&room.minecraft).await {
            return Err(LauncherError::invalid_input(
                "Worlds aren’t available for this Minecraft version yet.",
            ));
        }
        if !room.hosting {
            return Err(Problem::NotHosting.into());
        }
        let hosting = lock(&self.inner).hosting.clone();
        let limit = match hosting {
            Some(hosting) => {
                let left = super::memory::left_for_game(
                    hosting.physical_memory_bytes,
                    hosting.server_heap_mib,
                );
                let modded = room.custom_mods || room.pack.is_some();
                if !super::memory::enough_for_game(left, modded) {
                    return Err(busy("hosting"));
                }
                Some(state.limit_room_heap(None, left))
            }
            None => None,
        };
        let (relays, times) = self.relays().await;
        let endpoint = bind(
            relay_reach(&relays, state.settings().worlds_relay_only),
            false,
        )
        .await?;
        let guest = joining::join(
            Arc::clone(&self.client),
            endpoint,
            Visit {
                room: &room,
                nick,
                route: Route::Relays { relays, times },
                version_name: room.minecraft.clone(),
            },
            self.on_change(),
        )
        .await?;
        let mut inner = lock(&self.inner);
        inner.guest = Some(Arc::new(guest));
        // The own world may have closed meanwhile.
        inner.guest_limit = limit.filter(|_| inner.hosting.is_some());
        Ok(())
    }

    /// Leaves the room this computer is a guest in.
    pub async fn disconnect(&self) {
        let guest = {
            let mut inner = lock(&self.inner);
            inner.guest_limit = None;
            inner.guest.take()
        };
        if let Some(guest) = guest {
            guest.leave().await;
        }
        self.tell();
    }

    /// The local port a game playing `room` connects to: the host's door to
    /// its world server, the tunnel's listener on a guest.
    pub fn play_port(&self, room: &str) -> Option<u16> {
        let inner = lock(&self.inner);
        if let Some(hosting) = inner.hosting.as_ref().filter(|h| h.room == room) {
            return (hosting.server().status().phase != host::Phase::Exited)
                .then(|| hosting.door.port());
        }
        inner
            .guest
            .as_ref()
            .filter(|g| g.room() == room && g.connected())
            .map(|g| g.port())
    }

    /// What a game of `room` is told: this computer hosts it, is a
    /// guest in it, or neither (the room is closed for that game).
    pub fn rejoin_look(&self, room: &str) -> Option<super::rejoin::Look> {
        use super::rejoin::{Look, State};
        let inner = lock(&self.inner);
        if let Some(hosting) = inner.hosting.as_ref().filter(|h| h.room == room) {
            // A crash: the restart begins within seconds.
            let state = if hosting.served.is_restarting()
                || (hosting.host.ended().is_none() && hosting.server().crashed())
            {
                State::Restarting
            } else if hosting.host.ended().is_some()
                || hosting.server().status().phase == host::Phase::Exited
            {
                State::Closed
            } else {
                State::Open
            };
            return Some(Look::Host {
                port: hosting.door.port() * u16::from(state == State::Open),
                state,
            });
        }
        inner
            .guest
            .as_ref()
            .filter(|g| g.room() == room)
            .map(|g| Look::Guest(g.rejoin_state()))
    }

    /// Ends everything at quit: hosting stops and saves the world.
    pub async fn shutdown(&self) {
        self.cancel();
        if let Some(cancel) = lock(&self.inner).handoff_cancel.take() {
            cancel.cancel();
        }
        self.disconnect().await;
        // The player's own world opened for friends ends its session too.
        self.solo_close().await;
        // No backup on the way out: the next session's backup covers it.
        self.stop_hosting_and(false).await;
        // Games of rooms still running are told so, not left with a stale "open".
        super::rejoin::close_all();
    }

    /// Current local host handoff progress, if any.
    pub fn handoff_state(&self) -> Option<HandoffStatus> {
        lock(&self.inner).handoff.clone()
    }

    /// Starts a stopped-world host handoff from the current owner to
    /// `target_account`. Runs a pre-handoff backup, hashes the world, opens
    /// regional `wwf-handoff/1` endpoints, offers the handoff on
    /// `worlds.lapi.sh`, and serves the files in the background until committed
    /// or cancelled.
    pub async fn handoff_start(
        self: &Arc<Self>,
        state: &AppState,
        room_id: &str,
        target_account: &str,
    ) -> LauncherResult<service::HandoffSummary> {
        #[cfg(target_os = "android")]
        {
            let _ = (state, room_id, target_account);
            Err(LauncherError::invalid_input(
                "Host handoff isn’t available on a phone.",
            ))
        }
        #[cfg(not(target_os = "android"))]
        {
            if let Some(err) = self.occupied() {
                return Err(err);
            }
            // The player's own world opened for friends is a room too.
            if self.solo.busy() {
                return Err(busy("own_world"));
            }
            let root = self.root()?.clone();
            let room = self
                .client
                .room(room_id)
                .await
                .map_err(LauncherError::from)?;
            if room.role != "owner" {
                return Err(LauncherError::from(Problem::Forbidden));
            }
            if room.kind != service::RoomKind::World {
                return Err(LauncherError::invalid_input(
                    "Only worlds hosted by the launcher can be handed off.",
                ));
            }
            if room.hosting {
                return Err(LauncherError::from(Problem::HostingActive));
            }
            let world_id: WorldId = room
                .world
                .as_deref()
                .ok_or_else(elsewhere)?
                .parse()
                .map_err(|_| elsewhere())?;
            if world::load(&root, world_id).is_err() {
                return Err(elsewhere());
            }

            let cancel = CancelToken::new();
            {
                let mut inner = lock(&self.inner);
                if let Some(error) = taken(&inner) {
                    return Err(error);
                }
                inner.handoff_cancel = Some(cancel.clone());
                inner.handoff = Some(HandoffStatus {
                    room: room_id.to_owned(),
                    handoff_id: None,
                    role: HandoffRole::Source,
                    phase: HandoffPhase::Preparing,
                    bytes: 0,
                    total_bytes: 0,
                    files: 0,
                    total_files: 0,
                    error: None,
                });
            }
            self.tell();

            let prepared = async {
                let root_for_work = root.clone();
                let offer = blocking(move || {
                    if safety::played(&root_for_work, world_id) {
                        safety::backup(&root_for_work, world_id, Reason::BeforeHandoff)?;
                    }
                    handoff::manifest::build_offer(&root_for_work, world_id)
                })
                .await?;
                let offer = Arc::new(offer);

                let (relays, times) = self.relays().await;
                let relay_only = state.settings().worlds_relay_only;
                let mut endpoints = Vec::new();
                let mut gate_dtos = Vec::new();
                for relay in &relays {
                    match bind_for(
                        relay_reach(std::slice::from_ref(relay), relay_only),
                        Some(handoff::ALPN),
                        SecretKey::generate(),
                    )
                    .await
                    {
                        Ok(ep) => {
                            gate_dtos.push(service::Gate {
                                relay: relay.name.clone(),
                                endpoint: ep.id().to_string(),
                                rtt_ms: times.get(&relay.name).copied(),
                            });
                            endpoints.push(ep);
                        }
                        Err(e) => {
                            for ep in endpoints {
                                ep.close().await;
                            }
                            return Err(e);
                        }
                    }
                }
                if endpoints.is_empty() {
                    let ep = bind_for(
                        relay_reach(&relays, relay_only),
                        Some(handoff::ALPN),
                        SecretKey::generate(),
                    )
                    .await?;
                    endpoints.push(ep);
                }
                let primary = endpoints[0].id().to_string();
                let total_bytes = i64::try_from(offer.manifest.total_bytes)
                    .map_err(|_| LauncherError::invalid_input("This world is too big."))?;
                let file_count = i64::try_from(offer.manifest.file_count)
                    .map_err(|_| LauncherError::invalid_input("This world has too many files."))?;
                let summary = match self
                    .client
                    .handoff_start(
                        room_id,
                        target_account,
                        &offer.manifest_sha256,
                        total_bytes,
                        file_count,
                        &primary,
                        &gate_dtos,
                    )
                    .await
                {
                    Ok(s) => s,
                    Err(e) => {
                        for ep in endpoints {
                            ep.close().await;
                        }
                        return Err(LauncherError::from(e));
                    }
                };
                Ok((offer, endpoints, summary))
            }
            .await;

            let (offer, endpoints, summary) = match prepared {
                Ok(ok) => ok,
                Err(err) => {
                    let mut inner = lock(&self.inner);
                    inner.handoff_cancel = None;
                    inner.handoff = Some(HandoffStatus {
                        room: room_id.to_owned(),
                        handoff_id: None,
                        role: HandoffRole::Source,
                        phase: HandoffPhase::Failed,
                        bytes: 0,
                        total_bytes: 0,
                        files: 0,
                        total_files: 0,
                        error: Some(failure_name(&err)),
                    });
                    // Cancelled by the player: nothing to show as failed.
                    if cancel.is_cancelled() {
                        inner.handoff = None;
                    }
                    drop(inner);
                    self.tell();
                    return Err(err);
                }
            };

            let handoff_id = summary.id.clone();
            let old_owner = summary.source_account.clone();
            {
                let mut inner = lock(&self.inner);
                inner.handoff = Some(HandoffStatus {
                    room: room_id.to_owned(),
                    handoff_id: Some(handoff_id.clone()),
                    role: HandoffRole::Source,
                    phase: HandoffPhase::Waiting,
                    bytes: 0,
                    total_bytes: offer.manifest.total_bytes,
                    files: 0,
                    total_files: offer.manifest.file_count,
                    error: None,
                });
            }
            self.tell();

            // Background task: renew lease (learning taker_endpoint) + serve files.
            let worlds = Arc::clone(self);
            let room_owned = room_id.to_owned();
            let hid = handoff_id.clone();
            tokio::spawn(async move {
                let (peer_tx, peer_rx) = tokio::sync::watch::channel::<Option<EndpointId>>(None);
                let renew_client = Arc::clone(&worlds.client);
                let renew_room = room_owned.clone();
                let renew_hid = hid.clone();
                let renew_cancel = cancel.clone();
                let renew_peer = peer_tx.clone();
                // A connection from a key not known yet (the receiver accepted
                // again, with a new key) asks for a renewal at once: the giver
                // has only a few seconds to learn the key.
                let unknown_key = Arc::new(tokio::sync::Notify::new());
                let renew_unknown = Arc::clone(&unknown_key);
                let renew_task = tokio::spawn(async move {
                    let mut interval = tokio::time::interval(Duration::from_secs(3));
                    let mut last_renew = Instant::now();
                    loop {
                        let asked = tokio::select! {
                            () = renew_cancel.cancelled() => break,
                            () = renew_unknown.notified() => true,
                            _ = interval.tick() => false,
                        };
                        // Poll every 3s until taker_endpoint is learned, then every 45s.
                        let have_peer = renew_peer.borrow().is_some();
                        if !asked && have_peer && last_renew.elapsed() < Duration::from_secs(45) {
                            continue;
                        }
                        last_renew = Instant::now();
                        match renew_client.handoff_renew(&renew_room, &renew_hid).await {
                            Ok(r) => {
                                if let Some(ep_str) = r.taker_endpoint
                                    && let Ok(ep_id) = ep_str.parse::<EndpointId>()
                                {
                                    let _ = renew_peer.send(Some(ep_id));
                                }
                            }
                            Err(Problem::NotFound | Problem::Forbidden) => {
                                renew_cancel.cancel();
                                break;
                            }
                            Err(_) => {}
                        }
                    }
                });

                let worlds_tell = Arc::downgrade(&worlds);
                let room_tell = room_owned.clone();
                let hid_tell = hid.clone();
                let tell = Arc::new(move |g: handoff::give::Giving| {
                    let Some(w) = worlds_tell.upgrade() else {
                        return;
                    };
                    let phase = match g.phase {
                        handoff::give::GivePhase::Waiting => HandoffPhase::Waiting,
                        handoff::give::GivePhase::Sending => HandoffPhase::Sending,
                    };
                    lock(&w.inner).handoff = Some(HandoffStatus {
                        room: room_tell.clone(),
                        handoff_id: Some(hid_tell.clone()),
                        role: HandoffRole::Source,
                        phase,
                        bytes: g.bytes,
                        total_bytes: g.total_bytes,
                        files: g.files,
                        total_files: g.total_files,
                        error: None,
                    });
                    w.tell();
                });

                let given = handoff::give::serve(
                    endpoints,
                    hid.clone(),
                    Arc::clone(&offer),
                    peer_rx,
                    unknown_key,
                    tell,
                    cancel.clone(),
                    Duration::from_secs(2 * 60 * 60),
                )
                .await;
                cancel.cancel();
                renew_task.abort();

                // Check whether commit landed on worlds.lapi.sh so local archive
                // metadata stays consistent even if the source was stopped late.
                let mut committed = false;
                if given == handoff::give::Given::Done {
                    // The receiver still checks the mods, puts the world together
                    // and commits, which a large world takes a while for: the
                    // service tells the end, a new owner or a handoff no longer
                    // live (cancelled, or run out once the receiver stopped).
                    let until = Instant::now() + HANDOFF_FILES_KEPT;
                    while Instant::now() < until {
                        if let Ok(after) = worlds.client.room(&room_owned).await {
                            if after.owner != old_owner {
                                committed = true;
                                break;
                            }
                            if after.handoff.as_ref().is_none_or(|h| h.id != hid) {
                                break;
                            }
                        }
                        tokio::time::sleep(Duration::from_secs(5)).await;
                    }
                } else if let Ok(after) = worlds.client.room(&room_owned).await
                    && after.owner != old_owner
                {
                    committed = true;
                }

                if committed {
                    let _ = blocking(move || {
                        if let Ok(mut w) = world::load(&root, world_id) {
                            w.handed_off_at = Some(chrono::Utc::now());
                            world::save(&root, &w)?;
                        }
                        Ok(())
                    })
                    .await;
                }

                let mut inner = lock(&worlds.inner);
                inner.handoff_cancel = None;
                inner.handoff = if committed {
                    Some(HandoffStatus {
                        room: room_owned,
                        handoff_id: Some(hid),
                        role: HandoffRole::Source,
                        phase: HandoffPhase::Done,
                        bytes: offer.manifest.total_bytes,
                        total_bytes: offer.manifest.total_bytes,
                        files: offer.manifest.file_count,
                        total_files: offer.manifest.file_count,
                        error: None,
                    })
                } else if given == handoff::give::Given::Expired {
                    Some(HandoffStatus {
                        room: room_owned,
                        handoff_id: Some(hid),
                        role: HandoffRole::Source,
                        phase: HandoffPhase::Failed,
                        bytes: 0,
                        total_bytes: offer.manifest.total_bytes,
                        files: 0,
                        total_files: offer.manifest.file_count,
                        error: Some("expired".into()),
                    })
                } else {
                    None
                };
                drop(inner);
                worlds.tell();
            });

            Ok(summary)
        }
    }

    /// Accepts a pending stopped-world host handoff offered to this account,
    /// downloads and verifies every file over `wwf-handoff/1`, assembles the
    /// world atomically, and commits ownership on `worlds.lapi.sh`.
    pub async fn handoff_accept(
        self: &Arc<Self>,
        state: &AppState,
        mods: &crate::mods::Mods,
        room_id: &str,
        handoff_id: &str,
    ) -> LauncherResult<LocalWorld> {
        #[cfg(target_os = "android")]
        {
            let _ = (state, mods, room_id, handoff_id);
            Err(LauncherError::invalid_input(
                "Host handoff isn’t available on a phone.",
            ))
        }
        #[cfg(not(target_os = "android"))]
        {
            if let Some(err) = self.occupied() {
                return Err(err);
            }
            // The player's own world opened for friends is a room too.
            if self.solo.busy() {
                return Err(busy("own_world"));
            }
            let root = self.root()?.clone();
            let room = self
                .client
                .room(room_id)
                .await
                .map_err(LauncherError::from)?;
            let summary = room
                .handoff
                .filter(|h| h.id == handoff_id)
                .ok_or_else(|| LauncherError::from(Problem::NotFound))?;
            let total_bytes = u64::try_from(summary.total_bytes).unwrap_or(0);
            let total_files = u64::try_from(summary.file_count).unwrap_or(0);
            safety::ensure_space(&root.worlds_dir(), total_bytes)?;

            let cancel = CancelToken::new();
            {
                let mut inner = lock(&self.inner);
                if let Some(error) = taken(&inner) {
                    return Err(error);
                }
                inner.handoff_cancel = Some(cancel.clone());
                inner.handoff = Some(HandoffStatus {
                    room: room_id.to_owned(),
                    handoff_id: Some(handoff_id.to_owned()),
                    role: HandoffRole::Target,
                    phase: HandoffPhase::Receiving,
                    bytes: 0,
                    total_bytes,
                    files: 0,
                    total_files,
                    error: None,
                });
            }
            self.tell();

            let work = async {
                let (relays, times) = self.relays().await;
                let relay_only = state.settings().worlds_relay_only;
                let endpoint = bind_for(
                    relay_reach(&relays, relay_only),
                    None,
                    SecretKey::generate(),
                )
                .await?;
                let taker_key = endpoint.id().to_string();
                let accepted = match self
                    .client
                    .handoff_accept(room_id, handoff_id, &taker_key)
                    .await
                {
                    Ok(a) => a,
                    Err(e) => {
                        endpoint.close().await;
                        return Err(LauncherError::from(e));
                    }
                };

                // Choose best reachable giver endpoint + relay URL.
                let (giver_key, chosen_relay) = pick_handoff_gate(&accepted, &relays, &times);
                let giver_id: EndpointId = giver_key
                    .parse()
                    .map_err(|_| LauncherError::internal("Invalid host handoff endpoint."))?;
                let mut giver_addr = EndpointAddr::new(giver_id);
                if let Some(url) = chosen_relay {
                    giver_addr = giver_addr.with_relay_url(url);
                }

                // Keep lease renewed while downloading.
                let renew_client = Arc::clone(&self.client);
                let renew_room = room_id.to_owned();
                let renew_hid = handoff_id.to_owned();
                let renew_cancel = cancel.clone();
                // Renewed until the commit is answered: checking the mods and
                // putting a large world together take their time too.
                let _renewing = AbortOnDrop(tokio::spawn(async move {
                    let mut interval = tokio::time::interval(Duration::from_secs(45));
                    interval.tick().await;
                    loop {
                        tokio::select! {
                            () = renew_cancel.cancelled() => break,
                            _ = interval.tick() => {
                                let _ = renew_client.handoff_renew(&renew_room, &renew_hid).await;
                            }
                        }
                    }
                }));

                let worlds_tell = Arc::downgrade(self);
                let room_tell = room_id.to_owned();
                let hid_tell = handoff_id.to_owned();
                let tell = Arc::new(move |t: handoff::take::Taken| {
                    let Some(w) = worlds_tell.upgrade() else {
                        return;
                    };
                    lock(&w.inner).handoff = Some(HandoffStatus {
                        room: room_tell.clone(),
                        handoff_id: Some(hid_tell.clone()),
                        role: HandoffRole::Target,
                        phase: HandoffPhase::Receiving,
                        bytes: t.bytes,
                        total_bytes: t.total_bytes,
                        files: t.files,
                        total_files: t.total_files,
                        error: None,
                    });
                    w.tell();
                });

                let blobs = handoff::manifest::blobs_dir(&root, handoff_id);
                let fetched = handoff::take::fetch_lasting(
                    &endpoint,
                    giver_addr,
                    handoff_id,
                    &accepted.manifest_sha256,
                    &blobs,
                    tell,
                    cancel.clone(),
                    handoff::take::RELAY_CONNECT_DEADLINE,
                    handoff::take::COMEBACK,
                )
                .await;
                endpoint.close().await;
                let manifest = fetched.map_err(handoff::take::Problem::error)?;

                // The last host's mods are kept only by the rules for mods
                // made here: each file checked against the bytes received,
                // and every jar one the catalog has and does not hold back.
                // Files that fail this never make a world: they go.
                if let Some(p) = &manifest.pack {
                    let (check, blobs_check) = (manifest.clone(), blobs.clone());
                    let checked =
                        blocking(move || handoff::manifest::check_pack(&check, &blobs_check)).await;
                    if let Err(error) = checked {
                        let _ = std::fs::remove_dir_all(&blobs);
                        return Err(error);
                    }
                    let harmful = mods.harmful().await?;
                    if let Err(error) = pack::check_catalog(&mods.client, &harmful, p).await {
                        let _ = std::fs::remove_dir_all(&blobs);
                        return Err(error);
                    }
                }

                // Assemble world into a fresh WorldId directory.
                lock(&self.inner).handoff = Some(HandoffStatus {
                    room: room_id.to_owned(),
                    handoff_id: Some(handoff_id.to_owned()),
                    role: HandoffRole::Target,
                    phase: HandoffPhase::Committing,
                    bytes: manifest.total_bytes,
                    total_bytes: manifest.total_bytes,
                    files: manifest.file_count,
                    total_files: manifest.file_count,
                    error: None,
                });
                self.tell();

                let root_assemble = root.clone();
                let blobs_assemble = blobs.clone();
                let hid_assemble = handoff_id.to_owned();
                let manifest_clone = manifest.clone();
                let assembled = blocking(move || {
                    handoff::manifest::assemble_world(
                        &root_assemble,
                        &manifest_clone,
                        &blobs_assemble,
                        &hid_assemble,
                    )
                })
                .await?;

                // Commit atomically on worlds.lapi.sh (idempotent retry on network blip).
                let target_world_str = assembled.id.to_string();
                let mut committed = Err(Problem::Network);
                for attempt in 0..5u32 {
                    match self
                        .client
                        .handoff_commit(
                            room_id,
                            handoff_id,
                            &target_world_str,
                            &accepted.manifest_sha256,
                        )
                        .await
                    {
                        Ok(room) => {
                            committed = Ok(room);
                            break;
                        }
                        Err(Problem::Network | Problem::Server) if attempt < 4 => {
                            tokio::time::sleep(Duration::from_secs(1 << attempt)).await;
                        }
                        Err(err) => {
                            committed = Err(err);
                            break;
                        }
                    }
                }
                if let Err(err) = committed {
                    // A lost answer: the service may have taken the commit. Its room
                    // says; while it cannot be read, the world stays on the disk.
                    if matches!(err, Problem::Network | Problem::Server) {
                        match self.client.room(room_id).await {
                            Ok(room)
                                if room.role == "owner"
                                    && room.world.as_deref() == Some(target_world_str.as_str()) => {
                            }
                            Ok(_) => {
                                let _ = std::fs::remove_dir_all(root.world_dir(assembled.id));
                                return Err(LauncherError::from(err));
                            }
                            Err(_) => return Err(LauncherError::from(err)),
                        }
                    } else {
                        let _ = std::fs::remove_dir_all(root.world_dir(assembled.id));
                        let _ = std::fs::remove_dir_all(&blobs);
                        return Err(LauncherError::from(err));
                    }
                }
                let _ = std::fs::remove_dir_all(&blobs);
                let played = safety::played(&root, assembled.id);
                Ok(LocalWorld {
                    played,
                    ..LocalWorld::from(assembled)
                })
            }
            .await;

            let mut inner = lock(&self.inner);
            inner.handoff_cancel = None;
            match &work {
                Ok(_) => {
                    inner.handoff = Some(HandoffStatus {
                        room: room_id.to_owned(),
                        handoff_id: Some(handoff_id.to_owned()),
                        role: HandoffRole::Target,
                        phase: HandoffPhase::Done,
                        bytes: total_bytes,
                        total_bytes,
                        files: total_files,
                        total_files,
                        error: None,
                    });
                }
                Err(err) => {
                    inner.handoff = Some(HandoffStatus {
                        room: room_id.to_owned(),
                        handoff_id: Some(handoff_id.to_owned()),
                        role: HandoffRole::Target,
                        phase: HandoffPhase::Failed,
                        bytes: 0,
                        total_bytes,
                        files: 0,
                        total_files,
                        error: Some(failure_name(err)),
                    });
                }
            }
            // Cancelled by the player: the offer can be accepted again, from the
            // start.
            if work.is_err() && cancel.is_cancelled() {
                inner.handoff = None;
                let _ = std::fs::remove_dir_all(handoff::manifest::blobs_dir(&root, handoff_id));
            }
            drop(inner);
            self.tell();
            work
        }
    }

    /// Cancels an active stopped-world host handoff (either side).
    pub async fn handoff_cancel(&self, room_id: &str, handoff_id: &str) -> LauncherResult<()> {
        {
            let mut inner = lock(&self.inner);
            if inner
                .handoff
                .as_ref()
                .is_some_and(|h| h.room == room_id && h.handoff_id.as_deref() == Some(handoff_id))
            {
                // The token stays until the handoff's own work ends, so no
                // new handoff, room or change of a world starts beside it.
                if let Some(cancel) = inner.handoff_cancel.as_ref() {
                    cancel.cancel();
                }
                inner.handoff = None;
            }
        }
        self.tell();
        self.client
            .handoff_cancel(room_id, handoff_id)
            .await
            .map_err(LauncherError::from)
    }
}

#[cfg(not(target_os = "android"))]
fn pick_handoff_gate(
    summary: &service::HandoffSummary,
    relays: &[Relay],
    times: &Times,
) -> (String, Option<iroh::RelayUrl>) {
    let mut best: Option<(u32, String, iroh::RelayUrl)> = None;
    for gate in &summary.giver_gates {
        if let Some(relay) = relays.iter().find(|r| r.name == gate.relay) {
            let cost = gate
                .rtt_ms
                .unwrap_or(500)
                .saturating_add(times.get(&relay.name).copied().unwrap_or(500));
            if best.as_ref().is_none_or(|(b, _, _)| cost < *b) {
                best = Some((cost, gate.endpoint.clone(), relay.url.clone()));
            }
        }
    }
    if let Some((_, ep, url)) = best {
        return (ep, Some(url));
    }
    (
        summary.giver_endpoint.clone(),
        relays.first().map(|r| r.url.clone()),
    )
}

/// A generation of mods from an installation with a mod loader.
async fn build_pack(
    client: &WorldsClient,
    state: &AppState,
    mods: &crate::mods::Mods,
    root: &DataRoot,
    instance: &crate::storage::models::InstanceFile,
    loader: &crate::loader::LoaderChoice,
) -> Result<pack::Built, pack::Unbuilt> {
    pack::check_supported(loader, &instance.version_id)?;
    mods.content.ensure_idle(instance.id)?;
    crate::mods::online(state)?;
    let harmful = mods.harmful().await?;
    let catalog = client.catalog(&mods.client).await;
    let mut built = pack::build(
        &catalog,
        &harmful,
        &root.game_dir(instance.id),
        loader,
        pack::Settings::Kept,
    )
    .await?;
    pack::check_server(&catalog, &built, &instance.version_id).await?;
    built.pack.source = Some(instance.id);
    Ok(built)
}

/// Keeps a generation in a world just made (blocking); a failure takes the
/// world away again.
fn with_pack(
    root: &DataRoot,
    mut created: world::WorldFile,
    built: Option<pack::Built>,
) -> LauncherResult<world::WorldFile> {
    let Some(built) = built else {
        return Ok(created);
    };
    let kept = pack::store(root, &created, built).and_then(|generation| {
        created.pack = Some(generation);
        world::save(root, &created)
    });
    match kept {
        Ok(()) => Ok(created),
        Err(error) => {
            let _ = std::fs::remove_dir_all(root.world_dir(created.id));
            Err(error)
        }
    }
}

fn check_description(description: &str) -> LauncherResult<()> {
    if description.chars().count() > 500 {
        return Err(LauncherError::invalid_input(
            "A room description can be at most 500 characters.",
        ));
    }
    Ok(())
}

/// The room's world is not on this computer.
fn elsewhere() -> LauncherError {
    LauncherError::new(
        ErrorCode::InstanceNotFound,
        "This room's world is kept on another computer.",
    )
}

/// The computer's memory in bytes, zero when unknown.
fn physical_memory() -> u64 {
    crate::validation::MemoryPolicy::detect()
        .map(|m| m.physical_mib * 1024 * 1024)
        .unwrap_or(0)
}

/// Asks the server to save and stop; it is killed if it does not in time.
async fn stop_server(server: Arc<host::HostedServer>) {
    let _ = tokio::task::spawn_blocking(move || server.stop(host::STOP_GRACE)).await;
}

/// Hosting that ends by itself (the server exited, the session was lost)
/// stops the rest.
async fn watch_hosting(worlds: std::sync::Weak<Worlds>, hosting: Arc<Hosting>) {
    loop {
        tokio::time::sleep(Duration::from_secs(1)).await;
        let Some(worlds) = worlds.upgrade() else {
            return;
        };
        let current = lock(&worlds.inner)
            .hosting
            .as_ref()
            .is_some_and(|h| Arc::ptr_eq(h, &hosting));
        if !current {
            return;
        }
        if let Some(ending) = hosting.host.ended() {
            if ending != Ending::Stopped {
                stop_server(hosting.server()).await;
                worlds
                    .back_up_after_play(hosting.server().status().world_id)
                    .await;
            }
            // Kept in the view until the player closes it or starts again.
            worlds.tell();
            return;
        }
    }
}

fn view_of(
    inner: &Inner,
    solo: Option<super::solo::SoloView>,
    waiting: Vec<super::waiting::WaitingView>,
) -> WorldsView {
    WorldsView {
        preparing: inner.preparing.clone(),
        hosting: inner.hosting.as_ref().map(|h| {
            let server = h.server().status();
            let status = h.host.status();
            let restarting = h.served.is_restarting();
            let rescue = lock(&h.rescue).clone();
            HostingView {
                room: h.room.clone(),
                world: server.world_id,
                phase: if restarting {
                    host::Phase::Restarting
                } else {
                    server.phase
                },
                restart: lock(&h.restart).clone(),
                ended: match status.ended {
                    Some(Ending::ServerExited) if rescue.is_some() => Some(Ending::GaveUp),
                    other => other,
                },
                rescue,
                beside: {
                    let left =
                        super::memory::left_for_game(h.physical_memory_bytes, h.server_heap_mib);
                    Beside {
                        plain: super::memory::enough_for_game(left, false),
                        modded: super::memory::enough_for_game(left, true),
                    }
                },
                players: server.players,
                paths: status.paths,
                pings: status.pings,
                better_host: status.better_host,
                reopening: status.reopening,
                clean: server.clean,
                health: h
                    .health
                    .lock()
                    .unwrap_or_else(PoisonError::into_inner)
                    .clone(),
            }
        }),
        guest: inner.guest.as_ref().map(|g| GuestView {
            room: g.room().to_owned(),
            connected: g.connected(),
            refused: g.refused().flatten(),
            path: g.path(),
            relay_place: g.relay().and_then(|relay| {
                inner
                    .listed
                    .as_ref()
                    .and_then(|(_, places)| places.get(&relay).cloned())
            }),
            reconnecting: g.reconnecting(),
            gave_up: g.gave_up(),
        }),
        failed: inner.failed.clone(),
        maintenance: inner.maintenance,
        solo,
        waiting,
        handoff: inner.handoff.clone(),
    }
}

/// Download progress of the server and Java, told a few times a second.
struct Progress {
    worlds: Arc<Worlds>,
}

impl ProgressSink for Progress {
    fn progress(&self, progress: &DownloadProgress) {
        let due = {
            let mut inner = lock(&self.worlds.inner);
            let Some(preparing) = inner.preparing.as_mut() else {
                return;
            };
            preparing.downloaded_bytes = progress.downloaded_bytes;
            preparing.total_bytes = progress.total_download_bytes;
            inner.told.is_none_or(|t| t.elapsed() >= PROGRESS_EVERY)
        };
        if due {
            self.worlds.tell();
        }
    }
}

/// A computer's name in the device list: its system, never its host name.
fn device_name() -> String {
    let system = sysinfo::System::name().unwrap_or_else(|| std::env::consts::OS.to_owned());
    format!("{system} ({})", std::env::consts::ARCH)
}

/// The launcher account's access token, for worlds.lapi.sh.
pub struct AccountToken<R: tauri::Runtime>(pub tauri::AppHandle<R>);

impl<R: tauri::Runtime> Token for AccountToken<R> {
    fn token(&self) -> BoxFuture<'_, Result<SecretString, Problem>> {
        use crate::launcher_account::{AccountProblem, LauncherAccount};
        use tauri::Manager;
        Box::pin(async move {
            let account = Arc::clone(&self.0.state::<Arc<LauncherAccount>>());
            match account.access_token(&self.0.state::<AppState>()).await {
                Ok(token) => Ok(token),
                Err(AccountProblem::Network) => Err(Problem::Network),
                Err(AccountProblem::Server | AccountProblem::TooMany) => Err(Problem::Server),
                Err(_) => Err(Problem::SignedOut),
            }
        })
    }

    fn language(&self) -> String {
        use tauri::Manager;
        let state = self.0.state::<AppState>();
        state.settings().language.as_str().to_owned()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn an_installation_unfit_for_mods_says_why() {
        use crate::loader::{LoaderChoice, LoaderKind};
        let with = |kind| LoaderChoice {
            kind,
            version: "1.0".into(),
        };
        assert_eq!(unfit(None, "1.21.1"), Some(Unfit::NoLoader));
        assert_eq!(
            unfit(Some(&with(LoaderKind::OptiFine)), "1.21.1"),
            Some(Unfit::NoServer)
        );
        assert_eq!(unfit(Some(&with(LoaderKind::Fabric)), "1.16.5"), None);
        assert_eq!(
            unfit(Some(&with(LoaderKind::Fabric)), "1.2.5"),
            Some(Unfit::Untested)
        );
        assert_eq!(
            unfit(Some(&with(LoaderKind::Fabric)), "25w14craftmine"),
            Some(Unfit::Untested)
        );
        let json = serde_json::to_value(UnfitSource {
            instance_id: InstanceId::generate(),
            name: "Plain".into(),
            minecraft: "1.21.1".into(),
            loader: None,
            reason: Unfit::NoLoader,
        })
        .unwrap();
        assert_eq!(json["reason"], "no_loader");
        assert!(json["loader"].is_null());
    }

    #[test]
    fn failures_are_named_by_problem_or_code() {
        let error: LauncherError = Problem::RoomFull.into();
        assert_eq!(failure_name(&error), "room_full");
        assert_eq!(failure_name(&elsewhere()), "INSTANCE_NOT_FOUND");
    }

    #[test]
    fn the_device_name_is_the_system_not_the_host() {
        let name = device_name();
        assert!(name.ends_with(&format!("({})", std::env::consts::ARCH)));
        if let Some(host) = sysinfo::System::host_name()
            && host.len() > 3
        {
            assert!(!name.contains(&host), "{name}");
        }
    }

    #[test]
    fn a_refusal_names_what_keeps_this_computer_busy() {
        let with = |error: LauncherError| error.safe_details.unwrap()[BUSY_WITH].to_string();
        let mut inner = Inner::default();
        assert!(taken(&inner).is_none());
        inner.maintenance = true;
        assert_eq!(with(taken(&inner).unwrap()), "changing");
        inner.handoff_cancel = Some(CancelToken::new());
        assert_eq!(with(taken(&inner).unwrap()), "preparing");
        // Only a friend's world and an open one go together, and nothing else beside.
        assert_eq!(
            with(in_the_way(&inner, "r", Stage::Joining).unwrap()),
            "preparing"
        );
        assert!(in_the_way(&Inner::default(), "r", Stage::Server).is_none());
        for (stage, hosting, guest, together) in [
            (Stage::Joining, Some("mine"), None, true),
            (Stage::Server, None, Some("theirs"), true),
            (Stage::Joining, Some("r"), None, false),
            (Stage::Server, None, Some("r"), false),
            (Stage::Joining, None, Some("theirs"), false),
            (Stage::Server, Some("mine"), None, false),
            (Stage::Joining, Some("mine"), Some("theirs"), false),
            (Stage::Trying, None, Some("theirs"), false),
        ] {
            assert_eq!(
                goes_beside(stage, "r", hosting, guest),
                together,
                "{stage:?}"
            );
        }
        for word in [with(hosted()), with(busy("own_world"))] {
            assert!(crate::stats::usage::WORLD_BUSY.contains(&word.as_str()));
        }
    }

    #[test]
    fn an_idle_view_is_empty() {
        let view = view_of(&Inner::default(), None, Vec::new());
        assert_eq!(view, WorldsView::default());
        let json = serde_json::to_value(&view).unwrap();
        assert_eq!(
            json,
            serde_json::json!({
                "preparing": null,
                "hosting": null,
                "guest": null,
                "failed": null,
                "maintenance": false,
                "solo": null,
                "waiting": []
            })
        );
    }
}
