//! Where downloads come from: the origin or our mirror at mirror.lapi.sh
//!
//!
//! Every download first asks [`Routing::first`]. In the automatic mode that is
//! the origin unless the host failed twice within [`FAILURE_WINDOW`]; then the
//! host is "down" for [`DOWN_FOR`] and its downloads go to the mirror, after
//! which one download tries the origin again. Callers report what happened
//! with [`Routing::origin_failed`] and [`Routing::origin_worked`]. Files keep
//! their checksums wherever they came from.
//!
//! A host can also be slower than the mirror without failing, so files are
//! brought from both at once from the first seconds. Most go to the origin and
//! [`FIRST_PROBES`] at a time to the mirror ([`Routing::file_route`]); every one
//! reports its size and time ([`Routing::origin_served`],
//! [`Routing::mirror_served`]). Small files mostly wait for an answer and big ones
//! for their bytes, so each kind is judged by its own pace. A side that is
//! [`BETTER`] times faster gets nearly all files; one file at a time still goes to
//! the other side, so a change shows soon. An origin that is fast by itself is not
//! compared any more, which keeps the mirror for those who need it.

use std::collections::HashMap;
use std::sync::atomic::{AtomicU8, Ordering};
use std::sync::{Arc, LazyLock, Mutex};
use std::time::{Duration, Instant};

use serde::{Deserialize, Serialize};
use url::Url;

pub const MIRROR_HOST: &str = "mirror.lapi.sh";
const MIRROR_BASE: &str = "https://mirror.lapi.sh/";

/// Failures of one host within this window mark it as down.
pub const FAILURE_WINDOW: Duration = Duration::from_secs(120);
pub const FAILURES_TO_DOWN: usize = 2;
pub const DOWN_FOR: Duration = Duration::from_secs(600);
/// Attempts at the origin for one file or document before the mirror.
pub const ORIGIN_ATTEMPTS: u32 = 2;
/// An origin is "very slow" when, after [`SLOW_AFTER`], a file still arrives
/// at under [`SLOW_BYTES_PER_SECOND`] with more than [`SLOW_MIN_LEFT`] to go.
pub const SLOW_AFTER: Duration = Duration::from_secs(10);
pub const SLOW_BYTES_PER_SECOND: u64 = 64 * 1024;
pub const SLOW_MIN_LEFT: u64 = 1024 * 1024;

/// Whether a file that brought `received` bytes in `elapsed`, with `left` to
/// go, comes from a very slow origin.
pub fn very_slow(elapsed: Duration, received: u64, left: u64) -> bool {
    let rate = received.saturating_mul(1000) / (elapsed.as_millis().max(1) as u64);
    elapsed >= SLOW_AFTER && rate < SLOW_BYTES_PER_SECOND && left > SLOW_MIN_LEFT
}
/// Files up to this size are judged by the time each one took, bigger ones by their
/// bytes a second.
pub const SMALL_FILE: u64 = 64 * 1024;
/// Files that finished within this window tell how fast a side is.
pub const PACE_WINDOW: Duration = Duration::from_secs(45);
/// Only the latest files of the window count.
const PACE_FILES: usize = 24;
/// Files each side needs before they are compared: small, big.
pub const ENOUGH: [usize; 2] = [8, 2];
/// Files at a time from the side that is not preferred: until the first
/// comparison, and after it.
pub const FIRST_PROBES: usize = 2;
pub const LATER_PROBES: usize = 1;
/// A side takes over when its pace is this much better, in tenths.
pub const BETTER: u64 = 15;
/// An origin this fast is not compared: a small file in this time, a big one's
/// MiB in this time (2 MiB/s for each file).
const FAST: [Duration; 2] = [Duration::from_millis(60), Duration::from_millis(500)];
/// Requests our servers take from one address: this many at once, then this many a
/// second (a little under nginx's own limit). More answers 429, so files over it go to
/// the origin, and where the origin's way leads over our edge too, they wait.
const OURS_AT_ONCE: f64 = 1800.0;
const OURS_A_SECOND: f64 = 90.0;
/// A file that has come for this long is held against the other side's pace.
pub const BEHIND_AFTER: Duration = Duration::from_secs(3);
/// A big file this slow (MiB in this time) tries the other side also when nothing is
/// known of it: the game's own file and Java are often alone on their host.
const CRAWL: Duration = Duration::from_secs(2);
const CRAWL_LEFT: u64 = 4 * 1024 * 1024;
/// After this many failures of the mirror in a row a host's files leave it alone for
/// this long. One missing file or lost connection says nothing about the others.
pub const MIRROR_FAILURES: usize = 3;
pub const MIRROR_REST: Duration = Duration::from_secs(300);
/// Files at a time from a mirror that answered 429: under the 16 its service handles
/// for one address when it does not have the files yet (services/mirror/src/api.rs).
const BUSY_AT_ONCE: usize = 12;

/// The player's choice in Settings → Network.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum DownloadSource {
    /// The origin, the mirror when the origin fails or is very slow.
    #[default]
    Automatic,
    /// The mirror, the origin when the mirror fails (blocked or slow origins).
    MirrorFirst,
    /// Never the mirror.
    OriginOnly,
}

impl DownloadSource {
    fn code(self) -> u8 {
        match self {
            Self::Automatic => 0,
            Self::MirrorFirst => 1,
            Self::OriginOnly => 2,
        }
    }

    fn from_code(code: u8) -> Self {
        match code {
            1 => Self::MirrorFirst,
            2 => Self::OriginOnly,
            _ => Self::Automatic,
        }
    }
}

/// Where one request goes.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Route {
    Origin,
    Mirror,
    /// A public mirror of game files ([`crate::public_mirror`]): for
    /// files only, never documents.
    Public,
}

/// One finished file: when, and its pace ([`pace_of`]), lower is faster.
#[derive(Clone, Copy)]
struct Sample {
    at: Instant,
    pace: Duration,
}

/// The kind of a file by its size: an index of [`ENOUGH`] and [`FAST`].
fn kind(bytes: u64) -> usize {
    usize::from(bytes > SMALL_FILE)
}

/// How long a small file took, or a big one's MiB.
fn pace_of(bytes: u64, took: Duration) -> Duration {
    if kind(bytes) == 0 {
        return took;
    }
    let micros = took.as_micros() * 1024 * 1024 / u128::from(bytes);
    Duration::from_micros(u64::try_from(micros).unwrap_or(u64::MAX))
}

/// One side of a comparison: its latest files and how many are on the way.
#[derive(Default)]
struct Side {
    files: Vec<Sample>,
    on_the_way: usize,
}

impl Side {
    fn add(&mut self, pace: Duration, now: Instant) {
        self.files.push(Sample { at: now, pace });
        let over = self.files.len().saturating_sub(PACE_FILES);
        self.files.drain(..over);
    }

    /// The middle pace, if there are enough files: the first file of a new
    /// connection or one that got stuck does not decide.
    fn pace(&self, enough: usize) -> Option<Duration> {
        let mut paces: Vec<Duration> = self.files.iter().map(|s| s.pace).collect();
        if paces.len() < enough {
            return None;
        }
        paces.sort_unstable();
        Some(paces[paces.len() / 2])
    }
}

/// A host's files of one kind, from both sides.
#[derive(Default)]
struct Compared {
    origin: Side,
    mirror: Side,
    /// Nearly all files go to the mirror.
    mirror_first: bool,
    /// The sides were compared at least once.
    judged: bool,
    /// When a file finished last; an old answer is forgotten.
    last: Option<Instant>,
}

impl Compared {
    /// Forgets what is too old to say how the network is now.
    fn refresh(&mut self, now: Instant) {
        for side in [&mut self.origin, &mut self.mirror] {
            side.files
                .retain(|s| now.saturating_duration_since(s.at) < PACE_WINDOW);
        }
        if !self.current(now) {
            self.mirror_first = false;
            self.judged = false;
        }
    }

    fn current(&self, now: Instant) -> bool {
        self.last
            .is_some_and(|last| now.saturating_duration_since(last) < DOWN_FOR)
    }

    fn side(&mut self, mirror: bool) -> &mut Side {
        if mirror {
            &mut self.mirror
        } else {
            &mut self.origin
        }
    }

    /// Whether the next file goes to the mirror.
    fn next(&mut self, kind: usize, now: Instant) -> bool {
        self.refresh(now);
        let fast = self
            .origin
            .pace(ENOUGH[kind])
            .is_some_and(|pace| pace <= FAST[kind]);
        if fast && !self.mirror_first {
            return false;
        }
        let probes = if self.judged {
            LATER_PROBES
        } else {
            FIRST_PROBES
        };
        let preferred = self.mirror_first;
        let (main, other) = (
            self.side(preferred).on_the_way,
            self.side(!preferred).on_the_way,
        );
        // The preferred side keeps the most also when few files go at once.
        let probe = other < probes && main > other * 3;
        preferred != probe
    }

    fn judge(&mut self, kind: usize) {
        let (Some(origin), Some(mirror)) = (
            self.origin.pace(ENOUGH[kind]),
            self.mirror.pace(ENOUGH[kind]),
        ) else {
            return;
        };
        self.judged = true;
        let better =
            |a: Duration, b: Duration| a.as_micros() * u128::from(BETTER) <= b.as_micros() * 10;
        if self.mirror_first {
            let fast = origin <= FAST[kind] && origin <= mirror;
            self.mirror_first = !(fast || better(origin, mirror));
        } else {
            self.mirror_first = origin > FAST[kind] && better(mirror, origin);
        }
    }
}

#[derive(Default)]
struct Health {
    failures: Vec<Instant>,
    down_until: Option<Instant>,
    /// Small files and big ones.
    compared: [Compared; 2],
    /// Failures of the mirror since a file came from it.
    mirror_failures: Vec<Instant>,
    no_mirror_until: Option<Instant>,
    /// The mirror said it is asked too much.
    busy_until: Option<Instant>,
}

impl Health {
    fn mirrored(&self, now: Instant) -> bool {
        self.down_until.is_some_and(|u| u > now)
            || self
                .compared
                .iter()
                .any(|c| c.mirror_first && c.current(now))
    }
}

/// A file on its way from the side it was sent to; dropped when it ends.
pub struct OnTheWay {
    routing: Arc<Routing>,
    host: String,
    kind: usize,
    mirror: bool,
}

impl OnTheWay {
    /// The file comes from this side from now on, and counts there.
    pub fn moved(&mut self, mirror: bool) {
        if self.mirror == mirror {
            return;
        }
        self.left();
        self.mirror = mirror;
        if let Some(health) = self.routing.hosts().get_mut(&self.host) {
            health.compared[self.kind].side(mirror).on_the_way += 1;
        }
    }

    fn left(&self) {
        if let Some(health) = self.routing.hosts().get_mut(&self.host) {
            let side = health.compared[self.kind].side(self.mirror);
            side.on_the_way = side.on_the_way.saturating_sub(1);
        }
    }
}

impl Drop for OnTheWay {
    fn drop(&mut self) {
        self.left();
    }
}

type Listener = Box<dyn Fn() + Send + Sync>;

/// What is left of [`OURS_AT_ONCE`], and when it was counted last.
struct Allowance {
    left: f64,
    at: Option<Instant>,
}

impl Allowance {
    fn left(&mut self, now: Instant) -> f64 {
        let since = self
            .at
            .map_or(Duration::ZERO, |at| now.saturating_duration_since(at));
        self.left = (self.left + since.as_secs_f64() * OURS_A_SECOND).min(OURS_AT_ONCE);
        self.at = Some(now);
        self.left
    }
}

pub struct Routing {
    ours: Mutex<Allowance>,
    mode: AtomicU8,
    base: Url,
    hosts: Mutex<HashMap<String, Health>>,
    /// Big files of every host from the mirror, which is one server for all.
    mirror_big: Mutex<Side>,
    listener: Mutex<Option<Listener>>,
}

static SHARED: LazyLock<Arc<Routing>> = LazyLock::new(|| Arc::new(Routing::new(MIRROR_BASE)));

/// The launcher's routing; tests make their own.
pub fn shared() -> Arc<Routing> {
    Arc::clone(&SHARED)
}

/// Routing that never uses the mirror, for files the mirror does not carry
/// (the skins mod's GitHub release). Its failures never send another
/// download of the same host to the mirror.
pub fn origin_only() -> Arc<Routing> {
    let routing = Routing::new(MIRROR_BASE);
    routing.set_mode(DownloadSource::OriginOnly);
    Arc::new(routing)
}

impl Routing {
    /// `base` is the mirror's root: `https://mirror.lapi.sh/` (a local server
    /// in tests).
    pub fn new(base: &str) -> Self {
        Self {
            ours: Mutex::new(Allowance {
                left: OURS_AT_ONCE,
                at: None,
            }),
            mode: AtomicU8::new(DownloadSource::Automatic.code()),
            base: Url::parse(base).expect("mirror base URL"),
            hosts: Mutex::new(HashMap::new()),
            mirror_big: Mutex::default(),
            listener: Mutex::new(None),
        }
    }

    fn hosts(&self) -> std::sync::MutexGuard<'_, HashMap<String, Health>> {
        self.hosts
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner)
    }

    /// Called when the set of hosts served by the mirror changes.
    pub fn on_change(&self, listener: impl Fn() + Send + Sync + 'static) {
        *self
            .listener
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner) = Some(Box::new(listener));
    }

    /// Tells the listener that what the interface shows of the sources
    /// changed (the public mirror named or not).
    pub fn changed(&self) {
        if let Some(listener) = &*self
            .listener
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner)
        {
            listener();
        }
    }

    pub fn set_mode(&self, mode: DownloadSource) {
        let before = self.mode.swap(mode.code(), Ordering::Relaxed);
        if before != mode.code() {
            self.changed();
        }
    }

    pub fn mode(&self) -> DownloadSource {
        DownloadSource::from_code(self.mode.load(Ordering::Relaxed))
    }

    pub fn mirror_allowed(&self) -> bool {
        self.mode() != DownloadSource::OriginOnly
    }

    fn down(&self, host: &str, now: Instant) -> bool {
        self.hosts().get(host).is_some_and(|h| h.mirrored(now))
    }

    /// Where a request to `host` goes first.
    pub fn first(&self, host: &str) -> Route {
        match self.mode() {
            DownloadSource::OriginOnly => Route::Origin,
            DownloadSource::MirrorFirst => Route::Mirror,
            DownloadSource::Automatic if self.down(host, Instant::now()) => Route::Mirror,
            DownloadSource::Automatic => Route::Origin,
        }
    }

    fn mirror_big(&self) -> std::sync::MutexGuard<'_, Side> {
        self.mirror_big
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner)
    }

    fn ours(&self) -> std::sync::MutexGuard<'_, Allowance> {
        self.ours
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner)
    }

    /// Counts a request to our servers; how long it has to wait for its turn.
    pub fn ask_ours(&self) -> Duration {
        self.ask_ours_at(Instant::now())
    }

    fn ask_ours_at(&self, now: Instant) -> Duration {
        let mut ours = self.ours();
        let left = ours.left(now) - 1.0;
        ours.left = left;
        Duration::from_secs_f64((-left).max(0.0) / OURS_A_SECOND)
    }

    /// Where a file of `host` with `bytes` goes first: as [`Self::first`], and in the
    /// automatic mode to both sides at once, most to the faster one. The answer is
    /// kept until the file ended.
    pub fn file_route(self: &Arc<Self>, host: &str, bytes: u64) -> (Route, Option<OnTheWay>) {
        self.file_route_at(host, bytes, Instant::now())
    }

    fn file_route_at(
        self: &Arc<Self>,
        host: &str,
        bytes: u64,
        now: Instant,
    ) -> (Route, Option<OnTheWay>) {
        if self.mode() != DownloadSource::Automatic {
            return (self.first(host), None);
        }
        let kind = kind(bytes);
        let room = self.ours().left(now) >= 1.0;
        let mirror = {
            let mut hosts = self.hosts();
            let health = hosts.entry(host.to_owned()).or_default();
            if health.down_until.is_some_and(|u| u > now) {
                return (Route::Mirror, None);
            }
            if health.no_mirror_until.is_some_and(|u| u > now) {
                return (Route::Origin, None);
            }
            let busy = health.busy_until.is_some_and(|u| u > now)
                && health
                    .compared
                    .iter()
                    .map(|c| c.mirror.on_the_way)
                    .sum::<usize>()
                    >= BUSY_AT_ONCE;
            let compared = &mut health.compared[kind];
            let mirror = compared.next(kind, now) && room && !busy;
            compared.side(mirror).on_the_way += 1;
            mirror
        };
        let route = if mirror { Route::Mirror } else { Route::Origin };
        let on_the_way = OnTheWay {
            routing: Arc::clone(self),
            host: host.to_owned(),
            kind,
            mirror,
        };
        (route, Some(on_the_way))
    }

    /// A file of `host` came from the origin: `bytes` in `took`. The origin works.
    pub fn origin_served(&self, host: &str, bytes: u64, took: Duration) {
        self.origin_worked(host);
        self.served_at(host, bytes, took, false, Instant::now());
    }

    /// A file of `host` came from the mirror: `bytes` in `took`.
    pub fn mirror_served(&self, host: &str, bytes: u64, took: Duration) {
        if let Some(health) = self.hosts().get_mut(host) {
            health.mirror_failures.clear();
        }
        self.served_at(host, bytes, took, true, Instant::now());
    }

    fn served_at(&self, host: &str, bytes: u64, took: Duration, mirror: bool, now: Instant) {
        if self.mode() != DownloadSource::Automatic || bytes == 0 {
            return;
        }
        let kind = kind(bytes);
        if mirror && kind == 1 {
            self.mirror_big().add(pace_of(bytes, took), now);
        }
        let changed = {
            let mut hosts = self.hosts();
            let health = hosts.entry(host.to_owned()).or_default();
            let before = health.mirrored(now);
            let compared = &mut health.compared[kind];
            compared.refresh(now);
            compared.last = Some(now);
            compared.side(mirror).add(pace_of(bytes, took), now);
            compared.judge(kind);
            before != health.mirrored(now)
        };
        if changed {
            self.changed();
        }
    }

    /// Whether the other side would bring a file of `size` bytes much sooner than the
    /// one it is coming from. `there` is what the other side would have to bring, `here`
    /// what came in `elapsed`, maybe nothing yet, and what is left. The file's pace so
    /// far counts for its side then: files that crawl say so before they end.
    pub fn behind(
        &self,
        host: &str,
        mirror: bool,
        size: u64,
        there: u64,
        here: (u64, u64),
        elapsed: Duration,
    ) -> bool {
        let (received, left) = here;
        if elapsed < BEHIND_AFTER || self.mode() != DownloadSource::Automatic {
            return false;
        }
        let now = Instant::now();
        let kind = kind(size);
        let shared = {
            let mut big = self.mirror_big();
            big.files
                .retain(|s| now.saturating_duration_since(s.at) < DOWN_FOR);
            big.pace(1)
        };
        let other = {
            let mut hosts = self.hosts();
            let Some(health) = hosts.get_mut(host) else {
                return false;
            };
            // The other side is marked as not working now.
            let resting = if mirror {
                health.down_until
            } else {
                health.no_mirror_until
            };
            if resting.is_some_and(|until| until > now) {
                return false;
            }
            // Small files differ more, so one of them says too little.
            let own = health.compared[kind]
                .side(!mirror)
                .pace([ENOUGH[0] / 2, 1][kind]);
            own.or(shared.filter(|_| kind == 1 && !mirror))
        };
        let so_far = if kind == 0 {
            elapsed
        } else {
            pace_of(received.max(SMALL_FILE + 1), elapsed)
        };
        let micros =
            |bytes: u64, per_mib: Duration| u128::from(bytes) * per_mib.as_micros() / (1024 * 1024);
        let behind = match other {
            Some(other) if kind == 0 => elapsed > 4 * other,
            Some(other) => {
                micros(left, so_far) > 2 * micros(there, other) + BEHIND_AFTER.as_micros()
            }
            // Only where the start that came is not lost by it.
            None => kind == 1 && there == left && left > CRAWL_LEFT && so_far > CRAWL,
        };
        if behind {
            let came = if kind == 0 {
                size
            } else {
                received.max(SMALL_FILE + 1)
            };
            self.served_at(host, came, elapsed, mirror, now);
        }
        behind
    }

    /// The mirror answered that it is asked too much: it brings files of `host`, but
    /// fewer at a time.
    pub fn mirror_busy(&self, host: &str) {
        let mut hosts = self.hosts();
        let health = hosts.entry(host.to_owned()).or_default();
        health.busy_until = Some(Instant::now() + DOWN_FOR);
    }

    /// A file of `host` failed at the mirror: after [`MIRROR_FAILURES`] in a row the
    /// host's files leave it alone for [`MIRROR_REST`], unless the origin is down.
    pub fn mirror_failed(&self, host: &str) {
        let now = Instant::now();
        let back = {
            let mut hosts = self.hosts();
            let Some(health) = hosts.get_mut(host) else {
                return;
            };
            health
                .mirror_failures
                .retain(|t| now.saturating_duration_since(*t) < FAILURE_WINDOW);
            health.mirror_failures.push(now);
            if health.mirror_failures.len() < MIRROR_FAILURES {
                return;
            }
            health.mirror_failures.clear();
            let before = health.mirrored(now);
            health.no_mirror_until = Some(now + MIRROR_REST);
            for compared in &mut health.compared {
                compared.mirror_first = false;
                compared.judged = false;
                compared.mirror.files.clear();
            }
            before && !health.mirrored(now)
        };
        if back {
            self.changed();
        }
    }

    /// The origin failed (after its attempts), was very slow, or did not have
    /// the file. Two of these within [`FAILURE_WINDOW`] mark the host down.
    pub fn origin_failed(&self, host: &str) {
        let now = Instant::now();
        let newly_down = {
            let mut hosts = self.hosts();
            let health = hosts.entry(host.to_owned()).or_default();
            health
                .failures
                .retain(|t| now.duration_since(*t) < FAILURE_WINDOW);
            health.failures.push(now);
            let was_down = health.mirrored(now);
            if health.failures.len() >= FAILURES_TO_DOWN {
                health.down_until = Some(now + DOWN_FOR);
                health.failures.clear();
            }
            !was_down && health.mirrored(now)
        };
        if newly_down {
            self.changed();
        }
    }

    /// The origin served a request: it is not down any more. Files the mirror
    /// brings faster stay with it.
    pub fn origin_worked(&self, host: &str) {
        let now = Instant::now();
        let was_down = {
            let mut hosts = self.hosts();
            let Some(health) = hosts.get_mut(host) else {
                return;
            };
            health.failures.clear();
            let before = health.mirrored(now);
            health.down_until = None;
            before && !health.mirrored(now)
        };
        if was_down {
            self.changed();
        }
    }

    /// The internet was away and is back: the origins that failed meanwhile are asked
    /// again. What was measured of their speed stays.
    pub fn forget_failures(&self) {
        let now = Instant::now();
        let back = {
            let mut hosts = self.hosts();
            let mut back = false;
            for health in hosts.values_mut() {
                let before = health.mirrored(now);
                health.failures.clear();
                health.down_until = None;
                back |= before && !health.mirrored(now);
            }
            back
        };
        if back {
            self.changed();
        }
    }

    /// Hosts whose downloads go to the mirror now, sorted.
    pub fn mirrored(&self) -> Vec<String> {
        if self.mode() == DownloadSource::OriginOnly {
            return Vec::new();
        }
        let now = Instant::now();
        let mut hosts: Vec<String> = self
            .hosts()
            .iter()
            .filter(|(_, h)| h.mirrored(now))
            .map(|(host, _)| host.clone())
            .collect();
        hosts.sort();
        hosts
    }

    /// `https://mirror.lapi.sh/<host>/<path>?<query>` for an origin URL.
    pub fn mirror_url(&self, url: &Url) -> Option<Url> {
        let host = url.host_str()?;
        // A file only the mirror has (ModLoader's copies) is its own copy.
        let mut path = if host == MIRROR_HOST {
            url.path().strip_prefix('/')?.to_owned()
        } else if let Some(rest) = url
            .path()
            .strip_prefix("/maven/")
            .filter(|_| host == "files.minecraftforge.net")
        {
            // Forge's old address of its Maven only redirects to the Maven itself; the
            // mirror keeps one copy, under the Maven's own address (stage 7).
            format!("maven.minecraftforge.net/{rest}")
        } else {
            format!("{host}{}", url.path())
        };
        if let Some(query) = url.query() {
            path.push('?');
            path.push_str(query);
        }
        self.base.join(&path).ok()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn forge_s_old_maven_address_is_mirrored_under_the_maven_s_own() {
        let routing = Routing::new(MIRROR_BASE);
        let url = |u: &str| Url::parse(u).unwrap();
        assert_eq!(
            routing
                .mirror_url(&url(
                    "https://files.minecraftforge.net/maven/org/scala-lang/scala-compiler/2.11.1/scala-compiler-2.11.1.jar"
                ))
                .unwrap()
                .as_str(),
            format!(
                "{MIRROR_BASE}maven.minecraftforge.net/org/scala-lang/scala-compiler/2.11.1/scala-compiler-2.11.1.jar"
            )
        );
        // Forge's other files on that host keep their address.
        assert_eq!(
            routing
                .mirror_url(&url(
                    "https://files.minecraftforge.net/net/minecraftforge/forge/promotions_slim.json"
                ))
                .unwrap()
                .as_str(),
            format!(
                "{MIRROR_BASE}files.minecraftforge.net/net/minecraftforge/forge/promotions_slim.json"
            )
        );
    }

    #[test]
    fn two_failures_send_a_host_to_the_mirror_until_it_works() {
        let routing = Routing::new(MIRROR_BASE);
        let changes = Arc::new(Mutex::new(0));
        let counted = Arc::clone(&changes);
        routing.on_change(move || *counted.lock().unwrap() += 1);
        let host = "maven.minecraftforge.net";
        assert_eq!(routing.first(host), Route::Origin);
        routing.origin_failed(host);
        assert_eq!(
            routing.first(host),
            Route::Origin,
            "one failure is not enough"
        );
        routing.origin_failed(host);
        assert_eq!(routing.first(host), Route::Mirror);
        assert_eq!(
            routing.first("maven.fabricmc.net"),
            Route::Origin,
            "per host"
        );
        assert_eq!(routing.mirrored(), [host]);
        routing.origin_worked(host);
        assert_eq!(routing.first(host), Route::Origin);
        assert!(routing.mirrored().is_empty());
        assert_eq!(*changes.lock().unwrap(), 2, "down, then up");
    }

    #[test]
    fn failures_of_an_outage_do_not_outlive_it() {
        let routing = Routing::new(MIRROR_BASE);
        let [down, half] = ["libraries.minecraft.net", "maven.fabricmc.net"];
        routing.origin_failed(down);
        routing.origin_failed(down);
        routing.origin_failed(half);
        assert_eq!(routing.first(down), Route::Mirror);
        routing.forget_failures();
        assert_eq!(routing.first(down), Route::Origin);
        routing.origin_failed(half);
        assert_eq!(routing.first(half), Route::Origin, "one failure again");
    }

    #[test]
    fn very_slow_needs_time_a_crawl_and_much_left() {
        let mib = 1024 * 1024;
        let crawl = 10 * 1024;
        assert!(very_slow(Duration::from_secs(10), crawl, 2 * mib));
        assert!(
            !very_slow(Duration::from_secs(9), crawl, 2 * mib),
            "too soon"
        );
        assert!(
            !very_slow(Duration::from_secs(10), crawl, mib),
            "nearly there"
        );
        assert!(
            !very_slow(Duration::from_secs(10), 640 * 1024, 2 * mib),
            "64 KiB/s is not very slow"
        );
        assert!(
            very_slow(Duration::from_secs(10), 0, 2 * mib),
            "nothing yet"
        );
    }

    #[test]
    fn the_modes_decide_first() {
        let routing = Routing::new(MIRROR_BASE);
        routing.set_mode(DownloadSource::MirrorFirst);
        assert_eq!(routing.first("libraries.minecraft.net"), Route::Mirror);
        routing.set_mode(DownloadSource::OriginOnly);
        routing.origin_failed("libraries.minecraft.net");
        routing.origin_failed("libraries.minecraft.net");
        assert_eq!(routing.first("libraries.minecraft.net"), Route::Origin);
        assert!(!routing.mirror_allowed());
        assert!(routing.mirrored().is_empty());
    }

    #[test]
    fn mirror_urls_keep_host_path_and_query() {
        let routing = Routing::new(MIRROR_BASE);
        let url = |s: &str| {
            routing
                .mirror_url(&Url::parse(s).unwrap())
                .unwrap()
                .to_string()
        };
        assert_eq!(
            url("https://piston-data.mojang.com/v1/objects/ab12/client.jar"),
            "https://mirror.lapi.sh/piston-data.mojang.com/v1/objects/ab12/client.jar"
        );
        assert_eq!(
            url("https://api.adoptium.net/v3/assets/latest/21/hotspot?os=linux&image_type=jre"),
            "https://mirror.lapi.sh/api.adoptium.net/v3/assets/latest/21/hotspot?os=linux&image_type=jre"
        );
        assert_eq!(
            url("https://github.com/adoptium/t/releases/download/jdk-21%2B11/a.tar.gz"),
            "https://mirror.lapi.sh/github.com/adoptium/t/releases/download/jdk-21%2B11/a.tar.gz"
        );
        // A file only the mirror has stays where it is, on the base in use.
        let copy =
            "https://mirror.lapi.sh/archive.org/download/i/ModLoader-a1.2.6.00%2Bbuild.2.jar";
        assert_eq!(url(copy), copy);
        let local = Routing::new("http://127.0.0.1:9/");
        assert_eq!(
            local
                .mirror_url(&Url::parse(copy).unwrap())
                .unwrap()
                .as_str(),
            "http://127.0.0.1:9/archive.org/download/i/ModLoader-a1.2.6.00%2Bbuild.2.jar"
        );
    }

    /// Routing that counts its changes.
    fn counted() -> (Routing, Arc<Mutex<usize>>) {
        let routing = Routing::new(MIRROR_BASE);
        let changes = Arc::new(Mutex::new(0));
        let counted = Arc::clone(&changes);
        routing.on_change(move || *counted.lock().unwrap() += 1);
        (routing, changes)
    }

    fn ms(n: u64) -> Duration {
        Duration::from_millis(n)
    }

    const SMALL: u64 = 4096;
    const BIG: u64 = 1024 * 1024;

    /// Files each side needs of `bytes`, `origin` and `mirror` long each.
    fn both(routing: &Routing, host: &str, bytes: u64, origin: Duration, mirror: Duration) {
        let now = Instant::now();
        for _ in 0..ENOUGH[kind(bytes)] {
            routing.served_at(host, bytes, origin, false, now);
            routing.served_at(host, bytes, mirror, true, now);
        }
    }

    /// Where `n` files that are all on the way at once go.
    fn routes(routing: &Arc<Routing>, host: &str, bytes: u64, n: usize) -> Vec<Route> {
        let asked: Vec<_> = (0..n).map(|_| routing.file_route(host, bytes)).collect();
        asked.iter().map(|(route, _)| *route).collect()
    }

    fn fail_mirror(routing: &Routing, host: &str) {
        for _ in 0..MIRROR_FAILURES {
            routing.mirror_failed(host);
        }
    }

    fn to_mirror(routes: &[Route]) -> usize {
        routes.iter().filter(|r| **r == Route::Mirror).count()
    }

    #[test]
    fn both_sides_bring_files_from_the_start() {
        let (routing, changes) = counted();
        let routing = Arc::new(routing);
        let host = "resources.download.minecraft.net";
        use Route::{Mirror, Origin};
        assert_eq!(
            routes(&routing, host, SMALL, 8),
            [
                Origin, Mirror, Origin, Origin, Origin, Mirror, Origin, Origin
            ]
        );
        // Each kind has its own; what ended makes room again.
        assert_eq!(to_mirror(&routes(&routing, host, BIG, 8)), 2);
        assert_eq!(to_mirror(&routes(&routing, host, SMALL, 24)), 2);
        // A single file, such as the game itself, starts at its origin.
        assert_eq!(routes(&routing, host, BIG, 1), [Origin]);
        assert!(routing.mirrored().is_empty());
        assert_eq!(*changes.lock().unwrap(), 0);
    }

    #[test]
    fn the_faster_side_gets_nearly_all_files_and_can_lose_them_again() {
        let (routing, changes) = counted();
        let routing = Arc::new(routing);
        let host = "resources.download.minecraft.net";
        both(&routing, host, SMALL, ms(300), ms(100));
        assert_eq!(routing.mirrored(), [host]);
        assert_eq!(
            to_mirror(&routes(&routing, host, SMALL, 24)),
            23,
            "one at a time still tells how the origin is"
        );
        // Big files of the host were not compared yet.
        assert_eq!(to_mirror(&routes(&routing, host, BIG, 8)), 2);
        // The mirror gets worse: the newest files decide.
        for _ in 0..PACE_FILES {
            routing.served_at(host, SMALL, ms(900), true, Instant::now());
        }
        assert!(routing.mirrored().is_empty());
        assert_eq!(to_mirror(&routes(&routing, host, SMALL, 24)), 1);
        assert_eq!(*changes.lock().unwrap(), 2, "to the mirror, then back");
    }

    #[test]
    fn a_little_faster_is_not_enough_and_one_stuck_file_does_not_decide() {
        let routing = Arc::new(Routing::new(MIRROR_BASE));
        both(&routing, "close.example", BIG, ms(1200), ms(900));
        assert!(routing.mirrored().is_empty());
        both(&routing, "stuck.example", SMALL, ms(200), ms(200));
        routing.served_at("stuck.example", SMALL, ms(9000), false, Instant::now());
        routing.served_at("stuck.example", SMALL, ms(9000), false, Instant::now());
        assert!(routing.mirrored().is_empty());
    }

    #[test]
    fn a_fast_origin_is_left_alone() {
        let routing = Arc::new(Routing::new(MIRROR_BASE));
        // Even where the mirror is faster still.
        both(&routing, "fast.example", SMALL, ms(40), ms(10));
        both(&routing, "fast.example", BIG, ms(300), ms(50));
        assert!(routing.mirrored().is_empty());
        assert_eq!(to_mirror(&routes(&routing, "fast.example", SMALL, 24)), 0);
        assert_eq!(to_mirror(&routes(&routing, "fast.example", BIG, 8)), 0);
    }

    #[test]
    fn big_files_are_judged_by_their_bytes() {
        let routing = Arc::new(Routing::new(MIRROR_BASE));
        let now = Instant::now();
        for _ in 0..ENOUGH[1] {
            // 0.5 MiB/s for each file at the origin, 2 at the mirror, though each of the
            // mirror's files took longer.
            routing.served_at("a.example", BIG, ms(2000), false, now);
            routing.served_at("a.example", 8 * BIG, ms(4000), true, now);
        }
        assert_eq!(routing.mirrored(), ["a.example"]);
    }

    #[test]
    fn a_mirror_failure_gives_a_host_back_to_its_origin() {
        let (routing, changes) = counted();
        let routing = Arc::new(routing);
        let host = "e.example";
        both(&routing, host, SMALL, ms(400), ms(20));
        assert_eq!(routing.mirrored(), [host]);
        routing.mirror_failed(host);
        routing.mirror_failed(host);
        routing.mirror_served(host, SMALL, ms(20));
        routing.mirror_failed(host);
        assert_eq!(routing.mirrored(), [host], "not for a failure now and then");
        fail_mirror(&routing, host);
        assert!(routing.mirrored().is_empty());
        assert_eq!(*changes.lock().unwrap(), 2, "to the mirror, then back");
        assert_eq!(to_mirror(&routes(&routing, host, SMALL, 24)), 0);
        let later = Instant::now() + MIRROR_REST + ms(1);
        let first = routing.file_route_at(host, SMALL, later);
        let second = routing.file_route_at(host, SMALL, later);
        assert_eq!((first.0, second.0), (Route::Origin, Route::Mirror));
        // A host down at the origin stays with the mirror.
        routing.origin_failed(host);
        routing.origin_failed(host);
        fail_mirror(&routing, host);
        assert_eq!(routing.mirrored(), [host]);
        assert_eq!(to_mirror(&routes(&routing, host, SMALL, 4)), 4);
    }

    #[test]
    fn a_file_far_behind_the_other_side_moves_there() {
        let routing = Arc::new(Routing::new(MIRROR_BASE));
        let host = "f.example";
        let size = 8 * BIG;
        // 256 KiB came in four seconds: two minutes to go.
        let crawl = |routing: &Routing, mirror| {
            let came = BIG / 4;
            routing.behind(host, mirror, size, size, (came, size - came), ms(4000))
        };
        assert!(!crawl(&routing, false), "the other side is unknown");
        for _ in 0..ENOUGH[1] {
            routing.served_at(host, BIG, ms(500), true, Instant::now());
        }
        assert!(crawl(&routing, false));
        assert!(crawl(&routing, false));
        assert_eq!(routing.mirrored(), [host], "crawling files count as slow");
        let origin = |here, elapsed| routing.behind(host, false, size, size, here, elapsed);
        assert!(!origin((BIG / 4, size), ms(2000)), "too soon");
        assert!(!origin((7 * BIG, BIG), ms(8000)), "nearly there");
        assert!(!origin((4 * BIG, 4 * BIG), ms(4000)), "as fast");
        // Not to a mirror that just failed, nor by the player's own choice of a source.
        fail_mirror(&routing, host);
        assert!(!crawl(&routing, false));
        // Nor back to an origin that is down, however fast it was.
        for _ in 0..PACE_FILES {
            routing.served_at(host, BIG, ms(100), false, Instant::now());
        }
        assert!(crawl(&routing, true));
        routing.origin_failed(host);
        routing.origin_failed(host);
        assert!(!crawl(&routing, true));
        routing.set_mode(DownloadSource::OriginOnly);
        assert!(!crawl(&routing, false));
    }

    #[test]
    fn a_stuck_file_moves_and_a_lone_one_tries_the_other_side() {
        let routing = Arc::new(Routing::new(MIRROR_BASE));
        let host = "h.example";
        // Nothing came for four seconds, small or big, from a mirror that is cut off.
        for bytes in [SMALL, 2 * BIG] {
            for _ in 0..ENOUGH[0] / 2 {
                routing.served_at(host, bytes, ms(300), false, Instant::now());
            }
            assert!(!routing.behind(host, true, bytes, bytes, (0, bytes), ms(1000)));
            assert!(routing.behind(host, true, bytes, bytes, (0, bytes), ms(4000)));
        }
        // A file alone on its host, with nothing known of the mirror.
        let routing = Arc::new(Routing::new(MIRROR_BASE));
        let lone = "lone.example";
        let _asked = routing.file_route(lone, 40 * BIG);
        let here = |came: u64| (came, 40 * BIG - came);
        let try_it = |came, there, elapsed| {
            routing.behind(lone, false, 40 * BIG, there, here(came), elapsed)
        };
        assert!(
            !try_it(BIG / 2, 40 * BIG, ms(4000)),
            "its start would be lost"
        );
        assert!(
            !try_it(4 * BIG, 36 * BIG, ms(4000)),
            "1 MiB/s is not a crawl"
        );
        assert!(try_it(BIG, 39 * BIG, ms(4000)));
        // The mirror is slower still: back to the origin.
        assert!(routing.behind(
            lone,
            true,
            40 * BIG,
            38 * BIG,
            (BIG / 8, 38 * BIG),
            ms(4000)
        ));
    }

    #[test]
    fn a_file_that_moved_counts_on_its_new_side() {
        let routing = Arc::new(Routing::new(MIRROR_BASE));
        let host = "j.example";
        let on_the_way = |mirror| {
            let mut hosts = routing.hosts();
            hosts.get_mut(host).unwrap().compared[0]
                .side(mirror)
                .on_the_way
        };
        let (_, file) = routing.file_route(host, SMALL);
        let mut file = file.unwrap();
        assert_eq!((on_the_way(false), on_the_way(true)), (1, 0));
        for (mirror, counted) in [(true, (0, 1)), (true, (0, 1)), (false, (1, 0))] {
            file.moved(mirror);
            assert_eq!((on_the_way(false), on_the_way(true)), counted);
        }
        drop(file);
        assert_eq!((on_the_way(false), on_the_way(true)), (0, 0));
    }

    #[test]
    fn a_busy_mirror_gets_fewer_files_at_a_time() {
        let routing = Arc::new(Routing::new(MIRROR_BASE));
        let host = "i.example";
        both(&routing, host, SMALL, ms(400), ms(20));
        assert_eq!(to_mirror(&routes(&routing, host, SMALL, 24)), 23);
        routing.mirror_busy(host);
        assert_eq!(to_mirror(&routes(&routing, host, SMALL, 24)), BUSY_AT_ONCE);
        assert_eq!(routing.mirrored(), [host]);
    }

    #[test]
    fn our_servers_are_not_asked_more_than_they_take() {
        let routing = Arc::new(Routing::new(MIRROR_BASE));
        let host = "g.example";
        both(&routing, host, SMALL, ms(400), ms(20));
        let now = Instant::now();
        for _ in 0..OURS_AT_ONCE as usize {
            assert_eq!(routing.ask_ours_at(now), Duration::ZERO);
        }
        let route = |at| routing.file_route_at(host, SMALL, at).0;
        assert_eq!(route(now), Route::Origin, "the rest goes to the origin");
        assert!(routing.ask_ours_at(now) > ms(10), "or waits");
        assert!(routing.ask_ours_at(now) > ms(20));
        assert_eq!(route(now + ms(1000)), Route::Mirror);
    }

    #[test]
    fn an_old_answer_is_forgotten() {
        let routing = Arc::new(Routing::new(MIRROR_BASE));
        both(&routing, "b.example", SMALL, ms(400), ms(20));
        let route = |at| routing.file_route_at("b.example", SMALL, at).0;
        assert_eq!(route(Instant::now()), Route::Mirror);
        assert_eq!(route(Instant::now() + DOWN_FOR + ms(1)), Route::Origin);
    }

    #[test]
    fn only_the_automatic_mode_compares() {
        let routing = Arc::new(Routing::new(MIRROR_BASE));
        routing.set_mode(DownloadSource::OriginOnly);
        both(&routing, "d.example", SMALL, ms(400), ms(20));
        assert_eq!(to_mirror(&routes(&routing, "d.example", SMALL, 8)), 0);
        routing.set_mode(DownloadSource::MirrorFirst);
        assert_eq!(to_mirror(&routes(&routing, "d.example", SMALL, 8)), 8);
        routing.set_mode(DownloadSource::Automatic);
        assert_eq!(to_mirror(&routes(&routing, "d.example", SMALL, 8)), 2);
    }
}
