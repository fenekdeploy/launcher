use std::collections::HashMap;
use std::sync::atomic::{AtomicBool, AtomicI64, AtomicUsize, Ordering};
use std::sync::{Arc, Mutex};

use serde_json::{Value, json};
use tokio::io::{AsyncReadExt, AsyncWriteExt};
use tokio::net::TcpListener;

use super::pace::Pace;
use super::wire::{self, Action, Prefs, Refusal, Status};
use super::*;

// ---- the wire -------------------------------------------------------------

const A: &str = "0123456789abcdef0123456789abcdef";
const B: &str = "fedcba9876543210fedcba9876543210";
const C: &str = "00000000000000000000000000000c0c";

#[test]
fn a_profile_id_is_32_hex_digits_with_or_without_dashes() {
    assert_eq!(wire::profile_id(A).as_deref(), Some(A));
    assert_eq!(
        wire::profile_id("0123456789ABCDEF0123456789ABCDEF").as_deref(),
        Some(A)
    );
    assert_eq!(
        wire::profile_id("01234567-89ab-cdef-0123-456789abcdef").as_deref(),
        Some(A)
    );
    for junk in [
        "",
        "0123456789abcdef0123456789abcde",
        "0123456789abcdef0123456789abcdef0",
        "0123456789abcdef0123456789abcdeg",
        "0123456-789ab-cdef-0123-456789abcdef",
        "01234567-89ab-cdef-0123-456789abcdeff",
        "01234567-89ab-cdef-0123-4567-9abcdef",
        "../../../../../../../../etc/passwd..",
        "0123456789abcdef\n0123456789abcdef",
        "０１２３456789abcdef0123456789abcdef",
    ] {
        assert_eq!(wire::profile_id(junk), None, "{junk:?}");
    }
}

#[test]
fn a_name_is_1_to_16_letters_digits_or_underscores() {
    for good in ["a", "Steve", "Alex_2007", "ABCDEFGHIJKLMNOP", "_"] {
        assert!(wire::name_ok(good), "{good}");
    }
    for junk in [
        "",
        "ABCDEFGHIJKLMNOPQ",
        "two words",
        "Стив",
        "<b>Steve</b>",
        "Steve\u{202e}",
        "Steve\u{0}",
        "Steve\n",
        "Steve-1",
        "Ste\u{301}ve",
        "\u{200b}Steve",
    ] {
        assert!(!wire::name_ok(junk), "{junk:?}");
    }
}

fn person(id: &str, name: &str) -> Value {
    json!({ "profileId": id, "name": name })
}

#[test]
fn lists_keep_only_good_entries_once_each() {
    let body = json!({
        "friends": [
            person(A, "Alice"),
            person(A, "AliceAgain"),
            person(B, "<script>"),
            person("not-an-id", "Mallory"),
            { "profileId": C },
            { "name": "NoId" },
            7,
            null,
            person(C, "Carol"),
        ],
        "incomingRequests": [person(A, "Alice"), person(B, "Bob")],
        "outgoingRequests": [person(B, "Bob"), "junk"],
        "extra": { "anything": true }
    });
    let lists = wire::parse_lists(body.to_string().as_bytes()).unwrap();
    let ids = |l: &Vec<Person>| l.iter().map(|p| p.name.clone()).collect::<Vec<_>>();
    assert_eq!(ids(&lists.friends), ["Alice", "Carol"]);
    // A friend is not also a request; a player asking is not also asked.
    assert_eq!(ids(&lists.incoming), ["Bob"]);
    assert!(lists.outgoing.is_empty());
}

#[test]
fn lists_are_bounded_and_junk_is_refused() {
    let many: Vec<Value> = (0..wire::MAX_FRIENDS + 50)
        .map(|i| person(&format!("{i:032x}"), &format!("p{i}")))
        .collect();
    let requests: Vec<Value> = (0..wire::MAX_REQUESTS + 50)
        .map(|i| person(&format!("{:032x}", i + 100_000), &format!("r{i}")))
        .collect();
    let body = json!({ "friends": many, "incomingRequests": requests });
    let lists = wire::parse_lists(body.to_string().as_bytes()).unwrap();
    assert_eq!(lists.friends.len(), wire::MAX_FRIENDS);
    assert_eq!(lists.incoming.len(), wire::MAX_REQUESTS);

    for junk in [
        &b""[..],
        b"null",
        b"[]",
        b"\"friends\"",
        b"{\"friends\":[",
        b"<html><body>Bad gateway</body></html>",
    ] {
        assert_eq!(
            wire::parse_lists(junk),
            None,
            "{}",
            String::from_utf8_lossy(junk)
        );
    }
    // Missing lists are empty.
    assert_eq!(wire::parse_lists(b"{}"), Some(Lists::default()));
    let huge = format!(
        "{{\"friends\":[],\"pad\":\"{}\"}}",
        "x".repeat(wire::MAX_BYTES)
    );
    assert_eq!(wire::parse_lists(huge.as_bytes()), None);
}

#[test]
fn presence_keeps_known_statuses_and_sane_times() {
    let now = 1_800_000_000;
    let body = json!({ "presence": [
        { "profileId": A, "status": "PLAYING_HOSTED_SERVER", "lastUpdated": "2026-11-15T08:00:00Z", "pmid": A },
        { "profileId": B, "status": "SOMETHING_NEW" },
        { "profileId": C, "status": "ONLINE", "lastUpdated": "1999-01-01T00:00:00Z" },
        { "profileId": C, "status": "OFFLINE" },
        { "profileId": "x", "status": "ONLINE" },
        { "profileId": B, "status": "online" },
        { "profileId": "11111111111111111111111111111111", "status": "OFFLINE", "lastUpdated": "2099-01-01T00:00:00Z" },
        { "profileId": "22222222222222222222222222222222", "status": "PLAYING_SERVER", "lastUpdated": "not a time" },
        { "profileId": "33333333333333333333333333333333", "status": "PLAYING_REALMS", "lastUpdated": 12 },
    ]});
    let got = wire::parse_presence(body.to_string().as_bytes(), now).unwrap();
    let pairs: Vec<(&str, Status, Option<i64>)> = got
        .iter()
        .map(|p| (&p.id[..2], p.status, p.since))
        .collect();
    assert_eq!(
        pairs,
        [
            ("01", Status::PlayingHostedServer, Some(1_794_729_600)),
            ("00", Status::Online, None),
            ("11", Status::Offline, None),
            ("22", Status::PlayingServer, None),
            ("33", Status::PlayingRealms, None),
        ]
    );
    assert_eq!(wire::parse_presence(b"[]", now), None);
    assert_eq!(wire::parse_presence(b"{}", now), Some(vec![]));
}

#[test]
fn prefs_take_only_the_two_known_words() {
    let prefs = |v: Value| wire::parse_prefs(v.to_string().as_bytes());
    assert_eq!(
        prefs(
            json!({ "friendsPreferences": { "friends": "ENABLED", "acceptInvites": "DISABLED" }, "privileges": {} })
        ),
        Some(Prefs {
            friends: true,
            accept_invites: false
        })
    );
    assert_eq!(
        prefs(json!({ "friendsPreferences": { "friends": "ENABLED" } })),
        None
    );
    assert_eq!(
        prefs(
            json!({ "friendsPreferences": { "friends": "enabled", "acceptInvites": "ENABLED" } })
        ),
        None
    );
    assert_eq!(
        prefs(json!({ "friendsPreferences": { "friends": true, "acceptInvites": true } })),
        None
    );
    assert_eq!(prefs(json!({})), None);
    assert_eq!(
        wire::prefs_body(Prefs {
            friends: false,
            accept_invites: true
        }),
        json!({ "friendsPreferences": { "friends": "DISABLED", "acceptInvites": "ENABLED" } })
    );
}

#[test]
fn the_launcher_always_says_it_is_offline() {
    assert_eq!(wire::presence_body(), json!({ "status": "OFFLINE" }));
}

#[test]
fn actions_carry_a_checked_name_or_a_plain_id() {
    assert_eq!(
        Action::Ask("Steve".into()).body(),
        Some(json!({ "name": "Steve", "updateType": "ADD" }))
    );
    assert_eq!(Action::Ask("Steve\"}".into()).body(), None);
    assert_eq!(
        Action::Add("01234567-89AB-cdef-0123-456789abcdef".into()).body(),
        Some(json!({ "profileId": A, "updateType": "ADD" }))
    );
    assert_eq!(
        Action::Remove(B.into()).body(),
        Some(json!({ "profileId": B, "updateType": "REMOVE" }))
    );
    assert_eq!(Action::Remove("junk".into()).body(), None);
}

#[test]
fn refusals_and_headers_are_read_strictly() {
    let refusal = |status: &str| {
        wire::parse_refusal(
            json!({ "details": { "status": status } })
                .to_string()
                .as_bytes(),
        )
    };
    assert_eq!(refusal("UNKNOWN_PROFILE"), Refusal::UnknownProfile);
    assert_eq!(refusal("CANNOT_ADD_SELF"), Refusal::CannotAddSelf);
    assert_eq!(refusal("<b>new</b>"), Refusal::Other);
    assert_eq!(wire::parse_refusal(b"<html>"), Refusal::Other);

    assert_eq!(wire::etag(Some("\"abc\"")).as_deref(), Some("\"abc\""));
    assert_eq!(wire::etag(Some("W/\"a\"")).as_deref(), Some("W/\"a\""));
    assert_eq!(wire::etag(Some("")), None);
    assert_eq!(wire::etag(Some("a b")), None);
    assert_eq!(wire::etag(Some("a\r\nX-Evil: 1")), None);
    assert_eq!(wire::etag(Some(&"a".repeat(201))), None);

    assert_eq!(wire::retry_after(Some("120")), Some(120));
    assert_eq!(wire::retry_after(Some("1")), Some(60));
    assert_eq!(wire::retry_after(Some("999999999")), Some(3600));
    assert_eq!(wire::retry_after(Some("-5")), None);
    assert_eq!(
        wire::retry_after(Some("Wed, 21 Oct 2026 07:28:00 GMT")),
        None
    );
    assert_eq!(wire::retry_after(None), None);
}

// ---- the pace -------------------------------------------------------------

#[test]
fn the_pace_is_the_games() {
    let mut pace = Pace::default();
    assert!(pace.due(1000, false));
    pace.done(1000, None);
    // Open: once a minute.
    assert!(!pace.due(1059, true));
    assert!(pace.due(1060, true));
    // Closed: every five minutes.
    assert!(!pace.due(1299, false));
    assert!(pace.due(1300, false));
    // The service's interval, never below a minute.
    pace.done(1000, Some(120));
    assert_eq!(pace.interval(), 120);
    assert!(!pace.due(1119, true));
    pace.done(1000, Some(5));
    assert_eq!(pace.interval(), 60);
    // After a change: one interval even while closed, never sooner.
    pace.soon();
    assert!(!pace.due(1059, false));
    assert!(pace.due(1060, false));
    pace.done(1060, None);
    assert!(!pace.due(1200, false));
}

#[test]
fn failures_wait_longer_each_time() {
    let mut pace = Pace::default();
    pace.failed(0, None);
    assert_eq!(pace.next(true), 60);
    pace.failed(60, None);
    assert_eq!(pace.next(true), 180);
    pace.failed(180, None);
    assert_eq!(pace.next(true), 420);
    for _ in 0..20 {
        pace.failed(1000, None);
    }
    assert_eq!(pace.next(true), 1000 + pace::MAX_WAIT as i64);
    // A 429's own wait.
    pace.failed(5000, Some(600));
    assert_eq!(pace.next(true), 5600);
    pace.done(6000, None);
    assert_eq!(pace.next(true), 6060);
}

// ---- the service against a local server -----------------------------------

#[derive(Debug, Clone)]
struct Seen {
    method: String,
    path: String,
    headers: HashMap<String, String>,
    body: String,
}

type Reply = (u16, Vec<(&'static str, String)>, String);
type Handler = Arc<dyn Fn(&Seen) -> Reply + Send + Sync>;

struct Server {
    base: String,
    seen: Arc<Mutex<Vec<Seen>>>,
    handler: Arc<Mutex<Handler>>,
}

impl Server {
    async fn start(handler: Handler) -> Self {
        let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
        let base = format!("http://{}", listener.local_addr().unwrap());
        let seen: Arc<Mutex<Vec<Seen>>> = Arc::default();
        let handler = Arc::new(Mutex::new(handler));
        let (s, h) = (Arc::clone(&seen), Arc::clone(&handler));
        tokio::spawn(async move {
            loop {
                let Ok((mut stream, _)) = listener.accept().await else {
                    return;
                };
                let (s, h) = (Arc::clone(&s), Arc::clone(&h));
                tokio::spawn(async move {
                    let mut buf = Vec::new();
                    let mut chunk = [0u8; 4096];
                    let (head, mut body) = loop {
                        let n = stream.read(&mut chunk).await.unwrap_or(0);
                        if n == 0 {
                            return;
                        }
                        buf.extend_from_slice(&chunk[..n]);
                        if let Some(i) = buf.windows(4).position(|w| w == b"\r\n\r\n") {
                            break (
                                String::from_utf8_lossy(&buf[..i]).to_string(),
                                buf[i + 4..].to_vec(),
                            );
                        }
                    };
                    let mut lines = head.lines();
                    let first: Vec<&str> = lines.next().unwrap_or("").split(' ').collect();
                    let headers: HashMap<String, String> = lines
                        .filter_map(|l| l.split_once(": "))
                        .map(|(k, v)| (k.to_ascii_lowercase(), v.to_owned()))
                        .collect();
                    let length: usize = headers
                        .get("content-length")
                        .and_then(|v| v.parse().ok())
                        .unwrap_or(0);
                    while body.len() < length {
                        let n = stream.read(&mut chunk).await.unwrap_or(0);
                        if n == 0 {
                            break;
                        }
                        body.extend_from_slice(&chunk[..n]);
                    }
                    let seen = Seen {
                        method: first.first().unwrap_or(&"").to_string(),
                        path: first.get(1).unwrap_or(&"").to_string(),
                        headers,
                        body: String::from_utf8_lossy(&body).to_string(),
                    };
                    s.lock().unwrap().push(seen.clone());
                    let handler = Arc::clone(&*h.lock().unwrap());
                    let (status, extra, body) = handler(&seen);
                    let mut response = format!(
                        "HTTP/1.1 {status} X\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n",
                        body.len()
                    );
                    for (k, v) in extra {
                        response.push_str(&format!("{k}: {v}\r\n"));
                    }
                    response.push_str("\r\n");
                    response.push_str(&body);
                    let _ = stream.write_all(response.as_bytes()).await;
                    let _ = stream.shutdown().await;
                });
            }
        });
        Self {
            base,
            seen,
            handler,
        }
    }

    fn set(&self, handler: Handler) {
        *self.handler.lock().unwrap() = handler;
    }

    fn take(&self) -> Vec<Seen> {
        std::mem::take(&mut *self.seen.lock().unwrap())
    }
}

struct FakeHost {
    now: AtomicI64,
    playing: AtomicBool,
    off: AtomicBool,
    accounts: Mutex<Vec<Person>>,
    tokens: AtomicUsize,
    fresh_tokens: AtomicUsize,
    token_problem: Mutex<Option<TokenProblem>>,
    switch_asks: AtomicUsize,
    views: Mutex<Vec<View>>,
    used: AtomicBool,
    remembered: AtomicUsize,
    notes: Mutex<Vec<Note>>,
}

impl FakeHost {
    fn new() -> Arc<Self> {
        Arc::new(Self {
            now: AtomicI64::new(1_800_000_000),
            playing: AtomicBool::new(false),
            off: AtomicBool::new(false),
            accounts: Mutex::new(vec![Person {
                id: A.into(),
                name: "Me".into(),
            }]),
            tokens: AtomicUsize::new(0),
            fresh_tokens: AtomicUsize::new(0),
            token_problem: Mutex::new(None),
            switch_asks: AtomicUsize::new(0),
            views: Mutex::default(),
            used: AtomicBool::new(false),
            remembered: AtomicUsize::new(0),
            notes: Mutex::default(),
        })
    }

    fn later(&self, seconds: i64) {
        self.now.fetch_add(seconds, Ordering::SeqCst);
    }
}

impl Host for FakeHost {
    fn token(
        &self,
        _profile_id: &str,
        fresh: bool,
    ) -> BoxFuture<'_, Result<SecretString, TokenProblem>> {
        Box::pin(async move {
            if let Some(problem) = *self.token_problem.lock().unwrap() {
                return Err(problem);
            }
            let n = if fresh {
                self.fresh_tokens.fetch_add(1, Ordering::SeqCst) + 100
            } else {
                self.tokens.fetch_add(1, Ordering::SeqCst)
            };
            Ok(SecretString::new(format!("token-{n}")))
        })
    }
    fn accounts(&self) -> Vec<Person> {
        self.accounts.lock().unwrap().clone()
    }
    fn selected(&self) -> Option<String> {
        None
    }
    fn playing(&self) -> bool {
        self.playing.load(Ordering::SeqCst)
    }
    fn switched_off(&self) -> bool {
        self.off.load(Ordering::SeqCst)
    }
    fn refresh_switches(&self) -> BoxFuture<'_, ()> {
        self.switch_asks.fetch_add(1, Ordering::SeqCst);
        Box::pin(async {})
    }
    fn now(&self) -> i64 {
        self.now.load(Ordering::SeqCst)
    }
    fn emit(&self, view: &View) {
        self.views.lock().unwrap().push(view.clone());
    }
    fn was_used(&self) -> bool {
        self.used.load(Ordering::SeqCst)
    }
    fn remember_used(&self) {
        self.remembered.fetch_add(1, Ordering::SeqCst);
    }
    fn notify(&self, note: &Note) {
        self.notes.lock().unwrap().push(note.clone());
    }
}

fn prefs_on() -> String {
    json!({ "friendsPreferences": { "friends": "ENABLED", "acceptInvites": "ENABLED" } })
        .to_string()
}

fn lists_body() -> String {
    json!({
        "friends": [person(B, "Bob"), person(C, "Carol")],
        "incomingRequests": [person("44444444444444444444444444444444", "Dave")],
        "outgoingRequests": [person("55555555555555555555555555555555", "Eve")],
    })
    .to_string()
}

fn presence_body() -> String {
    json!({ "presence": [
        { "profileId": B, "status": "PLAYING_HOSTED_SERVER", "lastUpdated": "2026-11-15T08:00:00Z" },
        { "profileId": C, "status": "ONLINE" },
    ]})
    .to_string()
}

/// A service that answers like Minecraft's, with tags.
fn normal() -> Handler {
    Arc::new(
        |seen: &Seen| match (seen.method.as_str(), seen.path.as_str()) {
            ("GET", "/player/attributes") => (200, vec![], prefs_on()),
            ("GET", "/friends")
                if seen.headers.get("if-none-match").map(String::as_str) == Some("\"l1\"") =>
            {
                (304, vec![("ETag", "\"l1\"".into())], String::new())
            }
            ("GET", "/friends") => (200, vec![("ETag", "\"l1\"".into())], lists_body()),
            ("POST", "/presence") => (200, vec![("ETag", "\"p1\"".into())], presence_body()),
            ("PUT", "/friends") => (200, vec![], lists_body()),
            ("POST", "/player/attributes") => (200, vec![], seen.body.clone()),
            _ => (404, vec![], String::new()),
        },
    )
}

async fn service(handler: Handler) -> (Server, Arc<FakeHost>, McFriends) {
    let server = Server::start(handler).await;
    let host = FakeHost::new();
    let friends = McFriends::new(
        api::Api::local(&server.base),
        Arc::clone(&host) as Arc<dyn Host>,
    );
    (server, host, friends)
}

fn calls(seen: &[Seen]) -> Vec<String> {
    seen.iter()
        .map(|s| format!("{} {}", s.method, s.path))
        .collect()
}

#[tokio::test]
async fn nothing_is_asked_before_the_tab_was_opened() {
    let (server, host, friends) = service(normal()).await;
    friends.tick().await;
    host.later(3600);
    friends.tick().await;
    assert!(server.take().is_empty());
    assert_eq!(host.switch_asks.load(Ordering::SeqCst), 0);
}

#[tokio::test]
async fn an_open_tab_gets_the_list_and_statuses_saying_offline() {
    let (server, host, friends) = service(normal()).await;
    friends.set_open(true);
    friends.tick().await;
    let seen = server.take();
    assert_eq!(
        calls(&seen),
        ["GET /player/attributes", "GET /friends", "POST /presence"]
    );
    for s in &seen {
        assert!(
            s.headers
                .get("authorization")
                .unwrap()
                .starts_with("Bearer token-")
        );
    }
    let presence: Value = serde_json::from_str(&seen[2].body).unwrap();
    assert_eq!(presence, json!({ "status": "OFFLINE" }));
    // The cached token served every request.
    assert_eq!(host.fresh_tokens.load(Ordering::SeqCst), 0);

    let view = friends.view();
    assert_eq!(view.shown, Shown::Ready);
    assert_eq!(view.problem, None);
    assert_eq!(view.account.as_ref().unwrap().name, "Me");
    let statuses: Vec<(&str, Status)> = view
        .friends
        .iter()
        .map(|f| (f.name.as_str(), f.status))
        .collect();
    assert_eq!(
        statuses,
        [
            ("Bob", Status::PlayingHostedServer),
            ("Carol", Status::Online)
        ]
    );
    assert_eq!(view.incoming[0].name, "Dave");
    assert_eq!(view.outgoing[0].name, "Eve");
    assert_eq!(view.updated, Some(1_800_000_000));
    // The view went out as an event.
    assert_eq!(host.views.lock().unwrap().last().unwrap(), &view);
}

#[tokio::test]
async fn it_asks_no_more_often_than_the_game_and_sends_tags_back() {
    let (server, host, friends) = service(normal()).await;
    friends.set_open(true);
    let next = friends.tick().await;
    server.take();
    assert_eq!(next, host.now() + 60);
    // Within the minute: nothing.
    host.later(59);
    friends.tick().await;
    assert!(server.take().is_empty());
    host.later(1);
    friends.tick().await;
    let seen = server.take();
    assert_eq!(calls(&seen), ["GET /friends", "POST /presence"]);
    assert_eq!(seen[0].headers.get("if-none-match").unwrap(), "\"l1\"");
    assert_eq!(seen[1].headers.get("if-none-match").unwrap(), "\"p1\"");
    // A 304 keeps the list.
    assert_eq!(friends.view().friends.len(), 2);

    // Closed: every five minutes.
    friends.set_open(false);
    host.later(299);
    friends.tick().await;
    assert!(server.take().is_empty());
    host.later(1);
    friends.tick().await;
    assert_eq!(calls(&server.take()), ["GET /friends", "POST /presence"]);
}

#[tokio::test]
async fn a_running_game_stops_every_request() {
    let (server, host, friends) = service(normal()).await;
    friends.set_open(true);
    friends.tick().await;
    server.take();
    host.playing.store(true, Ordering::SeqCst);
    for _ in 0..10 {
        host.later(600);
        let next = friends.tick().await;
        assert_eq!(next, host.now() + 30);
    }
    assert!(server.take().is_empty());
    let view = friends.view();
    assert_eq!(view.shown, Shown::Playing);
    // The list stays; the launcher does not claim to know the statuses.
    assert_eq!(view.friends.len(), 2);
    assert!(view.friends.iter().all(|f| f.status == Status::Offline));
    assert_eq!(
        friends.act(Ask::Remove(B.into())).await,
        Err(ActProblem::Playing)
    );
    assert!(server.take().is_empty());
}

#[tokio::test]
async fn the_switch_turns_everything_off() {
    let (server, host, friends) = service(normal()).await;
    friends.set_open(true);
    friends.tick().await;
    server.take();
    assert!(host.switch_asks.load(Ordering::SeqCst) >= 1);
    host.off.store(true, Ordering::SeqCst);
    host.later(3600);
    friends.tick().await;
    assert!(server.take().is_empty());
    let view = friends.view();
    assert_eq!(view.shown, Shown::Off);
    assert!(view.friends.is_empty() && view.incoming.is_empty() && view.prefs.is_none());
    assert_eq!(
        friends.act(Ask::Request("Steve".into())).await,
        Err(ActProblem::Off)
    );
    assert!(server.take().is_empty());
}

#[tokio::test]
async fn a_refused_token_is_refreshed_once_then_the_tab_waits() {
    let (server, host, friends) = service(Arc::new(|_: &Seen| (401, vec![], String::new()))).await;
    friends.set_open(true);
    friends.tick().await;
    // Asked with the cached token, then once with a fresh one; then stopped.
    let seen = server.take();
    assert_eq!(
        calls(&seen),
        ["GET /player/attributes", "GET /player/attributes"]
    );
    assert_eq!(
        seen[1].headers.get("authorization").unwrap(),
        "Bearer token-100"
    );
    assert_eq!(friends.view().problem, Some(Problem::SignIn));
    host.later(7200);
    friends.tick().await;
    assert!(server.take().is_empty());
    // Opening the tab again tries again.
    server.set(normal());
    friends.set_open(true);
    host.later(3600);
    friends.tick().await;
    assert_eq!(server.take().len(), 3);
    assert_eq!(friends.view().problem, None);
}

#[tokio::test]
async fn no_token_means_no_request() {
    let (server, host, friends) = service(normal()).await;
    *host.token_problem.lock().unwrap() = Some(TokenProblem::SignIn);
    friends.set_open(true);
    friends.tick().await;
    assert!(server.take().is_empty());
    assert_eq!(friends.view().problem, Some(Problem::SignIn));
}

#[tokio::test]
async fn a_rate_limit_waits_what_the_service_asks() {
    let (server, host, friends) = service(normal()).await;
    friends.set_open(true);
    friends.tick().await;
    server.take();
    server.set(Arc::new(|_: &Seen| {
        (429, vec![("Retry-After", "600".into())], String::new())
    }));
    host.later(60);
    friends.tick().await;
    assert_eq!(calls(&server.take()), ["GET /friends", "POST /presence"]);
    // The list stays, with the problem shown.
    let view = friends.view();
    assert_eq!(view.problem, Some(Problem::Unreachable));
    assert_eq!(view.friends.len(), 2);
    host.later(599);
    friends.tick().await;
    assert!(server.take().is_empty());
    host.later(1);
    server.set(normal());
    friends.tick().await;
    assert_eq!(server.take().len(), 2);
    assert_eq!(friends.view().problem, None);
}

#[tokio::test]
async fn a_list_turned_off_in_the_game_is_not_asked() {
    let (server, host, friends) = service(Arc::new(|seen: &Seen| match seen.path.as_str() {
        "/player/attributes" => (
            200,
            vec![],
            json!({ "friendsPreferences": { "friends": "DISABLED", "acceptInvites": "DISABLED" } })
                .to_string(),
        ),
        _ => (200, vec![], lists_body()),
    }))
    .await;
    friends.set_open(true);
    friends.tick().await;
    assert_eq!(calls(&server.take()), ["GET /player/attributes"]);
    assert_eq!(friends.view().shown, Shown::ListOff);
    host.later(120);
    friends.tick().await;
    assert!(server.take().is_empty());

    // Turned on from the tab: the switches go to the service, then the list is asked.
    server.set(normal());
    let view = friends
        .set_prefs(Prefs {
            friends: true,
            accept_invites: true,
        })
        .await
        .unwrap();
    assert!(view.prefs.unwrap().friends);
    let seen = server.take();
    assert_eq!(calls(&seen), ["POST /player/attributes"]);
    let body: Value = serde_json::from_str(&seen[0].body).unwrap();
    assert_eq!(
        body,
        json!({ "friendsPreferences": { "friends": "ENABLED", "acceptInvites": "ENABLED" } })
    );
    friends.tick().await;
    assert_eq!(calls(&server.take()), ["GET /friends", "POST /presence"]);
}

#[tokio::test]
async fn actions_check_their_target_before_any_request() {
    let (server, _host, friends) = service(normal()).await;
    friends.set_open(true);
    friends.tick().await;
    server.take();
    for ask in [
        Ask::Request(String::new()),
        Ask::Request("Steve; rm -rf /".into()),
        Ask::Request("ABCDEFGHIJKLMNOPQ".into()),
        Ask::Request("<img src=x>".into()),
        // Not an incoming request: Bob is a friend.
        Ask::Accept(B.into()),
        Ask::Decline("junk".into()),
        Ask::Cancel(B.into()),
        Ask::Remove("44444444444444444444444444444444".into()),
        Ask::Remove("../friends".into()),
    ] {
        assert_eq!(
            friends.act(ask.clone()).await,
            Err(ActProblem::BadTarget),
            "{ask:?}"
        );
    }
    assert!(server.take().is_empty());

    let view = friends
        .act(Ask::Accept("44444444-4444-4444-4444-444444444444".into()))
        .await
        .unwrap();
    let seen = server.take();
    assert_eq!(calls(&seen), ["PUT /friends"]);
    let body: Value = serde_json::from_str(&seen[0].body).unwrap();
    assert_eq!(
        body,
        json!({ "profileId": "44444444444444444444444444444444", "updateType": "ADD" })
    );
    assert_eq!(view.friends.len(), 2);

    friends.act(Ask::Request("Steve".into())).await.unwrap();
    let body: Value = serde_json::from_str(&server.take()[0].body).unwrap();
    assert_eq!(body, json!({ "name": "Steve", "updateType": "ADD" }));
    friends
        .act(Ask::Cancel("55555555555555555555555555555555".into()))
        .await
        .unwrap();
    friends.act(Ask::Remove(C.into())).await.unwrap();
    let removes: Vec<Value> = server
        .take()
        .iter()
        .map(|s| serde_json::from_str(&s.body).unwrap())
        .collect();
    assert!(removes.iter().all(|b| b["updateType"] == "REMOVE"));
}

#[tokio::test]
async fn refusals_of_an_action_say_why() {
    let (server, _host, friends) = service(normal()).await;
    friends.set_open(true);
    friends.tick().await;
    server.take();
    for (status, word, expected) in [
        (400, "UNKNOWN_PROFILE", ActProblem::UnknownPlayer),
        (400, "CANNOT_ADD_SELF", ActProblem::CannotAddSelf),
        (400, "<b>x</b>", ActProblem::Refused),
        (403, "", ActProblem::NotAllowed),
        (500, "", ActProblem::Unreachable),
        (302, "", ActProblem::Unreachable),
    ] {
        let body = json!({ "details": { "status": word } }).to_string();
        server.set(Arc::new(move |_: &Seen| {
            (
                status,
                vec![("Location", "http://evil.invalid/".into())],
                body.clone(),
            )
        }));
        assert_eq!(
            friends.act(Ask::Request("Nobody".into())).await,
            Err(expected),
            "{status} {word}"
        );
        // A redirect is never followed: one request, to this server.
        assert_eq!(server.take().len(), 1);
    }
}

#[tokio::test]
async fn junk_answers_never_break_the_tab() {
    let junk: Vec<Reply> = vec![
        (200, vec![], "<html>Bad gateway</html>".into()),
        (200, vec![], "{\"friends\":[".into()),
        (200, vec![], "null".into()),
        (
            200,
            vec![],
            format!("{{\"pad\":\"{}\"}}", "x".repeat(wire::MAX_BYTES + 10)),
        ),
        (
            200,
            vec![("ETag", "a\u{7f}b".into()), ("Retry-After", "nope".into())],
            "[]".into(),
        ),
        (502, vec![], String::new()),
    ];
    for reply in junk {
        let (server, host, friends) = service(normal()).await;
        friends.set_open(true);
        friends.tick().await;
        server.take();
        let r = reply.clone();
        server.set(Arc::new(move |_: &Seen| r.clone()));
        host.later(60);
        friends.tick().await;
        let view = friends.view();
        // The list from before stays, marked as not up to date.
        assert_eq!(view.friends.len(), 2, "{:?}", reply.0);
        assert_eq!(view.problem, Some(Problem::Unreachable));
    }
}

#[tokio::test]
async fn choosing_takes_only_a_saved_account() {
    let (_server, host, friends) = service(normal()).await;
    host.accounts.lock().unwrap().push(Person {
        id: B.into(),
        name: "Second".into(),
    });
    assert!(!friends.choose(C));
    assert_eq!(friends.view().account.unwrap().id, A);
    assert!(friends.choose(B));
    assert_eq!(friends.view().account.unwrap().name, "Second");
    host.accounts.lock().unwrap().clear();
    let view = friends.view();
    assert_eq!(view.shown, Shown::NoAccount);
    assert_eq!(
        friends.act(Ask::Request("Steve".into())).await,
        Err(ActProblem::NoAccount)
    );
}

#[tokio::test]
async fn a_tab_opened_once_is_kept_up_to_date_in_later_runs() {
    let (server, host, friends) = service(normal()).await;
    friends.set_open(true);
    friends.set_open(false);
    friends.set_open(true);
    assert_eq!(host.remembered.load(Ordering::SeqCst), 1);
    drop(friends);

    // The next run: the tab was opened before, so the list is asked while it is closed.
    host.used.store(true, Ordering::SeqCst);
    let friends = McFriends::new(
        api::Api::local(&server.base),
        Arc::clone(&host) as Arc<dyn Host>,
    );
    server.take();
    friends.tick().await;
    assert_eq!(
        calls(&server.take()),
        ["GET /player/attributes", "GET /friends", "POST /presence"]
    );
    friends.set_open(true);
    assert_eq!(host.remembered.load(Ordering::SeqCst), 1);
}

#[tokio::test]
async fn new_requests_and_worlds_opened_are_told_once_but_not_the_first_list() {
    let (server, host, friends) = service(normal()).await;
    friends.set_open(true);
    friends.tick().await;
    // Dave's request and Bob's world were there before: nothing to tell.
    assert!(host.notes.lock().unwrap().is_empty());

    let later: Handler = Arc::new(
        |seen: &Seen| match (seen.method.as_str(), seen.path.as_str()) {
            ("GET", "/friends") => (
                200,
                vec![],
                json!({
                    "friends": [person(B, "Bob"), person(C, "Carol")],
                    "incomingRequests": [
                        person("44444444444444444444444444444444", "Dave"),
                        person("66666666666666666666666666666666", "Fay"),
                    ],
                    "outgoingRequests": [],
                })
                .to_string(),
            ),
            ("POST", "/presence") => (
                200,
                vec![],
                json!({ "presence": [
                    { "profileId": B, "status": "PLAYING_HOSTED_SERVER" },
                    { "profileId": C, "status": "PLAYING_HOSTED_SERVER" },
                ]})
                .to_string(),
            ),
            _ => (404, vec![], String::new()),
        },
    );
    server.set(later);
    host.later(60);
    friends.tick().await;
    assert_eq!(
        *host.notes.lock().unwrap(),
        [
            Note::Request("Fay".into()),
            Note::OpenedWorld("Carol".into())
        ]
    );
    // The same answer again tells nothing more.
    host.later(60);
    friends.tick().await;
    assert_eq!(host.notes.lock().unwrap().len(), 2);
}
