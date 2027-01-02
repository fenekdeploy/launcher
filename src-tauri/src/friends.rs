//! Friends and chats of the launcher account at friends.lapi.sh.
//!
//! The core keeps one live connection (a WebSocket that lasts as long as the
//! account's access token) and the lists the interface shows: friends,
//! requests both ways, blocked people and rooms with their unread counts. The
//! interface gets them as a [`FriendsView`] in the `friends://state` event
//! and new messages in `friends://message`; it asks for history with
//! commands. Everything people wrote is shown as plain text.

pub mod invite;
#[cfg(target_os = "android")]
pub mod push;

use std::sync::{Arc, Mutex};
use std::time::Duration;

use futures_util::{SinkExt, StreamExt};
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use tauri::{AppHandle, Emitter, Manager, Runtime};

use crate::launcher_account::{AccountProblem, LauncherAccount};
use crate::state::AppState;
use crate::sync::lock;

/// The longest the friends' connection waits for the phone's push token.
#[cfg(target_os = "android")]
const PUSH_WAIT_SECS: u64 = 8;

pub const STATE_EVENT: &str = "friends://state";
pub const MESSAGE_EVENT: &str = "friends://message";
/// The owner removed a message: `{ room, message }`.
/// Somebody came by the invite link or brought a reward.
pub const INVITE_EVENT: &str = "friends://invite";
pub const REMOVED_EVENT: &str = "friends://removed";
/// Messages whose sender spread one site to many rooms: `{ room, messages }`.
pub const SUSPECT_EVENT: &str = "friends://suspect";
/// Message IDs one such event carries at most.
const MAX_SUSPECT: usize = 100;
/// A room's call changed: `{ room, call }`, `call` null when it ended.
pub const CALL_EVENT: &str = "friends://call";
/// Projects the player sent from the website: the links, oldest first.
pub const SITE_LINKS_EVENT: &str = "friends://site-links";
/// A friend fetched a screenshot: `{ room, message, account }`.
pub const SHOT_GOT_EVENT: &str = "friends://shot-got";
/// A member added or removed a reaction: `{ room, message, account, emoji, added }`.
pub const REACTION_EVENT: &str = "friends://reaction";
/// The author edited a message: `{ room, message, body, editedAt, deviceCode, suspect }`.
pub const EDITED_EVENT: &str = "friends://edited";
/// Links one answer carries at most (the service keeps 20 an account).
const MAX_SITE_LINKS: usize = 20;
/// Calls kept at most: one per room the account is in.
const MAX_CALLS: usize = 300;
const MAX_RESPONSE_BYTES: usize = 2 * 1024 * 1024;
/// An account's export: every message it wrote.
const MAX_EXPORT_BYTES: usize = 64 * 1024 * 1024;

/// friends.lapi.sh on the way in use, or the server a test build was made for
/// (`LAUNCHER_FRIENDS_URL` at build time; release builds never set it).
fn base() -> String {
    option_env!("LAUNCHER_FRIENDS_URL")
        .filter(|u| !u.trim().is_empty())
        .map(str::to_owned)
        .unwrap_or_else(|| crate::routes::base(crate::routes::Service::Friends))
}

/// TLS for the live connection, with the system's certificate checks as the
/// HTTPS client has them (none for a plain `ws://` test server).
fn tls() -> Result<Option<Arc<rustls::ClientConfig>>, FriendsProblem> {
    use rustls_platform_verifier::BuilderVerifierExt;
    if !base().starts_with("https://") {
        return Ok(None);
    }
    let config = rustls::ClientConfig::builder_with_provider(Arc::new(
        rustls::crypto::aws_lc_rs::default_provider(),
    ))
    .with_safe_default_protocol_versions()
    .map_err(|_| FriendsProblem::Server)?
    .with_platform_verifier()
    .map_err(|_| FriendsProblem::Server)?
    .with_no_client_auth();
    Ok(Some(Arc::new(config)))
}

/// What went wrong, for the interface to say in the player's language.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum FriendsProblem {
    /// No launcher account, or its sign-in ended.
    SignedOut,
    Network,
    NoSuchNick,
    /// An invite link nobody has, or one its owner changed.
    NoSuchInvite,
    Yourself,
    /// You blocked them: unblock first.
    YouBlocked,
    /// Too many friends, requests or rooms.
    Limit,
    TooMany,
    NotFriends,
    NotOwner,
    /// The owner muted the account for a while: it reads but writes nothing.
    Muted,
    /// The owner banned the account from friends.
    Banned,
    /// Friends asks for a confirmed email first.
    EmailNotConfirmed,
    Invalid,
    /// Every seat in the call is taken.
    Full,
    /// The account spread one site to many rooms: no sites for a while.
    LinksPaused,
    Server,
}

/// Structured rich presence for what a friend is playing now.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct FriendActivity {
    pub kind: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub version: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub loader: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub world_room: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub world_name: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub server: Option<String>,
}

#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Person {
    pub id: String,
    pub nick: String,
    /// Friends since, or when the request or block was made.
    #[serde(alias = "since", default)]
    pub at: i64,
    /// A friend with the launcher open (unless they hide it).
    #[serde(default)]
    pub online: bool,
    /// Online, do-not-disturb, or offline; omitted by older servers.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub status: Option<String>,
    /// What the friend plays now, as their launcher names it.
    #[serde(default)]
    pub playing: Option<String>,
    /// Structured rich presence activity (world UUID, version/loader, or opted-in server).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub activity: Option<FriendActivity>,
    /// The achievements a friend shows by the nick, by id.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub badges: Vec<String>,
}

/// A mute or ban the owner put on the account.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Sanction {
    /// `mute` or `ban`.
    pub kind: String,
    /// Unix time it ends; 0 for good.
    pub until: i64,
}

#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Member {
    pub id: String,
    pub nick: String,
}

#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct MessageReaction {
    pub emoji: String,
    pub users: Vec<String>,
}

/// What a reaction press did: whether the reaction is now on, and the player's own
/// reaction it replaced (the oldest, when the message already had the most one player
/// may add).
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Reacted {
    pub added: bool,
    pub replaced: Option<String>,
}

/// The service's answer to a reaction press, bounded like a reaction the player sends.
fn reacted(answer: &Value) -> Reacted {
    let replaced = answer["replaced"]
        .as_str()
        .filter(|old| !old.trim().is_empty() && old.len() <= 40)
        .map(str::to_owned);
    Reacted {
        added: answer["added"].as_bool() == Some(true),
        replaced,
    }
}

/// Compact snapshot of a quoted parent message for inline reply previews.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ReplyPreview {
    pub id: i64,
    pub sender: String,
    pub body: String,
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub kind: String,
}

#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ChatMessage {
    pub id: i64,
    pub room: String,
    pub sender: String,
    pub body: String,
    pub created: i64,
    /// Empty for what someone wrote; `call` for the line an ended call
    /// leaves, its body `missed` or the seconds talked; `shot` for a
    /// screenshot, its body what [`crate::shots::Shot`] holds; `emote` for a
    /// built-in Fenek sticker emote (`shared/chat-emotes.json`).
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub kind: String,
    /// Its sender spread one site to many rooms, as a taken-over account
    /// does: the chat warns about it.
    #[serde(default, skip_serializing_if = "is_false")]
    pub suspect: bool,
    /// A screenshot's (kind `shot`): who has fetched it so far.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub fetched_by: Vec<String>,
    /// Names a Microsoft sign-in page next to a code: the chat warns reader and sender.
    #[serde(default, skip_serializing_if = "is_false")]
    pub device_code: bool,
    /// Reactions on this message, grouped by emoji or emote ID.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub reactions: Vec<MessageReaction>,
    /// Unix seconds when last edited by its author; 0 when never edited.
    #[serde(default, skip_serializing_if = "is_zero")]
    pub edited_at: i64,
    /// Parent message ID in the same room when replying.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub reply_to: Option<i64>,
    /// Preview of the quoted parent message (absent when deleted or not a reply).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub reply: Option<ReplyPreview>,
}

#[allow(clippy::trivially_copy_pass_by_ref)]
fn is_false(value: &bool) -> bool {
    !*value
}

#[allow(clippy::trivially_copy_pass_by_ref)]
fn is_zero(value: &i64) -> bool {
    *value == 0
}

#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Room {
    pub id: String,
    /// `direct` (two friends) or `group`.
    pub kind: String,
    pub name: String,
    pub owner: String,
    pub members: Vec<Member>,
    pub last: Option<ChatMessage>,
    pub unread: i64,
    /// Per-room notification mute (`0` = unmuted, `-1` = forever, `>0` = Unix seconds).
    #[serde(default, skip_serializing_if = "is_zero")]
    pub muted_until: i64,
}

fn now_unix_seconds() -> i64 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map_or(0, |d| d.as_secs() as i64)
}

fn room_muted(room: &Room, now_sec: i64) -> bool {
    room.muted_until == -1 || room.muted_until > now_sec
}

#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct FriendsView {
    /// A launcher account is signed in.
    pub signed_in: bool,
    /// The live connection is open.
    pub connected: bool,
    pub me: Option<Member>,
    pub friends: Vec<Person>,
    pub incoming: Vec<Person>,
    pub outgoing: Vec<Person>,
    pub blocked: Vec<Person>,
    pub rooms: Vec<Room>,
    /// Unread messages in all rooms, with the team's replies in Fenek's chat.
    pub unread: i64,
    /// Friends see that this account is online.
    pub visible: bool,
    /// Chosen presence mode ("online" | "dnd" | "invisible").
    #[serde(skip_serializing_if = "Option::is_none")]
    pub status: Option<String>,
    pub sanction: Option<Sanction>,
    pub problem: Option<FriendsProblem>,
    /// The achievements this account shows its friends by the nick.
    pub badges: Vec<String>,
    /// What the team wrote to this account in Fenek's chat, replies to its complaints
    /// and messages, oldest first.
    pub fenek_replies: Vec<crate::fenek::FenekReply>,
}

fn shown() -> bool {
    true
}

#[derive(Deserialize)]
struct MeAnswer {
    id: String,
    nick: String,
    #[serde(default = "shown")]
    visible: bool,
    #[serde(default)]
    status: Option<String>,
    #[serde(default)]
    sanction: Option<Sanction>,
    #[serde(default)]
    badges: Vec<String>,
}

#[derive(Deserialize)]
struct StateAnswer {
    me: MeAnswer,
    friends: Vec<Person>,
    incoming: Vec<Person>,
    outgoing: Vec<Person>,
    blocked: Vec<Person>,
    #[serde(default, rename = "fenekReplies")]
    fenek_replies: Value,
}

/// The window a launcher comes back in after a lost connection, and again after
/// each failed try (`shared/tuning.json`). After a friends restart every
/// launcher comes back at once: at peak (150 thousand sockets) a 30 seconds'
/// window kept the main server's processors full for minutes, while it takes
/// one or two thousand a second at ease.
pub const COMEBACK: crate::signed_data::tuning::Knob = crate::signed_data::tuning::Knob {
    name: "friendsComebackSeconds",
    built_in: 120,
    min: 10,
    max: 600,
};

type Socket =
    tokio_tungstenite::WebSocketStream<tokio_tungstenite::MaybeTlsStream<tokio::net::TcpStream>>;

/// The lists are read at most this often, however many changes come.
const LISTS_REST: Duration = Duration::from_secs(3);
/// The same after a read that failed (too many requests, a server restart).
const LISTS_REST_FAILED: Duration = Duration::from_secs(15);

/// When to open the next live connection, for a token with `left` to go: a
/// little before it ends, and after the account gives out a fresh one (in its
/// last 30 seconds).
fn renew_in(left: Duration) -> Duration {
    left.saturating_sub(Duration::from_secs(25))
        .max(Duration::from_secs(5))
}

/// Whether a live event is a chat message, the one kind that must not be
/// taken twice.
fn is_message(text: &str) -> bool {
    serde_json::from_str::<Value>(text).is_ok_and(|event| event["type"] == "message")
}

/// A random wait from a second up to `most`.
fn spread(most: Duration) -> Duration {
    let mut random = [0u8; 4];
    let share = if getrandom::fill(&mut random).is_ok() {
        f64::from(u32::from_le_bytes(random)) / f64::from(u32::MAX)
    } else {
        0.5
    };
    let second = Duration::from_secs(1);
    second + most.saturating_sub(second).mul_f64(share)
}

fn problem_of(status: u16, body: &Value) -> FriendsProblem {
    match (status, body["error"].as_str().unwrap_or_default()) {
        (401, _) => FriendsProblem::SignedOut,
        (404, "no_such_nick") => FriendsProblem::NoSuchNick,
        (404, "no_such_invite") => FriendsProblem::NoSuchInvite,
        (422, "yourself") => FriendsProblem::Yourself,
        (409, "you_blocked") => FriendsProblem::YouBlocked,
        (429, "limit") => FriendsProblem::Limit,
        (429, _) => FriendsProblem::TooMany,
        (403, "not_friends") => FriendsProblem::NotFriends,
        (403, "not_owner") => FriendsProblem::NotOwner,
        (403, "mute") => FriendsProblem::Muted,
        (403, "ban") => FriendsProblem::Banned,
        (403, "email_not_confirmed") => FriendsProblem::EmailNotConfirmed,
        (403, "links_paused") => FriendsProblem::LinksPaused,
        (409, "full") => FriendsProblem::Full,
        (422 | 404, _) => FriendsProblem::Invalid,
        _ => FriendsProblem::Server,
    }
}

/// Puts fresh lists into the view. The lists still come when the rooms do
/// not read (too large or broken, which other accounts could cause): the
/// player can then see and act on them, and the old rooms stay.
fn apply_lists(
    view: &mut FriendsView,
    state: Result<Value, FriendsProblem>,
    rooms: Result<Value, FriendsProblem>,
) -> Result<(), FriendsProblem> {
    let state = state.and_then(|state| {
        serde_json::from_value::<StateAnswer>(state).map_err(|_| FriendsProblem::Server)
    });
    let rooms = rooms.and_then(|rooms| {
        serde_json::from_value::<Vec<Room>>(rooms["rooms"].clone())
            .map_err(|_| FriendsProblem::Server)
    });
    match (state, rooms) {
        (Ok(state), rooms @ (Ok(_) | Err(FriendsProblem::Server))) => {
            view.signed_in = true;
            view.visible = state.me.visible;
            view.status = Some(state.me.status.unwrap_or_else(|| {
                if state.me.visible {
                    "online".to_owned()
                } else {
                    "invisible".to_owned()
                }
            }));
            view.sanction = state.me.sanction;
            view.badges = state.me.badges;
            view.me = Some(Member {
                id: state.me.id,
                nick: state.me.nick,
            });
            view.friends = state.friends;
            view.incoming = state.incoming;
            view.outgoing = state.outgoing;
            view.blocked = state.blocked;
            view.fenek_replies = crate::fenek::replies_of(&state.fenek_replies);
            match rooms {
                Ok(rooms) => {
                    view.rooms = rooms;
                    view.problem = None;
                }
                Err(problem) => view.problem = Some(problem),
            }
            Ok(())
        }
        (Err(problem), _) | (_, Err(problem)) => {
            view.problem = Some(problem);
            // Banned, or the email not confirmed yet: the account is signed
            // in, with nothing to show until that changes.
            if matches!(
                problem,
                FriendsProblem::Banned | FriendsProblem::EmailNotConfirmed
            ) {
                *view = FriendsView {
                    signed_in: true,
                    problem: Some(problem),
                    ..FriendsView::default()
                };
            }
            Err(problem)
        }
    }
}

pub struct Friends {
    http: reqwest::Client,
    view: Mutex<FriendsView>,
    /// What the player plays now (legacy text + structured activity); told again after each reconnect.
    playing: Mutex<(Option<String>, Option<FriendActivity>)>,
    /// Wakes the live loop at once (sign-in, sign-out, back online).
    wake: tokio::sync::Notify,
    /// The server said that the lists or rooms changed: read them again.
    lists: tokio::sync::Notify,
    /// When each room (or request) last made a system notification: one per
    /// few seconds, however fast messages come.
    notified: Mutex<std::collections::HashMap<String, std::time::Instant>>,
    /// The calls going on in the account's rooms, as the server shows them
    /// to it, by room.
    calls: Mutex<std::collections::HashMap<String, Value>>,
}

impl Friends {
    pub fn new(app_version: &str) -> Result<Self, String> {
        let http = crate::launcher_account::our_client(app_version, &base())?;
        Ok(Self {
            http,
            view: Mutex::new(FriendsView::default()),
            playing: Mutex::new((None, None)),
            wake: tokio::sync::Notify::new(),
            lists: tokio::sync::Notify::new(),
            notified: Mutex::new(std::collections::HashMap::new()),
            calls: Mutex::new(std::collections::HashMap::new()),
        })
    }

    pub fn view(&self) -> FriendsView {
        lock(&self.view).clone()
    }

    fn set<R: Runtime>(&self, app: &AppHandle<R>, edit: impl FnOnce(&mut FriendsView)) {
        let view = {
            let mut view = lock(&self.view);
            let before = view.clone();
            edit(&mut view);
            let now_sec = now_unix_seconds();
            view.unread = view
                .rooms
                .iter()
                .filter(|r| !room_muted(r, now_sec))
                .map(|r| r.unread)
                .sum::<i64>()
                + view.fenek_replies.iter().filter(|r| !r.seen).count() as i64;
            if *view == before {
                return;
            }
            let me = |v: &FriendsView| v.me.as_ref().map(|m| m.id.clone());
            (view.clone(), me(&view) != me(&before) && view.me.is_some())
        };
        let (view, another_account) = view;
        // The achievements exchange with the account that just signed in.
        if another_account {
            let _ = app.emit(crate::achievements::CHANGED, ());
        }
        #[cfg(target_os = "android")]
        if !view.friends.is_empty() {
            push::ask(app.state::<AppState>().settings().chat_notifications);
        }
        let _ = app.emit(STATE_EVENT, view);
    }

    pub fn wake(&self) {
        self.wake.notify_one();
    }

    async fn token<R: Runtime>(&self, app: &AppHandle<R>) -> Result<String, FriendsProblem> {
        let account = Arc::clone(&app.state::<Arc<LauncherAccount>>());
        match account.access_token(&app.state::<AppState>()).await {
            Ok(token) => Ok(token.expose().to_owned()),
            Err(AccountProblem::Network) => Err(FriendsProblem::Network),
            // The account service failing or busy is not a sign-out: try again.
            Err(AccountProblem::Server | AccountProblem::TooMany) => Err(FriendsProblem::Server),
            Err(_) => Err(FriendsProblem::SignedOut),
        }
    }

    /// Calls the API with the account's token.
    async fn call<R: Runtime>(
        &self,
        app: &AppHandle<R>,
        method: reqwest::Method,
        path: &str,
        body: Option<Value>,
    ) -> Result<Value, FriendsProblem> {
        self.call_within(app, method, path, body, MAX_RESPONSE_BYTES)
            .await
    }

    /// A call whose refusal the caller reads itself, waiting up to `wait` for the
    /// answer (Fenek's, takes longer than the client's usual 30 seconds).
    pub(crate) async fn call_waiting<R: Runtime>(
        &self,
        app: &AppHandle<R>,
        method: reqwest::Method,
        path: &str,
        body: Option<Value>,
        wait: std::time::Duration,
    ) -> Result<Result<Value, (u16, Value)>, FriendsProblem> {
        let token = self.token(app).await?;
        let mut request = self
            .http
            .request(method, format!("{}{path}", base()))
            .bearer_auth(token)
            .timeout(wait)
            .header(reqwest::header::ACCEPT, "application/json");
        if let Some(body) = body {
            request = request.json(&body);
        }
        let response = crate::connectivity::send(request)
            .await
            .map_err(|_| FriendsProblem::Network)?;
        let status = response.status().as_u16();
        let bytes = crate::launcher_account::body_within(response, 64 * 1024)
            .await
            .map_err(|e| match e {
                crate::launcher_account::BodyError::Network => FriendsProblem::Network,
                crate::launcher_account::BodyError::TooLarge => FriendsProblem::Server,
            })?;
        let value: Value = serde_json::from_slice(&bytes).unwrap_or(Value::Null);
        if status == 401 {
            return Err(FriendsProblem::SignedOut);
        }
        Ok(if (200..300).contains(&status) {
            Ok(value)
        } else {
            Err((status, value))
        })
    }

    /// A POST whose refusal the caller reads itself: the answer, or the
    /// status and body of a refusal.
    async fn call_status<R: Runtime>(
        &self,
        app: &AppHandle<R>,
        path: &str,
        body: Value,
    ) -> Result<Result<Value, (u16, Value)>, FriendsProblem> {
        let token = self.token(app).await?;
        let request = self
            .http
            .request(reqwest::Method::POST, format!("{}{path}", base()))
            .bearer_auth(token)
            .header(reqwest::header::ACCEPT, "application/json")
            .json(&body);
        let response = crate::connectivity::send(request)
            .await
            .map_err(|_| FriendsProblem::Network)?;
        let status = response.status().as_u16();
        let bytes = crate::launcher_account::body_within(response, MAX_RESPONSE_BYTES)
            .await
            .map_err(|e| match e {
                crate::launcher_account::BodyError::Network => FriendsProblem::Network,
                crate::launcher_account::BodyError::TooLarge => FriendsProblem::Server,
            })?;
        let value: Value = serde_json::from_slice(&bytes).unwrap_or(Value::Null);
        if status == 401 {
            return Err(FriendsProblem::SignedOut);
        }
        Ok(if (200..300).contains(&status) {
            Ok(value)
        } else {
            Err((status, value))
        })
    }

    async fn call_within<R: Runtime>(
        &self,
        app: &AppHandle<R>,
        method: reqwest::Method,
        path: &str,
        body: Option<Value>,
        max: usize,
    ) -> Result<Value, FriendsProblem> {
        let token = self.token(app).await?;
        let mut request = self
            .http
            .request(method, format!("{}{path}", base()))
            .bearer_auth(token)
            .header(reqwest::header::ACCEPT, "application/json");
        if let Some(body) = body {
            request = request.json(&body);
        }
        let response = crate::connectivity::send(request)
            .await
            .map_err(|_| FriendsProblem::Network)?;
        let status = response.status().as_u16();
        let bytes = crate::launcher_account::body_within(response, max)
            .await
            .map_err(|e| match e {
                crate::launcher_account::BodyError::Network => FriendsProblem::Network,
                crate::launcher_account::BodyError::TooLarge => FriendsProblem::Server,
            })?;
        let value: Value = serde_json::from_slice(&bytes).unwrap_or(Value::Null);
        if (200..300).contains(&status) {
            Ok(value)
        } else {
            Err(problem_of(status, &value))
        }
    }

    /// Reads the lists and rooms again.
    pub async fn refresh<R: Runtime>(&self, app: &AppHandle<R>) -> Result<(), FriendsProblem> {
        // What the team writes to players comes in the launcher's language.
        let language = app.state::<AppState>().settings().language;
        let state = self
            .call(
                app,
                reqwest::Method::GET,
                &format!("/v1/state?lang={}", language.as_str()),
                None,
            )
            .await;
        let rooms = self
            .call(app, reqwest::Method::GET, "/v1/rooms", None)
            .await;
        let mut result = Ok(());
        self.set(app, |view| result = apply_lists(view, state, rooms));
        result
    }

    /// The live loop: keeps the connection while an account is signed in and
    /// the internet is there, and reconnects with a fresh token.
    pub async fn run<R: Runtime>(self: Arc<Self>, app: AppHandle<R>) {
        let mut failures: u32 = 0;
        loop {
            let state = app.state::<AppState>();
            let signed_in = state.accounts_file().launcher_account.is_some();
            let offline = state.offline();
            if !signed_in {
                #[cfg(target_os = "android")]
                push::drop_token();
                self.set(&app, |view| *view = FriendsView::default());
                lock(&self.calls).clear();
                if let Some(voice) = app.try_state::<Arc<crate::voice::call::Voice>>() {
                    voice.stop_for(crate::voice::call::CallEnd::SignedOut).await;
                }
            }
            if !signed_in || offline {
                self.set(&app, |view| view.connected = false);
                tokio::select! {
                    () = self.wake.notified() => {}
                    () = tokio::time::sleep(Duration::from_secs(30)) => {}
                }
                continue;
            }
            let outcome = match self.refresh(&app).await {
                Ok(()) => {
                    // Firebase may not answer for long (no Google services, a network
                    // that blocks it): the chat and calls do not wait for it.
                    #[cfg(target_os = "android")]
                    let _ = tokio::time::timeout(
                        Duration::from_secs(PUSH_WAIT_SECS),
                        push::follow(&self, &app),
                    )
                    .await;
                    self.live(&app).await
                }
                Err(problem) => Err(problem),
            };
            self.set(&app, |view| view.connected = false);
            failures = match outcome {
                Ok(()) => 0,
                Err(
                    problem @ (FriendsProblem::SignedOut
                    | FriendsProblem::Banned
                    | FriendsProblem::EmailNotConfirmed),
                ) => {
                    // The problem stays as it is: the panel says what to do.
                    self.set(&app, |view| view.problem = Some(problem));
                    // Until the account signs in again; a refusal the friends
                    // server had no reason for (its keys not read yet after a
                    // restart) passes, so try again now and then too.
                    tokio::select! {
                        () = self.wake.notified() => {}
                        () = tokio::time::sleep(Duration::from_secs(300)) => {}
                    }
                    0
                }
                Err(_) => failures.saturating_add(1),
            };
            let wait = match failures {
                0 => Duration::from_secs(1),
                // A lost connection is usually everyone's at once (the
                // server restarted): each comes back at a random moment
                // within the comeback window, so the crowd does not return
                // in the same seconds.
                _ => spread(Duration::from_secs(COMEBACK.get())),
            };
            tokio::select! {
                () = self.wake.notified() => {}
                () = tokio::time::sleep(wait) => {}
            }
        }
    }

    /// Opens a live connection; also how long its token lasts, which is how
    /// long the server keeps it.
    async fn connect<R: Runtime>(
        &self,
        app: &AppHandle<R>,
    ) -> Result<(Socket, Duration), FriendsProblem> {
        use tokio_tungstenite::tungstenite::client::IntoClientRequest;
        let token = self.token(app).await?;
        let left = app.state::<Arc<LauncherAccount>>().token_left().await;
        let url = format!("{}/v1/live", base().replacen("http", "ws", 1));
        let mut request = url
            .into_client_request()
            .map_err(|_| FriendsProblem::Server)?;
        request.headers_mut().insert(
            "authorization",
            format!("Bearer {token}")
                .parse()
                .map_err(|_| FriendsProblem::Server)?,
        );
        let config = tokio_tungstenite::tungstenite::protocol::WebSocketConfig::default()
            .max_message_size(Some(256 * 1024))
            .max_frame_size(Some(256 * 1024));
        let (socket, _) = tokio_tungstenite::connect_async_tls_with_config(
            request,
            Some(config),
            false,
            tls()?.map(tokio_tungstenite::Connector::Rustls),
        )
        .await
        .map_err(|_| FriendsProblem::Network)?;
        Ok((socket, left))
    }

    /// The live connection. Before its token ends the next one opens beside
    /// it, so the server never sees the player leave: a voice call goes on
    /// and friends see no break. Returns when the server or the network ends
    /// it.
    async fn live<R: Runtime>(&self, app: &AppHandle<R>) -> Result<(), FriendsProblem> {
        use tokio::time::Instant;
        use tokio_tungstenite::tungstenite::Message as Ws;
        let (socket, left) = self.connect(app).await?;
        self.set(app, |view| view.connected = true);
        // Calls that started or ended while the connection was down.
        let _ = self.read_calls(app).await;
        // Projects sent from the website while this launcher was away.
        let _ = self.take_site_links(app).await;
        // The server forgets what we play when the connection drops.
        let (playing, activity) = lock(&self.playing).clone();
        if playing.is_some() || activity.is_some() {
            let _ = self.tell_playing(app, playing, activity).await;
        }
        let (mut out, mut incoming) = socket.split();
        let mut renew = Instant::now() + renew_in(left);
        // Until when the lists are left alone after the last read.
        let mut rest = Instant::now();
        // Messages the last connection brought at its end: the new one may
        // bring them again.
        let mut heard: Vec<String> = Vec::new();
        loop {
            tokio::select! {
                () = self.wake.notified() => {
                    // Signed out or something changed: start over.
                    let _ = out.send(Ws::Close(None)).await;
                    return Ok(());
                }
                () = tokio::time::sleep_until(renew) => {
                    // The connection held now stays until the next one is there.
                    let Ok(Ok((next, left))) =
                        tokio::time::timeout(Duration::from_secs(10), self.connect(app)).await
                    else {
                        renew = Instant::now() + Duration::from_secs(60);
                        continue;
                    };
                    let _ = tokio::time::timeout(
                        Duration::from_secs(1),
                        out.send(Ws::Close(None)),
                    )
                    .await;
                    heard = self.last_words(app, &mut incoming).await;
                    (out, incoming) = next.split();
                    renew = Instant::now() + renew_in(left);
                }
                // Many changes at once are one read of the lists.
                () = async {
                    tokio::time::sleep_until(rest).await;
                    self.lists.notified().await;
                } => {
                    let read = self.lists_changed(app).await.is_ok();
                    rest = Instant::now() + if read { LISTS_REST } else { LISTS_REST_FAILED };
                    if !read {
                        self.lists.notify_one();
                    }
                }
                frame = tokio::time::timeout(Duration::from_secs(90), incoming.next()) => {
                    let Ok(frame) = frame else {
                        return Err(FriendsProblem::Network);
                    };
                    match frame {
                        Some(Ok(Ws::Text(text))) => {
                            if let Some(at) = heard.iter().position(|h| *h == *text) {
                                heard.swap_remove(at);
                            } else {
                                self.event(app, &text).await;
                            }
                        }
                        Some(Ok(Ws::Ping(data))) => {
                            let _ = out.send(Ws::Pong(data)).await;
                        }
                        // A close is the token's end; a connection that
                        // just stops is lost.
                        Some(Ok(Ws::Close(_))) => return Ok(()),
                        None => return Err(FriendsProblem::Network),
                        Some(Ok(_)) => {}
                        Some(Err(_)) => return Err(FriendsProblem::Network),
                    }
                }
            }
        }
    }

    /// Takes what a connection being closed still brings, for a second at
    /// most, and returns its messages.
    async fn last_words<R: Runtime>(
        &self,
        app: &AppHandle<R>,
        incoming: &mut futures_util::stream::SplitStream<Socket>,
    ) -> Vec<String> {
        use tokio_tungstenite::tungstenite::Message as Ws;
        let end = tokio::time::Instant::now() + Duration::from_secs(1);
        let mut heard = Vec::new();
        while let Ok(Some(Ok(frame))) = tokio::time::timeout_at(end, incoming.next()).await {
            match frame {
                Ws::Text(text) => {
                    self.event(app, &text).await;
                    if is_message(&text) {
                        heard.push(text.to_string());
                    }
                }
                Ws::Close(_) => break,
                _ => {}
            }
        }
        heard
    }

    /// Reads the lists again and tells of the requests that are new.
    async fn lists_changed<R: Runtime>(&self, app: &AppHandle<R>) -> Result<(), FriendsProblem> {
        let before: Vec<String> = lock(&self.view)
            .incoming
            .iter()
            .map(|p| p.id.clone())
            .collect();
        let read = self.refresh(app).await;
        let new: Vec<String> = lock(&self.view)
            .incoming
            .iter()
            .filter(|p| !before.contains(&p.id))
            .map(|p| p.nick.clone())
            .collect();
        for nick in new {
            let words = request_words(app.state::<AppState>().settings().language.as_str());
            self.notify(
                app,
                &format!("request:{nick}"),
                &nick,
                words,
                &crate::clicked::Target::Requests,
            );
        }
        read
    }

    async fn event<R: Runtime>(&self, app: &AppHandle<R>, text: &str) {
        let Ok(event) = serde_json::from_str::<Value>(text) else {
            return;
        };
        match event["type"].as_str() {
            Some("friends" | "rooms") => self.lists.notify_one(),
            // The account got an achievement: the next check reads it at once.
            Some("achievements") => {
                crate::achievements::account::news();
                let _ = app.emit(crate::achievements::CHANGED, ());
                let _ = app.emit(INVITE_EVENT, ());
                let language = app.state::<AppState>().settings().language;
                if let Some(name) = event["given"]
                    .as_str()
                    .and_then(|id| reward_name(language.as_str(), id))
                {
                    let title = crate::i18n::t(language.as_str(), "friends.inviteReward");
                    // The window with the reward opens by itself once the launcher is seen.
                    self.notify(app, "invite-reward", title, name, None);
                }
            }
            // Somebody came by the player's link and is a friend now.
            Some("invite_joined") => {
                let _ = self.refresh(app).await;
                let _ = app.emit(INVITE_EVENT, ());
                let nick = lock(&self.view)
                    .friends
                    .iter()
                    .find(|p| event["id"].as_str() == Some(p.id.as_str()))
                    .map(|p| p.nick.clone());
                if let Some(nick) = nick {
                    let language = app.state::<AppState>().settings().language;
                    let words = crate::i18n::t(language.as_str(), "friends.inviteJoined");
                    self.tell_system(
                        app,
                        &format!("invited:{nick}"),
                        &nick,
                        words,
                        Some(&crate::clicked::Target::Friends),
                    );
                }
            }
            Some("message") => {
                let Ok(message) = serde_json::from_value::<ChatMessage>(event["message"].clone())
                else {
                    return;
                };
                let mine = lock(&self.view)
                    .me
                    .as_ref()
                    .is_some_and(|me| me.id == message.sender);
                let known = lock(&self.view).rooms.iter().any(|r| r.id == message.room);
                if !known {
                    let _ = self.refresh(app).await;
                } else {
                    self.set(app, |view| {
                        if let Some(room) = view.rooms.iter_mut().find(|r| r.id == message.room) {
                            room.last = Some(message.clone());
                            if !mine {
                                room.unread += 1;
                            }
                        }
                        // The room with the newest message first.
                        view.rooms.sort_by_key(|r| {
                            std::cmp::Reverse(r.last.as_ref().map_or(0, |m| m.created))
                        });
                    });
                }
                if !mine
                    && (message.kind.is_empty()
                        || message.kind == "shot"
                        || message.kind == "pack"
                        || message.kind == "emote")
                {
                    let now_sec = now_unix_seconds();
                    let title = {
                        let view = lock(&self.view);
                        view.rooms
                            .iter()
                            .find(|r| r.id == message.room)
                            .filter(|room| !room_muted(room, now_sec))
                            .map(|room| {
                                let sender = room
                                    .members
                                    .iter()
                                    .find(|m| m.id == message.sender)
                                    .map_or("—", |m| m.nick.as_str());
                                if room.kind == "group" && !room.name.is_empty() {
                                    format!("{sender} · {}", room.name)
                                } else {
                                    sender.to_owned()
                                }
                            })
                    };
                    if let Some(title) = title {
                        let settings = app.state::<AppState>().settings();
                        let body = if message.kind == "shot" {
                            shot_words(settings.language.as_str())
                        } else if message.kind == "pack" {
                            pack_words(settings.language.as_str())
                        } else if message.kind == "emote" {
                            emote_fallback(&message.body)
                        } else {
                            message_words(&message.body, settings.language.as_str())
                        };
                        let open = crate::clicked::Target::Chat(message.room.clone());
                        self.notify(app, &message.room, &title, body, &open);
                    }
                }
                let _ = app.emit(MESSAGE_EVENT, message);
            }
            Some("removed") => {
                let (Some(room), Some(message)) =
                    (event["room"].as_str(), event["message"].as_i64())
                else {
                    return;
                };
                let _ = app.emit(REMOVED_EVENT, json!({ "room": room, "message": message }));
            }
            Some("edited") => {
                let Some(edited) = edited_of(&event) else {
                    return;
                };
                self.set(app, |view| {
                    if let Some(target) = view.rooms.iter_mut().find(|r| r.id == edited.room)
                        && let Some(last) = target.last.as_mut()
                        && last.id == edited.message
                    {
                        last.body.clone_from(&edited.body);
                        last.edited_at = edited.edited_at;
                        last.device_code = edited.device_code;
                        last.suspect = edited.suspect;
                    }
                });
                let _ = app.emit(EDITED_EVENT, edited);
            }
            Some("reaction") => {
                let (Some(room), Some(message), Some(account), Some(emoji), Some(added)) = (
                    event["room"]
                        .as_str()
                        .filter(|r| uuid::Uuid::parse_str(r).is_ok()),
                    event["message"].as_i64(),
                    event["account"]
                        .as_str()
                        .filter(|a| uuid::Uuid::parse_str(a).is_ok()),
                    event["emoji"]
                        .as_str()
                        .filter(|e| !e.is_empty() && e.len() <= 40),
                    event["added"].as_bool(),
                ) else {
                    return;
                };
                let _ = app.emit(
                    REACTION_EVENT,
                    json!({
                        "room": room,
                        "message": message,
                        "account": account,
                        "emoji": emoji,
                        "added": added,
                    }),
                );
            }
            Some("suspect") => {
                let Some(room) = event["room"].as_str() else {
                    return;
                };
                let messages: Vec<i64> = event["messages"]
                    .as_array()
                    .map(|list| {
                        list.iter()
                            .filter_map(Value::as_i64)
                            .take(MAX_SUSPECT)
                            .collect()
                    })
                    .unwrap_or_default();
                if messages.is_empty() {
                    return;
                }
                let _ = app.emit(SUSPECT_EVENT, json!({ "room": room, "messages": messages }));
            }
            Some("call") => {
                let Some(room) = event["room"]
                    .as_str()
                    .filter(|r| uuid::Uuid::parse_str(r).is_ok())
                else {
                    return;
                };
                let call = event.get("call").filter(|c| c.is_object()).cloned();
                self.take_call(app, room, call).await;
            }
            Some("shot_wanted") => {
                if let Some(shots) = app.try_state::<Arc<crate::shots::service::Shots>>() {
                    let shots = Arc::clone(&shots);
                    shots.serve(app).await;
                }
            }
            Some("shot_got") => {
                let (Some(room), Some(message), Some(account)) = (
                    event["room"]
                        .as_str()
                        .filter(|r| uuid::Uuid::parse_str(r).is_ok()),
                    event["message"].as_i64(),
                    event["account"]
                        .as_str()
                        .filter(|a| uuid::Uuid::parse_str(a).is_ok()),
                ) else {
                    return;
                };
                if let Some(shots) = app.try_state::<Arc<crate::shots::service::Shots>>() {
                    let shots = Arc::clone(&shots);
                    shots.got(app, message, account).await;
                }
                let _ = app.emit(
                    SHOT_GOT_EVENT,
                    json!({ "room": room, "message": message, "account": account }),
                );
            }
            Some("site_links") => {
                let _ = self.take_site_links(app).await;
            }
            // A friend updated a pack this account has by its code:
            // its new version is looked for now, and shows in the feed.
            Some("pack_updated") => {
                if let Some(code) = event["code"]
                    .as_str()
                    .and_then(crate::mods::share::read_code)
                    && let Some(name) = crate::mods::feed_updates::code_updated(app, &code)
                {
                    let language = app.state::<AppState>().settings().language;
                    self.notify(
                        app,
                        &format!("pack:{code}"),
                        pack_updated_words(language.as_str()),
                        &name,
                        &crate::clicked::Target::Feed,
                    );
                }
            }
            Some("presence") => {
                let Some(id) = event["id"].as_str() else {
                    return;
                };
                let online = event["online"].as_bool().unwrap_or(false);
                let status = event["status"]
                    .as_str()
                    .filter(|s| matches!(*s, "online" | "dnd" | "offline"))
                    .map(str::to_owned)
                    .or_else(|| Some(if online { "online" } else { "offline" }.to_owned()));
                let playing = event["playing"]
                    .as_str()
                    .map(|p| p.chars().take(60).collect::<String>());
                let activity = event
                    .get("activity")
                    .filter(|v| !v.is_null())
                    .and_then(|v| serde_json::from_value::<FriendActivity>(v.clone()).ok());
                self.set(app, |view| {
                    if let Some(friend) = view.friends.iter_mut().find(|f| f.id == id) {
                        friend.online = online;
                        friend.status = status;
                        friend.playing = playing.filter(|_| online);
                        friend.activity = activity.filter(|_| online);
                    }
                });
            }
            _ => {}
        }
    }

    /// A room's call as the server shows it now; `None` when it ended.
    async fn take_call<R: Runtime>(&self, app: &AppHandle<R>, room: &str, call: Option<Value>) {
        let me = lock(&self.view).me.as_ref().map(|m| m.id.clone());
        let rang_before = lock(&self.calls).get(room).map(|c| c["id"].clone());
        {
            let mut calls = lock(&self.calls);
            match &call {
                Some(call) if calls.len() < MAX_CALLS || calls.contains_key(room) => {
                    calls.insert(room.to_owned(), call.clone());
                }
                Some(_) => return,
                None => {
                    calls.remove(room);
                }
            }
        }
        let _ = app.emit(CALL_EVENT, json!({ "room": room, "call": call }));
        // A friend's call that starts ringing for the player: a system notification
        // while the launcher is not in front (in front, the interface rings).
        if let (Some(me), Some(call)) = (&me, &call)
            && rings_for(call, me)
            && rang_before.as_ref() != Some(&call["id"])
        {
            let caller = call["caller"].as_str().unwrap_or_default();
            let nick = lock(&self.view)
                .friends
                .iter()
                .find(|f| f.id == caller)
                .map(|f| f.nick.clone());
            if let Some(nick) = nick {
                let words = call_words(app.state::<AppState>().settings().language.as_str());
                let open = crate::clicked::Target::Chat(room.to_owned());
                self.notify(app, &format!("call:{room}"), &nick, words, &open);
            }
        }
        if let (Some(me), Some(voice)) = (me, app.try_state::<Arc<crate::voice::call::Voice>>()) {
            voice.on_call(room, call.as_ref(), &me).await;
        }
    }

    /// Reads every call of the account's rooms again.
    async fn read_calls<R: Runtime>(&self, app: &AppHandle<R>) -> Result<(), FriendsProblem> {
        let answer = self
            .call(app, reqwest::Method::GET, "/v1/calls", None)
            .await?;
        let fresh: std::collections::HashMap<String, Value> = answer["calls"]
            .as_array()
            .map(|list| {
                list.iter()
                    .take(MAX_CALLS)
                    .filter_map(|call| {
                        let room = call["room"].as_str()?;
                        uuid::Uuid::parse_str(room).ok()?;
                        Some((room.to_owned(), call.clone()))
                    })
                    .collect()
            })
            .unwrap_or_default();
        let gone: Vec<String> = lock(&self.calls)
            .keys()
            .filter(|room| !fresh.contains_key(*room))
            .cloned()
            .collect();
        let voice_room = match app.try_state::<Arc<crate::voice::call::Voice>>() {
            Some(voice) => voice.room().await,
            None => None,
        };
        for room in gone
            .into_iter()
            .chain(voice_room.filter(|r| !fresh.contains_key(r)))
        {
            self.take_call(app, &room, None).await;
        }
        for (room, call) in fresh {
            self.take_call(app, &room, Some(call)).await;
        }
        Ok(())
    }

    /// Takes the projects the player sent from the website that this launcher has not
    /// shown: the interface offers each, and a notification the newest while
    /// the launcher is not in front. Only a known section and a catalog slug pass.
    async fn take_site_links<R: Runtime>(&self, app: &AppHandle<R>) -> Result<(), FriendsProblem> {
        let answer = self
            .call(app, reqwest::Method::POST, "/v1/site-links/take", None)
            .await?;
        let links = site_links_of(&answer);
        let Some(newest) = links.last() else {
            return Ok(());
        };
        let title = site_link_words(app.state::<AppState>().settings().language.as_str());
        let open = crate::clicked::Target::Project(format!("{}/{}", newest.kind, newest.slug));
        self.notify(app, "site-link", title, &newest.slug, &open);
        let _ = app.emit(SITE_LINKS_EVENT, links);
        Ok(())
    }

    /// The room's call as the server last showed it.
    pub fn call_of(&self, room: &str) -> Option<Value> {
        lock(&self.calls).get(room).cloned()
    }

    /// The calls going on in the account's rooms.
    pub fn calls(&self) -> Vec<Value> {
        lock(&self.calls).values().cloned().collect()
    }

    /// Sits in the room's call with this key, starting it if there is none.
    pub async fn join_call<R: Runtime>(
        &self,
        app: &AppHandle<R>,
        room: &str,
        endpoint: &str,
    ) -> Result<Value, FriendsProblem> {
        if uuid::Uuid::parse_str(room).is_err() || !crate::voice::key_shape(endpoint) {
            return Err(FriendsProblem::Invalid);
        }
        let answer = self
            .call(
                app,
                reqwest::Method::POST,
                &format!("/v1/rooms/{room}/call"),
                Some(json!({ "endpoint": endpoint })),
            )
            .await?;
        Ok(answer["call"].clone())
    }

    /// Leaves the room's call, or turns down one that rings.
    pub async fn leave_call<R: Runtime>(
        &self,
        app: &AppHandle<R>,
        room: &str,
    ) -> Result<(), FriendsProblem> {
        if uuid::Uuid::parse_str(room).is_err() {
            return Err(FriendsProblem::Invalid);
        }
        self.call(
            app,
            reqwest::Method::POST,
            &format!("/v1/rooms/{room}/call/leave"),
            None,
        )
        .await?;
        Ok(())
    }

    /// The account's own ID, when known.
    pub fn me(&self) -> Option<String> {
        lock(&self.view).me.as_ref().map(|m| m.id.clone())
    }

    /// The other members of a room, as the view knows them.
    pub fn others_in(&self, room: &str) -> Vec<String> {
        let view = lock(&self.view);
        let me = view.me.as_ref().map(|m| m.id.clone());
        view.rooms
            .iter()
            .find(|r| r.id == room)
            .map(|r| {
                r.members
                    .iter()
                    .filter(|m| Some(&m.id) != me.as_ref())
                    .map(|m| m.id.clone())
                    .collect()
            })
            .unwrap_or_default()
    }

    /// Sends a screenshot's message (shots.rs keeps the picture).
    pub async fn send_shot<R: Runtime>(
        &self,
        app: &AppHandle<R>,
        room: &str,
        shot: &crate::shots::Shot,
    ) -> Result<ChatMessage, FriendsProblem> {
        if uuid::Uuid::parse_str(room).is_err() || !shot.valid() {
            return Err(FriendsProblem::Invalid);
        }
        let answer = self
            .call(
                app,
                reqwest::Method::POST,
                &format!("/v1/rooms/{room}/shots"),
                Some(json!(shot)),
            )
            .await?;
        serde_json::from_value(answer["message"].clone()).map_err(|_| FriendsProblem::Server)
    }

    /// Sends a pack's card to a room (stage 6): only its code.
    pub async fn send_pack<R: Runtime>(
        &self,
        app: &AppHandle<R>,
        room: &str,
        code: &str,
    ) -> Result<ChatMessage, FriendsProblem> {
        let Some(code) = crate::mods::share::read_code(code) else {
            return Err(FriendsProblem::Invalid);
        };
        if uuid::Uuid::parse_str(room).is_err() {
            return Err(FriendsProblem::Invalid);
        }
        let answer = self
            .call(
                app,
                reqwest::Method::POST,
                &format!("/v1/rooms/{room}/packs"),
                Some(json!({ "code": code })),
            )
            .await?;
        serde_json::from_value(answer["message"].clone()).map_err(|_| FriendsProblem::Server)
    }

    /// Toggles a curated reaction (safe Unicode emoji or built-in Fenek emote ID)
    /// on a message; returns whether the reaction is now added and which one it replaced.
    pub async fn react<R: Runtime>(
        &self,
        app: &AppHandle<R>,
        message: i64,
        emoji: &str,
    ) -> Result<Reacted, FriendsProblem> {
        let emoji = emoji.trim();
        if message <= 0 || emoji.is_empty() || emoji.len() > 40 {
            return Err(FriendsProblem::Invalid);
        }
        let answer = self
            .call(
                app,
                reqwest::Method::POST,
                &format!("/v1/messages/{message}/react"),
                Some(json!({ "emoji": emoji })),
            )
            .await?;
        Ok(reacted(&answer))
    }

    /// Sends a built-in Fenek sticker emote (`kind = "emote"`) to a room.
    pub async fn send_emote<R: Runtime>(
        &self,
        app: &AppHandle<R>,
        room: &str,
        emote: &str,
    ) -> Result<ChatMessage, FriendsProblem> {
        let emote = emote.trim();
        if uuid::Uuid::parse_str(room).is_err() || !emote_fallbacks().contains_key(emote) {
            return Err(FriendsProblem::Invalid);
        }
        let answer = self
            .call(
                app,
                reqwest::Method::POST,
                &format!("/v1/rooms/{room}/emotes"),
                Some(json!({ "emote": emote })),
            )
            .await?;
        serde_json::from_value(answer["message"].clone()).map_err(|_| FriendsProblem::Server)
    }

    /// Tells friends online who have a code's pack that it was updated
    /// (stage 6); `friends` are their accounts.
    pub async fn pack_updated<R: Runtime>(
        &self,
        app: &AppHandle<R>,
        code: &str,
        friends: Vec<String>,
    ) -> Result<(), FriendsProblem> {
        let Some(code) = crate::mods::share::read_code(code) else {
            return Err(FriendsProblem::Invalid);
        };
        if friends.is_empty() {
            return Ok(());
        }
        self.call(
            app,
            reqwest::Method::POST,
            "/v1/packs/updated",
            Some(json!({ "code": code, "friends": friends })),
        )
        .await
        .map(|_| ())
    }

    /// This launcher serves its shots with `endpoint`: the friends' keys that
    /// may fetch them, each with the hashes it may.
    pub async fn serve_shots<R: Runtime>(
        &self,
        app: &AppHandle<R>,
        endpoint: &str,
    ) -> Result<Vec<(String, String)>, FriendsProblem> {
        if !crate::voice::key_shape(endpoint) {
            return Err(FriendsProblem::Invalid);
        }
        let answer = self
            .call(
                app,
                reqwest::Method::POST,
                "/v1/shots/serve",
                Some(json!({ "endpoint": endpoint })),
            )
            .await?;
        Ok(answer["grants"]
            .as_array()
            .map(|list| {
                list.iter()
                    .take(1000)
                    .filter_map(|g| {
                        let key = g["endpoint"]
                            .as_str()
                            .filter(|k| crate::voice::key_shape(k))?;
                        let sha = g["sha256"]
                            .as_str()
                            .filter(|h| crate::voice::key_shape(h))?;
                        Some((key.to_owned(), sha.to_owned()))
                    })
                    .collect()
            })
            .unwrap_or_default())
    }

    /// Lets this launcher's `endpoint` fetch a screenshot: the shot, as its
    /// message holds it, and whether its sender serves now. `Ok(None)` when
    /// seven days went by.
    pub async fn fetch_shot<R: Runtime>(
        &self,
        app: &AppHandle<R>,
        message: i64,
        endpoint: &str,
    ) -> Result<Option<(crate::shots::Shot, bool)>, FriendsProblem> {
        if message <= 0 || !crate::voice::key_shape(endpoint) {
            return Err(FriendsProblem::Invalid);
        }
        let answer = match self
            .call_status(
                app,
                &format!("/v1/shots/{message}/fetch"),
                json!({ "endpoint": endpoint }),
            )
            .await?
        {
            Ok(answer) => answer,
            Err((410, _)) => return Ok(None),
            Err((status, body)) => return Err(problem_of(status, &body)),
        };
        let shot: crate::shots::Shot =
            serde_json::from_value(answer["shot"].clone()).map_err(|_| FriendsProblem::Server)?;
        if !shot.valid() {
            return Err(FriendsProblem::Server);
        }
        Ok(Some((shot, answer["serving"].as_bool() == Some(true))))
    }

    /// The screenshot of `message` arrived and its hash matched.
    pub async fn got_shot<R: Runtime>(
        &self,
        app: &AppHandle<R>,
        message: i64,
    ) -> Result<(), FriendsProblem> {
        if message <= 0 {
            return Err(FriendsProblem::Invalid);
        }
        self.call(
            app,
            reqwest::Method::POST,
            &format!("/v1/shots/{message}/got"),
            None,
        )
        .await
        .map(drop)
    }

    /// A system notification for a message or request, when the player wants
    /// them and the launcher is not in front (in front, the interface plays
    /// its sound instead). A click on it opens `open`.
    fn notify<'a, R: Runtime>(
        &self,
        app: &AppHandle<R>,
        key: &str,
        title: &str,
        body: &str,
        open: impl Into<Option<&'a crate::clicked::Target>>,
    ) {
        if crate::lifecycle::main_window_in_front(app) {
            return;
        }
        self.tell_system(app, key, title, body, open);
    }

    /// The same with the launcher in front too: nothing in the interface says it.
    fn tell_system<'a, R: Runtime>(
        &self,
        app: &AppHandle<R>,
        key: &str,
        title: &str,
        body: &str,
        open: impl Into<Option<&'a crate::clicked::Target>>,
    ) {
        use tauri_plugin_notification::NotificationExt as _;
        if !app.state::<AppState>().settings().chat_notifications {
            return;
        }
        if lock(&self.view).status.as_deref() == Some("dnd") {
            return;
        }
        if !crate::lifecycle::can_notify() {
            return;
        }
        {
            let now = std::time::Instant::now();
            let mut notified = lock(&self.notified);
            notified.retain(|_, at| now.duration_since(*at) < Duration::from_secs(60));
            if notified
                .get(key)
                .is_some_and(|at| now.duration_since(*at) < Duration::from_secs(5))
            {
                return;
            }
            notified.insert(key.to_owned(), now);
        }
        let mut told = app
            .notification()
            .builder()
            .title(notification_text(title, 64))
            .body(notification_text(body, 160));
        if let Some(open) = open.into() {
            told = told.extra(crate::clicked::KEY, open.extra());
        }
        let _ = told.show();
    }

    async fn tell_playing<R: Runtime>(
        &self,
        app: &AppHandle<R>,
        playing: Option<String>,
        activity: Option<FriendActivity>,
    ) -> Result<(), FriendsProblem> {
        let body = match activity {
            Some(act) => json!({ "playing": playing, "activity": act }),
            None => json!({ "playing": playing }),
        };
        self.call(
            app,
            reqwest::Method::POST,
            "/v1/presence/playing",
            Some(body),
        )
        .await
        .map(drop)
    }

    /// The game started (`Some`, "Minecraft 1.21.1 · Fabric") or ended
    /// (`None`): friends see it while the live connection is open.
    pub async fn set_playing<R: Runtime>(
        &self,
        app: &AppHandle<R>,
        playing: Option<String>,
        activity: Option<FriendActivity>,
    ) {
        *lock(&self.playing) = (playing.clone(), activity.clone());
        if lock(&self.view).connected {
            let _ = self.tell_playing(app, playing, activity).await;
        }
    }

    /// Declines every request waiting for the account.
    pub async fn decline_all<R: Runtime>(&self, app: &AppHandle<R>) -> Result<(), FriendsProblem> {
        self.call(app, reqwest::Method::POST, "/v1/requests/decline-all", None)
            .await?;
        let _ = self.refresh(app).await;
        Ok(())
    }

    /// Reports a waiting request as spam; it goes.
    pub async fn report_request<R: Runtime>(
        &self,
        app: &AppHandle<R>,
        id: &str,
    ) -> Result<(), FriendsProblem> {
        if uuid::Uuid::parse_str(id).is_err() {
            return Err(FriendsProblem::Invalid);
        }
        self.call(
            app,
            reqwest::Method::POST,
            "/v1/requests/report",
            Some(json!({ "id": id })),
        )
        .await?;
        let _ = self.refresh(app).await;
        Ok(())
    }

    /// Shows or hides the account's online status from its friends.
    pub async fn set_visible<R: Runtime>(
        &self,
        app: &AppHandle<R>,
        visible: bool,
    ) -> Result<(), FriendsProblem> {
        self.call(
            app,
            reqwest::Method::POST,
            "/v1/presence/visible",
            Some(json!({ "visible": visible })),
        )
        .await?;
        self.set(app, |view| {
            view.visible = visible;
            let next = if visible {
                if view.status.as_deref() == Some("dnd") {
                    "dnd"
                } else {
                    "online"
                }
            } else {
                "invisible"
            };
            view.status = Some(next.to_owned());
        });
        Ok(())
    }

    /// Sets the account's presence mode: "online", "dnd", or "invisible".
    pub async fn set_status<R: Runtime>(
        &self,
        app: &AppHandle<R>,
        status: &str,
    ) -> Result<(), FriendsProblem> {
        if !matches!(status, "online" | "dnd" | "invisible") {
            return Err(FriendsProblem::Invalid);
        }
        self.call(
            app,
            reqwest::Method::POST,
            "/v1/presence/status",
            Some(json!({ "status": status })),
        )
        .await?;
        self.set(app, |view| {
            view.status = Some(status.to_owned());
            view.visible = status != "invisible";
        });
        Ok(())
    }

    /// What friends keeps about the account (for its data export).
    pub async fn export<R: Runtime>(&self, app: &AppHandle<R>) -> Result<Value, FriendsProblem> {
        self.call_within(
            app,
            reqwest::Method::GET,
            "/v1/export",
            None,
            MAX_EXPORT_BYTES,
        )
        .await
    }

    // What the interface asks for.

    pub async fn request<R: Runtime>(
        &self,
        app: &AppHandle<R>,
        nick: &str,
    ) -> Result<String, FriendsProblem> {
        let answer = self
            .call(
                app,
                reqwest::Method::POST,
                "/v1/requests",
                Some(json!({ "nick": nick })),
            )
            .await?;
        let _ = self.refresh(app).await;
        Ok(answer["result"].as_str().unwrap_or("sent").to_owned())
    }

    /// accept, decline, cancel, remove, block or unblock someone.
    pub async fn act<R: Runtime>(
        &self,
        app: &AppHandle<R>,
        action: &str,
        id: &str,
    ) -> Result<(), FriendsProblem> {
        if !matches!(
            action,
            "accept" | "decline" | "cancel" | "remove" | "block" | "unblock"
        ) || uuid::Uuid::parse_str(id).is_err()
        {
            return Err(FriendsProblem::Invalid);
        }
        self.call(
            app,
            reqwest::Method::POST,
            &format!("/v1/people/{action}"),
            Some(json!({ "id": id })),
        )
        .await?;
        let _ = self.refresh(app).await;
        Ok(())
    }

    pub async fn open_direct<R: Runtime>(
        &self,
        app: &AppHandle<R>,
        friend: &str,
    ) -> Result<String, FriendsProblem> {
        let answer = self
            .call(
                app,
                reqwest::Method::POST,
                "/v1/rooms/direct",
                Some(json!({ "id": friend })),
            )
            .await?;
        let _ = self.refresh(app).await;
        answer["room"]
            .as_str()
            .map(str::to_owned)
            .ok_or(FriendsProblem::Server)
    }

    pub async fn create_group<R: Runtime>(
        &self,
        app: &AppHandle<R>,
        name: &str,
        members: &[String],
    ) -> Result<String, FriendsProblem> {
        let answer = self
            .call(
                app,
                reqwest::Method::POST,
                "/v1/rooms/group",
                Some(json!({ "name": name, "members": members })),
            )
            .await?;
        let _ = self.refresh(app).await;
        answer["room"]
            .as_str()
            .map(str::to_owned)
            .ok_or(FriendsProblem::Server)
    }

    /// add or remove someone in a group, or rename it.
    pub async fn change_room<R: Runtime>(
        &self,
        app: &AppHandle<R>,
        room: &str,
        action: &str,
        value: &str,
    ) -> Result<(), FriendsProblem> {
        if uuid::Uuid::parse_str(room).is_err() {
            return Err(FriendsProblem::Invalid);
        }
        let body = match action {
            "add" | "remove" => json!({ "id": value }),
            "name" => json!({ "name": value }),
            _ => return Err(FriendsProblem::Invalid),
        };
        self.call(
            app,
            reqwest::Method::POST,
            &format!("/v1/rooms/{room}/{action}"),
            Some(body),
        )
        .await?;
        let _ = self.refresh(app).await;
        Ok(())
    }

    /// Up to 50 messages before `before`, oldest first.
    pub async fn messages<R: Runtime>(
        &self,
        app: &AppHandle<R>,
        room: &str,
        before: Option<i64>,
    ) -> Result<Vec<ChatMessage>, FriendsProblem> {
        if uuid::Uuid::parse_str(room).is_err() {
            return Err(FriendsProblem::Invalid);
        }
        let query = before.map_or_else(String::new, |b| format!("?before={b}"));
        let answer = self
            .call(
                app,
                reqwest::Method::GET,
                &format!("/v1/rooms/{room}/messages{query}"),
                None,
            )
            .await?;
        let mut list: Vec<ChatMessage> = serde_json::from_value(answer["messages"].clone())
            .map_err(|_| FriendsProblem::Server)?;
        list.reverse();
        Ok(list)
    }

    pub async fn send<R: Runtime>(
        &self,
        app: &AppHandle<R>,
        room: &str,
        body: &str,
        reply_to: Option<i64>,
    ) -> Result<ChatMessage, FriendsProblem> {
        if uuid::Uuid::parse_str(room).is_err()
            || body.trim().is_empty()
            || body.chars().count() > 2000
            || reply_to.is_some_and(|id| id <= 0)
        {
            return Err(FriendsProblem::Invalid);
        }
        let mut payload = json!({ "body": body });
        if let Some(parent) = reply_to {
            payload["replyTo"] = json!(parent);
        }
        let answer = self
            .call(
                app,
                reqwest::Method::POST,
                &format!("/v1/rooms/{room}/messages"),
                Some(payload),
            )
            .await?;
        serde_json::from_value(answer["message"].clone()).map_err(|_| FriendsProblem::Server)
    }

    /// Sets per-room notification mute (`0` = unmuted, `-1` = forever, `>0` = Unix seconds).
    pub async fn set_room_mute<R: Runtime>(
        &self,
        app: &AppHandle<R>,
        room: &str,
        until: i64,
    ) -> Result<(), FriendsProblem> {
        if uuid::Uuid::parse_str(room).is_err() || !(-1..=4_102_444_800).contains(&until) {
            return Err(FriendsProblem::Invalid);
        }
        self.call(
            app,
            reqwest::Method::POST,
            &format!("/v1/rooms/{room}/mute"),
            Some(json!({ "until": until })),
        )
        .await?;
        self.set(app, |view| {
            if let Some(target) = view.rooms.iter_mut().find(|r| r.id == room) {
                target.muted_until = until;
            }
        });
        Ok(())
    }

    /// Edits one's own plain-text message within the 15-minute window.
    pub async fn edit<R: Runtime>(
        &self,
        app: &AppHandle<R>,
        message: i64,
        body: &str,
    ) -> Result<ChatMessage, FriendsProblem> {
        if message <= 0 || body.trim().is_empty() || body.chars().count() > 2000 {
            return Err(FriendsProblem::Invalid);
        }
        let answer = self
            .call(
                app,
                reqwest::Method::POST,
                &format!("/v1/messages/{message}/edit"),
                Some(json!({ "body": body })),
            )
            .await?;
        serde_json::from_value(answer["message"].clone()).map_err(|_| FriendsProblem::Server)
    }

    /// Deletes one's own message (excluding ended call records).
    pub async fn delete<R: Runtime>(
        &self,
        app: &AppHandle<R>,
        message: i64,
    ) -> Result<(), FriendsProblem> {
        if message <= 0 {
            return Err(FriendsProblem::Invalid);
        }
        self.call(
            app,
            reqwest::Method::POST,
            &format!("/v1/messages/{message}/delete"),
            None,
        )
        .await?;
        Ok(())
    }

    /// The room was read up to `upto`.
    pub async fn read<R: Runtime>(
        &self,
        app: &AppHandle<R>,
        room: &str,
        upto: i64,
    ) -> Result<(), FriendsProblem> {
        if uuid::Uuid::parse_str(room).is_err() {
            return Err(FriendsProblem::Invalid);
        }
        self.call(
            app,
            reqwest::Method::POST,
            &format!("/v1/rooms/{room}/read"),
            Some(json!({ "upto": upto })),
        )
        .await?;
        self.set(app, |view| {
            if let Some(room) = view.rooms.iter_mut().find(|r| r.id == room) {
                room.unread = 0;
            }
        });
        Ok(())
    }

    /// The team's replies written up to `at` were read.
    pub(crate) fn fenek_replies_read<R: Runtime>(&self, app: &AppHandle<R>, at: i64) {
        self.set(app, |view| {
            for reply in view.fenek_replies.iter_mut().filter(|r| r.at <= at) {
                reply.seen = true;
            }
        });
    }

    /// Sends the picture a report on a screenshot carries: this launcher's
    /// copy (a PNG of at most [`crate::shots::REPORT_BYTES`]), after the
    /// report itself.
    pub async fn report_picture<R: Runtime>(
        &self,
        app: &AppHandle<R>,
        message: i64,
        png: Vec<u8>,
    ) -> Result<(), FriendsProblem> {
        if message <= 0 || png.is_empty() || png.len() > crate::shots::REPORT_BYTES {
            return Err(FriendsProblem::Invalid);
        }
        let token = self.token(app).await?;
        let request = self
            .http
            .post(format!("{}/v1/messages/{message}/report/picture", base()))
            .bearer_auth(token)
            .header(reqwest::header::ACCEPT, "application/json")
            .header(reqwest::header::CONTENT_TYPE, "image/png")
            .timeout(Duration::from_secs(180))
            .body(png);
        let response = crate::connectivity::send(request)
            .await
            .map_err(|_| FriendsProblem::Network)?;
        let status = response.status().as_u16();
        let bytes = crate::launcher_account::body_within(response, MAX_RESPONSE_BYTES)
            .await
            .map_err(|_| FriendsProblem::Network)?;
        if (200..300).contains(&status) {
            Ok(())
        } else {
            let value: Value = serde_json::from_slice(&bytes).unwrap_or(Value::Null);
            Err(problem_of(status, &value))
        }
    }

    pub async fn report<R: Runtime>(
        &self,
        app: &AppHandle<R>,
        message: i64,
        reason: &str,
    ) -> Result<(), FriendsProblem> {
        self.call(
            app,
            reqwest::Method::POST,
            &format!("/v1/messages/{message}/report"),
            Some(json!({ "reason": reason.chars().take(500).collect::<String>() })),
        )
        .await
        .map(drop)
    }
}

/// Text from another player made fit for a system notification: one line of
/// at most `max` characters, no control or direction characters, and on Linux
/// no markup (its notification servers read a little HTML in the body).
pub(crate) fn notification_text(text: &str, max: usize) -> String {
    let clean: String = text
        .chars()
        .map(|c| if c == '\n' || c == '\t' { ' ' } else { c })
        .filter(|c| {
            !c.is_control()
                && !matches!(c, '\u{200E}' | '\u{200F}' | '\u{202A}'..='\u{202E}' | '\u{2066}'..='\u{2069}')
        })
        .collect();
    let clean = clean.trim();
    let mut short: String = clean.chars().take(max).collect();
    if clean.chars().count() > max {
        short.push('…');
    }
    if cfg!(target_os = "linux") {
        short = short
            .replace('&', "&amp;")
            .replace('<', "&lt;")
            .replace('>', "&gt;");
    }
    short
}

/// A call between two that rings for `me`, who has not taken it.
fn rings_for(call: &Value, me: &str) -> bool {
    call["direct"].as_bool() == Some(true)
        && call["ringing"].as_bool() == Some(true)
        && call["caller"].as_str().is_some_and(|caller| caller != me)
        && !call["seats"]
            .as_array()
            .is_some_and(|seats| seats.iter().any(|s| s["id"].as_str() == Some(me)))
}

/// "is calling you" in the launcher's language.
fn call_words(language: &str) -> &'static str {
    crate::i18n::t(language, "friends.calling")
}

/// The links in the friends service's answer that the launcher opens, oldest first.
fn site_links_of(answer: &Value) -> Vec<crate::site_link::SiteLink> {
    answer["links"]
        .as_array()
        .map(|list| {
            list.iter()
                .take(MAX_SITE_LINKS)
                .filter_map(|l| {
                    crate::site_link::of_section(l["kind"].as_str()?, l["slug"].as_str()?)
                })
                .collect()
        })
        .unwrap_or_default()
}

/// A notification's title for a project sent from the website.
fn site_link_words(language: &str) -> &'static str {
    crate::i18n::t(language, "friends.siteLink")
}

fn shot_words(language: &str) -> &'static str {
    crate::i18n::t(language, "friends.screenshot")
}

fn pack_words(language: &str) -> &'static str {
    crate::i18n::t(language, "friends.packInvite")
}

fn emote_fallbacks() -> &'static std::collections::HashMap<String, String> {
    static FALLBACKS: std::sync::OnceLock<std::collections::HashMap<String, String>> =
        std::sync::OnceLock::new();
    FALLBACKS.get_or_init(|| {
        #[derive(Deserialize)]
        struct RawEmotes {
            fallbacks: std::collections::HashMap<String, String>,
        }
        serde_json::from_str::<RawEmotes>(include_str!("../../shared/chat-emotes.json"))
            .map(|r| r.fallbacks)
            .unwrap_or_default()
    })
}

fn emote_fallback(emote: &str) -> &'static str {
    emote_fallbacks()
        .get(emote)
        .map(String::as_str)
        .unwrap_or("🦊")
}

fn pack_updated_words(language: &str) -> &'static str {
    crate::i18n::t(language, "friends.packUpdated")
}

/// The cosmetic an achievement for invited friends opens, in the launcher's
/// language; none for any other.
fn reward_name(language: &str, achievement: &str) -> Option<&'static str> {
    let cosmetic = match achievement {
        "invite_friend" => "lightning_wings",
        "invite_friends_3" => "storm_crown",
        "invite_friends_5" => "storm_cub",
        _ => return None,
    };
    crate::i18n::try_t(language, &format!("cosmetics.{cosmetic}"))
}

fn request_words(language: &str) -> &'static str {
    crate::i18n::t(language, "friends.friendRequest")
}

/// A request in Minecraft's own list: "wants to be your friend in
/// Minecraft", in the launcher's language.
pub(crate) fn mc_request_words(language: &str) -> &'static str {
    crate::i18n::t(language, "friends.mcFriendRequest")
}

/// A Minecraft friend now in a world others can join: "is in a
/// Minecraft world you can join", in the launcher's language.
pub(crate) fn mc_world_words(language: &str) -> &'static str {
    crate::i18n::t(language, "friends.mcWorld")
}

/// What a notification shows of a chat message, in the launcher's language:
/// an invite or a request for one in words, never its text. A world's invite code lets anyone into
/// the room and a server invite names the server's address or number, and notifications
/// stay on the screen and in the system's list. Other messages as they are.
fn message_words<'a>(body: &'a str, language: &str) -> &'a str {
    /// How the interface writes invites (`worldInvite.ts`, `invite.ts`).
    const WORLD_INVITE: &str = "🌍 world";
    /// A call into a room its reader is in already.
    const WORLD_CALL: &str = "🌍 room";
    const SERVER_INVITE: &str = "🎮 invite";
    const SERVER_SHARE: &str = "🖥 server";
    /// A catalog project (`projectShare.ts`): `📦 <kind> <slug>`.
    const PROJECT_SHARE: &str = "📦";
    const PROJECT_KINDS: [&str; 6] = [
        "mod",
        "modpack",
        "resourcepack",
        "shader",
        "datapack",
        "map",
    ];
    const WORLD_ASK: &str = "🙋 world";
    const WORLD_OPEN: &str = "🔓 world";
    let start = body.trim_start_matches(|c: char| {
        c.is_whitespace()
            || c.is_control()
            || matches!(c, '\u{200B}'..='\u{200F}' | '\u{202A}'..='\u{202E}' | '\u{2060}'..='\u{2069}' | '\u{FEFF}')
    });
    let world = crate::i18n::t(language, "friends.inviteWorld");
    let server = crate::i18n::t(language, "friends.inviteServer");
    let ask = crate::i18n::t(language, "friends.askWorld");
    let open = crate::i18n::t(language, "friends.askOpenWorld");
    let project = crate::i18n::t(language, "friends.catalogProject");
    let starts = |word: &str| {
        start
            .strip_prefix(word)
            .is_some_and(|rest| rest.is_empty() || rest.starts_with(char::is_whitespace))
    };
    if starts(WORLD_INVITE) || starts(WORLD_CALL) {
        world
    } else if starts(SERVER_INVITE) || starts(SERVER_SHARE) {
        server
    } else if starts(WORLD_ASK) {
        ask
    } else if starts(WORLD_OPEN) {
        open
    } else if PROJECT_KINDS
        .iter()
        .any(|kind| starts(&format!("{PROJECT_SHARE} {kind}")))
    {
        project
    } else {
        body
    }
}

/// Marks the presence of a game in a room's world; the interface
/// shows it as "in the world <name>".
pub const WORLD_PRESENCE: &str = "🌍 ";

/// What friends see while the game runs: the game, or the world of the room
/// it plays in. At most 60 characters, as the friends service takes.
pub fn playing_text(instance: &crate::storage::models::InstanceFile) -> String {
    if instance.world_room.is_some() {
        let name: String = instance.display_name.chars().take(56).collect();
        return format!("{WORLD_PRESENCE}{}", name.trim());
    }
    match &instance.loader {
        Some(loader) => format!("Minecraft {} · {}", instance.version_id, loader.kind.name()),
        None => format!("Minecraft {}", instance.version_id),
    }
}

/// Validates a public Minecraft server `host[:port]` for opt-in presence sharing,
/// rejecting IPv4 addresses that are not public (private, shared CGNAT and
/// Tailscale, reserved) and local hostnames.
fn clean_public_server(raw: &str) -> Option<String> {
    let trimmed = raw.trim();
    if trimmed.is_empty() || trimmed.len() > 255 || !trimmed.is_ascii() {
        return None;
    }
    let (host, port) = match trimmed.rsplit_once(':') {
        Some((h, p)) => {
            let num: u16 = p.parse().ok()?;
            if num == 0 {
                return None;
            }
            (h, Some(num))
        }
        None => (trimmed, None),
    };
    if host.is_empty()
        || host.len() > 253
        || host.starts_with('.')
        || host.ends_with('.')
        || host.contains("..")
        || !host.contains('.')
        || !host
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || b == b'.' || b == b'-')
    {
        return None;
    }
    if let Ok(ip) = host.parse::<std::net::Ipv4Addr>()
        && !crate::net::is_public_ip(ip.into())
    {
        return None;
    }
    let lower = host.to_ascii_lowercase();
    if lower.ends_with(".local") || lower.ends_with(".localhost") || lower.ends_with(".internal") {
        return None;
    }
    Some(match port {
        Some(p) => format!("{lower}:{p}"),
        None => lower,
    })
}

/// Structured rich presence for a running installation, optionally including a
/// public multiplayer server when the player opted in (`friends_share_server`).
pub fn playing_activity(
    instance: &crate::storage::models::InstanceFile,
    server_if_shared: Option<&str>,
) -> FriendActivity {
    use crate::loader::LoaderKind;
    let loader = instance.loader.as_ref().and_then(|l| match l.kind {
        LoaderKind::Fabric => Some("fabric".to_owned()),
        LoaderKind::Forge => Some("forge".to_owned()),
        LoaderKind::NeoForge => Some("neoforge".to_owned()),
        LoaderKind::Quilt => Some("quilt".to_owned()),
        _ => None,
    });
    let version = Some(instance.version_id.clone());
    if let Some(room) = instance.world_room.as_deref() {
        let name: String = instance.display_name.trim().chars().take(64).collect();
        return FriendActivity {
            kind: "world".to_owned(),
            version,
            loader,
            world_room: Some(room.to_owned()),
            world_name: (!name.is_empty()).then_some(name),
            server: None,
        };
    }
    if let Some(server) = server_if_shared.and_then(clean_public_server) {
        return FriendActivity {
            kind: "server".to_owned(),
            version,
            loader,
            world_room: None,
            world_name: None,
            server: Some(server),
        };
    }
    FriendActivity {
        kind: "game".to_owned(),
        version,
        loader,
        world_room: None,
        world_name: None,
        server: None,
    }
}

/// A message its author edited, as the chat takes it.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
struct Edited {
    room: String,
    message: i64,
    body: String,
    edited_at: i64,
    /// Both warnings always go, so an edit clears one as well as sets it.
    device_code: bool,
    suspect: bool,
}

/// Reads an `edited` event of the friends service; none when it is not one.
fn edited_of(event: &Value) -> Option<Edited> {
    Some(Edited {
        room: event["room"]
            .as_str()
            .filter(|r| uuid::Uuid::parse_str(r).is_ok())?
            .to_owned(),
        message: event["message"].as_i64()?,
        body: event["body"].as_str()?.to_owned(),
        edited_at: event["editedAt"].as_i64()?,
        device_code: event["deviceCode"].as_bool() == Some(true),
        suspect: event["suspect"].as_bool() == Some(true),
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_reaction_answer_names_the_one_it_replaced_within_bounds() {
        let got = reacted(&json!({ "added": true, "replaced": "🔥" }));
        assert_eq!(
            got,
            Reacted {
                added: true,
                replaced: Some("🔥".to_owned())
            }
        );
        assert_eq!(reacted(&json!({ "added": false })), Reacted::default());
        for bad in [json!(" "), json!("x".repeat(41)), json!(5)] {
            let got = reacted(&json!({ "added": true, "replaced": bad }));
            assert_eq!(got.replaced, None);
        }
    }

    #[test]
    fn only_known_projects_pass_from_the_website() {
        let mut list: Vec<Value> = vec![
            json!({ "id": 1, "kind": "world", "slug": "sky_block-2", "at": 1 }),
            json!({ "kind": "map", "slug": "x" }),
            json!({ "kind": "mod", "slug": "../../etc" }),
            json!({ "kind": "mod", "slug": 5 }),
            json!({ "kind": "mod" }),
            json!("fenek://mod/x"),
        ];
        list.extend((0..30).map(|n| json!({ "kind": "mod", "slug": format!("m{n}") })));
        let links = site_links_of(&json!({ "links": list }));
        assert_eq!(links.len(), 15, "the first 20, of which 5 are junk");
        assert_eq!(
            (links[0].kind, links[0].slug.as_str()),
            ("world", "sky_block-2")
        );
        assert!(site_links_of(&json!({ "links": "x" })).is_empty());
        assert!(site_links_of(&Value::Null).is_empty());
    }

    #[test]
    fn the_next_connection_opens_before_the_token_ends() {
        let secs = Duration::from_secs;
        assert_eq!(renew_in(secs(600)), secs(575));
        // Never at once, whatever the token says.
        assert_eq!(renew_in(secs(20)), secs(5));
        assert_eq!(renew_in(Duration::ZERO), secs(5));
        assert!(is_message(r#"{"type":"message","message":{"id":1}}"#));
        assert!(!is_message(r#"{"type":"rooms"}"#));
        assert!(!is_message("junk"));
    }

    #[test]
    fn a_lost_connection_waits_a_random_while() {
        let waits: Vec<Duration> = (0..200).map(|_| spread(Duration::from_secs(30))).collect();
        assert!(
            waits
                .iter()
                .all(|w| *w >= Duration::from_secs(1) && *w <= Duration::from_secs(30))
        );
        assert!(
            waits.iter().any(|w| *w != waits[0]),
            "not all the same moment"
        );
    }

    #[test]
    fn presence_names_the_game_or_the_room_world() {
        use crate::storage::document::SCHEMA_VERSION;
        use crate::storage::models::{InstallationHealth, InstanceFile, Resolution};
        use crate::storage::paths::InstanceId;
        let mut instance = InstanceFile {
            schema_version: SCHEMA_VERSION,
            id: InstanceId::generate(),
            display_name: "Our base".into(),
            version_id: "1.21.1".into(),
            manifest_sha1: None,
            created_at: chrono::Utc::now(),
            last_played_at: None,
            played_seconds: 0,
            max_heap_mib: 4096,
            memory_auto: false,
            resolution: Resolution::default(),
            health: InstallationHealth::Ready,
            last_result: None,
            java: None,
            loader: None,
            jar_mods: Vec::new(),
            liteloader: None,
            notes: String::new(),
            java_provider: None,
            custom_java: None,
            java_major: None,
            smooth: None,
            smooth_declined: false,
            gamepad: None,
            rtx: None,
            frames: None,
            guard: false,
            guarded: None,
            skins_eased: None,
            graphics: Default::default(),
            compat: Default::default(),
            sandbox: Default::default(),
            jvm_arguments: String::new(),
            profile: None,
            game_arguments: String::new(),
            fullscreen: false,
            launcher_skins: true,
            own_game_settings: false,
            world_room: None,
            server_build: None,
            icon: None,
            group: String::new(),
            labels: Vec::new(),
            shared: None,
            open_console: false,
            phone_resolution: Default::default(),
            frames_resolution: None,
            zink: false,
            phone_renderer: Default::default(),
            retina_off: false,
        };
        assert_eq!(playing_text(&instance), "Minecraft 1.21.1");
        instance.world_room = Some("7f1d3b8e-2c4a-4f7e-9b1a-0c2d3e4f5a6b".into());
        assert_eq!(playing_text(&instance), "🌍 Our base");
        instance.display_name = "Ж".repeat(64);
        let long = playing_text(&instance);
        assert!(long.starts_with(WORLD_PRESENCE));
        assert!(long.chars().count() <= 60);
    }

    #[test]
    fn notification_text_is_one_short_clean_line() {
        assert_eq!(
            notification_text("hi\nthere\u{202E}!\u{7}", 40),
            "hi there!"
        );
        let long = "a".repeat(200);
        let short = notification_text(&long, 160);
        assert_eq!(short.chars().count(), 161);
        assert!(short.ends_with('…'));
        let markup = notification_text("<a href=\"x\">&</a>", 40);
        if cfg!(target_os = "linux") {
            assert_eq!(markup, "&lt;a href=\"x\"&gt;&amp;&lt;/a&gt;");
        } else {
            assert_eq!(markup, "<a href=\"x\">&</a>");
        }
        assert_eq!(request_words("ru-RU"), "хочет добавить вас в друзья");
        assert_eq!(call_words("ru"), "звонит вам");
        assert_eq!(call_words("zz"), "is calling you");
        let call = |caller: &str, ringing: bool, seats: Value| json!({ "direct": true, "ringing": ringing, "caller": caller, "seats": seats });
        assert!(rings_for(&call("a", true, json!([{ "id": "a" }])), "b"));
        assert!(
            !rings_for(&call("b", true, json!([{ "id": "b" }])), "b"),
            "my own"
        );
        assert!(
            !rings_for(&call("a", false, json!([{ "id": "a" }])), "b"),
            "taken"
        );
        assert!(
            !rings_for(&call("a", true, json!([{ "id": "b" }])), "b"),
            "seated"
        );
        assert!(
            !rings_for(&json!({ "ringing": true, "caller": "a" }), "b"),
            "a group's"
        );
        assert!(!rings_for(&json!("junk"), "b"));
        assert_ne!(request_words("pt-BR"), "wants to be your friend");
        assert_eq!(request_words("zz"), "wants to be your friend");
    }

    #[test]
    fn a_notification_names_an_invite_without_its_code_or_address() {
        let code = "AbCdEfGhIjKlMnOpQrStUv";
        for body in [
            format!("🌍 world {code}"),
            format!("  \n\u{200B}\u{202E}🌍 world {code}"),
            "🌍 world ../../v1/rooms".to_owned(),
            "🌍 world".to_owned(),
            format!("🌍 world\t{code}"),
            "🌍 room 0b6f2c1e-5d4a-4f3b-9c2d-1e0f9a8b7c6d".to_owned(),
        ] {
            assert_eq!(message_words(&body, "ru-RU"), "Приглашение в мир", "{body}");
            assert_eq!(message_words(&body, "en"), "Invitation to a world");
            assert_eq!(message_words(&body, "ar"), "دعوة إلى عالم");
        }
        for body in [
            "🎮 invite play.example.org:25565 1.21.1 fabric",
            "\t🎮 invite 203.0.113.7 1.20.1",
            "🖥 server 1042",
            "\u{202E}🖥 server a77",
        ] {
            assert_eq!(message_words(body, "ru"), "Приглашение на сервер", "{body}");
            assert_ne!(message_words(body, "de-DE"), "Invitation to a server");
            assert_eq!(message_words(body, "zz"), "Invitation to a server");
            assert_eq!(message_words(body, ""), "Invitation to a server");
        }
        for body in ["🙋 world Our base", "\u{202E}🙋 world <b>x</b>"] {
            assert_eq!(
                message_words(body, "ru"),
                "Просит приглашение в мир",
                "{body}"
            );
            assert_eq!(
                message_words(body, "en-GB"),
                "Asks for an invitation to a world"
            );
            assert_eq!(message_words(body, "ar"), "يطلب دعوة إلى عالم");
        }
        for body in ["📦 mod sodium", "\u{202E}📦 map skyblock", "📦 shader bsl"] {
            assert_eq!(message_words(body, "ru"), "Из каталога модов", "{body}");
            assert_eq!(message_words(body, "en"), "From the mods catalog");
            assert_eq!(message_words(body, "ar"), "من كتالوج التعديلات");
        }
        let open = "🔓 world 0b6f2c1e-5d4a-4f3b-9c2d-1e0f9a8b7c6d";
        assert_eq!(message_words(open, "ru"), "Просит открыть мир");
        assert_eq!(message_words(open, "en"), "Asks you to open a world");
        assert_eq!(message_words(open, "ar"), "يطلب فتح عالم");
        // Everything else as it was written; the notification cleans it.
        for body in [
            "",
            "hi",
            "the 🌍 world is round",
            "🌍 worlds",
            "🌍 Дом",
            "🎮 invited",
            "🖥 servers",
            "🙋 worlds",
            "🔓 worlds",
            "📦 mods sodium",
            "📦 plugin x",
            "📦",
        ] {
            assert_eq!(message_words(body, "ru"), body);
        }
    }

    #[test]
    fn answers_become_problems() {
        let body = |e: &str| json!({ "error": e });
        assert_eq!(
            problem_of(401, &body("unauthorized")),
            FriendsProblem::SignedOut
        );
        assert_eq!(
            problem_of(404, &body("no_such_nick")),
            FriendsProblem::NoSuchNick
        );
        assert_eq!(
            problem_of(409, &body("you_blocked")),
            FriendsProblem::YouBlocked
        );
        assert_eq!(problem_of(429, &body("limit")), FriendsProblem::Limit);
        assert_eq!(problem_of(429, &body("too_many")), FriendsProblem::TooMany);
        assert_eq!(
            problem_of(403, &body("links_paused")),
            FriendsProblem::LinksPaused
        );
        assert_eq!(
            problem_of(403, &body("not_owner")),
            FriendsProblem::NotOwner
        );
        assert_eq!(problem_of(403, &body("mute")), FriendsProblem::Muted);
        assert_eq!(problem_of(409, &body("full")), FriendsProblem::Full);
        assert_eq!(problem_of(409, &body("endpoint")), FriendsProblem::Server);
        // A call's line reads with its kind; a message someone wrote has none.
        let line: ChatMessage = serde_json::from_value(json!({
            "id": 1, "room": "r", "sender": "s", "body": "754", "created": 1, "kind": "call"
        }))
        .unwrap();
        assert_eq!(line.kind, "call");
        let text: ChatMessage = serde_json::from_value(json!({
            "id": 1, "room": "r", "sender": "s", "body": "hi", "created": 1
        }))
        .unwrap();
        assert!(text.kind.is_empty());
        assert!(serde_json::to_value(&text).unwrap().get("kind").is_none());
        assert!(!text.suspect);
        assert!(
            serde_json::to_value(&text)
                .unwrap()
                .get("suspect")
                .is_none()
        );
        let spread: ChatMessage = serde_json::from_value(json!({
            "id": 2, "room": "r", "sender": "s", "body": "x.example", "created": 1, "suspect": true
        }))
        .unwrap();
        assert!(spread.suspect);
        assert_eq!(serde_json::to_value(&spread).unwrap()["suspect"], true);
        assert_eq!(problem_of(403, &body("ban")), FriendsProblem::Banned);
        assert_eq!(
            problem_of(403, &body("email_not_confirmed")),
            FriendsProblem::EmailNotConfirmed
        );
        assert_eq!(problem_of(500, &Value::Null), FriendsProblem::Server);
    }

    #[test]
    fn presence_and_sanctions_read_into_the_view() {
        let state: StateAnswer = serde_json::from_value(json!({
            "me": { "id": "a", "nick": "Alice", "visible": false,
                    "sanction": { "kind": "mute", "until": 99, "reason": "x" } },
            "friends": [
                { "id": "b", "nick": "Bob", "since": 5, "online": true, "playing": "Minecraft 1.21.1" },
                { "id": "c", "nick": "Carol", "since": 6 }
            ],
            "incoming": [], "outgoing": [], "blocked": [],
        }))
        .unwrap();
        assert!(!state.me.visible);
        assert_eq!(
            state.me.sanction,
            Some(Sanction {
                kind: "mute".into(),
                until: 99
            })
        );
        assert!(state.friends[0].online);
        assert_eq!(
            state.friends[0].playing.as_deref(),
            Some("Minecraft 1.21.1")
        );
        assert!(!state.friends[1].online && state.friends[1].playing.is_none());
        // An older server says nothing of it: shown, no sanction.
        let old: StateAnswer = serde_json::from_value(json!({
            "me": { "id": "a", "nick": "Alice" },
            "friends": [], "incoming": [], "outgoing": [], "blocked": [],
        }))
        .unwrap();
        assert!(old.me.visible && old.me.sanction.is_none());
    }

    #[test]
    fn server_lists_read_into_the_view() {
        let state: StateAnswer = serde_json::from_value(json!({
            "me": { "id": "a", "nick": "Alice" },
            "friends": [{ "id": "b", "nick": "Bob", "since": 5 }],
            "incoming": [{ "id": "c", "nick": "Carol", "at": 6 }],
            "outgoing": [],
            "blocked": [],
        }))
        .unwrap();
        assert_eq!(state.friends[0].at, 5);
        assert_eq!(state.incoming[0].nick, "Carol");
    }

    #[test]
    fn lists_still_come_when_the_rooms_do_not_read() {
        let state = || {
            Ok(json!({
                "me": { "id": "a", "nick": "Alice" },
                "friends": [{ "id": "b", "nick": "Bob", "since": 5 }],
                "incoming": [], "outgoing": [], "blocked": [],
            }))
        };
        let mut view = FriendsView::default();
        let rooms = json!({ "rooms": [{
            "id": "r", "kind": "direct", "name": "", "owner": "a",
            "members": [], "last": null, "unread": 2,
        }] });
        assert_eq!(apply_lists(&mut view, state(), Ok(rooms)), Ok(()));
        assert_eq!(view.rooms.len(), 1);
        // Too large: the lists come, the old rooms stay, the problem shows.
        assert_eq!(
            apply_lists(&mut view, state(), Err(FriendsProblem::Server)),
            Ok(())
        );
        assert!(view.signed_in);
        assert_eq!(view.friends[0].nick, "Bob");
        assert_eq!(view.rooms.len(), 1);
        assert_eq!(view.problem, Some(FriendsProblem::Server));
        let mut fresh = FriendsView::default();
        assert_eq!(
            apply_lists(&mut fresh, state(), Ok(json!({ "rooms": "junk" }))),
            Ok(())
        );
        assert!(fresh.signed_in && fresh.rooms.is_empty());
        // Without the lists, or signed out, it fails as before.
        assert_eq!(
            apply_lists(
                &mut fresh,
                Err(FriendsProblem::Server),
                Ok(json!({ "rooms": [] }))
            ),
            Err(FriendsProblem::Server)
        );
        assert_eq!(
            apply_lists(&mut fresh, state(), Err(FriendsProblem::SignedOut)),
            Err(FriendsProblem::SignedOut)
        );
    }

    #[test]
    fn an_edit_says_both_warnings_set_or_cleared() {
        let room = "6f1c2a7e-9a51-4d3e-8b8f-2a1d5c3e4f60";
        let event = |flags: Value| {
            let mut event = json!({
                "type": "edited", "room": room, "message": 7,
                "body": "free skins", "editedAt": 1_764_000_100,
            });
            for (key, value) in flags.as_object().unwrap() {
                event[key] = value.clone();
            }
            event
        };
        let marked = edited_of(&event(json!({ "suspect": true, "deviceCode": true }))).unwrap();
        assert!(marked.suspect && marked.device_code);
        let out = serde_json::to_value(&marked).unwrap();
        assert_eq!(out["suspect"], json!(true));
        assert_eq!(out["deviceCode"], json!(true));
        assert_eq!(out["editedAt"], json!(1_764_000_100));
        // Cleared or left out: false, and still said, so the chat drops it.
        for flags in [json!({ "suspect": false, "deviceCode": false }), json!({})] {
            let out = serde_json::to_value(edited_of(&event(flags)).unwrap()).unwrap();
            assert_eq!(out["suspect"], json!(false));
            assert_eq!(out["deviceCode"], json!(false));
        }
        // Junk is no edit.
        assert!(
            edited_of(&json!({ "room": "not-a-room", "message": 7, "body": "x", "editedAt": 1 }))
                .is_none()
        );
        assert!(
            edited_of(&json!({ "room": room, "message": "7", "body": "x", "editedAt": 1 }))
                .is_none()
        );
        assert!(edited_of(&json!({ "room": room, "message": 7, "editedAt": 1 })).is_none());
    }

    #[test]
    fn chat_message_preserves_device_code_flag() {
        let raw = json!({
            "id": 42,
            "room": "r1",
            "sender": "u2",
            "body": "go to microsoft.com/link code ABCD-1234",
            "created": 1_764_000_000,
            "deviceCode": true
        });
        let msg: ChatMessage = serde_json::from_value(raw).unwrap();
        assert!(msg.device_code);
        let out = serde_json::to_value(&msg).unwrap();
        assert_eq!(out["deviceCode"], json!(true));
        let plain: ChatMessage = serde_json::from_value(json!({
            "id": 43, "room": "r1", "sender": "u2", "body": "hi", "created": 1_764_000_001
        }))
        .unwrap();
        assert!(!plain.device_code);
        assert!(
            serde_json::to_value(&plain)
                .unwrap()
                .get("deviceCode")
                .is_none()
        );
    }

    #[test]
    fn clean_public_server_accepts_public_and_rejects_private_addresses() {
        assert_eq!(
            clean_public_server("Play.Hypixel.Net:25565").as_deref(),
            Some("play.hypixel.net:25565")
        );
        assert_eq!(
            clean_public_server("mc.example.org").as_deref(),
            Some("mc.example.org")
        );
        for bad in [
            "",
            "localhost",
            "127.0.0.1:25565",
            "192.168.0.10",
            "10.0.0.5:25565",
            "172.16.1.1",
            "100.64.0.1",
            "100.101.102.103:25565",
            "198.18.0.1",
            "240.0.0.1",
            "mybox.local",
            "bad host.com",
            "play.example.com:0",
        ] {
            assert!(clean_public_server(bad).is_none(), "expected reject: {bad}");
        }
    }

    #[test]
    fn apply_lists_preserves_dnd_status_and_friend_activity() {
        let state = json!({
            "me": { "id": "a", "nick": "Alice", "visible": true, "status": "dnd" },
            "friends": [{
                "id": "b",
                "nick": "Bob",
                "since": 5,
                "online": true,
                "status": "online",
                "playing": "Minecraft 1.21.1 · Fabric",
                "activity": {
                    "kind": "server",
                    "version": "1.21.1",
                    "loader": "fabric",
                    "server": "play.hypixel.net"
                }
            }],
            "incoming": [], "outgoing": [], "blocked": []
        });
        let mut view = FriendsView::default();
        assert_eq!(
            apply_lists(&mut view, Ok(state), Ok(json!({ "rooms": [] }))),
            Ok(())
        );
        assert_eq!(view.status.as_deref(), Some("dnd"));
        assert!(view.visible);
        let bob = &view.friends[0];
        assert_eq!(bob.status.as_deref(), Some("online"));
        assert_eq!(
            bob.activity.as_ref().and_then(|a| a.server.as_deref()),
            Some("play.hypixel.net")
        );
    }
}
