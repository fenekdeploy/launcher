//! Hosting a room (plan W7): the world's server already runs on loopback; this
//! puts a tunnel endpoint in front of it, starts the room's session at
//! worlds.lapi.sh with that endpoint, renews the 30-second lease every 10
//! seconds and keeps the server in step with the room:
//!
//! - the whitelist follows the active members the renewal names;
//! - a guest's ticket is consumed by the service when its stream arrives
//!   ([`Admit`]); the admission names the account and its current nick, which
//!   the tunnel then requires in the login, and the account holds one place
//!   until its stream ends and the place is released;
//! - an admission the service revokes (the member left, was removed or
//!   banned) is kicked;
//! - an account seen before under another nick gets its player files moved
//!   to the new nick before it logs in ([`super::players`]);
//! - the server's operators follow the owner's choice of "Commands in the
//!   game" ([`super::ops`]): a chosen friend has them while in the world.
//!
//! The host keeps an endpoint on each relay (a [`Gate`]): a guest reaches it
//! through a relay only while it is connected there, and the service sends
//! each guest to the gate whose relay makes the shortest way.
//!
//! The session ends when the player stops hosting, the server exits, or the
//! service says the session is over (another start of the room, a restored
//! database). Then the tunnel stops accepting at once. A lease that lapsed
//! (the computer slept, the service could not be reached for 30 seconds)
//! cuts the guests off too, and while the server runs a new session is
//! opened on a fresh endpoint ([`Room`]).

use std::collections::{BTreeMap, BTreeSet, HashMap, HashSet};
use std::sync::atomic::{AtomicBool, AtomicU16, Ordering};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant, SystemTime};

use iroh::{Endpoint, EndpointId};
use serde::Serialize;
use tokio::sync::Notify;
use tokio::task::JoinHandle;

use super::host::HostedServer;
use super::identity::Nick;
use super::joining::PathKind;
use super::ops::{Change, Commands, Keeper};
use super::players;
use super::service::{
    self, BestHost, GuestPing, Problem, Renewal, Session, SessionPack, WorldsClient,
};
use crate::error::{ErrorCode, LauncherError, LauncherResult};
use crate::install::service::BoxFuture;
use crate::storage::paths::DataRoot;
use crate::sync::lock;
use crate::tunnel::frame::{AdmissionRequest, Refusal};
use crate::tunnel::host::{Admit, Admitted, TunnelHost};

/// How often the lease is renewed.
pub const RENEW_EVERY: Duration = Duration::from_millis(if cfg!(test) { 1_000 } else { 10_000 });

/// How long a lease lasts at the service. Tests renew every second but keep
/// a long lease: a lapsed lease cuts every guest off, and on a CI machine
/// running six jobs at once a renewal was answered more than two seconds late.
const LEASE: Duration = Duration::from_millis(if cfg!(test) { 10_000 } else { 30_000 });

/// How often the service hears the pings to the guests; a guest who
/// just came in is told at the next renewal.
const TELL_PINGS_EVERY: Duration = Duration::from_secs(60);

/// The most the service takes; more would refuse the whole renewal.
const MOST_PINGS: usize = 20;
const LONGEST_PING_MS: u32 = 10_000;

/// Another player is named as the better host only when the largest ping in
/// the room would drop by this much.
const BETTER_HOST_BY_MS: i64 = 20;

/// A wall clock turned back by more than this ends the lease.
const CLOCK_SLACK: Duration = Duration::from_secs(2);

/// How long a room waits after its server crashed for the restart to begin
/// the launcher looks every 10 seconds.
const CRASH_GRACE: Duration = Duration::from_secs(30);

/// Waits between tries to open a new session after a lapsed lease.
const REOPEN_FIRST: Duration = Duration::from_millis(if cfg!(test) { 200 } else { 2_000 });
const REOPEN_MOST: Duration = Duration::from_millis(if cfg!(test) { 1_000 } else { 30_000 });

/// What the room needs from the running world server.
pub trait WorldServer: Send + Sync + 'static {
    fn port(&self) -> u16;
    fn protocol(&self) -> i32;
    fn running(&self) -> bool;
    /// Players on the server now, the host's own game included.
    fn players(&self) -> u32;
    /// Writes the whitelist and has the server read it again.
    fn set_members(&self, members: &[Nick]) -> LauncherResult<()>;
    fn kick(&self, nick: &Nick) -> LauncherResult<()>;
    /// `account` is about to log in as `nick`.
    fn admitted(&self, account: &str, nick: &Nick) -> LauncherResult<()>;
    /// Bytes the tunnel sends before a guest's own on each connection.
    fn mark(&self, _nick: &Nick) -> Option<Vec<u8>> {
        None
    }

    /// Whether `nick` still plays in the world, when the server can tell.
    fn has_player(&self, _nick: &Nick) -> Option<bool> {
        None
    }

    /// The advancements players made since last asked, named for the feed
    /// May read the game's jars the first time.
    fn advancements(&self) -> Vec<service::Advancement> {
        Vec::new()
    }

    /// The sending of the world's FTB Quests to the room, when it
    /// has a book.
    fn quests(&self) -> Option<Arc<super::quests::Sender>> {
        None
    }

    /// Brings the server's operators in step with the owner's choice
    /// `guests` are the nicks of the open admissions.
    fn operators(&self, _guests: &BTreeSet<Nick>) {}

    /// The server restarts after a crash or hang: the room waits
    /// for it, and [`Self::running`] stays true meanwhile.
    fn restarting(&self) -> bool {
        false
    }

    /// The port the tunnel reads at each login, when the server may move
    /// to another one.
    fn port_cell(&self) -> Option<Arc<AtomicU16>> {
        None
    }
}

/// The launcher's own world server as a [`WorldServer`].
pub struct Served {
    /// The server now; a restart puts the new one here.
    server: Mutex<Arc<HostedServer>>,
    /// Where the tunnel sends logins: the server's port, 0 while it restarts.
    port: Arc<AtomicU16>,
    /// The server restarts after a crash or hang; the room waits for it.
    restarting: AtomicBool,
    /// When the server was first seen crashed: the room waits
    /// [`CRASH_GRACE`] for the restart to begin.
    crashed_at: Mutex<Option<Instant>>,
    /// No restart comes: the room ends with the server.
    giving_up: AtomicBool,
    /// The room's members as last written, for a restarted server.
    members: Mutex<Vec<Nick>>,
    pub root: DataRoot,
    /// The launcher's language, for advancement titles.
    pub language: String,
    /// The world's advancements by `en_us` title, read once.
    pub names: std::sync::OnceLock<Option<Names>>,
    pub quests: Option<Arc<super::quests::Sender>>,
    /// Who of the room is an operator.
    pub ops: Option<Mutex<Keeper>>,
}

/// A world's advancement ids by the `en_us` titles its server writes, and
/// their titles in the launcher's language.
pub struct Names {
    by_title: HashMap<String, String>,
    local: BTreeMap<String, String>,
}

impl Served {
    pub fn new(server: Arc<HostedServer>, root: DataRoot, language: String) -> Self {
        Self {
            port: Arc::new(AtomicU16::new(server.port())),
            server: Mutex::new(server),
            restarting: AtomicBool::new(false),
            members: Mutex::new(Vec::new()),
            crashed_at: Mutex::new(None),
            giving_up: AtomicBool::new(false),
            root,
            language,
            names: std::sync::OnceLock::new(),
            quests: None,
            ops: None,
        }
    }

    /// The world server now.
    pub fn current(&self) -> Arc<HostedServer> {
        Arc::clone(&lock(&self.server))
    }

    /// The server crashed or hung and another starts: the room
    /// stays open, and no login reaches a server until [`Self::restarted`].
    pub fn restarting(&self) {
        self.restarting.store(true, Ordering::Release);
        self.port.store(0, Ordering::Release);
    }

    /// `server` takes the place of the one that crashed. Only the swap: it is done
    /// under the worlds' lock, and the files and the server's console wait for
    /// [`Self::restarted`], outside it.
    pub fn took_over(&self, server: Arc<HostedServer>) {
        *lock(&self.server) = server;
    }

    /// The server that [`Self::took_over`] gets its members, and logins go to it.
    pub fn restarted(&self) {
        let port = self.current().port();
        // It started with the owner alone on its whitelist.
        let members = lock(&self.members).clone();
        if !members.is_empty() {
            let _ = self.write_members(&members);
        }
        self.port.store(port, Ordering::Release);
        *lock(&self.crashed_at) = None;
        self.restarting.store(false, Ordering::Release);
    }

    fn write_members(&self, members: &[Nick]) -> LauncherResult<()> {
        super::world::write_whitelist(&self.root, self.current().world_id(), members)?;
        self.current().command("whitelist reload")?;
        self.change_operators(|keeper| keeper.set_members(members))
    }

    /// Whether another server starts in place of one that crashed or hung.
    pub fn is_restarting(&self) -> bool {
        self.restarting.load(Ordering::Acquire)
    }

    /// The restart did not happen: the room ends with the server.
    pub fn not_restarted(&self) {
        self.giving_up.store(true, Ordering::Release);
        self.restarting.store(false, Ordering::Release);
    }

    /// Keeps the operators for `owner`, whose game plays without an
    /// admission, as `commands` says; the server started with
    /// [`super::ops::write_ops`] of the same choice.
    #[must_use]
    pub fn with_operators(mut self, owner: Nick, commands: Commands) -> Self {
        self.ops = Some(Mutex::new(Keeper::new(owner, commands)));
        self
    }

    /// The owner's new choice of "Commands in the game", at once.
    pub fn set_commands(&self, commands: Commands) -> LauncherResult<()> {
        self.change_operators(|keeper| keeper.set_commands(commands))
    }

    /// Applies what `step` makes of the operators, in order, with the keeper
    /// held so two steps never interleave.
    fn change_operators(
        &self,
        step: impl FnOnce(&mut Keeper) -> Vec<Change>,
    ) -> LauncherResult<()> {
        let Some(ops) = &self.ops else {
            return Ok(());
        };
        let mut keeper = lock(ops);
        for change in step(&mut keeper) {
            self.current().command(&change.command())?;
        }
        Ok(())
    }

    fn is_owner(&self, nick: &Nick) -> bool {
        self.ops
            .as_ref()
            .is_some_and(|ops| lock(ops).owner() == nick)
    }

    /// Sends the world's FTB Quests to the room too.
    #[must_use]
    pub fn with_quests(mut self, quests: Option<super::quests::Sender>) -> Self {
        self.quests = quests.map(Arc::new);
        self
    }

    fn names(&self) -> Option<&Names> {
        self.names
            .get_or_init(|| {
                let id = self.current().world_id();
                let minecraft = super::world::load(&self.root, id).ok()?.minecraft;
                let dir = self.root.world_server_dir(id);
                let (mods, packs) = (dir.join("mods"), dir.join("world").join("datapacks"));
                let inputs = |language: &str| {
                    crate::advancements::version_inputs(
                        &self.root,
                        Some(&minecraft),
                        Some(&mods),
                        Some(&packs),
                        language,
                    )
                };
                let english = crate::advancements::titles(&inputs("en")?)?;
                let local = crate::advancements::titles(&inputs(&self.language)?)?;
                // A title two advancements share names neither.
                let mut by_title: HashMap<String, Option<String>> = HashMap::new();
                for (id, title) in english {
                    by_title
                        .entry(title)
                        .and_modify(|seen| *seen = None)
                        .or_insert(Some(id));
                }
                Some(Names {
                    by_title: by_title
                        .into_iter()
                        .filter_map(|(title, id)| Some((title, id?)))
                        .collect(),
                    local,
                })
            })
            .as_ref()
    }
}

impl WorldServer for Served {
    fn port(&self) -> u16 {
        self.current().port()
    }

    /// The server's gate lets in only marked connections (finding 48).
    fn mark(&self, nick: &Nick) -> Option<Vec<u8>> {
        self.current().mark(nick.as_str())
    }

    fn protocol(&self) -> i32 {
        self.current().protocol()
    }

    /// From the players the server's log shows in the world: a guest cut off
    /// who stays ends hosting ([`Ending::GuestStayed`]). Nobody plays while the
    /// server starts again; a server not ready cannot tell.
    fn has_player(&self, nick: &Nick) -> Option<bool> {
        if self.restarting.load(Ordering::Acquire) {
            return Some(false);
        }
        let status = self.current().status();
        if status.phase != super::host::Phase::Ready {
            return None;
        }
        Some(
            status
                .players
                .iter()
                .any(|p| p.eq_ignore_ascii_case(nick.as_str())),
        )
    }

    fn running(&self) -> bool {
        if self.restarting.load(Ordering::Acquire) {
            return true;
        }
        let server = self.current();
        if server.status().phase != super::host::Phase::Exited {
            return true;
        }
        // A crash: the room waits a little for the restart to begin.
        if self.giving_up.load(Ordering::Acquire) || !server.crashed() {
            return false;
        }
        lock(&self.crashed_at)
            .get_or_insert_with(Instant::now)
            .elapsed()
            < CRASH_GRACE
    }

    fn restarting(&self) -> bool {
        self.restarting.load(Ordering::Acquire)
    }

    fn port_cell(&self) -> Option<Arc<AtomicU16>> {
        Some(Arc::clone(&self.port))
    }

    fn players(&self) -> u32 {
        if self.restarting.load(Ordering::Acquire) {
            return 0;
        }
        u32::try_from(self.current().status().players.len()).unwrap_or(u32::MAX)
    }

    fn set_members(&self, members: &[Nick]) -> LauncherResult<()> {
        members.clone_into(&mut lock(&self.members));
        self.write_members(members)
    }

    fn kick(&self, nick: &Nick) -> LauncherResult<()> {
        // Only a revoked admission is kicked: its commands go first.
        let deopped = self.change_operators(|keeper| keeper.revoked(nick));
        // A nick is letters, digits and underscores: a single safe word.
        self.current().command(&format!("kick {}", nick.as_str()))?;
        deopped
    }

    fn admitted(&self, account: &str, nick: &Nick) -> LauncherResult<()> {
        // The owner's game plays without an admission: a guest under the
        // owner's nick would log in as the owner.
        if self.is_owner(nick) {
            return Err(LauncherError::invalid_input(
                "Guests can’t play with the owner’s nick.",
            ));
        }
        let now = chrono::Utc::now().timestamp();
        let earlier = players::admitted(&self.root, self.current().world_id(), account, nick, now)?;
        self.change_operators(|keeper| keeper.admitted(account, nick, earlier.as_ref()))
    }

    fn operators(&self, guests: &BTreeSet<Nick>) {
        let Some(ops) = &self.ops else {
            return;
        };
        let owner = lock(ops).owner().clone();
        // In the world through the room's tunnel, or the owner's own game.
        let in_world: BTreeSet<Nick> = self
            .current()
            .status()
            .players
            .iter()
            .filter_map(|n| Nick::parse(n).ok())
            .filter(|n| *n == owner || guests.contains(n))
            .collect();
        let listed = super::ops::listed(&self.root, self.current().world_id());
        // A command fails only once the server stops, with its operators.
        let _ = self.change_operators(|keeper| keeper.sync_listed(&in_world, &listed));
    }

    fn advancements(&self) -> Vec<service::Advancement> {
        let made = self.current().take_advancements();
        if made.is_empty() {
            return Vec::new();
        }
        made_for_feed(made, self.names())
    }

    fn quests(&self) -> Option<Arc<super::quests::Sender>> {
        self.quests.clone()
    }
}

/// Names each advancement by its id and the launcher's title when the
/// server's `en_us` title is known; else it goes as the server wrote it.
fn made_for_feed(made: Vec<super::host::Made>, names: Option<&Names>) -> Vec<service::Advancement> {
    made.into_iter()
        .map(|m| {
            let id = names.and_then(|n| n.by_title.get(&m.title));
            let title = names
                .zip(id)
                .and_then(|(n, id)| n.local.get(id))
                .cloned()
                .unwrap_or(m.title);
            service::Advancement {
                nick: m.nick.as_str().to_owned(),
                kind: m.kind.as_str(),
                advancement: id.cloned(),
                title,
            }
        })
        .collect()
}

/// Why hosting ended.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum Ending {
    /// The player stopped it.
    Stopped,
    /// The world server exited.
    ServerExited,
    /// The service ended the session: another start, a lapsed lease or a
    /// restored database.
    SessionLost,
    /// The room is gone or this account no longer owns it.
    RoomGone,
    /// A member whose admission was revoked was still in the world a few
    /// seconds later: hosting ends to cut them off.
    GuestStayed,
    /// The server crashed or hung more often within the hour than it may
    /// restart; only the view says it, the room ends as
    /// [`Ending::ServerExited`].
    GaveUp,
}

/// How often a revoked member still shown in the world is looked for again,
/// and how many times before hosting ends: a server busy saving or making
/// land writes the line of their leaving late.
const LEAVE_GRACE: Duration = Duration::from_secs(3);
const LEAVE_LOOKS: u32 = 10;

/// What the hosting panel shows. Nicks stay in memory.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct HostingStatus {
    pub room: String,
    pub session: String,
    pub players: Vec<String>,
    /// How each guest reaches this computer, by nick, once a path is chosen.
    pub paths: BTreeMap<String, PathKind>,
    /// Each guest's ping in milliseconds on that path, by nick.
    pub pings: BTreeMap<String, u32>,
    /// A guest who would host with a clearly smaller largest ping.
    pub better_host: Option<BetterHost>,
    pub ended: Option<Ending>,
    /// The lease lapsed while the server runs; a new session is being opened.
    pub reopening: bool,
}

/// Another player in the world as a host: the largest ping in the room with
/// them, and now, both estimated through the relays.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct BetterHost {
    pub nick: String,
    pub worst_ms: u32,
    pub now_ms: u32,
}

/// One of the host's endpoints for a session: on one relay (none on
/// loopback, in tests), with this computer's round trip to that relay.
pub struct Gate {
    pub endpoint: Endpoint,
    pub relay: Option<String>,
    pub rtt_ms: Option<u32>,
}

struct Shared {
    client: Arc<WorldsClient>,
    server: Arc<dyn WorldServer>,
    room: String,
    session: Session,
    /// Open admissions by ID, with their nick.
    admissions: Mutex<HashMap<String, Nick>>,
    /// The guest computer of each open admission.
    peers: Mutex<HashMap<String, EndpointId>>,
    /// The paths and pings (to 10 ms) last told, to tell again on a change.
    paths: Mutex<(BTreeMap<String, PathKind>, BTreeMap<String, u32>)>,
    /// The service's estimate from the last renewal.
    best_host: Mutex<Option<BestHost>>,
    /// The room's members; held while they are written to the world server,
    /// so two writes never cross and an older list never wins.
    members: Mutex<BTreeSet<Nick>>,
    /// Admissions the service revoked, for one still being let in as the
    /// renewal came (bounded: emptied past [`MAX_REVOKED`]).
    revoked: Mutex<HashSet<String>>,
    ended: Mutex<Option<Ending>>,
    stop: Notify,
    on_change: Arc<dyn Fn() + Send + Sync>,
    /// The session's endpoints, the first the one the service names.
    endpoints: Vec<Endpoint>,
    tunnel: Mutex<Option<TunnelHost>>,
}

impl Shared {
    /// Ends hosting once: no new streams, and the endpoint closes, which cuts
    /// off every guest in the tunnel.
    fn end(&self, ending: Ending) -> bool {
        let mut ended = lock(&self.ended);
        if ended.is_some() {
            return false;
        }
        *ended = Some(ending);
        drop(ended);
        let tunnel = lock(&self.tunnel).take();
        if ending == Ending::SessionLost
            && let Some(tunnel) = &tunnel
        {
            // The world still runs and the room opens again: guests wait instead
            // of hearing the world closed.
            tunnel.close_all(crate::tunnel::host::CLOSE_REOPENING, b"reopening");
        }
        drop(tunnel);
        for endpoint in self.endpoints.clone() {
            tokio::spawn(async move { endpoint.close().await });
        }
        self.stop.notify_waiters();
        (self.on_change)();
        true
    }

    fn ended(&self) -> Option<Ending> {
        *lock(&self.ended)
    }

    /// Brings the operators in step with who is in the world now.
    fn operators(&self) {
        let guests: BTreeSet<Nick> = lock(&self.admissions).values().cloned().collect();
        self.server.operators(&guests);
    }

    /// How each admitted guest reaches this computer now, and its ping in
    /// milliseconds, by nick.
    fn paths(&self) -> (BTreeMap<String, PathKind>, BTreeMap<String, u32>) {
        let guests: Vec<(String, EndpointId)> = {
            let (admissions, peers) = (lock(&self.admissions), lock(&self.peers));
            admissions
                .iter()
                .filter_map(|(id, nick)| Some((nick.as_str().to_owned(), *peers.get(id)?)))
                .collect()
        };
        let tunnel = lock(&self.tunnel);
        let Some(tunnel) = tunnel.as_ref() else {
            return Default::default();
        };
        let mut paths = BTreeMap::new();
        let mut pings = BTreeMap::new();
        for (nick, peer) in guests {
            if let Some(path) = tunnel.path(&peer) {
                paths.insert(nick.clone(), path);
            }
            if let Some(rtt) = tunnel.rtt(&peer) {
                pings.insert(nick, u32::try_from(rtt.as_millis()).unwrap_or(u32::MAX));
            }
        }
        (paths, pings)
    }

    /// The ping and path of every guest whose both are known, for the service.
    fn guest_pings(&self) -> Vec<GuestPing> {
        let peers: Vec<(String, EndpointId)> = lock(&self.peers)
            .iter()
            .map(|(id, peer)| (id.clone(), *peer))
            .collect();
        let tunnel = lock(&self.tunnel);
        let Some(tunnel) = tunnel.as_ref() else {
            return Vec::new();
        };
        let mut pings: Vec<GuestPing> = peers
            .into_iter()
            .filter_map(|(id, peer)| {
                let ms = u32::try_from(tunnel.rtt(&peer)?.as_millis()).unwrap_or(u32::MAX);
                Some(GuestPing {
                    id,
                    ms: ms.min(LONGEST_PING_MS),
                    direct: tunnel.path(&peer)? == PathKind::Direct,
                })
            })
            .collect();
        pings.sort_by(|a, b| a.id.cmp(&b.id));
        pings.truncate(MOST_PINGS);
        pings
    }

    /// Tells the panel when a guest's path changed (one through the relay
    /// often goes direct a few seconds after it came in), or its ping by 10
    /// milliseconds or more.
    fn notice_paths(&self) {
        let (paths, pings) = self.paths();
        let pings: BTreeMap<String, u32> = pings.into_iter().map(|(n, ms)| (n, ms / 10)).collect();
        let now = (paths, pings);
        let changed = {
            let mut told = lock(&self.paths);
            let changed = *told != now;
            *told = now;
            changed
        };
        if changed {
            (self.on_change)();
        }
    }

    /// The guest the service names as a clearly better host, by nick.
    fn better_host(&self) -> Option<BetterHost> {
        let best = lock(&self.best_host).clone()?;
        if best.host_worst_ms - best.worst_ms < BETTER_HOST_BY_MS {
            return None;
        }
        let nick = lock(&self.admissions)
            .get(best.admission.as_deref()?)?
            .as_str()
            .to_owned();
        Some(BetterHost {
            nick,
            worst_ms: u32::try_from(best.worst_ms).ok()?,
            now_ms: u32::try_from(best.host_worst_ms).ok()?,
        })
    }

    /// Applies a renewal: the whitelist, then the revoked admissions, which
    /// are cut off the world server here and told to it; one still in the
    /// world a few seconds later ends hosting.
    fn apply(self: &Arc<Self>, renewal: &Renewal) {
        let members: BTreeSet<Nick> = renewal
            .members
            .iter()
            .filter_map(|n| Nick::parse(n).ok())
            .collect();
        let changed = {
            let mut current = lock(&self.members);
            let changed = *current != members;
            if changed {
                *current = members;
                let list: Vec<Nick> = current.iter().cloned().collect();
                let _ = self.server.set_members(&list);
            }
            changed
        };
        let revoked: Vec<(String, Nick)> = {
            // Under the admissions' lock: one admitted after this look finds
            // its ID among the revoked ones (`RoomAdmit::admit`).
            let admissions = lock(&self.admissions);
            let mut known = lock(&self.revoked);
            if known.len() + renewal.revoked.len() > MAX_REVOKED {
                known.clear();
            }
            known.extend(renewal.revoked.iter().cloned());
            renewal
                .revoked
                .iter()
                .filter_map(|id| Some((id.clone(), admissions.get(id)?.clone())))
                .collect()
        };
        for (id, nick) in &revoked {
            if let Some(tunnel) = lock(&self.tunnel).as_ref() {
                tunnel.cut(id);
            }
            // Its failure is caught below, where the server can tell.
            let _ = self.server.kick(nick);
        }
        if !revoked.is_empty() {
            let shared = Arc::clone(self);
            let nicks: Vec<Nick> = revoked.iter().map(|(_, n)| n.clone()).collect();
            tokio::spawn(async move {
                for look in 1..=LEAVE_LOOKS {
                    tokio::time::sleep(LEAVE_GRACE).await;
                    let staying: Vec<&Nick> = nicks
                        .iter()
                        .filter(|n| shared.server.has_player(n) == Some(true))
                        .collect();
                    if staying.is_empty() {
                        return;
                    }
                    if look == LEAVE_LOOKS {
                        shared.end(Ending::GuestStayed);
                        return;
                    }
                    for nick in staying {
                        let _ = shared.server.kick(nick);
                    }
                }
            });
        }
        let best_changed = {
            let mut best = lock(&self.best_host);
            let changed = *best != renewal.best_host;
            best.clone_from(&renewal.best_host);
            changed
        };
        if changed || !revoked.is_empty() || best_changed {
            (self.on_change)();
        }
    }
}

fn refusal_of(problem: Problem) -> Refusal {
    match problem {
        Problem::TicketInvalid => Refusal::TicketInvalid,
        Problem::NotMember | Problem::Banned | Problem::Forbidden | Problem::NickUnfit => {
            Refusal::NotMember
        }
        Problem::AlreadyConnected => Refusal::AlreadyConnected,
        Problem::RoomFull => Refusal::RoomFull,
        Problem::WrongSession | Problem::SessionEnded => Refusal::WrongSession,
        _ => Refusal::Unavailable,
    }
}

/// Revoked admission IDs a hosting keeps before it forgets the oldest.
const MAX_REVOKED: usize = 4096;

/// An admission the service gave that is not let in yet: released with the
/// service when dropped so.
struct Pending<'a> {
    shared: &'a Shared,
    id: Option<String>,
}

impl Drop for Pending<'_> {
    fn drop(&mut self) {
        let Some(id) = self.id.take() else {
            return;
        };
        let (client, session) = (
            Arc::clone(&self.shared.client),
            self.shared.session.id.clone(),
        );
        if let Ok(runtime) = tokio::runtime::Handle::try_current() {
            runtime.spawn(async move {
                let _ = client.release(&session, &id).await;
            });
        }
    }
}

/// The room's admission check for the tunnel host.
struct RoomAdmit(Arc<Shared>);

impl Admit for RoomAdmit {
    fn admit<'a>(
        &'a self,
        peer: EndpointId,
        request: &'a AdmissionRequest,
    ) -> BoxFuture<'a, Result<Admitted, Refusal>> {
        Box::pin(async move {
            let shared = &self.0;
            if shared.ended().is_some() {
                return Err(Refusal::ConnectionClosing);
            }
            if request.session_id != shared.session.id
                || request.expected_host_epoch != shared.session.epoch.to_string()
            {
                return Err(Refusal::WrongSession);
            }
            let admission = shared
                .client
                .admit(&shared.session.id, &request.ticket, &peer.to_string())
                .await
                .map_err(refusal_of)?;
            // Released unless let in, also when the tunnel gives up waiting
            // and drops this check.
            let mut pending = Pending {
                shared,
                id: Some(admission.id.clone()),
            };
            let Ok(nick) = Nick::parse(&admission.nick) else {
                return Err(Refusal::NotMember);
            };
            // A member who joined since the last renewal, or under a new nick.
            {
                let mut members = lock(&shared.members);
                if members.insert(nick.clone()) {
                    let list: Vec<Nick> = members.iter().cloned().collect();
                    let _ = shared.server.set_members(&list);
                }
            }
            let (server, account, moved) = (
                Arc::clone(&shared.server),
                admission.account.clone(),
                nick.clone(),
            );
            let ready = tokio::task::spawn_blocking(move || server.admitted(&account, &moved))
                .await
                .ok()
                .and_then(Result::ok);
            if ready.is_none() {
                return Err(Refusal::HostBusy);
            }
            {
                let mut admissions = lock(&shared.admissions);
                if lock(&shared.revoked).contains(&admission.id) {
                    return Err(Refusal::NotMember);
                }
                lock(&shared.peers).insert(admission.id.clone(), peer);
                admissions.insert(admission.id.clone(), nick.clone());
            }
            pending.id = None;
            (shared.on_change)();
            Ok(Admitted {
                connection_id: admission.id,
                nick,
            })
        })
    }

    fn mark(&self, nick: &Nick) -> Option<Vec<u8>> {
        self.0.server.mark(nick)
    }

    fn revoked(&self, connection_id: &str) -> bool {
        lock(&self.0.revoked).contains(connection_id)
    }

    fn released(&self, connection_id: &str) {
        let shared = &self.0;
        lock(&shared.peers).remove(connection_id);
        if lock(&shared.admissions).remove(connection_id).is_none() {
            return;
        }
        (shared.on_change)();
        let (client, session, id) = (
            Arc::clone(&shared.client),
            shared.session.id.clone(),
            connection_id.to_owned(),
        );
        tokio::spawn(async move {
            let _ = client.release(&session, &id).await;
        });
    }
}

/// Binds fresh gates for a new session of the room.
pub type Rebind = Arc<dyn Fn() -> BoxFuture<'static, LauncherResult<Vec<Gate>>> + Send + Sync>;

/// What every session of the room is opened with.
struct Opening {
    client: Arc<WorldsClient>,
    server: Arc<dyn WorldServer>,
    room: String,
    max_players: u32,
    /// The world's room pack, named by every session it opens.
    pack: Option<SessionPack>,
    /// Single-player room opened with uncatalogued mods guests bring themselves.
    custom_mods: bool,
    /// The Minecraft version a single-player world plays now, when the room says another.
    minecraft: Option<String>,
    on_change: Arc<dyn Fn() + Send + Sync>,
    rebind: Rebind,
}

/// When a lease was asked for: it lasts [`LEASE`] from the start of the
/// request that got it, so a late answer never adds time. Both clocks count:
/// the monotonic one may stand still while the computer sleeps, and a wall
/// clock turned back fails closed.
#[derive(Debug, Clone, Copy)]
struct Granted {
    at: Instant,
    wall: SystemTime,
}

impl Granted {
    fn now() -> Self {
        Self {
            at: Instant::now(),
            wall: SystemTime::now(),
        }
    }

    /// Time the lease has left; zero once it lapsed.
    fn left(&self) -> Duration {
        let wall = match self.wall.elapsed() {
            Ok(passed) => passed,
            Err(back) if back.duration() <= CLOCK_SLACK => Duration::ZERO,
            Err(_) => return Duration::ZERO,
        };
        LEASE.saturating_sub(self.at.elapsed().max(wall))
    }
}

/// The room across its sessions. A lease that lapsed while the server kept
/// running (the computer slept, the service could not be reached in time) is
/// never renewed: guests are cut off at once and a new session is opened on
/// a fresh endpoint, which the guests reconnect to.
struct Room {
    current: Mutex<Arc<Shared>>,
    reopening: Mutex<bool>,
    stopped: Mutex<bool>,
    /// Set when hosting ended between sessions.
    ended: Mutex<Option<Ending>>,
    stop: Notify,
}

impl Room {
    fn current(&self) -> Arc<Shared> {
        Arc::clone(&lock(&self.current))
    }

    fn finish(&self, ending: Ending, on_change: &(dyn Fn() + Send + Sync)) {
        lock(&self.ended).get_or_insert(ending);
        *lock(&self.reopening) = false;
        on_change();
    }
}

/// A hosted room; dropping it stops accepting guests (call [`RoomHost::stop`]
/// to end the session at the service too).
pub struct RoomHost {
    room: Arc<Room>,
    keeper: JoinHandle<()>,
}

impl Drop for RoomHost {
    fn drop(&mut self) {
        self.keeper.abort();
        lock(&self.room.current().tunnel).take();
    }
}

/// Starts hosting `room` on `gates` (endpoints bound with `accept`, the
/// first the one the service names) in front of `server`, which must be
/// ready; `rebind` binds the gates of a later session after a lapsed lease.
/// `pack` is the world's room pack, if it has mods.
#[allow(clippy::too_many_arguments)]
pub async fn start(
    client: Arc<WorldsClient>,
    server: Arc<dyn WorldServer>,
    gates: Vec<Gate>,
    rebind: Rebind,
    room: &str,
    max_players: u32,
    pack: Option<SessionPack>,
    on_change: Arc<dyn Fn() + Send + Sync>,
) -> LauncherResult<RoomHost> {
    start_with_mods(
        client,
        server,
        gates,
        rebind,
        room,
        max_players,
        pack,
        false,
        None,
        on_change,
    )
    .await
}

/// Like [`start`], with `custom_mods` for a single-player room whose guests
/// launch their own modded installation instead of downloading a room pack, and
/// `minecraft` when its world plays another version than the room says.
#[allow(clippy::too_many_arguments)]
pub async fn start_with_mods(
    client: Arc<WorldsClient>,
    server: Arc<dyn WorldServer>,
    gates: Vec<Gate>,
    rebind: Rebind,
    room: &str,
    max_players: u32,
    pack: Option<SessionPack>,
    custom_mods: bool,
    minecraft: Option<String>,
    on_change: Arc<dyn Fn() + Send + Sync>,
) -> LauncherResult<RoomHost> {
    if !server.running() {
        return Err(LauncherError::new(
            ErrorCode::GameExitedWithError,
            "The world server isn’t running.",
        ));
    }
    let opening = Opening {
        client,
        server,
        room: room.to_owned(),
        max_players: max_players.clamp(1, 20),
        pack,
        custom_mods,
        minecraft,
        on_change,
        rebind,
    };
    let (shared, granted) = open(&opening, gates).await?;
    let room = Arc::new(Room {
        current: Mutex::new(shared),
        reopening: Mutex::new(false),
        stopped: Mutex::new(false),
        ended: Mutex::new(None),
        stop: Notify::new(),
    });
    let keeper = tokio::spawn(run(Arc::clone(&room), opening, granted));
    Ok(RoomHost { room, keeper })
}

async fn close_all(endpoints: &[Endpoint]) {
    for endpoint in endpoints {
        endpoint.close().await;
    }
}

/// Opens a session on `gates`: the whitelist before the first guest (the
/// first renewal names the members), then the tunnel.
async fn open(opening: &Opening, gates: Vec<Gate>) -> Result<(Arc<Shared>, Granted), Problem> {
    let endpoints: Vec<Endpoint> = gates.iter().map(|g| g.endpoint.clone()).collect();
    let Some(primary) = endpoints.first() else {
        return Err(Problem::Network);
    };
    let named: Vec<service::Gate> = gates
        .iter()
        .filter_map(|gate| {
            Some(service::Gate {
                relay: gate.relay.clone()?,
                endpoint: gate.endpoint.id().to_string(),
                rtt_ms: gate.rtt_ms,
            })
        })
        .collect();
    let session = match opening
        .client
        .start_session(
            &opening.room,
            &primary.id().to_string(),
            opening.max_players,
            opening.pack.as_ref(),
            &named,
            opening.custom_mods,
            opening.minecraft.as_deref(),
        )
        .await
    {
        Ok(session) => session,
        Err(problem) => {
            close_all(&endpoints).await;
            return Err(problem);
        }
    };
    let shared = Arc::new(Shared {
        client: Arc::clone(&opening.client),
        server: Arc::clone(&opening.server),
        room: opening.room.clone(),
        session,
        admissions: Mutex::new(HashMap::new()),
        peers: Mutex::new(HashMap::new()),
        paths: Mutex::new(Default::default()),
        best_host: Mutex::new(None),
        members: Mutex::new(BTreeSet::new()),
        revoked: Mutex::new(HashSet::new()),
        ended: Mutex::new(None),
        stop: Notify::new(),
        on_change: Arc::clone(&opening.on_change),
        endpoints: endpoints.clone(),
        tunnel: Mutex::new(None),
    });
    let granted = Granted::now();
    match shared
        .client
        .renew(&shared.session.id, shared.server.players(), None, &[])
        .await
    {
        Ok(renewal) if granted.left() > Duration::ZERO => shared.apply(&renewal),
        failed => {
            let _ = shared.client.stop_session(&shared.session.id).await;
            close_all(&endpoints).await;
            return Err(failed.err().unwrap_or(Problem::Network));
        }
    }
    let admit = Arc::new(RoomAdmit(Arc::clone(&shared)));
    let tunnel = match opening.server.port_cell() {
        Some(port) => {
            crate::tunnel::host::serve_moving(endpoints, admit, port, opening.server.protocol())
        }
        None => crate::tunnel::host::serve(
            endpoints,
            admit,
            opening.server.port(),
            opening.server.protocol(),
        ),
    };
    *lock(&shared.tunnel) = Some(tunnel);
    Ok((shared, granted))
}

/// Sends the advancements made since the last renewal to the room's feed,
/// in the background: the feed may miss one, the lease must not wait.
fn tell_advancements(shared: &Arc<Shared>) {
    let (server, client) = (Arc::clone(&shared.server), Arc::clone(&shared.client));
    let session = shared.session.id.clone();
    tokio::spawn(async move {
        let Ok(made) = tokio::task::spawn_blocking(move || server.advancements()).await else {
            return;
        };
        for each in made {
            let _ = client.advancement(&session, &each).await;
        }
    });
}

/// Sends the room's FTB Quests when a minute passed, in the
/// background like the advancements.
fn tell_quests(shared: &Arc<Shared>) {
    let Some(sender) = shared.server.quests() else {
        return;
    };
    let client = Arc::clone(&shared.client);
    let session = shared.session.id.clone();
    let members: Vec<Nick> = lock(&shared.members).iter().cloned().collect();
    tokio::spawn(async move { sender.send(&client, &session, members).await });
}

/// Keeps the room's sessions: renews each lease, and opens a new session
/// after a lapsed one while the server runs.
async fn run(room: Arc<Room>, opening: Opening, mut granted: Granted) {
    loop {
        if !keep(&room, room.current(), granted).await {
            return;
        }
        let mut wait = REOPEN_FIRST;
        loop {
            if *lock(&room.stopped) {
                return room.finish(Ending::Stopped, opening.on_change.as_ref());
            }
            if !opening.server.running() {
                return room.finish(Ending::ServerExited, opening.on_change.as_ref());
            }
            let opened = match (opening.rebind)().await {
                Ok(gates) => open(&opening, gates).await,
                Err(_) => Err(Problem::Network),
            };
            match opened {
                Ok((fresh, at)) => {
                    *lock(&room.current) = Arc::clone(&fresh);
                    if *lock(&room.stopped) && fresh.end(Ending::Stopped) {
                        let _ = fresh.client.stop_session(&fresh.session.id).await;
                    }
                    *lock(&room.reopening) = false;
                    (opening.on_change)();
                    granted = at;
                    break;
                }
                Err(Problem::Network | Problem::Server | Problem::TooMany) => {
                    tokio::select! {
                        () = tokio::time::sleep(wait) => {}
                        () = room.stop.notified() => {}
                    }
                    wait = (wait * 2).min(REOPEN_MOST);
                }
                Err(Problem::NotFound | Problem::Forbidden) => {
                    return room.finish(Ending::RoomGone, opening.on_change.as_ref());
                }
                Err(_) => return room.finish(Ending::SessionLost, opening.on_change.as_ref()),
            }
        }
    }
}

/// Renews the session's lease until the session ends. True when it ended
/// because the lease lapsed while the server still runs; the room is then
/// marked reopening before guests are cut off.
async fn keep(room: &Room, shared: Arc<Shared>, mut granted: Granted) -> bool {
    // The service heard the server restarts: it hears when it is back.
    let mut said_restarting = false;
    let mut told_pings: Option<Instant> = None;
    let mut told_guests: HashSet<String> = HashSet::new();
    let lapsed = |shared: &Shared| {
        if !shared.server.running() {
            shared.end(Ending::ServerExited);
            return false;
        }
        *lock(&room.reopening) = true;
        if !shared.end(Ending::SessionLost) {
            *lock(&room.reopening) = false;
            return false;
        }
        // The service ends it by itself; telling it frees the room sooner.
        let (client, session) = (Arc::clone(&shared.client), shared.session.id.clone());
        tokio::spawn(async move { client.stop_session(&session).await });
        true
    };
    loop {
        tokio::select! {
            () = tokio::time::sleep(RENEW_EVERY.min(granted.left())) => {}
            () = shared.stop.notified() => {}
        }
        if let Some(ending) = shared.ended() {
            // Ended here rather than by the player: the service hears it now.
            if ending == Ending::GuestStayed {
                let _ = shared.client.stop_session(&shared.session.id).await;
            }
            return false;
        }
        if !shared.server.running() {
            shared.end(Ending::ServerExited);
            let _ = shared.client.stop_session(&shared.session.id).await;
            return false;
        }
        if granted.left().is_zero() {
            return lapsed(&shared);
        }
        shared.notice_paths();
        let asked = Granted::now();
        let restarting = shared.server.restarting();
        let say = (restarting || said_restarting).then_some(restarting);
        let mut pings = shared.guest_pings();
        let someone_new = pings.iter().any(|p| !told_guests.contains(&p.id));
        if !someone_new && told_pings.is_some_and(|at| at.elapsed() < TELL_PINGS_EVERY) {
            pings.clear();
        }
        let renewed = tokio::time::timeout(
            granted.left(),
            shared
                .client
                .renew(&shared.session.id, shared.server.players(), say, &pings),
        )
        .await;
        match renewed {
            Ok(Ok(renewal)) => {
                said_restarting = restarting;
                granted = asked;
                if !pings.is_empty() {
                    told_guests = pings.into_iter().map(|p| p.id).collect();
                    told_pings = Some(Instant::now());
                }
                shared.apply(&renewal);
                shared.operators();
                tell_advancements(&shared);
                tell_quests(&shared);
            }
            Ok(Err(Problem::SessionEnded | Problem::WrongSession | Problem::Device)) => {
                // Ended at the service while this lease still ran: another
                // start of the room, or a restored database.
                shared.end(Ending::SessionLost);
                return false;
            }
            Ok(Err(Problem::NotFound | Problem::Forbidden | Problem::NotHosting)) => {
                shared.end(Ending::RoomGone);
                return false;
            }
            // Network trouble: the next renewal may still be in time.
            Ok(Err(_)) => {}
            // No answer before the lease ran out.
            Err(_) => return lapsed(&shared),
        }
    }
}

impl RoomHost {
    pub fn status(&self) -> HostingStatus {
        let shared = self.room.current();
        // Each lock taken on its own: a guard in the literal would last
        // through the whole of it.
        let players = lock(&shared.admissions)
            .values()
            .map(|n| n.as_str().to_owned())
            .collect();
        let (paths, pings) = shared.paths();
        HostingStatus {
            room: shared.room.clone(),
            session: shared.session.id.clone(),
            players,
            paths,
            pings,
            better_host: shared.better_host(),
            ended: self.ended(),
            reopening: *lock(&self.room.reopening),
        }
    }

    /// Why hosting ended; none while a new session is being opened.
    pub fn ended(&self) -> Option<Ending> {
        if let Some(ending) = *lock(&self.room.ended) {
            return Some(ending);
        }
        if *lock(&self.room.reopening) {
            return None;
        }
        self.room.current().ended()
    }

    /// The current session's endpoint the service names.
    pub fn endpoint(&self) -> Endpoint {
        self.room.current().endpoints[0].clone()
    }

    /// Ends the session: no new guests, everyone in the tunnel is cut off and
    /// the service is told. The world server is the caller's to stop.
    pub async fn stop(&self) {
        *lock(&self.room.stopped) = true;
        self.room.stop.notify_waiters();
        let shared = self.room.current();
        if shared.end(Ending::Stopped) {
            let _ = shared.client.stop_session(&shared.session.id).await;
        }
        if *lock(&self.room.reopening) {
            lock(&self.room.ended).get_or_insert(Ending::Stopped);
            *lock(&self.room.reopening) = false;
        }
    }
}

#[cfg(test)]
mod tests;
