//! Sending, serving and fetching screenshots. The outbox's shots are served
//! with its key while any wait and the launcher runs: every 10 seconds
//! friends.lapi.sh says which friends' keys may fetch which hash, and only
//! those get in. A friend's launcher fetches with a fresh key each time,
//! checks what came (mod.rs) and keeps the copy it made in the cache.

use std::collections::{HashMap, HashSet, VecDeque};
use std::path::PathBuf;
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use iroh::{Endpoint, EndpointAddr, EndpointId, SecretKey};
use tauri::{AppHandle, Emitter, Manager, Runtime};
use tokio::task::JoinHandle;

use super::outbox::Outbox;
use super::{
    KEEP_SECONDS, MAX_BYTES, Shot, ShotProblem, accept, hash_of, prepare, report_copy, sha256_hex,
    wire,
};
use crate::friends::{ChatMessage, Friends};
use crate::state::AppState;
use crate::storage::paths::InstanceId;
use crate::sync::lock;
use crate::tunnel::endpoint::{Reach, bind_for};

/// A screenshot arrived: `{ message }`; the interface asks for its picture.
pub const READY_EVENT: &str = "shots://ready";
/// How often the serving key is said again, and grants read.
const SERVE_EVERY: Duration = Duration::from_secs(10);
/// Asks for fresh grants that connections with unknown keys may cause within
/// [`EXTRA_WITHIN`]: friends.lapi.sh takes 60 from an account in five minutes,
/// and the launcher's own 30 must always fit.
const EXTRA_ASKS: usize = 20;
const EXTRA_WITHIN: Duration = Duration::from_secs(300);
/// Friends' connections served at once.
const MAX_CONNECTIONS: usize = 8;
/// A connection to the sender must be up within this.
const DIAL_DEADLINE: Duration = Duration::from_secs(20);
/// Shots waiting for their sender that are tried again, at most.
const MAX_WAITING: usize = 100;
/// Received copies kept in the cache, at most.
const MAX_RECEIVED: usize = 300;

/// What became of a fetch.
#[derive(Debug, Clone, Copy, PartialEq, Eq, serde::Serialize)]
#[serde(rename_all = "camelCase")]
pub enum Fetched {
    /// The picture is here: `shot_picture` gives it.
    Ready,
    /// Its sender's launcher is not reachable now; it is tried again, and
    /// `shots://ready` says when it came.
    Waiting,
}

struct Serving {
    key: EndpointId,
    endpoint: Endpoint,
    tasks: Vec<JoinHandle<()>>,
}

#[derive(Default)]
pub struct Shots {
    serving: tokio::sync::Mutex<Option<Serving>>,
    /// The friends' keys that may fetch, each with the hashes it may.
    grants: Arc<Mutex<HashMap<EndpointId, HashSet<String>>>>,
    /// Fetches going on now.
    fetching: Mutex<HashSet<i64>>,
    /// Shots whose sender was not reachable, tried again now and then.
    waiting: Mutex<HashSet<i64>>,
}

fn now() -> i64 {
    chrono::Utc::now().timestamp()
}

fn outbox<R: Runtime>(app: &AppHandle<R>) -> Option<Outbox> {
    let root = app.state::<AppState>().data_root()?;
    Some(Outbox::new(root.path().join("shots").join("outbox")))
}

fn received_dir<R: Runtime>(app: &AppHandle<R>) -> Option<PathBuf> {
    let root = app.state::<AppState>().data_root()?;
    Some(root.path().join("cache").join("shots"))
}

/// Where the copy of a shot is kept: a received one, or one this launcher
/// sent.
pub fn received<R: Runtime>(app: &AppHandle<R>, message: i64) -> Option<PathBuf> {
    (message > 0).then(|| received_dir(app).map(|d| d.join(format!("{message}.png"))))?
}

fn friends<R: Runtime>(app: &AppHandle<R>) -> Arc<Friends> {
    Arc::clone(&app.state::<Arc<Friends>>())
}

fn key_of(text: &str) -> Option<EndpointId> {
    let bytes: [u8; 32] = hash_of(text)?;
    EndpointId::from_bytes(&bytes).ok()
}

fn reach<R: Runtime>(app: &AppHandle<R>) -> Reach {
    let relays = iroh::RelayMode::custom(
        crate::worlds::relays::default_list()
            .into_iter()
            .map(|r| r.url),
    );
    // The player's choice for calls: only through the relay hides the
    // computer's address from friends here too.
    if app.state::<AppState>().settings().voice.relay_only {
        Reach::RelayOnly(relays)
    } else {
        Reach::Network(relays)
    }
}

fn addr_of(key: EndpointId) -> EndpointAddr {
    match crate::worlds::joining::relay_url() {
        Ok(url) => EndpointAddr::new(key).with_relay_url(url),
        Err(_) => EndpointAddr::new(key),
    }
}

impl Shots {
    /// Sends a screenshot from the gallery to a room: rebuilt, kept in the
    /// outbox, then its message; the outbox is served from then on.
    pub async fn send<R: Runtime>(
        &self,
        app: &AppHandle<R>,
        room: &str,
        instance: InstanceId,
        file: &str,
    ) -> Result<ChatMessage, ShotProblem> {
        if uuid::Uuid::parse_str(room).is_err() {
            return Err(ShotProblem::Invalid);
        }
        let shot = crate::gallery::shot(&app.state::<AppState>(), instance, file)
            .map_err(|_| ShotProblem::Invalid)?;
        let rebuilt = tokio::task::spawn_blocking(move || prepare(shot.file))
            .await
            .map_err(|_| ShotProblem::Server)??;
        let outbox = outbox(app).ok_or(ShotProblem::Server)?;
        let sha256 = sha256_hex(&rebuilt.png);
        outbox
            .keep(&sha256, &rebuilt.png, now())
            .map_err(|_| ShotProblem::Server)?;
        let key = outbox.key().map_err(|_| ShotProblem::Server)?;
        let shot = Shot {
            size: rebuilt.png.len() as u64,
            sha256: sha256.clone(),
            width: rebuilt.width,
            height: rebuilt.height,
            endpoint: hex::encode(key.public().as_bytes()),
        };
        let friends = friends(app);
        let message = match friends.send_shot(app, room, &shot).await {
            Ok(message) => message,
            Err(problem) => {
                outbox.unsent(&sha256);
                return Err(problem.into());
            }
        };
        let _ = outbox.sent(&sha256, message.id, friends.others_in(room));
        // Our own card shows the picture from the same cache as a friend's.
        if let Some(path) = received(app, message.id) {
            let _ = keep_received(&path, &rebuilt.png);
        }
        self.serve(app).await;
        Ok(message)
    }

    /// Serves the outbox's shots while any wait (and stops when none do).
    pub async fn serve<R: Runtime>(&self, app: &AppHandle<R>) {
        let mut serving = self.serving.lock().await;
        let Some(outbox) = outbox(app) else {
            return;
        };
        outbox.prune(now());
        if outbox.is_empty() || friends(app).me().is_none() {
            if let Some(old) = serving.take() {
                stop(old).await;
            }
            return;
        }
        let Ok(key) = outbox.key() else {
            return;
        };
        if serving.as_ref().is_some_and(|s| s.key == key.public()) {
            return;
        }
        if let Some(old) = serving.take() {
            stop(old).await;
        }
        let public = key.public();
        let Ok(endpoint) = bind_for(reach(app), Some(wire::ALPN), key).await else {
            return;
        };
        let accept = tokio::spawn(accept_loop(
            app.clone(),
            endpoint.clone(),
            Arc::clone(&self.grants),
        ));
        let heartbeat = tokio::spawn(heartbeat(app.clone(), public, Arc::clone(&self.grants)));
        *serving = Some(Serving {
            key: public,
            endpoint,
            tasks: vec![accept, heartbeat],
        });
    }

    /// A friend fetched a shot of ours: a shot everyone has stops being kept.
    pub async fn got<R: Runtime>(&self, app: &AppHandle<R>, message: i64, account: &str) {
        if let Some(outbox) = outbox(app) {
            outbox.got(message, account);
            if outbox.is_empty() {
                self.serve(app).await;
            }
        }
    }

    /// Fetches a friend's screenshot, unless its copy is here already.
    pub async fn fetch<R: Runtime>(
        &self,
        app: &AppHandle<R>,
        message: i64,
    ) -> Result<Fetched, ShotProblem> {
        let path = received(app, message).ok_or(ShotProblem::Invalid)?;
        if path.is_file() {
            return Ok(Fetched::Ready);
        }
        if !lock(&self.fetching).insert(message) {
            return Ok(Fetched::Waiting);
        }
        let result = self.fetch_now(app, message, path).await;
        lock(&self.fetching).remove(&message);
        let mut waiting = lock(&self.waiting);
        match result {
            Ok(Fetched::Waiting) => {
                if waiting.len() < MAX_WAITING {
                    waiting.insert(message);
                }
            }
            // The network or the server failed for a moment: a shot waited for
            // is tried again.
            Err(ShotProblem::Network | ShotProblem::Server | ShotProblem::TooMany) => {}
            _ => {
                waiting.remove(&message);
            }
        }
        result
    }

    async fn fetch_now<R: Runtime>(
        &self,
        app: &AppHandle<R>,
        message: i64,
        path: PathBuf,
    ) -> Result<Fetched, ShotProblem> {
        let endpoint = bind_for(reach(app), None, SecretKey::generate())
            .await
            .map_err(|_| ShotProblem::Network)?;
        let mine = hex::encode(endpoint.id().as_bytes());
        let friends = friends(app);
        let result = async {
            let Some((shot, _serving)) = friends.fetch_shot(app, message, &mine).await? else {
                return Err(ShotProblem::Expired);
            };
            let sender = key_of(&shot.endpoint).ok_or(ShotProblem::Server)?;
            let hash = hash_of(&shot.sha256).ok_or(ShotProblem::Server)?;
            let Ok(Ok(connection)) =
                tokio::time::timeout(DIAL_DEADLINE, endpoint.connect(addr_of(sender), wire::ALPN))
                    .await
            else {
                return Ok(Fetched::Waiting);
            };
            let asked = wire::ask(&connection, hash, shot.size).await;
            connection.close(0u32.into(), b"done");
            let bytes = match asked {
                Ok(Some(bytes)) => bytes,
                // Its sender no longer has it (seven days, or a new computer).
                Ok(None) => return Err(ShotProblem::Expired),
                Err(wire::Broken) => return Ok(Fetched::Waiting),
            };
            let rebuilt = tokio::task::spawn_blocking(move || accept(&bytes, &shot))
                .await
                .map_err(|_| ShotProblem::Server)??;
            keep_received(&path, &rebuilt.png).map_err(|_| ShotProblem::Server)?;
            let _ = friends.got_shot(app, message).await;
            let _ = app.emit(READY_EVENT, serde_json::json!({ "message": message }));
            Ok(Fetched::Ready)
        }
        .await;
        endpoint.close().await;
        result
    }

    /// Reports a shot to the owner: the report, then this launcher's copy of
    /// the picture, when it is here (the picture never reaches a server
    /// otherwise). The report stands even if the picture does not go.
    pub async fn report<R: Runtime>(
        &self,
        app: &AppHandle<R>,
        message: i64,
        reason: &str,
    ) -> Result<(), ShotProblem> {
        if message <= 0 {
            return Err(ShotProblem::Invalid);
        }
        let friends = friends(app);
        friends.report(app, message, reason).await?;
        let Some(path) = received(app, message).filter(|p| p.is_file()) else {
            return Ok(());
        };
        let copy = tokio::task::spawn_blocking(move || {
            let small = std::fs::metadata(&path).is_ok_and(|m| m.len() <= MAX_BYTES * 4);
            small
                .then(|| std::fs::read(&path).ok())
                .flatten()
                .and_then(report_copy)
        })
        .await
        .ok()
        .flatten();
        if let Some(copy) = copy {
            let _ = friends.report_picture(app, message, copy).await;
        }
        Ok(())
    }

    /// Every half minute: the outbox let go of what is old and served while
    /// any shot waits; shots whose sender was away are tried again; the
    /// cache of received copies kept small.
    pub async fn tick<R: Runtime>(&self, app: &AppHandle<R>) {
        self.serve(app).await;
        let waiting: Vec<i64> = lock(&self.waiting).iter().copied().collect();
        for message in waiting {
            let _ = self.fetch(app, message).await;
        }
        if let Some(dir) = received_dir(app) {
            prune_received(&dir, now());
        }
    }
}

async fn stop(serving: Serving) {
    for task in serving.tasks {
        task.abort();
    }
    serving.endpoint.close().await;
}

/// Says the serving key every [`SERVE_EVERY`] and keeps the grants.
async fn heartbeat<R: Runtime>(
    app: AppHandle<R>,
    key: EndpointId,
    grants: Arc<Mutex<HashMap<EndpointId, HashSet<String>>>>,
) {
    let text = hex::encode(key.as_bytes());
    loop {
        refresh(&app, &text, &grants).await;
        tokio::time::sleep(SERVE_EVERY).await;
    }
}

async fn refresh<R: Runtime>(
    app: &AppHandle<R>,
    key: &str,
    grants: &Mutex<HashMap<EndpointId, HashSet<String>>>,
) {
    let Ok(list) = friends(app).serve_shots(app, key).await else {
        return;
    };
    let mut fresh: HashMap<EndpointId, HashSet<String>> = HashMap::new();
    for (friend, sha) in list {
        if let Some(friend) = key_of(&friend) {
            fresh.entry(friend).or_default().insert(sha);
        }
    }
    *lock(grants) = fresh;
}

/// The asks unknown keys caused lately.
#[derive(Default)]
pub struct ExtraAsks(VecDeque<Instant>);

impl ExtraAsks {
    /// Whether one more may be made at `now`; counted when it may.
    pub fn take(&mut self, now: Instant) -> bool {
        while self
            .0
            .front()
            .is_some_and(|at| now.duration_since(*at) >= EXTRA_WITHIN)
        {
            self.0.pop_front();
        }
        let free = self.0.len() < EXTRA_ASKS;
        if free {
            self.0.push_back(now);
        }
        free
    }
}

async fn accept_loop<R: Runtime>(
    app: AppHandle<R>,
    endpoint: Endpoint,
    grants: Arc<Mutex<HashMap<EndpointId, HashSet<String>>>>,
) {
    let open = Arc::new(tokio::sync::Semaphore::new(MAX_CONNECTIONS));
    let key = hex::encode(endpoint.id().as_bytes());
    let extra = Arc::new(Mutex::new(ExtraAsks::default()));
    while let Some(incoming) = endpoint.accept().await {
        let Ok(permit) = Arc::clone(&open).try_acquire_owned() else {
            incoming.refuse();
            continue;
        };
        let (app, grants, key) = (app.clone(), Arc::clone(&grants), key.clone());
        let extra = Arc::clone(&extra);
        tokio::spawn(async move {
            let _permit = permit;
            let Ok(Ok(connection)) = tokio::time::timeout(DIAL_DEADLINE, incoming).await else {
                return;
            };
            let peer = connection.remote_id();
            if connection.alpn() != wire::ALPN {
                connection.close(1u32.into(), b"not a shot");
                return;
            }
            // A friend who asked a moment ago may not be in the last grants. Past
            // the bound it waits for the next regular ask, 10 seconds at most.
            if !lock(&grants).contains_key(&peer) && lock(&extra).take(Instant::now()) {
                refresh(&app, &key, &grants).await;
            }
            if !lock(&grants).contains_key(&peer) {
                connection.close(1u32.into(), b"not let in");
                return;
            }
            let Some(outbox) = outbox(&app) else {
                return;
            };
            wire::answer(connection, |hash| {
                let sha = hex::encode(hash);
                let allowed = lock(&grants).get(&peer).is_some_and(|s| s.contains(&sha));
                allowed.then(|| outbox.get(&sha)).flatten()
            })
            .await;
        });
    }
}

fn keep_received(path: &std::path::Path, png: &[u8]) -> std::io::Result<()> {
    if let Some(dir) = path.parent() {
        std::fs::create_dir_all(dir)?;
    }
    // A friend's picture: only this account reads it.
    crate::storage::atomic::write_private(path, png)
}

/// Lets go of received copies older than seven days and of the oldest past
/// [`MAX_RECEIVED`]: they are fetched again while their sender keeps them.
pub fn prune_received(dir: &std::path::Path, now: i64) {
    let Ok(entries) = std::fs::read_dir(dir) else {
        return;
    };
    let mut files: Vec<(i64, PathBuf)> = entries
        .flatten()
        .filter_map(|entry| {
            let modified = entry.metadata().ok()?.modified().ok()?;
            let at = modified
                .duration_since(std::time::UNIX_EPOCH)
                .ok()
                .and_then(|d| i64::try_from(d.as_secs()).ok())?;
            Some((at, entry.path()))
        })
        .collect();
    files.sort_by_key(|(at, _)| std::cmp::Reverse(*at));
    for (index, (at, path)) in files.iter().enumerate() {
        if index >= MAX_RECEIVED || *at + KEEP_SECONDS <= now {
            let _ = std::fs::remove_file(path);
        }
    }
}
