//! The worlds.lapi.sh client (ADAPTATION A4, plan W7).
//!
//! Every call carries the launcher account's access token. Calls made for this
//! computer (hosting, tickets, admissions, the relay) also carry a DPoP proof
//! signed with the device key: an Ed25519 key made on first use, kept in the
//! system credential store and registered with the account as a device before
//! its first such call. A refused device (revoked, or its key held by another
//! account) gets a new key and is registered again, once.

use std::collections::BTreeMap;
use std::sync::{Arc, Mutex};

use base64::Engine;
use base64::engine::general_purpose::URL_SAFE_NO_PAD as B64;
use iroh::SecretKey;
use serde::de::DeserializeOwned;
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use sha2::{Digest, Sha256};

use crate::auth::vault::SecretStore;
use crate::error::{ErrorCode, LauncherError};
use crate::install::service::BoxFuture;
use crate::secrets::SecretString;
use crate::sync::lock;

const BASE: &str = "https://worlds.lapi.sh";
const MAX_RESPONSE_BYTES: usize = 512 * 1024;
/// A room's quest book, and its members' progress.
const MAX_QUESTS_BYTES: usize = 4 * 1024 * 1024;
/// The account's export, which lists every room, invite and admission.
const MAX_EXPORT_BYTES: usize = 32 * 1024 * 1024;
/// The device keys' entry in the credential store: each launcher account's own
/// key (hex of its 32 bytes) by a hash of the account, as JSON.
pub const DEVICE_KEY: &str = "worlds-device-key";
/// Accounts whose keys one computer keeps; past it the entry starts again.
const MAX_DEVICE_KEYS: usize = 16;

/// worlds.lapi.sh, or the server a test build was made for
/// (`LAUNCHER_WORLDS_URL` at build time; release builds never set it).
pub fn base() -> &'static str {
    option_env!("LAUNCHER_WORLDS_URL")
        .filter(|u| !u.trim().is_empty())
        .unwrap_or(BASE)
}

/// What went wrong, for the interface to say in the player's language.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum Problem {
    /// No launcher account, or its sign-in ended.
    SignedOut,
    Network,
    Server,
    TooMany,
    Invalid,
    NotFound,
    Forbidden,
    Banned,
    /// The account's nick does not fit a game name.
    NickUnfit,
    InviteInvalid,
    NotMember,
    /// Ten rooms, devices or invites already.
    Limit,
    WorldTaken,
    RevisionConflict,
    OwnerCannotLeave,
    NotHosting,
    /// The host's session ended or another start replaced it.
    SessionEnded,
    TicketInvalid,
    WrongSession,
    RoomFull,
    AlreadyConnected,
    /// This computer's device was refused.
    Device,
    /// The service refused the proof's time: this computer's clock is off by
    /// more than the service allows, also after taking the service's time.
    Clock,
    /// A host handoff is already in progress for this room.
    HandoffActive,
    /// The room is currently hosted; stop it before handing off.
    HostingActive,
    /// Another refusal the service gave.
    Refused,
}

impl Problem {
    fn from_code(code: &str) -> Self {
        match code {
            "unauthorized" => Self::SignedOut,
            "bad_request" => Self::Invalid,
            "too_many" => Self::TooMany,
            "server_error" => Self::Server,
            "not_found" | "room_deleted" => Self::NotFound,
            "forbidden" => Self::Forbidden,
            "banned" => Self::Banned,
            "nick_unfit" => Self::NickUnfit,
            "invite_invalid" => Self::InviteInvalid,
            "not_member" | "removed" | "left" => Self::NotMember,
            "room_limit" | "device_limit" | "invite_limit" => Self::Limit,
            "world_taken" => Self::WorldTaken,
            "revision_conflict" => Self::RevisionConflict,
            "owner_cannot_leave" => Self::OwnerCannotLeave,
            "not_hosting" => Self::NotHosting,
            "session_ended" | "superseded" | "stopped" => Self::SessionEnded,
            "ticket_invalid" => Self::TicketInvalid,
            "wrong_session" => Self::WrongSession,
            "room_full" => Self::RoomFull,
            "already_connected" => Self::AlreadyConnected,
            "handoff_active" => Self::HandoffActive,
            "hosting_active" => Self::HostingActive,
            "invalid_proof" | "device_unknown" | "device_revoked" | "device_key_taken" => {
                Self::Device
            }
            _ => Self::Refused,
        }
    }
}

impl Problem {
    /// The name the interface gets, as in the JSON.
    pub fn name(self) -> String {
        serde_json::to_value(self)
            .ok()
            .and_then(|v| v.as_str().map(str::to_owned))
            .unwrap_or_default()
    }
}

impl From<Problem> for LauncherError {
    fn from(problem: Problem) -> Self {
        let (code, message) = match problem {
            Problem::SignedOut => (
                ErrorCode::AuthReauthRequired,
                "Sign in to your launcher account again.",
            ),
            Problem::Network => (ErrorCode::NetworkError, "Can’t reach our worlds server."),
            Problem::Server => (
                ErrorCode::ServiceUnavailable,
                "Our worlds server is down right now.",
            ),
            Problem::TooMany => (
                ErrorCode::RateLimited,
                "Too many tries. Wait a minute and try again.",
            ),
            Problem::Clock => (
                ErrorCode::InvalidInput,
                "Your device’s clock is wrong. Set the right date and time, then try again.",
            ),
            _ => (
                ErrorCode::InvalidInput,
                "Our worlds server refused the request.",
            ),
        };
        LauncherError::new(code, message).with_detail("worldsProblem", problem.name())
    }
}

/// The launcher account's access token, asked for before each call.
pub trait Token: Send + Sync + 'static {
    fn token(&self) -> BoxFuture<'_, Result<SecretString, Problem>>;
    /// The interface's language, for what the service names in it.
    fn language(&self) -> String {
        "en".to_owned()
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Room {
    pub id: String,
    pub name: String,
    #[serde(default)]
    pub description: String,
    pub minecraft: String,
    pub revision: i64,
    pub owner: String,
    pub owner_nick: String,
    pub role: String,
    /// The world on the owner's computer, for the owner only.
    #[serde(default)]
    pub world: Option<String>,
    pub members: i64,
    pub hosting: bool,
    pub online: i64,
    pub max_players: i64,
    pub created: i64,
    pub updated: i64,
    /// The mods the room plays now, while it is hosted with them.
    #[serde(default)]
    pub pack: Option<SessionPack>,
    /// The mods of the world as it was last hosted, also while it is closed:
    /// 0 without mods, none when it was never hosted or its launcher did not
    /// count them.
    #[serde(default)]
    pub mods: Option<i64>,
    /// The room pack of the session last hosted, also while the world is
    /// closed: a member downloads its mods before the world opens again.
    #[serde(default)]
    pub last_pack: Option<SessionPack>,
    /// The picture its managers chose; one that is not a key and a colour is dropped.
    #[serde(default, deserialize_with = "icon_or_none")]
    pub icon: Option<RoomIcon>,
    /// A world of the launcher's own or the owner's single-player game;
    /// a kind this launcher does not know reads as a world.
    #[serde(default, deserialize_with = "kind_or_world")]
    pub kind: RoomKind,
    /// The world is kept open and asleep: "Join" wakes it.
    #[serde(default)]
    pub sleeping: bool,
    /// Its server restarts after a crash; the room waits for it.
    #[serde(default)]
    pub restarting: bool,
    /// A member asked it to wake and its host has not opened it yet.
    #[serde(default)]
    pub waking: bool,
    /// The host's launcher shows the room's quests to its members;
    /// an older service that does not say shows them.
    #[serde(default = "shown")]
    pub quests_shared: bool,
    /// Single-player room opened with uncatalogued mods guests bring themselves.
    #[serde(default)]
    pub custom_mods: bool,
    /// Active stopped-world host handoff, visible only to the source and target.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub handoff: Option<HandoffSummary>,
}

/// Active stopped-world host handoff metadata from worlds.lapi.sh.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct HandoffSummary {
    pub id: String,
    pub source_account: String,
    pub source_nick: String,
    pub target_account: String,
    pub target_nick: String,
    pub expected_revision: i64,
    pub manifest_sha256: String,
    pub total_bytes: i64,
    pub file_count: i64,
    pub state: String,
    pub until: i64,
    pub giver_endpoint: String,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub giver_gates: Vec<Gate>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub taker_endpoint: Option<String>,
}

/// Response to renewing an active handoff lease.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct HandoffRenew {
    pub until: i64,
    pub state: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub taker_endpoint: Option<String>,
}

fn shown() -> bool {
    true
}

/// What a room plays.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum RoomKind {
    /// A world the owner's launcher hosts on its own server.
    #[default]
    World,
    /// The owner's single-player game opened for friends, while the
    /// owner plays it.
    Single,
}

fn kind_or_world<'de, D: serde::Deserializer<'de>>(deserializer: D) -> Result<RoomKind, D::Error> {
    let value = Value::deserialize(deserializer)?;
    Ok(serde_json::from_value(value).unwrap_or_default())
}

/// A room's picture: one of the launcher's pixel pictures on a ground colour.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct RoomIcon {
    pub key: String,
    pub ground: String,
}

impl RoomIcon {
    /// A pixel picture's key (lowercase letters, digits and `_`, a letter
    /// first) and a `#rrggbb` ground in lowercase, as the service keeps them.
    pub fn valid(&self) -> bool {
        let key = self.key.as_bytes();
        let ground = self.ground.as_bytes();
        (1..=40).contains(&key.len())
            && key[0].is_ascii_lowercase()
            && key
                .iter()
                .all(|b| b.is_ascii_lowercase() || b.is_ascii_digit() || *b == b'_')
            && ground.len() == 7
            && ground[0] == b'#'
            && ground[1..]
                .iter()
                .all(|b| b.is_ascii_digit() || (b'a'..=b'f').contains(b))
    }
}

fn icon_or_none<'de, D: serde::Deserializer<'de>>(
    deserializer: D,
) -> Result<Option<RoomIcon>, D::Error> {
    let value = Value::deserialize(deserializer)?;
    Ok(serde_json::from_value::<RoomIcon>(value)
        .ok()
        .filter(RoomIcon::valid))
}

impl Room {
    /// The mods a guest installs for this room: the live session's while the
    /// world is open, else the last session's (to download them ahead).
    pub fn guest_pack(&self) -> Option<&SessionPack> {
        if self.hosting {
            self.pack.as_ref()
        } else {
            self.last_pack.as_ref()
        }
    }
}

/// A world's room pack as its session names it: the catalog version guests
/// install, and the pack's SHA-256.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct SessionPack {
    pub version: String,
    pub sha256: String,
    /// How many mods a guest installs from it, for the invites of the room.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub mods: Option<u32>,
}

impl SessionPack {
    /// Only what the catalog could have made.
    pub fn valid(&self) -> bool {
        crate::mods::our_id(&self.version)
            && self.sha256.len() == 64
            && self
                .sha256
                .bytes()
                .all(|b| matches!(b, b'0'..=b'9' | b'a'..=b'f'))
    }
}

/// Something that happened lately in a room (its members' feed).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Activity {
    pub room: String,
    pub kind: String,
    /// Unix seconds.
    pub at: i64,
    #[serde(default)]
    pub nick: Option<String>,
    /// An advancement's id, when the host's launcher knew it.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub advancement: Option<String>,
    /// An advancement's title.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub title: Option<String>,
}

/// What a feed may say happened; anything else the service sends is dropped.
const ACTIVITY_KINDS: [&str; 14] = [
    "created",
    "joined",
    "left",
    "removed",
    "banned",
    "opened",
    "closed",
    "came",
    "went",
    "advancement",
    "goal",
    "challenge",
    "quest",
    "quests",
];
/// The kinds that tell of an advancement and carry its title.
const ADVANCEMENT_KINDS: [&str; 3] = ["advancement", "goal", "challenge"];
/// Longest advancement title shown, in characters.
const TITLE_MAX: usize = 80;

/// An advancement's id as the game names it: `namespace:path` of lowercase
/// letters, digits and `_ - .`, `/` in the path, at most 128 bytes.
fn advancement_id(text: &str) -> bool {
    let Some((namespace, path)) = text.split_once(':') else {
        return false;
    };
    let part = |p: &str, slash: bool| {
        !p.is_empty()
            && p.bytes().all(|b| {
                b.is_ascii_lowercase()
                    || b.is_ascii_digit()
                    || matches!(b, b'_' | b'-' | b'.')
                    || (slash && b == b'/')
            })
    };
    text.len() <= 128 && part(namespace, false) && part(path, true) && !path.contains("..")
}

/// An advancement or quest event's title and id, cleaned; others carry neither.
fn sane_advancement(mut event: Activity) -> Option<Activity> {
    let kind = event.kind.as_str();
    if kind == "quests" {
        // Several quests at once carry their count.
        event.nick.as_ref()?;
        event.advancement = None;
        let count = event.title.as_deref()?;
        let fine = (1..=4).contains(&count.len())
            && count.bytes().all(|b| b.is_ascii_digit())
            && !count.starts_with('0');
        return fine.then_some(event);
    }
    if !ADVANCEMENT_KINDS.contains(&kind) && kind != "quest" {
        event.advancement = None;
        event.title = None;
        return Some(event);
    }
    event.nick.as_ref()?;
    let title = crate::advancements::text::clean(event.title.as_deref()?);
    if title.is_empty() || title.chars().count() > TITLE_MAX {
        return None;
    }
    event.title = Some(title);
    // A quest has no advancement id.
    event.advancement = event
        .advancement
        .filter(|id| kind != "quest" && advancement_id(id));
    Some(event)
}
/// Events a feed takes at most, as the service sends them: a room's page reads
/// when its world is usually open from them.
pub const ACTIVITY_MAX: usize = 200;

/// The events a feed shows: each with a room's id, a known kind, a time and,
/// where it names one, a player's nick; at most [`ACTIVITY_MAX`], newest first.
pub fn sane_activity(events: Vec<Activity>) -> Vec<Activity> {
    let mut kept: Vec<Activity> = events
        .into_iter()
        .filter(|e| {
            id(&e.room).is_ok()
                && ACTIVITY_KINDS.contains(&e.kind.as_str())
                && e.at > 0
                && e.nick.as_deref().is_none_or(crate::skins::is_nick)
        })
        .filter_map(sane_advancement)
        .take(ACTIVITY_MAX)
        .collect();
    kept.sort_by_key(|e| std::cmp::Reverse(e.at));
    kept
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Member {
    pub account: String,
    pub nick: String,
    pub role: String,
    pub state: String,
    pub joined: i64,
    /// In the world now as a guest; the owner's own game is not counted.
    #[serde(default)]
    pub playing: bool,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Invite {
    pub id: String,
    pub created: i64,
    pub expires: i64,
    pub max_uses: i64,
    pub uses: i64,
}

/// A fresh invite with its code, shown once.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct NewInvite {
    pub invite: Invite,
    pub code: String,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Preview {
    pub room: String,
    pub name: String,
    pub owner_nick: String,
    pub members: i64,
    pub minecraft: String,
    /// The mods of the world as it was last hosted: 0 without mods, none when
    /// it was never hosted or its launcher did not count them.
    #[serde(default)]
    pub mods: Option<i64>,
    /// The owner hosts it now.
    #[serde(default)]
    pub hosting: bool,
}

/// A computer registered with the account.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Device {
    pub id: String,
    pub name: String,
    pub created: i64,
}

#[derive(Debug, Clone, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Session {
    pub id: String,
    pub room: String,
    pub epoch: i64,
    pub endpoint: String,
    pub max_players: i64,
    pub lease_until: i64,
}

/// What a standby renewal of a world kept open answers.
#[derive(Debug, Clone, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Standby {
    pub until: i64,
    /// A member asked the world to wake.
    #[serde(default)]
    pub wake: Option<Wake>,
}

/// A member's ask to wake the world: when (service time) and their nick.
#[derive(Debug, Clone, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Wake {
    pub at: i64,
    pub by: String,
}

/// What a member's "Join" on a sleeping world did.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Woken {
    /// The host was asked now: wait for the world to open.
    Asked,
    /// The host was asked already.
    Waiting,
    /// The world is open: join at once.
    Open,
}

#[derive(Debug, Clone, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Renewal {
    pub lease_until: i64,
    /// Nicks of the active members, for the whitelist.
    pub members: Vec<String>,
    /// Admissions to close now.
    pub revoked: Vec<String>,
    /// Who of the players would host with the smallest largest ping.
    #[serde(default)]
    pub best_host: Option<BestHost>,
}

/// The service's estimate of the best host among the players in the world,
/// from everyone's round trips to the relays.
#[derive(Debug, Clone, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct BestHost {
    /// That guest's admission; none when it is this computer.
    pub admission: Option<String>,
    /// The largest ping in the room with that player as the host, in ms.
    pub worst_ms: i64,
    /// The largest ping in the room now, estimated the same way.
    pub host_worst_ms: i64,
}

/// The host's endpoint on one relay, with its round trip to that relay.
#[derive(Debug, Clone, PartialEq, Eq, serde::Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Gate {
    pub relay: String,
    pub endpoint: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub rtt_ms: Option<u32>,
}

/// A member's progress in the room's quest book, as the host sends it.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct QuestProgress {
    pub nick: String,
    /// The book's SHA-256 as the service named it.
    pub book: String,
    pub team: Option<String>,
    pub done: String,
    pub started: String,
    pub tasks: BTreeMap<String, u64>,
}

#[derive(Deserialize)]
struct KeptBook {
    book: String,
}

#[derive(Deserialize)]
struct Kept {
    kept: bool,
}

/// The book a room's host sent.
#[derive(Debug, Clone, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct QuestBook {
    pub sha256: String,
    pub quests: u32,
    pub at: i64,
}

/// A member's progress as the service keeps it.
#[derive(Debug, Clone, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct MemberQuests {
    pub nick: String,
    pub team: Option<String>,
    pub done: String,
    pub started: String,
    #[serde(default)]
    pub tasks: BTreeMap<String, u64>,
    pub count: u32,
    pub at: i64,
}

/// A room's quests at the service.
#[derive(Debug, Clone, PartialEq, Eq, Deserialize)]
pub struct RoomQuests {
    /// False when the owner keeps them to the host's launcher: send nothing.
    #[serde(default = "shown")]
    pub shared: bool,
    pub book: Option<QuestBook>,
    pub players: Vec<MemberQuests>,
}

/// An advancement a player made in a hosted world, for the room's feed.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct Advancement {
    pub nick: String,
    /// advancement, goal or challenge.
    pub kind: &'static str,
    /// Its id, when the host's launcher knew the title.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub advancement: Option<String>,
    /// In the host's language when known, else as the server wrote it.
    pub title: String,
}

#[derive(Debug, Clone, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Admission {
    pub id: String,
    pub account: String,
    pub nick: String,
}

#[derive(Debug, Clone, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct TicketGrant {
    pub ticket: String,
    pub session: String,
    pub host_epoch: String,
    pub host_endpoint: String,
    /// The relay to reach `host_endpoint` through; none from a host whose
    /// launcher kept one endpoint, on the default relay.
    #[serde(default)]
    pub host_relay: Option<String>,
    pub expires: i64,
    #[serde(default)]
    pub pack: Option<SessionPack>,
}

#[derive(Debug, Deserialize)]
struct Enrolled {
    ttl: i64,
}

/// What a call is.
#[derive(Clone, Copy, PartialEq, Eq)]
enum Proof {
    /// The account's token is enough.
    No,
    /// Made for this computer: carries a DPoP proof of the device key.
    Device,
}

/// A transfer the relay carries (stage 6).
#[derive(Debug, Clone, Deserialize)]
pub struct TransferLease {
    pub id: String,
}

pub struct WorldsClient {
    http: reqwest::Client,
    base: String,
    vault: Arc<dyn SecretStore>,
    token: Arc<dyn Token>,
    device_name: String,
    /// The device key of an account (by [`key_name`]) in this run.
    key: Mutex<Option<(String, SecretKey)>>,
    /// The service said the key is revoked or another account's: the next
    /// registration makes a new one. No other refusal replaces a key.
    key_lost: std::sync::atomic::AtomicBool,
    /// Seconds the service's clock is ahead of this computer's, learned from
    /// a proof refused for its time: proofs are dated by the service's clock.
    clock_offset: std::sync::atomic::AtomicI64,
    /// The access token's account was registered with this key in this run,
    /// and the device id the service gave it.
    registered: Mutex<Option<(String, String)>>,
}

fn proof_hash(token: &str) -> String {
    B64.encode(Sha256::digest(token.as_bytes()))
}

/// The list of relays for an interface in `language`; a tag with anything but letters,
/// digits and `-` is left out.
fn relays_path(language: &str) -> String {
    let fits = (1..=35).contains(&language.len())
        && language
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || b == b'-');
    if fits {
        format!("/v1/relays?lang={language}")
    } else {
        "/v1/relays".to_owned()
    }
}

/// `url` on the way in use: worlds.lapi.sh moves to the edge in use,
/// a test build's server stays. A DPoP proof still names the service's own
/// address, the one it checks on every way.
fn on_way(url: &str) -> String {
    url::Url::parse(url).map_or_else(
        |_| url.to_owned(),
        |parsed| crate::routes::on_way(crate::routes::Service::Worlds, &parsed).into(),
    )
}

/// A DPoP proof (RFC 9449) for one request, signed with `key`.
pub fn dpop(key: &SecretKey, method: &str, url: &str, token: &str, now: i64) -> String {
    let header = json!({
        "typ": "dpop+jwt",
        "alg": "EdDSA",
        "jwk": {"kty": "OKP", "crv": "Ed25519", "x": B64.encode(key.public().as_bytes())},
    });
    let payload = json!({
        "jti": uuid::Uuid::new_v4().to_string(),
        "htm": method,
        "htu": url,
        "iat": now,
        "ath": proof_hash(token),
    });
    let head = B64.encode(header.to_string());
    let body = B64.encode(payload.to_string());
    let signature = key.sign(format!("{head}.{body}").as_bytes());
    format!("{head}.{body}.{}", B64.encode(signature.to_bytes()))
}

/// The time of an HTTP `Date` header, in Unix seconds.
fn service_time(date: &str) -> Option<i64> {
    chrono::DateTime::parse_from_rfc2822(date.trim())
        .ok()
        .map(|t| t.timestamp())
}

/// How far ahead the service's clock is, when it differs from the `used`
/// offset by more than half a proof's leeway; none otherwise.
fn clock_offset(server_now: i64, local_now: i64, used: i64) -> Option<i64> {
    let offset = server_now.checked_sub(local_now)?;
    (offset.checked_sub(used)?.unsigned_abs() > 30).then_some(offset)
}

/// The ping to a guest in the world, as the host's launcher measures it.
#[derive(Debug, Clone, PartialEq, Eq, serde::Serialize)]
pub struct GuestPing {
    /// The guest's admission.
    pub id: String,
    pub ms: u32,
    /// Straight between the two computers, past the relay.
    pub direct: bool,
}

impl WorldsClient {
    pub fn new(
        app_version: &str,
        base: &str,
        vault: Arc<dyn SecretStore>,
        token: Arc<dyn Token>,
        device_name: &str,
    ) -> Result<Self, String> {
        let http = crate::launcher_account::our_client(app_version, base)?;
        // A name the service accepts: one short line.
        let device_name: String = device_name
            .chars()
            .filter(|c| !c.is_control())
            .take(48)
            .collect();
        Ok(Self {
            http,
            base: base.trim_end_matches('/').to_owned(),
            vault,
            token,
            device_name: if device_name.trim().is_empty() {
                "Launcher".to_owned()
            } else {
                device_name.trim().to_owned()
            },
            key: Mutex::new(None),
            key_lost: std::sync::atomic::AtomicBool::new(false),
            clock_offset: std::sync::atomic::AtomicI64::new(0),
            registered: Mutex::new(None),
        })
    }

    /// The account's keys as the credential store keeps them; an error when
    /// it could not be read, so a key kept there is never written over.
    fn stored_keys(&self) -> Result<BTreeMap<String, String>, ()> {
        let Some(text) = self.vault.get(DEVICE_KEY).map_err(|_| ())? else {
            return Ok(BTreeMap::new());
        };
        let keys: BTreeMap<String, String> =
            serde_json::from_str(text.expose()).unwrap_or_default();
        Ok(keys
            .into_iter()
            .filter(|(name, key)| name.len() == 32 && key.len() == 64)
            .take(MAX_DEVICE_KEYS)
            .collect())
    }

    /// The account's device key: from the credential store, or made now.
    fn device_key(&self, account: &str) -> Result<SecretKey, Problem> {
        let name = key_name(account);
        if let Some((cached, key)) = lock(&self.key).clone()
            && cached == name
        {
            return Ok(key);
        }
        let stored = self.stored_keys().map(|keys| {
            keys.get(&name).and_then(|hex_key| {
                let bytes: [u8; 32] = hex::decode(hex_key).ok()?.try_into().ok()?;
                Some(SecretKey::from_bytes(&bytes))
            })
        });
        let key = match stored {
            Ok(Some(key)) => key,
            Ok(None) => return self.new_device_key(account),
            // A store that did not answer keeps its key: this run uses its own.
            Err(()) => SecretKey::generate(),
        };
        *lock(&self.key) = Some((name, key.clone()));
        Ok(key)
    }

    fn new_device_key(&self, account: &str) -> Result<SecretKey, Problem> {
        let name = key_name(account);
        let key = SecretKey::generate();
        // Without the vault the key lives for this run: the device is then
        // registered again next time.
        if let Ok(mut keys) = self.stored_keys() {
            if keys.len() >= MAX_DEVICE_KEYS && !keys.contains_key(&name) {
                keys.clear();
            }
            keys.insert(name.clone(), hex::encode(key.to_bytes()));
            if let Ok(text) = serde_json::to_string(&keys) {
                let _ = self.vault.put(DEVICE_KEY, &SecretString::new(text));
            }
        }
        *lock(&self.key) = Some((name, key.clone()));
        *lock(&self.registered) = None;
        Ok(key)
    }

    async fn send(
        &self,
        method: reqwest::Method,
        path: &str,
        body: Option<&Value>,
        proof: Proof,
        token: &SecretString,
    ) -> Result<Value, Problem> {
        self.send_within(method, path, body, proof, token, MAX_RESPONSE_BYTES)
            .await
    }

    async fn send_within(
        &self,
        method: reqwest::Method,
        path: &str,
        body: Option<&Value>,
        proof: Proof,
        token: &SecretString,
        max: usize,
    ) -> Result<Value, Problem> {
        let url = format!("{}{path}", self.base);
        // A proof refused for its time is made once more by the service's
        // clock, read from its answer.
        let mut retried = false;
        loop {
            let mut request = self
                .http
                .request(method.clone(), on_way(&url))
                .bearer_auth(token.expose())
                .header(reqwest::header::ACCEPT, "application/json");
            let mut offset = 0;
            if proof == Proof::Device {
                let account = account_of(token.expose()).ok_or(Problem::SignedOut)?;
                let key = self.device_key(&account)?;
                offset = self.clock_offset.load(std::sync::atomic::Ordering::Relaxed);
                let now = chrono::Utc::now().timestamp().saturating_add(offset);
                request = request.header(
                    "dpop",
                    dpop(&key, method.as_str(), &url, token.expose(), now),
                );
            }
            if let Some(body) = body {
                request = request.json(body);
            }
            let response = crate::connectivity::send(request)
                .await
                .map_err(|_| Problem::Network)?;
            let status = response.status();
            let server_now = response
                .headers()
                .get(reqwest::header::DATE)
                .and_then(|v| v.to_str().ok())
                .and_then(service_time);
            let bytes = crate::launcher_account::body_within(response, max)
                .await
                .map_err(|e| match e {
                    crate::launcher_account::BodyError::Network => Problem::Network,
                    crate::launcher_account::BodyError::TooLarge => Problem::Server,
                })?;
            let value: Value = serde_json::from_slice(&bytes).unwrap_or(Value::Null);
            if status.is_success() {
                return Ok(value);
            }
            if let Some(code) = value.get("error").and_then(Value::as_str) {
                if matches!(code, "device_revoked" | "device_key_taken") {
                    self.key_lost
                        .store(true, std::sync::atomic::Ordering::Relaxed);
                }
                if code == "invalid_proof"
                    && let Some(server_now) = server_now
                {
                    let local_now = chrono::Utc::now().timestamp();
                    if !retried && let Some(learned) = clock_offset(server_now, local_now, offset) {
                        self.clock_offset
                            .store(learned, std::sync::atomic::Ordering::Relaxed);
                        retried = true;
                        continue;
                    }
                    if clock_offset(server_now, local_now, 0).is_some() {
                        return Err(Problem::Clock);
                    }
                }
                return Err(Problem::from_code(code));
            }
            return Err(match status.as_u16() {
                401 => Problem::SignedOut,
                429 => Problem::TooMany,
                404 => Problem::NotFound,
                _ => Problem::Server,
            });
        }
    }

    /// The catalog as it answers the player signed in, who opens a world to friends.
    pub async fn catalog<'a>(
        &self,
        client: &'a crate::mods::Client,
    ) -> crate::mods::HostCatalog<'a> {
        let host = self.token.token().await.ok().and_then(|token| {
            Some(crate::mods::Host {
                account: account_of(token.expose())?,
                token,
            })
        });
        crate::mods::HostCatalog { client, host }
    }

    /// Registers the device key with the token's account, once per run and
    /// account (a new sign-in may be another account).
    async fn register(&self, token: &SecretString) -> Result<(), Problem> {
        let marker = account_of(token.expose()).ok_or(Problem::SignedOut)?;
        if lock(&self.registered)
            .as_ref()
            .is_some_and(|(account, _)| *account == marker)
        {
            return Ok(());
        }
        let body = json!({ "name": self.device_name });
        self.key_lost
            .store(false, std::sync::atomic::Ordering::Relaxed);
        let mut answer = self
            .send(
                reqwest::Method::POST,
                "/v1/devices",
                Some(&body),
                Proof::Device,
                token,
            )
            .await;
        if answer == Err(Problem::Device)
            && self
                .key_lost
                .swap(false, std::sync::atomic::Ordering::Relaxed)
        {
            // Revoked, or the key belongs to another account: a new key. A
            // proof refused for the clock keeps it.
            self.new_device_key(&marker)?;
            answer = self
                .send(
                    reqwest::Method::POST,
                    "/v1/devices",
                    Some(&body),
                    Proof::Device,
                    token,
                )
                .await;
        }
        let device: Device = serde_json::from_value(answer?).map_err(|_| Problem::Server)?;
        *lock(&self.registered) = Some((marker, device.id));
        Ok(())
    }

    async fn call<T: DeserializeOwned>(
        &self,
        method: reqwest::Method,
        path: &str,
        body: Option<Value>,
        proof: Proof,
    ) -> Result<T, Problem> {
        self.call_within(method, path, body, proof, MAX_RESPONSE_BYTES)
            .await
    }

    async fn call_within<T: DeserializeOwned>(
        &self,
        method: reqwest::Method,
        path: &str,
        body: Option<Value>,
        proof: Proof,
        max: usize,
    ) -> Result<T, Problem> {
        let token = self.token.token().await?;
        if proof == Proof::Device {
            self.register(&token).await?;
        }
        let mut answer = self
            .send_within(method.clone(), path, body.as_ref(), proof, &token, max)
            .await;
        if proof == Proof::Device && answer == Err(Problem::Device) {
            *lock(&self.registered) = None;
            self.register(&token).await?;
            answer = self
                .send_within(method, path, body.as_ref(), proof, &token, max)
                .await;
        }
        serde_json::from_value(answer?).map_err(|_| Problem::Server)
    }

    /// The account's computers, and which one is this.
    pub async fn devices(&self) -> Result<(Vec<Device>, Option<String>), Problem> {
        let token = self.token.token().await?;
        // At the account's limit the list still shows, to take one off.
        match self.register(&token).await {
            Ok(()) | Err(Problem::Limit) => {}
            Err(problem) => return Err(problem),
        }
        let current = lock(&self.registered).as_ref().map(|(_, id)| id.clone());
        let devices = self
            .call(reqwest::Method::GET, "/v1/devices", None, Proof::No)
            .await?;
        Ok((devices, current))
    }

    /// Signs another computer out of worlds: the worlds it hosts close.
    pub async fn revoke_device(&self, device: &str) -> Result<(), Problem> {
        let _: Value = self
            .call(
                reqwest::Method::DELETE,
                &format!("/v1/devices/{}", id(device)?),
                None,
                Proof::No,
            )
            .await?;
        Ok(())
    }

    /// Everything worlds keeps about the account.
    pub async fn export(&self) -> Result<Value, Problem> {
        let token = self.token.token().await?;
        self.send_within(
            reqwest::Method::GET,
            "/v1/export",
            None,
            Proof::No,
            &token,
            MAX_EXPORT_BYTES,
        )
        .await
    }

    pub async fn rooms(&self) -> Result<Vec<Room>, Problem> {
        self.call(reqwest::Method::GET, "/v1/rooms", None, Proof::No)
            .await
    }

    pub async fn room(&self, room: &str) -> Result<Room, Problem> {
        self.call(
            reqwest::Method::GET,
            &format!("/v1/rooms/{}", id(room)?),
            None,
            Proof::No,
        )
        .await
    }

    pub async fn create_room(
        &self,
        name: &str,
        description: &str,
        world: &str,
        minecraft: &str,
        kind: RoomKind,
    ) -> Result<Room, Problem> {
        let body = json!({
            "name": name,
            "description": description,
            "world": world,
            "minecraft": minecraft,
            "kind": kind,
        });
        self.call(reqwest::Method::POST, "/v1/rooms", Some(body), Proof::No)
            .await
    }

    /// Renames or describes a room, if `revision` is still the current one.
    pub async fn update_room(
        &self,
        room: &str,
        revision: i64,
        name: &str,
        description: &str,
    ) -> Result<Room, Problem> {
        let body = json!({ "revision": revision, "name": name, "description": description });
        self.call(
            reqwest::Method::PATCH,
            &format!("/v1/rooms/{}", id(room)?),
            Some(body),
            Proof::No,
        )
        .await
    }

    /// Sets or (with none) takes away the room's picture, if `revision` is
    /// still the current one.
    pub async fn set_room_icon(
        &self,
        room: &str,
        revision: i64,
        icon: Option<&RoomIcon>,
    ) -> Result<Room, Problem> {
        if icon.is_some_and(|i| !i.valid()) {
            return Err(Problem::Invalid);
        }
        let body = json!({ "revision": revision, "icon": icon });
        self.call(
            reqwest::Method::PATCH,
            &format!("/v1/rooms/{}", id(room)?),
            Some(body),
            Proof::No,
        )
        .await
    }

    /// Deletes a room for everyone (its owner only).
    pub async fn delete_room(&self, room: &str) -> Result<(), Problem> {
        let _: Value = self
            .call(
                reqwest::Method::DELETE,
                &format!("/v1/rooms/{}", id(room)?),
                None,
                Proof::No,
            )
            .await?;
        Ok(())
    }

    pub async fn members(&self, room: &str) -> Result<Vec<Member>, Problem> {
        self.call(
            reqwest::Method::GET,
            &format!("/v1/rooms/{}/members", id(room)?),
            None,
            Proof::No,
        )
        .await
    }

    /// What happened lately in all the account's rooms, or in one.
    pub async fn activity(&self, room: Option<&str>) -> Result<Vec<Activity>, Problem> {
        let path = match room {
            Some(room) => format!("/v1/rooms/{}/activity", id(room)?),
            None => "/v1/activity".to_owned(),
        };
        let events = self
            .call(reqwest::Method::GET, &path, None, Proof::No)
            .await?;
        Ok(sane_activity(events))
    }

    /// Removes, bans or unbans a member.
    pub async fn moderate(&self, room: &str, account: &str, action: &str) -> Result<(), Problem> {
        if !matches!(action, "remove" | "ban" | "unban") {
            return Err(Problem::Invalid);
        }
        let _: Value = self
            .call(
                reqwest::Method::POST,
                &format!("/v1/rooms/{}/members/{}/{action}", id(room)?, id(account)?),
                None,
                Proof::No,
            )
            .await?;
        Ok(())
    }

    pub async fn leave(&self, room: &str) -> Result<(), Problem> {
        let _: Value = self
            .call(
                reqwest::Method::POST,
                &format!("/v1/rooms/{}/leave", id(room)?),
                None,
                Proof::No,
            )
            .await?;
        Ok(())
    }

    pub async fn create_invite(
        &self,
        room: &str,
        hours: u32,
        uses: u32,
    ) -> Result<NewInvite, Problem> {
        self.call(
            reqwest::Method::POST,
            &format!("/v1/rooms/{}/invites", id(room)?),
            Some(json!({ "hours": hours, "uses": uses })),
            Proof::No,
        )
        .await
    }

    pub async fn preview(&self, code: &str) -> Result<Preview, Problem> {
        self.call(
            reqwest::Method::POST,
            "/v1/invites/preview",
            Some(json!({ "code": invite_code(code)? })),
            Proof::No,
        )
        .await
    }

    pub async fn redeem(&self, code: &str) -> Result<Room, Problem> {
        self.call(
            reqwest::Method::POST,
            "/v1/invites/redeem",
            Some(json!({ "code": invite_code(code)? })),
            Proof::No,
        )
        .await
    }

    #[allow(clippy::too_many_arguments)]
    pub async fn start_session(
        &self,
        room: &str,
        endpoint: &str,
        max_players: u32,
        pack: Option<&SessionPack>,
        gates: &[Gate],
        custom_mods: bool,
        minecraft: Option<&str>,
    ) -> Result<Session, Problem> {
        let mut body = json!({ "endpoint": endpoint, "maxPlayers": max_players });
        if let Some(pack) = pack {
            body["pack"] = json!(pack);
        }
        if !gates.is_empty() {
            body["gates"] = json!(gates);
        }
        if custom_mods {
            body["customMods"] = json!(true);
        }
        if let Some(minecraft) = minecraft {
            body["minecraft"] = json!(minecraft);
        }
        self.call(
            reqwest::Method::POST,
            &format!("/v1/rooms/{}/sessions", id(room)?),
            Some(body),
            Proof::Device,
        )
        .await
    }

    /// Keeps the lease; `players` is everyone on the world server now.
    /// The relays of worlds with friends, the first one the default, and
    /// where they stand as the service says, the cities named in the interface's
    /// language (read by [`super::relays::places`]).
    pub async fn relays(&self) -> Result<(Vec<String>, Value), Problem> {
        #[derive(Deserialize)]
        struct Listed {
            relays: Vec<String>,
            #[serde(default)]
            places: Value,
        }
        let listed: Listed = self
            .call(
                reqwest::Method::GET,
                &relays_path(&self.token.language()),
                None,
                Proof::No,
            )
            .await?;
        Ok((listed.relays, listed.places))
    }

    /// Puts this computer's transfer `endpoint` (stage 6) on the
    /// relay's list for a code's lifetime.
    pub async fn transfer_start(&self, endpoint: &str) -> Result<TransferLease, Problem> {
        let lease: TransferLease = self
            .call(
                reqwest::Method::POST,
                "/v1/transfers",
                Some(json!({ "endpoint": endpoint })),
                Proof::Device,
            )
            .await?;
        id(&lease.id)?;
        Ok(lease)
    }

    /// The phone's `endpoint` joins the transfer of the computer's `giver`.
    pub async fn transfer_join(&self, giver: &str, endpoint: &str) -> Result<(), Problem> {
        let _: Value = self
            .call(
                reqwest::Method::POST,
                "/v1/transfers/join",
                Some(json!({ "giver": giver, "endpoint": endpoint })),
                Proof::Device,
            )
            .await?;
        Ok(())
    }

    pub async fn transfer_renew(&self, transfer: &str) -> Result<(), Problem> {
        let _: Value = self
            .call(
                reqwest::Method::POST,
                &format!("/v1/transfers/{}/renew", id(transfer)?),
                None,
                Proof::Device,
            )
            .await?;
        Ok(())
    }

    pub async fn transfer_end(&self, transfer: &str) -> Result<(), Problem> {
        let _: Value = self
            .call(
                reqwest::Method::POST,
                &format!("/v1/transfers/{}/end", id(transfer)?),
                None,
                Proof::Device,
            )
            .await?;
        Ok(())
    }

    /// Offers hosting custody of a stopped `kind = world` room to another
    /// active member of the room.
    #[allow(clippy::too_many_arguments)]
    pub async fn handoff_start(
        &self,
        room: &str,
        target_account: &str,
        manifest_sha256: &str,
        total_bytes: i64,
        file_count: i64,
        endpoint: &str,
        gates: &[Gate],
    ) -> Result<HandoffSummary, Problem> {
        let mut body = json!({
            "targetAccount": id(target_account)?,
            "manifestSha256": manifest_sha256,
            "totalBytes": total_bytes,
            "fileCount": file_count,
            "endpoint": endpoint,
        });
        if !gates.is_empty() {
            body["gates"] = json!(gates);
        }
        let summary: HandoffSummary = self
            .call(
                reqwest::Method::POST,
                &format!("/v1/rooms/{}/handoffs", id(room)?),
                Some(body),
                Proof::Device,
            )
            .await?;
        id(&summary.id)?;
        Ok(summary)
    }

    /// Accepts an offered host handoff and registers the target's iroh endpoint.
    pub async fn handoff_accept(
        &self,
        room: &str,
        handoff: &str,
        endpoint: &str,
    ) -> Result<HandoffSummary, Problem> {
        self.call(
            reqwest::Method::POST,
            &format!("/v1/rooms/{}/handoffs/{}/accept", id(room)?, id(handoff)?),
            Some(json!({ "endpoint": endpoint })),
            Proof::Device,
        )
        .await
    }

    /// Renews an active host handoff lease and retrieves the latest state and
    /// accepted taker endpoint.
    pub async fn handoff_renew(&self, room: &str, handoff: &str) -> Result<HandoffRenew, Problem> {
        self.call(
            reqwest::Method::POST,
            &format!("/v1/rooms/{}/handoffs/{}/renew", id(room)?, id(handoff)?),
            None,
            Proof::Device,
        )
        .await
    }

    /// Atomically commits a verified host handoff on worlds.lapi.sh.
    pub async fn handoff_commit(
        &self,
        room: &str,
        handoff: &str,
        target_world: &str,
        manifest_sha256: &str,
    ) -> Result<Room, Problem> {
        self.call(
            reqwest::Method::POST,
            &format!("/v1/rooms/{}/handoffs/{}/commit", id(room)?, id(handoff)?),
            Some(json!({
                "targetWorld": id(target_world)?,
                "manifestSha256": manifest_sha256,
            })),
            Proof::Device,
        )
        .await
    }

    /// Cancels a live host handoff before commit (allowed for source or target).
    pub async fn handoff_cancel(&self, room: &str, handoff: &str) -> Result<(), Problem> {
        let _: Value = self
            .call(
                reqwest::Method::POST,
                &format!("/v1/rooms/{}/handoffs/{}/cancel", id(room)?, id(handoff)?),
                None,
                Proof::No,
            )
            .await?;
        Ok(())
    }

    /// `restarting`: the server restarts after a crash, said only
    /// while it does and once after, as older services refuse the word.
    /// `guests`: the ping to each guest and whether it goes past the relay.
    pub async fn renew(
        &self,
        session: &str,
        players: u32,
        restarting: Option<bool>,
        guests: &[GuestPing],
    ) -> Result<Renewal, Problem> {
        let mut body = json!({ "players": players });
        if let Some(restarting) = restarting {
            body["restarting"] = json!(restarting);
        }
        if !guests.is_empty() {
            body["guests"] = json!(guests);
        }
        self.call(
            reqwest::Method::POST,
            &format!("/v1/sessions/{}/renew", id(session)?),
            Some(body),
            Proof::Device,
        )
        .await
    }

    pub async fn stop_session(&self, session: &str) -> Result<(), Problem> {
        let _: Value = self
            .call(
                reqwest::Method::POST,
                &format!("/v1/sessions/{}/stop", id(session)?),
                None,
                Proof::Device,
            )
            .await?;
        Ok(())
    }

    /// A ticket for one game connection of this computer's tunnel `endpoint`;
    /// `rtts` (milliseconds by relay) choose the host's gate.
    pub async fn ticket(
        &self,
        room: &str,
        endpoint: &str,
        rtts: &super::relays::Times,
    ) -> Result<TicketGrant, Problem> {
        let mut body = json!({ "endpoint": endpoint });
        if !rtts.is_empty() {
            body["rttMs"] = json!(rtts);
        }
        self.call(
            reqwest::Method::POST,
            &format!("/v1/rooms/{}/tickets", id(room)?),
            Some(body),
            Proof::Device,
        )
        .await
    }

    /// The host consumes a guest's ticket; `peer` is the guest's tunnel key.
    pub async fn admit(
        &self,
        session: &str,
        ticket: &str,
        peer: &str,
    ) -> Result<Admission, Problem> {
        self.call(
            reqwest::Method::POST,
            &format!("/v1/sessions/{}/admissions", id(session)?),
            Some(json!({ "ticket": ticket, "peer": peer })),
            Proof::Device,
        )
        .await
    }

    pub async fn release(&self, session: &str, admission: &str) -> Result<(), Problem> {
        let _: Value = self
            .call(
                reqwest::Method::POST,
                &format!(
                    "/v1/sessions/{}/admissions/{}/release",
                    id(session)?,
                    id(admission)?
                ),
                None,
                Proof::Device,
            )
            .await?;
        Ok(())
    }

    /// Tells the room's feed a player made an advancement in the hosted
    /// world. The service keeps one a player a minute.
    pub async fn advancement(&self, session: &str, made: &Advancement) -> Result<(), Problem> {
        let _: Value = self
            .call(
                reqwest::Method::POST,
                &format!("/v1/sessions/{}/advancements", id(session)?),
                Some(serde_json::to_value(made).map_err(|_| Problem::Server)?),
                Proof::Device,
            )
            .await?;
        Ok(())
    }

    /// Keeps the room's quest book at the service: `book` is the
    /// outline of `quests::outline::body`. Returns its SHA-256 as the
    /// service names it.
    pub async fn quest_book(&self, session: &str, book: Value) -> Result<String, Problem> {
        let kept: KeptBook = self
            .call(
                reqwest::Method::PUT,
                &format!("/v1/sessions/{}/quests/book", id(session)?),
                Some(book),
                Proof::Device,
            )
            .await?;
        Ok(kept.book)
    }

    /// Keeps a member's progress in the room's book; false when the service
    /// took one of theirs within the minute. A refusal (`book_missing`) asks
    /// for the book first.
    pub async fn quest_progress(
        &self,
        session: &str,
        sent: &QuestProgress,
    ) -> Result<bool, Problem> {
        let kept: Kept = self
            .call(
                reqwest::Method::PUT,
                &format!("/v1/sessions/{}/quests/progress", id(session)?),
                Some(serde_json::to_value(sent).map_err(|_| Problem::Server)?),
                Proof::Device,
            )
            .await?;
        Ok(kept.kept)
    }

    /// A room's book as the service keeps it, and its members' progress.
    pub async fn room_quests(&self, room: &str) -> Result<RoomQuests, Problem> {
        self.call_within(
            reqwest::Method::GET,
            &format!("/v1/rooms/{}/quests", id(room)?),
            None,
            Proof::No,
            MAX_QUESTS_BYTES,
        )
        .await
    }

    /// The owner shows the room's quests to its members, or keeps them to the
    /// host's launcher (which drops what the service kept of them).
    pub async fn share_quests(&self, room: &str, shared: bool) -> Result<(), Problem> {
        let _: Value = self
            .call(
                reqwest::Method::PUT,
                &format!("/v1/rooms/{}/quests/shared", id(room)?),
                Some(json!({ "shared": shared })),
                Proof::No,
            )
            .await?;
        Ok(())
    }

    /// The body of a room's book, to be read by `quests::outline::read`.
    pub async fn room_quest_book(&self, room: &str) -> Result<Value, Problem> {
        self.call_within(
            reqwest::Method::GET,
            &format!("/v1/rooms/{}/quests/book", id(room)?),
            None,
            Proof::No,
            MAX_QUESTS_BYTES,
        )
        .await
    }

    /// Asks the relay to carry this guest's tunnel key; returns seconds left.
    pub async fn enroll(&self, room: &str, endpoint: &str) -> Result<i64, Problem> {
        let enrolled: Enrolled = self
            .call(
                reqwest::Method::POST,
                &format!("/v1/rooms/{}/relay", id(room)?),
                Some(json!({ "endpoint": endpoint })),
                Proof::Device,
            )
            .await?;
        Ok(enrolled.ttl)
    }

    /// This computer stands by for the owner's world kept open, or renews
    /// that; the answer carries a member's wake.
    pub async fn stand_by(&self, room: &str) -> Result<Standby, Problem> {
        self.call(
            reqwest::Method::POST,
            &format!("/v1/rooms/{}/standby", id(room)?),
            None,
            Proof::Device,
        )
        .await
    }

    /// Stops standing by: the world reads as closed at once.
    pub async fn end_standby(&self, room: &str) -> Result<(), Problem> {
        let _: Value = self
            .call(
                reqwest::Method::DELETE,
                &format!("/v1/rooms/{}/standby", id(room)?),
                None,
                Proof::Device,
            )
            .await?;
        Ok(())
    }

    /// A member's "Join" on a sleeping world.
    pub async fn wake(&self, room: &str) -> Result<Woken, Problem> {
        #[derive(Deserialize)]
        struct Answer {
            state: Woken,
        }
        let answer: Answer = self
            .call(
                reqwest::Method::POST,
                &format!("/v1/rooms/{}/wake", id(room)?),
                None,
                Proof::Device,
            )
            .await?;
        Ok(answer.state)
    }

    /// Listens to the service's live events for this account until the
    /// connection ends (its token ran out, the network went); `wake` is told
    /// the room of each ask to wake. Only a computer that stands by listens;
    /// dropping the future closes the connection.
    pub async fn listen_for_wakes(
        &self,
        wake: &(dyn Fn(String) + Send + Sync),
    ) -> Result<(), Problem> {
        use futures_util::{SinkExt as _, StreamExt as _};
        use tokio_tungstenite::tungstenite::Message as Ws;
        use tokio_tungstenite::tungstenite::client::IntoClientRequest;
        let token = self.token.token().await?;
        let url = on_way(&format!("{}/v1/live", self.base.replacen("http", "ws", 1)));
        let mut request = url.into_client_request().map_err(|_| Problem::Server)?;
        request.headers_mut().insert(
            "authorization",
            format!("Bearer {}", token.expose())
                .parse()
                .map_err(|_| Problem::Server)?,
        );
        let config = tokio_tungstenite::tungstenite::protocol::WebSocketConfig::default()
            .max_message_size(Some(16 * 1024))
            .max_frame_size(Some(16 * 1024));
        let tls = live_tls(&self.base)?.map(tokio_tungstenite::Connector::Rustls);
        let (socket, _) =
            tokio_tungstenite::connect_async_tls_with_config(request, Some(config), false, tls)
                .await
                .map_err(|_| Problem::Network)?;
        let (mut out, mut incoming) = socket.split();
        loop {
            // The service pings every 25 seconds.
            let frame = tokio::time::timeout(std::time::Duration::from_secs(90), incoming.next())
                .await
                .map_err(|_| Problem::Network)?;
            match frame {
                Some(Ok(Ws::Text(text))) => {
                    if let Some(room) = wake_of(&text) {
                        wake(room);
                    }
                }
                Some(Ok(Ws::Ping(data))) => {
                    let _ = out.send(Ws::Pong(data)).await;
                }
                Some(Ok(Ws::Close(_))) => return Ok(()),
                None | Some(Err(_)) => return Err(Problem::Network),
                Some(Ok(_)) => {}
            }
        }
    }
}

/// The room of a live event that asks this computer to wake its world.
fn wake_of(text: &str) -> Option<String> {
    let event: Value = serde_json::from_str(text).ok()?;
    if event.get("type")?.as_str()? != "wake" {
        return None;
    }
    let room = event.get("id")?.as_str()?;
    id(room).ok().map(str::to_owned)
}

/// TLS for the live connection with the system's certificate checks, as the
/// HTTPS client has them (none for a plain `ws://` test service).
fn live_tls(base: &str) -> Result<Option<Arc<rustls::ClientConfig>>, Problem> {
    use rustls_platform_verifier::BuilderVerifierExt;
    if !base.starts_with("https://") {
        return Ok(None);
    }
    let config = rustls::ClientConfig::builder_with_provider(Arc::new(
        rustls::crypto::aws_lc_rs::default_provider(),
    ))
    .with_safe_default_protocol_versions()
    .map_err(|_| Problem::Server)?
    .with_platform_verifier()
    .map_err(|_| Problem::Server)?
    .with_no_client_auth();
    Ok(Some(Arc::new(config)))
}

/// The account a token was issued to (`sub`), read without checking it: the
/// service checks the token, this only tells accounts apart.
/// The name of an account's device key in the store: no account id is kept.
fn key_name(account: &str) -> String {
    hex::encode(&Sha256::digest(format!("worlds-device/{account}").as_bytes())[..16])
}

fn account_of(token: &str) -> Option<String> {
    let payload = token.split('.').nth(1)?;
    let claims: Value = serde_json::from_slice(&B64.decode(payload).ok()?).ok()?;
    let sub = claims.get("sub")?.as_str()?;
    (!sub.is_empty() && sub.len() <= 128).then(|| sub.to_owned())
}

/// An ID that goes into a path: a canonical UUID, nothing else.
fn id(text: &str) -> Result<&str, Problem> {
    let canonical = uuid::Uuid::parse_str(text)
        .ok()
        .is_some_and(|u| u.hyphenated().to_string() == text);
    canonical.then_some(text).ok_or(Problem::Invalid)
}

/// An invite code as the service makes them: 22 base64url characters. A
/// pasted link or code with spaces around it is accepted.
pub fn invite_code(text: &str) -> Result<String, Problem> {
    let code = text.trim().rsplit(['/', '#', '=']).next().unwrap_or("");
    let shaped = code.len() == 22
        && code
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || b == b'-' || b == b'_');
    shaped
        .then(|| code.to_owned())
        .ok_or(Problem::InviteInvalid)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::auth::vault::MemoryStore;
    use crate::worlds::fake_service::{self, ROOM};

    #[test]
    fn only_a_wake_with_a_room_id_wakes() {
        let room = "0b6f2c1e-8d3a-4f5b-9c7d-2e1a3b4c5d6e";
        assert_eq!(
            wake_of(&format!(r#"{{"type":"wake","id":"{room}"}}"#)),
            Some(room.to_owned())
        );
        assert_eq!(
            wake_of(&format!(r#"{{"type":"room","id":"{room}"}}"#)),
            None
        );
        assert_eq!(wake_of(r#"{"type":"wake","id":"../v1/export"}"#), None);
        assert_eq!(wake_of(r#"{"type":"wake","id":7}"#), None);
        assert_eq!(wake_of("not json"), None);
    }

    #[test]
    fn the_relays_are_asked_for_in_the_interfaces_language() {
        assert_eq!(relays_path("pt-BR"), "/v1/relays?lang=pt-BR");
        for junk in ["", "ru&x=1", "a/../b", &"x".repeat(36)] {
            assert_eq!(relays_path(junk), "/v1/relays", "{junk}");
        }
    }

    struct Fixed(String);

    impl Token for Fixed {
        fn token(&self) -> BoxFuture<'_, Result<SecretString, Problem>> {
            let token = self.0.clone();
            Box::pin(async move { Ok(SecretString::new(token)) })
        }
    }

    const OWNER: &str = "11111111-1111-4111-8111-111111111111";
    const OTHER: &str = "22222222-2222-4222-8222-222222222222";

    #[test]
    fn a_room_keeps_only_an_icon_the_interface_can_draw() {
        let room = |icon: Value| {
            serde_json::from_value::<Room>(json!({
                "id": ROOM, "name": "Island", "minecraft": "1.21.1", "revision": 1,
                "owner": OWNER, "ownerNick": "Kira", "role": "member", "members": 2,
                "hosting": false, "online": 0, "maxPlayers": 8, "created": 1, "updated": 1,
                "icon": icon,
            }))
            .unwrap()
            .icon
        };
        assert_eq!(
            room(json!({"key": "grass_block", "ground": "#dcefe2"})),
            Some(RoomIcon {
                key: "grass_block".into(),
                ground: "#dcefe2".into()
            })
        );
        for junk in [
            json!(null),
            json!("grass_block"),
            json!({"key": "grass_block", "ground": "url(https://x.test/a.png)"}),
            json!({"key": "grass_block", "ground": "red"}),
            json!({"key": "Grass", "ground": "#dcefe2"}),
            json!({"key": "a", "ground": "#dcefe2", "extra": 1}),
        ] {
            assert_eq!(room(junk.clone()), None, "{junk}");
        }
    }

    #[test]
    fn a_feed_keeps_only_events_it_can_tell() {
        let event = |room: &str, kind: &str, at: i64, nick: Option<&str>| Activity {
            room: room.to_owned(),
            kind: kind.to_owned(),
            at,
            nick: nick.map(str::to_owned),
            advancement: None,
            title: None,
        };
        let sent = vec![
            event(OWNER, "opened", 10, None),
            event(OWNER, "came", 30, Some("Steve_1")),
            event("../v1/rooms", "came", 20, Some("Steve")),
            event(OWNER, "deleted", 20, None),
            event(OWNER, "<b>joined</b>", 20, None),
            event(OWNER, "came", 20, Some("Steve\u{202e}")),
            event(OWNER, "came", 20, Some("<img src=x>")),
            event(OWNER, "went", 0, Some("Steve")),
            event(OTHER, "joined", 20, Some("Alex")),
        ];
        let kept = sane_activity(sent);
        let told: Vec<_> = kept.iter().map(|e| (e.kind.as_str(), e.at)).collect();
        assert_eq!(told, [("came", 30), ("joined", 20), ("opened", 10)]);
        let many = vec![event(OWNER, "joined", 5, Some("Alex")); ACTIVITY_MAX + 10];
        assert_eq!(sane_activity(many).len(), ACTIVITY_MAX);
    }

    #[test]
    fn an_advancement_in_the_feed_carries_a_clean_title_and_id() {
        let made =
            |kind: &str, nick: Option<&str>, id: Option<&str>, title: Option<&str>| Activity {
                room: OWNER.to_owned(),
                kind: kind.to_owned(),
                at: 10,
                nick: nick.map(str::to_owned),
                advancement: id.map(str::to_owned),
                title: title.map(str::to_owned),
            };
        let diamonds = Some("minecraft:story/mine_diamond");
        let kept = sane_activity(vec![
            made(
                "advancement",
                Some("Steve"),
                diamonds,
                Some("§aDiamonds!\u{202e}"),
            ),
            made(
                "goal",
                Some("Steve"),
                Some("../etc:passwd"),
                Some("Far Lands"),
            ),
            made("challenge", Some("Steve"), None, None),
            made("goal", None, diamonds, Some("Nobody")),
            made("goal", Some("Steve"), diamonds, Some(&"x".repeat(81))),
            made("opened", None, diamonds, Some("Not mine")),
        ]);
        let told: Vec<_> = kept
            .iter()
            .map(|e| {
                (
                    e.kind.as_str(),
                    e.advancement.as_deref(),
                    e.title.as_deref(),
                )
            })
            .collect();
        assert_eq!(
            told,
            [
                ("advancement", diamonds, Some("Diamonds!")),
                ("goal", None, Some("Far Lands")),
                ("opened", None, None),
            ]
        );
    }

    #[test]
    fn a_quest_in_the_feed_carries_its_title_or_count_and_no_id() {
        let made = |kind: &str, nick: Option<&str>, id: Option<&str>, title: &str| Activity {
            room: OWNER.to_owned(),
            kind: kind.to_owned(),
            at: 10,
            nick: nick.map(str::to_owned),
            advancement: id.map(str::to_owned),
            title: Some(title.to_owned()),
        };
        let mut sent = vec![
            made(
                "quest",
                Some("Steve"),
                Some("minecraft:story/mine_diamond"),
                "\u{a7}6Getting Wood\u{202e}",
            ),
            made("quests", Some("Steve"), Some("minecraft:x"), "12"),
            made("quest", None, None, "Nobody"),
            made("quest", Some("Steve"), None, &"x".repeat(81)),
            made("quests", None, None, "3"),
        ];
        for junk in [
            "0", "07", "-3", "3 ", "12345", "", "three", "<b>3</b>", "\u{663}",
        ] {
            sent.push(made("quests", Some("Steve"), None, junk));
        }
        let told: Vec<_> = sane_activity(sent)
            .into_iter()
            .map(|e| (e.kind, e.advancement, e.title))
            .collect();
        assert_eq!(
            told,
            [
                ("quest".to_owned(), None, Some("Getting Wood".to_owned())),
                ("quests".to_owned(), None, Some("12".to_owned())),
            ]
        );
    }

    fn client(base: &str, vault: Arc<MemoryStore>, account: &str) -> WorldsClient {
        WorldsClient::new(
            "test",
            base,
            vault,
            Arc::new(Fixed(fake_service::token(account))),
            "Desk\u{7}top computer with a very long name that goes on and on",
        )
        .unwrap()
    }

    #[tokio::test]
    async fn a_wrong_clock_follows_the_service() {
        for ahead in [7200, -7200] {
            let fake = fake_service::start(&[(OWNER, "Kira", true)]).await;
            lock(&fake.world).clock = ahead;
            let client = client(&fake.base, Arc::new(MemoryStore::default()), OWNER);
            let (devices, current) = client.devices().await.unwrap();
            assert_eq!(devices.len(), 1);
            assert!(current.is_some());
            // The first proof was refused, the second made by the service's
            // clock; later ones start with it.
            let calls = lock(&fake.world).calls.clone();
            assert_eq!(
                calls,
                ["POST /v1/devices", "POST /v1/devices", "GET /v1/devices"]
            );
        }
        // Still refused by the service's own time: the player is told.
        let fake = fake_service::start(&[(OWNER, "Kira", true)]).await;
        lock(&fake.world).clock = 7200;
        lock(&fake.world).refuse_proofs = true;
        let wrong = client(&fake.base, Arc::new(MemoryStore::default()), OWNER);
        assert_eq!(wrong.devices().await.unwrap_err(), Problem::Clock);
        // A right clock is never blamed.
        lock(&fake.world).clock = 0;
        let right = client(&fake.base, Arc::new(MemoryStore::default()), OWNER);
        assert_eq!(right.devices().await.unwrap_err(), Problem::Device);
    }

    #[test]
    fn proofs_carry_the_key_the_request_and_the_token() {
        let key = SecretKey::from_bytes(&[9; 32]);
        let proof = dpop(&key, "POST", "https://worlds.lapi.sh/v1/x", "tok", 1000);
        let parts: Vec<&str> = proof.split('.').collect();
        assert_eq!(parts.len(), 3);
        let header: Value = serde_json::from_slice(&B64.decode(parts[0]).unwrap()).unwrap();
        let payload: Value = serde_json::from_slice(&B64.decode(parts[1]).unwrap()).unwrap();
        assert_eq!(header["typ"], "dpop+jwt");
        assert_eq!(header["alg"], "EdDSA");
        assert_eq!(header["jwk"]["x"], B64.encode(key.public().as_bytes()));
        assert_eq!(payload["htm"], "POST");
        assert_eq!(payload["htu"], "https://worlds.lapi.sh/v1/x");
        assert_eq!(payload["iat"], 1000);
        assert_eq!(payload["ath"], proof_hash("tok"));
        let signature: [u8; 64] = B64.decode(parts[2]).unwrap().try_into().unwrap();
        key.public()
            .verify(
                format!("{}.{}", parts[0], parts[1]).as_bytes(),
                &iroh::Signature::from_bytes(&signature),
            )
            .unwrap();
        let again = dpop(&key, "POST", "https://worlds.lapi.sh/v1/x", "tok", 1000);
        assert_ne!(proof, again, "a fresh jti each time");
    }

    #[test]
    fn an_invite_says_its_mods_and_whether_it_runs_when_the_service_does() {
        let shown = |extra: &str| -> Preview {
            serde_json::from_str(&format!(
                r#"{{"room":"{ROOM}","name":"Дом","ownerNick":"Steve","members":2,"minecraft":"1.21.1"{extra}}}"#
            ))
            .unwrap()
        };
        let older = shown("");
        assert_eq!((older.mods, older.hosting), (None, false));
        let now = shown(r#","mods":12,"hosting":true"#);
        assert_eq!((now.mods, now.hosting), (Some(12), true));
        let page = serde_json::to_value(&now).unwrap();
        assert_eq!(
            (&page["mods"], &page["hosting"]),
            (&json!(12), &json!(true))
        );
        assert_eq!(shown(r#","mods":null"#).mods, None);

        // A pack names its mods only when they were counted.
        let pack = SessionPack {
            version: "a".repeat(8),
            sha256: "0".repeat(64),
            mods: None,
        };
        assert!(serde_json::to_value(&pack).unwrap().get("mods").is_none());
        let counted = SessionPack {
            mods: Some(3),
            ..pack
        };
        assert_eq!(serde_json::to_value(&counted).unwrap()["mods"], 3);
    }

    #[test]
    fn paths_take_only_canonical_ids_and_codes_have_their_shape() {
        assert!(id(ROOM).is_ok());
        for junk in [
            "",
            "../v1/relay/allow",
            "6F1D3B8E-2C4A-4F7E-9B1A-0C2D3E4F5A6B",
            "x/y",
        ] {
            assert_eq!(id(junk), Err(Problem::Invalid), "{junk}");
        }
        let code = "AbCdEfGhIjKlMnOpQrSt_-";
        assert_eq!(invite_code(code).unwrap(), code);
        assert_eq!(invite_code(&format!("  {code}\n")).unwrap(), code);
        assert_eq!(
            invite_code(&format!("https://fenek.to/join#{code}")).unwrap(),
            code
        );
        for junk in ["", "short", &format!("{code}x"), "AbCdEfGhIjKlMnOpQrSt%2"] {
            assert_eq!(invite_code(junk), Err(Problem::InviteInvalid), "{junk}");
        }
        assert_eq!(
            account_of(&fake_service::token(OWNER)).as_deref(),
            Some(OWNER)
        );
        assert_eq!(account_of("not a token"), None);
        assert_eq!(Problem::from_code("superseded"), Problem::SessionEnded);
        assert_eq!(Problem::from_code("something new"), Problem::Refused);
        assert_eq!(Problem::NotMember.name(), "not_member");
    }

    #[tokio::test]
    async fn the_export_is_asked_with_the_accounts_token_only() {
        let fake = fake_service::start(&[(OWNER, "Owner", true)]).await;
        let owner = client(&fake.base, Arc::new(MemoryStore::default()), OWNER);
        let endpoint = "ab".repeat(32);
        owner.enroll(ROOM, &endpoint).await.unwrap();
        let data = owner.export().await.unwrap();
        assert_eq!(
            data["devices"][0]["name"],
            lock(&fake.world).device_list[0].2
        );
        // No device proof is needed, and none is registered for it.
        let stranger = client(&fake.base, Arc::new(MemoryStore::default()), OTHER);
        assert_eq!(stranger.export().await.unwrap_err(), Problem::SignedOut);
    }

    #[tokio::test]
    async fn the_device_is_registered_once_and_a_taken_key_is_replaced() {
        let fake = fake_service::start(&[(OWNER, "Owner", true), (OTHER, "Other", false)]).await;
        let vault = Arc::new(MemoryStore::default());
        let owner = client(&fake.base, Arc::clone(&vault), OWNER);
        let endpoint = "ab".repeat(32);
        owner.enroll(ROOM, &endpoint).await.unwrap();
        owner.enroll(ROOM, &endpoint).await.unwrap();
        let registrations = |fake: &fake_service::Fake| {
            lock(&fake.world)
                .calls
                .iter()
                .filter(|c| *c == "POST /v1/devices")
                .count()
        };
        assert_eq!(registrations(&fake), 1, "once per run and account");
        let keys = || -> BTreeMap<String, String> {
            serde_json::from_str(vault.get(DEVICE_KEY).unwrap().unwrap().expose()).unwrap()
        };
        let kept = keys();
        assert_eq!(kept.len(), 1);

        // Another account on the same computer keeps a key of its own: the
        // first account's key stays as it was.
        let other = client(&fake.base, Arc::clone(&vault), OTHER);
        assert_eq!(other.enroll(ROOM, &endpoint).await.unwrap(), 30);
        assert_eq!(registrations(&fake), 2);
        let both = keys();
        assert_eq!(both.len(), 2);
        assert!(kept.iter().all(|(name, key)| both.get(name) == Some(key)));
        assert_eq!(lock(&fake.world).devices.len(), 2);
        // The first account comes back to the same device, with no new one.
        let again = client(&fake.base, Arc::clone(&vault), OWNER);
        again.enroll(ROOM, &endpoint).await.unwrap();
        assert_eq!(lock(&fake.world).devices.len(), 2);

        // The registered device's proofs are accepted; refusals come back
        // by name.
        assert_eq!(
            other
                .start_session(ROOM, &endpoint, 8, None, &[], false, None)
                .await
                .unwrap_err(),
            Problem::Forbidden
        );
        assert_eq!(
            other
                .room("7f1d3b8e-2c4a-4f7e-9b1a-0c2d3e4f5a6b")
                .await
                .unwrap_err(),
            Problem::NotFound
        );
        assert_eq!(other.room("../relay").await.unwrap_err(), Problem::Invalid);
    }

    #[tokio::test]
    async fn the_device_list_marks_this_computer_and_revokes_others() {
        let fake = fake_service::start(&[(OWNER, "Owner", true)]).await;
        let laptop = client(&fake.base, Arc::new(MemoryStore::default()), OWNER);
        let desktop = client(&fake.base, Arc::new(MemoryStore::default()), OWNER);
        let (_, laptop_id) = laptop.devices().await.unwrap();
        let (devices, current) = desktop.devices().await.unwrap();
        assert_eq!(devices.len(), 2);
        let current = current.unwrap();
        assert_ne!(Some(&current), laptop_id.as_ref());
        assert!(devices.iter().any(|d| d.id == current));

        desktop
            .revoke_device(laptop_id.as_deref().unwrap())
            .await
            .unwrap();
        let (devices, _) = desktop.devices().await.unwrap();
        assert_eq!(devices.len(), 1);
        assert_eq!(
            desktop.revoke_device("../rooms").await.unwrap_err(),
            Problem::Invalid
        );
        assert_eq!(
            desktop
                .revoke_device("7f1d3b8e-2c4a-4f7e-9b1a-0c2d3e4f5a6b")
                .await
                .unwrap_err(),
            Problem::NotFound
        );
    }
}
