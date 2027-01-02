//! "Invite friends to a single-player world": the player's own single-player
//! game opened for friends while they play it.
//!
//! The launcher mod opens a second listener of the game's integrated server
//! on 127.0.0.1 when asked through the run's `share/` folder ([`channel`]).
//! The launcher keeps a room of kind `single` at worlds.lapi.sh for the world
//! and puts the same tunnel in front of that listener as in front of its own
//! world servers ([`super::hosting`]): a guest gets in only with a ticket of
//! the room's session, under the nick of their account, and only nicks of the
//! room's members are let in by the mod. Before the first guest the world is
//! saved, autosave held, and the save backed up (kept like world backups,
//! the last 10). When the player leaves the world or quits, the room closes.

pub mod channel;
pub mod mark;
pub mod mods;
pub mod server;
#[cfg(test)]
mod tests;

use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use serde::Serialize;

use self::channel::{Game, ModError};
use self::server::{Requests, SoloServer};
use super::app::{self, Worlds};
use super::hosting::{self, RoomHost, WorldServer};
use super::pack::{self as hosting_pack, MissingMod};
use super::service::{Room, RoomKind, SessionPack};
use super::waiting::LOOK_AGAIN;
use crate::backup::store::{Reason, Scope, Store};
use crate::error::{ErrorCode, LauncherError, LauncherResult};
use crate::state::AppState;
use crate::state::dto::{RunKind, RunState};
use crate::storage::paths::{DataRoot, InstanceId};
use crate::sync::lock;

/// Players through the second listener; the room's sessions take the host too.
pub const MAX_PLAYERS: u32 = 8;

/// Friends at once in a world a phone hosts, by the phone's tier and memory (stage
/// 15): its own game and the server share one processor. The lab measured three guests
/// running through new chunks for an hour while the host played:
/// a strong phone held 20 ticks a second and over 50 frames
/// with three; a middle one too, with under 1 GB of memory left, so it hosts two; a light
/// one with a slow processor but 8 GB held 20 ticks with one or two and fell to 4 with
/// three, so it hosts one. A light phone short of memory hosts none.
pub fn phone_guests(tier: crate::smooth::Tier, physical_mib: Option<u64>) -> u32 {
    match tier {
        crate::smooth::Tier::Strong => 3,
        crate::smooth::Tier::Middle => 2,
        crate::smooth::Tier::Light if physical_mib.unwrap_or(0) >= 7 * 1024 => 1,
        crate::smooth::Tier::Light => 0,
    }
}

/// The game's own menus that get "Invite friends", for the mod: the pause menu and
/// "Open to LAN". On a phone the game screen has its own button over the pause menu, and one
/// that hosts for nobody (`guests`) gets none.
pub fn menu_buttons(guests: u32) -> Option<&'static str> {
    match (guests, crate::smooth::PHONE) {
        (0, _) => None,
        (_, true) => Some("lan"),
        (_, false) => Some("pause,lan"),
    }
}

/// Friends at once in a world this device hosts: a computer's are the mod's.
pub fn guest_limit(state: &AppState) -> u32 {
    if crate::smooth::PHONE {
        {
            let mib = state.physical_mib();
            phone_guests(crate::smooth::this_phone_tier(mib), mib)
        }
    } else {
        MAX_PLAYERS
    }
}
/// Backups made before guests, kept per world.
pub const KEEP_BACKUPS: usize = 10;
/// How long the mod may take to save every level.
const SAVE_WAIT: Duration = Duration::from_secs(if cfg!(test) { 5 } else { 120 });
/// How long the mod may take to open its listener.
const OPEN_WAIT: Duration = Duration::from_secs(if cfg!(test) { 5 } else { 20 });
const POLL: Duration = Duration::from_millis(200);
const PING_TIMEOUT: Duration = Duration::from_secs(3);
/// Game protocols a status answer may name.
const GAME_PROTOCOLS: std::ops::RangeInclusive<i64> = 5..=0x7FFF_FFFF;
/// Any protocol: the listener answers a status ping with its own.
const ANY_PROTOCOL: i32 = -1;
/// The namespace of the world IDs of single-player rooms.
const WORLD_NAMESPACE: uuid::Uuid = uuid::uuid!("5b0c7f8e-1d2a-4c3b-9e4f-6a7b8c9d0e1f");

/// Whether the launcher can reach the running game.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum Reach {
    /// The game runs with the launcher mod and its share folder.
    Linked,
    /// The launcher mod is off for this installation: it turns on with the
    /// next start of the game.
    ModOff,
    /// The game runs without the link: a demo, a version without the mod.
    Unsupported,
}

/// A world the game plays as its own.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct WorldLook {
    pub folder: String,
    pub name: String,
}

/// The world while it is open for friends.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct OpenView {
    pub room: String,
    /// The world's folder it was opened for.
    pub folder: String,
    /// Guests in the world now, by nick (kept in memory only).
    pub players: Vec<String>,
    /// When the copy of the world was made before guests, in ms since 1970.
    pub backup_at: Option<i64>,
}

/// What the interface shows about the game that runs now.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct SoloView {
    pub instance_id: InstanceId,
    pub reach: Reach,
    /// The world loaded in the game, if it plays its own.
    pub world: Option<WorldLook>,
    pub open: Option<OpenView>,
    /// The world is being saved, copied and opened.
    pub opening: bool,
    /// Why the last opening failed, as a problem name or error code.
    pub failed: Option<String>,
    /// Mod jars of the installation friends could not install when it was looked at: the
    /// catalog did not have them. Each with how its search stands; once every one is
    /// ready, friends can be invited.
    pub missing_mods: Vec<MissingMod>,
    /// Mod jars the catalog blocks as harmful (cannot be opened even manually).
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub harmful_mods: Vec<String>,
    /// Friends at once this device lets in: 0 on a phone too weak to host.
    pub limit: u32,
}

/// The running game as last seen.
#[derive(Debug, Clone, PartialEq, Eq)]
struct Seen {
    instance: InstanceId,
    run: String,
    reach: Reach,
    share: Option<PathBuf>,
    /// The mod's last fresh report, with its time taken out.
    game: Option<Game>,
}

struct Opened {
    room: String,
    run: String,
    requests: Arc<Requests>,
    server: Arc<SoloServer>,
    host: RoomHost,
    port: u16,
    backup_at: Option<i64>,
}

#[derive(Default)]
struct Inner {
    seen: Option<Seen>,
    open: Option<Arc<Opened>>,
    opening: bool,
    failed: Option<String>,
    /// The highest request `seq` written in the run, by run.
    written: Option<(String, u64)>,
    /// The run whose mods were looked up in the catalog, or are being.
    checked: Option<String>,
    /// What the catalog lacked of the run's mods, by run.
    missing: Option<(String, Vec<MissingMod>)>,
    /// When those still on their way are looked at again.
    look_again: Option<Instant>,
    /// The player passes the mods nobody has to friends now.
    passing: bool,
    /// Jars the catalog blocks as harmful, by run.
    harmful: Option<(String, Vec<String>)>,
    /// [`guest_limit`], once a look at the game has found it.
    limit: Option<u32>,
}

impl Inner {
    fn found_missing(&mut self, run: &str, mut missing: Vec<MissingMod>) {
        missing.truncate(self::mods::MAX_NAMES);
        if let Some((_, before)) = self.missing.as_ref().filter(|(of, _)| of == run) {
            hosting_pack::remember(before, &mut missing);
        }
        self.missing = Some((run.to_owned(), missing));
        self.look_again = Some(Instant::now() + LOOK_AGAIN);
    }

    /// The run whose mods are due another look, now marked as looked at.
    fn missing_due(&mut self, now: Instant) -> Option<(String, Vec<MissingMod>)> {
        if self.open.is_some()
            || self.opening
            || self.passing
            || self.look_again.is_none_or(|at| now < at)
        {
            return None;
        }
        let run = &self.seen.as_ref()?.run;
        let (of, missing) = self.missing.as_ref()?;
        if of != run || !missing.iter().any(MissingMod::on_the_way) {
            return None;
        }
        self.look_again = Some(now + LOOK_AGAIN);
        Some((of.clone(), missing.clone()))
    }
}

/// The player's own game as a room, kept in [`Worlds`].
#[derive(Default)]
pub struct Solo {
    inner: Mutex<Inner>,
}

impl Solo {
    /// Whether the world is open for friends or being opened.
    pub fn busy(&self) -> bool {
        let inner = lock(&self.inner);
        inner.opening || inner.open.is_some()
    }

    /// The run, its installation and its mods to pass to friends, now marked as being
    /// passed.
    pub(super) fn pass(&self) -> Option<(String, InstanceId, Vec<super::pass::Meant>)> {
        let mut inner = lock(&self.inner);
        if inner.passing || inner.opening || inner.open.is_some() {
            return None;
        }
        let (run, instance) = inner.seen.as_ref().map(|s| (s.run.clone(), s.instance))?;
        let (_, mods) = inner.missing.as_mut().filter(|(of, _)| *of == run)?;
        let names = super::pass::start(mods)?;
        inner.passing = true;
        Some((run, instance, names))
    }

    /// What became of the mods passed; those on their way are looked at right now.
    pub(super) fn passed(&self, run: &str, files: &[super::pass::Meant], done: &super::pass::Done) {
        let mut inner = lock(&self.inner);
        inner.passing = false;
        if let Some((_, mods)) = inner.missing.as_mut().filter(|(of, _)| of == run) {
            super::pass::finish(mods, files, done);
            inner.look_again = Some(Instant::now());
        }
    }

    pub fn view(&self) -> Option<SoloView> {
        let inner = lock(&self.inner);
        let seen = inner.seen.as_ref()?;
        let world = seen.game.as_ref().and_then(|g| g.world.as_ref());
        Some(SoloView {
            instance_id: seen.instance,
            reach: seen.reach,
            world: world.map(|w| WorldLook {
                folder: w.folder.clone(),
                name: w.name.clone(),
            }),
            open: inner.open.as_ref().map(|open| OpenView {
                room: open.room.clone(),
                folder: open.requests.folder().to_owned(),
                players: open.host.status().players,
                backup_at: open.backup_at,
            }),
            opening: inner.opening,
            failed: inner.failed.clone(),
            missing_mods: inner
                .missing
                .as_ref()
                .filter(|(run, _)| *run == seen.run)
                .map(|(_, mods)| mods.clone())
                .unwrap_or_default(),
            harmful_mods: inner
                .harmful
                .as_ref()
                .filter(|(run, _)| *run == seen.run)
                .map(|(_, names)| names.clone())
                .unwrap_or_default(),
            limit: inner.limit.unwrap_or(MAX_PLAYERS),
        })
    }
}

/// The ID of a single-player world in its room: the same for the same save
/// of the same installation, and telling nothing of either.
pub fn world_id(instance: InstanceId, folder: &str) -> String {
    use sha2::Digest as _;
    let digest = sha2::Sha256::new()
        .chain_update(WORLD_NAMESPACE.as_bytes())
        .chain_update(format!("{instance}/{folder}").as_bytes())
        .finalize();
    let mut bytes = [0_u8; 16];
    bytes.copy_from_slice(&digest[..16]);
    uuid::Builder::from_custom_bytes(bytes)
        .into_uuid()
        .hyphenated()
        .to_string()
}

/// The name a room of the world gets: the level's name, else its folder's,
/// within the service's 64 characters.
pub fn room_name(world: &channel::World) -> String {
    let name = if world.name.trim().is_empty() {
        &world.folder
    } else {
        &world.name
    };
    name.chars().take(64).collect::<String>().trim().to_owned()
}

/// The sending of a single-player room's FTB Quests: the book of
/// the player's installation and the save the game opened for friends.
fn solo_quests(
    state: &AppState,
    root: &DataRoot,
    instance: InstanceId,
    folder: &str,
    room: &str,
) -> Option<crate::worlds::quests::Sender> {
    // The folder is the mod's word: one plain name inside `saves/`.
    let plain = std::path::Path::new(folder)
        .components()
        .all(|c| matches!(c, std::path::Component::Normal(_)))
        && !folder.is_empty()
        && !folder.contains(['/', '\\']);
    if !plain {
        return None;
    }
    let game_dir = root.game_dir(instance);
    let place = crate::worlds::quests::Place {
        save: game_dir.join("saves").join(folder),
        book: game_dir,
        instance,
    };
    Some(crate::worlds::quests::Sender::new(
        root.clone(),
        place,
        room,
        state.settings().language.as_str(),
        crate::worlds::quests::known_players(state),
    ))
}

fn now_ms() -> i64 {
    chrono::Utc::now().timestamp_millis()
}

/// The game that runs now, as the launcher sees it: none unless a game of a
/// player's own installation (not a room's) runs.
fn look(state: &AppState, root: &DataRoot) -> Option<Seen> {
    let run = state.current_run()?;
    if run.kind != RunKind::Game || run.state != RunState::Running || run.probe.is_some() {
        return None;
    }
    let instance = state.instance(run.instance_id?)?;
    if instance.world_room.is_some() {
        return None;
    }
    let run_uuid = uuid::Uuid::parse_str(&run.run_id).ok()?;
    let share = channel::folder_of(&root.run_dir(instance.id, run_uuid));
    let reach = if share.is_some() {
        Reach::Linked
    } else if instance.launcher_skins && !instance.without_skins_mod() {
        Reach::Unsupported
    } else {
        Reach::ModOff
    };
    let now = now_ms();
    let game = share
        .as_deref()
        .and_then(channel::read_game)
        .filter(|g| g.fresh(now))
        .map(|mut g| {
            g.at = 0;
            g
        });
    Some(Seen {
        instance: instance.id,
        run: run.run_id,
        reach,
        share,
        game,
    })
}

/// Whether the opened world still runs with its listener.
fn alive(open: &Opened, seen: Option<&Seen>) -> bool {
    let Some(seen) = seen else {
        return false;
    };
    let Some(game) = &seen.game else {
        return false;
    };
    seen.run == open.run
        && game.port == Some(open.port)
        && game
            .world
            .as_ref()
            .is_some_and(|w| w.folder == open.requests.folder())
}

/// The mod refused or failed: its word as the failure's name.
fn mod_failed(error: ModError) -> LauncherError {
    let problem = match error {
        ModError::Bind => "solo_bind",
        ModError::WorldChanged => "solo_world_changed",
        ModError::Lan => "solo_lan",
        ModError::Unsupported => "solo_unsupported",
    };
    named(problem, "The game could not open the world for friends.")
}

/// An error the interface tells by its name.
fn named(problem: &'static str, message: &'static str) -> LauncherError {
    LauncherError::new(ErrorCode::InvalidInput, message)
        .with_detail("worldsProblem", problem.to_owned())
}

/// The player's name in the game is one the rooms cannot take (1 or 2
/// letters, or other characters), so nobody could be let in by it.
fn host_nick_unfit() -> LauncherError {
    named(
        "solo_host_nick",
        "Friends can join only a player whose name has 3 to 16 letters, digits or underscores.",
    )
}

/// Waits until the mod's report satisfies `ready`; fails on a report with an
/// error for a request at or after `seq`, a game gone or the time out.
async fn wait_for(
    share: &Path,
    seq: u64,
    within: Duration,
    ready: impl Fn(&Game) -> bool,
) -> LauncherResult<Game> {
    let until = Instant::now() + within;
    loop {
        let share = share.to_owned();
        let game = tokio::task::spawn_blocking(move || channel::read_game(&share))
            .await
            .ok()
            .flatten()
            .filter(|g| g.fresh(now_ms()));
        if let Some(game) = game
            && game.done >= seq
        {
            if let Some(error) = game.error {
                return Err(mod_failed(error));
            }
            if ready(&game) {
                return Ok(game);
            }
        }
        if Instant::now() >= until {
            return Err(named("solo_no_answer", "The game did not answer in time."));
        }
        tokio::time::sleep(POLL).await;
    }
}

/// Whether a status ping to the listener is answered by a Minecraft server;
/// its protocol, which the tunnel then requires of guests' games.
async fn ping(port: u16, mark: Option<Vec<u8>>) -> Option<i32> {
    let mark = mark?;
    tokio::task::spawn_blocking(move || {
        super::ping::status_after(port, ANY_PROTOCOL, PING_TIMEOUT, &mark)
            .filter(|s| GAME_PROTOCOLS.contains(&s.protocol))
            .and_then(|s| i32::try_from(s.protocol).ok())
    })
    .await
    .ok()
    .flatten()
}

/// The room of this world, made the first time.
async fn room_for(
    worlds: &Worlds,
    world: &channel::World,
    id: &str,
    minecraft: &str,
) -> LauncherResult<Room> {
    let rooms = worlds.client.rooms().await?;
    if let Some(room) = rooms
        .into_iter()
        .find(|r| r.role == "owner" && r.kind == RoomKind::Single && r.world.as_deref() == Some(id))
    {
        return Ok(room);
    }
    Ok(worlds
        .client
        .create_room(&room_name(world), "", id, minecraft, RoomKind::Single)
        .await?)
}

/// Backs up the world's folder before guests (blocking); the last
/// [`KEEP_BACKUPS`] are kept. `(when, links skipped, the snapshot)`.
fn back_up(
    root: &DataRoot,
    instance: &crate::storage::models::InstanceFile,
    folder: &str,
) -> LauncherResult<(crate::backup::store::SnapshotInfo, u64)> {
    let scope = Scope::World {
        name: folder.to_owned(),
    };
    let made = crate::backup::snapshot(root, instance, scope.clone(), Reason::BeforeGuests)?;
    Store::new(root.path()).prune_made_for(instance.id, &scope, Reason::BeforeGuests, KEEP_BACKUPS);
    Ok(made)
}

impl Worlds {
    /// Opens the world the player's game plays for the room's members, or
    /// keeps it open; the room's ID. With `manual_mods`, skips publishing a
    /// room pack for uncatalogued mods so friends join with their own matching
    /// installation (harmful mods are still refused).
    pub async fn solo_open(
        self: &Arc<Self>,
        state: &AppState,
        mods: &crate::mods::Mods,
        publish: hosting_pack::PublishRoom,
        manual_mods: bool,
    ) -> LauncherResult<String> {
        if let Some(error) = self.occupied() {
            return Err(error);
        }
        {
            let mut inner = lock(&self.solo.inner);
            if let Some(open) = &inner.open {
                return Ok(open.room.clone());
            }
            if inner.opening {
                return Err(app::busy("own_world"));
            }
            inner.opening = true;
            inner.failed = None;
        }
        self.tell();
        let result = self
            .solo_open_inner(state, mods, publish, manual_mods)
            .await;
        {
            let mut inner = lock(&self.solo.inner);
            inner.opening = false;
            match &result {
                Ok(opened) => inner.open = Some(Arc::clone(opened)),
                Err(error) => inner.failed = Some(app::failure_name(error)),
            }
        }
        if result.is_ok() {
            crate::stats::solo_world(crate::stats::SoloWorld::Opened);
        }
        self.tell();
        result.map(|opened| opened.room.clone())
    }

    async fn solo_open_inner(
        self: &Arc<Self>,
        state: &AppState,
        mods: &crate::mods::Mods,
        publish: hosting_pack::PublishRoom,
        manual_mods: bool,
    ) -> LauncherResult<Arc<Opened>> {
        let seen = lock(&self.solo.inner).seen.clone();
        let Some(seen) = seen else {
            return Err(named("solo_no_game", "The game is not running."));
        };
        let share = match (seen.reach, &seen.share) {
            (Reach::Linked, Some(share)) => share.clone(),
            (Reach::ModOff, _) => return Err(named("solo_mod_off", "The launcher mod is off.")),
            _ => {
                return Err(named(
                    "solo_unsupported",
                    "This game cannot be opened for friends.",
                ));
            }
        };
        let Some(game) = seen.game.clone() else {
            return Err(named("solo_no_answer", "The game did not answer."));
        };
        let Some(world) = game.world.clone() else {
            return Err(named("solo_no_world", "No world is loaded in the game."));
        };
        if game.host.is_none() {
            return Err(host_nick_unfit());
        }
        let limit = guest_limit(state);
        if limit == 0 {
            return Err(named(
                "solo_phone_weak",
                "This phone is too slow to host a world.",
            ));
        }
        let root = self.root()?.clone();
        let instance = state
            .instance(seen.instance)
            .ok_or_else(LauncherError::instance_not_found)?;
        app::nick_of(state)?;
        let id = world_id(instance.id, &world.folder);
        // A game with mods: guests get them from the catalog (W12), unless the
        // host opens in manual-mods mode for uncatalogued mods (harmful mods
        // remain blocked).
        let (pack, custom_mods) = match &instance.loader {
            None => (None, false),
            Some(_) if manual_mods => {
                let harmful = mods.harmful().await?;
                let bad = hosting_pack::solo_harmful(&harmful, &root.game_dir(instance.id)).await?;
                if !bad.is_empty() {
                    let mut inner = lock(&self.solo.inner);
                    inner.checked = Some(seen.run.clone());
                    inner.harmful = Some((seen.run.clone(), self::mods::listed(bad)));
                    return Err(named(
                        "solo_harmful_mods",
                        "The catalog blocks some of the game's mods as harmful.",
                    ));
                }
                (None, true)
            }
            Some(loader) => {
                let pack = self
                    .solo_pack(
                        state, mods, &root, &instance, loader, &id, &seen.run, publish,
                    )
                    .await?;
                (pack, false)
            }
        };
        let room = room_for(self, &world, &id, &instance.version_id).await?;

        let after = {
            let inner = lock(&self.solo.inner);
            inner
                .written
                .as_ref()
                .filter(|(run, _)| *run == seen.run)
                .map_or(0, |(_, seq)| *seq)
        };
        let key = mark::Key::new().ok_or_else(LauncherError::storage_unavailable)?;
        let requests = Arc::new(Requests::new(
            share.clone(),
            world.folder.clone(),
            after.max(game.done),
            key,
        ));
        let opened = self
            .solo_start(state, &root, &seen, &room, &requests, pack, custom_mods)
            .await;
        lock(&self.solo.inner).written = Some((seen.run.clone(), requests.last()));
        match opened {
            Ok(opened) => Ok(opened),
            Err(error) => {
                // Never left holding autosave or listening without a tunnel.
                let _ = requests.close();
                lock(&self.solo.inner).written = Some((seen.run.clone(), requests.last()));
                Err(error)
            }
        }
    }

    /// Saves and backs up the world, has the mod open its listener and puts
    /// the room's tunnel in front of it.
    #[allow(clippy::too_many_arguments)]
    async fn solo_start(
        self: &Arc<Self>,
        state: &AppState,
        root: &DataRoot,
        seen: &Seen,
        room: &Room,
        requests: &Arc<Requests>,
        pack: Option<SessionPack>,
        custom_mods: bool,
    ) -> LauncherResult<Arc<Opened>> {
        let share = seen
            .share
            .clone()
            .ok_or_else(LauncherError::storage_unavailable)?;
        // 1. Every level saved, autosave held while the save is copied.
        let seq = requests.send(true, true, false, &[])?;
        wait_for(&share, seq, SAVE_WAIT, |g| g.saved >= seq).await?;
        let backup = match state.instance(seen.instance) {
            Some(instance) => {
                let (root, folder) = (root.clone(), requests.folder().to_owned());
                state
                    .console()
                    .info("Backing up the world before friends join");
                app::blocking(move || back_up(&root, &instance, &folder)).await
            }
            None => Err(LauncherError::instance_not_found()),
        };
        if let Ok((info, skipped)) = &backup {
            crate::backup::told_done(state.console(), info, *skipped);
        }
        // 2. Autosave back on, the listener opened; nobody is let in until
        // the room's members are known.
        let seq = requests.send(false, false, true, &[])?;
        backup?;
        let backup_at = now_ms();
        let reported = wait_for(&share, seq, OPEN_WAIT, |g| g.port.is_some()).await?;
        let Some(port) = reported.port else {
            return Err(LauncherError::storage_unavailable());
        };
        // 3. The listener must be the game's own: it answers as a Minecraft
        // server, and guests' games must speak its protocol.
        let Some(protocol) = ping(port, requests.mark(mark::PING)).await else {
            return Err(named(
                "solo_no_listener",
                "The game's listener did not answer.",
            ));
        };
        let host = reported.host.clone().ok_or_else(host_nick_unfit)?;
        let quests = solo_quests(state, root, seen.instance, requests.folder(), &room.id);
        let server = Arc::new(
            SoloServer::new(
                Arc::clone(requests),
                host,
                port,
                protocol,
                Box::new(|| crate::stats::solo_world(crate::stats::SoloWorld::Guest)),
            )
            .with_quests(quests)
            .with_players(
                root.game_dir(seen.instance),
                root.game_dir(seen.instance)
                    .join("saves")
                    .join(requests.folder()),
                crate::worlds::players::solo_record(root, seen.instance, requests.folder()),
            ),
        );
        let relay_only = state.settings().worlds_relay_only;
        let (relays, times) = self.relays().await;
        let gates = app::bind_gates(&relays, &times, relay_only).await?;
        let rebind: hosting::Rebind = Arc::new(move || {
            let (relays, times) = (relays.clone(), times.clone());
            Box::pin(async move { app::bind_gates(&relays, &times, relay_only).await })
        });
        let host = hosting::start_with_mods(
            Arc::clone(&self.client),
            Arc::clone(&server) as Arc<dyn WorldServer>,
            gates,
            rebind,
            &room.id,
            guest_limit(state),
            pack,
            custom_mods,
            // The installation may have moved to another version with its modpack.
            state
                .instance(seen.instance)
                .map(|i| i.version_id)
                .filter(|v| *v != room.minecraft),
            self.on_change(),
        )
        .await?;
        Ok(Arc::new(Opened {
            room: room.id.clone(),
            run: seen.run.clone(),
            requests: Arc::clone(requests),
            server,
            host,
            port,
            backup_at: Some(backup_at),
        }))
    }

    /// The room pack of a game with mods: skips uncatalogued client-only and
    /// server-only jars, publishes the client side once for each set of files,
    /// and returns `None` when guests need no mods at all.
    #[allow(clippy::too_many_arguments)]
    async fn solo_pack(
        &self,
        state: &AppState,
        mods: &crate::mods::Mods,
        root: &DataRoot,
        instance: &crate::storage::models::InstanceFile,
        loader: &crate::loader::LoaderChoice,
        world: &str,
        run: &str,
        publish: hosting_pack::PublishRoom,
    ) -> LauncherResult<Option<SessionPack>> {
        crate::mods::online(state)?;
        let harmful = mods.harmful().await?;
        let game = root.game_dir(instance.id);
        let catalog = self.client.catalog(&mods.client).await;
        let check = hosting_pack::solo_check(&catalog, &harmful, &game).await?;
        {
            let mut inner = lock(&self.solo.inner);
            inner.checked = Some(run.to_owned());
            inner.harmful = Some((run.to_owned(), self::mods::listed(check.harmful.clone())));
            inner.found_missing(run, check.uncatalogued.clone());
        }
        if !check.harmful.is_empty() {
            return Err(named(
                "solo_harmful_mods",
                "The catalog blocks some of the game's mods as harmful.",
            ));
        }
        if !check.uncatalogued.is_empty() {
            return Err(named(
                "solo_not_in_catalog",
                "Friends cannot install some of the game's mods: the catalog does not have them.",
            ));
        }
        // Mod jars only: a player's own settings can hold tokens, server
        // addresses and waypoints, and the pack goes to the catalog.
        let Some(built) = hosting_pack::build_solo(&catalog, &harmful, &game, loader).await? else {
            return Ok(None);
        };
        // The game itself is the server here, so a release our servers fail on is fine.
        hosting_pack::check_loader(loader)?;
        let pack = self::mods::room_pack(root, world, built, &instance.version_id, publish).await?;
        Ok(Some(pack))
    }

    /// The game of an installation with mods plays its own world and its
    /// mods were not looked up yet in this run: the run and installation,
    /// now marked as looked up.
    fn solo_check_due(&self, state: &AppState) -> Option<(String, InstanceId)> {
        let mut inner = lock(&self.solo.inner);
        let seen = inner.seen.as_ref()?;
        let plays =
            seen.reach == Reach::Linked && seen.game.as_ref().is_some_and(|g| g.world.is_some());
        if !plays || inner.checked.as_deref() == Some(seen.run.as_str()) {
            return None;
        }
        state.instance(seen.instance)?.loader.as_ref()?;
        let due = (seen.run.clone(), seen.instance);
        inner.checked = Some(due.0.clone());
        Some(due)
    }

    /// Looks the run's mods up in the catalog, so the Worlds tab names those
    /// friends could not install before anyone is invited. A failure (no
    /// network) says nothing: opening looks again.
    async fn solo_check(
        &self,
        state: &AppState,
        mods: &crate::mods::Mods,
        run: String,
        instance: InstanceId,
    ) {
        let Ok(root) = self.root().cloned() else {
            return;
        };
        if crate::mods::online(state).is_err() {
            return;
        }
        let Ok(harmful) = mods.harmful().await else {
            return;
        };
        let game = root.game_dir(instance);
        let catalog = self.client.catalog(&mods.client).await;
        let Ok(check) = hosting_pack::solo_check(&catalog, &harmful, &game).await else {
            return;
        };
        {
            let mut inner = lock(&self.solo.inner);
            if inner.seen.as_ref().map(|s| &s.run) != Some(&run) {
                return;
            }
            inner.harmful = Some((run.clone(), self::mods::listed(check.harmful)));
            inner.found_missing(&run, check.uncatalogued);
        }
        self.tell();
    }

    /// Looks again at the mods the catalog is still looking for.
    async fn solo_look_again(
        &self,
        mods: &crate::mods::Mods,
        run: String,
        mut missing: Vec<MissingMod>,
    ) {
        let before = missing.clone();
        let catalog = self.client.catalog(&mods.client).await;
        hosting_pack::look_again(&catalog, &mut missing).await;
        if missing == before {
            return;
        }
        {
            let mut inner = lock(&self.solo.inner);
            // Opening it meanwhile looked at them all anew.
            if inner.missing.as_ref() != Some(&(run.clone(), before)) {
                return;
            }
            inner.missing = Some((run, missing));
        }
        self.tell();
    }

    /// Closes the world for friends: the session ends and the mod closes its
    /// listener, which disconnects the guests.
    pub async fn solo_close(&self) {
        let open = lock(&self.solo.inner).open.take();
        if let Some(open) = open {
            self.solo_end(&open).await;
        }
        self.tell();
    }

    async fn solo_end(&self, open: &Opened) {
        open.host.stop().await;
        let requests = Arc::clone(&open.requests);
        let _ = tokio::task::spawn_blocking(move || requests.close()).await;
        let mut inner = lock(&self.solo.inner);
        inner.written = Some((open.run.clone(), open.requests.last()));
    }

    /// Looks at the game once: the view follows it, and an opened world whose
    /// game left it (to the menu, another world, quit) or whose session ended
    /// closes.
    pub async fn solo_tick(&self, state: &AppState) {
        let seen = self.root().ok().and_then(|root| look(state, root));
        let (changed, ended) = {
            let mut inner = lock(&self.solo.inner);
            if inner.limit.is_none() {
                inner.limit = Some(guest_limit(state));
            }
            let mut ended = None;
            if let Some(open) = &inner.open {
                let alive = alive(open, seen.as_ref());
                let game = seen.as_ref().and_then(|s| s.game.as_ref());
                open.server.saw(
                    alive,
                    game.map_or(&[], |g| g.players.as_slice()),
                    game.map_or(0, |g| g.done),
                );
                let ending = open.host.ended();
                if !alive || ending.is_some() {
                    ended = inner.open.take();
                }
                if ending == Some(hosting::Ending::GuestStayed) {
                    inner.failed = Some("solo_guest_stayed".to_owned());
                }
            }
            let changed = inner.seen != seen || ended.is_some();
            if seen.as_ref().map(|s| &s.run) != inner.seen.as_ref().map(|s| &s.run) {
                inner.failed = None;
            }
            inner.seen = seen;
            (changed, ended)
        };
        if let Some(open) = ended {
            self.solo_end(&open).await;
        }
        if changed {
            self.tell();
        }
    }
}

/// Looks at the game every second while the launcher runs.
pub async fn watch<R: tauri::Runtime>(app: tauri::AppHandle<R>, worlds: Arc<Worlds>) {
    use tauri::Manager as _;
    let mut every = tokio::time::interval(Duration::from_secs(1));
    every.set_missed_tick_behavior(tokio::time::MissedTickBehavior::Delay);
    loop {
        every.tick().await;
        let state = app.state::<AppState>();
        worlds.solo_tick(&state).await;
        if let Some((run, instance)) = worlds.solo_check_due(&state)
            && let Some(mods) = app.try_state::<Arc<crate::mods::Mods>>()
        {
            let (mods, worlds, app) = (Arc::clone(&mods), Arc::clone(&worlds), app.clone());
            tauri::async_runtime::spawn(async move {
                worlds
                    .solo_check(&app.state::<AppState>(), &mods, run, instance)
                    .await;
            });
        }
        if crate::mods::online(&state).is_ok()
            && let Some(mods) = app.try_state::<Arc<crate::mods::Mods>>()
        {
            let due = lock(&worlds.solo.inner).missing_due(Instant::now());
            if let Some((run, missing)) = due {
                let (mods, worlds) = (Arc::clone(&mods), Arc::clone(&worlds));
                tauri::async_runtime::spawn(async move {
                    worlds.solo_look_again(&mods, run, missing).await;
                });
            }
            worlds.look_at_waiting(&app, &mods);
        }
    }
}
