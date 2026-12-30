//! Whether the internet can be reached.
//!
//! The launcher works offline with what is installed; it only needs to know
//! when it is offline to keep downloads waiting and to say so, and when the
//! connection returns to check accounts and resume the queue. A probe asks a
//! Mojang metadata host and our update server for headers only (no body), either
//! answering is enough: every 30 seconds while
//! offline, every 5 minutes while online, and at once when something asks
//! (a download that failed for lack of network, or the user).
//!
//! This is also the one door every request leaves through ([`send`]): while the launcher
//! knows it is offline the door answers at once, since behind a router without internet
//! nothing refuses a connection and each request would wait half a minute; and a request
//! that got no answer has the connection looked at again, so an outage in the middle of
//! a download is noticed then. A new request needs nothing of its own for either.

use std::sync::atomic::{AtomicBool, AtomicU64, AtomicUsize, Ordering};
use std::sync::{Arc, LazyLock, Mutex};
use std::time::{Duration, Instant};

use tokio::sync::Notify;

use crate::error::{ErrorCode, LauncherError};
use crate::install::service::BoxFuture;
use crate::state::AppState;
use crate::state::dto::NetworkStatus;

/// Any answer from this host means the internet can be reached.
pub const PROBE_URL: &str = "https://piston-meta.mojang.com/mc/game/version_manifest_v2.json";
const WHILE_ONLINE: Duration = Duration::from_secs(5 * 60);
const WHILE_OFFLINE: Duration = Duration::from_secs(30);
/// The first looks once the launcher is offline, and again after each that was asked for:
/// Wi-Fi that joins a network answers a few seconds later, and a player who pressed "Try
/// again" in between would wait the whole [`WHILE_OFFLINE`].
const SOON_OFFLINE: [Duration; 4] = [
    Duration::from_secs(2),
    Duration::from_secs(4),
    Duration::from_secs(8),
    Duration::from_secs(16),
];
const PROBE_TIMEOUT: Duration = Duration::from_secs(10);
/// How long the usual two hosts have before the other ways to our servers are asked too,
/// which then have the rest of [`PROBE_TIMEOUT`]. Half of [`LOOK_AGAIN`], so that a look
/// before Play has time for their answer.
const OTHERS_AFTER: Duration = Duration::from_millis(1500);
/// How long something the player pressed waits for [`Monitor::look_again`].
pub const LOOK_AGAIN: Duration = Duration::from_secs(3);

/// A request that got no answer asks for a check at most this often: a server of ours that
/// is down, or a screen that asks again and again, must not make it a stream.
const DOUBT_EVERY: Duration = Duration::from_secs(10);

/// What [`Monitor`] last found, for the door ([`send`]), and the doubts the door has.
#[derive(Default)]
struct Door {
    offline: AtomicBool,
    doubt: Notify,
    /// Milliseconds after [`START`] of the last doubt, plus one; 0 before the first.
    doubted: AtomicU64,
}

static START: LazyLock<Instant> = LazyLock::new(Instant::now);
static DOOR: LazyLock<Arc<Door>> = LazyLock::new(Arc::default);

impl Door {
    /// Something got no answer: the connection is looked at again soon.
    fn doubts(&self) {
        let now = u64::try_from(START.elapsed().as_millis()).unwrap_or(u64::MAX - 1) + 1;
        let last = self.doubted.load(Ordering::Relaxed);
        let every = u64::try_from(DOUBT_EVERY.as_millis()).unwrap_or(u64::MAX);
        if last != 0 && now.saturating_sub(last) < every {
            return;
        }
        self.doubted.store(now, Ordering::Relaxed);
        self.doubt.notify_one();
    }

    async fn through<T>(
        &self,
        asked: impl Future<Output = Result<T, reqwest::Error>>,
    ) -> Result<T, NoAnswer> {
        if self.offline.load(Ordering::Relaxed) {
            self.doubts();
            return Err(NoAnswer(None));
        }
        asked.await.map_err(|error| {
            if !error.is_redirect() && !error.is_builder() {
                self.doubts();
            }
            NoAnswer(Some(error))
        })
    }
}

/// Why a request got no answer: the error of the transport, or none when the launcher is
/// offline and nobody was asked.
#[derive(Debug)]
pub struct NoAnswer(Option<reqwest::Error>);

impl NoAnswer {
    pub fn error(&self) -> Option<&reqwest::Error> {
        self.0.as_ref()
    }

    pub fn launcher_error(&self) -> LauncherError {
        match &self.0 {
            Some(error) => crate::net::map_transport_error(error),
            None => LauncherError::new(
                ErrorCode::NetworkError,
                "Couldn’t reach a download source. Check your internet connection and try again.",
            )
            .with_detail("transport", "offline"),
        }
    }

    /// Says in the console what the transport said; offline is said once, by the monitor.
    pub fn log(&self, service: &str) {
        if let Some(error) = &self.0 {
            crate::net::log_transport_failure(service, error);
        }
    }
}

impl std::fmt::Display for NoAnswer {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match &self.0 {
            Some(error) => error.fmt(f),
            None => f.write_str("offline"),
        }
    }
}

/// Sends a request, or answers at once while the launcher is offline. Everything the
/// launcher asks of a server goes through here, but for what finds the connection itself
/// (`every_request_goes_through_the_door` lists those).
pub async fn send(request: reqwest::RequestBuilder) -> Result<reqwest::Response, NoAnswer> {
    through(request.send()).await
}

/// As [`send`], for a request sent another way than by its builder.
pub async fn through<T>(
    asked: impl Future<Output = Result<T, reqwest::Error>>,
) -> Result<T, NoAnswer> {
    DOOR.through(asked).await
}

/// Whether the door is shut: the launcher knows it is offline.
pub fn offline() -> bool {
    DOOR.offline.load(Ordering::Relaxed)
}

/// One reachability check: `true` when the host answered at all.
pub type Probe = Box<dyn Fn() -> BoxFuture<'static, bool> + Send + Sync>;

pub struct Monitor {
    probe: Probe,
    wake: Notify,
    door: Arc<Door>,
    found: Mutex<Found>,
    /// Looks since the last that was asked for, while offline (see [`SOON_OFFLINE`]).
    unasked: AtomicUsize,
}

/// What the looks at the connection found; several can run at once.
#[derive(Default)]
struct Found {
    /// How many of them had an answer.
    answers: u64,
    /// The connection returned, and [`Monitor::check`] has not said so yet.
    returned: bool,
}

/// The production probe: a HEAD request to Mojang's metadata host and one to our update
/// server on the way in use, at once; either answering is enough. Each goes
/// through its own client, so the usual host allowlist, public-address resolver and proxy
/// settings apply. Mojang alone was not enough: where its host is slow or blocked, the
/// launcher counted itself offline at its first start and refused the mods catalog,
/// which answered. Nor are the two where a network blocks Mojang and the way in use as
/// well: when neither answers, every other way to our servers is asked before the
/// launcher counts itself offline, since offline no way is measured and it would stay so.
pub fn https_probe(mojang: crate::net::PublicClient, ours: crate::net::PublicClient) -> Probe {
    Box::new(move || {
        let mojang = mojang.clone();
        let ours = ours.clone();
        Box::pin(async move {
            let ours_url = format!(
                "{}{}",
                crate::routes::base(crate::routes::Service::Upd),
                crate::routes::PATH
            );
            let others = crate::routes::probe::ways()
                .into_iter()
                .map(|way| crate::routes::probe::list_url(way.as_deref()))
                .filter(|url| *url != ours_url)
                .map(|url| answers(ours.clone(), url, PROBE_TIMEOUT - OTHERS_AFTER))
                .collect();
            let first = answers(mojang, PROBE_URL.to_owned(), PROBE_TIMEOUT);
            // Our server is asked to the end even when Mojang answers first: no answer
            // on the way in use while the internet works asks the ways to be measured
            // so an idle launcher leaves a dead way within this check's period.
            let second = tauri::async_runtime::spawn(async move {
                let reached = answers(ours, ours_url, PROBE_TIMEOUT).await;
                if !reached {
                    crate::routes::probe::ask();
                }
                reached
            });
            let usual = vec![
                Box::pin(first) as BoxFuture<'static, bool>,
                Box::pin(async move { second.await.unwrap_or(false) }),
            ];
            reached(usual, others, OTHERS_AFTER).await
        })
    })
}

/// Whether any of `usual` answers, or any of `others`, which are asked once every one of
/// `usual` failed or `after` passed without an answer.
async fn reached<F>(usual: Vec<BoxFuture<'static, bool>>, others: Vec<F>, after: Duration) -> bool
where
    F: Future<Output = bool>,
{
    let usual = any(usual);
    tokio::pin!(usual);
    if let Ok(answered) = tokio::time::timeout(after, &mut usual).await {
        return answered || any(others).await;
    }
    let others = any(others);
    tokio::pin!(others);
    tokio::select! {
        answered = &mut usual => answered || others.await,
        answered = &mut others => answered || usual.await,
    }
}

/// Whether any of `asked` answers: true with the first that does.
async fn any<F: Future<Output = bool>>(asked: Vec<F>) -> bool {
    use futures_util::StreamExt as _;
    let mut asked: futures_util::stream::FuturesUnordered<F> = asked.into_iter().collect();
    while let Some(answered) = asked.next().await {
        if answered {
            return true;
        }
    }
    false
}

/// Whether `url` answered a HEAD request at all within `limit`.
async fn answers(client: crate::net::PublicClient, url: String, limit: Duration) -> bool {
    let Ok(url) = url::Url::parse(&url) else {
        return false;
    };
    let Ok(request) = client.head(&url) else {
        return false;
    };
    // Any HTTP status proves the network path works.
    matches!(tokio::time::timeout(limit, request.send()).await, Ok(Ok(_)))
}

impl Monitor {
    pub fn new(probe: Probe) -> Self {
        Self {
            probe,
            wake: Notify::new(),
            door: Arc::default(),
            found: Mutex::default(),
            unasked: AtomicUsize::new(0),
        }
    }

    /// The monitor of the running launcher: what it finds opens and shuts the door of
    /// every request ([`send`]). Tests share a process, so theirs keep to themselves.
    #[must_use]
    pub fn at_the_door(mut self) -> Self {
        self.door = Arc::clone(&DOOR);
        self
    }

    /// Before something that cannot be asked again, such as the sign-in of a game about
    /// to start: when the launcher thinks it is offline, looks once more for at most
    /// `wait`, since the connection may be back and the next check not due yet.
    pub async fn look_again(&self, state: &AppState, wait: Duration) {
        if state.network() != NetworkStatus::Offline {
            return;
        }
        let _ = tokio::time::timeout(wait, self.look(state)).await;
    }

    /// Looks at the connection now and records what it finds, for something that must know
    /// before it goes on. What waits for the return is woken by the loop, which
    /// [`Self::check`]s after it.
    pub async fn look(&self, state: &AppState) {
        self.probe_once(state).await;
        self.check_soon();
    }

    /// Checks again now instead of at the next interval.
    pub fn check_soon(&self) {
        self.wake.notify_one();
    }

    /// Probes once, records the result and reports whether the connection has
    /// returned since the last check (it was offline before).
    pub async fn check(&self, state: &AppState) -> bool {
        self.probe_once(state).await;
        std::mem::take(&mut crate::sync::lock(&self.found).returned)
    }

    async fn probe_once(&self, state: &AppState) {
        let before = crate::sync::lock(&self.found).answers;
        let reached = (self.probe)().await;
        // Held to the end: two looks that end together must not both announce a return.
        let mut found = crate::sync::lock(&self.found);
        if reached {
            found.answers += 1;
        } else if found.answers != before {
            // Another look had an answer while this one waited for its own, begun before
            // the connection returned.
            return;
        }
        // Before the change is announced: a screen that asks again on the return must find
        // the door open.
        self.door.offline.store(!reached, Ordering::Relaxed);
        let status = if reached {
            NetworkStatus::Online
        } else {
            NetworkStatus::Offline
        };
        let before = state.network();
        if before == status {
            return;
        }
        found.returned = reached && before == NetworkStatus::Offline;
        state.set_network(status);
        let console = state.console();
        if !reached {
            console.warn(
                "No internet connection: installed versions still start; downloads wait in \
                 the queue",
            );
        } else if found.returned {
            console.info("The internet connection is back");
            // What failed on the way out was the connection, not the servers asked.
            crate::mirror::shared().forget_failures();
            // The ways to our servers are measured at once, not at the next look
            // of their loop (up to a minute later in the outage drill).
            crate::routes::probe::ask();
        }
    }

    /// Waits until the next check is due for `status`, or until asked.
    pub async fn next(&self, status: NetworkStatus) {
        let wait = if status == NetworkStatus::Offline {
            let look = self.unasked.fetch_add(1, Ordering::Relaxed);
            SOON_OFFLINE.get(look).copied().unwrap_or(WHILE_OFFLINE)
        } else {
            self.unasked.store(0, Ordering::Relaxed);
            WHILE_ONLINE
        };
        tokio::select! {
            () = tokio::time::sleep(wait) => return,
            () = self.wake.notified() => {}
            () = self.door.doubt.notified() => {}
        }
        self.unasked.store(0, Ordering::Relaxed);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::storage::paths::DataRoot;
    use crate::validation::MemoryPolicy;

    /// Offline nobody is asked and the answer comes at once; the door opens with the
    /// monitor's next look, which a refused request asks for.
    #[tokio::test]
    async fn the_door_answers_at_once_while_offline() {
        let dir = tempfile::tempdir().unwrap();
        let state = AppState::initialize(
            DataRoot::new(dir.path().to_path_buf()),
            "test",
            MemoryPolicy::from_physical_bytes(16 << 30),
            Box::new(crate::state::NoopSink),
        );
        let up = Arc::new(AtomicBool::new(false));
        let probe_up = Arc::clone(&up);
        let monitor = Monitor::new(Box::new(move || {
            let up = probe_up.load(Ordering::Relaxed);
            Box::pin(async move { up })
        }));
        let asked = AtomicBool::new(false);
        let ask = || async {
            asked.store(true, Ordering::Relaxed);
            Ok(())
        };
        monitor.check(&state).await;
        let refused = monitor.door.through(ask()).await.unwrap_err();
        assert!(refused.error().is_none() && !asked.load(Ordering::Relaxed));
        assert_eq!(refused.launcher_error().code, ErrorCode::NetworkError);
        // The refusal asked for a look: due now, not in half a minute.
        tokio::time::timeout(Duration::from_secs(1), monitor.next(NetworkStatus::Offline))
            .await
            .unwrap();
        up.store(true, Ordering::Relaxed);
        assert!(monitor.check(&state).await);
        monitor.door.through(ask()).await.unwrap();
        assert!(asked.load(Ordering::Relaxed));
    }

    /// Offline the next looks come soon, then every half a minute; one that was asked for
    /// brings the soon ones back.
    #[tokio::test(start_paused = true)]
    async fn offline_the_first_looks_come_soon() {
        let monitor = Monitor::new(Box::new(|| Box::pin(async { false })));
        let waited = async || {
            let began = tokio::time::Instant::now();
            monitor.next(NetworkStatus::Offline).await;
            began.elapsed().as_secs()
        };
        for seconds in [2, 4, 8, 16, 30, 30] {
            assert_eq!(waited().await, seconds);
        }
        monitor.check_soon();
        for seconds in [0, 2, 4] {
            assert_eq!(waited().await, seconds);
        }
        // The internet came and went.
        monitor.check_soon();
        monitor.next(NetworkStatus::Online).await;
        assert_eq!(waited().await, 2);
    }

    /// Before a start the connection is looked at once more, and no longer than asked.
    #[tokio::test]
    async fn a_start_looks_once_more_and_not_for_long() {
        let dir = tempfile::tempdir().unwrap();
        let state = AppState::initialize(
            DataRoot::new(dir.path().to_path_buf()),
            "test",
            MemoryPolicy::from_physical_bytes(16 << 30),
            Box::new(crate::state::NoopSink),
        );
        state.set_network(NetworkStatus::Offline);
        let silent = Monitor::new(Box::new(|| Box::pin(std::future::pending())));
        let began = Instant::now();
        silent.look_again(&state, Duration::from_millis(50)).await;
        assert!(began.elapsed() < Duration::from_secs(5));
        assert_eq!(state.network(), NetworkStatus::Offline);
        // Its one look is enough: the loop, which then checks at once, says that the
        // connection returned to what waits for it.
        let back = Monitor::new(Box::new(|| Box::pin(async { true })));
        back.look_again(&state, Duration::from_secs(5)).await;
        assert_eq!(state.network(), NetworkStatus::Online);
        tokio::time::timeout(Duration::from_secs(1), back.next(NetworkStatus::Online))
            .await
            .unwrap();
        assert!(back.check(&state).await);
        assert!(!back.check(&state).await);
    }

    /// A look begun before the connection returned ends without an answer after another
    /// had one: the launcher stays online.
    #[tokio::test]
    async fn a_late_silence_does_not_undo_an_answer() {
        let dir = tempfile::tempdir().unwrap();
        let state = AppState::initialize(
            DataRoot::new(dir.path().to_path_buf()),
            "test",
            MemoryPolicy::from_physical_bytes(16 << 30),
            Box::new(crate::state::NoopSink),
        );
        state.set_network(NetworkStatus::Offline);
        let looks = AtomicU64::new(0);
        let answered = Arc::new(Notify::new());
        let late = Arc::clone(&answered);
        let monitor = Monitor::new(Box::new(move || {
            let first = looks.fetch_add(1, Ordering::Relaxed) == 0;
            let late = Arc::clone(&late);
            Box::pin(async move {
                if first {
                    late.notified().await;
                }
                !first
            })
        }));
        let (returned, ()) = tokio::join!(monitor.check(&state), async {
            monitor.look(&state).await;
            answered.notify_one();
        });
        assert!(returned);
        assert_eq!(state.network(), NetworkStatus::Online);
        assert!(!monitor.door.offline.load(Ordering::Relaxed));
    }

    /// Where Mojang and the way in use are both blocked, another way to our servers shows
    /// that the internet is there; it is asked only when those two do not answer.
    #[tokio::test(start_paused = true)]
    async fn the_other_ways_are_asked_before_offline() {
        fn after(seconds: u64, answer: bool) -> BoxFuture<'static, bool> {
            Box::pin(async move {
                tokio::time::sleep(Duration::from_secs(seconds)).await;
                answer
            })
        }
        let asked = Arc::new(AtomicBool::new(false));
        let notes = Arc::clone(&asked);
        let other = async move {
            notes.store(true, Ordering::Relaxed);
            true
        };
        let wait = OTHERS_AFTER;
        assert!(reached(vec![after(0, false), after(1, true)], vec![other], wait).await);
        assert!(!asked.load(Ordering::Relaxed));
        let began = tokio::time::Instant::now();
        assert!(
            reached(
                vec![after(0, false), after(0, false)],
                vec![after(1, true)],
                wait
            )
            .await
        );
        assert!(began.elapsed() < wait);
        let began = tokio::time::Instant::now();
        assert!(
            reached(
                vec![after(10, false)],
                vec![after(9, false), after(1, true)],
                wait
            )
            .await
        );
        // In time for a start of the game, which waits no longer.
        assert!(began.elapsed() < LOOK_AGAIN);
        assert!(reached(vec![after(9, true)], vec![after(1, false)], wait).await);
        assert!(!reached(vec![after(10, false)], vec![after(10, false)], wait).await);
        assert!(
            !reached(
                vec![after(1, false)],
                Vec::<BoxFuture<'static, bool>>::new(),
                wait
            )
            .await
        );
    }

    /// Every request of the launcher's own HTTP clients goes through [`send`], so a new
    /// one neither hangs offline nor needs a check of its own.
    #[test]
    fn every_request_goes_through_the_door() {
        /// What finds the connection, or has a wait of its own of a second or two.
        const PAST: &[&str] = &[
            // The door itself.
            "connectivity.rs",
            // The signed list of the ways to our servers, and measuring those ways.
            "net.rs",
            "routes/probe.rs",
            // How near a relay is, and the phone lab's tunnel: a short wait of their own.
            "worlds/relays.rs",
            "lab_tunnel.rs",
        ];
        fn walk(dir: &std::path::Path, found: &mut Vec<std::path::PathBuf>) {
            for entry in std::fs::read_dir(dir).unwrap() {
                let path = entry.unwrap().path();
                if path.is_dir() {
                    walk(&path, found);
                } else if path.extension().is_some_and(|e| e == "rs") {
                    found.push(path);
                }
            }
        }
        let src = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("src");
        let mut files = Vec::new();
        walk(&src, &mut files);
        assert!(files.len() > 100);
        let mut past = Vec::new();
        let mut live = Vec::new();
        for file in files {
            let name = file
                .strip_prefix(&src)
                .unwrap()
                .to_string_lossy()
                .replace('\\', "/");
            if PAST.contains(&name.as_str()) || name.contains("test") {
                continue;
            }
            let text = std::fs::read_to_string(&file).unwrap();
            let code = text.split("#[cfg(test)]\nmod tests").next().unwrap();
            // A sender of a channel takes a value; a request's `send` takes nothing.
            // A request built before is executed; `self.execute` is a method of ours.
            let solid: String = code.split_whitespace().collect();
            let executed = solid
                .match_indices(".execute(")
                .map(|(at, _)| &solid[..at])
                .any(|before| {
                    !before.ends_with("self") && !before.ends_with("through(self.pool_client()")
                });
            if code.contains(".send()") || executed {
                past.push(name.clone());
            }
            if code.contains("connect_async") {
                live.push(name);
            }
        }
        // A live connection asks for its token first, through the door.
        live.sort();
        assert_eq!(live, ["friends.rs", "worlds/service.rs"]);
        assert!(past.is_empty(), "use connectivity::send in: {past:?}");
    }

    #[tokio::test]
    async fn status_follows_the_probe_and_reports_reconnection_once() {
        let dir = tempfile::tempdir().unwrap();
        let state = AppState::initialize(
            DataRoot::new(dir.path().to_path_buf()),
            "test",
            MemoryPolicy::from_physical_bytes(16 << 30),
            Box::new(crate::state::NoopSink),
        );
        let up = Arc::new(AtomicBool::new(false));
        let flag = Arc::clone(&up);
        let monitor = Monitor::new(Box::new(move || {
            let reachable = flag.load(Ordering::SeqCst);
            Box::pin(async move { reachable })
        }));
        assert_eq!(state.network(), NetworkStatus::Unknown);
        assert!(!monitor.check(&state).await);
        assert_eq!(state.network(), NetworkStatus::Offline);
        assert!(!monitor.check(&state).await, "still offline");
        up.store(true, Ordering::SeqCst);
        assert!(monitor.check(&state).await, "back online");
        assert_eq!(state.network(), NetworkStatus::Online);
        assert!(!monitor.check(&state).await, "no second reconnection");
        // Starting online is not a reconnection.
        let fresh = Monitor::new(Box::new(|| Box::pin(async { true })));
        let dir = tempfile::tempdir().unwrap();
        let other = AppState::initialize(
            DataRoot::new(dir.path().to_path_buf()),
            "test",
            MemoryPolicy::from_physical_bytes(16 << 30),
            Box::new(crate::state::NoopSink),
        );
        assert!(!fresh.check(&other).await);
        assert_eq!(other.network(), NetworkStatus::Online);
    }
}
