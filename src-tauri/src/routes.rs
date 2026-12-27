//! The ways to our servers (`shared/routes.md`): Cloudflare first, and
//! the edges, machines of our own a player reaches where Cloudflare is slow or
//! cut.
//!
//! The launcher is built with `shared/routes.json`. CI signs newer copies with
//! the update key; the launcher asks `upd` for one with the update check, takes
//! it only when the signature verifies, the trusted comment names the kind
//! `routes` and the list's serial, the serial is higher than the one it has and
//! the list has not expired, and keeps it in [`KEPT`]. An expired or damaged
//! copy means the built-in list again.
//!
//! A list names edges by id and services only: every host is built here, as
//! `<service>.<id>.lapi.sh`, and never taken from the list. The way in use is
//! Cloudflare until [`probe::measure_and_choose`] finds an edge that works
//! better, or the player picks one in Settings → Network ([`pick`]).

use std::io::Read as _;
use std::sync::RwLock;

use base64::Engine as _;
use serde::{Deserialize, Serialize};

use crate::download::resolve_managed_path;
use crate::net::{PublicClient, SourcePolicy};
use crate::storage::paths::DataRoot;

pub mod probe;

/// What every list's signature names.
const KIND: &str = "routes";
/// Its address on the update server, and where it is kept.
pub const PATH: &str = "/v1/routes.json";
const KEPT: &str = "shared/routes.json";
/// Bounds, the same as the server's.
const MAX_BYTES: u64 = 16 * 1024;
const MAX_EDGES: usize = 16;
const MAX_VALID_SECONDS: u64 = 120 * 24 * 60 * 60;
const DOMAIN: &str = "lapi.sh";
/// Names under the domain an edge's id never takes, besides the services.
const RESERVED: &[&str] = &["relay", "cache", "www", "dev", "admin", "edge"];

/// A service of ours an edge may pass.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum Service {
    Crash,
    Mirror,
    Upd,
    Oauth,
    Friends,
    Skins,
    Mods,
    Feed,
    Worlds,
    Servers,
    Reviews,
    Stats,
    Earn,
    Monitor,
}

impl Service {
    pub const ALL: [Self; 14] = [
        Self::Crash,
        Self::Mirror,
        Self::Upd,
        Self::Oauth,
        Self::Friends,
        Self::Skins,
        Self::Mods,
        Self::Feed,
        Self::Worlds,
        Self::Servers,
        Self::Reviews,
        Self::Stats,
        Self::Earn,
        Self::Monitor,
    ];

    /// The name before the domain.
    pub fn name(self) -> &'static str {
        match self {
            Self::Crash => "crash",
            Self::Mirror => "mirror",
            Self::Upd => "upd",
            Self::Oauth => "oauth",
            Self::Friends => "friends",
            Self::Skins => "skins",
            Self::Mods => "mods",
            Self::Feed => "feed",
            Self::Worlds => "worlds",
            Self::Servers => "servers",
            Self::Reviews => "reviews",
            Self::Stats => "stats",
            Self::Earn => "earn",
            Self::Monitor => "monitor",
        }
    }

    fn from_name(name: &str) -> Option<Self> {
        Self::ALL.into_iter().find(|s| s.name() == name)
    }
}

/// An edge as the list gives it.
#[derive(Debug, Clone, PartialEq, Eq, Deserialize)]
#[serde(deny_unknown_fields)]
struct EdgeData {
    id: String,
    label: String,
    services: Vec<String>,
}

/// `shared/routes.json`, and the fields a signed copy adds.
#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
struct ListData {
    #[serde(default)]
    kind: Option<String>,
    #[serde(default)]
    serial: u64,
    #[serde(default)]
    expires: Option<u64>,
    edges: Vec<EdgeData>,
}

#[derive(Debug, Deserialize)]
struct Envelope {
    list: String,
    signature: String,
}

/// A checked edge.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Edge {
    pub id: String,
    /// The key of its name in Settings (`europe`, `asia`).
    pub label: String,
    pub services: Vec<Service>,
}

/// A checked list.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct List {
    /// 0 for the list the launcher was built with.
    pub serial: u64,
    /// `None` for the list the launcher was built with.
    pub expires: Option<u64>,
    pub edges: Vec<Edge>,
}

fn letters(text: &str, min: usize, max: usize) -> bool {
    (min..=max).contains(&text.len()) && text.bytes().all(|b| b.is_ascii_lowercase())
}

/// An edge's id: a short word, not a name the domain already uses.
pub fn id_ok(id: &str) -> bool {
    letters(id, 2, 8)
        && !RESERVED.contains(&id)
        && DOMAIN.split('.').next() != Some(id)
        && Service::from_name(id).is_none()
}

impl ListData {
    /// The list when every field is within bounds.
    fn check(self) -> Option<List> {
        if self.edges.len() > MAX_EDGES {
            return None;
        }
        let mut edges: Vec<Edge> = Vec::with_capacity(self.edges.len());
        for edge in self.edges {
            if !id_ok(&edge.id)
                || !letters(&edge.label, 2, 16)
                || edges.iter().any(|e| e.id == edge.id)
                || edge.services.is_empty()
                || edge.services.len() > Service::ALL.len()
            {
                return None;
            }
            let mut services = Vec::with_capacity(edge.services.len());
            for name in &edge.services {
                let service = Service::from_name(name)?;
                if services.contains(&service) {
                    return None;
                }
                services.push(service);
            }
            edges.push(Edge {
                id: edge.id,
                label: edge.label,
                services,
            });
        }
        Some(List {
            serial: self.serial,
            expires: self.expires,
            edges,
        })
    }
}

/// The list the launcher was built with.
pub fn built_in() -> List {
    serde_json::from_str::<ListData>(include_str!("../../shared/routes.json"))
        .ok()
        .and_then(|data| {
            (data.kind.is_none() && data.serial == 0 && data.expires.is_none())
                .then(|| data.check())
                .flatten()
        })
        .unwrap_or(List {
            serial: 0,
            expires: None,
            edges: Vec::new(),
        })
}

/// The list in `bytes` when its signature verifies with `public_key` (Tauri's
/// base64 form), the trusted comment names this kind and the list's serial,
/// and the list holds at `now` (seconds).
pub fn verify(public_key: &str, bytes: &[u8], now: u64) -> Option<List> {
    if bytes.len() as u64 > MAX_BYTES {
        return None;
    }
    let envelope: Envelope = serde_json::from_slice(bytes).ok()?;
    let b64 = |s: &str| {
        base64::engine::general_purpose::STANDARD
            .decode(s.trim())
            .ok()
            .and_then(|b| String::from_utf8(b).ok())
    };
    let key = minisign_verify::PublicKey::decode(&b64(public_key)?).ok()?;
    let signature = minisign_verify::Signature::decode(&b64(&envelope.signature)?).ok()?;
    key.verify(envelope.list.as_bytes(), &signature, false)
        .ok()?;
    let data: ListData = serde_json::from_str(&envelope.list).ok()?;
    let field = |name: &str| {
        signature
            .trusted_comment()
            .split('\t')
            .find_map(|f| f.strip_prefix(name))
    };
    let expires = data.expires?;
    let named = data.kind.as_deref() == Some(KIND)
        && field("kind:") == Some(KIND)
        && field("serial:") == Some(data.serial.to_string().as_str());
    let holds = data.serial > 0
        && expires > data.serial
        && expires - data.serial <= MAX_VALID_SECONDS
        && expires > now;
    if !(named && holds) {
        return None;
    }
    data.check()
}

/// The way the player picked in Settings → Network: the launcher's own
/// choice, Cloudflare, or an edge of the list by id. Kept in the settings as
/// [`Pick::name`].
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub enum Pick {
    #[default]
    Automatic,
    Cloudflare,
    Edge(String),
}

impl Pick {
    pub const AUTOMATIC: &str = "automatic";
    pub const CLOUDFLARE: &str = "cloudflare";

    /// `automatic`, `cloudflare` or an edge's id; `None` for anything else.
    /// Neither word can be an id: ids have at most 8 letters.
    pub fn parse(text: &str) -> Option<Self> {
        match text {
            Self::AUTOMATIC => Some(Self::Automatic),
            Self::CLOUDFLARE => Some(Self::Cloudflare),
            id if id_ok(id) => Some(Self::Edge(id.to_owned())),
            _ => None,
        }
    }

    pub fn name(&self) -> &str {
        match self {
            Self::Automatic => Self::AUTOMATIC,
            Self::Cloudflare => Self::CLOUDFLARE,
            Self::Edge(id) => id,
        }
    }
}

/// Why the way in use is the one in use, for the line in Settings.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum Why {
    /// Cloudflare: the ways have not been measured yet.
    #[default]
    NotMeasured,
    /// The way measured at an earlier start, until it is measured again.
    Kept,
    /// Cloudflare brought the probe and no edge was twice as fast.
    CloudflareWorks,
    /// Cloudflare did not bring the probe; the fastest edge did.
    CloudflareFailed,
    /// An edge brought it at least twice as fast as Cloudflare.
    EdgeFaster,
    /// No way brought it: the way in use stays.
    NothingAnswered,
    /// The list names no edge: Cloudflare.
    NoEdges,
    /// The player's pick.
    Picked,
    /// The player picked an edge the list no longer names: the launcher
    /// chooses as with [`Pick::Automatic`].
    PickedUnlisted,
}

/// An edge as Settings shows it.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct EdgeView {
    pub id: String,
    /// The key of its name in the interface's catalog.
    pub label: String,
}

/// The ways and the one in use, as Settings shows them.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct RouteView {
    /// The edge in use, `None` for Cloudflare.
    pub current: Option<String>,
    pub why: Why,
    pub edges: Vec<EdgeView>,
}

/// The lists in use: the newest that holds, and the way chosen.
struct State {
    list: List,
    /// The edge in use, `None` for Cloudflare.
    current: Option<String>,
    /// The player's pick.
    pick: Pick,
    why: Why,
}

impl State {
    fn host(&self, service: Service) -> String {
        let edge = self.current.as_ref().and_then(|id| {
            self.list
                .edges
                .iter()
                .find(|e| &e.id == id && e.services.contains(&service))
        });
        match edge {
            Some(edge) => format!("{}.{}.{DOMAIN}", service.name(), edge.id),
            None => format!("{}.{DOMAIN}", service.name()),
        }
    }

    fn allows(&self, service: Service, host: &str) -> bool {
        let Some(rest) = host
            .strip_prefix(service.name())
            .and_then(|r| r.strip_prefix('.'))
        else {
            return false;
        };
        if rest == DOMAIN {
            return true;
        }
        let Some(id) = rest.strip_suffix(DOMAIN).and_then(|r| r.strip_suffix('.')) else {
            return false;
        };
        self.list
            .edges
            .iter()
            .any(|e| e.id == id && e.services.contains(&service))
    }

    fn on_way(&self, service: Service, url: &url::Url) -> url::Url {
        let cloudflare = format!("{}.{DOMAIN}", service.name());
        let host = self.host(service);
        let mut moved = url.clone();
        if url.host_str() == Some(cloudflare.as_str())
            && host != cloudflare
            && moved.set_host(Some(&host)).is_ok()
        {
            return moved;
        }
        url.clone()
    }

    fn rerouted(&self, url: &url::Url) -> Option<url::Url> {
        let rest = url.host_str()?.strip_suffix(DOMAIN)?.strip_suffix('.')?;
        let (name, edge) = match rest.split_once('.') {
            Some((name, id)) => (name, Some(id)),
            None => (rest, None),
        };
        let service = Service::from_name(name)?;
        if edge.is_some_and(|id| !id_ok(id)) {
            return None;
        }
        let mut cloudflare = url.clone();
        cloudflare
            .set_host(Some(&format!("{}.{DOMAIN}", service.name())))
            .ok()?;
        Some(self.on_way(service, &cloudflare))
    }

    fn cache_url(&self, copy: &url::Url) -> Option<url::Url> {
        let id = self.current.as_ref()?;
        let host = copy.host_str()?;
        // A service of ours, or the catalog's files, which every edge's cache
        // keeps (and only for 10 minutes, so a block reaches it) without
        // passing files-mods as a service.
        let ours = host == crate::mods::FILES_HOST
            || host
                .strip_suffix(DOMAIN)
                .and_then(|r| r.strip_suffix('.'))
                .is_some_and(|name| Service::from_name(name).is_some());
        if copy.scheme() != "https"
            || copy.port().is_some()
            || !copy.username().is_empty()
            || copy.password().is_some()
            || copy.query().is_some()
            || copy.fragment().is_some()
            || !ours
        {
            return None;
        }
        url::Url::parse(&format!(
            "https://cache.{id}.{DOMAIN}/{host}{}",
            copy.path()
        ))
        .ok()
    }

    fn is_edge_host(&self, host: &str) -> bool {
        let Some((name, id)) = host
            .strip_suffix(DOMAIN)
            .and_then(|r| r.strip_suffix('.'))
            .and_then(|r| r.split_once('.'))
        else {
            return false;
        };
        self.list
            .edges
            .iter()
            .any(|e| e.id == id && (name == "cache" || e.services.iter().any(|s| s.name() == name)))
    }

    /// Takes `list` when it is newer than the one in use; a chosen edge it
    /// no longer names goes back to Cloudflare.
    fn take(&mut self, list: List) -> bool {
        if list.serial <= self.list.serial {
            return false;
        }
        self.list = list;
        self.forget_unlisted();
        true
    }

    /// A chosen edge the list no longer names goes back to Cloudflare; the
    /// player's pick holds again when the list names it.
    fn forget_unlisted(&mut self) {
        if let Some(id) = &self.current
            && !self.list.edges.iter().any(|e| &e.id == id)
        {
            self.current = None;
            self.why = Why::NotMeasured;
        }
        self.apply_pick();
    }

    fn listed(&self, id: &str) -> bool {
        self.list.edges.iter().any(|e| e.id == id)
    }

    /// The way the player's pick sets, when it sets one.
    fn pinned(&self) -> Option<Option<String>> {
        match &self.pick {
            Pick::Automatic => None,
            Pick::Cloudflare => Some(None),
            Pick::Edge(id) => self.listed(id).then(|| Some(id.clone())),
        }
    }

    fn apply_pick(&mut self) {
        if let Some(way) = self.pinned() {
            self.current = way;
            self.why = Why::Picked;
        } else if matches!(self.pick, Pick::Edge(_)) {
            self.why = Why::PickedUnlisted;
        } else if matches!(self.why, Why::Picked | Why::PickedUnlisted) {
            self.why = if self.current.is_some() {
                Why::Kept
            } else {
                Why::NotMeasured
            };
        }
    }

    /// Takes the player's pick; true when the launcher should measure the
    /// ways, as it chooses itself again.
    fn set_pick(&mut self, pick: Pick) -> bool {
        if pick == self.pick {
            return false;
        }
        let before = self.pinned().is_some();
        self.pick = pick;
        self.apply_pick();
        before && self.pinned().is_none()
    }

    /// The way the launcher chose itself, unless the player's pick holds.
    fn chosen(&mut self, id: Option<&str>, why: Why) -> bool {
        if self.pinned().is_some() {
            return false;
        }
        if !self.choose(id) {
            return false;
        }
        self.why = if matches!(self.pick, Pick::Edge(_)) {
            Why::PickedUnlisted
        } else {
            why
        };
        true
    }

    fn view(&self) -> RouteView {
        RouteView {
            current: self.current.clone(),
            why: self.why,
            edges: self
                .list
                .edges
                .iter()
                .map(|e| EdgeView {
                    id: e.id.clone(),
                    label: e.label.clone(),
                })
                .collect(),
        }
    }

    fn expire(&mut self, now: u64) {
        if self.list.expires.is_some_and(|e| e <= now) {
            self.list = built_in();
            self.forget_unlisted();
        }
    }

    fn choose(&mut self, id: Option<&str>) -> bool {
        match id {
            None => self.current = None,
            Some(id) if self.list.edges.iter().any(|e| e.id == id) => {
                self.current = Some(id.to_owned());
            }
            Some(_) => return false,
        }
        true
    }
}

static STATE: RwLock<Option<State>> = RwLock::new(None);

impl State {
    fn new(list: List) -> Self {
        Self {
            list,
            current: None,
            pick: Pick::Automatic,
            why: Why::NotMeasured,
        }
    }
}

fn with<T>(f: impl FnOnce(&State) -> T) -> T {
    {
        let guard = STATE.read().unwrap_or_else(|e| e.into_inner());
        if let Some(state) = guard.as_ref() {
            return f(state);
        }
    }
    let mut guard = STATE.write().unwrap_or_else(|e| e.into_inner());
    let state = guard.get_or_insert_with(|| State::new(built_in()));
    f(state)
}

/// Called after the way in use, its reason or the list changed.
static ON_CHANGE: std::sync::OnceLock<Box<dyn Fn() + Send + Sync>> = std::sync::OnceLock::new();

/// Calls `f` whenever what [`view`] shows changes; once per run.
pub fn on_change(f: impl Fn() + Send + Sync + 'static) {
    let _ = ON_CHANGE.set(Box::new(f));
}

fn with_mut<T>(f: impl FnOnce(&mut State) -> T) -> T {
    let (result, changed) = {
        let mut guard = STATE.write().unwrap_or_else(|e| e.into_inner());
        let state = guard.get_or_insert_with(|| State::new(built_in()));
        let before = state.view();
        let result = f(state);
        (result, state.view() != before)
    };
    // Outside the lock: the hook reads the view.
    if changed && let Some(hook) = ON_CHANGE.get() {
        hook();
    }
    result
}

fn use_list(list: List) -> bool {
    with_mut(|state| state.take(list))
}

/// Goes back to the built-in list when the one in use has expired at `now`.
pub fn expire(now: u64) {
    with_mut(|state| state.expire(now));
}

/// The edges of the list in use.
pub fn edges() -> Vec<Edge> {
    with(|state| state.list.edges.clone())
}

/// The edge in use, `None` for Cloudflare.
pub fn current() -> Option<String> {
    with(|state| state.current.clone())
}

/// Uses the edge `id`, or Cloudflare for `None`, the launcher's own choice
/// for `why`. False, and nothing changes, for an edge the list does not name
/// and while the player's pick holds.
pub fn choose(id: Option<&str>, why: Why) -> bool {
    with_mut(|state| state.chosen(id, why))
}

/// Notes why the way in use stays, unless the player's pick holds.
pub fn stays(why: Why) {
    with_mut(|state| {
        if state.pinned().is_none() && !matches!(state.pick, Pick::Edge(_)) {
            state.why = why;
        }
    });
}

/// Whether the player's pick sets the way: then nothing is measured.
pub fn pinned() -> bool {
    with(|state| state.pinned().is_some())
}

/// Takes the player's pick from Settings → Network. True when the launcher
/// chooses itself again and should measure the ways.
pub fn pick(pick: Pick) -> bool {
    with_mut(|state| state.set_pick(pick))
}

/// The ways and the one in use, for Settings.
pub fn view() -> RouteView {
    with(State::view)
}

/// Safe label of the route currently in use (`"cloudflare"` or the active edge id).
pub fn active_way() -> String {
    with(|state| state.current.as_deref().unwrap_or("cloudflare").to_owned())
}

/// The host of `service` on the way in use: the edge's name when the edge
/// passes it, otherwise Cloudflare's.
pub fn host(service: Service) -> String {
    with(|state| state.host(service))
}

/// `https://<host>` of `service` on the way in use.
pub fn base(service: Service) -> String {
    format!("https://{}", host(service))
}

/// `url` on the way in use: a URL on `service`'s Cloudflare name moves to
/// the edge in use when that edge passes `service`; anything else stays.
pub fn on_way(service: Service, url: &url::Url) -> url::Url {
    with(|state| state.on_way(service, url))
}

/// `https://` and the service's own name, past any edge.
pub fn own_base(service: Service) -> String {
    format!("https://{}.{DOMAIN}", service.name())
}

/// `url` on the way in use when it names one of our services on Cloudflare's name or
/// an edge's (`<service>.lapi.sh`, `<service>.<id>.lapi.sh`); `None` for any other
/// address. A request that timed out on one way is asked again this way, after the
/// measurement it set off.
pub fn rerouted(url: &url::Url) -> Option<url::Url> {
    with(|state| state.rerouted(url))
}

/// The copy in the cache of the edge in use of a file of ours at
/// `copy`, `https://<service>.lapi.sh/<path>` or the catalog's
/// `https://files-mods.lapi.sh/<path>`, as
/// `https://cache.<id>.lapi.sh/<host>/<path>`. `None` on Cloudflare and for
/// anything but a plain HTTPS URL of a service of ours or files-mods.
/// Only for a file whose hash the launcher checks before using it.
pub fn cache_url(copy: &url::Url) -> Option<url::Url> {
    with(|state| state.cache_url(copy))
}

/// Whether `host` is `service`'s on Cloudflare or on an edge of the list in
/// use that passes it.
pub fn allows(service: Service, host: &str) -> bool {
    with(|state| state.allows(service, host))
}

/// Whether `host` is a name of an edge of the list in use: its services' and
/// its cache's. These must resolve to public addresses, as our other names.
pub fn is_edge_host(host: &str) -> bool {
    with(|state| state.is_edge_host(host))
}

fn kept_path(root: &DataRoot) -> Option<std::path::PathBuf> {
    resolve_managed_path(root, KEPT).ok()
}

fn now() -> u64 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.as_secs())
        .unwrap_or(0)
}

/// Uses the list kept on disk when it verifies and still holds.
pub fn load_kept(root: &DataRoot, public_key: &str) {
    let Some(path) = kept_path(root) else {
        return;
    };
    let mut bytes = Vec::new();
    let read = std::fs::File::open(path)
        .and_then(|f| f.take(MAX_BYTES + 1).read_to_end(&mut bytes))
        .is_ok();
    if read && let Some(list) = verify(public_key, &bytes, now()) {
        use_list(list);
    }
}

/// What [`take`] did with a fetched list.
#[derive(Debug, PartialEq, Eq)]
pub enum Taken {
    /// Kept and in use: newer than the one before.
    New,
    /// Not newer than the list in use.
    Same,
    /// Not signed with the update key as a list, or not valid, or expired, or it could
    /// not be kept.
    Refused,
}

impl Taken {
    /// Whether the list was accepted (in use, or not newer than the one in use): only
    /// then is its ETag kept, so a refused or unwritten list is asked for again.
    pub fn accepted(&self) -> bool {
        !matches!(self, Self::Refused)
    }
}

/// Keeps `bytes` and uses the list when it verifies and is newer.
pub fn take(root: &DataRoot, public_key: &str, bytes: &[u8], now: u64) -> Taken {
    let Some(list) = verify(public_key, bytes, now) else {
        return Taken::Refused;
    };
    if list.serial <= with(|s| s.list.serial) {
        return Taken::Same;
    }
    let Some(path) = kept_path(root) else {
        return Taken::Refused;
    };
    let written = path
        .parent()
        .is_some_and(|dir| std::fs::create_dir_all(dir).is_ok())
        && crate::storage::atomic::write(&path, bytes).is_ok();
    if !written {
        return Taken::Refused;
    }
    if use_list(list) {
        Taken::New
    } else {
        Taken::Same
    }
}

/// The ETag of the last list from `PATH` that [`take`] accepted, sent via
/// `If-None-Match` on subsequent checks: a refused or unwritten one is asked again.
static ROUTES_ETAG: std::sync::Mutex<Option<String>> = std::sync::Mutex::new(None);

/// Asks the update server, on the way in use, for the list, and keeps it as
/// [`take`] says. `None` when it could not be asked.
pub async fn refresh(root: &DataRoot, client: &PublicClient, public_key: &str) -> Option<Taken> {
    expire(now());
    let url = SourcePolicy::Routes
        .check(&format!("{}{PATH}", base(Service::Upd)))
        .ok()?;
    let cached_etag = ROUTES_ETAG
        .lock()
        .unwrap_or_else(|e| e.into_inner())
        .clone();
    let (status, headers, bytes) = match client
        .fetch_document(
            &url,
            |mut req| {
                req = req.timeout(std::time::Duration::from_secs(30));
                if let Some(etag) = cached_etag.as_deref() {
                    req = req.header(reqwest::header::IF_NONE_MATCH, etag);
                }
                req
            },
            usize::try_from(MAX_BYTES).unwrap_or(usize::MAX),
        )
        .await
    {
        Ok(answer) => answer,
        Err(error) if error.code == crate::error::ErrorCode::UnsupportedVersionMetadata => {
            return Some(Taken::Refused);
        }
        Err(_) => {
            probe::failed();
            return None;
        }
    };
    if status == reqwest::StatusCode::NOT_MODIFIED {
        return Some(Taken::Same);
    }
    if status != reqwest::StatusCode::OK {
        return None;
    }
    let etag = PublicClient::etag_header(&headers);
    let root = root.clone();
    let key = public_key.to_owned();
    let taken = tokio::task::spawn_blocking(move || take(&root, &key, &bytes, now()))
        .await
        .ok()?;
    *ROUTES_ETAG.lock().unwrap_or_else(|e| e.into_inner()) = etag.filter(|_| taken.accepted());
    Some(taken)
}

#[cfg(test)]
mod tests;
