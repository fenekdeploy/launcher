use std::sync::{Arc, Mutex};

use serde_json::{Value, json};
use sha2::{Digest, Sha256};

use super::*;
use crate::validation::MemoryPolicy;

/// Method, path, JSON body and token of one request.
type Call = (String, String, Value, String);

/// A service with set answers per method and path that records each request.
#[derive(Clone, Default)]
struct Fake {
    calls: Arc<Mutex<Vec<Call>>>,
    answers: Arc<Mutex<Vec<(String, u16, Value)>>>,
}

impl Fake {
    fn answer(&self, key: &str, status: u16, body: Value) {
        let mut answers = self.answers.lock().unwrap();
        answers.retain(|(k, _, _)| k != key);
        answers.push((key.to_owned(), status, body));
    }

    fn calls(&self) -> Vec<Call> {
        self.calls.lock().unwrap().clone()
    }
}

impl Transport for Fake {
    fn call<'a>(
        &'a self,
        method: &'static str,
        path: String,
        body: Option<Vec<u8>>,
        token: String,
    ) -> Boxed<'a, Result<(u16, Vec<u8>), String>> {
        Box::pin(async move {
            let body: Value = body
                .map(|b| serde_json::from_slice(&b).unwrap())
                .unwrap_or(Value::Null);
            let key = format!("{method} {path}");
            self.calls
                .lock()
                .unwrap()
                .push((method.to_owned(), path, body, token));
            let answers = self.answers.lock().unwrap();
            let Some((_, status, body)) = answers.iter().find(|(k, _, _)| *k == key) else {
                return Err("offline".to_owned());
            };
            Ok((*status, serde_json::to_vec(body).unwrap()))
        })
    }
}

const ME: &str = "0f8fad5b-d9cb-469f-a165-70867728950e";
const OTHER: &str = "7c9e6679-7425-40de-944b-e07fc1f90ae7";

struct Account(Option<&'static str>);

impl Accounts for Account {
    fn token<'a>(&'a self, _: &'a AppState) -> Boxed<'a, Token> {
        let id = self.0;
        Box::pin(async move {
            match id {
                Some(id) => Token::Token(format!("token-{id}")),
                None => Token::SignedOut,
            }
        })
    }

    fn signed_in(&self, _: &AppState) -> Option<String> {
        self.0.map(str::to_owned)
    }
}

fn setup() -> (tempfile::TempDir, AppState, Writes, Fake) {
    let dir = tempfile::tempdir().unwrap();
    let root = crate::storage::paths::DataRoot::new(dir.path().join("data")).unwrap();
    let state = AppState::initialize(
        Ok(root),
        "0.1.0",
        MemoryPolicy::from_physical_bytes(16 * 1024 * 1024 * 1024),
        Box::new(crate::state::NoopSink),
    );
    let fake = Fake::default();
    fake.answer(
        "GET /v1/challenge",
        200,
        json!({ "challenge": "abc.123", "bits": 6 }),
    );
    let writes = Writes::with(Box::new(fake.clone()));
    (dir, state, writes, fake)
}

fn form() -> ServerForm {
    ServerForm {
        name: Some("  Block Town ".into()),
        text: Some("Survival.\r\nEvents on weekends.".into()),
        from: Some("1.20.1".into()),
        to: Some("1.21.11".into()),
        langs: Some(vec!["ru".into(), "en".into()]),
        tags: Some(vec!["survival".into()]),
        modded: Some(false),
        listed: None,
    }
}

fn claimed(verified: bool) -> Value {
    json!({ "id": "4", "address": "play.example.net", "code": "fenek-verify=AB2C-DE3F",
            "expires": 1_800_000_000, "verified": verified })
}

#[tokio::test]
async fn nothing_goes_without_an_account() {
    let (_dir, state, writes, fake) = setup();
    let out = writes
        .check(&state, &Account(None), "play.example.net")
        .await;
    assert_eq!(out, Err(WriteProblem::SignedOut));
    assert!(fake.calls().is_empty());
}

#[tokio::test]
async fn junk_is_refused_before_it_goes() {
    let (_dir, state, writes, fake) = setup();
    let me = Account(Some(ME));
    for address in [
        "",
        "--server evil",
        "evil.example; rm -rf /",
        "play.example.net:80",
        "play.example.net:0",
        "a b",
    ] {
        assert_eq!(
            writes.check(&state, &me, address).await,
            Err(WriteProblem::Address),
            "{address}"
        );
    }
    for (bad, problem) in [
        (
            ServerForm {
                name: Some("a\u{202E}b".into()),
                ..form()
            },
            WriteProblem::Name,
        ),
        (
            ServerForm {
                name: Some("x".repeat(41)),
                ..form()
            },
            WriteProblem::Name,
        ),
        (
            ServerForm {
                text: Some("see https://evil.example".into()),
                ..form()
            },
            WriteProblem::Text,
        ),
        (
            ServerForm {
                from: Some("../x".into()),
                ..form()
            },
            WriteProblem::From,
        ),
        (
            ServerForm {
                langs: Some(vec![]),
                ..form()
            },
            WriteProblem::Langs,
        ),
        (
            ServerForm {
                langs: Some(vec!["xx".into()]),
                ..form()
            },
            WriteProblem::Langs,
        ),
        (
            ServerForm {
                langs: Some(
                    ["en", "ru", "ar", "de", "es", "fr", "pl", "uk", "ja"]
                        .into_iter()
                        .map(str::to_owned)
                        .collect(),
                ),
                ..form()
            },
            WriteProblem::Langs,
        ),
        (
            ServerForm {
                tags: Some(vec!["space".into()]),
                ..form()
            },
            WriteProblem::Tags,
        ),
        (
            ServerForm {
                tags: Some(vec![
                    "pvp".into(),
                    "rpg".into(),
                    "smp".into(),
                    "prison".into(),
                ]),
                ..form()
            },
            WriteProblem::Tags,
        ),
    ] {
        assert_eq!(
            writes.edit(&state, &me, "4", &bad).await,
            Err(problem),
            "{bad:?}"
        );
    }
    assert_eq!(
        writes.edit(&state, &me, "../4", &form()).await,
        Err(WriteProblem::NotFound)
    );
    assert_eq!(
        writes.verify(&state, &me, "4", "http").await,
        Err(WriteProblem::Method)
    );
    assert_eq!(
        writes.vote(&state, &me, "4?x=1").await,
        Err(WriteProblem::NotFound)
    );
    assert_eq!(
        writes
            .banner(&state, &me, "4", Some(b"GIF89a....".as_slice()))
            .await,
        Err(WriteProblem::Banner)
    );
    assert!(fake.calls().is_empty());
    // The interface sends nothing else.
    assert!(serde_json::from_value::<ServerForm>(json!({ "name": "x", "address": "y" })).is_err());
}

#[tokio::test]
async fn an_address_is_checked_and_proved() {
    let (_dir, state, writes, fake) = setup();
    let me = Account(Some(ME));
    fake.answer(
        "POST /v1/check",
        200,
        json!({ "address": "play.example.net", "up": true, "online": 3, "max": 20,
                "version": "Paper 1.21.4 <script>", "protocol": 769, "licensed": false,
                "icon": true, "listed": null }),
    );
    let checked = writes
        .check(&state, &me, " play.example.net ")
        .await
        .unwrap();
    assert_eq!(
        (checked.up, checked.online, checked.protocol),
        (true, Some(3), Some(769))
    );
    let (method, path, body, token) = fake.calls()[0].clone();
    assert_eq!((method.as_str(), path.as_str()), ("POST", "/v1/check"));
    assert_eq!(body, json!({ "address": "play.example.net" }));
    assert_eq!(token, format!("token-{ME}"));
    // An answer about another address is not this one.
    fake.answer(
        "POST /v1/check",
        200,
        json!({ "address": "other.example.net", "up": false, "listed": null }),
    );
    assert_eq!(
        writes.check(&state, &me, "play.example.net").await,
        Err(WriteProblem::Server)
    );

    fake.answer("POST /v1/claims", 200, claimed(false));
    let claim = writes.claim(&state, &me, "play.example.net").await.unwrap();
    assert_eq!(claim.code, "fenek-verify=AB2C-DE3F");
    fake.answer(
        "POST /v1/claims/4/verify",
        409,
        json!({ "error": "not_found_there" }),
    );
    assert_eq!(
        writes.verify(&state, &me, "4", "motd").await,
        Err(WriteProblem::NotThere)
    );
    fake.answer("POST /v1/claims/4/verify", 200, claimed(true));
    assert!(
        writes
            .verify(&state, &me, "4", "dns")
            .await
            .unwrap()
            .verified
    );
    for junk in [
        "fenek-verify=AB2C-DE3",
        "fenek-verify=AB1C-DE3F",
        "<b>x</b>",
    ] {
        let mut answer = claimed(false);
        answer["code"] = json!(junk);
        fake.answer("POST /v1/claims", 200, answer);
        assert_eq!(
            writes.claim(&state, &me, "play.example.net").await,
            Err(WriteProblem::Server),
            "{junk}"
        );
    }
}

#[tokio::test]
async fn a_server_goes_with_a_solved_challenge() {
    let (_dir, state, writes, fake) = setup();
    let me = Account(Some(ME));
    fake.answer(
        "POST /v1/listings",
        201,
        json!({ "id": "9", "claimed": false }),
    );
    let sent = writes.submit(&state, &me, "4", &form()).await.unwrap();
    assert_eq!(
        sent,
        Submitted {
            id: "9".into(),
            claimed: false
        }
    );
    let calls = fake.calls();
    assert_eq!(calls[0].1, "/v1/challenge");
    let body = &calls[1].2;
    assert_eq!(body["claim"], "4");
    assert_eq!(body["name"], "Block Town");
    assert_eq!(body["text"], "Survival.\nEvents on weekends.");
    assert_eq!(body["langs"], json!(["ru", "en"]));
    let nonce = body["nonce"].as_str().unwrap();
    let hash = Sha256::digest(format!("abc.123:{nonce}").as_bytes());
    assert_eq!(hash[0] & 0b1111_1100, 0, "six zero bits");
    // A form without its words is not sent.
    let calls_before = fake.calls().len();
    assert_eq!(
        writes
            .submit(
                &state,
                &me,
                "4",
                &ServerForm {
                    name: None,
                    ..form()
                }
            )
            .await,
        Err(WriteProblem::Server)
    );
    assert_eq!(fake.calls().len(), calls_before);
    // A challenge too hard to solve is not taken.
    fake.answer(
        "GET /v1/challenge",
        200,
        json!({ "challenge": "x", "bits": 64 }),
    );
    assert_eq!(
        writes.submit(&state, &me, "4", &form()).await,
        Err(WriteProblem::Server)
    );
}

#[tokio::test]
async fn refusals_come_back_as_fixed_words() {
    let (_dir, state, writes, fake) = setup();
    let me = Account(Some(ME));
    for (status, body, problem) in [
        (401, json!({ "error": "token" }), WriteProblem::SignedOut),
        (409, json!({ "error": "voted" }), WriteProblem::Voted),
        (403, json!({ "error": "yours" }), WriteProblem::Yours),
        (
            403,
            json!({ "error": "email_not_confirmed" }),
            WriteProblem::EmailNotConfirmed,
        ),
        (429, json!({ "error": "limit" }), WriteProblem::Limit),
        (
            503,
            json!({ "error": "unavailable" }),
            WriteProblem::Offline,
        ),
        (
            502,
            json!("<html>bad gateway</html>"),
            WriteProblem::Offline,
        ),
        (
            400,
            json!({ "error": "<script>alert(1)</script>" }),
            WriteProblem::Server,
        ),
        (200, json!({ "votes": -1 }), WriteProblem::Server),
    ] {
        fake.answer("POST /v1/listings/4/vote", status, body.clone());
        assert_eq!(
            writes.vote(&state, &me, "4").await,
            Err(problem),
            "{status} {body}"
        );
    }
    fake.answer(
        "POST /v1/listings/4/vote",
        200,
        json!({ "voted": true, "votes": 13 }),
    );
    assert_eq!(writes.vote(&state, &me, "4").await, Ok(Voted { votes: 13 }));
}

#[tokio::test]
async fn edits_and_banners_say_what_waits() {
    let (_dir, state, writes, fake) = setup();
    let me = Account(Some(ME));
    fake.answer(
        "PATCH /v1/listings/4",
        200,
        json!({ "id": "4", "waiting": ["name"] }),
    );
    let edit = ServerForm {
        name: Some("New Town".into()),
        modded: Some(true),
        ..ServerForm::default()
    };
    let out = writes.edit(&state, &me, "4", &edit).await.unwrap();
    assert_eq!(out.waiting, ["name"]);
    // Only what changes goes.
    assert_eq!(
        fake.calls()[0].2,
        json!({ "name": "New Town", "modded": true })
    );

    fake.answer("PUT /v1/listings/4/banner", 200, json!({ "waiting": true }));
    let png = b"\x89PNG\r\n\x1a\nrest";
    let out = writes.banner(&state, &me, "4", Some(png)).await.unwrap();
    assert_eq!(out.waiting, ["banner"]);
    let sent = fake.calls()[1].2["data"].as_str().unwrap().to_owned();
    assert_eq!(
        base64::engine::general_purpose::STANDARD
            .decode(sent)
            .unwrap(),
        png
    );
    let big = [&[0xFF, 0xD8, 0xFF][..], &vec![0; MAX_BANNER]].concat();
    assert_eq!(
        writes.banner(&state, &me, "4", Some(&big)).await,
        Err(WriteProblem::Banner)
    );
    fake.answer(
        "PUT /v1/listings/4/banner",
        200,
        json!({ "waiting": false }),
    );
    assert!(
        writes
            .banner(&state, &me, "4", None)
            .await
            .unwrap()
            .waiting
            .is_empty()
    );
    assert_eq!(fake.calls().last().unwrap().2, json!({ "data": null }));
    fake.answer("DELETE /v1/listings/4", 200, json!({ "removed": true }));
    assert_eq!(writes.remove(&state, &me, "4").await, Ok(()));
}

fn my_server() -> Value {
    json!({
        "id": "4", "address": "play.example.net", "name": "Block Town",
        "text": "Survival.", "oldest": "1.20.1", "newest": "1.21.11",
        "langs": ["ru"], "tags": ["survival", "space"], "modded": false,
        "icon": null, "banner": null, "state": "live", "test": false, "verified": true,
        "created": 1_800_000_000, "published": 1_800_003_600, "role": "owner",
        "ping": { "at": 1_800_007_200, "up": true, "online": 12, "max": 50,
                  "protocol": 769, "server_version": "Paper", "icon": null,
                  "licensed": false, "checked_at": null, "down_since": null },
        "changes": [{ "field": "name", "value": "Block City", "created": 1_800_010_000 },
                    { "field": "banner", "value": "a".repeat(64), "created": 1_800_010_000 }],
        "history": [{ "at": 1_800_000_000, "event": "added", "reason": null, "note": null },
                    { "at": 1_800_001_000, "event": "change_rejected", "reason": "link",
                      "note": "No links, please." }],
        "people": [{ "account": ME, "role": "owner", "since": 1_800_000_000 },
                   { "account": OTHER, "role": "helper", "since": 1_800_000_500 }],
        "hours": [{ "at": 1_800_000_000, "up": true, "online": 3 }],
        "inCatalog": true, "votes": 7, "uptime": 98, "rank": ["survival", 2],
    })
}

#[test]
fn my_servers_are_read_through_the_rules() {
    let answer =
        json!({ "now": 1_800_020_000, "servers": [my_server()], "claims": [claimed(true)] });
    let (found, pictures) = mine(&answer, ME).unwrap();
    let s = &found.servers[0];
    assert_eq!(s.tags, ["survival"]);
    assert_eq!((s.up, s.online, s.place), (Some(true), Some(12), 2));
    assert_eq!(s.category.as_deref(), Some("survival"));
    assert_eq!(s.changes[0].value.as_deref(), Some("Block City"));
    assert_eq!(s.changes[1].value, None, "the banner comes as a picture");
    assert_eq!(
        pictures.servers[0].2.as_deref(),
        Some("a".repeat(64).as_str())
    );
    assert_eq!(s.history[1].note.as_deref(), Some("No links, please."));
    assert!(s.people[0].me && !s.people[1].me);
    assert_eq!(found.claims.len(), 1);
    // A service from before in the lists, by number.
    assert!(s.listed);
    assert_eq!(s.short, None);
    let mut hidden = my_server();
    hidden["listed"] = json!(false);
    hidden["short"] = json!("lesnoe");
    let (found2, _) = mine(&json!({ "servers": [hidden], "claims": [] }), ME).unwrap();
    assert!(!found2.servers[0].listed);
    assert_eq!(found2.servers[0].short.as_deref(), Some("lesnoe"));
    for junk in ["Lesnoe", "les.noe", "../x", "1234", "a", "-a-"] {
        let mut odd = my_server();
        odd["short"] = json!(junk);
        let (found3, _) = mine(&json!({ "servers": [odd], "claims": [] }), ME).unwrap();
        assert_eq!(found3.servers[0].short, None, "{junk}");
    }

    // Fenek Link: read within bounds; junk reads as nothing.
    assert_eq!(s.link, super::ServerLink::default());
    let mut linked = my_server();
    linked["link"] = json!({
        "key": 1_800_000_000, "at": 1_800_000_100,
        "list": { "game": "1.21.1", "loader": "fabric", "loaderVersion": "0.16.0",
                  "mods": [{ "id": "a" }, { "id": "b" }] },
        "pack": { "code": "K7QM3XRP", "kept": 1,
                  "missing": [{ "id": "lesnoe_core", "version": "2.3" }, { "id": "bad\u{0007}", "version": "1" }],
                  "serverOnly": [], "problem": "limit", "at": 1_800_000_100 },
    });
    let (found4, _) = mine(&json!({ "servers": [linked], "claims": [] }), ME).unwrap();
    let link = &found4.servers[0].link;
    assert_eq!(link.key_at, Some(1_800_000_000));
    assert_eq!(link.loader.as_deref(), Some("fabric"));
    assert_eq!(link.mods, 2);
    let pack = link.pack.as_ref().unwrap();
    assert_eq!(pack.code.as_deref(), Some("K7QM3XRP"));
    assert_eq!(
        pack.missing.len(),
        1,
        "a name with a control character is left out"
    );
    assert_eq!(pack.problem.as_deref(), Some("limit"));
    let mut odd = my_server();
    odd["link"] = json!({ "key": -1, "list": { "loader": "forge" },
                          "pack": { "code": "../evil", "problem": "boom", "kept": 99999 } });
    let (found5, _) = mine(&json!({ "servers": [odd], "claims": [] }), ME).unwrap();
    let link = &found5.servers[0].link;
    assert_eq!((link.key_at, link.loader.as_deref()), (None, None));
    let pack = link.pack.as_ref().unwrap();
    assert_eq!(
        (pack.code.as_deref(), pack.problem.as_deref(), pack.kept),
        (None, None, 512)
    );
    assert!(super::link_key_ok(&format!("fl_{}", "A".repeat(43))));
    assert!(!super::link_key_ok(&format!("fl_{}", "A".repeat(42))));
    assert!(!super::link_key_ok(&format!("fl_{}=", "A".repeat(42))));

    for (key, junk) in [
        ("address", json!("--server evil")),
        ("name", json!("a\u{202E}b")),
        ("text", json!("see https://evil.example")),
        ("state", json!("removed")),
        ("role", json!("admin")),
        (
            "changes",
            json!([{ "field": "address", "value": "x", "created": 1_800_000_000 }]),
        ),
        (
            "changes",
            json!([{ "field": "banner", "value": "../x", "created": 1_800_000_000 }]),
        ),
        (
            "history",
            json!([{ "at": 1_800_000_000, "event": "rejected", "reason": "link",
                             "note": "a\u{0}b" }]),
        ),
        (
            "people",
            json!([{ "account": "../x", "role": "owner", "since": 1_800_000_000 }]),
        ),
        ("rank", json!(["space", 1])),
        ("hours", json!([{ "at": 1, "up": true, "online": 3 }])),
        ("icon", json!("../icon")),
    ] {
        let mut bad = my_server();
        bad[key] = junk.clone();
        let answer = json!({ "servers": [bad], "claims": [] });
        assert!(mine(&answer, ME).is_none(), "{key}: {junk}");
    }
    let twice = json!({ "servers": [my_server(), my_server()], "claims": [] });
    assert!(mine(&twice, ME).is_none());

    // An event or a reason a newer service writes is left out, and the
    // server still shows.
    let mut newer = my_server();
    newer["history"] = json!([
        { "at": 1_800_000_000, "event": "something_new" },
        { "at": 1_800_000_000, "event": "rejected", "reason": "new_reason" },
    ]);
    let (found, _) = mine(&json!({ "servers": [newer], "claims": [] }), ME).unwrap();
    assert_eq!(found.servers[0].history.len(), 1);
    assert_eq!(found.servers[0].history[0].reason, None);

    // What launchers counted: taken when every part is a number and a day,
    // else left out and the server still shows.
    let mut counted = my_server();
    counted["launcher"] = json!({
        "total": [40, 6, 3, 2, 1],
        "days": [["2026-11-01", 30, 4, 2, 1, 1], ["2026-11-02", 10, 2, 1, 1, 0]],
    });
    let (found, _) = mine(&json!({ "servers": [counted], "claims": [] }), ME).unwrap();
    let numbers = found.servers[0].launcher.as_ref().unwrap();
    assert_eq!(numbers.total, [40, 6, 3, 2, 1]);
    assert_eq!(numbers.days[1].day, "2026-11-02");
    assert_eq!(numbers.days[1].counts, [10, 2, 1, 1, 0]);
    assert!(numbers.funnel.is_empty(), "an older service sends none");

    // The join with a pack: only its words, each a number; junk in it
    // leaves it out and keeps the rest.
    let mut counted = my_server();
    counted["launcher"] = json!({
        "total": [1, 0, 0, 0, 0], "days": [],
        "funnel": { "page": 9, "pack_play": 2, "from_qr": 1, "pack_someday": 4, "pack_asked": 0 },
    });
    let (found, _) = mine(&json!({ "servers": [counted], "claims": [] }), ME).unwrap();
    let funnel = &found.servers[0].launcher.as_ref().unwrap().funnel;
    let words: Vec<(&str, u32)> = funnel.iter().map(|(w, n)| (w.as_str(), *n)).collect();
    assert_eq!(words, vec![("from_qr", 1), ("pack_play", 2), ("page", 9)]);
    for junk in [
        json!({ "page": -1 }),
        json!({ "page": "9" }),
        json!({ "page": 99_999_999_999u64 }),
        json!(["page"]),
    ] {
        let mut s = my_server();
        s["launcher"] = json!({ "total": [1, 0, 0, 0, 0], "days": [], "funnel": junk });
        let (found, _) = mine(&json!({ "servers": [s], "claims": [] }), ME).unwrap();
        let numbers = found.servers[0].launcher.as_ref().unwrap();
        assert_eq!(numbers.total, [1, 0, 0, 0, 0]);
        assert!(numbers.funnel.is_empty(), "{junk}");
    }
    for junk in [
        json!(null),
        json!("lots"),
        json!({ "total": [1, 2, 3, 4], "days": [] }),
        json!({ "total": [1, 2, 3, 4, -5], "days": [] }),
        json!({ "total": [1, 2, 3, 4, 5], "days": [["<b>", 1, 1, 1, 1, 1]] }),
        json!({ "total": [1, 2, 3, 4, 5], "days": [["2026-11-02", 1, 1, 1, 1]] }),
        json!({ "total": [1, 2, 3, 4, 5], "days": vec![json!(["2026-11-02", 1, 1, 1, 1, 1]); 32] }),
        json!({ "total": [1, 2, 3, 4, 99_999_999_999u64], "days": [] }),
    ] {
        let mut s = my_server();
        s["launcher"] = junk.clone();
        let (found, _) = mine(&json!({ "servers": [s], "claims": [] }), ME).unwrap();
        assert_eq!(found.servers[0].launcher, None, "{junk}");
    }
    let many = |n: usize| -> Vec<Value> {
        (1..=n)
            .map(|i| {
                let mut s = my_server();
                s["id"] = json!(i.to_string());
                s
            })
            .collect()
    };
    // As many as the service gives (its own and those helped with), no more.
    let (found, _) = mine(&json!({ "servers": many(50), "claims": [] }), ME).unwrap();
    assert_eq!(found.servers.len(), 50);
    assert!(mine(&json!({ "servers": many(51), "claims": [] }), ME).is_none());
}

#[tokio::test]
async fn mine_is_asked_with_the_account() {
    let (_dir, state, writes, fake) = setup();
    let mut server = my_server();
    server["changes"] = json!([]);
    fake.answer(
        "GET /v1/mine?days=30",
        200,
        json!({ "servers": [server], "claims": [] }),
    );
    let mine = writes.mine(&state, &Account(Some(ME)), None).await.unwrap();
    assert_eq!(mine.servers[0].name, "Block Town");
    assert_eq!(
        writes.mine(&state, &Account(None), None).await,
        Err(WriteProblem::SignedOut)
    );
}

/// A PNG of `side`×`side` as base64.
fn png_base64(side: u32) -> String {
    use base64::Engine as _;
    let mut out = Vec::new();
    let mut encoder = png::Encoder::new(&mut out, side, side);
    encoder.set_color(png::ColorType::Rgba);
    encoder.set_depth(png::BitDepth::Eight);
    let mut writer = encoder.write_header().unwrap();
    writer
        .write_image_data(&vec![120; (side * side * 4) as usize])
        .unwrap();
    writer.finish().unwrap();
    base64::engine::general_purpose::STANDARD.encode(out)
}

#[test]
fn a_check_brings_the_icon_and_the_motd_cleaned() {
    let answer = |icon: Value, motd: Value| {
        check_answer(
            &json!({ "address": "play.example.net", "up": true, "online": 3,
            "max": 20, "icon": true, "iconData": icon, "motd": motd, "listed": null }),
        )
        .unwrap()
    };
    let good = answer(
        json!(format!("data:image/png;base64,{}", png_base64(64))),
        json!("  Welcome\u{202E}!\u{7} \nSecond\nThird"),
    );
    assert!(
        good.icon_data
            .unwrap()
            .starts_with("data:image/png;base64,")
    );
    assert_eq!(good.motd.as_deref(), Some("Welcome!\nSecond"));
    // Junk is left out, never passed to the page.
    for icon in [
        json!("data:image/png;base64,AAAA"),
        json!("data:image/svg+xml;base64,PHN2Zz4="),
        json!("javascript:alert(1)"),
        json!(format!("data:image/png;base64,{}", png_base64(512))),
        json!(format!("data:image/png;base64,{}", "A".repeat(200_000))),
        json!(1),
        json!(null),
    ] {
        assert_eq!(
            answer(icon.clone(), json!(null)).icon_data,
            None,
            "{icon:.60}"
        );
    }
    for motd in [json!(""), json!(" \n "), json!(5), json!(["x"])] {
        assert_eq!(answer(json!(null), motd.clone()).motd, None, "{motd}");
    }
    let long = answer(json!(null), json!("я".repeat(1000))).motd.unwrap();
    assert_eq!(long.chars().count(), MOTD_CHARS);
    // An older service without them still reads.
    let old = check_answer(&json!({ "address": "play.example.net", "up": false }));
    assert_eq!(old.map(|c| (c.icon_data, c.motd)), Some((None, None)));
}

#[tokio::test]
async fn builds_go_whole_and_say_what_waits() {
    use crate::monitor::builds::{BuildForm, JoinRules};
    let (_dir, state, writes, fake) = setup();
    let me = Account(Some(ME));
    let build = BuildForm {
        n: 2,
        name: "Лёгкая".into(),
        kind: "code".into(),
        source: "k7qm-3xrp".into(),
        version: None,
        game: "1.21.1".into(),
        loader: "neoforge".into(),
        weak: true,
        main: false,
    };
    fake.answer(
        "PATCH /v1/listings/4",
        200,
        json!({ "id": "4", "waiting": ["build2", "something_new"] }),
    );
    let out = writes
        .builds(
            &state,
            &me,
            "4",
            std::slice::from_ref(&build),
            &JoinRules::default(),
        )
        .await
        .unwrap();
    assert_eq!(out.waiting, ["build2"]);
    assert_eq!(
        fake.calls()[0].2,
        json!({
            "builds": [{ "n": 2, "name": "Лёгкая", "kind": "code", "source": "K7QM3XRP",
                         "version": null, "game": "1.21.1", "loader": "neoforge",
                         "weak": true, "main": false }],
            "join": { "now": true, "check": true, "banned": [] },
        })
    );
    // Junk does not go; a name refused is the build's.
    let bad = BuildForm {
        source: "--server evil".into(),
        ..build.clone()
    };
    assert_eq!(
        writes
            .builds(&state, &me, "4", &[bad], &JoinRules::default())
            .await,
        Err(WriteProblem::Source)
    );
    assert_eq!(
        writes
            .builds(&state, &me, "../4", &[], &JoinRules::default())
            .await,
        Err(WriteProblem::NotFound)
    );
    assert_eq!(fake.calls().len(), 1);
    fake.answer("PATCH /v1/listings/4", 400, json!({ "error": "name" }));
    assert_eq!(
        writes
            .builds(&state, &me, "4", &[build], &JoinRules::default())
            .await,
        Err(WriteProblem::BuildName)
    );

    fake.answer("PUT /v1/listings/4/banner", 200, json!({ "waiting": true }));
    let png = b"\x89PNG\r\n\x1a\nrest";
    let out = writes
        .build_picture(&state, &me, "4", 2, Some(png))
        .await
        .unwrap();
    assert_eq!(out.waiting, ["picture2"]);
    assert_eq!(fake.calls().last().unwrap().2["build"], 2);
    assert_eq!(
        writes.build_picture(&state, &me, "4", 5, None).await,
        Err(WriteProblem::Build)
    );
    fake.answer(
        "PUT /v1/listings/4/banner",
        404,
        json!({ "error": "build" }),
    );
    assert_eq!(
        writes.build_picture(&state, &me, "4", 3, None).await,
        Err(WriteProblem::Build)
    );
}

#[test]
fn my_server_s_builds_are_read_through_the_rules() {
    let mut s = my_server();
    s["builds"] = json!([{
        "n": 1, "name": "Полная", "kind": "pack", "source": "big-pack", "version": null,
        "game": "1.21.1", "loader": "neoforge", "weak": false, "main": true,
        "picture": "c".repeat(64), "waiting": false, "pictureWaiting": null,
    }]);
    s["join"] = json!({ "now": false, "check": true, "banned": ["wurst"] });
    let (found, pictures) = mine(&json!({ "servers": [s.clone()], "claims": [] }), ME).unwrap();
    let server = &found.servers[0];
    assert_eq!(server.builds[0].build.source, "big-pack");
    assert_eq!(server.builds[0].picture, None, "the picture comes fetched");
    assert_eq!(
        pictures.builds[0][0].0.as_deref(),
        Some("c".repeat(64).as_str())
    );
    assert!(!server.join.now);
    // A service without builds yet: none, and the rules as they start.
    let (found, _) = mine(&json!({ "servers": [my_server()], "claims": [] }), ME).unwrap();
    assert!(found.servers[0].builds.is_empty() && found.servers[0].join.now);
    s["builds"][0]["source"] = json!("../x");
    assert!(mine(&json!({ "servers": [s], "claims": [] }), ME).is_none());
}

#[tokio::test]
async fn alerts_and_thirty_day_mine_history_are_handled() {
    let (_dir, state, writes, fake) = setup();
    let me = Account(Some(ME));

    // Bad id or empty webhook is refused locally without a network call.
    assert_eq!(
        writes
            .set_alerts(
                &state,
                &me,
                "../4",
                "https://discord.com/api/webhooks/1/abc"
            )
            .await,
        Err(WriteProblem::NotFound)
    );
    assert_eq!(
        writes.set_alerts(&state, &me, "4", "   ").await,
        Err(WriteProblem::Webhook)
    );
    assert!(fake.calls().is_empty());

    fake.answer(
        "PUT /v1/listings/4/alerts",
        400,
        json!({ "error": "webhook" }),
    );
    assert_eq!(
        writes
            .set_alerts(&state, &me, "4", "https://evil.example/hook")
            .await,
        Err(WriteProblem::Webhook)
    );

    let hook = "https://discord.com/api/webhooks/123456/secret-token-abcd";
    fake.answer(
        "PUT /v1/listings/4/alerts",
        200,
        json!({ "enabled": true, "masked": "https://discord.com/api/webhooks/123456/…abcd" }),
    );
    writes.set_alerts(&state, &me, "4", hook).await.unwrap();
    assert_eq!(fake.calls().last().unwrap().2, json!({ "webhook": hook }));

    fake.answer(
        "POST /v1/listings/4/alerts/test",
        502,
        json!({ "error": "webhook_failed" }),
    );
    assert_eq!(
        writes.test_alerts(&state, &me, "4").await,
        Err(WriteProblem::WebhookFailed)
    );

    fake.answer(
        "POST /v1/listings/4/alerts/test",
        200,
        json!({ "sent": true }),
    );
    writes.test_alerts(&state, &me, "4").await.unwrap();

    fake.answer(
        "DELETE /v1/listings/4/alerts",
        200,
        json!({ "removed": true }),
    );
    writes.delete_alerts(&state, &me, "4").await.unwrap();

    // 30-day history (720 hours), downSince, and masked alerts parse cleanly.
    let mut s = my_server();
    s["ping"] = json!({
        "at": 1_800_003_600,
        "up": false,
        "online": null,
        "max": 100,
        "licensed": false,
        "down_since": 1_800_000_000,
    });
    s["alerts"] = json!({
        "enabled": true,
        "masked": "https://discord.com/api/webhooks/123456/…abcd",
    });
    s["hours"] = json!(
        (0..720)
            .map(|i| json!({ "at": 1_800_000_000 + i * 3600, "up": true, "online": i % 50 }))
            .collect::<Vec<_>>()
    );
    let (found, _) = mine(&json!({ "servers": [s], "claims": [] }), ME).unwrap();
    assert_eq!(found.servers[0].hours.len(), 720);
    assert_eq!(found.servers[0].down_since, Some(1_800_000_000));
    assert!(found.servers[0].alerts.enabled);
    assert_eq!(
        found.servers[0].alerts.masked.as_deref(),
        Some("https://discord.com/api/webhooks/123456/…abcd")
    );
}

#[test]
fn only_discord_webhooks_count_as_alert_addresses() {
    assert!(discord_hook(
        "https://discord.com/api/webhooks/123456/…abcd"
    ));
    for junk in [
        "http://discord.com/api/webhooks/1/a",
        "https://discord.com.example/api/webhooks/1/a",
        "https://user@discord.com/api/webhooks/1/a",
        "https://discord.com:8443/api/webhooks/1/a",
        "https://discord.com/api/webhook/1/a",
        "https://example.com/?https://discord.com/api/webhooks/1/a",
        "discord.com/api/webhooks/1/a",
        "",
    ] {
        assert!(!discord_hook(junk), "{junk}");
    }
}

#[test]
fn an_address_is_sent_as_the_service_writes_it() {
    for (given, sent) in [
        ("Play.Example.COM", "play.example.com"),
        ("play.example.com:25565", "play.example.com"),
        ("play.example.com.", "play.example.com"),
        ("play.example.com:25570", "play.example.com:25570"),
        ("[2001:DB8:0:0::1]:25570", "[2001:db8::1]:25570"),
        ("[2001:db8::1]", "[2001:db8::1]"),
    ] {
        assert_eq!(address(given).unwrap(), sent, "{given}");
    }
    assert!(address("play.example.com:80").is_err());
}
