use std::collections::VecDeque;
use std::sync::{Arc, Mutex};

use serde_json::{Value, json};

use super::*;

/// A call: method, path, body and token.
type Asked = (String, String, Option<Value>, String);

/// A fake service: answers in order, and keeps what was asked.
#[derive(Clone, Default)]
struct Fake {
    answers: Arc<Mutex<VecDeque<(u16, Value)>>>,
    asked: Arc<Mutex<Vec<Asked>>>,
}

impl Fake {
    fn answer(&self, status: u16, body: Value) -> &Self {
        self.answers.lock().unwrap().push_back((status, body));
        self
    }

    fn asked(&self) -> Vec<Asked> {
        self.asked.lock().unwrap().clone()
    }

    fn client(&self) -> Client {
        Client::new(Box::new(self.clone()))
    }
}

impl Transport for Fake {
    fn call<'a>(
        &'a self,
        method: &'a str,
        path: &'a str,
        body: Option<Vec<u8>>,
        token: &'a str,
    ) -> Boxed<'a, Result<(u16, Vec<u8>), String>> {
        Box::pin(async move {
            self.asked.lock().unwrap().push((
                method.to_owned(),
                path.to_owned(),
                body.map(|b| serde_json::from_slice(&b).unwrap()),
                token.to_owned(),
            ));
            let (status, body) = self
                .answers
                .lock()
                .unwrap()
                .pop_front()
                .ok_or("no answer")?;
            Ok((status, serde_json::to_vec(&body).unwrap()))
        })
    }
}

const ME: &str = "AAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAA";
const OTHER: &str = "BBBBBBBBBBBBBBBBBBBBBB";

fn me() -> DeviceId {
    DeviceId(ME.to_owned())
}

fn item(kind: &str, key: &str, value: Value, rev: i64) -> Value {
    json!({ "kind": kind, "key": key, "value": value, "rev": rev, "at": 1_800_000_000, "device": OTHER })
}

#[test]
fn keys_values_and_names_keep_the_service_s_bounds() {
    assert!(device_id_ok(ME) && device_id_ok(OTHER));
    for bad in [
        "",
        "short",
        "has space in it xx",
        &"a".repeat(44),
        "aaaaaaaaaaaaaaa/a",
    ] {
        assert!(!device_id_ok(bad), "{bad}");
    }
    for good in ["lang", "game/key.jump", "install:3f2a", "world/abc-def"] {
        assert!(key_ok(good), "{good}");
    }
    for bad in [
        "",
        "/root",
        "../x",
        "a..b",
        "a b",
        "ключ",
        &"k".repeat(129),
        ".hidden",
    ] {
        assert!(!key_ok(bad), "{bad}");
    }
    let day = format!("2026-11-17/{OTHER}");
    assert!(value_ok(Kind::Play, &day, &json!(90)));
    for bad in [json!(-1), json!(1441), json!(1.5), json!("90")] {
        assert!(!value_ok(Kind::Play, &day, &bad), "{bad}");
    }
    assert!(!value_ok(Kind::Play, "2026-13-01/x", &json!(5)));
    assert!(value_ok(Kind::Setting, "lang", &json!("ru")));
    assert!(!value_ok(Kind::Setting, "lang", &json!("x".repeat(5000))));
    let deep = (0..20).fold(Value::Null, |v, _| Value::Array(vec![v]));
    assert!(!value_ok(Kind::Install, "install:a", &deep));
    assert_eq!(clean_name("  Honor 200 ").as_deref(), Some("Honor 200"));
    assert_eq!(clean_name("evil\u{202E}txt\n").as_deref(), Some("eviltxt"));
    assert_eq!(clean_name(" \u{200B} "), None);
    assert_eq!(clean_name(&"x".repeat(80)).map(|n| n.len()), Some(64));
}

#[test]
fn the_device_id_is_made_once_and_renewed_on_request() {
    let dir = tempfile::tempdir().unwrap();
    let first = DeviceId::load_or_make(dir.path()).unwrap();
    assert!(device_id_ok(first.as_str()) && first.as_str().len() == 43);
    assert_eq!(DeviceId::load_or_make(dir.path()).unwrap(), first);
    let renewed = DeviceId::renew(dir.path()).unwrap();
    assert_ne!(renewed, first);
    assert_eq!(DeviceId::load_or_make(dir.path()).unwrap(), renewed);
    // A damaged file makes a new ID rather than sending junk.
    std::fs::write(dir.path().join("device"), "../../etc").unwrap();
    let fresh = DeviceId::load_or_make(dir.path()).unwrap();
    assert!(device_id_ok(fresh.as_str()) && fresh != renewed);
}

#[tokio::test]
async fn a_device_registers_and_lists_the_account_s_devices() {
    let fake = Fake::default();
    let device = json!({ "id": ME, "name": "Honor 200", "kind": "phone", "created": 5, "seen": 5 });
    fake.answer(200, device.clone())
        .answer(200, json!({ "devices": [device, { "id": OTHER, "name": "ПК Ани", "kind": "pc", "created": 1, "seen": 9 }] }));
    let client = fake.client();
    let me_there = client
        .register("t", &me(), "Honor 200\n", true)
        .await
        .unwrap();
    assert_eq!(me_there.kind, "phone");
    let devices = client.devices("t").await.unwrap();
    assert_eq!(devices.len(), 2);
    let asked = fake.asked();
    assert_eq!(asked[0].0, "PUT");
    assert_eq!(asked[0].1, format!("/v1/devices/{ME}"));
    assert_eq!(
        asked[0].2,
        Some(json!({ "name": "Honor 200", "kind": "phone" }))
    );
    assert_eq!(asked[0].3, "t");

    // A device list with a name carrying a direction mark is junk.
    fake.answer(200, json!({ "devices": [{ "id": OTHER, "name": "a\u{202E}b", "kind": "pc", "created": 1, "seen": 1 }] }));
    assert_eq!(client.devices("t").await, Err(Problem::Later));
    // Another device's answer to registration is junk.
    fake.answer(
        200,
        json!({ "id": OTHER, "name": "x", "kind": "pc", "created": 1, "seen": 1 }),
    );
    assert_eq!(
        client.register("t", &me(), "x", false).await,
        Err(Problem::Later)
    );
}

#[tokio::test]
async fn refusals_map_to_what_the_launcher_does_next() {
    let fake = Fake::default();
    let client = fake.client();
    for (status, body, problem) in [
        (401, json!({ "error": "unauthorized" }), Problem::SignedOut),
        (
            403,
            json!({ "error": "device_forgotten" }),
            Problem::Forgotten,
        ),
        (403, json!({ "error": "device_unknown" }), Problem::Unknown),
        (429, json!({ "error": "too_many" }), Problem::TooMany),
        (
            409,
            json!({ "error": "too_many_devices" }),
            Problem::Full("too_many_devices".to_owned()),
        ),
        (
            400,
            json!({ "error": "bad_request" }),
            Problem::Refused("bad_request".to_owned()),
        ),
        (
            400,
            json!({ "error": "<script>" }),
            Problem::Refused("400".to_owned()),
        ),
        (500, json!({ "error": "server_error" }), Problem::Later),
        (502, Value::Null, Problem::Later),
    ] {
        fake.answer(status, body);
        assert_eq!(client.devices("t").await, Err(problem), "{status}");
    }
    // No answer at all: the network.
    assert_eq!(client.devices("t").await, Err(Problem::Later));
}

#[tokio::test]
async fn a_pull_reads_pages_and_skips_kinds_it_does_not_know() {
    let fake = Fake::default();
    let day = format!("2026-11-17/{OTHER}");
    fake.answer(
        200,
        json!({ "rev": 9, "full": false, "more": true, "items": [
            item("setting", "lang", json!("ru"), 4),
            item("future", "x", json!(1), 5),
            item("play", &day, json!(30), 5),
        ] }),
    )
    .answer(
        200,
        json!({ "rev": 9, "full": false, "more": false, "items": [
            { "kind": "world", "key": "world/abc", "value": null, "rev": 9, "at": 1, "device": OTHER },
        ] }),
    );
    let pulled = fake.client().pull("t", &me(), 3).await.unwrap();
    assert_eq!(pulled.rev, 9);
    assert!(!pulled.full && !pulled.more);
    let kinds: Vec<_> = pulled
        .items
        .iter()
        .map(|i| (i.kind, i.key.as_str()))
        .collect();
    assert_eq!(
        kinds,
        [
            (Kind::Setting, "lang"),
            (Kind::Play, day.as_str()),
            (Kind::World, "world/abc")
        ]
    );
    assert_eq!(pulled.items[2].value, None);
    let asked = fake.asked();
    assert_eq!(asked[0].1, format!("/v1/items?device={ME}&since=3"));
    assert_eq!(asked[1].1, format!("/v1/items?device={ME}&since=5"));
}

#[tokio::test]
async fn a_full_answer_longer_than_a_page_is_read_on_to_its_end() {
    let fake = Fake::default();
    fake.answer(
        200,
        json!({ "rev": 9, "full": true, "more": true, "items": [
            item("setting", "lang", json!("ru"), 2),
            item("setting", "theme", json!("dark"), 3),
        ] }),
    )
    .answer(
        200,
        json!({ "rev": 9, "full": false, "more": false, "items": [
            item("setting", "zoom", json!(2), 5),
            { "kind": "setting", "key": "theme", "value": null, "rev": 8, "at": 1, "device": OTHER },
        ] }),
    );
    let pulled = fake.client().pull("t", &me(), 40).await.unwrap();
    assert!(pulled.full && !pulled.more);
    assert_eq!(pulled.rev, 9);
    assert_eq!(pulled.items.len(), 4);
    let asked = fake.asked();
    assert_eq!(asked[0].1, format!("/v1/items?device={ME}&since=40"));
    // From the last whole revision, below the floor: read on, not over.
    assert_eq!(
        asked[1].1,
        format!("/v1/items?device={ME}&since=3&whole=true")
    );
    let mut mirror = Mirror::default();
    mirror.take(pulled);
    assert_eq!(mirror.rev, 9);
    assert_eq!(mirror.items.len(), 2);
    assert!(mirror.get(Kind::Setting, "theme").is_none());
}

#[tokio::test]
async fn a_full_answer_says_so_and_junk_pages_are_refused_whole() {
    let fake = Fake::default();
    fake.answer(200, json!({ "rev": 7, "full": true, "more": false, "items": [item("setting", "lang", json!("en"), 2)] }));
    let pulled = fake.client().pull("t", &me(), 40).await.unwrap();
    assert!(pulled.full);
    assert_eq!(pulled.rev, 7);

    for page in [
        // An item newer than the account.
        json!({ "rev": 3, "full": false, "more": false, "items": [item("setting", "a", json!(1), 4)] }),
        // An item older than asked for.
        json!({ "rev": 9, "full": false, "more": false, "items": [item("setting", "a", json!(1), 1)] }),
        // Out of order.
        json!({ "rev": 9, "full": false, "more": false, "items": [item("setting", "a", json!(1), 8), item("setting", "b", json!(1), 6)] }),
        // A bad key, a value too large, playtime over a day.
        json!({ "rev": 9, "full": false, "more": false, "items": [item("setting", "../x", json!(1), 6)] }),
        json!({ "rev": 9, "full": false, "more": false, "items": [item("cloud", "onedrive", json!("x".repeat(2000)), 6)] }),
        json!({ "rev": 9, "full": false, "more": false, "items": [item("play", &format!("2026-11-17/{OTHER}"), json!(5000), 6)] }),
        // A writer that is not a device.
        json!({ "rev": 9, "full": false, "more": false, "items": [{ "kind": "setting", "key": "a", "value": 1, "rev": 6, "at": 1, "device": "x" }] }),
        // More without moving on.
        json!({ "rev": 9, "full": false, "more": true, "items": [] }),
        json!("not a page"),
    ] {
        fake.answer(200, page.clone());
        assert_eq!(
            fake.client().pull("t", &me(), 5).await,
            Err(Problem::Later),
            "{page}"
        );
    }
}

#[tokio::test]
async fn changes_are_checked_and_split_into_calls_the_service_takes() {
    let fake = Fake::default();
    let changes: Vec<Change> = (0..1200)
        .map(|i| Change {
            kind: Kind::Setting,
            key: format!("k{i}"),
            value: Some(json!(i)),
        })
        .collect();
    fake.answer(200, json!({ "rev": 1 }))
        .answer(200, json!({ "rev": 2 }))
        .answer(200, json!({ "rev": 3 }));
    assert_eq!(
        fake.client().push("t", &me(), &changes, Some(0)).await,
        Ok(3)
    );
    let asked = fake.asked();
    let sizes: Vec<usize> = asked
        .iter()
        .map(|a| a.2.as_ref().unwrap()["changes"].as_array().unwrap().len())
        .collect();
    assert_eq!(sizes, [500, 500, 200]);
    assert_eq!(asked[0].1, "/v1/items?baseRev=0");
    assert_eq!(asked[1].1, "/v1/items?baseRev=1");
    assert_eq!(asked[2].1, "/v1/items?baseRev=2");
    assert_eq!(asked[0].2.as_ref().unwrap()["device"], ME);

    // Large installations go in calls under the body limit.
    let fake = Fake::default();
    let big: Vec<Change> = (0..60)
        .map(|i| Change {
            kind: Kind::Install,
            key: format!("install:{i}"),
            value: Some(json!("x".repeat(60_000))),
        })
        .collect();
    for rev in 1..=10 {
        fake.answer(200, json!({ "rev": rev }));
    }
    fake.client().push("t", &me(), &big, None).await.unwrap();
    for asked in fake.asked() {
        assert_eq!(asked.1, "/v1/items");
        assert!(serde_json::to_vec(&asked.2.unwrap()).unwrap().len() < 2 * 1024 * 1024);
    }

    // One bad change sends nothing.
    let fake = Fake::default();
    let bad = [
        Change {
            kind: Kind::Setting,
            key: "ok".into(),
            value: Some(json!(1)),
        },
        Change {
            kind: Kind::Setting,
            key: "../etc".into(),
            value: Some(json!(1)),
        },
    ];
    assert_eq!(
        fake.client().push("t", &me(), &bad, Some(0)).await,
        Err(Problem::Refused("bad_request".to_owned()))
    );
    assert!(fake.asked().is_empty());
}

#[tokio::test]
async fn worlds_are_opened_here_or_found_open_elsewhere() {
    let fake = Fake::default();
    fake.answer(200, json!({ "open": true }))
        .answer(409, json!({ "error": "open_elsewhere", "heldBy": { "device": OTHER, "name": "ПК Ани", "kind": "pc", "since": 100 } }))
        .answer(409, json!({ "error": "open_elsewhere", "heldBy": { "device": "x", "name": "ПК", "kind": "pc", "since": 1 } }))
        .answer(200, json!({ "ok": true }));
    let client = fake.client();
    assert_eq!(
        client.open_world("t", &me(), "abc-def").await,
        Ok(Opened::Here)
    );
    match client.open_world("t", &me(), "abc-def").await {
        Ok(Opened::Elsewhere(holder)) => assert_eq!(holder.name, "ПК Ани"),
        other => panic!("{other:?}"),
    }
    assert!(client.open_world("t", &me(), "abc-def").await.is_err());
    client.close_world("t", &me(), "abc-def").await.unwrap();
    // A world key that could leave the path is never sent.
    assert!(
        client
            .open_world("t", &me(), "../v1/account")
            .await
            .is_err()
    );
    assert!(client.close_world("t", &me(), "a/../../b").await.is_err());
    assert!(client.close_world("t", &me(), "world/abc").await.is_err());
    assert_eq!(fake.asked().len(), 4);
}

#[test]
fn the_mirror_takes_pulls_and_sums_other_devices_playtime() {
    let dir = tempfile::tempdir().unwrap();
    let day = chrono::NaiveDate::from_ymd_opt(2026, 11, 17).unwrap();
    let mut mirror = Mirror::load(dir.path());
    assert_eq!(mirror, Mirror::default());
    let other = DeviceId(OTHER.to_owned());
    let third = DeviceId("CCCCCCCCCCCCCCCCCCCCCC".to_owned());
    let item_of = |c: Change, rev| Item {
        kind: c.kind,
        key: c.key,
        value: c.value,
        rev,
        at: 1,
        device: OTHER.to_owned(),
    };
    mirror.take(Pulled {
        rev: 4,
        full: false,
        more: false,
        items: vec![
            item_of(play_change(&me(), day, 30), 1),
            item_of(play_change(&other, day, 50), 2),
            item_of(play_change(&third, day, 20), 3),
            item_of(play_change(&other, day.pred_opt().unwrap(), 300), 4),
            item_of(
                Change {
                    kind: Kind::Setting,
                    key: "lang".into(),
                    value: Some(json!("ru")),
                },
                4,
            ),
        ],
        ..Pulled::default()
    });
    assert_eq!(mirror.minutes_elsewhere(&me(), day), 70);
    assert_eq!(mirror.minutes_elsewhere(&other, day), 50);
    assert_eq!(mirror.get(Kind::Setting, "lang"), Some(&json!("ru")));
    mirror.save(dir.path()).unwrap();
    assert_eq!(Mirror::load(dir.path()), mirror);

    // A removal drops one item; a full pull replaces them all.
    mirror.take(Pulled {
        rev: 5,
        full: false,
        more: false,
        items: vec![item_of(
            Change {
                kind: Kind::Play,
                key: format!("2026-11-17/{OTHER}"),
                value: None,
            },
            5,
        )],
        ..Pulled::default()
    });
    assert_eq!(mirror.minutes_elsewhere(&me(), day), 20);
    mirror.take(Pulled {
        rev: 9,
        full: true,
        more: false,
        items: vec![],
        ..Pulled::default()
    });
    assert!(mirror.items.is_empty() && mirror.rev == 9);

    // Junk on disk is read as nothing.
    std::fs::write(
        dir.path().join("items.json"),
        b"{\"rev\": -3, \"items\": {}}",
    )
    .unwrap();
    assert_eq!(Mirror::load(dir.path()), Mirror::default());
}

#[test]
fn game_settings_go_both_ways_without_echoes() {
    let mut mirror = Mirror::default();
    let setting = |key: &str, value: Value, rev| Item {
        kind: Kind::Setting,
        key: key.into(),
        value: Some(value),
        rev,
        at: 1,
        device: OTHER.into(),
    };
    let pulled = Pulled {
        rev: 3,
        full: false,
        more: false,
        items: vec![
            setting("game/key_key.jump", json!("key.keyboard.space"), 2),
            setting("game/soundCategory_music", json!("0.3"), 3),
            setting("lang", json!("ru"), 3),
            setting("game/bad", json!(5), 3),
        ],
        ..Pulled::default()
    };
    let came = pulled.game_values();
    assert_eq!(came.len(), 2);
    assert_eq!(came["soundCategory_music"], "0.3");
    mirror.take(pulled);

    // What came is not sent back; what changed here is.
    let mut kept = came.clone();
    kept.insert("soundCategory_music".into(), "0.8".into());
    kept.insert("chatOpacity".into(), "1.0".into());
    kept.insert("key with space".into(), "x".into());
    let changes = game_changes(&kept, &mirror);
    let keys: Vec<_> = changes.iter().map(|c| c.key.as_str()).collect();
    assert_eq!(keys, ["game/chatOpacity", "game/soundCategory_music"]);
}

/// This device as a round sees it.
#[derive(Default)]
struct Here {
    game: std::collections::BTreeMap<String, String>,
    taken: Vec<std::collections::BTreeMap<String, String>>,
    minutes: u64,
    elsewhere: Option<(chrono::NaiveDate, u64)>,
}

fn day() -> chrono::NaiveDate {
    chrono::NaiveDate::from_ymd_opt(2026, 11, 17).unwrap()
}

impl round::Local for Here {
    fn game_values(&self) -> std::collections::BTreeMap<String, String> {
        self.game.clone()
    }
    fn take_game_values(&mut self, values: &std::collections::BTreeMap<String, String>) -> usize {
        self.taken.push(values.clone());
        for (k, v) in values {
            self.game.insert(k.clone(), v.clone());
        }
        values.len()
    }
    fn played_here(&self) -> (chrono::NaiveDate, u64) {
        (day(), self.minutes)
    }
    fn played_elsewhere(&mut self, day: chrono::NaiveDate, minutes: u64) {
        self.elsewhere = Some((day, minutes));
    }
}

fn written(rev: i64, kind: &str, key: &str, value: Value, device: &str) -> Value {
    json!({ "kind": kind, "key": key, "value": value, "rev": rev, "at": 1_700_000_000, "device": device })
}

fn map(pairs: &[(&str, &str)]) -> std::collections::BTreeMap<String, String> {
    pairs
        .iter()
        .map(|(k, v)| ((*k).to_owned(), (*v).to_owned()))
        .collect()
}

#[tokio::test]
async fn a_first_round_takes_the_account_s_settings_and_sends_this_device_s() {
    let dir = tempfile::tempdir().unwrap();
    let fake = Fake::default();
    fake.answer(
        200,
        json!({ "rev": 3, "full": true, "more": false, "items": [
            written(2, "setting", "game/guiScale", json!("3"), OTHER),
            written(3, "play", "2026-11-17/BBBBBBBBBBBBBBBBBBBBBB", json!(40), OTHER),
        ]}),
    )
    .answer(200, json!({ "rev": 4 }))
    .answer(200, json!({ "rev": 5 }));
    let mut here = Here {
        game: map(&[("fov", "90")]),
        minutes: 25,
        ..Here::default()
    };
    let report = round::round(&fake.client(), "t", &me(), dir.path(), &mut here)
        .await
        .unwrap();
    assert_eq!(
        report,
        round::Report {
            read: 2,
            taken: 1,
            sent: 2,
            made: 0,
            ..round::Report::default()
        }
    );
    assert_eq!(here.game, map(&[("fov", "90"), ("guiScale", "3")]));
    assert_eq!(here.elsewhere, Some((day(), 40)));
    let asked = fake.asked();
    let sent = asked[1].2.as_ref().unwrap();
    assert_eq!(sent["device"], ME);
    assert_eq!(
        sent["changes"],
        json!([{ "kind": "play", "key": format!("2026-11-17/{ME}"), "value": 25 }])
    );
    // The settings go in a call of their own.
    assert_eq!(asked[2].1, "/v1/items?baseRev=4");
    assert_eq!(
        asked[2].2.as_ref().unwrap()["changes"],
        json!([{ "kind": "setting", "key": "game/fov", "value": "90" }])
    );

    // Nothing changed anywhere: the next round only reads.
    fake.answer(
        200,
        json!({ "rev": 5, "full": false, "more": false, "items": [] }),
    );
    let report = round::round(&fake.client(), "t", &me(), dir.path(), &mut here)
        .await
        .unwrap();
    assert_eq!(report, round::Report::default());
    assert_eq!(fake.asked().len(), 4);
    assert!(fake.asked()[3].1.ends_with("since=5"));
}

#[tokio::test]
async fn a_new_device_takes_the_account_s_settings_over_its_own() {
    let dir = tempfile::tempdir().unwrap();
    let fake = Fake::default();
    fake.answer(
        200,
        json!({ "rev": 2, "full": false, "more": false, "items": [
            written(1, "setting", "launcher/language", json!("ar"), OTHER),
            written(2, "setting", "game/fov", json!("70"), OTHER),
        ]}),
    )
    .answer(200, json!({ "rev": 3 }));
    let mut here = WithLauncher::default();
    here.inner.game = map(&[("fov", "90"), ("gamma", "1.0")]);
    here.launcher.insert("language".to_owned(), json!("en"));
    round::round(&fake.client(), "t", &me(), dir.path(), &mut here)
        .await
        .unwrap();
    assert_eq!(here.launcher["language"], json!("ar"));
    assert_eq!(here.inner.game, map(&[("fov", "70"), ("gamma", "1.0")]));
    // Only what the account did not have goes there.
    assert_eq!(
        fake.asked()[1].2.as_ref().unwrap()["changes"],
        json!([{ "kind": "setting", "key": "game/gamma", "value": "1.0" }])
    );
}

/// The account's data was erased from another device: what is here goes there
/// again, changed or not.
#[tokio::test]
async fn after_an_erase_everything_here_goes_again() {
    let dir = tempfile::tempdir().unwrap();
    let fake = Fake::default();
    let mut here = Making::default();
    here.inner.game = map(&[("fov", "90")]);
    here.recipes.insert(
        "44444444-4444-4444-8444-444444444444".to_owned(),
        installs::Recipe {
            name: "S".to_owned(),
            version: "1.21.1".to_owned(),
            loader: None,
            items: Vec::new(),
        },
    );
    fake.answer(
        200,
        json!({ "rev": 0, "full": false, "more": false, "items": [] }),
    )
    .answer(200, json!({ "rev": 1 }))
    .answer(200, json!({ "rev": 2 }));
    round::round(&fake.client(), "t", &me(), dir.path(), &mut here)
        .await
        .unwrap();
    fake.answer(
        200,
        json!({ "rev": 0, "full": true, "more": false, "items": [] }),
    )
    .answer(200, json!({ "rev": 1 }))
    .answer(200, json!({ "rev": 2 }));
    let again = round::round(&fake.client(), "t", &me(), dir.path(), &mut here)
        .await
        .unwrap();
    assert_eq!(again.sent, 2);
    let asked = fake.asked();
    assert_eq!(
        asked[4].2.as_ref().unwrap()["changes"][0]["kind"],
        "install"
    );
    assert_eq!(
        asked[5].2.as_ref().unwrap()["changes"][0]["kind"],
        "setting"
    );
}

/// The push that follows fails: the installation made is remembered, not made
/// once more with every round, and a change not sent stays one.
#[tokio::test]
async fn an_installation_is_made_once_though_the_push_fails() {
    let dir = tempfile::tempdir().unwrap();
    let fake = Fake::default();
    let key = "33333333-3333-4333-8333-333333333333";
    let recipe = written(
        2,
        "install",
        key,
        json!({ "name": "S", "version": "1.21.1", "loader": null, "items": [] }),
        OTHER,
    );
    let mut here = Making::default();
    here.inner.game = map(&[("fov", "90")]);
    here.inner.minutes = 5;
    fake.answer(
        200,
        json!({ "rev": 2, "full": false, "more": false, "items": [recipe] }),
    )
    .answer(503, json!({ "error": "busy" }));
    assert_eq!(
        round::round(&fake.client(), "t", &me(), dir.path(), &mut here)
            .await
            .unwrap_err(),
        Problem::Later
    );
    assert_eq!(installs::Links::load(dir.path()).keys.len(), 1);
    fake.answer(
        200,
        json!({ "rev": 2, "full": false, "more": false, "items": [] }),
    )
    .answer(200, json!({ "rev": 3 }))
    .answer(409, json!({ "error": "too_many_items" }));
    // The minutes went though the settings were refused.
    assert_eq!(
        round::round(&fake.client(), "t", &me(), dir.path(), &mut here)
            .await
            .unwrap_err(),
        Problem::Full("too_many_items".to_owned())
    );
    let mirror = Mirror::load(dir.path());
    assert!(
        mirror
            .get(Kind::Play, &format!("2026-11-17/{ME}"))
            .is_some()
    );
    fake.answer(
        200,
        json!({ "rev": 3, "full": false, "more": false, "items": [] }),
    )
    .answer(200, json!({ "rev": 4 }));
    let last = round::round(&fake.client(), "t", &me(), dir.path(), &mut here)
        .await
        .unwrap();
    assert_eq!((last.made, last.sent), (0, 1));
}

/// Hundreds of mods' keys never bring the account over what the service keeps.
#[tokio::test]
async fn settings_over_the_service_s_bound_stay_here() {
    let dir = tempfile::tempdir().unwrap();
    let mut mirror = Mirror {
        rev: 1,
        ..Mirror::default()
    };
    for n in 0..MAX_SETTINGS - 1 {
        mirror
            .items
            .insert(format!("setting/game/key_{n}"), json!("a"));
    }
    mirror
        .items
        .insert(format!("play/2026-01-01/{ME}"), json!(5));
    mirror.save(dir.path()).unwrap();
    let fake = Fake::default();
    fake.answer(
        200,
        json!({ "rev": 1, "full": false, "more": false, "items": [] }),
    )
    .answer(200, json!({ "rev": 2 }));
    let mut here = Here {
        game: map(&[("key_0", "b"), ("new_1", "1"), ("new_2", "2")]),
        ..Here::default()
    };
    let report = round::round(&fake.client(), "t", &me(), dir.path(), &mut here)
        .await
        .unwrap();
    assert_eq!(report.sent, 2);
    // Minutes nobody asks about any more are dropped.
    assert!(
        !Mirror::load(dir.path())
            .items
            .keys()
            .any(|k| k.starts_with("play/"))
    );
}

#[tokio::test]
async fn a_setting_changed_here_wins_over_the_same_one_changed_elsewhere() {
    let dir = tempfile::tempdir().unwrap();
    let fake = Fake::default();
    fake.answer(
        200,
        json!({ "rev": 2, "full": true, "more": false, "items": [
            written(1, "setting", "game/fov", json!("70"), OTHER),
            written(2, "setting", "game/gamma", json!("0.5"), OTHER),
        ]}),
    );
    let mut here = Here::default();
    round::round(&fake.client(), "t", &me(), dir.path(), &mut here)
        .await
        .unwrap();
    assert_eq!(here.game, map(&[("fov", "70"), ("gamma", "0.5")]));

    // Here the player sets the field of view; elsewhere both change.
    here.game.insert("fov".to_owned(), "100".to_owned());
    fake.answer(
        200,
        json!({ "rev": 4, "full": false, "more": false, "items": [
            written(3, "setting", "game/fov", json!("80"), OTHER),
            written(4, "setting", "game/gamma", json!("1.0"), OTHER),
        ]}),
    )
    .answer(200, json!({ "rev": 5 }));
    let report = round::round(&fake.client(), "t", &me(), dir.path(), &mut here)
        .await
        .unwrap();
    assert_eq!(report.taken, 1);
    assert_eq!(here.game, map(&[("fov", "100"), ("gamma", "1.0")]));
    let asked = fake.asked();
    assert_eq!(
        asked.last().unwrap().2.as_ref().unwrap()["changes"],
        json!([{ "kind": "setting", "key": "game/fov", "value": "100" }])
    );
}

#[tokio::test]
async fn a_failed_read_sends_nothing_and_keeps_the_last_round() {
    let dir = tempfile::tempdir().unwrap();
    let fake = Fake::default();
    fake.answer(503, json!({ "error": "busy" }));
    let mut here = Here {
        game: map(&[("fov", "90")]),
        minutes: 5,
        ..Here::default()
    };
    let problem = round::round(&fake.client(), "t", &me(), dir.path(), &mut here)
        .await
        .unwrap_err();
    assert_eq!(problem, Problem::Later);
    assert_eq!(fake.asked().len(), 1);
    assert_eq!(Mirror::load(dir.path()), Mirror::default());
    assert!(here.elsewhere.is_none());
}

/// This device with launcher settings too.
#[derive(Default)]
struct WithLauncher {
    inner: Here,
    launcher: std::collections::BTreeMap<String, Value>,
}

impl round::Local for WithLauncher {
    fn game_values(&self) -> std::collections::BTreeMap<String, String> {
        self.inner.game_values()
    }
    fn take_game_values(&mut self, values: &std::collections::BTreeMap<String, String>) -> usize {
        self.inner.take_game_values(values)
    }
    fn launcher_values(&self) -> std::collections::BTreeMap<String, Value> {
        self.launcher.clone()
    }
    fn take_launcher_values(
        &mut self,
        values: &std::collections::BTreeMap<String, Value>,
    ) -> usize {
        for (k, v) in values {
            self.launcher.insert(k.clone(), v.clone());
        }
        values.len()
    }
    fn played_here(&self) -> (chrono::NaiveDate, u64) {
        self.inner.played_here()
    }
    fn played_elsewhere(&mut self, day: chrono::NaiveDate, minutes: u64) {
        self.inner.played_elsewhere(day, minutes);
    }
}

#[tokio::test]
async fn only_the_listed_launcher_settings_go_either_way() {
    let dir = tempfile::tempdir().unwrap();
    let fake = Fake::default();
    fake.answer(
        200,
        json!({ "rev": 3, "full": true, "more": false, "items": [
            written(1, "setting", "launcher/language", json!("ar"), OTHER),
            // Never taken, whatever another device (or a forged item) says.
            written(2, "setting", "launcher/serverRoute", json!("x"), OTHER),
            written(3, "setting", "launcher/stats", json!(true), OTHER),
        ]}),
    )
    .answer(200, json!({ "rev": 4 }));
    let mut here = WithLauncher::default();
    here.launcher
        .insert("appearance".to_owned(), json!({ "theme": "dark" }));
    here.launcher
        .insert("defaultMaxHeapMib".to_owned(), json!(8192));
    let report = round::round(&fake.client(), "t", &me(), dir.path(), &mut here)
        .await
        .unwrap();
    assert_eq!(report.taken, 1);
    assert_eq!(here.launcher.get("language"), Some(&json!("ar")));
    assert!(!here.launcher.contains_key("serverRoute"));
    assert!(!here.launcher.contains_key("stats"));
    let asked = fake.asked();
    assert_eq!(
        asked[1].2.as_ref().unwrap()["changes"],
        json!([{ "kind": "setting", "key": "launcher/appearance", "value": { "theme": "dark" } }])
    );
}

#[test]
fn every_listed_launcher_setting_goes_back_in_through_the_settings_checks() {
    let settings = serde_json::to_value(crate::storage::models::Settings::default()).unwrap();
    for name in round::LAUNCHER_SETTINGS {
        let value = settings
            .get(name)
            .unwrap_or_else(|| panic!("{name} is a setting"));
        serde_json::from_value::<crate::state::dto::SettingsPatch>(json!({ name: value }))
            .unwrap_or_else(|e| panic!("{name}: {e}"));
    }
}

mod recipes {
    use std::collections::BTreeMap;

    use serde_json::json;

    use super::super::installs::{self, Item, Links, Recipe};
    use super::super::{Kind, Mirror};

    const A: &str = "11111111-1111-4111-8111-111111111111";
    const B: &str = "22222222-2222-4222-8222-222222222222";

    fn recipe(items: &[(&str, &str)]) -> Recipe {
        Recipe {
            name: "Survival".to_owned(),
            version: "1.21.1".to_owned(),
            loader: None,
            items: items
                .iter()
                .map(|(p, v)| Item {
                    project: (*p).to_owned(),
                    version: (*v).to_owned(),
                })
                .collect(),
        }
    }

    fn one(key: &str, r: Recipe) -> BTreeMap<String, Recipe> {
        BTreeMap::from([(key.to_owned(), r)])
    }

    #[test]
    fn a_recipe_holds_catalog_ids_only() {
        assert!(recipe(&[("AANobbMI", "mc-1.2_3")]).sound());
        for bad in ["../x", ".hidden", "a b", "a;rm", "", &"x".repeat(65)] {
            assert!(!recipe(&[(bad, "v")]).sound(), "{bad}");
            assert!(!recipe(&[("p", bad)]).sound(), "{bad}");
        }
        let mut odd = recipe(&[]);
        odd.name = "\u{202E}evil".to_owned();
        assert!(!odd.sound());
        odd.name = " Survival".to_owned();
        assert!(!odd.sound());
        odd = recipe(&[]);
        odd.version = "1.21 && x".to_owned();
        assert!(!odd.sound());
        // Unknown fields, such as Java arguments, are refused whole.
        let forged = json!({ "name": "S", "version": "1.21.1", "loader": null, "items": [],
            "javaArgs": "-javaagent:x.jar" });
        assert!(Recipe::from_value(&forged).is_none());
        let many: Vec<(String, String)> = (0..=installs::MAX_ITEMS)
            .map(|i| (format!("p{i}"), "v".to_owned()))
            .collect();
        let many: Vec<(&str, &str)> = many.iter().map(|(a, b)| (a.as_str(), b.as_str())).collect();
        assert!(!recipe(&many).sound());
    }

    #[test]
    fn a_new_installation_here_is_sent_under_its_own_id() {
        let here = one(A, recipe(&[("sodium", "v1")]));
        let plan = installs::plan(&Links::default(), &here, &BTreeMap::new(), &BTreeMap::new());
        assert_eq!(plan.changes.len(), 1);
        assert_eq!(plan.changes[0].kind, Kind::Install);
        assert_eq!(plan.changes[0].key, A);
        assert_eq!(
            plan.changes[0].value,
            Some(serde_json::to_value(recipe(&[("sodium", "v1")])).unwrap())
        );
        assert!(plan.make.is_empty() && plan.add.is_empty());
    }

    #[test]
    fn another_device_s_installation_is_made_here_once() {
        let account = one(A, recipe(&[("sodium", "v1")]));
        let plan = installs::plan(
            &Links::default(),
            &BTreeMap::new(),
            &BTreeMap::new(),
            &account,
        );
        assert_eq!(plan.make, vec![(A.to_owned(), recipe(&[("sodium", "v1")]))]);
        assert!(plan.changes.is_empty());

        // Made and linked; its mods still on their way: nothing is sent back
        // and nothing is made again.
        let links = Links {
            from: BTreeMap::new(),
            keys: BTreeMap::from([(A.to_owned(), B.to_owned())]),
            last: one(A, recipe(&[])),
        };
        let here = one(B, recipe(&[]));
        let plan = installs::plan(&links, &here, &account, &account);
        assert_eq!(plan, installs::Plan::default());

        // The mods arrived: still nothing to send.
        let here = one(B, recipe(&[("sodium", "v1")]));
        let plan = installs::plan(&links, &here, &account, &account);
        assert_eq!(plan, installs::Plan::default());
    }

    #[test]
    fn mods_added_on_either_side_meet_and_removals_here_win() {
        let links = Links {
            from: BTreeMap::new(),
            keys: BTreeMap::new(),
            last: one(A, recipe(&[("a", "1"), ("b", "1")])),
        };
        let before = one(A, recipe(&[("a", "1"), ("b", "1")]));
        // Elsewhere: c added. Here: d added, b removed.
        let after = one(A, recipe(&[("a", "1"), ("b", "1"), ("c", "1")]));
        let here = one(A, recipe(&[("a", "1"), ("d", "1")]));
        let plan = installs::plan(&links, &here, &before, &after);
        assert_eq!(
            plan.changes[0].value,
            Some(serde_json::to_value(recipe(&[("a", "1"), ("c", "1"), ("d", "1")])).unwrap())
        );
        assert_eq!(
            plan.add,
            vec![(
                A.to_owned(),
                vec![Item {
                    project: "c".into(),
                    version: "1".into()
                }]
            )]
        );
    }

    #[test]
    fn a_removal_here_removes_the_recipe_but_one_elsewhere_keeps_the_installation() {
        let links = Links {
            from: BTreeMap::new(),
            keys: BTreeMap::new(),
            last: one(A, recipe(&[])),
        };
        let account = one(A, recipe(&[]));
        let plan = installs::plan(&links, &BTreeMap::new(), &account, &account);
        assert_eq!(plan.changes.len(), 1);
        assert_eq!(plan.changes[0].value, None);
        assert!(plan.make.is_empty());

        // Removed elsewhere: stays here, not sent again, not removed.
        let here = one(A, recipe(&[]));
        let plan = installs::plan(&links, &here, &account, &BTreeMap::new());
        assert_eq!(plan, installs::Plan::default());
    }

    #[test]
    fn a_version_changed_elsewhere_is_not_forced_here() {
        let links = Links {
            from: BTreeMap::new(),
            keys: BTreeMap::new(),
            last: one(A, recipe(&[("a", "1")])),
        };
        let before = one(A, recipe(&[("a", "1")]));
        let mut newer = recipe(&[("a", "2")]);
        newer.version = "1.21.4".to_owned();
        let after = one(A, newer);
        let here = one(A, recipe(&[("a", "1")]));
        let plan = installs::plan(&links, &here, &before, &after);
        assert_eq!(plan, installs::Plan::default());
    }

    #[test]
    fn junk_in_the_account_is_left_out() {
        let mut mirror = Mirror::default();
        mirror.items.insert(
            format!("install/{A}"),
            json!({ "name": "S", "version": "1.21.1", "loader": null,
                    "items": [{ "project": "../../evil", "version": "1" }] }),
        );
        mirror.items.insert(format!("install/{B}"), json!("nope"));
        assert!(installs::in_mirror(&mirror).is_empty());
    }
}

/// This device with a choice of parts and one installation.
#[derive(Default)]
struct Choosing {
    inner: Here,
    parts: round::Parts,
    recipes: std::collections::BTreeMap<String, installs::Recipe>,
    made: usize,
}

impl round::Local for Choosing {
    fn parts(&self) -> round::Parts {
        self.parts
    }
    fn game_values(&self) -> std::collections::BTreeMap<String, String> {
        self.inner.game_values()
    }
    fn take_game_values(&mut self, values: &std::collections::BTreeMap<String, String>) -> usize {
        self.inner.take_game_values(values)
    }
    fn recipes(&self) -> std::collections::BTreeMap<String, installs::Recipe> {
        self.recipes.clone()
    }
    fn make_install(&mut self, _recipe: &installs::Recipe) -> Option<String> {
        self.made += 1;
        None
    }
    fn played_here(&self) -> (chrono::NaiveDate, u64) {
        self.inner.played_here()
    }
    fn played_elsewhere(&mut self, day: chrono::NaiveDate, minutes: u64) {
        self.inner.played_elsewhere(day, minutes);
    }
}

#[tokio::test]
async fn a_part_turned_off_neither_sends_nor_takes_but_play_time_still_goes() {
    const LOCAL: &str = "11111111-1111-4111-8111-111111111111";
    let dir = tempfile::tempdir().unwrap();
    let fake = Fake::default();
    let recipe = json!({ "name": "S", "version": "1.21.1", "loader": null, "items": [] });
    fake.answer(
        200,
        json!({ "rev": 3, "full": true, "more": false, "items": [
            written(1, "setting", "game/guiScale", json!("3"), OTHER),
            written(2, "install", "33333333-3333-4333-8333-333333333333", recipe.clone(), OTHER),
        ]}),
    )
    .answer(200, json!({ "rev": 4 }));
    let mut here = Choosing {
        inner: Here {
            game: map(&[("fov", "90")]),
            minutes: 5,
            ..Here::default()
        },
        parts: round::Parts {
            settings: false,
            installs: false,
            worlds: false,
        },
        recipes: std::collections::BTreeMap::from([(
            LOCAL.to_owned(),
            installs::Recipe::from_value(&recipe).unwrap(),
        )]),
        made: 0,
    };
    let report = round::round(&fake.client(), "t", &me(), dir.path(), &mut here)
        .await
        .unwrap();
    assert_eq!(report.taken, 0);
    assert_eq!(here.made, 0);
    assert!(here.inner.taken.is_empty());
    assert_eq!(
        fake.asked()[1].2.as_ref().unwrap()["changes"],
        json!([{ "kind": "play", "key": format!("2026-11-17/{ME}"), "value": 5 }])
    );
    // Nothing of the installations was kept, so turning them on later
    // starts from what is here then.
    assert!(!dir.path().join("installs.json").exists());
}

/// This device makes what another device's recipe asks for.
#[derive(Default)]
struct Making {
    inner: Here,
    recipes: std::collections::BTreeMap<String, installs::Recipe>,
}

impl round::Local for Making {
    fn game_values(&self) -> std::collections::BTreeMap<String, String> {
        self.inner.game_values()
    }
    fn take_game_values(&mut self, values: &std::collections::BTreeMap<String, String>) -> usize {
        self.inner.take_game_values(values)
    }
    fn recipes(&self) -> std::collections::BTreeMap<String, installs::Recipe> {
        self.recipes.clone()
    }
    fn make_install(&mut self, recipe: &installs::Recipe) -> Option<String> {
        let id = "44444444-4444-4444-8444-444444444444".to_owned();
        let mut made = recipe.clone();
        made.items.clear();
        self.recipes.insert(id.clone(), made);
        Some(id)
    }
    fn played_here(&self) -> (chrono::NaiveDate, u64) {
        self.inner.played_here()
    }
    fn played_elsewhere(&mut self, day: chrono::NaiveDate, minutes: u64) {
        self.inner.played_elsewhere(day, minutes);
    }
}

#[tokio::test]
async fn an_installation_made_here_remembers_the_device_it_came_from() {
    let dir = tempfile::tempdir().unwrap();
    let fake = Fake::default();
    let key = "33333333-3333-4333-8333-333333333333";
    fake.answer(
        200,
        json!({ "rev": 3, "full": true, "more": false, "items": [
            written(2, "install", key, json!({ "name": "S", "version": "1.21.1", "loader": null,
                "items": [{ "project": "sodium", "version": "v1" }] }), OTHER),
        ]}),
    );
    let mut here = Making::default();
    let report = round::round(&fake.client(), "t", &me(), dir.path(), &mut here)
        .await
        .unwrap();
    assert_eq!(report.made, 1);
    let links = installs::Links::load(dir.path());
    let local = "44444444-4444-4444-8444-444444444444";
    assert_eq!(links.keys.get(key).map(String::as_str), Some(local));
    assert_eq!(links.from.get(local).map(String::as_str), Some(OTHER));
    // Nothing is sent back while its mods are still on their way.
    assert_eq!(report.sent, 0);
}

#[tokio::test]
async fn round_retries_pull_merge_push_on_stale_rev_and_reports_open_worlds() {
    let dir = tempfile::tempdir().unwrap();
    let fake = Fake::default();
    // Attempt 1: pull rev 1, push with baseRev=1 gets 409 stale_rev (rev 2).
    // Attempt 2: pull rev 2 (brings another device's guiScale + open world lock),
    // merges without clobbering, and pushes with baseRev=2 -> rev 3.
    fake.answer(
        200,
        json!({ "rev": 1, "full": false, "more": false, "items": [] }),
    )
    .answer(409, json!({ "error": "stale_rev", "rev": 2 }))
    .answer(
        200,
        json!({
            "rev": 2,
            "full": false,
            "more": false,
            "items": [written(2, "setting", "game/guiScale", json!("4"), OTHER)],
            "open": [{ "world": "w1", "device": OTHER, "name": "Honor 200", "since": 100 }],
        }),
    )
    .answer(200, json!({ "rev": 3 }));

    let mut here = Here {
        game: map(&[("fov", "95")]),
        ..Here::default()
    };
    let report = round::round(&fake.client(), "t", &me(), dir.path(), &mut here)
        .await
        .unwrap();
    assert_eq!(report.taken, 1);
    assert_eq!(report.sent, 1);
    assert_eq!(report.open.get("w1").map(String::as_str), Some("Honor 200"));
    assert_eq!(here.game.get("guiScale").map(String::as_str), Some("4"));
    assert_eq!(here.game.get("fov").map(String::as_str), Some("95"));

    let asked = fake.asked();
    assert_eq!(asked[1].1, "/v1/items?baseRev=1");
    assert_eq!(asked[3].1, "/v1/items?baseRev=2");
    assert_eq!(Mirror::load(dir.path()).rev, 3);
}
