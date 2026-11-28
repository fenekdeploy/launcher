//! Joining a room as a guest (plan W7). The guest gets a fresh tunnel key,
//! asks the relay to carry it (renewed every 10 seconds while it plays),
//! learns the host's tunnel key from a first ticket and connects, directly
//! when the networks allow and otherwise through the relay the service chose
//! for the shortest way to the host ([`super::relays`]). Then a
//! listener on 127.0.0.1 waits for the game, which is started straight into
//! it; every login of the game gets a ticket of its own at that moment (the
//! first one is used if it is still fresh).

use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use iroh::endpoint::Connection;
#[cfg(test)]
use iroh::endpoint::VarInt;
use iroh::{Endpoint, EndpointAddr, EndpointId, RelayUrl};
use tokio::task::JoinHandle;

use super::identity::Nick;
use super::relays::{self, Relay, Times};
use super::service::{Problem, Room, TicketGrant, WorldsClient};
use crate::error::{ErrorCode, LauncherError, LauncherResult};
use crate::install::service::BoxFuture;
use crate::sync::lock;
use crate::tunnel::frame::{ALPN, Refusal};
use crate::tunnel::guest::{
    self, Grant, GuestListener, RoomStatus, SharedConnection, StatusSnapshot, Target, Tickets,
};

/// Relay enrollment and the room's status are renewed this often.
pub const RENEW_EVERY: Duration = Duration::from_secs(10);
/// A ticket lasts 60 seconds; an older first ticket is not handed out.
const TICKET_FRESH: Duration = Duration::from_secs(40);
/// The relay reads its allow list every 10 seconds, so a new key may wait
/// that long before it is carried.
const CONNECT_FOR: Duration = Duration::from_secs(30);

/// How the guest reaches the host.
#[derive(Debug, Clone)]
pub enum Route {
    /// Through one of the relays, and directly once a path is found. The
    /// times to them (by relay) let the service choose the host's gate.
    Relays { relays: Vec<Relay>, times: Times },
    /// A known address (tests on loopback).
    Known(EndpointAddr),
}

impl Route {
    fn relayed(&self) -> bool {
        matches!(self, Route::Relays { .. })
    }

    /// The times that go with each ticket request.
    fn times(&self) -> Times {
        match self {
            Route::Relays { times, .. } => times.clone(),
            Route::Known(_) => Times::new(),
        }
    }

    /// The relay of the host's gate a ticket names: the one the service chose
    /// when it is one of ours, else the default relay. It need not be on this
    /// computer's list: the host may have been given another relay of the
    /// same city.
    fn relay(&self, ticket: &TicketGrant) -> Option<Relay> {
        match self {
            Route::Relays { relays: list, .. } => ticket
                .host_relay
                .as_ref()
                .and_then(|name| {
                    list.iter()
                        .find(|r| r.name == *name)
                        .cloned()
                        .or_else(|| relays::ours(name))
                })
                .or_else(|| list.first().cloned()),
            Route::Known(_) => None,
        }
    }

    /// The address of the host's gate a ticket names, through [`Self::relay`].
    fn address(&self, ticket: &TicketGrant) -> Result<EndpointAddr, Problem> {
        let host: EndpointId = ticket.host_endpoint.parse().map_err(|_| Problem::Server)?;
        match self {
            Route::Relays { .. } => {
                let relay = self.relay(ticket).ok_or(Problem::Server)?;
                Ok(EndpointAddr::new(host).with_relay_url(relay.url))
            }
            Route::Known(address) => Ok(address.clone()),
        }
    }
}

/// The relay of worlds with friends, or the one a test build was made for
/// (`LAUNCHER_RELAY_URL` at build time; release builds never set it).
pub fn relay_url() -> LauncherResult<RelayUrl> {
    option_env!("LAUNCHER_RELAY_URL")
        .filter(|u| !u.trim().is_empty())
        .unwrap_or("https://relay.lapi.sh")
        .parse()
        .map_err(|_| LauncherError::internal("The relay address isn’t valid."))
}

/// Which way the tunnel's game data goes now.
#[derive(Debug, Clone, Copy, PartialEq, Eq, serde::Serialize)]
#[serde(rename_all = "snake_case")]
pub enum PathKind {
    /// Straight between the two computers.
    Direct,
    /// Through one of our relays.
    Relay,
}

/// The round trip on the path the connection sends on.
pub fn rtt_of(connection: &Connection) -> Option<Duration> {
    connection
        .paths()
        .iter()
        .find(|p| p.is_selected())
        .map(|p| p.rtt())
}

/// The path the connection sends on, once one is chosen.
pub fn path_of(connection: &Connection) -> Option<PathKind> {
    connection
        .paths()
        .iter()
        .find(|p| p.is_selected())
        .map(|p| {
            if p.is_ip() {
                PathKind::Direct
            } else {
                PathKind::Relay
            }
        })
}

/// How often the chosen path and the connection are looked at.
const PATH_EVERY: Duration = Duration::from_secs(2);
/// Looks kept for the connection check: 5 minutes of them.
const SAMPLES: usize = 150;
/// Lost packets are counted over the last minute of looks.
const LOSS_OVER: usize = 30;

/// One look at the connection: its round trip on the chosen path and its
/// packet counts so far.
#[derive(Debug, Clone, Copy)]
struct Sample {
    ms: Option<u32>,
    sent: u64,
    lost: u64,
}

/// What the connection check shows of a guest's tunnel.
#[derive(Debug, Clone, PartialEq, Eq, serde::Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Link {
    pub path: Option<PathKind>,
    /// The relay of the host's gate, by its listed address; none on loopback.
    pub relay: Option<String>,
    /// The round trip now, in milliseconds.
    pub ms: Option<u32>,
    /// Round trips every two seconds, oldest first, up to five minutes; a
    /// look without one is left out.
    pub history: Vec<u32>,
    /// Packets lost over the last minute, in tenths of a percent.
    pub lost_tenths: Option<u32>,
}

/// What this computer's network allows, from iroh's report; no addresses.
#[derive(Debug, Clone, Copy, PartialEq, Eq, serde::Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Network {
    /// UDP gets out and back (to a relay's address check).
    pub udp: bool,
    pub ipv6: bool,
    /// The router gives another outside port for each address it sends to,
    /// so a direct path is rarely found; none when not known.
    pub ports_vary: Option<bool>,
    /// A sign-in page of a hotel or a café stands in the way.
    pub captive: Option<bool>,
}

fn sample_of(connection: &Connection) -> Sample {
    let stats = connection.stats();
    Sample {
        ms: rtt_of(connection)
            .and_then(|rtt| u32::try_from(rtt.as_millis()).ok())
            .filter(|ms| *ms <= super::relays::MAX_MS),
        sent: stats.sent_packets,
        lost: stats.lost_packets,
    }
}

/// Lost packets in tenths of a percent between the oldest and the newest of
/// the last [`LOSS_OVER`] looks; none before anything was sent.
fn lost_tenths(samples: &std::collections::VecDeque<Sample>) -> Option<u32> {
    let newest = samples.back()?;
    let oldest = samples.get(samples.len().saturating_sub(LOSS_OVER + 1))?;
    let sent = newest.sent.checked_sub(oldest.sent)?;
    let lost = newest.lost.checked_sub(oldest.lost)?;
    if sent == 0 {
        return None;
    }
    u32::try_from((lost.min(sent) * 1000) / sent).ok()
}
/// A lost connection is tried again after this, doubling up to the most.
const RECONNECT_FIRST: Duration = Duration::from_secs(2);
const RECONNECT_MOST: Duration = Duration::from_secs(30);
/// A host whose lease lapsed (it slept, or lost the service for a moment)
/// opens a new session within this; until then a room that is not hosted is
/// tried again.
const HOST_GRACE: Duration = Duration::from_secs(if cfg!(test) { 1 } else { 120 });

struct Shared {
    client: Arc<WorldsClient>,
    room: String,
    endpoint_key: String,
    /// This computer's times to the relays, sent with each ticket request.
    times: Times,
    first: Mutex<Option<(TicketGrant, Instant)>>,
    status: Mutex<Option<StatusSnapshot>>,
    rejoin_state: Mutex<super::rejoin::State>,
    refused: Mutex<Option<Option<Refusal>>>,
    path: Mutex<Option<PathKind>>,
    /// The relay of the host's gate, by its listed address.
    relay: Mutex<Option<String>>,
    /// The last looks at the connection, oldest first.
    samples: Mutex<std::collections::VecDeque<Sample>>,
    /// The tunnel was lost and is being opened again.
    reconnecting: Mutex<bool>,
    /// The room no longer lets this computer in: it stopped trying.
    gave_up: Mutex<bool>,
    /// The data went straight between the computers at some point; counted
    /// once a visit (stage 3).
    went_direct: std::sync::atomic::AtomicBool,
    on_change: Arc<dyn Fn() + Send + Sync>,
}

impl Shared {
    /// The first straight path of a visit is counted.
    fn saw(&self, path: Option<PathKind>) {
        if path == Some(PathKind::Direct)
            && !self
                .went_direct
                .swap(true, std::sync::atomic::Ordering::Relaxed)
        {
            count_world("direct");
        }
    }
}

/// A word of a visit for the anonymous statistics (stage 3).
fn count_world(word: &str) {
    crate::stats::count(&crate::stats::Note::Event {
        area: crate::stats::Area::World,
        word,
    });
}

fn grant(ticket: TicketGrant) -> Grant {
    Grant {
        ticket: ticket.ticket,
        session_id: ticket.session,
        host_epoch: ticket.host_epoch,
    }
}

struct RoomTickets(Arc<Shared>);

impl Tickets for RoomTickets {
    fn ticket(&self) -> BoxFuture<'_, Result<Grant, LauncherError>> {
        Box::pin(async move {
            let first = lock(&self.0.first)
                .take()
                .filter(|(_, at)| at.elapsed() < TICKET_FRESH);
            if let Some((ticket, _)) = first {
                return Ok(grant(ticket));
            }
            let ticket = self
                .0
                .client
                .ticket(&self.0.room, &self.0.endpoint_key, &self.0.times)
                .await?;
            Ok(grant(ticket))
        })
    }
}

struct Status(Arc<Shared>);

impl RoomStatus for Status {
    fn snapshot(&self) -> Option<StatusSnapshot> {
        lock(&self.0.status).clone()
    }

    fn refused(&self, refusal: Option<Refusal>) {
        if let Some(refusal) = refusal {
            let word = crate::stats::usage::refusal_word(refusal);
            crate::stats::count(&crate::stats::Note::Event {
                area: crate::stats::Area::Refusal,
                word: &word,
            });
        }
        *lock(&self.0.refused) = Some(refusal);
        (self.0.on_change)();
    }
}

fn snapshot(room: &Room) -> StatusSnapshot {
    StatusSnapshot {
        observed_at: Instant::now(),
        name: room.name.clone(),
        online: u32::try_from(room.online.max(0)).unwrap_or(0),
        max: u32::try_from(room.max_players.max(0)).unwrap_or(0),
    }
}

/// A joined room: the game connects to [`RoomGuest::port`].
pub struct RoomGuest {
    shared: Arc<Shared>,
    listener: GuestListener,
    connection: SharedConnection,
    endpoint: Endpoint,
    keeper: JoinHandle<()>,
    watcher: JoinHandle<()>,
}

impl Drop for RoomGuest {
    fn drop(&mut self) {
        self.keeper.abort();
        self.watcher.abort();
    }
}

async fn connect(
    endpoint: &Endpoint,
    host: EndpointId,
    address: EndpointAddr,
) -> LauncherResult<Connection> {
    if address.id != host {
        return Err(LauncherError::invalid_input(
            "The host’s address doesn’t match.",
        ));
    }
    let until = Instant::now() + CONNECT_FOR;
    loop {
        match endpoint.connect(address.clone(), ALPN).await {
            Ok(connection) => return Ok(connection),
            Err(_) if Instant::now() < until => {
                tokio::time::sleep(Duration::from_secs(2)).await;
            }
            Err(_) => {
                return Err(LauncherError::new(
                    ErrorCode::NetworkError,
                    "Can’t reach the host’s computer.",
                ));
            }
        }
    }
}

/// Who joins which room, and how.
pub struct Visit<'a> {
    pub room: &'a Room,
    pub nick: Nick,
    pub route: Route,
    /// The room's Minecraft version, shown in the server list.
    pub version_name: String,
}

/// Joins a room on `endpoint` (bound without `accept`).
pub async fn join(
    client: Arc<WorldsClient>,
    endpoint: Endpoint,
    visit: Visit<'_>,
    on_change: Arc<dyn Fn() + Send + Sync>,
) -> LauncherResult<RoomGuest> {
    let Visit {
        room,
        nick,
        route,
        version_name,
    } = visit;
    let endpoint_key = endpoint.id().to_string();
    if route.relayed() {
        client.enroll(&room.id, &endpoint_key).await?;
    }
    let first = client
        .ticket(&room.id, &endpoint_key, &route.times())
        .await?;
    let host: EndpointId = first
        .host_endpoint
        .parse()
        .map_err(|_| LauncherError::from(Problem::Server))?;
    let connection = connect(&endpoint, host, route.address(&first)?).await?;
    let relay = route.relay(&first).map(|r| r.name);
    let shared = Arc::new(Shared {
        client,
        room: room.id.clone(),
        endpoint_key,
        times: route.times(),
        first: Mutex::new(Some((first, Instant::now()))),
        status: Mutex::new(Some(snapshot(room))),
        rejoin_state: Mutex::new(room_rejoin_state(room)),
        refused: Mutex::new(None),
        path: Mutex::new(path_of(&connection)),
        relay: Mutex::new(relay),
        samples: Mutex::new(std::collections::VecDeque::with_capacity(SAMPLES)),
        reconnecting: Mutex::new(false),
        gave_up: Mutex::new(false),
        went_direct: std::sync::atomic::AtomicBool::new(false),
        on_change,
    });
    shared.saw(path_of(&connection));
    let connection: SharedConnection = Arc::new(Mutex::new(connection));
    let listener = guest::listen(Target {
        connection: Arc::clone(&connection),
        nick,
        version_name,
        tickets: Arc::new(RoomTickets(Arc::clone(&shared))),
        status: Arc::new(Status(Arc::clone(&shared))),
    })
    .await
    .map_err(|e| LauncherError::from_io(&e, "Opening the world for the game"))?;
    let relayed = route.relayed();
    let keeper = tokio::spawn(keep(Arc::clone(&shared), relayed));
    let watcher = tokio::spawn(watch(
        Arc::clone(&shared),
        Arc::clone(&connection),
        endpoint.clone(),
        route,
    ));
    Ok(RoomGuest {
        shared,
        listener,
        connection,
        endpoint,
        keeper,
        watcher,
    })
}

/// Tells when the connection moves between the relay and a direct path,
/// and opens a lost connection again while the room still lets this
/// computer in (the host's network dropped, the relay restarted).
async fn watch(
    shared: Arc<Shared>,
    connection: SharedConnection,
    endpoint: Endpoint,
    route: Route,
) {
    let mut wait = RECONNECT_FIRST;
    let mut lost: Option<Instant> = None;
    loop {
        tokio::time::sleep(PATH_EVERY).await;
        let current = lock(&connection).clone();
        if current.close_reason().is_none() {
            wait = RECONNECT_FIRST;
            lost = None;
            let now = path_of(&current);
            shared.saw(now);
            {
                let mut samples = lock(&shared.samples);
                if samples.len() == SAMPLES {
                    samples.pop_front();
                }
                samples.push_back(sample_of(&current));
            }
            let changed = std::mem::replace(&mut *lock(&shared.path), now) != now;
            if changed {
                (shared.on_change)();
            }
            continue;
        }
        if !std::mem::replace(&mut *lock(&shared.reconnecting), true) {
            *lock(&shared.path) = None;
            (shared.on_change)();
        }
        let since = *lost.get_or_insert_with(Instant::now);
        match reconnect(&shared, &endpoint, &route).await {
            Ok((fresh, relay)) => {
                *lock(&shared.path) = path_of(&fresh);
                *lock(&shared.relay) = relay;
                // A new connection counts its packets from nothing.
                lock(&shared.samples).clear();
                *lock(&connection) = fresh;
                *lock(&shared.reconnecting) = false;
                (shared.on_change)();
            }
            Err(Some(Problem::NotHosting)) if since.elapsed() < HOST_GRACE => {
                tokio::time::sleep(wait).await;
                wait = (wait * 2).min(RECONNECT_MOST);
            }
            Err(Some(_)) => {
                *lock(&shared.reconnecting) = false;
                *lock(&shared.gave_up) = true;
                count_world("gave_up");
                (shared.on_change)();
                return;
            }
            Err(None) => {
                tokio::time::sleep(wait).await;
                wait = (wait * 2).min(RECONNECT_MOST);
            }
        }
    }
}

/// A new connection to the room's current host. `Err(Some)` when the room
/// refuses this computer (closed, not a member): trying again will not help.
async fn reconnect(
    shared: &Shared,
    endpoint: &Endpoint,
    route: &Route,
) -> Result<(Connection, Option<String>), Option<Problem>> {
    if route.relayed() {
        enroll_or_stop(shared).await?;
    }
    let ticket = match shared
        .client
        .ticket(&shared.room, &shared.endpoint_key, &route.times())
        .await
    {
        Ok(ticket) => ticket,
        Err(problem) => return Err(final_problem(problem)),
    };
    let host: EndpointId = ticket.host_endpoint.parse().map_err(|_| None)?;
    // Known addresses (tests) name the host they were made for.
    if matches!(route, Route::Known(address) if address.id != host) {
        return Err(None);
    }
    let address = route.address(&ticket).map_err(|_| None)?;
    let relay = route.relay(&ticket).map(|r| r.name);
    let fresh = connect(endpoint, host, address).await.map_err(|_| None)?;
    *lock(&shared.first) = Some((ticket, Instant::now()));
    Ok((fresh, relay))
}

async fn enroll_or_stop(shared: &Shared) -> Result<(), Option<Problem>> {
    match shared
        .client
        .enroll(&shared.room, &shared.endpoint_key)
        .await
    {
        Ok(_) => Ok(()),
        Err(problem) => Err(final_problem(problem)),
    }
}

/// Problems that end the trying; network trouble and busy servers do not.
fn final_problem(problem: Problem) -> Option<Problem> {
    match problem {
        Problem::Network | Problem::Server | Problem::TooMany => None,
        other => Some(other),
    }
}

fn room_rejoin_state(room: &Room) -> super::rejoin::State {
    if room.restarting {
        super::rejoin::State::Restarting
    } else if room.hosting {
        super::rejoin::State::Open
    } else {
        super::rejoin::State::Closed
    }
}

async fn keep(shared: Arc<Shared>, relayed: bool) {
    loop {
        tokio::time::sleep(RENEW_EVERY).await;
        if relayed {
            let _ = shared
                .client
                .enroll(&shared.room, &shared.endpoint_key)
                .await;
        }
        match shared.client.room(&shared.room).await {
            Ok(room) => {
                *lock(&shared.rejoin_state) = room_rejoin_state(&room);
                *lock(&shared.status) = Some(snapshot(&room));
            }
            Err(_) => {
                *lock(&shared.rejoin_state) = super::rejoin::State::Unknown;
            }
        }
    }
}

impl RoomGuest {
    /// The local port the game connects to.
    pub fn port(&self) -> u16 {
        self.listener.port()
    }

    pub fn room(&self) -> &str {
        &self.shared.room
    }

    /// Latest room state for the auto-rejoin watcher, kept fresh by `keep`.
    pub fn rejoin_state(&self) -> super::rejoin::State {
        *lock(&self.shared.rejoin_state)
    }

    /// Why the host last refused a login, if it did.
    pub fn refused(&self) -> Option<Option<Refusal>> {
        *lock(&self.shared.refused)
    }

    /// Which way the game data goes now.
    pub fn path(&self) -> Option<PathKind> {
        *lock(&self.shared.path)
    }

    /// The relay of the host's gate, by its listed address.
    pub fn relay(&self) -> Option<String> {
        lock(&self.shared.relay).clone()
    }

    /// The tunnel as the connection check shows it.
    pub fn link(&self) -> Link {
        let samples = lock(&self.shared.samples);
        Link {
            path: self.path(),
            relay: self.relay(),
            ms: samples.back().and_then(|s| s.ms),
            history: samples.iter().filter_map(|s| s.ms).collect(),
            lost_tenths: lost_tenths(&samples),
        }
    }

    /// What iroh found out about this computer's network; none until its
    /// first report.
    pub fn network(&self) -> Option<Network> {
        use iroh::Watcher as _;
        let report = self.endpoint.net_report().get()?;
        Some(Network {
            udp: report.has_udp(),
            ipv6: report.udp_v6,
            ports_vary: report.mapping_varies_by_dest(),
            captive: report.captive_portal,
        })
    }

    /// Whether the tunnel to the host still stands.
    pub fn connected(&self) -> bool {
        lock(&self.connection).close_reason().is_none()
    }

    /// Closes the tunnel as a lost network would.
    #[cfg(test)]
    pub fn cut(&self) {
        lock(&self.connection).close(VarInt::from_u32(9), b"cut");
    }

    /// The tunnel was lost and is being opened again.
    pub fn reconnecting(&self) -> bool {
        *lock(&self.shared.reconnecting)
    }

    /// The room no longer lets this computer in; leave and join again.
    pub fn gave_up(&self) -> bool {
        *lock(&self.shared.gave_up)
    }

    pub async fn leave(self) {
        self.keeper.abort();
        self.watcher.abort();
        self.endpoint.close().await;
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn grant(host: &str, relay: Option<&str>) -> TicketGrant {
        TicketGrant {
            ticket: "t".into(),
            session: "s".into(),
            host_epoch: "1".into(),
            host_endpoint: host.into(),
            host_relay: relay.map(str::to_owned),
            expires: 60,
            pack: None,
        }
    }

    #[test]
    fn losses_are_counted_over_the_last_minute() {
        let look = |sent, lost| Sample {
            ms: Some(40),
            sent,
            lost,
        };
        let mut samples = std::collections::VecDeque::new();
        assert_eq!(lost_tenths(&samples), None, "nothing looked at yet");
        samples.push_back(look(0, 0));
        assert_eq!(lost_tenths(&samples), None, "nothing sent yet");
        // A bad start long ago is not counted once a minute of looks went by.
        samples.push_back(look(100, 50));
        for n in 1..=LOSS_OVER as u64 {
            samples.push_back(look(100 + n * 100, 50 + n / 10));
        }
        assert_eq!(
            lost_tenths(&samples),
            Some(1),
            "3 lost of 3000 sent: 0.1 %, one tenth"
        );
        // Counters that went back (a new connection) give nothing, not junk.
        samples.push_back(look(5, 0));
        assert_eq!(lost_tenths(&samples), None);
        // More lost than sent cannot pass 100 %.
        let mut odd = std::collections::VecDeque::from([look(0, 0), look(10, 50)]);
        assert_eq!(lost_tenths(&odd), Some(1000));
        odd.clear();
        assert_eq!(lost_tenths(&odd), None);
    }

    #[test]
    fn the_guest_dials_the_gate_through_the_relay_the_service_chose() {
        let relays = super::super::relays::parse(&[
            "https://relay.lapi.sh".to_owned(),
            "https://relay-asia.lapi.sh".to_owned(),
        ]);
        let route = Route::Relays {
            relays: relays.clone(),
            times: Times::new(),
        };
        let host = iroh::SecretKey::generate().public().to_string();
        let through = |relay: Option<&str>| {
            let address = route.address(&grant(&host, relay)).unwrap();
            assert_eq!(address.id.to_string(), host);
            address.relay_urls().cloned().collect::<Vec<_>>()
        };
        assert_eq!(
            through(Some("https://relay-asia.lapi.sh")),
            [relays[1].url.clone()]
        );
        // Another relay of ours that this list does not name: the host was
        // given another relay of the same city.
        let other = "https://fra2.relay.lapi.sh";
        assert_eq!(through(Some(other)), [other.parse::<RelayUrl>().unwrap()]);
        // An older host's session names no relay; one not ours is not
        // dialed either: the default relay.
        assert_eq!(through(None), [relays[0].url.clone()]);
        assert_eq!(
            through(Some("https://relay.example")),
            [relays[0].url.clone()]
        );
        assert_eq!(
            route.address(&grant("junk", None)).unwrap_err(),
            Problem::Server
        );
    }
}
