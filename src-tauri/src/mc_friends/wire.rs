//! What Minecraft's friends service sends and takes, read strictly.
//!
//! The service is not documented by Mojang; the shapes here are the ones the
//! game's own client (authlib 10.0.77 in Minecraft 26.3) reads and writes.
//! Everything from it is untrusted: a profile id is 32 hex digits, a name is
//! 1 to 16 characters of `[A-Za-z0-9_]`, a status is one of the known words.
//! An entry that breaks a rule is dropped, never shown in another form, and
//! each list keeps at most its bound. Nothing here is ever logged.

use serde::Serialize;
use serde_json::{Value, json};

/// Friends one list keeps at most.
pub const MAX_FRIENDS: usize = 1000;
/// Requests each way kept at most.
pub const MAX_REQUESTS: usize = 200;
/// Presence entries one answer gives at most (one per friend).
pub const MAX_PRESENCE: usize = MAX_FRIENDS;
/// The longest answer read; a longer one is refused before it is parsed.
pub const MAX_BYTES: usize = 1024 * 1024;

/// A Minecraft profile id as the launcher keeps it: 32 small hex digits.
pub fn profile_id(raw: &str) -> Option<String> {
    let plain: String = if raw.len() == 36 {
        // The dashed form, with dashes only where a UUID has them.
        let bytes = raw.as_bytes();
        if [8, 13, 18, 23].iter().any(|&i| bytes[i] != b'-') {
            return None;
        }
        raw.chars().filter(|&c| c != '-').collect()
    } else {
        raw.to_owned()
    };
    (plain.len() == 32 && plain.bytes().all(|b| b.is_ascii_hexdigit()))
        .then(|| plain.to_ascii_lowercase())
}

/// Whether `name` is a Minecraft player name: 1 to 16 of `[A-Za-z0-9_]`. The
/// same rule checks the "Add by Minecraft name" field before any request.
pub fn name_ok(name: &str) -> bool {
    (1..=16).contains(&name.len()) && name.bytes().all(|b| b.is_ascii_alphanumeric() || b == b'_')
}

/// One player in a list.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Person {
    pub id: String,
    pub name: String,
}

/// Friends and requests both ways.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Lists {
    pub friends: Vec<Person>,
    pub incoming: Vec<Person>,
    pub outgoing: Vec<Person>,
}

fn people(value: Option<&Value>, max: usize) -> Vec<Person> {
    let mut out: Vec<Person> = Vec::new();
    for entry in value.and_then(Value::as_array).into_iter().flatten() {
        if out.len() == max {
            break;
        }
        let (Some(id), Some(name)) = (
            entry
                .get("profileId")
                .and_then(Value::as_str)
                .and_then(profile_id),
            entry.get("name").and_then(Value::as_str),
        ) else {
            continue;
        };
        if !name_ok(name) || out.iter().any(|p| p.id == id) {
            continue;
        }
        out.push(Person {
            id,
            name: name.to_owned(),
        });
    }
    out
}

fn object(body: &[u8]) -> Option<Value> {
    if body.len() > MAX_BYTES {
        return None;
    }
    serde_json::from_slice::<Value>(body)
        .ok()
        .filter(Value::is_object)
}

/// The answer of `GET /friends` and `PUT /friends`. `None` when it is not a
/// JSON object at all; missing lists are empty.
pub fn parse_lists(body: &[u8]) -> Option<Lists> {
    let root = object(body)?;
    let friends = people(root.get("friends"), MAX_FRIENDS);
    // A player is in one place only: a friend is not also a request.
    let incoming: Vec<Person> = people(root.get("incomingRequests"), MAX_REQUESTS)
        .into_iter()
        .filter(|p| !friends.iter().any(|f| f.id == p.id))
        .collect();
    let outgoing = people(root.get("outgoingRequests"), MAX_REQUESTS)
        .into_iter()
        .filter(|p| !friends.iter().any(|f| f.id == p.id) && !incoming.iter().any(|i| i.id == p.id))
        .collect();
    Some(Lists {
        friends,
        incoming,
        outgoing,
    })
}

/// A friend's status, as the game shows it.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub enum Status {
    /// The game is open, not in a world.
    Online,
    /// In a single-player world.
    PlayingOffline,
    PlayingRealms,
    PlayingServer,
    /// In a world opened to friends: they can join it from the game's list.
    PlayingHostedServer,
    Offline,
}

impl Status {
    pub fn parse(word: &str) -> Option<Self> {
        Some(match word {
            "ONLINE" => Self::Online,
            "PLAYING_OFFLINE" => Self::PlayingOffline,
            "PLAYING_REALMS" => Self::PlayingRealms,
            "PLAYING_SERVER" => Self::PlayingServer,
            "PLAYING_HOSTED_SERVER" => Self::PlayingHostedServer,
            "OFFLINE" => Self::Offline,
            _ => return None,
        })
    }
}

/// One friend's status.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Presence {
    pub id: String,
    pub status: Status,
    /// When it last changed, in seconds since 1970, when the service said and
    /// it is a time between 2020 and an hour from `now`.
    pub since: Option<i64>,
}

/// The earliest time a status may carry: 2020-01-01.
const EARLIEST: i64 = 1_577_836_800;

/// The answer of `POST /presence`: the friends' statuses. `now` is the time
/// in seconds, which a status may not be more than an hour ahead of.
pub fn parse_presence(body: &[u8], now: i64) -> Option<Vec<Presence>> {
    let root = object(body)?;
    let mut out: Vec<Presence> = Vec::new();
    for entry in root
        .get("presence")
        .and_then(Value::as_array)
        .into_iter()
        .flatten()
    {
        if out.len() == MAX_PRESENCE {
            break;
        }
        let (Some(id), Some(status)) = (
            entry
                .get("profileId")
                .and_then(Value::as_str)
                .and_then(profile_id),
            entry
                .get("status")
                .and_then(Value::as_str)
                .and_then(Status::parse),
        ) else {
            continue;
        };
        if out.iter().any(|p| p.id == id) {
            continue;
        }
        let since = entry
            .get("lastUpdated")
            .and_then(Value::as_str)
            .filter(|t| t.len() <= 40)
            .and_then(|t| chrono::DateTime::parse_from_rfc3339(t).ok())
            .map(|t| t.timestamp())
            .filter(|&t| (EARLIEST..=now + 3600).contains(&t));
        out.push(Presence { id, status, since });
    }
    Some(out)
}

/// The two switches the game's settings have, "Friend list" and "Accept
/// friend requests".
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Prefs {
    pub friends: bool,
    pub accept_invites: bool,
}

fn toggle(value: Option<&Value>) -> Option<bool> {
    match value.and_then(Value::as_str)? {
        "ENABLED" => Some(true),
        "DISABLED" => Some(false),
        _ => None,
    }
}

/// `friendsPreferences` from the answer of `GET` or `POST /player/attributes`;
/// `None` when it is missing or not both known words.
pub fn parse_prefs(body: &[u8]) -> Option<Prefs> {
    let root = object(body)?;
    let prefs = root.get("friendsPreferences")?;
    Some(Prefs {
        friends: toggle(prefs.get("friends"))?,
        accept_invites: toggle(prefs.get("acceptInvites"))?,
    })
}

fn word(on: bool) -> &'static str {
    if on { "ENABLED" } else { "DISABLED" }
}

/// The body of `POST /player/attributes` that sets the two switches.
pub fn prefs_body(prefs: Prefs) -> Value {
    json!({
        "friendsPreferences": {
            "friends": word(prefs.friends),
            "acceptInvites": word(prefs.accept_invites),
        }
    })
}

/// The body of `POST /presence`. The launcher always says it is offline: the
/// game does the same when its "Share presence" option is "None", and still
/// gets the friends' statuses back. Friends never see the launcher as "Online".
pub fn presence_body() -> Value {
    json!({ "status": "OFFLINE" })
}

/// What one `PUT /friends` does.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Action {
    /// A request to a player by name.
    Ask(String),
    /// A request to a player by id; accepting an incoming request is this.
    Add(String),
    /// Removing a friend, declining an incoming request or taking back an
    /// outgoing one.
    Remove(String),
}

impl Action {
    /// The request body, or `None` when the name or id breaks the rules (the
    /// request is then never sent).
    pub fn body(&self) -> Option<Value> {
        Some(match self {
            Self::Ask(name) if name_ok(name) => json!({ "name": name, "updateType": "ADD" }),
            Self::Add(id) => json!({ "profileId": profile_id(id)?, "updateType": "ADD" }),
            Self::Remove(id) => json!({ "profileId": profile_id(id)?, "updateType": "REMOVE" }),
            Self::Ask(_) => return None,
        })
    }
}

/// Why the service refused an action, from its error answer.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub enum Refusal {
    /// No player has that name.
    UnknownProfile,
    CannotAddSelf,
    /// Anything else the service said.
    Other,
}

/// The refusal in a 400 answer's `details.status`.
pub fn parse_refusal(body: &[u8]) -> Refusal {
    let status = object(body).and_then(|root| {
        root.get("details")
            .and_then(|d| d.get("status"))
            .and_then(Value::as_str)
            .map(str::to_owned)
    });
    match status.as_deref() {
        Some("UNKNOWN_PROFILE") => Refusal::UnknownProfile,
        Some("CANNOT_ADD_SELF") => Refusal::CannotAddSelf,
        _ => Refusal::Other,
    }
}

/// An `ETag` worth sending back: printable ASCII, at most 200 characters.
pub fn etag(raw: Option<&str>) -> Option<String> {
    raw.filter(|t| !t.is_empty() && t.len() <= 200)
        .filter(|t| t.bytes().all(|b| (0x21..=0x7e).contains(&b)))
        .map(str::to_owned)
}

/// The `Retry-After` the service asks for, in whole seconds, bounded to 1
/// minute .. 1 hour: no answer makes the launcher ask more often than the
/// game does by default, or stop asking for good.
pub fn retry_after(raw: Option<&str>) -> Option<u64> {
    raw?.trim().parse::<u64>().ok().map(|s| s.clamp(60, 3600))
}
