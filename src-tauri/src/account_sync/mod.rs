//! Sync between the player's devices: the client of `sync.lapi.sh`.
//!
//! The service keeps, for the launcher account, what its devices share:
//! settings, installation recipes, the list of worlds and the cloud each is in,
//! which device has a world open, and minutes played by day and device. The
//! worlds and screenshots themselves go to the player's own cloud, never here.
//!
//! This module speaks the service's API and checks every answer against the
//! service's own bounds; what an item means, and whether this launcher takes
//! it, is decided by the parts that use it. A device names itself by an ID it
//! made when sync was turned on ([`DeviceId`]), kept in the data folder.

use std::future::Future;
use std::path::Path;
use std::pin::Pin;
use std::time::Duration;

use base64::Engine as _;
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};

use crate::error::LauncherResult;

/// The service, through Cloudflare only: the edges do not pass it.
pub const BASE: &str = "https://sync.lapi.sh";
fn base() -> &'static str {
    BASE
}

// The service's bounds (services/sync/src/store.rs): an answer outside them
// is junk, and a change outside them is never sent.

/// Devices one account syncs at most.
pub const MAX_DEVICES: usize = 20;
/// Changes one call carries at most.
pub const MAX_CHANGES: usize = 500;
/// Items one answer carries at most (the service sends pages of 1000, and a
/// page ends on a whole revision, so one may run a little over).
const MAX_PAGE_ITEMS: usize = 4000;
/// Pages one pull reads at most before it stops and goes on next time.
const MAX_PAGES: usize = 20;
/// The largest answer: a page of the largest items.
const MAX_ANSWER: usize = 64 * 1024 * 1024;
/// How deep a value nests at most.
const MAX_DEPTH: usize = 16;
/// The largest body the service takes for items; a call is split below it.
const MAX_BODY: usize = 2 * 1024 * 1024 - 64 * 1024;

/// What an account may keep, by kind: the largest value in bytes.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Kind {
    /// A launcher or game setting by its key.
    Setting,
    /// An installation as a recipe: version, loader, content by hash.
    Install,
    /// A world: its name, version, cloud and the files of its last version.
    World,
    /// A cloud the worlds and screenshots are in (never its key).
    Cloud,
    /// Minutes played on one day on one device (`YYYY-MM-DD/<device>`).
    Play,
}

impl Kind {
    pub const ALL: [Self; 5] = [
        Self::Setting,
        Self::Install,
        Self::World,
        Self::Cloud,
        Self::Play,
    ];

    pub fn name(self) -> &'static str {
        match self {
            Self::Setting => "setting",
            Self::Install => "install",
            Self::World => "world",
            Self::Cloud => "cloud",
            Self::Play => "play",
        }
    }

    fn from_name(name: &str) -> Option<Self> {
        Self::ALL.into_iter().find(|k| k.name() == name)
    }

    /// The largest value, in bytes of its JSON.
    pub fn max_value(self) -> usize {
        match self {
            Self::Setting => 4096,
            Self::Install => 64 * 1024,
            Self::World => 16 * 1024,
            Self::Cloud => 1024,
            Self::Play => 8,
        }
    }
}

/// `setting` items one account keeps, as the service takes them: every game
/// setting a device keeps ([`crate::game_settings`]) and the launcher's own.
pub const MAX_SETTINGS: usize = 2100;
/// Days of play a device keeps in its mirror; the service drops older ones.
const PLAY_DAYS: u64 = 60;
/// Minutes in a day: the most a `play` item says.
pub const MINUTES_A_DAY: i64 = 1440;

/// A device ID: 16 to 43 characters of unpadded base64url.
pub fn device_id_ok(id: &str) -> bool {
    (16..=43).contains(&id.len())
        && id
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || b == b'-' || b == b'_')
}

/// An item's key: 1 to 128 characters of ASCII letters, digits and `._:/@-`,
/// starting with a letter or digit, without `..`.
pub fn key_ok(key: &str) -> bool {
    let bytes = key.as_bytes();
    (1..=128).contains(&bytes.len())
        && bytes[0].is_ascii_alphanumeric()
        && !key.contains("..")
        && bytes
            .iter()
            .all(|&b| b.is_ascii_alphanumeric() || b"._:/@-".contains(&b))
}

/// A world's key for its open mark: an item key that is one path segment.
pub fn world_key_ok(key: &str) -> bool {
    key_ok(key) && !key.contains('/')
}

/// A playtime key: `YYYY-MM-DD/<device ID>`.
pub fn play_key_ok(key: &str) -> bool {
    let Some((day, device)) = key.split_once('/') else {
        return false;
    };
    day.len() == 10
        && chrono::NaiveDate::parse_from_str(day, "%Y-%m-%d").is_ok()
        && device_id_ok(device)
}

/// A device's name as players see it: 1 to 64 characters on one line, without
/// control or direction characters, trimmed; `None` when nothing is left.
pub fn clean_name(name: &str) -> Option<String> {
    let kept: String = name
        .chars()
        .filter(|&c| {
            !c.is_control()
                && !matches!(c, '\u{200B}'..='\u{200F}' | '\u{202A}'..='\u{202E}' | '\u{2066}'..='\u{2069}' | '\u{061C}' | '\u{FEFF}')
        })
        .take(64)
        .collect();
    let kept = kept.trim();
    (!kept.is_empty()).then(|| kept.to_owned())
}

fn depth(value: &Value) -> usize {
    match value {
        Value::Array(items) => 1 + items.iter().map(depth).max().unwrap_or(0),
        Value::Object(fields) => 1 + fields.values().map(depth).max().unwrap_or(0),
        _ => 0,
    }
}

/// Whether a value fits its kind: its size, its depth and, for playtime, a
/// whole number of minutes in a day.
pub fn value_ok(kind: Kind, key: &str, value: &Value) -> bool {
    let size = serde_json::to_vec(value).map_or(usize::MAX, |v| v.len());
    let fits = size <= kind.max_value() && depth(value) <= MAX_DEPTH;
    match kind {
        Kind::Play => {
            fits && play_key_ok(key)
                && value
                    .as_i64()
                    .is_some_and(|m| (0..=MINUTES_A_DAY).contains(&m))
        }
        _ => fits && key_ok(key),
    }
}

/// This device's ID for sync, made once from 32 random bytes and kept in
/// `sync/device` under the data folder. Turning sync off and on again
/// ([`DeviceId::renew`]) makes a new one, as a forgotten device needs.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct DeviceId(String);

const DEVICE_FILE: &str = "device";

impl DeviceId {
    pub fn as_str(&self) -> &str {
        &self.0
    }

    fn make() -> LauncherResult<Self> {
        let mut bytes = [0u8; 32];
        getrandom::fill(&mut bytes).map_err(|_| {
            crate::error::LauncherError::new(
                crate::error::ErrorCode::Internal,
                "No random bytes for the sync device ID.",
            )
        })?;
        Ok(Self(
            base64::engine::general_purpose::URL_SAFE_NO_PAD.encode(bytes),
        ))
    }

    /// The kept ID, or a new one kept from now on. `dir` is the data
    /// folder's `sync` folder.
    pub fn load_or_make(dir: &Path) -> LauncherResult<Self> {
        let file = dir.join(DEVICE_FILE);
        if let Ok(text) = std::fs::read_to_string(&file) {
            let text = text.trim();
            if device_id_ok(text) {
                return Ok(Self(text.to_owned()));
            }
        }
        Self::renew(dir)
    }

    /// A new ID, kept in place of the old one.
    pub fn renew(dir: &Path) -> LauncherResult<Self> {
        let id = Self::make()?;
        let file = dir.join(DEVICE_FILE);
        let partial = dir.join(format!("{DEVICE_FILE}.partial"));
        std::fs::create_dir_all(dir)
            .and_then(|()| std::fs::write(&partial, id.0.as_bytes()))
            .and_then(|()| std::fs::rename(&partial, &file))
            .map_err(|e| crate::error::LauncherError::from_io(&e, "Saving the sync device ID"))?;
        Ok(id)
    }
}

type Boxed<'a, T> = Pin<Box<dyn Future<Output = T> + Send + 'a>>;

/// A request to the service: method, path, JSON body and the token; the
/// answer's status and body. Tests put a fake service here.
pub trait Transport: Send + Sync {
    fn call<'a>(
        &'a self,
        method: &'a str,
        path: &'a str,
        body: Option<Vec<u8>>,
        token: &'a str,
    ) -> Boxed<'a, Result<(u16, Vec<u8>), String>>;
}

pub struct Http(crate::net::PublicClient);

impl Http {
    pub fn new(app_version: &str) -> LauncherResult<Self> {
        crate::net::PublicClient::new(crate::net::SourcePolicy::Sync, app_version).map(Self)
    }
}

impl Transport for Http {
    fn call<'a>(
        &'a self,
        method: &'a str,
        path: &'a str,
        body: Option<Vec<u8>>,
        token: &'a str,
    ) -> Boxed<'a, Result<(u16, Vec<u8>), String>> {
        Box::pin(async move {
            let url = url::Url::parse(&format!("{}{path}", base())).map_err(|e| e.to_string())?;
            let method =
                reqwest::Method::from_bytes(method.as_bytes()).map_err(|e| e.to_string())?;
            let mut request = self
                .0
                .request(method, &url)
                .map_err(|e| e.message)?
                .timeout(Duration::from_secs(60))
                .bearer_auth(token);
            if let Some(body) = body {
                request = request
                    .header(reqwest::header::CONTENT_TYPE, "application/json")
                    .body(body);
            }
            let mut response = crate::connectivity::send(request)
                .await
                .map_err(|e| e.to_string())?;
            let status = response.status().as_u16();
            let mut bytes = Vec::new();
            while let Some(chunk) = response.chunk().await.map_err(|e| e.to_string())? {
                if bytes.len() + chunk.len() > MAX_ANSWER {
                    return Err("the answer is too large".to_owned());
                }
                bytes.extend_from_slice(&chunk);
            }
            Ok((status, bytes))
        })
    }
}

/// Why a call did not go through.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Problem {
    /// The token was refused: the launcher account signs in again.
    SignedOut,
    /// The player forgot this device on another one: sync is off here until
    /// the player turns it on again (with a new ID).
    Forgotten,
    /// The account does not know this device: its data was erased from another
    /// one. It registers again.
    Unknown,
    /// Too many calls: try again later.
    TooMany,
    /// The account keeps as much as it may (`too_many_devices`, `full`, …).
    Full(String),
    /// Another device pushed a newer revision before ours (`409 stale_rev`).
    Stale(i64),
    /// Refused as bad: a bug here, never retried as it is.
    Refused(String),
    /// The network or the service is down, or answered junk: try later.
    Later,
}

/// A device of the account.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Device {
    pub id: String,
    pub name: String,
    pub kind: String,
    pub created: i64,
    pub seen: i64,
}

impl Device {
    fn sound(&self) -> bool {
        device_id_ok(&self.id)
            && clean_name(&self.name).as_deref() == Some(self.name.as_str())
            && matches!(self.kind.as_str(), "pc" | "phone")
            && self.created >= 0
            && self.seen >= self.created
    }
}

/// An item as the service keeps it.
#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct Item {
    pub kind: Kind,
    pub key: String,
    /// `None` once removed.
    pub value: Option<Value>,
    pub rev: i64,
    pub at: i64,
    /// The device that wrote it.
    pub device: String,
}

#[derive(Deserialize)]
struct RawItem {
    kind: String,
    key: String,
    value: Option<Value>,
    rev: i64,
    at: i64,
    device: String,
}

#[derive(Deserialize)]
struct RawOpen {
    world: String,
    device: String,
    #[serde(default)]
    name: String,
    #[serde(default)]
    since: i64,
}

#[derive(Deserialize)]
struct RawPage {
    rev: i64,
    full: bool,
    more: bool,
    items: Vec<RawItem>,
    #[serde(default)]
    open: Vec<RawOpen>,
}

/// A world currently open on another device of the account.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct OpenWorld {
    pub world: String,
    pub device: String,
    pub name: String,
    pub since: i64,
}

/// What a pull brought.
#[derive(Debug, Clone, PartialEq, Default)]
pub struct Pulled {
    /// Ask from this revision next time.
    pub rev: i64,
    /// These are all the items: drop what is not among them.
    pub full: bool,
    /// The pull stopped after [`MAX_PAGES`]: more waits for next time.
    pub more: bool,
    pub items: Vec<Item>,
    /// Fresh world locks currently held by other devices.
    pub open: Vec<OpenWorld>,
}

/// One change: `value: None` removes the item.
#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct Change {
    pub kind: Kind,
    pub key: String,
    pub value: Option<Value>,
}

impl Change {
    fn sound(&self) -> bool {
        match &self.value {
            Some(value) => value_ok(self.kind, &self.key, value),
            None if self.kind == Kind::Play => play_key_ok(&self.key),
            None => key_ok(&self.key),
        }
    }
}

/// Who has a world open.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Holder {
    pub device: String,
    pub name: String,
    pub kind: String,
    pub since: i64,
}

/// What opening a world answered.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Opened {
    /// Marked open on this device.
    Here,
    /// Open on another device of the account.
    Elsewhere(Holder),
}

pub struct Client {
    transport: Box<dyn Transport>,
}

fn problem_of(status: u16, body: &[u8]) -> Problem {
    let parsed = serde_json::from_slice::<Value>(body).ok();
    let code = parsed
        .as_ref()
        .and_then(|v| v.get("error").and_then(Value::as_str).map(str::to_owned))
        .filter(|c| c.len() <= 40 && c.bytes().all(|b| b.is_ascii_lowercase() || b == b'_'))
        .unwrap_or_default();
    match (status, code.as_str()) {
        (401, _) => Problem::SignedOut,
        (403, "device_forgotten") => Problem::Forgotten,
        (403, "device_unknown") => Problem::Unknown,
        (429, _) => Problem::TooMany,
        (413, _) => Problem::Full("too_large".to_owned()),
        (409, "stale_rev") => parsed
            .as_ref()
            .and_then(|v| v.get("rev").and_then(Value::as_i64))
            .filter(|&r| r >= 0)
            .map_or(Problem::Later, Problem::Stale),
        (409, "too_many_devices" | "full" | "too_many_items") => Problem::Full(code),
        (400..=499, _) => Problem::Refused(if code.is_empty() {
            status.to_string()
        } else {
            code
        }),
        _ => Problem::Later,
    }
}

impl Client {
    pub fn new(transport: Box<dyn Transport>) -> Self {
        Self { transport }
    }

    async fn call(
        &self,
        token: &str,
        method: &str,
        path: &str,
        body: Option<Value>,
    ) -> Result<(u16, Vec<u8>), Problem> {
        let body = body.map(|b| serde_json::to_vec(&b).unwrap_or_default());
        let (status, answer) = self
            .transport
            .call(method, path, body, token)
            .await
            .map_err(|_| Problem::Later)?;
        if (200..300).contains(&status) || status == 409 {
            Ok((status, answer))
        } else {
            Err(problem_of(status, &answer))
        }
    }

    async fn ok(
        &self,
        token: &str,
        method: &str,
        path: &str,
        body: Option<Value>,
    ) -> Result<Vec<u8>, Problem> {
        match self.call(token, method, path, body).await? {
            (200..=299, answer) => Ok(answer),
            (status, answer) => Err(problem_of(status, &answer)),
        }
    }

    /// Adds this device to the account, or renames it.
    pub async fn register(
        &self,
        token: &str,
        device: &DeviceId,
        name: &str,
        phone: bool,
    ) -> Result<Device, Problem> {
        let name = clean_name(name).unwrap_or_else(|| std::env::consts::OS.to_owned());
        let kind = if phone { "phone" } else { "pc" };
        let answer = self
            .ok(
                token,
                "PUT",
                &format!("/v1/devices/{}", device.as_str()),
                Some(json!({ "name": name, "kind": kind })),
            )
            .await?;
        serde_json::from_slice::<Device>(&answer)
            .ok()
            .filter(|d| d.sound() && d.id == device.as_str())
            .ok_or(Problem::Later)
    }

    /// The account's devices.
    pub async fn devices(&self, token: &str) -> Result<Vec<Device>, Problem> {
        #[derive(Deserialize)]
        struct Answer {
            devices: Vec<Device>,
        }
        let answer = self.ok(token, "GET", "/v1/devices", None).await?;
        serde_json::from_slice::<Answer>(&answer)
            .ok()
            .map(|a| a.devices)
            .filter(|d| d.len() <= MAX_DEVICES && d.iter().all(Device::sound))
            .ok_or(Problem::Later)
    }

    /// Forgets a device: it is refused until sync is turned on there again.
    pub async fn forget(&self, token: &str, device: &str) -> Result<(), Problem> {
        if !device_id_ok(device) {
            return Err(Problem::Refused("bad_request".to_owned()));
        }
        self.ok(token, "DELETE", &format!("/v1/devices/{device}"), None)
            .await
            .map(drop)
    }

    /// Everything the sync service keeps about the signed-in account (GDPR export).
    pub async fn export(&self, token: &str) -> Result<Value, Problem> {
        let answer = self.ok(token, "GET", "/v1/export", None).await?;
        serde_json::from_slice::<Value>(&answer)
            .ok()
            .filter(Value::is_object)
            .ok_or(Problem::Later)
    }

    /// The items after revision `since`, page by page. Items of a kind this
    /// launcher does not know are left out; any other item outside the bounds
    /// makes the whole answer junk.
    pub async fn pull(
        &self,
        token: &str,
        device: &DeviceId,
        since: i64,
    ) -> Result<Pulled, Problem> {
        let mut pulled = Pulled {
            rev: since.max(0),
            ..Pulled::default()
        };
        for page in 0..MAX_PAGES {
            // After the first page of a full answer, read on from its last
            // whole revision; asked plainly from below the account's floor
            // the service would start the full answer over.
            let whole = if pulled.full { "&whole=true" } else { "" };
            let path = format!(
                "/v1/items?device={}&since={}{whole}",
                device.as_str(),
                pulled.rev
            );
            let answer = self.ok(token, "GET", &path, None).await?;
            let raw: RawPage = serde_json::from_slice(&answer).map_err(|_| Problem::Later)?;
            if raw.items.len() > MAX_PAGE_ITEMS || raw.rev < 0 {
                return Err(Problem::Later);
            }
            if raw.full {
                if page > 0 {
                    // The floor moved while reading: start over next time.
                    return Err(Problem::Later);
                }
                pulled.full = true;
                pulled.rev = 0;
            }
            let mut last = pulled.rev;
            for item in raw.items {
                if item.rev <= 0
                    || item.rev > raw.rev
                    || item.rev < last
                    || (page > 0 && item.rev <= pulled.rev)
                    || (!pulled.full && item.rev <= pulled.rev)
                    || !device_id_ok(&item.device)
                {
                    return Err(Problem::Later);
                }
                last = item.rev;
                let Some(kind) = Kind::from_name(&item.kind) else {
                    continue;
                };
                let sound = match &item.value {
                    Some(value) => value_ok(kind, &item.key, value),
                    None => key_ok(&item.key),
                };
                if !sound {
                    return Err(Problem::Later);
                }
                pulled.items.push(Item {
                    kind,
                    key: item.key,
                    value: item.value,
                    rev: item.rev,
                    at: item.at,
                    device: item.device,
                });
            }
            pulled.open = raw
                .open
                .into_iter()
                .take(MAX_DEVICES)
                .filter(|o| world_key_ok(&o.world) && device_id_ok(&o.device))
                .map(|o| OpenWorld {
                    world: o.world,
                    device: o.device,
                    name: clean_name(&o.name).unwrap_or_default(),
                    since: o.since,
                })
                .collect();
            if raw.more {
                if last <= pulled.rev && !pulled.full {
                    return Err(Problem::Later);
                }
                pulled.rev = last;
                pulled.more = true;
            } else {
                pulled.rev = raw.rev;
                pulled.more = false;
                return Ok(pulled);
            }
        }
        Ok(pulled)
    }

    /// Sends changes, split into calls the service takes; the account's
    /// revision after the last. When `base_rev` is given, passes `?baseRev=`
    /// (keeping the JSON body unchanged for older servers) and chains the
    /// returned revision across chunks. A change outside the bounds is a bug
    /// here and sends nothing.
    pub async fn push(
        &self,
        token: &str,
        device: &DeviceId,
        changes: &[Change],
        base_rev: Option<i64>,
    ) -> Result<i64, Problem> {
        if !changes.iter().all(Change::sound) {
            return Err(Problem::Refused("bad_request".to_owned()));
        }
        let mut expected = base_rev;
        let mut rev = 0;
        let mut start = 0;
        while start < changes.len() {
            let mut end = start;
            let mut size = 0;
            while end < changes.len() && end - start < MAX_CHANGES {
                let one = serde_json::to_vec(&changes[end]).map_or(0, |v| v.len()) + 1;
                if end > start && size + one > MAX_BODY {
                    break;
                }
                size += one;
                end += 1;
            }
            #[derive(Deserialize)]
            struct Answer {
                rev: i64,
            }
            let path = match expected {
                Some(base) => format!("/v1/items?baseRev={base}"),
                None => "/v1/items".to_owned(),
            };
            let answer = self
                .ok(
                    token,
                    "POST",
                    &path,
                    Some(json!({ "device": device.as_str(), "changes": &changes[start..end] })),
                )
                .await?;
            rev = serde_json::from_slice::<Answer>(&answer)
                .ok()
                .map(|a| a.rev)
                .filter(|&r| r > rev)
                .ok_or(Problem::Later)?;
            if expected.is_some() {
                expected = Some(rev);
            }
            start = end;
        }
        Ok(rev)
    }

    /// Marks a world open on this device, or says which device has it.
    pub async fn open_world(
        &self,
        token: &str,
        device: &DeviceId,
        world: &str,
    ) -> Result<Opened, Problem> {
        if !world_key_ok(world) {
            return Err(Problem::Refused("bad_request".to_owned()));
        }
        let (status, answer) = self
            .call(
                token,
                "POST",
                &format!("/v1/worlds/{world}/open"),
                Some(json!({ "device": device.as_str() })),
            )
            .await?;
        if status == 409 {
            #[derive(Deserialize)]
            #[serde(rename_all = "camelCase")]
            struct Elsewhere {
                error: String,
                held_by: Holder,
            }
            return match serde_json::from_slice::<Elsewhere>(&answer) {
                Ok(e)
                    if e.error == "open_elsewhere"
                        && device_id_ok(&e.held_by.device)
                        && clean_name(&e.held_by.name).as_deref()
                            == Some(e.held_by.name.as_str())
                        && matches!(e.held_by.kind.as_str(), "pc" | "phone") =>
                {
                    Ok(Opened::Elsewhere(e.held_by))
                }
                _ => Err(problem_of(status, &answer)),
            };
        }
        let open = serde_json::from_slice::<Value>(&answer)
            .ok()
            .and_then(|v| v.get("open").and_then(Value::as_bool));
        if open == Some(true) {
            Ok(Opened::Here)
        } else {
            Err(Problem::Later)
        }
    }

    /// Clears this device's open mark on a world.
    pub async fn close_world(
        &self,
        token: &str,
        device: &DeviceId,
        world: &str,
    ) -> Result<(), Problem> {
        if !world_key_ok(world) {
            return Err(Problem::Refused("bad_request".to_owned()));
        }
        self.ok(
            token,
            "POST",
            &format!("/v1/worlds/{world}/close"),
            Some(json!({ "device": device.as_str() })),
        )
        .await
        .map(drop)
    }

    /// Erases everything the service keeps for the account.
    pub async fn erase(&self, token: &str) -> Result<(), Problem> {
        self.ok(token, "DELETE", "/v1/account", None)
            .await
            .map(drop)
    }
}

/// What this device last took from the service: the account's items by kind
/// and key, and the revision to ask from next. Kept in `sync/items.json`, a
/// cache: lost or damaged, it is read again in full.
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
pub struct Mirror {
    pub rev: i64,
    pub items: std::collections::BTreeMap<String, Value>,
}

const MIRROR_FILE: &str = "items.json";
/// The largest kept mirror: what one account may keep, and room for its keys.
const MAX_MIRROR: u64 = 16 * 1024 * 1024;

fn mirror_key(kind: Kind, key: &str) -> String {
    format!("{}/{key}", kind.name())
}

impl Mirror {
    /// The kept mirror, or an empty one (a full read follows).
    pub fn load(dir: &Path) -> Self {
        crate::icons::read_small(&dir.join(MIRROR_FILE), MAX_MIRROR)
            .and_then(|bytes| serde_json::from_slice::<Self>(&bytes).ok())
            .filter(|m| m.rev >= 0)
            .unwrap_or_default()
    }

    pub fn save(&self, dir: &Path) -> LauncherResult<()> {
        let bytes = serde_json::to_vec(self).unwrap_or_default();
        std::fs::create_dir_all(dir)
            .and_then(|()| crate::storage::atomic::write_private(&dir.join(MIRROR_FILE), &bytes))
            .map_err(|e| crate::error::LauncherError::from_io(&e, "Saving sync data"))
    }

    /// Takes a pull: a full one replaces everything, a removal drops the item.
    pub fn take(&mut self, pulled: Pulled) {
        if pulled.full {
            self.items.clear();
        }
        for item in pulled.items {
            let key = mirror_key(item.kind, &item.key);
            match item.value {
                Some(value) => {
                    self.items.insert(key, value);
                }
                None => {
                    self.items.remove(&key);
                }
            }
        }
        self.rev = pulled.rev;
    }

    pub fn get(&self, kind: Kind, key: &str) -> Option<&Value> {
        self.items.get(&mirror_key(kind, key))
    }

    /// Drops the minutes of days nothing asks about any more.
    pub fn forget_old_play(&mut self, today: chrono::NaiveDate) {
        let Some(oldest) = today.checked_sub_days(chrono::Days::new(PLAY_DAYS)) else {
            return;
        };
        let oldest = format!("play/{}", oldest.format("%Y-%m-%d"));
        self.items
            .retain(|key, _| !key.starts_with("play/") || *key >= oldest);
    }

    /// Minutes played on `day` on the account's devices other than `me`.
    pub fn minutes_elsewhere(&self, me: &DeviceId, day: chrono::NaiveDate) -> u64 {
        let prefix = format!("play/{}/", day.format("%Y-%m-%d"));
        let total: i64 = self
            .items
            .range(prefix.clone()..)
            .take_while(|(k, _)| k.starts_with(&prefix))
            .filter(|(k, _)| k[prefix.len()..] != *me.as_str())
            .filter_map(|(_, v)| v.as_i64())
            .filter(|m| (0..=MINUTES_A_DAY).contains(m))
            .sum();
        u64::try_from(total.min(MINUTES_A_DAY)).unwrap_or(0)
    }
}

/// Game settings are `setting` items under this prefix.
pub const GAME_PREFIX: &str = "game/";

/// The game settings among items: values a device wrote as strings, by the
/// game's key.
pub fn game_values<'a>(
    items: impl IntoIterator<Item = (Kind, &'a str, Option<&'a Value>)>,
) -> std::collections::BTreeMap<String, String> {
    items
        .into_iter()
        .filter(|(kind, _, _)| *kind == Kind::Setting)
        .filter_map(|(_, key, value)| {
            let name = key.strip_prefix(GAME_PREFIX)?;
            Some((name.to_owned(), value?.as_str()?.to_owned()))
        })
        .collect()
}

/// This device's game settings that the account does not have yet, as changes.
/// A key sync cannot carry stays on this device.
pub fn game_changes(
    kept: &std::collections::BTreeMap<String, String>,
    mirror: &Mirror,
) -> Vec<Change> {
    kept.iter()
        .filter_map(|(name, value)| {
            let key = format!("{GAME_PREFIX}{name}");
            let value = Value::String(value.clone());
            (mirror.get(Kind::Setting, &key) != Some(&value)
                && value_ok(Kind::Setting, &key, &value))
            .then_some(Change {
                kind: Kind::Setting,
                key,
                value: Some(value),
            })
        })
        .collect()
}

impl Pulled {
    /// The game settings this pull brought.
    pub fn game_values(&self) -> std::collections::BTreeMap<String, String> {
        game_values(
            self.items
                .iter()
                .map(|i| (i.kind, i.key.as_str(), i.value.as_ref())),
        )
    }
}

/// This device's minutes on `day`, as the change that says so.
pub fn play_change(me: &DeviceId, day: chrono::NaiveDate, minutes: u64) -> Change {
    Change {
        kind: Kind::Play,
        key: format!("{}/{}", day.format("%Y-%m-%d"), me.as_str()),
        value: Some(json!(minutes.min(1440))),
    }
}

pub mod cloud;
pub mod installs;
pub mod round;
pub mod saves;
pub mod service;
pub mod sign_in;
pub mod worlds;

#[cfg(test)]
mod tests;
