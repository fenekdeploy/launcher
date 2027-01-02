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

use iroh::endpoint::{Connection, VarInt};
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
    /// Bytes that came over the connection so far.
    came: u64,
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
        came: stats.udp_rx.bytes,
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
pub(crate) const HOST_GRACE: Duration = Duration::from_secs(if cfg!(test) { 1 } else { 120 });

/// Minimum 2-second samples (~30 s) before emitting visit comfort statistics.
const MIN_VISIT_SAMPLES: usize = 15;
/// Maximum RTT samples kept per path (~20 min at 2 s intervals).
const MAX_VISIT_SAMPLES: usize = 600;

/// The first looks of a visit (a minute): the game joins and loads its first chunks.
const JOINING_LOOKS: usize = 30;
/// Bytes between two looks (about 0.5 Mbit/s) from which the line was busy.
const BUSY_BYTES: u64 = 128 * 1024;
/// A look this much later than planned: this computer had no time for the launcher.
const LATE_BY: Duration = Duration::from_millis(200);
/// The usual round trip from which a visit is laggy by itself (ms).
const OK_RTT: u32 = 160;
/// A round trip this much above the visit's calm one is a spike (ms).
const SPIKE: u32 = 60;

/// What went on between two looks, the likelier cause of a spike first.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
enum During {
    /// The look itself came late.
    Computer,
    Joining,
    /// The world's data filled the line.
    Busy,
    /// Little data, on time: the network's own.
    Quiet,
}

const DURING: [(During, &str); 4] = [
    (During::Computer, "computer"),
    (During::Joining, "joining"),
    (During::Busy, "busy"),
    (During::Quiet, "quiet"),
];

#[derive(Default)]
struct PathAccum {
    /// Each round trip with what went on when it was read.
    rtts: Vec<(u32, During)>,
    seen: usize,
    sent_delta: u64,
    lost_delta: u64,
}

impl PathAccum {
    fn push(&mut self, ms: Option<u32>, d_sent: u64, d_lost: u64, during: During) {
        self.sent_delta = self.sent_delta.saturating_add(d_sent);
        self.lost_delta = self.lost_delta.saturating_add(d_lost);
        let Some(ms) = ms else { return };
        self.seen += 1;
        if self.rtts.len() < MAX_VISIT_SAMPLES {
            self.rtts.push((ms, during));
        } else {
            let slot = self.seen.wrapping_mul(2_654_435_761) % MAX_VISIT_SAMPLES;
            self.rtts[slot] = (ms, during);
        }
    }

    /// Why the visit was laggy: what went on at most of its spikes, or `far` when the way
    /// was long without them, or `lost` for lost packets and connections alone.
    /// `sorted` are the round trips from the shortest.
    fn cause(sorted: &[(u32, During)], p50: u32) -> &'static str {
        let calm = sorted[sorted.len() / 10].0;
        let spikes = || sorted.iter().filter(|(ms, _)| *ms >= calm + SPIKE);
        let mut most = (0, if p50 >= OK_RTT { "far" } else { "lost" });
        // One look in twenty or fewer does not make a visit laggy (its jitter is a p95).
        if spikes().count() * 20 >= sorted.len() {
            for (during, word) in DURING {
                let count = spikes().filter(|(_, d)| *d == during).count();
                if count > most.0 {
                    most = (count, word);
                }
            }
        }
        most.1
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
struct VisitSummary {
    is_relay: bool,
    quality: &'static str,
    rtt: &'static str,
    jitter: &'static str,
    loss: &'static str,
    city: String,
    /// Why, for a laggy visit.
    lag: Option<&'static str>,
}

struct VisitMetrics {
    relay: PathAccum,
    direct: PathAccum,
    last_counters: Option<(u64, u64, u64)>,
    looks: usize,
    reconnects: u32,
    ever_direct: bool,
    fell_back_relay: bool,
    relay_city: String,
    flushed: bool,
}

impl VisitMetrics {
    fn new(relay_url: Option<&str>) -> Self {
        Self {
            relay: PathAccum::default(),
            direct: PathAccum::default(),
            last_counters: None,
            looks: 0,
            reconnects: 0,
            ever_direct: false,
            fell_back_relay: false,
            relay_city: relays::city_code(relay_url),
            flushed: false,
        }
    }

    /// Records one 2-second connection sample, `late` after its time. Returns `true`
    /// once if the connection fell back from a direct path to a relay.
    fn record(
        &mut self,
        path: Option<PathKind>,
        sample: Sample,
        late: Duration,
        relay_url: Option<&str>,
    ) -> bool {
        if relay_url.is_some() {
            self.relay_city = relays::city_code(relay_url);
        }
        let mut fell_back_now = false;
        match path {
            Some(PathKind::Direct) => {
                self.ever_direct = true;
            }
            Some(PathKind::Relay) if self.ever_direct && !self.fell_back_relay => {
                self.fell_back_relay = true;
                fell_back_now = true;
            }
            _ => {}
        }
        let (d_sent, d_lost, d_came) = match self.last_counters {
            Some((prev_sent, prev_lost, prev_came))
                if sample.sent >= prev_sent && sample.lost >= prev_lost =>
            {
                let ds = sample.sent - prev_sent;
                let dl = (sample.lost - prev_lost).min(ds);
                (ds, dl, sample.came.saturating_sub(prev_came))
            }
            _ => (0, 0, 0),
        };
        self.last_counters = Some((sample.sent, sample.lost, sample.came));
        self.looks += 1;
        let during = if late >= LATE_BY {
            During::Computer
        } else if self.looks <= JOINING_LOOKS {
            During::Joining
        } else if d_came >= BUSY_BYTES {
            During::Busy
        } else {
            During::Quiet
        };
        match path {
            Some(PathKind::Relay) => self.relay.push(sample.ms, d_sent, d_lost, during),
            Some(PathKind::Direct) => self.direct.push(sample.ms, d_sent, d_lost, during),
            None => {}
        }
        fell_back_now
    }

    fn on_reconnect(&mut self, relay_url: Option<&str>) {
        self.reconnects = self.reconnects.saturating_add(1);
        self.last_counters = None;
        if relay_url.is_some() {
            self.relay_city = relays::city_code(relay_url);
        }
    }

    fn summarize(&self) -> Option<VisitSummary> {
        let total = self.relay.seen + self.direct.seen;
        if total < MIN_VISIT_SAMPLES {
            return None;
        }
        let is_relay = self.relay.seen * 2 >= total;
        let acc = if is_relay { &self.relay } else { &self.direct };
        if acc.rtts.is_empty() {
            return None;
        }
        let mut sorted = acc.rtts.clone();
        sorted.sort_unstable();
        let p50 = sorted[(sorted.len() - 1) / 2].0;
        let p95 = sorted[(sorted.len() * 95).div_ceil(100).saturating_sub(1)].0;
        let jitter = p95.saturating_sub(p50);
        let loss_pct = if acc.sent_delta > 0 {
            (acc.lost_delta as f64 * 100.0) / (acc.sent_delta as f64)
        } else {
            0.0
        };
        let smooth = p50 < 100 && jitter < 30 && loss_pct < 1.0 && self.reconnects == 0;
        let ok = p50 < OK_RTT && jitter < 60 && loss_pct < 2.5 && self.reconnects <= 1;
        let (quality, is_laggy) = match (is_relay, smooth, ok) {
            (true, true, _) => ("relay_smooth", false),
            (true, false, true) => ("relay_ok", false),
            (true, false, false) => ("relay_laggy", true),
            (false, true, _) => ("direct_smooth", false),
            (false, false, true) => ("direct_ok", false),
            (false, false, false) => ("direct_laggy", true),
        };
        Some(VisitSummary {
            is_relay,
            quality,
            rtt: rtt_bucket(p50),
            jitter: jitter_bucket(jitter),
            loss: loss_bucket(loss_pct),
            city: self.relay_city.clone(),
            lag: is_laggy.then(|| PathAccum::cause(&sorted, p50)),
        })
    }

    fn take_summary(&mut self) -> Option<VisitSummary> {
        if self.flushed {
            return None;
        }
        self.flushed = true;
        self.summarize()
    }
}

fn rtt_bucket(ms: u32) -> &'static str {
    match ms {
        0..=49 => "<50",
        50..=99 => "50-100",
        100..=149 => "100-150",
        150..=249 => "150-250",
        _ => "250+",
    }
}

fn jitter_bucket(ms: u32) -> &'static str {
    match ms {
        0..=14 => "<15",
        15..=39 => "15-40",
        40..=99 => "40-100",
        _ => "100+",
    }
}

fn loss_bucket(pct: f64) -> &'static str {
    if pct < 0.5 {
        "<0.5"
    } else if pct < 2.0 {
        "0.5-2"
    } else if pct < 5.0 {
        "2-5"
    } else {
        "5+"
    }
}

struct Shared {
    client: Arc<WorldsClient>,
    room: String,
    endpoint_key: String,
    /// This computer's times to the relays, sent with each ticket request.
    times: Times,
    first: Mutex<Option<(TicketGrant, Instant)>>,
    status: Mutex<Option<StatusSnapshot>>,
    /// What the service last said of the room's world; `None` when it was not reached.
    world: Mutex<Option<World>>,
    refused: Mutex<Option<Option<Refusal>>>,
    path: Mutex<Option<PathKind>>,
    /// The relay of the host's gate, by its listed address.
    relay: Mutex<Option<String>>,
    /// The last looks at the connection, oldest first.
    samples: Mutex<std::collections::VecDeque<Sample>>,
    /// Visit-wide anonymous comfort metrics, flushed once on leave/drop.
    metrics: Mutex<VisitMetrics>,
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

    fn flush_visit_metrics(&self) {
        let Some(summary) = lock(&self.metrics).take_summary() else {
            return;
        };
        count_area(crate::stats::Area::WorldQuality, summary.quality);
        if summary.is_relay {
            count_area(crate::stats::Area::WorldRelayRtt, summary.rtt);
            count_area(crate::stats::Area::WorldRelayJitter, summary.jitter);
            count_area(crate::stats::Area::WorldRelayLoss, summary.loss);
            count_area(crate::stats::Area::WorldRelayCity, &summary.city);
            if let Some(lag) = summary.lag {
                count_area(crate::stats::Area::WorldRelayCityLaggy, &summary.city);
                count_area(crate::stats::Area::WorldRelayLag, lag);
            }
        } else {
            count_area(crate::stats::Area::WorldDirectRtt, summary.rtt);
            if let Some(lag) = summary.lag {
                count_area(crate::stats::Area::WorldDirectLag, lag);
            }
        }
    }
}

/// A word of a visit for the anonymous statistics (stage 3).
fn count_world(word: &str) {
    count_area(crate::stats::Area::World, word);
}

fn count_area(area: crate::stats::Area, word: &str) {
    crate::stats::count(&crate::stats::Note::Event { area, word });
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
        self.shared.flush_visit_metrics();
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
    // The ticket's age counts from before it was asked for, not after the connecting.
    let asked = Instant::now();
    let first = client
        .ticket(&room.id, &endpoint_key, &route.times())
        .await?;
    let host: EndpointId = first
        .host_endpoint
        .parse()
        .map_err(|_| LauncherError::from(Problem::Server))?;
    let connection = connect(&endpoint, host, route.address(&first)?).await?;
    let relay = route.relay(&first).map(|r| r.name);
    let initial_metrics = VisitMetrics::new(relay.as_deref());
    let shared = Arc::new(Shared {
        client,
        room: room.id.clone(),
        endpoint_key,
        times: route.times(),
        first: Mutex::new(Some((first, asked))),
        status: Mutex::new(Some(snapshot(room))),
        world: Mutex::new(Some(world_of(room))),
        refused: Mutex::new(None),
        path: Mutex::new(path_of(&connection)),
        relay: Mutex::new(relay),
        samples: Mutex::new(std::collections::VecDeque::with_capacity(SAMPLES)),
        metrics: Mutex::new(initial_metrics),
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
    // Since when the service has said that no one hosts the room.
    let mut unhosted: Option<Instant> = None;
    loop {
        let planned = Instant::now() + PATH_EVERY;
        tokio::time::sleep(PATH_EVERY).await;
        let late = planned.elapsed();
        let current = lock(&connection).clone();
        if current.close_reason().is_none() {
            wait = RECONNECT_FIRST;
            unhosted = None;
            let now = path_of(&current);
            shared.saw(now);
            let sample = sample_of(&current);
            {
                let mut samples = lock(&shared.samples);
                if samples.len() == SAMPLES {
                    samples.pop_front();
                }
                samples.push_back(sample);
            }
            let relay_now = lock(&shared.relay).clone();
            if lock(&shared.metrics).record(now, sample, late, relay_now.as_deref()) {
                count_world("fell_back_relay");
            }
            let changed = std::mem::replace(&mut *lock(&shared.path), now) != now;
            if changed {
                (shared.on_change)();
            }
            continue;
        }
        // The host closes a connection no one played over for a while: a new
        // one is opened without telling the player, as nothing was lost.
        let idle = closed_idle(&current);
        if !idle && !std::mem::replace(&mut *lock(&shared.reconnecting), true) {
            *lock(&shared.path) = None;
            (shared.on_change)();
        }
        match reconnect(&shared, &endpoint, &route).await {
            Ok((fresh, relay)) => {
                *lock(&shared.path) = path_of(&fresh);
                *lock(&shared.relay) = relay.clone();
                // A new connection counts its packets from nothing.
                lock(&shared.samples).clear();
                if !idle {
                    lock(&shared.metrics).on_reconnect(relay.as_deref());
                    count_world("reconnected");
                }
                // The room has a host again, whatever was said before the ticket.
                lock(&shared.world).take_if(|world| *world == World::NotHosted);
                *lock(&connection) = fresh;
                *lock(&shared.reconnecting) = false;
                (shared.on_change)();
            }
            Err(Some(Problem::NotHosting))
                if unhosted.get_or_insert_with(Instant::now).elapsed() < HOST_GRACE =>
            {
                *lock(&shared.world) = Some(World::NotHosted);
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
                // This computer's own time without the network does not count
                // against the host, who may have lost it as well.
                unhosted = None;
                tokio::time::sleep(wait).await;
                wait = (wait * 2).min(RECONNECT_MOST);
            }
        }
    }
}

/// Whether the host closed `connection` for carrying no game for a while.
fn closed_idle(connection: &Connection) -> bool {
    closed_with(connection, crate::tunnel::host::CLOSE_IDLE)
}

fn closed_with(connection: &Connection, code: u32) -> bool {
    matches!(
        connection.close_reason(),
        Some(iroh::endpoint::ConnectionError::ApplicationClosed(close))
            if close.error_code == VarInt::from_u32(code)
    )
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
    let asked = Instant::now();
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
    *lock(&shared.first) = Some((ticket, asked));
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

/// A room's world as the service tells of it.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum World {
    Hosted,
    Restarting,
    NotHosted,
}

fn world_of(room: &Room) -> World {
    if room.restarting {
        World::Restarting
    } else if room.hosting {
        World::Hosted
    } else {
        World::NotHosted
    }
}

/// The tunnel to the host as the game's screen needs it.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Way {
    /// It carries the game, or was only closed for carrying none.
    Open,
    /// The host ended it: its session is over.
    Ended,
    /// It broke, and is being opened again.
    Lost,
    /// Nobody is trying any more.
    GivenUp,
}

fn way_of(connection: &Connection, gave_up: bool) -> Way {
    match connection.close_reason() {
        _ if gave_up => Way::GivenUp,
        None => Way::Open,
        Some(_) if closed_idle(connection) => Way::Open,
        // The host lost the service for a while and opens the room again.
        Some(_) if closed_with(connection, crate::tunnel::host::CLOSE_REOPENING) => Way::Lost,
        Some(iroh::endpoint::ConnectionError::ApplicationClosed(_)) => Way::Ended,
        Some(_) => Way::Lost,
    }
}

/// What a guest's game is told of its world. A room without a host is
/// closed when the host ended the tunnel; after a broken one the host may only have lost
/// the internet, and the world is waited for as long as the launcher tries.
fn told(world: Option<World>, way: Way) -> super::rejoin::State {
    use super::rejoin::State;
    match (way, world) {
        (Way::GivenUp, _) => State::Closed,
        (_, Some(World::Restarting)) => State::Restarting,
        (Way::Lost, _) => State::Away,
        // The host's session ran out while its tunnel had not yet timed out: its
        // internet is gone, and the broken way follows within the idle timeout. A
        // host that closes the world ends the tunnel at once.
        (Way::Open, Some(World::NotHosted)) => State::Away,
        (_, Some(World::NotHosted)) => State::Closed,
        (_, Some(World::Hosted) | None) => State::Open,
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
                *lock(&shared.world) = Some(world_of(&room));
                *lock(&shared.status) = Some(snapshot(&room));
            }
            Err(_) => {
                *lock(&shared.world) = None;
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

    /// What the game is told of the world now.
    pub fn rejoin_state(&self) -> super::rejoin::State {
        let way = way_of(&lock(&self.connection), *lock(&self.shared.gave_up));
        told(*lock(&self.shared.world), way)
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

    /// Leaves the room: by a shared handle too, as a status look may hold one a moment.
    pub async fn leave(&self) {
        self.keeper.abort();
        self.watcher.abort();
        self.shared.flush_visit_metrics();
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
    fn the_game_waits_out_a_broken_way_and_only_an_ended_world_is_closed() {
        use super::super::rejoin::State;
        let worlds = [
            Some(World::Hosted),
            Some(World::NotHosted),
            Some(World::Restarting),
            None,
        ];
        let of = |way| worlds.map(|world| told(world, way));
        assert_eq!(
            of(Way::Open),
            [State::Open, State::Away, State::Restarting, State::Open]
        );
        // The host closed the world: closed once the service says so as well.
        assert_eq!(
            of(Way::Ended),
            [State::Open, State::Closed, State::Restarting, State::Open]
        );
        // The host's internet is gone and its session ran out: not closed.
        assert_eq!(
            of(Way::Lost),
            [State::Away, State::Away, State::Restarting, State::Away]
        );
        assert_eq!(of(Way::GivenUp), [State::Closed; 4]);
    }

    #[test]
    fn losses_are_counted_over_the_last_minute() {
        let look = |sent, lost| Sample {
            ms: Some(40),
            sent,
            lost,
            came: 0,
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

    #[test]
    fn a_relay_is_counted_by_the_city_its_name_says() {
        for (url, city) in [
            ("https://relay.lapi.sh", "fra"),
            ("https://fra2.relay.lapi.sh/", "fra"),
            ("https://ist1.relay.lapi.sh:443/", "ist"),
            // A city this launcher was never told of.
            ("https://nyc1.relay.lapi.sh", "nyc"),
            ("https://frankfurt.relay.lapi.sh", "other"),
            ("https://a.b1.relay.lapi.sh", "other"),
            ("https://relay.example", "other"),
            ("https://nyc1.relay.lapi.sh.example", "other"),
            ("junk", "other"),
        ] {
            assert_eq!(relays::city_code(Some(url)), city, "{url}");
        }
        assert_eq!(relays::city_code(None), "other");
    }

    #[test]
    fn visit_metrics_ignores_short_visits_and_flushes_once() {
        let mut m = VisitMetrics::new(Some("https://ist1.relay.lapi.sh"));
        for i in 0..(MIN_VISIT_SAMPLES - 1) as u64 {
            assert!(!m.record(
                Some(PathKind::Relay),
                Sample {
                    ms: Some(45),
                    sent: i * 100,
                    lost: 0,
                    came: 0,
                },
                Duration::ZERO,
                None,
            ));
        }
        assert_eq!(m.summarize(), None, "under 30 s produces no summary");

        // Reaching MIN_VISIT_SAMPLES yields a smooth relay visit.
        m.record(
            Some(PathKind::Relay),
            Sample {
                ms: Some(45),
                sent: 2000,
                lost: 0,
                came: 0,
            },
            Duration::ZERO,
            None,
        );
        let first = m.take_summary().unwrap();
        assert_eq!(
            first,
            VisitSummary {
                is_relay: true,
                quality: "relay_smooth",
                rtt: "<50",
                jitter: "<15",
                loss: "<0.5",
                city: "ist".to_owned(),
                lag: None,
            }
        );
        assert_eq!(m.take_summary(), None, "second flush is a no-op");
    }

    #[test]
    fn visit_metrics_classifies_ok_laggy_fallback_and_reconnect_loss() {
        // Direct -> Relay fallback is reported once, and 1 reconnect downgrades smooth -> ok.
        let mut ok = VisitMetrics::new(Some("https://relay.lapi.sh"));
        for i in 0..4u64 {
            assert!(!ok.record(
                Some(PathKind::Direct),
                Sample {
                    ms: Some(35),
                    sent: i * 100,
                    lost: 0,
                    came: 0,
                },
                Duration::ZERO,
                None,
            ));
        }
        assert!(
            ok.record(
                Some(PathKind::Relay),
                Sample {
                    ms: Some(70),
                    sent: 400,
                    lost: 0,
                    came: 0,
                },
                Duration::ZERO,
                None,
            ),
            "first Direct -> Relay transition signals fallback"
        );
        ok.on_reconnect(Some("https://ams1.relay.lapi.sh"));
        for i in 0..12u64 {
            assert!(
                !ok.record(
                    Some(PathKind::Relay),
                    Sample {
                        ms: Some(75),
                        sent: i * 200,
                        lost: i * 2, // ~1% post-reconnect loss -> ~0.96% overall
                        came: 0,
                    },
                    Duration::ZERO,
                    None,
                ),
                "fallback fires at most once per visit"
            );
        }
        let s = ok.summarize().unwrap();
        assert_eq!(s.quality, "relay_ok");
        assert_eq!(s.rtt, "50-100");
        assert_eq!(s.jitter, "<15");
        assert_eq!(s.loss, "0.5-2");
        assert_eq!(s.city, "ams");
        assert_eq!(s.lag, None);

        // High RTT + jitter + loss classifies as relay_laggy.
        let mut laggy = VisitMetrics::new(Some("https://gru1.relay.lapi.sh"));
        for i in 0..20u64 {
            let ms = if i >= 18 { 310 } else { 180 };
            laggy.record(
                Some(PathKind::Relay),
                Sample {
                    ms: Some(ms),
                    sent: i * 100,
                    lost: i * 6, // 6% loss
                    came: 0,
                },
                Duration::ZERO,
                None,
            );
        }
        let l = laggy.summarize().unwrap();
        assert_eq!(l.quality, "relay_laggy");
        assert_eq!(l.rtt, "150-250");
        assert_eq!(l.jitter, "100+");
        assert_eq!(l.loss, "5+");
        assert_eq!(l.city, "gru");
        assert_eq!(l.lag, Some("joining"));

        // Dominant direct visit emits direct_smooth.
        let mut direct = VisitMetrics::new(Some("https://relay.lapi.sh"));
        for i in 0..16u64 {
            direct.record(
                Some(PathKind::Direct),
                Sample {
                    ms: Some(25),
                    sent: i * 100,
                    lost: 0,
                    came: 0,
                },
                Duration::ZERO,
                None,
            );
        }
        let d = direct.summarize().unwrap();
        assert!(!d.is_relay);
        assert_eq!(d.quality, "direct_smooth");
        assert_eq!(d.rtt, "<50");
        assert_eq!(d.lag, None);
    }
    /// A relayed visit of 100 looks, `spikes` of them after the first minute at 300 ms.
    fn visit(calm: u32, spikes: usize, came: u64, late: Duration) -> Option<&'static str> {
        let mut m = VisitMetrics::new(Some("https://hkg1.relay.lapi.sh"));
        let mut total = 0;
        for i in 0..100 {
            let spike = (JOINING_LOOKS..JOINING_LOOKS + spikes).contains(&i);
            total += if spike { came } else { 1000 };
            m.record(
                Some(PathKind::Relay),
                Sample {
                    ms: Some(if spike { 300 } else { calm }),
                    sent: i as u64 * 100,
                    lost: 0,
                    came: total,
                },
                if spike { late } else { Duration::ZERO },
                None,
            );
        }
        m.summarize().unwrap().lag
    }

    #[test]
    fn a_laggy_visit_says_what_went_on_at_its_spikes() {
        let on_time = Duration::ZERO;
        assert_eq!(visit(70, 10, 1000, on_time), Some("quiet"));
        assert_eq!(visit(70, 10, BUSY_BYTES, on_time), Some("busy"));
        assert_eq!(visit(70, 10, BUSY_BYTES, LATE_BY), Some("computer"));
        assert_eq!(visit(200, 0, 1000, on_time), Some("far"));
        assert_eq!(
            visit(200, 2, 1000, on_time),
            Some("far"),
            "two do not count"
        );
        assert_eq!(visit(70, 2, BUSY_BYTES, on_time), None, "not laggy");
    }
}
