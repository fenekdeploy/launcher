use std::sync::{Arc, Mutex};
use std::time::{Duration as Wait, Instant};

use super::*;
use crate::error::ErrorCode;
use crate::state::dto::{MutationRequest, NetworkStatus, SettingsPatch};
use crate::validation::MemoryPolicy;

/// Records what would be sent and answers from a list, then with 204.
/// Status 0 stands for no connection.
#[derive(Clone, Default)]
struct Fake {
    sent: Arc<Mutex<Vec<(String, Value)>>>,
    answers: Arc<Mutex<Vec<(u16, Value)>>>,
}

impl Fake {
    fn answer(&self, status: u16, body: Value) {
        self.answers.lock().unwrap().push((status, body));
    }

    fn bodies(&self, path: &str) -> Vec<Value> {
        self.sent
            .lock()
            .unwrap()
            .iter()
            .filter(|(p, _)| p == path)
            .map(|(_, body)| body.clone())
            .collect()
    }

    fn count(&self) -> usize {
        self.sent.lock().unwrap().len()
    }
}

impl Transport for Fake {
    fn post<'a>(
        &'a self,
        path: &'a str,
        gzip_json: Vec<u8>,
    ) -> Boxed<'a, Result<(u16, Vec<u8>), String>> {
        Box::pin(async move {
            let mut json = Vec::new();
            std::io::Read::read_to_end(
                &mut flate2::read::GzDecoder::new(&gzip_json[..]),
                &mut json,
            )
            .unwrap();
            self.sent
                .lock()
                .unwrap()
                .push((path.to_owned(), serde_json::from_slice(&json).unwrap()));
            let next = {
                let mut answers = self.answers.lock().unwrap();
                (!answers.is_empty()).then(|| answers.remove(0))
            };
            match next {
                Some((0, _)) => Err("connect".to_owned()),
                Some((status, body)) => Ok((status, serde_json::to_vec(&body).unwrap())),
                None => Ok((204, Vec::new())),
            }
        })
    }
}

/// The tests' time.
#[derive(Clone)]
struct Clock(Arc<Mutex<DateTime<Utc>>>);

impl Clock {
    fn set(&self, at: &str) {
        *self.0.lock().unwrap() = at.parse().unwrap();
    }

    fn advance(&self, minutes: i64) {
        *self.0.lock().unwrap() += chrono::Duration::minutes(minutes);
    }
}

/// A launcher on Thursday 2026-10-22 (ISO week 43), 16 GiB of memory.
fn setup() -> (tempfile::TempDir, AppState, Arc<Stats>, Fake, Clock) {
    let dir = tempfile::tempdir().unwrap();
    let root = DataRoot::new(dir.path().join("data")).unwrap();
    let state = AppState::initialize(
        Ok(root),
        "1.4.0",
        MemoryPolicy::from_physical_bytes(16 * 1024 * 1024 * 1024),
        Box::new(crate::state::NoopSink),
    );
    let fake = Fake::default();
    let clock = Clock(Arc::new(Mutex::new(
        "2026-10-22T12:00:00Z".parse().unwrap(),
    )));
    let time = clock.clone();
    let stats = Arc::new(Stats::with_clock(
        Box::new(fake.clone()),
        Box::new(move || *time.0.lock().unwrap()),
    ));
    // Light work: the tests do not wait for 20 bits.
    stats.edit(&state.data_root().unwrap(), |saved| {
        saved.bits = Some(8);
        (true, ())
    });
    (dir, state, stats, fake, clock)
}

fn set(state: &AppState, patch: SettingsPatch) {
    state
        .set_app_settings(MutationRequest {
            request_id: uuid::Uuid::new_v4().to_string(),
            payload: patch,
        })
        .unwrap();
}

/// The file as it is on disk.
fn on_disk(state: &AppState) -> Saved {
    read(&state_file(&state.data_root().unwrap()))
}

fn total(state: &AppState, day: &str, ad: &str) -> AdCounts {
    on_disk(state)
        .days
        .get(day)
        .and_then(|d| d.total.get(ad))
        .cloned()
        .unwrap_or_default()
}

fn worked(body: &Value, bits: u32) -> bool {
    let text = |key: &str| body[key].as_str().unwrap().to_owned();
    let digest = Sha256::digest(
        format!(
            "stats.lapi.sh|{}|{}|{}",
            text("batch"),
            text("day"),
            text("nonce")
        )
        .as_bytes(),
    );
    zeros(&digest) >= bits
}

#[tokio::test]
async fn a_new_launcher_counts_once_a_day_with_the_flags_of_its_first_times() {
    let (_dir, state, stats, fake, clock) = setup();
    stats.init(&state);
    stats.send(&state).await;
    let pings = fake.bodies("/v1/ping");
    assert_eq!(pings.len(), 1);
    assert_eq!(pings[0]["first"], json!(["day", "week", "month", "ever"]));
    assert_eq!(pings[0]["cohort"], "2026-W43");
    assert_eq!(pings[0]["day"], "2026-10-22");
    assert_eq!(pings[0]["schema"], 1);
    assert!(worked(&pings[0], 8));

    // The same day again: nothing.
    clock.advance(180);
    stats.send(&state).await;
    assert_eq!(fake.bodies("/v1/ping").len(), 1);

    for (at, first) in [
        ("2026-10-23T09:00:00Z", json!(["day"])),
        // Monday: a new week.
        ("2026-10-26T09:00:00Z", json!(["day", "week"])),
        // Sunday of that week, and a new month.
        ("2026-11-01T09:00:00Z", json!(["day", "month"])),
        ("2026-11-09T09:00:00Z", json!(["day", "week"])),
    ] {
        clock.set(at);
        stats.send(&state).await;
        let ping = fake.bodies("/v1/ping").pop().unwrap();
        assert_eq!(ping["first"], first, "{at}");
        assert_eq!(ping["day"], &at[..10]);
        // The install week stays the same: it gives the retention.
        assert_eq!(ping["cohort"], "2026-W43");
    }
    assert_eq!(fake.bodies("/v1/ping").len(), 5);

    // A clock set back past midnight sends no day, week or month again.
    clock.set("2026-11-08T23:00:00Z");
    stats.send(&state).await;
    assert_eq!(fake.bodies("/v1/ping").len(), 5);
    clock.set("2026-11-10T09:00:00Z");
    stats.send(&state).await;
    let ping = fake.bodies("/v1/ping").pop().unwrap();
    assert_eq!(ping["first"], json!(["day"]));
    assert_eq!(fake.bodies("/v1/ping").len(), 6);
}

#[tokio::test]
async fn a_launcher_that_ran_before_is_old_and_never_new() {
    let (_dir, state, stats, fake, _clock) = setup();
    state
        .edit_settings(|s| s.last_version = Some("1.3.0".into()))
        .unwrap();
    stats.init(&state);
    stats.send(&state).await;
    let ping = &fake.bodies("/v1/ping")[0];
    assert_eq!(ping["first"], json!(["day", "week", "month"]));
    assert_eq!(ping["cohort"], "old");
    // A second start does not change the week.
    stats.init(&state);
    assert_eq!(on_disk(&state).cohort.as_deref(), Some("old"));
}

#[tokio::test]
async fn a_ping_says_nothing_that_names_the_computer_or_the_player() {
    let (dir, state, stats, fake, clock) = setup();
    stats.init(&state);
    stats.send(&state).await;
    let ping = fake.bodies("/v1/ping").pop().unwrap();
    let mut keys: Vec<&str> = ping
        .as_object()
        .unwrap()
        .keys()
        .map(String::as_str)
        .collect();
    keys.sort_unstable();
    assert_eq!(
        keys,
        [
            "accounts",
            "arch",
            "batch",
            "bundle",
            "channel",
            "cohort",
            "cores",
            "day",
            "first",
            "launcher",
            "nonce",
            "os",
            "osVersion",
            "ram",
            "schema",
            "system",
            "tz",
            "ui",
        ]
    );
    assert_eq!(ping["launcher"], "1.4.0");
    assert_eq!(ping["channel"], "stable");
    assert_eq!(ping["ui"], "en");
    assert_eq!(ping["ram"], "16-32");
    assert_eq!(ping["accounts"], json!([]));
    assert_eq!(ping["os"], system::os(std::env::consts::OS));

    // A player name never goes, only that there is such a profile.
    state
        .update_accounts_file(Box::new(|accounts| {
            accounts
                .notoken_profiles
                .push(crate::storage::models::NoTokenRecord {
                    id: uuid::Uuid::new_v4().to_string(),
                    name: "Steve_Secret".into(),
                });
        }))
        .unwrap();
    clock.set("2026-10-23T09:00:00Z");
    stats.send(&state).await;
    let ping = fake.bodies("/v1/ping").pop().unwrap();
    assert_eq!(ping["accounts"], json!(["notoken"]));
    let text = ping.to_string();
    assert!(!text.contains("Steve_Secret"));
    assert!(!text.contains(&*dir.path().to_string_lossy()));
}

#[tokio::test]
async fn ad_counts_go_in_hourly_batches() {
    let (_dir, state, stats, fake, clock) = setup();
    stats.init(&state);
    stats.ad_event(&state, "7", AdEvent::Shown);
    // Still in view a minute later: the same impression.
    clock.advance(1);
    stats.ad_event(&state, "7", AdEvent::Shown);
    // Five minutes after it counted: a new one.
    clock.advance(5);
    stats.ad_event(&state, "7", AdEvent::Shown);
    stats.ad_event(&state, "7", AdEvent::Menu);
    stats.ad_event(&state, "7", AdEvent::VersionList);
    stats.ad_event(&state, "7", AdEvent::Play);
    stats.ad_event(&state, "8", AdEvent::Shown);
    stats.ad_event(&state, "8", AdEvent::Copy);
    stats.send(&state).await;
    let batches = fake.bodies("/v1/counts");
    assert_eq!(batches.len(), 1);
    let batch = &batches[0];
    assert!(worked(batch, 8));
    assert_eq!(batch["day"], "2026-10-22");
    assert_eq!(batch["ui"], "en");
    assert_eq!(
        batch["ads"],
        json!([
            { "ad": "7", "shown": 2, "reach": ["day", "ever"], "menu": 1, "versionList": 1, "play": 1 },
            { "ad": "8", "shown": 1, "reach": ["day", "ever"], "copy": 1 },
        ])
    );

    // Counted since: they wait for the hour.
    clock.advance(10);
    stats.ad_event(&state, "7", AdEvent::Shown);
    stats.send(&state).await;
    assert_eq!(fake.bodies("/v1/counts").len(), 1);
    clock.advance(55);
    stats.send(&state).await;
    let batches = fake.bodies("/v1/counts");
    assert_eq!(batches.len(), 2);
    // Seen already today: no reach.
    assert_eq!(batches[1]["ads"], json!([{ "ad": "7", "shown": 1 }]));

    // The next day it reaches this launcher again, but not for the first time.
    clock.set("2026-10-23T09:00:00Z");
    stats.ad_event(&state, "7", AdEvent::Shown);
    stats.send(&state).await;
    let last = fake.bodies("/v1/counts").pop().unwrap();
    assert_eq!(last["day"], "2026-10-23");
    assert_eq!(
        last["ads"],
        json!([{ "ad": "7", "shown": 1, "reach": ["day"] }])
    );
}

#[tokio::test]
async fn where_an_ad_was_seen_goes_with_its_counts() {
    let (_dir, state, stats, fake, clock) = setup();
    stats.init(&state);
    let list = |position| AdSpot {
        surface: AdSurface::List,
        position: Some(position),
    };
    stats.ad_event_at(&state, "7", AdEvent::Shown, Some(list(2)));
    // The same view on the card a moment later is the same impression.
    let card = AdSpot {
        surface: AdSurface::Card,
        position: Some(2),
    };
    stats.ad_event_at(&state, "7", AdEvent::Shown, Some(card));
    stats.ad_event_at(&state, "7", AdEvent::Open, Some(list(2)));
    stats.ad_event_at(&state, "7", AdEvent::Play, Some(card));
    // Only views, openings and Play count by place; past 15 is one place.
    stats.ad_event_at(&state, "7", AdEvent::Copy, Some(card));
    clock.advance(6);
    stats.ad_event_at(&state, "7", AdEvent::Shown, Some(list(40)));
    stats.ad_event_at(
        &state,
        "8",
        AdEvent::Shown,
        Some(AdSpot {
            surface: AdSurface::Tile,
            position: None,
        }),
    );
    stats.send(&state).await;
    let batch = &fake.bodies("/v1/counts")[0];
    assert_eq!(
        batch["ads"],
        json!([
            {
                "ad": "7", "shown": 2, "reach": ["day", "ever"], "copy": 1, "play": 1, "open": 1,
                "surfaces": {
                    "card": { "play": 1 },
                    "list": { "shown": 2, "open": 1 },
                },
                "positions": {
                    "16+": { "shown": 1 },
                    "2": { "shown": 1, "open": 1, "play": 1 },
                },
            },
            { "ad": "8", "shown": 1, "reach": ["day", "ever"], "surfaces": { "tile": { "shown": 1 } } },
        ])
    );
}

#[tokio::test]
async fn an_ads_day_stays_within_the_limits() {
    let (_dir, state, stats, _fake, _clock) = setup();
    for _ in 0..400 {
        stats.count(&state, "7", &Change::Event(AdEvent::Shown));
        stats.count(&state, "7", &Change::Event(AdEvent::Report));
        stats.count(&state, "7", &Change::Event(AdEvent::Play));
        stats.count(&state, "7", &Change::Refused("full"));
        stats.count(&state, "7", &Change::Played(100));
    }
    for n in 0..30 {
        stats.count(&state, "7", &Change::Started(&format!("1.21.{n}")));
    }
    let counted = total(&state, "2026-10-22", "7");
    assert_eq!(counted.shown, MAX_SHOWN);
    assert_eq!(counted.report, MAX_CLICKS);
    assert_eq!(counted.play, MAX_PLAYS);
    assert_eq!(counted.refused["full"], MAX_PLAYS);
    assert_eq!(counted.minutes, MAX_MINUTES);
    assert_eq!(counted.played, MAX_PLAYS);
    assert_eq!(counted.started, MAX_PLAYS);
    assert_eq!(counted.picked.len(), MAX_PLAYS as usize);
    // A version that is not one is never counted.
    stats.count(&state, "9", &Change::Started("../../x"));
    let other = total(&state, "2026-10-22", "9");
    assert_eq!((other.started, other.picked.len()), (1, 0));
}

#[tokio::test]
async fn play_again_a_day_and_a_week_later_counts_once_each() {
    let (_dir, state, stats, _fake, clock) = setup();
    let back = |state: &AppState, day: &str| total(state, day, "7").back;
    stats.ad_event(&state, "7", AdEvent::Play);
    stats.ad_event(&state, "7", AdEvent::Play);
    assert!(back(&state, "2026-10-22").is_empty());
    clock.set("2026-10-23T10:00:00Z");
    stats.ad_event(&state, "7", AdEvent::Play);
    assert_eq!(back(&state, "2026-10-23"), ["day"]);
    clock.set("2026-10-24T10:00:00Z");
    stats.ad_event(&state, "7", AdEvent::Play);
    assert!(back(&state, "2026-10-24").is_empty());
    clock.set("2026-10-30T10:00:00Z");
    stats.ad_event(&state, "7", AdEvent::Play);
    assert_eq!(back(&state, "2026-10-30"), ["week"]);
    clock.set("2026-11-06T10:00:00Z");
    stats.ad_event(&state, "7", AdEvent::Play);
    assert!(back(&state, "2026-11-06").is_empty());
}

#[tokio::test]
async fn a_run_from_an_ad_counts_its_join_refusal_and_minutes() {
    let (_dir, state, stats, _fake, _clock) = setup();
    let connect = "[12:00:01] [Render thread/INFO]: Connecting to play.example.net, 25565";
    let minutes = |m: u64| Wait::from_secs(m * 60);
    let t0 = Instant::now();

    // In through the chat, 25 minutes.
    let run = stats.ad_run("7");
    run.started(&state, "1.21.4");
    run.line_at(&state, connect, t0);
    run.line_at(
        &state,
        "[Render thread/INFO]: [System] [CHAT] Welcome",
        t0 + minutes(1),
    );
    run.line_at(
        &state,
        "[Render thread/INFO]: [System] [CHAT] Hi again",
        t0 + minutes(2),
    );
    run.ended_at(&state, t0 + minutes(25));
    run.ended_at(&state, t0 + minutes(90));
    let counted = total(&state, "2026-10-22", "7");
    assert_eq!(
        (
            counted.started,
            counted.joined,
            counted.minutes,
            counted.played
        ),
        (1, 1, 25, 1)
    );
    assert_eq!(counted.picked["1.21.4"], 1);

    // Turned away for its version: a refusal, no join, no minutes.
    let run = stats.ad_run("7");
    run.line_at(&state, connect, t0);
    run.line_at(
        &state,
        "[Render thread/WARN]: Client disconnected with reason: Outdated client! Please use 1.21.4",
        t0 + Wait::from_secs(2),
    );
    run.ended_at(&state, t0 + minutes(10));
    let counted = total(&state, "2026-10-22", "7");
    assert_eq!(counted.refused, BTreeMap::from([("version".to_owned(), 1)]));
    assert_eq!((counted.joined, counted.minutes), (1, 25));

    // Turned away, then in on the second try: the refusal and the join both count,
    // the minutes from the second try. Another server after it is no join.
    let again = |second: &str, day: &str| {
        let run = stats.ad_run(day);
        run.line_at(&state, connect, t0);
        run.line_at(
            &state,
            "[Render thread/WARN]: Client disconnected with reason: The server is full!",
            t0 + minutes(1),
        );
        run.line_at(&state, second, t0 + minutes(5));
        run.line_at(
            &state,
            "[Render thread/INFO]: [System] [CHAT] Welcome",
            t0 + minutes(6),
        );
        run.ended_at(&state, t0 + minutes(20));
        let counted = total(&state, "2026-10-22", day);
        (counted.refused["full"], counted.joined, counted.minutes)
    };
    assert_eq!(again(connect, "8"), (1, 1, 15));
    let other = "[12:05:01] [Render thread/INFO]: Connecting to other.example.net, 25565";
    assert_eq!(again(other, "9"), (1, 0, 0));

    // Quiet, but two minutes without a refusal: in, 4 minutes, not played.
    let run = stats.ad_run("7");
    run.line_at(&state, connect, t0);
    run.line_at(
        &state,
        "[Render thread/INFO]: Loaded 12 advancements",
        t0 + minutes(3),
    );
    run.ended_at(&state, t0 + minutes(4));
    let counted = total(&state, "2026-10-22", "7");
    assert_eq!(
        (counted.joined, counted.minutes, counted.played),
        (2, 29, 1)
    );

    // Kicked after 12 minutes, the game kept open: the time ends there.
    let run = stats.ad_run("7");
    run.line_at(&state, connect, t0);
    run.line_at(
        &state,
        "[Render thread/INFO]: [CHAT] Hello",
        t0 + minutes(1),
    );
    run.line_at(
        &state,
        "[Render thread/WARN]: Client disconnected with reason: Kicked for spamming",
        t0 + minutes(12),
    );
    run.ended_at(&state, t0 + minutes(60));
    let counted = total(&state, "2026-10-22", "7");
    assert_eq!(
        (counted.joined, counted.minutes, counted.played),
        (3, 41, 2)
    );
    assert_eq!(counted.refused.values().sum::<u32>(), 1);

    // Closed at the menu, never connected: nothing.
    let run = stats.ad_run("7");
    run.ended_at(&state, t0 + minutes(30));
    let counted = total(&state, "2026-10-22", "7");
    assert_eq!((counted.joined, counted.minutes), (3, 41));
}

#[tokio::test]
async fn turning_off_stops_sending_and_erases_but_keeps_the_dates() {
    let (_dir, state, stats, fake, clock) = setup();
    stats.init(&state);
    stats.send(&state).await;
    stats.ad_event(&state, "7", AdEvent::Shown);
    stats.ad_event(&state, "7", AdEvent::Play);
    stats.seal(&state);
    assert_eq!(on_disk(&state).batches.len(), 1);

    set(
        &state,
        SettingsPatch {
            stats: Some(false),
            ..SettingsPatch::default()
        },
    );
    stats.forget(&state);
    let saved = on_disk(&state);
    assert!(saved.batches.is_empty() && saved.pings.is_empty());
    assert!(saved.days.is_empty() && saved.seen.is_empty() && saved.played.is_empty());
    assert!(saved.last_ping.is_none() && saved.last_counts.is_none());
    assert_eq!(saved.cohort.as_deref(), Some("2026-W43"));
    assert_eq!(saved.sent_day.as_deref(), Some("2026-10-22"));
    assert!(saved.ever_sent);

    // Off: nothing is counted or sent.
    let before = fake.count();
    clock.set("2026-10-23T09:00:00Z");
    stats.ad_event(&state, "7", AdEvent::Shown);
    stats.send(&state).await;
    assert_eq!(fake.count(), before);
    assert!(on_disk(&state).days.is_empty());
    assert_eq!(stats.sent(&state).next, None);

    // On again: not a new install.
    set(
        &state,
        SettingsPatch {
            stats: Some(true),
            ..SettingsPatch::default()
        },
    );
    stats.send(&state).await;
    let ping = fake.bodies("/v1/ping").pop().unwrap();
    assert_eq!(ping["first"], json!(["day"]));
}

#[tokio::test]
async fn more_work_is_done_when_the_service_asks_for_it() {
    let (_dir, state, stats, fake, _clock) = setup();
    stats.init(&state);
    fake.answer(422, json!({ "error": "work", "bits": 12 }));
    stats.send(&state).await;
    let pings = fake.bodies("/v1/ping");
    assert_eq!(pings.len(), 2);
    assert_eq!(pings[0]["batch"], pings[1]["batch"]);
    assert!(worked(&pings[1], 12));
    let saved = on_disk(&state);
    assert_eq!(saved.bits, Some(12));
    assert_eq!(saved.sent_day.as_deref(), Some("2026-10-22"));

    // More than this launcher does: it waits, it does not drop.
    stats.ad_event(&state, "7", AdEvent::Shown);
    stats.seal(&state);
    fake.answer(422, json!({ "error": "work", "bits": 40 }));
    stats.send(&state).await;
    assert_eq!(on_disk(&state).batches.len(), 1);
}

#[tokio::test]
async fn refusals_are_dropped_and_failures_wait_with_their_batch_and_work() {
    let (_dir, state, stats, fake, _clock) = setup();
    stats.init(&state);
    stats.ad_event(&state, "7", AdEvent::Shown);
    // The service is down: the pass stops at the ping.
    fake.answer(503, json!({ "error": "unavailable" }));
    stats.send(&state).await;
    assert_eq!(fake.count(), 1);
    let first = fake.bodies("/v1/ping")[0].clone();
    // No connection: the same again.
    fake.answer(0, Value::Null);
    stats.send(&state).await;
    // The counts come back as made up for an unknown day: dropped.
    fake.answer(204, Value::Null);
    fake.answer(422, json!({ "error": "day" }));
    stats.send(&state).await;
    let pings = fake.bodies("/v1/ping");
    assert_eq!(pings.len(), 3);
    for ping in &pings {
        assert_eq!(ping["batch"], first["batch"]);
        assert_eq!(ping["nonce"], first["nonce"]);
    }
    assert_eq!(fake.bodies("/v1/counts").len(), 1);
    let saved = on_disk(&state);
    assert!(saved.batches.is_empty() && saved.pings.is_empty());
    assert!(saved.last_counts.is_none(), "a refused batch was not sent");
    assert_eq!(saved.last_ping.as_ref(), Some(&pings[2]));
}

#[tokio::test]
async fn what_the_service_no_longer_takes_is_dropped() {
    let (_dir, state, stats, fake, clock) = setup();
    stats.init(&state);
    stats.ad_event(&state, "7", AdEvent::Shown);
    stats.seal(&state);
    // Eight days offline.
    clock.set("2026-10-30T12:00:00Z");
    stats.send(&state).await;
    assert!(fake.bodies("/v1/counts").is_empty());
    let pings = fake.bodies("/v1/ping");
    assert_eq!(pings.len(), 1);
    assert_eq!(pings[0]["day"], "2026-10-30");
    assert!(on_disk(&state).batches.is_empty());
}

#[tokio::test]
async fn what_is_sent_shows_the_last_ones_as_they_went() {
    let (_dir, state, stats, fake, _clock) = setup();
    stats.init(&state);
    let before = stats.sent(&state);
    assert_eq!((before.ping.as_ref(), before.counts.as_ref()), (None, None));
    let next = before.next.unwrap();
    assert_eq!(next["first"], json!(["day", "week", "month", "ever"]));
    assert!(next.get("nonce").is_none());

    stats.ad_event(&state, "7", AdEvent::Shown);
    stats.send(&state).await;
    let after = stats.sent(&state);
    assert_eq!(after.ping, fake.bodies("/v1/ping").pop());
    assert_eq!(after.counts, fake.bodies("/v1/counts").pop());
    assert_eq!((after.next, after.waiting), (None, 0));
}

#[tokio::test]
async fn only_ad_numbers_count() {
    let (_dir, state, stats, _fake, _clock) = setup();
    for id in ["", "0", "07", "../7", "7 ", "-7", "1234567890123", "７"] {
        stats.ad_event(&state, id, AdEvent::Shown);
        stats.count(&state, id, &Change::Joined);
    }
    assert!(on_disk(&state).days.is_empty());
    assert!(ad_id("7") && ad_id("123456789012"));
}

#[test]
fn a_damaged_file_is_read_within_its_limits() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("state.json");
    fs::write(&path, b"{not json").unwrap();
    assert!(read(&path).pings.is_empty());

    let good = |n: usize| Waiting::new("2026-10-22", None).batch + &"x".repeat(n);
    let pings: Vec<Value> = (0..50)
        .map(|_| json!({ "batch": good(0), "day": "2026-10-22" }))
        .chain([
            json!({ "batch": good(1), "day": "2026-10-22" }),
            json!({ "batch": good(0), "day": "yesterday" }),
            json!({ "batch": good(0), "day": "2026-10-22", "work": [99, "1"] }),
            json!({ "batch": good(0), "day": "2026-10-22", "counts": "x" }),
        ])
        .collect();
    let seen: serde_json::Map<String, Value> = (1..5000)
        .map(|n| (n.to_string(), json!("2026-10-22")))
        .chain([("../x".to_owned(), json!("2026-10-22"))])
        .collect();
    fs::write(
        &path,
        serde_json::to_vec(&json!({
            "cohort": "W43; DROP TABLE",
            "sentDay": "not a day",
            "bits": 200,
            "pings": pings,
            "seen": seen,
            "days": { "x": {}, "2026-10-22": {
                "open": { "../7": { "shown": 3 } },
                "serversOpen": { "7": { "play": 1, "funnel": {
                    "pack_play": 900, "from_qr": 2, "<b>": 1, "play.example.net": 4, "pack_asked": 0,
                } } },
            } },
        }))
        .unwrap(),
    )
    .unwrap();
    let saved = read(&path);
    assert_eq!(saved.pings.len(), 4);
    assert_eq!(saved.seen.len(), MAX_REMEMBERED);
    assert!(!saved.seen.contains_key("../x"));
    assert_eq!(saved.cohort.as_deref(), Some("old"));
    assert_eq!((saved.sent_day, saved.bits), (None, None));
    assert_eq!(saved.days.len(), 1);
    assert!(saved.days["2026-10-22"].open.is_empty());
    // A server's join with its pack: only the list's words, each within its day's most.
    let funnel = &saved.days["2026-10-22"].servers_open["7"].funnel;
    let words: Vec<(&str, u32)> = funnel.iter().map(|(w, n)| (w.as_str(), *n)).collect();
    assert_eq!(words, vec![("from_qr", 2), ("pack_play", MAX_PLAYS)]);
}

#[test]
fn answers_are_read_by_their_status() {
    assert_eq!(answer(204, b""), Answer::Taken);
    assert_eq!(
        answer(422, br#"{"error":"work","bits":22}"#),
        Answer::Work(22)
    );
    assert_eq!(answer(422, br#"{"error":"work"}"#), Answer::Work(u32::MAX));
    assert_eq!(answer(422, br#"{"error":"day"}"#), Answer::Refused);
    assert_eq!(answer(422, b"<html>"), Answer::Refused);
    assert_eq!(answer(413, b""), Answer::Refused);
    for status in [403, 404, 429, 500, 503] {
        assert_eq!(answer(status, b""), Answer::Later, "{status}");
    }
}

#[test]
fn only_the_statistics_service_is_asked() {
    let ok = |url: &str| crate::net::SourcePolicy::Stats.allows(&url::Url::parse(url).unwrap());
    assert!(ok("https://stats.lapi.sh/v1/ping"));
    assert!(!ok("http://stats.lapi.sh/v1/ping"));
    assert!(!ok("https://stats.lapi.sh.evil.example/v1/ping"));
    assert!(!ok("https://crash.lapi.sh/v1/stats"));
    assert!(!crate::net::SourcePolicy::Stats.mirrored());
}

fn fabric_run(stats: &Stats, minutes: u32, ending: Ending) {
    stats.note(&Note::Started {
        version: "1.21.4",
        loader: Some("fabric"),
    });
    stats.note(&Note::Ended {
        version: "1.21.4",
        loader: Some("fabric"),
        ending,
        minutes,
    });
}

/// The counts batches that went, by what they carry.
fn sent_with(fake: &Fake, key: &str) -> Vec<Value> {
    fake.bodies("/v1/counts")
        .into_iter()
        .filter(|b| b.get(key).is_some())
        .collect()
}

#[tokio::test]
async fn own_use_goes_in_batches_of_its_own() {
    let (_dir, state, stats, fake, clock) = setup();
    stats.init(&state);
    stats.ad_event(&state, "7", AdEvent::Shown);
    fabric_run(&stats, 25, Ending::Crash);
    stats.note(&Note::Started {
        version: "../../etc/passwd",
        loader: Some("rift"),
    });
    stats.note(&Note::Installed { repair: false });
    stats.note(&Note::Installed { repair: true });
    stats.note(&Note::InstallFailed { step: "files" });
    stats.note(&Note::Error {
        section: Section::Install,
        code: ErrorCode::NetworkError,
    });
    stats.note(&Note::Error {
        section: Section::Account,
        code: ErrorCode::NoTokenUnavailable,
    });
    for source in [
        FileSource::Mirror,
        FileSource::Mirror,
        FileSource::Origin,
        FileSource::Cache,
        FileSource::Public,
    ] {
        stats.note(&Note::File { source });
    }
    stats.seal(&state);
    stats.send(&state).await;

    let ads = sent_with(&fake, "ads");
    assert_eq!(ads.len(), 1);
    assert!(ads[0].get("usage").is_none() && ads[0].get("newcomer").is_none());
    let usage = sent_with(&fake, "usage");
    assert_eq!(usage.len(), 1);
    assert!(usage[0].get("ads").is_none());
    assert_eq!(usage[0]["day"], "2026-10-22");
    assert!(worked(&usage[0], 8));
    assert_eq!(
        usage[0]["usage"],
        json!({
            "runs": {
                "1.21.4/fabric": { "started": 1, "crashed": 1, "minutes": 25 },
                "other/other": { "started": 1 },
            },
            "ended": { "crash": 1 },
            "length": { "10-30": 1 },
            "installed": { "install": 1, "repair": 1 },
            "failed": { "files": 1 },
            "files": { "cache": 1, "mirror": 2, "origin": 1, "public": 1 },
            "errors": { "account/NOTOKEN_UNAVAILABLE": 1, "install/NETWORK_ERROR": 1 },
        })
    );
    let newcomer = sent_with(&fake, "newcomer");
    assert_eq!(newcomer.len(), 1);
    assert_eq!(
        newcomer[0]["newcomer"],
        json!({
            "cohort": "2026-W43",
            "steps": ["install", "launch", "played"],
            "os": system::os(std::env::consts::OS),
        })
    );
    // Nothing that names anything: only the service's words.
    let text = usage[0].to_string();
    assert!(!text.contains("passwd") && !text.contains("rift"), "{text}");

    // Each step counts once ever; the next batch has the new ones only.
    fabric_run(&stats, 3, Ending::Exit);
    // A launcher from a short link's file names it beside its steps.
    state
        .edit_settings(|s| {
            s.onboarding.welcome_done = true;
            s.link_code = Some("tt2".to_owned());
        })
        .unwrap();
    // Newcomer steps seal and go out on the very next send without waiting an hour.
    clock.advance(60);
    stats.send(&state).await;
    let newcomer = sent_with(&fake, "newcomer");
    assert_eq!(newcomer.len(), 2);
    assert_eq!(newcomer[1]["newcomer"]["steps"], json!(["welcome"]));
    assert_eq!(newcomer[1]["newcomer"]["link"], "tt2");
    assert_eq!(
        newcomer[1]["newcomer"]["os"],
        system::os(std::env::consts::OS)
    );
    let view = stats.sent(&state);
    assert_eq!(
        view.newcomer.unwrap()["newcomer"]["steps"],
        json!(["welcome"])
    );
    // Usage counts wait for the hourly seal or exit.
    stats.seal(&state);
    stats.send(&state).await;
    let view = stats.sent(&state);
    assert_eq!(view.usage.unwrap()["usage"]["ended"], json!({ "exit": 1 }));
    assert_eq!(
        view.today.unwrap()["runs"]["1.21.4/fabric"],
        json!({ "started": 2, "crashed": 1, "minutes": 28 })
    );
}

#[tokio::test]
async fn own_use_stays_within_a_days_limits() {
    let (_dir, state, stats, fake, clock) = setup();
    stats.init(&state);
    for _ in 0..(usage::MAX_RUNS + 20) {
        fabric_run(&stats, 0, Ending::Exit);
    }
    for i in 0..(usage::MAX_RUN_KEYS + 5) {
        stats.note(&Note::Started {
            version: &format!("1.{i}"),
            loader: None,
        });
    }
    stats.seal(&state);
    // A second pass the same day adds nothing past the limits.
    clock.advance(90);
    fabric_run(&stats, 0, Ending::Exit);
    stats.seal(&state);
    stats.send(&state).await;
    let mut day = Usage::default();
    for body in sent_with(&fake, "usage") {
        let usage: Usage = serde_json::from_value(body["usage"].clone()).unwrap();
        day.add(&usage);
    }
    assert_eq!(day.runs["1.21.4/fabric"].started, usage::MAX_RUNS);
    assert_eq!(day.ended["exit"], usage::MAX_RUNS);
    assert_eq!(day.runs.len(), usage::MAX_RUN_KEYS);
    // A new day starts again.
    clock.set("2026-10-23T09:00:00Z");
    fabric_run(&stats, 0, Ending::Exit);
    stats.seal(&state);
    stats.send(&state).await;
    let last = sent_with(&fake, "usage").pop().unwrap();
    assert_eq!(last["day"], "2026-10-23");
    assert_eq!(last["usage"]["runs"]["1.21.4/fabric"]["started"], 1);
}

#[tokio::test]
async fn own_use_counted_while_off_or_after_forget_never_goes() {
    let (_dir, state, stats, fake, _clock) = setup();
    stats.init(&state);
    set(
        &state,
        SettingsPatch {
            stats: Some(false),
            ..SettingsPatch::default()
        },
    );
    // The downloads count without the settings at hand; off, they go.
    fabric_run(&stats, 30, Ending::Exit);
    stats.note(&Note::File {
        source: FileSource::Origin,
    });
    stats.seal(&state);
    stats.send(&state).await;
    assert!(on_disk(&state).usage.is_empty());
    assert!(on_disk(&state).steps.is_empty());

    set(
        &state,
        SettingsPatch {
            stats: Some(true),
            ..SettingsPatch::default()
        },
    );
    fabric_run(&stats, 30, Ending::Exit);
    stats.seal(&state);
    assert_eq!(on_disk(&state).steps, ["launch", "played"]);
    fabric_run(&stats, 30, Ending::Exit);
    stats.forget(&state);
    stats.send(&state).await;
    let saved = on_disk(&state);
    assert!(saved.usage.is_empty() && saved.steps_open.is_empty());
    // Steps once counted stay counted: on again, they are not first again.
    assert_eq!(saved.steps, ["launch", "played"]);
    assert!(sent_with(&fake, "usage").is_empty());
    assert!(sent_with(&fake, "newcomer").is_empty());
}

#[tokio::test]
async fn only_newcomers_count_first_steps() {
    // A launcher that ran before the statistics is no newcomer.
    let (_dir, state, stats, fake, _clock) = setup();
    state
        .edit_settings(|s| s.last_version = Some("1.3.0".into()))
        .unwrap();
    stats.init(&state);
    fabric_run(&stats, 30, Ending::Exit);
    stats.seal(&state);
    stats.send(&state).await;
    assert_eq!(sent_with(&fake, "usage").len(), 1);
    assert!(sent_with(&fake, "newcomer").is_empty());

    // Nor is one five weeks after its install week.
    let (_dir, state, stats, fake, clock) = setup();
    stats.init(&state);
    clock.set("2026-11-30T09:00:00Z");
    fabric_run(&stats, 30, Ending::Exit);
    stats.seal(&state);
    stats.send(&state).await;
    assert!(sent_with(&fake, "newcomer").is_empty());
    assert!(!usage::newcomer(
        Some("2026-W43"),
        "2026-11-23".parse().unwrap()
    ));
    assert!(usage::newcomer(
        Some("2026-W43"),
        "2026-11-22".parse().unwrap()
    ));
    for cohort in [
        None,
        Some("old"),
        Some("2026-W99"),
        Some("W43"),
        Some("2026-W44"),
    ] {
        assert!(
            !usage::newcomer(cohort, "2026-10-22".parse().unwrap()),
            "{cohort:?}"
        );
    }
}

#[test]
fn damaged_own_use_is_read_within_its_words() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("state.json");
    let runs: serde_json::Map<String, Value> = (0..100)
        .map(|i| (format!("1.{i}/vanilla"), json!({ "started": 1 })))
        .chain([
            ("Steve/fabric".to_owned(), json!({ "started": 1 })),
            ("1.21/../x".to_owned(), json!({ "started": 1 })),
            ("1.21.4/fabric".to_owned(), json!({ "started": 9999 })),
        ])
        .collect();
    fs::write(
        &path,
        serde_json::to_vec(&json!({
            "usage": {
                "never": {},
                "2026-10-22": { "open": {
                    "runs": runs,
                    "ended": { "exit": 2, "rm -rf": 3 },
                    "files": { "mirror": u32::MAX },
                    "errors": { "install/NETWORK_ERROR": 1, "install/a b": 1, "x/DISK_FULL": 1 },
                } },
            },
            "steps": ["played", "launch", "launch", "paid"],
            "stepsOpen": ["\u{202E}"],
        }))
        .unwrap(),
    )
    .unwrap();
    let saved = read(&path);
    assert_eq!(saved.usage.len(), 1);
    let open = &saved.usage["2026-10-22"].open;
    assert_eq!(open.runs.len(), usage::MAX_RUN_KEYS);
    assert!(
        open.runs
            .keys()
            .all(|k| k.ends_with("/vanilla") || k == "1.21.4/fabric")
    );
    assert!(
        open.runs
            .get("1.21.4/fabric")
            .is_none_or(|r| r.started == usage::MAX_RUNS)
    );
    assert_eq!(open.ended, BTreeMap::from([("exit".to_owned(), 2)]));
    assert_eq!(open.files["mirror"], usage::MAX_FILES);
    assert_eq!(
        open.errors.keys().collect::<Vec<_>>(),
        ["install/NETWORK_ERROR"]
    );
    assert_eq!(saved.steps, ["launch", "played"]);
    assert!(saved.steps_open.is_empty());
}

#[tokio::test]
async fn stage_three_events_go_with_the_own_use_within_their_words() {
    let (_dir, state, stats, fake, _clock) = setup();
    stats.init(&state);
    let event = |area, word: &str| stats.note(&Note::Event { area, word });
    // A tab and a check's finding count once a day; an update found too.
    for _ in 0..5 {
        event(Area::Tab, "mods");
        event(Area::Check, "missing");
        event(Area::Update, "found");
    }
    event(Area::Tab, "Steve's world");
    event(Area::Tab, "../settings");
    for _ in 0..30 {
        event(Area::Update, "downloaded");
    }
    event(Area::World, "joined");
    event(
        Area::Refusal,
        &usage::refusal_word(crate::tunnel::frame::Refusal::RoomFull),
    );
    event(
        Area::VoiceProblem,
        &crate::voice::call::VoiceProblem::NoMicrophone.word(),
    );
    event(Area::VoiceLength, usage::length(12));
    stats.note(&Note::Catalog {
        kind: "mod",
        source: Some("modrinth"),
    });
    stats.note(&Note::Catalog {
        kind: "mod",
        source: Some("https://evil.example/x.jar"),
    });
    stats.note(&Note::Catalog {
        kind: "<script>",
        source: None,
    });
    for (from, to) in [
        ("0.1.0", "0.1.1"),
        ("0.1.1", "0.1.2"),
        ("0.1.2", "0.1.3"),
        ("0.1.3", "0.1.4"),
        ("C:\\Users\\Steve", "0.1.1"),
    ] {
        stats.note(&Note::UpdatePath { from, to });
    }
    stats.seal(&state);
    stats.send(&state).await;
    let usage = sent_with(&fake, "usage");
    assert_eq!(usage.len(), 1);
    assert!(usage[0].get("ads").is_none());
    assert_eq!(
        usage[0]["usage"]["events"],
        json!({
            "tab:mods": 1,
            "check:missing": 1,
            "update:found": 1,
            "update:downloaded": 10,
            "world:joined": 1,
            "refusal:room_full": 1,
            "voice_problem:no_microphone": 1,
            "voice_length:10-30": 1,
            "catalog:mod/modrinth": 1,
            "catalog:mod/other": 1,
            "catalog:other/other": 1,
            "update_path:0.1.0>0.1.1": 1,
            "update_path:0.1.1>0.1.2": 1,
            "update_path:0.1.2>0.1.3": 1,
        })
    );
    // A second pass the same day adds nothing past the limits.
    event(Area::Tab, "mods");
    event(Area::Update, "found");
    stats.note(&Note::UpdatePath {
        from: "0.1.4",
        to: "0.1.5",
    });
    stats.seal(&state);
    stats.send(&state).await;
    assert_eq!(sent_with(&fake, "usage").len(), 1);
}

#[tokio::test]
async fn crashes_go_with_the_own_use_without_paths() {
    let (_dir, state, stats, fake, _clock) = setup();
    stats.init(&state);
    let crash = |source: &str, kind: &str, loader: Option<&str>, signature: &str| {
        stats.note(&Note::Crash {
            source,
            kind,
            loader,
            version: "0.1.0",
            signature,
        });
    };
    for _ in 0..(usage::MAX_CRASHES + 5) {
        crash("game", "out_of_memory", Some("fabric"), "out_of_memory:");
    }
    crash(
        "game",
        "file_access",
        None,
        "file_access:AccessDeniedException /home/steve/.minecraft/saves/My World",
    );
    crash(
        "launcher",
        "panic",
        None,
        "panic:failed to open C:\\Users\\Steve\\x | rm",
    );
    crash("launcher", "panic", None, "panic:src/state/mod.rs:42");
    crash("server", "panic", None, "x");
    crash("game", "Steve's crash", None, "x");
    for i in 0..(usage::MAX_CRASH_KEYS + 5) {
        crash(
            "game",
            "mod_error",
            Some("forge"),
            &format!("mod_error:modId=m{i}"),
        );
    }
    stats.seal(&state);
    stats.send(&state).await;
    let usage = sent_with(&fake, "usage");
    let crashes = usage[0]["usage"]["crashes"].as_object().unwrap();
    let os = usage::OSES
        .iter()
        .find(|o| **o == std::env::consts::OS)
        .unwrap_or(&"other");
    assert_eq!(
        crashes[&format!("game|out_of_memory|fabric|{os}|0.1.0|out_of_memory:")],
        usage::MAX_CRASHES
    );
    assert!(crashes.contains_key(&format!(
        "game|file_access|vanilla|{os}|0.1.0|file_access:AccessDeniedException <path>"
    )));
    assert!(crashes.contains_key(&format!(
        "launcher|panic|none|{os}|0.1.0|panic:failed to open <path>"
    )));
    assert!(crashes.contains_key(&format!(
        "launcher|panic|none|{os}|0.1.0|panic:src/state/mod.rs:42"
    )));
    assert_eq!(crashes.len(), usage::MAX_CRASH_KEYS);
    for key in crashes.keys() {
        for leak in ["steve", "Steve", "saves", "Users", "server", "rm"] {
            assert!(!key.contains(leak), "{leak} in {key}");
        }
    }
    // A damaged file keeps only keys of this shape.
    let mut day = Usage {
        crashes: BTreeMap::from([
            (format!("game|oom|fabric|{os}|0.1.0|oom:"), 999),
            ("game|oom|fabric|linux|0.1.0|/home/steve".to_owned(), 1),
            ("nick|oom|fabric|linux|0.1.0|x".to_owned(), 1),
            ("game|oom|fabric|linux|0.1.0".to_owned(), 1),
            ("game|oom|fabric|linux|0.1.0|a|b".to_owned(), 1),
        ]),
        ..Usage::default()
    };
    day.bound();
    assert_eq!(
        day.crashes,
        BTreeMap::from([(
            format!("game|oom|fabric|{os}|0.1.0|oom:"),
            usage::MAX_CRASHES
        )])
    );
}

#[test]
fn damaged_events_are_read_within_their_words() {
    let mut day = Usage::default();
    let junk: BTreeMap<String, u32> = (0..300)
        .map(|i| (format!("tab:x{i}"), 1))
        .chain([
            ("tab:mods".to_owned(), 9),
            ("update:found".to_owned(), 7),
            ("voice:started".to_owned(), u32::MAX),
            ("catalog:mod/curseforge".to_owned(), 5),
            ("catalog:mod/../../x".to_owned(), 5),
            ("nicks:Steve".to_owned(), 1),
            ("update_path:0.1.0>0.1.1".to_owned(), 4),
            ("update_path:0.1.1>0.1.2".to_owned(), 1),
            ("update_path:0.1.2>0.1.3".to_owned(), 1),
            ("update_path:0.1.3>0.1.4".to_owned(), 1),
            ("update_path:a b>0.1.4".to_owned(), 1),
        ])
        .collect();
    day.events = junk;
    day.bound();
    let paths = day
        .events
        .keys()
        .filter(|k| k.starts_with("update_path:"))
        .count();
    assert_eq!(paths, usage::MAX_UPDATE_PATHS);
    assert_eq!(day.events["tab:mods"], 1);
    assert_eq!(day.events["update:found"], 1);
    assert_eq!(day.events["voice:started"], 50);
    assert_eq!(day.events["catalog:mod/curseforge"], 5);
    assert_eq!(day.events["update_path:0.1.0>0.1.1"], 1);
    assert!(day.events.len() <= usage::MAX_EVENT_KEYS);
    assert!(
        day.events.keys().all(|k| usage::event_cap(k).is_some()),
        "{:?}",
        day.events
    );
}

#[test]
fn runs_are_keyed_by_version_and_loader_words_only() {
    assert_eq!(usage::run_key("1.21.4", None), "1.21.4/vanilla");
    assert_eq!(
        usage::run_key("24w14a", Some("neoforge")),
        "24w14a/neoforge"
    );
    assert_eq!(usage::run_key("1.20.1", Some("Fabric")), "1.20.1/other");
    for junk in ["", "a/b", "C:\\Users\\x", "1.21 x", "-1", &"9".repeat(40)] {
        assert_eq!(usage::run_key(junk, Some("forge")), "other/forge", "{junk}");
    }
    for (minutes, range) in [
        (0, "0-1"),
        (1, "1-10"),
        (9, "1-10"),
        (10, "10-30"),
        (59, "30-60"),
        (60, "60-180"),
        (179, "60-180"),
        (180, "180+"),
        (u32::MAX, "180+"),
    ] {
        assert_eq!(usage::length(minutes), range, "{minutes}");
    }
}

/// The service takes only its own words (`services/stats/src/model.rs`):
/// the launcher's lists, and every error code, are the same.
#[cfg(dev_tree)]
#[test]
fn the_words_are_the_services() {
    let model = include_str!("../../../services/stats/src/model.rs");
    let list = |name: &str| -> Vec<String> {
        let start = model
            .find(&format!("pub const {name}: [&str; "))
            .unwrap_or_else(|| panic!("{name}"));
        let rest = &model[start..];
        let eq = rest.find('=').unwrap();
        let open = eq + rest[eq..].find('[').unwrap() + 1;
        let close = open + rest[open..].find("];").unwrap();
        let body = &rest[open..close];
        body.split(',')
            .map(|w| w.trim().trim_matches('"').to_owned())
            .filter(|w| !w.is_empty())
            .collect()
    };
    assert_eq!(list("LOADERS"), usage::LOADERS);
    assert_eq!(list("LENGTHS"), usage::LENGTHS);
    assert_eq!(list("INSTALL_STEPS"), usage::INSTALL_STEPS);
    assert_eq!(list("STEPS"), usage::STEPS);
    assert_eq!(list("SECTIONS"), usage::SECTIONS);
    for (name, ours) in [
        ("UPDATES", &usage::UPDATES[..]),
        ("TABS", &usage::TABS[..]),
        ("CATALOG_KINDS", &usage::CATALOG_KINDS[..]),
        ("MOD_SOURCES", &usage::MOD_SOURCES[..]),
        ("PACKS", &usage::PACKS[..]),
        ("CHECKS", &usage::CHECKS[..]),
        ("GAMES", &usage::GAMES[..]),
        ("WORLDS", &usage::WORLDS[..]),
        ("WORLD_REFUSALS", &usage::WORLD_REFUSALS[..]),
        ("VOICE", &usage::VOICE[..]),
        ("VOICE_PROBLEMS", &usage::VOICE_PROBLEMS[..]),
        ("CRASH_SOURCES", &usage::CRASH_SOURCES[..]),
        ("OSES", &usage::OSES[..]),
        ("SERVERS_USED", &usage::SERVERS_USED[..]),
        ("SERVERS", &usage::SERVERS[..]),
        ("SERVER_CATEGORIES", &usage::SERVER_CATEGORIES[..]),
        ("REFUSALS", &usage::SERVER_REFUSALS[..]),
        ("SKINS", &usage::SKINS[..]),
        ("SCREENSHOTS", &usage::SCREENSHOTS[..]),
        ("DUTY", &usage::DUTY[..]),
        ("DUTY_DAYS", &usage::DUTY_DAYS[..]),
        ("WAKE_TIMES", &usage::WAKE_TIMES[..]),
        ("GAMEPAD", &usage::GAMEPAD[..]),
        ("THEMES", &usage::THEMES[..]),
        ("FEED", &usage::FEED[..]),
        ("START_TIMES", &usage::START_TIMES[..]),
        ("DOWNLOAD_SPEEDS", &usage::DOWNLOAD_SPEEDS[..]),
        ("FREE_SPACE", &usage::FREE_SPACE[..]),
        ("PHONE_GPUS", &usage::PHONE_GPUS[..]),
        ("PHONE_RUNS", &usage::PHONE_RUNS[..]),
        ("PHONE_MOD_CRASH_KINDS", &usage::PHONE_MOD_CRASH_KINDS[..]),
        ("PHONE_TITLE_TIMES", &usage::PHONE_TITLE_TIMES[..]),
        ("PHONE_RESOLUTIONS", &usage::PHONE_RESOLUTIONS[..]),
        ("FPS_PERCENTS", &crate::phone_fps::PERCENTS[..]),
        ("FPS_VERSIONS", &crate::phone_fps::VERSIONS[..]),
        ("FPS_GRAPHICS", &crate::phone_fps::GRAPHICS[..]),
        ("FPS_RANGES", &crate::phone_fps::FPS[..]),
        ("FPS_STUTTERS", &crate::phone_fps::STUTTERS[..]),
        ("FPS_HEAT", &crate::phone_fps::HEAT[..]),
        ("FPS_MEMORY", &crate::phone_fps::MEMORY[..]),
        ("FPS_MODS", &crate::phone_fps::MODS[..]),
        ("PC_SYSTEMS", &crate::pc_fps::SYSTEMS[..]),
        ("PC_TIERS", &crate::pc_fps::TIERS[..]),
        ("PC_CARDS", &crate::pc_fps::CARDS[..]),
        ("PC_FPS_RANGES", &crate::pc_fps::FPS[..]),
        ("PC_SMOOTH", &crate::pc_fps::SMOOTH[..]),
        ("PC_DRIVER_MAKERS", &crate::pc_driver::MAKERS[..]),
        ("PC_DRIVER_OUTCOMES", &crate::pc_driver::OUTCOMES[..]),
        ("PHONE_PACES", &usage::PHONE_PACES[..]),
        ("REPORTS", &usage::REPORTS[..]),
        ("MOODS", &usage::MOODS[..]),
        ("MOOD_BLOCKS", &usage::MOOD_BLOCKS[..]),
        ("MOOD_STEPS", &usage::MOOD_STEPS[..]),
        ("CRASH_SEARCHES", &usage::CRASH_SEARCHES[..]),
        ("METADATA_REASONS", &usage::METADATA_REASONS[..]),
        ("JAVA_CHECKS", &usage::JAVA_CHECKS[..]),
        ("LAUNCH_BUSY", &usage::LAUNCH_BUSY[..]),
        ("LAUNCH_FAILS", &usage::LAUNCH_FAILS[..]),
        ("INSTALL_DENIALS", &usage::INSTALL_DENIALS[..]),
        ("UPDATE_FAILS", &usage::UPDATE_FAILS[..]),
        ("LOADER_FAILS", &usage::LOADER_FAILS[..]),
        ("LOADER_STEPS", &usage::LOADER_STEPS[..]),
        ("VERSION_KINDS", &usage::VERSION_KINDS[..]),
        ("TOUCH", &usage::TOUCH[..]),
        ("RESUMES", &usage::RESUMES[..]),
        ("QUIET", &usage::QUIET[..]),
        ("ADVANCEMENTS", &usage::ADVANCEMENTS[..]),
        ("SAVES", &usage::SAVES[..]),
        ("COMPATS", &usage::COMPATS[..]),
        ("FAVS", &usage::FAVS[..]),
        ("ROOM_QUESTS", &usage::ROOM_QUESTS[..]),
        ("MC_FRIENDS", &usage::MC_FRIENDS[..]),
        ("INVITES", &usage::INVITES[..]),
        ("KEYS", &usage::KEYS[..]),
        ("DUPLICATES", &usage::DUPLICATES[..]),
        ("CRASH_CHANGES", &usage::CRASH_CHANGES[..]),
        ("DECK", &usage::DECK[..]),
        ("LINKS", &usage::LINKS[..]),
        ("PARENTAL", &usage::PARENTAL[..]),
        ("DATA_PLACE", &usage::DATA_PLACE[..]),
        ("NICK", &usage::NICK[..]),
        ("WORLD_QUALITY", &usage::WORLD_QUALITY[..]),
        ("WORLD_RTT", &usage::WORLD_RTT[..]),
        ("WORLD_JITTER", &usage::WORLD_JITTER[..]),
        ("WORLD_LOSS", &usage::WORLD_LOSS[..]),
        ("WORLD_LAGS", &usage::WORLD_LAGS[..]),
        ("WORLD_BUSY", &usage::WORLD_BUSY[..]),
    ] {
        assert_eq!(list(name), ours, "{name}");
    }
    // The catalog's categories and the ready themes are the launcher's own.
    let categories: Vec<&str> = crate::monitor::CATEGORIES.iter().map(|(c, _)| *c).collect();
    assert_eq!(categories, usage::SERVER_CATEGORIES);
    let presets: Vec<&str> = crate::appearance::Preset::ALL
        .iter()
        .map(|p| p.name())
        .collect();
    assert_eq!(presets, usage::THEMES[..8]);
    // The areas, their lists and caps, line by line.
    let start = model.find("pub const EVENT_AREAS").unwrap();
    let block = &model[start..start + model[start..].find("];").unwrap()];
    let theirs: Vec<String> = block
        .lines()
        .filter(|l| l.trim_start().starts_with("(\""))
        .map(|l| l.trim().replace("MAX_RUNS", &usage::MAX_RUNS.to_string()))
        .collect();
    let names = [
        ("UPDATES", &usage::UPDATES[..]),
        ("TABS", &usage::TABS[..]),
        ("PACKS", &usage::PACKS[..]),
        ("CHECKS", &usage::CHECKS[..]),
        ("GAMES", &usage::GAMES[..]),
        ("WORLDS", &usage::WORLDS[..]),
        ("WORLD_REFUSALS", &usage::WORLD_REFUSALS[..]),
        ("VOICE", &usage::VOICE[..]),
        ("LENGTHS", &usage::LENGTHS[..]),
        ("VOICE_PROBLEMS", &usage::VOICE_PROBLEMS[..]),
        ("SERVERS_USED", &usage::SERVERS_USED[..]),
        ("SERVERS", &usage::SERVERS[..]),
        ("SERVER_CATEGORIES", &usage::SERVER_CATEGORIES[..]),
        ("REFUSALS", &usage::SERVER_REFUSALS[..]),
        ("SKINS", &usage::SKINS[..]),
        ("SCREENSHOTS", &usage::SCREENSHOTS[..]),
        ("DUTY", &usage::DUTY[..]),
        ("DUTY_DAYS", &usage::DUTY_DAYS[..]),
        ("WAKE_TIMES", &usage::WAKE_TIMES[..]),
        ("GAMEPAD", &usage::GAMEPAD[..]),
        ("THEMES", &usage::THEMES[..]),
        ("FEED", &usage::FEED[..]),
        ("START_TIMES", &usage::START_TIMES[..]),
        ("DOWNLOAD_SPEEDS", &usage::DOWNLOAD_SPEEDS[..]),
        ("FREE_SPACE", &usage::FREE_SPACE[..]),
        ("PHONE_RUNS", &usage::PHONE_RUNS[..]),
        ("PHONE_TITLE_TIMES", &usage::PHONE_TITLE_TIMES[..]),
        ("PHONE_RESOLUTIONS", &usage::PHONE_RESOLUTIONS[..]),
        ("PHONE_PACES", &usage::PHONE_PACES[..]),
        ("REPORTS", &usage::REPORTS[..]),
        ("MOODS", &usage::MOODS[..]),
        ("MOOD_BLOCKS", &usage::MOOD_BLOCKS[..]),
        ("MOOD_STEPS", &usage::MOOD_STEPS[..]),
        ("CRASH_SEARCHES", &usage::CRASH_SEARCHES[..]),
        ("METADATA_REASONS", &usage::METADATA_REASONS[..]),
        ("JAVA_CHECKS", &usage::JAVA_CHECKS[..]),
        ("LAUNCH_BUSY", &usage::LAUNCH_BUSY[..]),
        ("LAUNCH_FAILS", &usage::LAUNCH_FAILS[..]),
        ("INSTALL_DENIALS", &usage::INSTALL_DENIALS[..]),
        ("UPDATE_FAILS", &usage::UPDATE_FAILS[..]),
        ("LOADER_FAILS", &usage::LOADER_FAILS[..]),
        ("LOADER_STEPS", &usage::LOADER_STEPS[..]),
        ("OSES", &usage::OSES[..]),
        ("VERSION_KINDS", &usage::VERSION_KINDS[..]),
        ("TOUCH", &usage::TOUCH[..]),
        ("RESUMES", &usage::RESUMES[..]),
        ("QUIET", &usage::QUIET[..]),
        ("ADVANCEMENTS", &usage::ADVANCEMENTS[..]),
        ("SAVES", &usage::SAVES[..]),
        ("COMPATS", &usage::COMPATS[..]),
        ("FAVS", &usage::FAVS[..]),
        ("ROOM_QUESTS", &usage::ROOM_QUESTS[..]),
        ("MC_FRIENDS", &usage::MC_FRIENDS[..]),
        ("INVITES", &usage::INVITES[..]),
        ("KEYS", &usage::KEYS[..]),
        ("DUPLICATES", &usage::DUPLICATES[..]),
        ("CRASH_CHANGES", &usage::CRASH_CHANGES[..]),
        ("DECK", &usage::DECK[..]),
        ("LINKS", &usage::LINKS[..]),
        ("ROUTES", &usage::ROUTES[..]),
        ("ROUTE_DAYS", &usage::ROUTE_DAYS[..]),
        ("TRANSFERS", &usage::TRANSFERS[..]),
        ("SERVER_PACKS", &usage::SERVER_PACKS[..]),
        ("TRUSTS", &usage::TRUSTS[..]),
        ("SANDBOXES", &usage::SANDBOXES[..]),
        ("PARENTAL", &usage::PARENTAL[..]),
        ("DATA_PLACE", &usage::DATA_PLACE[..]),
        ("NICK", &usage::NICK[..]),
        ("WORLD_QUALITY", &usage::WORLD_QUALITY[..]),
        ("WORLD_RTT", &usage::WORLD_RTT[..]),
        ("WORLD_JITTER", &usage::WORLD_JITTER[..]),
        ("WORLD_LOSS", &usage::WORLD_LOSS[..]),
        ("WORLD_LAGS", &usage::WORLD_LAGS[..]),
        ("WORLD_BUSY", &usage::WORLD_BUSY[..]),
        ("FENEK", &usage::FENEK[..]),
        ("FENEK_ACTS", &usage::FENEK_ACTS[..]),
        ("LOADERS", &usage::LOADERS[..]),
    ];
    let ours: Vec<String> = usage::EVENT_AREAS
        .iter()
        .map(|(area, words, cap)| {
            let name = names.iter().find(|(_, w)| w == words).unwrap().0;
            format!("(\"{area}\", &{name}, {cap}),")
        })
        .collect();
    assert_eq!(theirs, ours);
    // The tabs are the screens of the main window.
    let navigation = include_str!("../../../src/app/navigation.ts");
    let start = navigation.find("export type View =").unwrap();
    let views: Vec<&str> = navigation[start..start + navigation[start..].find(';').unwrap()]
        .lines()
        .filter_map(|l| l.trim().strip_prefix("| '"))
        .filter_map(|l| l.strip_suffix('\''))
        .collect();
    assert_eq!(views, usage::TABS);
    // The refusals and the call's problems are their enums' variants.
    let snake = |name: &str| {
        let mut out = String::new();
        for (i, c) in name.chars().enumerate() {
            if c.is_ascii_uppercase() && i > 0 {
                out.push('_');
            }
            out.push(c.to_ascii_lowercase());
        }
        out
    };
    let variants = |source: &str, head: &str| -> Vec<String> {
        let start = source.find(head).unwrap();
        source[start..start + source[start..].find("\n}").unwrap()]
            .lines()
            .skip(1)
            .map(str::trim)
            .filter(|l| l.ends_with(',') && !l.starts_with("//"))
            .map(|l| snake(l.trim_end_matches(',')))
            .collect()
    };
    assert_eq!(
        variants(include_str!("../tunnel/frame.rs"), "pub enum Refusal {"),
        usage::WORLD_REFUSALS
    );
    assert_eq!(
        variants(include_str!("../voice/call.rs"), "pub enum VoiceProblem {"),
        usage::VOICE_PROBLEMS
    );
    for word in usage::WORLD_REFUSALS {
        let refusal: crate::tunnel::frame::Refusal =
            serde_json::from_value(json!(word.to_uppercase())).unwrap();
        assert_eq!(usage::refusal_word(refusal), word);
    }
    let codes = list("ERRORS");
    let source = include_str!("../error.rs");
    let start = source.find("pub enum ErrorCode {").unwrap();
    let body = &source[start..start + source[start..].find("\n}").unwrap()];
    let variants = body
        .lines()
        .skip(1)
        .map(str::trim)
        .filter(|l| l.ends_with(',') && !l.starts_with("//") && !l.starts_with('#'))
        .count();
    assert_eq!(codes.len(), variants);
    for code in &codes {
        let parsed: ErrorCode = serde_json::from_value(json!(code)).unwrap();
        assert_eq!(&usage::code_name(parsed), code);
    }
    let mut unique = codes.clone();
    unique.sort();
    unique.dedup();
    assert_eq!(unique.len(), codes.len());
    for (ours, name) in [
        (usage::MAX_RUNS, "MAX_RUNS"),
        (usage::MAX_INSTALLS, "MAX_INSTALLS"),
        (usage::MAX_ERRORS, "MAX_ERRORS"),
        (usage::MAX_FILES, "MAX_FILES"),
        (usage::MAX_CATALOG, "MAX_CATALOG"),
        (usage::MAX_CRASHES, "MAX_CRASHES"),
    ] {
        let line = model
            .lines()
            .find(|l| l.starts_with(&format!("pub const {name}: u32 = ")))
            .unwrap();
        let theirs: u32 = line
            .rsplit("= ")
            .next()
            .unwrap()
            .trim_end_matches(';')
            .replace('_', "")
            .parse()
            .unwrap();
        assert_eq!(ours, theirs, "{name}");
    }
    for (ours, name) in [
        (usage::MAX_UPDATE_PATHS, "MAX_UPDATE_PATHS"),
        (usage::MAX_EVENT_KEYS, "MAX_EVENT_KEYS"),
        (usage::MAX_PACK_GAME, "MAX_PACK_GAME"),
        (usage::MAX_CRASH_KEYS, "MAX_CRASH_KEYS"),
        (usage::MAX_SIGNATURE, "MAX_SIGNATURE"),
    ] {
        let line = format!("pub const {name}: usize = {ours};");
        assert!(model.contains(&line), "{name}");
    }
}

#[tokio::test]
async fn the_line_about_the_statistics_shows_again_when_they_widen() {
    let (_dir, state, _stats, _fake, _clock) = setup();
    // Read before stage 2: shown once more.
    state.edit_settings(|s| s.stats_notice_seen = true).unwrap();
    let view = crate::state::dto::SettingsView::new(&state.settings(), true);
    assert!(!view.stats_notice_seen);
    let request = |seen: bool| MutationRequest {
        request_id: uuid::Uuid::new_v4().to_string(),
        payload: SettingsPatch {
            stats_notice_seen: Some(seen),
            ..SettingsPatch::default()
        },
    };
    assert!(
        state
            .set_app_settings(request(true))
            .unwrap()
            .stats_notice_seen
    );
    assert_eq!(state.settings().stats_notice_read, STATS_NOTICE);
    assert!(
        !state
            .set_app_settings(request(false))
            .unwrap()
            .stats_notice_seen
    );
}

#[tokio::test]
async fn stage_four_counts_words_and_ranges_never_what_was_seen() {
    let (_dir, state, stats, fake, _clock) = setup();
    stats.init(&state);
    let event = |area, word: &str| stats.note(&Note::Event { area, word });
    // Flags of the day count once; words outside the lists not at all.
    for _ in 0..4 {
        event(Area::ServersUsed, "listed");
        event(Area::ServerCategory, "skyblock");
        event(Area::Space, usage::space_range(60 * 1024 * 1024 * 1024));
    }
    event(Area::ServerCategory, "play.example.net");
    event(Area::Skin, "Steve");
    event(Area::Theme, "own");
    event(Area::Feed, "video");
    event(Area::Start, usage::start_range(3_400));
    for _ in 0..60 {
        event(Area::Download, "5-20");
    }
    // A run from the catalog counts its way as words, and the server by its
    // number in a batch of its own.
    let run = stats.catalog_run("42");
    let t0 = Instant::now();
    run.started(&state, "1.21.4");
    run.line_at(
        &state,
        "[12:00:01] [Render thread/INFO]: Connecting to play.example.net, 25565",
        t0,
    );
    run.line_at(&state, "[Render thread/INFO]: [System] [CHAT] Welcome", t0);
    run.ended_at(&state, t0 + Wait::from_secs(15 * 60));
    let refused = stats.catalog_run("");
    refused.started(&state, "1.21.4");
    refused.line_at(
        &state,
        "[12:00:01] [Render thread/INFO]: Connecting to play.example.net, 25565",
        t0,
    );
    refused.line_at(
        &state,
        "[Render thread/WARN]: Client disconnected with reason: You are not whitelisted on this server!",
        t0,
    );
    refused.ended_at(&state, t0);
    stats.seal(&state);
    stats.send(&state).await;
    let usage = sent_with(&fake, "usage");
    assert_eq!(usage.len(), 1);
    let events = &usage[0]["usage"]["events"];
    assert_eq!(
        *events,
        json!({
            "servers_used:listed": 1,
            "server_category:skyblock": 1,
            "space:50-100": 1,
            "theme:own": 1,
            "feed:video": 1,
            "start:2-5": 1,
            "download:5-20": 50,
            "servers:played": 2,
            "servers:joined": 1,
            "server_length:10-30": 1,
            "server_refusal:whitelist": 1,
        })
    );
    let text = usage[0].to_string();
    for leak in ["example", "Steve", "1.21.4"] {
        assert!(!text.contains(leak), "{leak} in {text}");
    }
    // No ad counted a run from the catalog.
    assert!(sent_with(&fake, "ads").is_empty());
    let catalog = sent_with(&fake, "catalog");
    assert_eq!(
        catalog[0]["catalog"],
        json!([{ "server": "42", "play": 1, "joined": 1, "played": 1 }])
    );
}

#[tokio::test]
async fn catalog_servers_count_by_number_within_the_limits() {
    let (_dir, state, stats, fake, clock) = setup();
    stats.init(&state);
    stats.server_event(&state, "7", ServerEvent::Shown);
    // Still in sight: the same view; five minutes on, a new one.
    stats.server_event(&state, "7", ServerEvent::Shown);
    clock.advance(6);
    stats.server_event(&state, "7", ServerEvent::Shown);
    stats.server_event(&state, "7", ServerEvent::Open);
    for _ in 0..80 {
        stats.server_event(&state, "8", ServerEvent::Open);
    }
    for junk in ["", "0", "07", "1234567890123", "-1", "../7"] {
        stats.server_event(&state, junk, ServerEvent::Shown);
    }
    stats.send(&state).await;
    let sent = sent_with(&fake, "catalog");
    assert_eq!(sent.len(), 1);
    assert_eq!(
        sent[0]["catalog"],
        json!([
            { "server": "7", "shown": 2, "open": 1 },
            { "server": "8", "open": MAX_CLICKS },
        ])
    );
    assert!(sent[0].get("ads").is_none(), "{}", sent[0]);
    // Off in Settings → Privacy: nothing more.
    state.edit_settings(|s| s.stats = false).unwrap();
    stats.server_event(&state, "9", ServerEvent::Open);
    clock.advance(61);
    stats.send(&state).await;
    assert_eq!(sent_with(&fake, "catalog").len(), 1);
}

#[tokio::test]
async fn a_join_with_a_pack_counts_its_steps_and_source_by_number_only() {
    use crate::stats::{PackFrom, PackStep};
    let (_dir, state, stats, fake, _clock) = setup();
    stats.init(&state);
    let pack = |step| ServerEvent::Pack(step);
    stats.server_event(
        &state,
        "7",
        ServerEvent::From(PackFrom::of_link(Some("youtube"))),
    );
    stats.server_event(&state, "7", pack(PackStep::Asked));
    stats.server_event(&state, "7", pack(PackStep::Trusted));
    stats.server_event(&state, "7", pack(PackStep::Installed));
    stats.server_event(&state, "7", pack(PackStep::Play(2)));
    stats.server_event(&state, "7", ServerEvent::Play);
    // A pack's number past 4 counts only the start.
    stats.server_event(&state, "8", pack(PackStep::Play(9)));
    stats.server_event(&state, "8", pack(PackStep::Play(0)));
    // A word off the list, markup or an address in `from`: a plain link.
    for junk in ["YouTube", "<b>", "example.com", "", "youtube "] {
        stats.server_event(
            &state,
            "8",
            ServerEvent::From(PackFrom::of_link(Some(junk))),
        );
    }
    stats.server_event(&state, "8", ServerEvent::From(PackFrom::of_link(None)));
    // Within a day's most: a flood of cancels counts as runs do.
    for _ in 0..100 {
        stats.server_event(&state, "9", pack(PackStep::Cancelled));
    }
    for junk in ["", "0", "07", "../7", "7 "] {
        stats.server_event(&state, junk, pack(PackStep::Asked));
    }
    stats.send(&state).await;
    let sent = sent_with(&fake, "catalog");
    assert_eq!(sent.len(), 1);
    assert_eq!(
        sent[0]["catalog"],
        json!([
            { "server": "7", "play": 1, "funnel": {
                "from_youtube": 1, "pack_2": 1, "pack_asked": 1, "pack_installed": 1,
                "pack_play": 1, "pack_trusted": 1,
            } },
            { "server": "8", "funnel": { "from_link": 6, "pack_play": 2 } },
            { "server": "9", "funnel": { "pack_cancelled": MAX_PLAYS } },
        ])
    );
    let text = sent[0].to_string();
    assert!(!text.contains("example") && !text.contains("<b>"), "{text}");
    // Off in Settings → Privacy: nothing more.
    state.edit_settings(|s| s.stats = false).unwrap();
    stats.server_event(&state, "7", pack(PackStep::Shortcut));
    stats.send(&state).await;
    assert_eq!(sent_with(&fake, "catalog").len(), 1);
}

#[tokio::test]
async fn a_run_of_a_servers_build_counts_which_build_started() {
    let (_dir, state, stats, fake, _clock) = setup();
    stats.init(&state);
    stats
        .catalog_run("7")
        .with_pack(3)
        .started(&state, "1.21.1");
    stats.catalog_run("8").started(&state, "1.21.1");
    stats.send(&state).await;
    let sent = sent_with(&fake, "catalog");
    assert_eq!(
        sent[0]["catalog"],
        json!([
            { "server": "7", "play": 1, "funnel": { "pack_3": 1, "pack_play": 1 } },
            { "server": "8", "play": 1 },
        ])
    );
}

#[tokio::test]
async fn a_single_player_world_opened_to_friends_counts_words_only() {
    let (_dir, state, stats, fake, _clock) = setup();
    stats.init(&state);
    for step in [SoloWorld::Opened, SoloWorld::Guest] {
        assert_eq!(
            usage::event_cap(&format!("world:{}", step.word())),
            Some(50)
        );
    }
    stats.note(&Note::Event {
        area: Area::World,
        word: SoloWorld::Opened.word(),
    });
    for _ in 0..80 {
        stats.note(&Note::Event {
            area: Area::World,
            word: SoloWorld::Guest.word(),
        });
    }
    // A world's or a guest's name is never a word of the list.
    for junk in ["solo_guest:Steve", "My World", "solo_opened "] {
        stats.note(&Note::Event {
            area: Area::World,
            word: junk,
        });
    }
    stats.seal(&state);
    stats.send(&state).await;
    let usage = sent_with(&fake, "usage");
    assert_eq!(
        usage[0]["usage"]["events"],
        json!({ "world:solo_opened": 1, "world:solo_guest": 50 })
    );
}

#[tokio::test]
async fn a_screenshot_given_on_counts_its_step_and_place_only() {
    let (_dir, state, stats, fake, _clock) = setup();
    stats.init(&state);
    let mut words = Vec::new();
    for step in [ShotStep::Copied, ShotStep::Sent] {
        for from in [ShotFrom::Gallery, ShotFrom::Game] {
            let word = shot_word(step, from);
            assert!(usage::SCREENSHOTS.contains(&word), "{word}");
            assert_eq!(usage::event_cap(&format!("screenshot:{word}")), Some(50));
            words.push(word);
        }
    }
    words.dedup();
    assert_eq!(words.len(), 4);
    for _ in 0..3 {
        stats.note(&Note::Event {
            area: Area::Screenshot,
            word: shot_word(ShotStep::Copied, ShotFrom::Gallery),
        });
    }
    for _ in 0..70 {
        stats.note(&Note::Event {
            area: Area::Screenshot,
            word: shot_word(ShotStep::Sent, ShotFrom::Game),
        });
    }
    // A file's name, a path or a friend's nick is never a word of the list.
    for junk in [
        "2026-11-08_12.00.01.png",
        "../screenshots/a.png",
        "Steve",
        "copied",
    ] {
        stats.note(&Note::Event {
            area: Area::Screenshot,
            word: junk,
        });
    }
    stats.seal(&state);
    stats.send(&state).await;
    let usage = sent_with(&fake, "usage");
    assert_eq!(
        usage[0]["usage"]["events"],
        json!({ "screenshot:copied_gallery": 3, "screenshot:sent_game": 50 })
    );
}

#[test]
fn speed_start_and_space_are_ranges() {
    assert_eq!(usage::start_range(0), "0-1");
    assert_eq!(usage::start_range(999), "0-1");
    assert_eq!(usage::start_range(1_000), "1-2");
    assert_eq!(usage::start_range(29_999), "10-30");
    assert_eq!(usage::start_range(u128::MAX), "30+");
    const MB: u64 = 1024 * 1024;
    // Too little downloaded, or no time, says nothing.
    assert_eq!(usage::speed_range(19 * MB, 1_000), None);
    assert_eq!(usage::speed_range(100 * MB, 0), None);
    assert_eq!(usage::speed_range(100 * MB, 200_000), Some("0-1"));
    assert_eq!(usage::speed_range(100 * MB, 25_000), Some("1-5"));
    assert_eq!(usage::speed_range(100 * MB, 10_000), Some("5-20"));
    assert_eq!(usage::speed_range(100 * MB, 2_000), Some("50+"));
    assert_eq!(usage::speed_range(u64::MAX, 1), Some("50+"));
    const GB: u64 = 1024 * MB;
    assert_eq!(usage::space_range(0), "0-5");
    assert_eq!(usage::space_range(5 * GB), "5-20");
    assert_eq!(usage::space_range(499 * GB), "100-500");
    assert_eq!(usage::space_range(u64::MAX), "500+");
    for range in [
        usage::start_range(7_000),
        usage::space_range(70 * GB),
        usage::speed_range(100 * MB, 3_000).unwrap(),
    ] {
        assert!(
            usage::START_TIMES.contains(&range)
                || usage::FREE_SPACE.contains(&range)
                || usage::DOWNLOAD_SPEEDS.contains(&range)
        );
    }
}

#[tokio::test]
async fn a_catalog_project_counts_once_a_day_by_its_catalog_id_only() {
    let (_dir, state, stats, fake, _clock) = setup();
    stats.init(&state);
    let sodium = "0190a3c4-5b6d-7e8f-9a0b-1c2d3e4f5a6b";
    for _ in 0..3 {
        stats.note(&Note::Project { id: sodium });
    }
    // The same ID in capitals is the same project.
    stats.note(&Note::Project {
        id: "0190A3C4-5B6D-7E8F-9A0B-1C2D3E4F5A6C",
    });
    // A slug, a path, a file name or a nick is never a project's ID.
    for junk in [
        "sodium",
        "../../v1/export",
        "sodium-fabric-0.6.0.jar",
        "Steve",
        "0190a3c4-5b6d-7e8f-9a0b-1c2d3e4f5a6b0",
        "0190a3c4_5b6d_7e8f_9a0b_1c2d3e4f5a6b",
        "<script>alert(1)</script>-5b6d-7e8f",
        "",
    ] {
        stats.note(&Note::Project { id: junk });
    }
    stats.seal(&state);
    stats.send(&state).await;
    let usage = sent_with(&fake, "usage");
    assert_eq!(
        usage[0]["usage"]["projects"],
        json!({ sodium: 1, "0190a3c4-5b6d-7e8f-9a0b-1c2d3e4f5a6c": 1 })
    );
}

#[test]
fn projects_from_the_file_keep_to_their_ids_and_limits() {
    let mut day = usage::Usage::default();
    for n in 0..(usage::MAX_PROJECT_KEYS + 20) {
        day.projects
            .insert(format!("0190a3c4-5b6d-7e8f-9a0b-{n:012x}"), 7);
    }
    day.projects.insert("../etc/passwd".to_owned(), 1);
    day.projects
        .insert("0190A3C4-5B6D-7E8F-9A0B-1C2D3E4F5A6B".to_owned(), 1);
    day.bound();
    assert_eq!(day.projects.len(), usage::MAX_PROJECT_KEYS);
    assert!(day.projects.values().all(|n| *n == 1));
    assert!(
        day.projects
            .keys()
            .all(|k| crate::mods::our_id(k) && *k == k.to_ascii_lowercase())
    );
    // A day so far takes a project once.
    let mut today = usage::Usage::default();
    let mut more = usage::Usage::default();
    more.projects
        .insert("0190a3c4-5b6d-7e8f-9a0b-1c2d3e4f5a6b".to_owned(), 1);
    assert_eq!(today.take(&more).projects.len(), 1);
    assert!(today.take(&more).projects.is_empty());
}

#[test]
fn a_crash_sent_earlier_in_the_day_is_marked_so_its_mod_counts_once() {
    let key = "game|mixin_failed|fabric|linux|0.1.0|mixin_failed:modId=sodium".to_owned();
    let mut more = usage::Usage::default();
    more.crashes.insert(key.clone(), 1);
    let mut total = usage::Usage::default();
    let mut open = usage::Usage::default();
    // The first crash of the day: not marked.
    let first = total.take(&more);
    assert!(first.crashed_before.is_empty());
    open.add(&first);
    // The same crash before the batch went: still its first of the day.
    open.add(&total.take(&more));
    assert!(open.crashed_before.is_empty());
    assert_eq!(open.crashes[&key], 2);
    // After the batch went, the same crash again: marked.
    let mut next = usage::Usage::default();
    next.add(&total.take(&more));
    assert_eq!(next.crashed_before.iter().collect::<Vec<_>>(), [&key]);
    let sent = serde_json::to_value(&next).unwrap();
    assert_eq!(sent["crashedBefore"], json!([key]));
    // A mark without its crash goes when the file is read.
    let mut file = next.clone();
    file.crashes.clear();
    file.bound();
    assert!(file.crashed_before.is_empty());
}

/// The service takes as many projects a day as the launcher sends.
#[cfg(dev_tree)]
#[test]
fn the_projects_limit_is_the_services() {
    let mods = include_str!("../../../services/stats/src/mods.rs");
    assert!(mods.contains(&format!(
        "pub const MAX_PROJECT_KEYS: usize = {};",
        usage::MAX_PROJECT_KEYS
    )));
}

#[tokio::test]
async fn a_world_on_duty_counts_its_steps_its_day_and_wake_times_only() {
    use crate::stats::{Duty, wake_range};
    let (_dir, state, stats, fake, _clock) = setup();
    stats.init(&state);
    let steps = [
        Duty::On,
        Duty::Off,
        Duty::Woken,
        Duty::Slept,
        Duty::Restarted,
        Duty::GaveUp,
        Duty::Backup,
        Duty::WakeAsked,
        Duty::WakeCancelled,
        Duty::WakeFailed,
        Duty::Hung,
        Duty::Rejoined,
    ];
    let words: Vec<&str> = steps.iter().map(|s| s.word()).collect();
    assert_eq!(words, usage::DUTY);
    for (seconds, range) in [
        (0, "0-15"),
        (14, "0-15"),
        (15, "15-30"),
        (59, "30-60"),
        (119, "60-120"),
        (u64::MAX, "120+"),
    ] {
        assert_eq!(wake_range(seconds), range);
        assert!(usage::WAKE_TIMES.contains(&range));
    }
    for _ in 0..70 {
        stats.note(&Note::Event {
            area: Area::Duty,
            word: Duty::Woken.word(),
        });
    }
    stats.note(&Note::Event {
        area: Area::Duty,
        word: Duty::On.word(),
    });
    // Every lease renewal says it stands: one a day.
    for _ in 0..30 {
        stats.note(&Note::Event {
            area: Area::DutyDay,
            word: "standing",
        });
    }
    stats.note(&Note::Event {
        area: Area::DutyWake,
        word: wake_range(22),
    });
    // A room's code, a world's name or a nick is never a word of the list.
    for junk in ["ABCD-1234", "My World", "Steve", "../worlds/a", "woke"] {
        stats.note(&Note::Event {
            area: Area::Duty,
            word: junk,
        });
        stats.note(&Note::Event {
            area: Area::DutyWake,
            word: junk,
        });
    }
    stats.seal(&state);
    stats.send(&state).await;
    let usage = sent_with(&fake, "usage");
    assert_eq!(
        usage[0]["usage"]["events"],
        json!({
            "duty:woken": 50,
            "duty:on": 1,
            "duty_day:standing": 1,
            "duty_wake:15-30": 1,
        })
    );
}

#[test]
fn a_phones_title_time_and_graphics_chip_are_words_of_the_service() {
    assert_eq!(usage::phone_title_range(0), "0-20");
    assert_eq!(usage::phone_title_range(19), "0-20");
    assert_eq!(usage::phone_title_range(20), "20-40");
    assert_eq!(usage::phone_title_range(59), "40-60");
    assert_eq!(usage::phone_title_range(119), "60-120");
    assert_eq!(usage::phone_title_range(299), "120-300");
    assert_eq!(usage::phone_title_range(u64::MAX), "300+");
    for seconds in [0, 25, 45, 90, 200, 1000] {
        let key = format!("phone_title:{}", usage::phone_title_range(seconds));
        assert_eq!(usage::event_cap(&key), Some(usage::MAX_RUNS), "{key}");
    }
    let runs: Vec<&str> = crate::launch::phone::GPU_FAMILIES
        .into_iter()
        .chain(crate::launch::phone::HOSTS)
        .collect();
    assert_eq!(runs, usage::PHONE_RUNS);
    for family in runs {
        assert_eq!(
            usage::event_cap(&format!("phone_gpu:{family}")),
            Some(usage::MAX_RUNS)
        );
        assert_eq!(usage::event_cap(&format!("phone_crash:{family}")), Some(50));
    }
    // A chip's own name never makes a key.
    assert_eq!(usage::event_cap("phone_gpu:Adreno (TM) 720"), None);
    assert_eq!(usage::event_cap("phone_crash:adreno-9xx"), None);
    assert_eq!(crate::launch::phone::gpu_word(), "unknown");
    assert_eq!(crate::launch::phone::run_word(), "unknown");

    // Layer 4: per-GPU mod crash keys are validated and capped to 1/key and 20 keys/day.
    assert_eq!(
        usage::event_cap("phone_mod_crash:mali-valhall/gl/distant-horizons"),
        Some(1)
    );
    assert_eq!(
        usage::event_cap("phone_mod_crash:adreno-9xx/gl/sodium"),
        None
    );
    assert_eq!(
        usage::event_cap("phone_mod_crash:mali-valhall/unknown_kind/sodium"),
        None
    );
    assert_eq!(
        usage::event_cap("phone_mod_crash:mali-valhall/gl/minecraft"),
        None
    );
    assert_eq!(
        usage::event_cap("phone_mod_crash:mali-valhall/gl/BadMod"),
        None
    );
    let mut day = usage::Usage::default();
    for i in 0..25 {
        let mut one = usage::Usage::default();
        one.events
            .insert(format!("phone_mod_crash:adreno-7xx/gl/mod-{i:02}"), 5);
        day.take(&one);
    }
    assert_eq!(day.events.len(), usage::MAX_PHONE_MOD_CRASH);
    assert!(day.events.values().all(|&n| n == 1));

    let mut diag = crate::launch::crash::CrashDiagnosis {
        kind: crate::launch::crash::CrashKind::PhoneGraphics,
        details: std::collections::BTreeMap::from([("modId".to_owned(), "sodium".to_owned())]),
        evidence: vec!["GL_INVALID_OPERATION".to_owned()],
        suspects: vec![],
        report: None,
        actions: vec![],
        notes: vec![],
        signature: String::new(),
        fix: Default::default(),
        ours: false,
        skins_fault: None,
        skins_eased: None,
        changes: None,
        in_world: None,
    };
    assert_eq!(
        crate::launch::crash::phone_mod_crash_word(&diag, "mali-valhall").as_deref(),
        Some("mali-valhall/gl/sodium")
    );
    diag.evidence = vec!["dlopen failed: libc.so.6 not found".to_owned()];
    assert_eq!(
        crate::launch::crash::phone_mod_crash_word(&diag, "adreno-7xx").as_deref(),
        Some("adreno-7xx/glibc/sodium")
    );
    // Any other library of a computer's system counts as one too.
    diag.evidence = vec!["dlopen failed: library \"libpthread.so.0\" not found".to_owned()];
    diag.details
        .insert("area".to_owned(), "android_native".to_owned());
    assert_eq!(
        crate::launch::crash::phone_mod_crash_word(&diag, "adreno-7xx").as_deref(),
        Some("adreno-7xx/glibc/sodium")
    );
    diag.details.clear();
    diag.suspects = vec!["minecraft".to_owned()];
    assert_eq!(
        crate::launch::crash::phone_mod_crash_word(&diag, "adreno-7xx"),
        None
    );
}

#[tokio::test]
async fn an_installation_by_mood_counts_only_its_moods_key_and_numbers() {
    // The mood by its key, `other` for one the counts do not list; one to six
    // blocks; nothing else ever makes a word.
    assert_eq!(usage::mood_word("adventure"), "adventure");
    for junk in [
        "Adventure",
        "my-mood",
        "",
        "adventure ",
        "<b>",
        "comfy,tech",
    ] {
        assert_eq!(usage::mood_word(junk), "other", "{junk}");
    }
    assert_eq!(usage::mood_blocks_word(0), None);
    assert_eq!(usage::mood_blocks_word(1), Some("1"));
    assert_eq!(usage::mood_blocks_word(6), Some("6"));
    assert_eq!(usage::mood_blocks_word(7), None);
    assert_eq!(usage::mood_blocks_word(usize::MAX), None);
    // A relay in a city this launcher was never told of counts under its own code.
    for key in [
        "world_relay_city:scl",
        "world_relay_city:nyc",
        "world_relay_city_laggy:other",
    ] {
        assert_eq!(usage::event_cap(key), Some(50), "{key}");
    }
    for key in [
        "world_relay_city:",
        "world_relay_city:NYC",
        "world_relay_city:nyc1",
        "world_relay_city:a.b",
    ] {
        assert_eq!(usage::event_cap(key), None, "{key}");
    }
    for key in ["mood:other", "mood_blocks:3", "mood_step:addon_declined"] {
        assert_eq!(usage::event_cap(key), Some(20), "{key}");
    }
    for key in [
        "mood:dungeons",
        "mood_blocks:7",
        "mood_step:loot",
        "mood_step:",
    ] {
        assert_eq!(usage::event_cap(key), None, "{key}");
    }

    let (_dir, state, stats, fake, _clock) = setup();
    stats.init(&state);
    let event = |area, word: &str| stats.note(&Note::Event { area, word });
    for _ in 0..25 {
        event(Area::Mood, usage::mood_word("comfy"));
    }
    event(Area::Mood, usage::mood_word("secret-mood"));
    event(Area::MoodBlocks, usage::mood_blocks_word(4).unwrap());
    event(Area::MoodStep, "surprise");
    event(Area::MoodStep, "installed");
    event(Area::MoodStep, "addon_added");
    event(Area::MoodStep, "addon_declined");
    event(Area::MoodStep, "updated");
    // A block's key is never a word.
    event(Area::MoodStep, "dungeons");
    event(Area::Mood, "secret-mood");
    stats.seal(&state);
    stats.send(&state).await;
    let usage = sent_with(&fake, "usage");
    assert_eq!(usage.len(), 1);
    assert_eq!(
        usage[0]["usage"]["events"],
        json!({
            "mood:comfy": 20,
            "mood:other": 1,
            "mood_blocks:4": 1,
            "mood_step:surprise": 1,
            "mood_step:installed": 1,
            "mood_step:addon_added": 1,
            "mood_step:addon_declined": 1,
            "mood_step:updated": 1,
        })
    );
    let text = usage[0].to_string();
    for leak in ["secret", "dungeons"] {
        assert!(!text.contains(leak), "{leak} in {text}");
    }
}

#[tokio::test]
async fn the_worlds_of_an_installation_count_their_step_only() {
    let (_dir, state, stats, fake, _clock) = setup();
    stats.init(&state);
    for step in SaveStep::ALL {
        assert!(usage::SAVES.contains(&step.word()), "{}", step.word());
        assert_eq!(usage::event_cap(&format!("save:{}", step.word())), Some(50));
    }
    assert_eq!(SaveStep::ALL.len(), usage::SAVES.len());
    stats.note(&Note::Event {
        area: Area::Save,
        word: SaveStep::Renamed.word(),
    });
    for _ in 0..70 {
        stats.note(&Note::Event {
            area: Area::Save,
            word: SaveStep::Played.word(),
        });
    }
    // A world's folder or name is never a word of the list.
    for junk in ["New World", "../saves/x", "renamed ", "Played"] {
        stats.note(&Note::Event {
            area: Area::Save,
            word: junk,
        });
    }
    stats.seal(&state);
    stats.send(&state).await;
    let usage = sent_with(&fake, "usage");
    assert_eq!(
        usage[0]["usage"]["events"],
        json!({ "save:played": 50, "save:renamed": 1 })
    );
}

#[tokio::test]
async fn compatibility_mode_counts_its_step_only() {
    let (_dir, state, stats, fake, _clock) = setup();
    stats.init(&state);
    for step in CompatStep::ALL {
        assert!(usage::COMPATS.contains(&step.word()), "{}", step.word());
        assert_eq!(
            usage::event_cap(&format!("compat:{}", step.word())),
            Some(20)
        );
    }
    assert_eq!(CompatStep::ALL.len(), usage::COMPATS.len());
    use crate::compat::Driver;
    assert_eq!(CompatStep::started(Driver::Fast), CompatStep::Fast);
    assert_eq!(CompatStep::started(Driver::Software), CompatStep::Software);
    assert_eq!(CompatStep::opened(Driver::Fast), CompatStep::OpenedFast);
    assert_eq!(
        CompatStep::opened(Driver::Software),
        CompatStep::OpenedSoftware
    );
    stats.note(&Note::Event {
        area: Area::Compat,
        word: CompatStep::OnCheck.word(),
    });
    for _ in 0..30 {
        stats.note(&Note::Event {
            area: Area::Compat,
            word: CompatStep::Software.word(),
        });
    }
    // A graphics card's name or id is never a word of the list.
    for junk in [
        "Intel HD 3000",
        "pci\\ven_8086&dev_0126",
        "on ",
        "On",
        "d3d12",
    ] {
        stats.note(&Note::Event {
            area: Area::Compat,
            word: junk,
        });
    }
    stats.seal(&state);
    stats.send(&state).await;
    let usage = sent_with(&fake, "usage");
    assert_eq!(
        usage[0]["usage"]["events"],
        json!({ "compat:on_check": 1, "compat:software": 20 })
    );
}

#[tokio::test]
async fn a_rooms_quests_count_their_step_only() {
    let (_dir, state, stats, fake, _clock) = setup();
    stats.init(&state);
    for step in RoomQuestsStep::ALL {
        assert!(usage::ROOM_QUESTS.contains(&step.word()), "{}", step.word());
        assert_eq!(
            usage::event_cap(&format!("room_quests:{}", step.word())),
            Some(20)
        );
    }
    assert_eq!(RoomQuestsStep::ALL.len(), usage::ROOM_QUESTS.len());
    for _ in 0..30 {
        stats.note(&Note::Event {
            area: Area::RoomQuests,
            word: RoomQuestsStep::Progress.word(),
        });
    }
    stats.note(&Note::Event {
        area: Area::RoomQuests,
        word: RoomQuestsStep::Book.word(),
    });
    // A quest's title or a nick is never a word of the list.
    for junk in [
        "Getting Wood",
        "Steve",
        "book ",
        "Shown",
        "0123456789ABCDEF",
    ] {
        stats.note(&Note::Event {
            area: Area::RoomQuests,
            word: junk,
        });
    }
    stats.seal(&state);
    stats.send(&state).await;
    let usage = sent_with(&fake, "usage");
    assert_eq!(
        usage[0]["usage"]["events"],
        json!({ "room_quests:book": 1, "room_quests:progress": 20 })
    );
}

#[tokio::test]
async fn favourites_count_their_step_only() {
    let (_dir, state, stats, fake, _clock) = setup();
    stats.init(&state);
    for step in FavStep::ALL {
        assert!(usage::FAVS.contains(&step.word()), "{}", step.word());
        assert_eq!(usage::event_cap(&format!("favs:{}", step.word())), Some(50));
    }
    assert_eq!(FavStep::ALL.len(), usage::FAVS.len());
    for _ in 0..60 {
        stats.note(&Note::Event {
            area: Area::Favs,
            word: FavStep::Saved.word(),
        });
    }
    stats.note(&Note::Event {
        area: Area::Favs,
        word: FavStep::NewInstallation.word(),
    });
    // A folder's name or code is never a word of the list.
    for junk in ["Speed", "K7QM3XRP", "saved ", "Saved", "../x"] {
        stats.note(&Note::Event {
            area: Area::Favs,
            word: junk,
        });
    }
    stats.seal(&state);
    stats.send(&state).await;
    let usage = sent_with(&fake, "usage");
    assert_eq!(
        usage[0]["usage"]["events"],
        json!({ "favs:new_installation": 1, "favs:saved": 50 })
    );
}

#[test]
fn transfer_steps_are_words_of_the_list() {
    for step in TransferStep::ALL {
        assert!(usage::TRANSFERS.contains(&step.word()), "{}", step.word());
        assert_eq!(
            usage::event_cap(&format!("transfer:{}", step.word())),
            Some(20)
        );
    }
    assert_eq!(TransferStep::ALL.len(), usage::TRANSFERS.len());
}

#[test]
fn parental_steps_are_words_of_the_list() {
    for step in ParentalStep::ALL {
        assert!(usage::PARENTAL.contains(&step.word()), "{}", step.word());
        assert_eq!(
            usage::event_cap(&format!("parental:{}", step.word())),
            Some(20)
        );
    }
    assert_eq!(ParentalStep::ALL.len(), usage::PARENTAL.len());
}

#[test]
fn trust_steps_are_words_of_the_list() {
    for step in TrustStep::ALL {
        assert!(usage::TRUSTS.contains(&step.word()), "{}", step.word());
        assert_eq!(
            usage::event_cap(&format!("trust:{}", step.word())),
            Some(100)
        );
    }
    // Each system's PKIX word is in the list too.
    for os in ["windows", "macos", "linux", "other"] {
        assert!(usage::TRUSTS.contains(&format!("pkix_{os}").as_str()));
    }
}

#[test]
fn sandbox_steps_are_words_of_the_list() {
    for step in SandboxStep::ALL {
        assert!(usage::SANDBOXES.contains(&step.word()), "{}", step.word());
        assert_eq!(
            usage::event_cap(&format!("sandbox:{}", step.word())),
            Some(100)
        );
    }
    // Each system's words are in the list too.
    for os in ["windows", "macos", "linux"] {
        assert!(usage::SANDBOXES.contains(&format!("closed_{os}").as_str()));
        assert!(usage::SANDBOXES.contains(&format!("unavailable_{os}").as_str()));
    }
}

#[test]
fn server_pack_steps_are_words_of_the_list() {
    for step in ServerPackStep::ALL {
        assert!(
            usage::SERVER_PACKS.contains(&step.word()),
            "{}",
            step.word()
        );
        assert_eq!(
            usage::event_cap(&format!("server_pack:{}", step.word())),
            Some(20)
        );
    }
    assert_eq!(ServerPackStep::ALL.len(), usage::SERVER_PACKS.len());
}

#[tokio::test]
async fn duplicates_count_their_step_only() {
    let (_dir, state, stats, fake, _clock) = setup();
    stats.init(&state);
    for step in DuplicateStep::ALL {
        assert!(usage::DUPLICATES.contains(&step.word()), "{}", step.word());
        assert_eq!(
            usage::event_cap(&format!("duplicate:{}", step.word())),
            Some(50)
        );
    }
    assert_eq!(DuplicateStep::ALL.len(), usage::DUPLICATES.len());
    for _ in 0..60 {
        stats.note(&Note::Event {
            area: Area::Duplicate,
            word: DuplicateStep::Made.word(),
        });
    }
    stats.note(&Note::Event {
        area: Area::Duplicate,
        word: DuplicateStep::BackupNew.word(),
    });
    // An installation's name is never a word of the list.
    for junk in ["Survival (duplicate)", "made ", "Made", "../x"] {
        stats.note(&Note::Event {
            area: Area::Duplicate,
            word: junk,
        });
    }
    stats.seal(&state);
    stats.send(&state).await;
    let usage = sent_with(&fake, "usage");
    assert_eq!(
        usage[0]["usage"]["events"],
        json!({ "duplicate:backup_new": 1, "duplicate:made": 50 })
    );
}

#[tokio::test]
async fn the_way_to_our_servers_counts_its_steps_and_the_day_only() {
    let (_dir, state, stats, fake, _clock) = setup();
    stats.init(&state);
    for step in RouteStep::ALL {
        assert!(usage::ROUTES.contains(&step.word()), "{}", step.word());
        assert_eq!(
            usage::event_cap(&format!("route:{}", step.word())),
            Some(30)
        );
    }
    assert_eq!(RouteStep::ALL.len(), usage::ROUTES.len());
    for day in usage::ROUTE_DAYS {
        assert_eq!(usage::event_cap(&format!("route_day:{day}")), Some(1));
    }
    for _ in 0..40 {
        stats.note(&Note::Event {
            area: Area::Route,
            word: RouteStep::CloudflareFailed.word(),
        });
    }
    stats.note(&Note::Event {
        area: Area::Route,
        word: RouteStep::ToEdge.word(),
    });
    // Every measurement says the way in use; a day counts it once.
    for _ in 0..24 {
        stats.note(&Note::Event {
            area: Area::RouteDay,
            word: "edge",
        });
    }
    stats.note(&Note::Event {
        area: Area::RouteDay,
        word: "cloudflare",
    });
    // An edge's id, a host or a time is never a word of the list.
    for junk in ["cn", "eu", "upd.cn.lapi.sh", "to_edge ", "Edge", "120ms"] {
        stats.note(&Note::Event {
            area: Area::Route,
            word: junk,
        });
        stats.note(&Note::Event {
            area: Area::RouteDay,
            word: junk,
        });
    }
    stats.seal(&state);
    stats.send(&state).await;
    let usage = sent_with(&fake, "usage");
    assert_eq!(
        usage[0]["usage"]["events"],
        json!({
            "route:cloudflare_failed": 30,
            "route:to_edge": 1,
            "route_day:cloudflare": 1,
            "route_day:edge": 1,
        })
    );
}

#[test]
fn every_file_source_has_a_word_of_the_service() {
    for source in [
        FileSource::Origin,
        FileSource::Mirror,
        FileSource::Cache,
        FileSource::Public,
    ] {
        assert!(usage::SOURCES.contains(&source.word()), "{}", source.word());
    }
    assert_eq!(usage::SOURCES.len(), 4);
}

#[tokio::test]
async fn a_phones_resolution_counts_known_words_only() {
    let (_dir, state, stats, fake, _clock) = setup();
    stats.init(&state);
    for word in usage::PHONE_RESOLUTIONS {
        assert_eq!(
            usage::event_cap(&format!("phone_resolution:{word}")),
            Some(usage::MAX_RUNS)
        );
    }
    let setting = crate::phone_resolution::PhoneResolution::Auto;
    for _ in 0..120 {
        for word in crate::phone_resolution::words(setting, 60) {
            stats.note(&Note::Event {
                area: Area::PhoneResolution,
                word,
            });
        }
    }
    let own = crate::phone_resolution::PhoneResolution::Percent(85);
    for word in crate::phone_resolution::words(own, 85) {
        stats.note(&Note::Event {
            area: Area::PhoneResolution,
            word,
        });
    }
    // A screen's size or a percent off the scale is never a word of the list.
    for junk in ["2400x1080", "77", "60 ", "AUTO", "../x"] {
        stats.note(&Note::Event {
            area: Area::PhoneResolution,
            word: junk,
        });
    }
    stats.seal(&state);
    stats.send(&state).await;
    let usage = sent_with(&fake, "usage");
    assert_eq!(
        usage[0]["usage"]["events"],
        json!({
            "phone_resolution:auto": 100,
            "phone_resolution:60": 100,
            "phone_resolution:own": 1,
            "phone_resolution:85": 1,
        })
    );
}

#[tokio::test]
async fn minecraft_friends_count_their_step_only() {
    let (_dir, state, stats, fake, _clock) = setup();
    stats.init(&state);
    for word in usage::MC_FRIENDS {
        assert_eq!(usage::event_cap(&format!("mc_friends:{word}")), Some(20));
    }
    for _ in 0..30 {
        stats.note(&Note::Event {
            area: Area::McFriends,
            word: "opened",
        });
    }
    stats.note(&Note::Event {
        area: Area::McFriends,
        word: "play_together",
    });
    // A friend's name or profile id is never a word of the list.
    for junk in [
        "Steve_Mc",
        "0123456789abcdef0123456789abcdef",
        "Opened",
        "accepted ",
    ] {
        stats.note(&Note::Event {
            area: Area::McFriends,
            word: junk,
        });
    }
    stats.seal(&state);
    stats.send(&state).await;
    let usage = sent_with(&fake, "usage");
    assert_eq!(
        usage[0]["usage"]["events"],
        json!({ "mc_friends:opened": 20, "mc_friends:play_together": 1 })
    );
}

#[tokio::test]
async fn invites_count_their_step_only() {
    let (_dir, state, stats, fake, _clock) = setup();
    stats.init(&state);
    for _ in 0..30 {
        stats.note(&Note::Event {
            area: Area::Invite,
            word: "copied",
        });
    }
    // A code, its link and a friend's nick are never words of the list.
    for word in [
        "added",
        "k7qm3xrp",
        "https://fenek.to/i/k7qm3xrp",
        "Kira_Mine",
    ] {
        stats.note(&Note::Event {
            area: Area::Invite,
            word,
        });
    }
    stats.seal(&state);
    stats.send(&state).await;
    let usage = sent_with(&fake, "usage");
    assert_eq!(
        usage[0]["usage"]["events"],
        json!({ "invite:copied": 20, "invite:added": 1 })
    );
}

#[tokio::test]
async fn key_conflicts_count_their_step_only() {
    let (_dir, state, stats, fake, _clock) = setup();
    stats.init(&state);
    for step in KeysStep::ALL {
        assert!(usage::KEYS.contains(&step.word()), "{}", step.word());
        assert_eq!(usage::event_cap(&format!("keys:{}", step.word())), Some(20));
    }
    assert_eq!(KeysStep::ALL.len(), usage::KEYS.len());
    for _ in 0..30 {
        stats.note(&Note::Event {
            area: Area::Keys,
            word: KeysStep::Changed.word(),
        });
    }
    stats.note(&Note::Event {
        area: Area::Keys,
        word: KeysStep::Fine.word(),
    });
    // A key, an action or a mod is never a word of the list.
    for junk in ["key.keyboard.r", "key.jei.showRecipe", "JEI", "Shown"] {
        stats.note(&Note::Event {
            area: Area::Keys,
            word: junk,
        });
    }
    stats.seal(&state);
    stats.send(&state).await;
    let usage = sent_with(&fake, "usage");
    assert_eq!(
        usage[0]["usage"]["events"],
        json!({ "keys:changed": 20, "keys:fine": 1 })
    );
}

#[tokio::test]
async fn deck_steps_count_their_word_only() {
    let (_dir, state, stats, fake, _clock) = setup();
    stats.init(&state);
    for step in DeckStep::ALL {
        assert!(usage::DECK.contains(&step.word()), "{}", step.word());
        assert_eq!(usage::event_cap(&format!("deck:{}", step.word())), Some(20));
    }
    assert_eq!(DeckStep::ALL.len(), usage::DECK.len());
    // The interface counts only its own parts.
    assert_eq!(
        DeckStep::of_interface("big_screen"),
        Some(DeckStep::BigScreen)
    );
    assert_eq!(
        DeckStep::of_interface("pad_keyboard"),
        Some(DeckStep::PadKeyboard)
    );
    for junk in [
        "start_steam",
        "steam_added",
        "",
        "big_screen ",
        "BIG_SCREEN",
    ] {
        assert_eq!(DeckStep::of_interface(junk), None, "{junk:?}");
    }
    for _ in 0..30 {
        stats.note(&Note::Event {
            area: Area::Deck,
            word: DeckStep::StartSteam.word(),
        });
    }
    stats.note(&Note::Event {
        area: Area::Deck,
        word: DeckStep::ShortcutDesktop.word(),
    });
    // An installation's id or name, a path or a Steam account is never a word of the list.
    for junk in [
        "0b1e5c1a-7e0f-4b8e-9d5c-2f3a4b5c6d7e",
        "/home/deck",
        "76561198000000000",
    ] {
        stats.note(&Note::Event {
            area: Area::Deck,
            word: junk,
        });
    }
    stats.seal(&state);
    stats.send(&state).await;
    let usage = sent_with(&fake, "usage");
    assert_eq!(
        usage[0]["usage"]["events"],
        json!({ "deck:start_steam": 20, "deck:shortcut_desktop": 1 })
    );
}

#[tokio::test]
async fn the_send_soon_after_start_names_the_short_link_too() {
    let (_dir, state, stats, fake, _clock) = setup();
    stats.init(&state);
    state
        .edit_settings(|s| {
            s.onboarding.welcome_done = true;
            s.link_code = Some("tt2".to_owned());
        })
        .unwrap();
    // The send a while after the start, before any exit sealed the day.
    stats.send(&state).await;
    let newcomer = sent_with(&fake, "newcomer");
    assert!(!newcomer.is_empty());
    assert!(
        newcomer.iter().all(|b| b["newcomer"]["link"] == "tt2"),
        "{newcomer:?}"
    );
}

#[tokio::test]
async fn send_ping_delivers_only_the_ping_without_duplicating_later_send() {
    let (_dir, state, stats, fake, _clock) = setup();
    stats.init(&state);
    stats.ad_event(&state, "42", AdEvent::Shown);
    state
        .edit_settings(|s| {
            s.onboarding.welcome_done = true;
        })
        .unwrap();

    stats.send_ping(&state).await;
    let pings = fake.bodies("/v1/ping");
    assert_eq!(pings.len(), 1);
    assert_eq!(pings[0]["first"], json!(["day", "week", "month", "ever"]));
    assert!(fake.bodies("/v1/counts").is_empty());

    // Calling send_ping again the same day does nothing, and the regular send delivers
    // only the counts/newcomer batches without sending a second ping.
    stats.send_ping(&state).await;
    stats.send(&state).await;
    assert_eq!(fake.bodies("/v1/ping").len(), 1);
    assert!(!fake.bodies("/v1/counts").is_empty());
}

#[tokio::test]
async fn send_ping_precomputes_pow_while_offline_and_reuses_it_online() {
    let (_dir, state, stats, fake, _clock) = setup();
    stats.init(&state);
    state.set_network(NetworkStatus::Offline);

    stats.send_ping(&state).await;
    assert_eq!(fake.count(), 0);
    let saved = on_disk(&state);
    assert_eq!(saved.pings.len(), 1);
    let (done_bits, solved_nonce) = saved.pings[0]
        .work
        .clone()
        .expect("offline send_ping should precompute proof of work");
    assert_eq!(done_bits, 8);
    let saved_batch = saved.pings[0].batch.clone();

    state.set_network(NetworkStatus::Online);
    stats.send_ping(&state).await;
    let pings = fake.bodies("/v1/ping");
    assert_eq!(pings.len(), 1);
    assert_eq!(pings[0]["batch"], saved_batch);
    assert_eq!(pings[0]["nonce"], solved_nonce);
    assert!(worked(&pings[0], 8));
}

#[tokio::test]
async fn what_was_counted_reaches_the_file_while_offline() {
    let (_dir, state, stats, fake, _clock) = setup();
    stats.init(&state);
    state.set_network(NetworkStatus::Offline);
    stats.note(&Note::Installed { repair: false });
    stats.send(&state).await;
    assert_eq!(fake.count(), 0);
    // On disk at once: a launcher that ends now still sends it next time.
    let held = |state: &AppState| {
        on_disk(state)
            .usage
            .values()
            .any(|day| !day.open.installed.is_empty())
    };
    assert!(held(&state));
    // So does a crash counted at start, before anything is sent.
    let (_dir, state, stats, _fake, _clock) = setup();
    stats.init(&state);
    stats.note(&Note::Installed { repair: false });
    stats.keep(&state);
    assert!(held(&state));
}

#[tokio::test]
async fn send_ping_does_nothing_when_statistics_are_off() {
    let (_dir, state, stats, fake, _clock) = setup();
    stats.init(&state);
    set(
        &state,
        SettingsPatch {
            stats: Some(false),
            ..SettingsPatch::default()
        },
    );
    stats.send_ping(&state).await;
    assert_eq!(fake.count(), 0);
    assert!(on_disk(&state).pings.is_empty());
}

#[tokio::test]
async fn note_played_persists_before_game_exit_and_does_not_duplicate_on_ended() {
    let (_dir, state, stats, fake, clock) = setup();
    stats.init(&state);
    state
        .edit_settings(|s| {
            s.onboarding.welcome_done = true;
            s.link_code = Some("tt2".to_owned());
        })
        .unwrap();
    stats.note(&Note::Installed { repair: false });
    stats.note(&Note::Started {
        version: "1.21.4",
        loader: None,
    });

    // Simulate the 10-minute timer firing while the game is still running.
    stats.note_played(&state);

    // Even if the process dies immediately afterward (no seal/Note::Ended), a fresh Stats
    // instance reading the saved file still delivers the persisted "played" step.
    let time = clock.clone();
    let restarted = Stats::with_clock(
        Box::new(fake.clone()),
        Box::new(move || *time.0.lock().unwrap()),
    );
    restarted.send(&state).await;
    let newcomer = sent_with(&fake, "newcomer");
    assert_eq!(newcomer.len(), 1, "{newcomer:?}");
    let steps = newcomer[0]["newcomer"]["steps"].as_array().unwrap();
    assert!(steps.iter().any(|s| s == "launch"), "{steps:?}");
    assert!(steps.iter().any(|s| s == "played"), "{steps:?}");
    assert_eq!(newcomer[0]["newcomer"]["link"], "tt2");

    // If the game later exits cleanly with >= 10 minutes, "played" is not sent a second time.
    restarted.note(&Note::Ended {
        version: "1.21.4",
        loader: None,
        ending: Ending::Exit,
        minutes: 25,
    });
    restarted.seal(&state);
    restarted.send(&state).await;
    assert_eq!(sent_with(&fake, "newcomer").len(), 1);
}

#[tokio::test]
async fn note_played_does_nothing_when_statistics_are_off() {
    let (_dir, state, stats, fake, _clock) = setup();
    stats.init(&state);
    state.edit_settings(|s| s.stats = false).unwrap();

    stats.note_played(&state);
    stats.send(&state).await;
    assert!(sent_with(&fake, "newcomer").is_empty());
}

#[test]
fn a_long_offline_phone_drops_its_oldest_counts_before_a_newcomers_steps() {
    let mut batches: Vec<Waiting> = Vec::new();
    batches.push(Waiting::new(
        "2026-12-01",
        Some(json!({ "ui": "en", "newcomer": { "steps": ["welcome"] } })),
    ));
    for _ in 0..MAX_BATCHES {
        batches.push(Waiting::new("2026-12-01", Some(json!({ "ui": "en" }))));
    }
    trim_batches(&mut batches);
    assert_eq!(batches.len(), MAX_BATCHES);
    assert!(
        batches[0]
            .counts
            .as_ref()
            .unwrap()
            .get("newcomer")
            .is_some()
    );
}

#[test]
fn a_path_behind_a_quote_or_bracket_is_cut_from_a_signature() {
    assert_eq!(
        usage::crash_signature("frontend:Cannot open '/home/SampleUser/Private/Save'"),
        "frontend:Cannot open <path>"
    );
    assert_eq!(
        usage::crash_signature("frontend:Failed (\"~/worlds/Secret\")"),
        "frontend:Failed <path>"
    );
    // Also in the middle of a word, and behind a tab.
    assert_eq!(
        usage::crash_signature("panic:called on NotFound(\"/home/SampleUser/Private\")"),
        "panic:called on <path>"
    );
    assert_eq!(
        usage::crash_signature("panic:no file\t/home/SampleUser/Private"),
        "panic:no file <path>"
    );
    assert_eq!(
        usage::crash_signature("panic:src/state/mod.rs:42"),
        "panic:src/state/mod.rs:42"
    );
}

#[test]
fn a_crash_under_another_key_naming_the_same_mods_is_not_their_first() {
    let key = |loader: &str, signature: &str| {
        format!("game|incompatible_mods|{loader}|linux|1.21.4|{signature}")
    };
    let pair = "incompatible_mods:modId=sodium,dependencyId=iris";
    let mut total = usage::Usage::default();
    let mut first = usage::Usage::default();
    first.crashes.insert(key("fabric", pair), 1);
    assert!(total.take(&first).crashed_before.is_empty());
    // The same two mods on another loader, in a later batch of the day: marked, so the
    // service counts the mod and the pair once.
    let mut again = usage::Usage::default();
    again.crashes.insert(key("quilt", pair), 1);
    let added = total.take(&again);
    assert_eq!(added.crashes[&key("quilt", pair)], 1);
    assert_eq!(
        added.crashed_before.iter().collect::<Vec<_>>(),
        [&key("quilt", pair)]
    );
    // The same mod with a pair not seen today: its pair is new, so not marked.
    let other = "incompatible_mods:modId=sodium,dependencyId=optifabric";
    let mut new_pair = usage::Usage::default();
    new_pair.crashes.insert(key("quilt", other), 1);
    assert!(total.take(&new_pair).crashed_before.is_empty());
    // A crash naming no mod is never marked by another key.
    let mut plain = usage::Usage::default();
    plain
        .crashes
        .insert(key("forge", "incompatible_mods:other"), 1);
    assert!(total.take(&plain).crashed_before.is_empty());
}

#[test]
fn phone_graphics_count_twenty_a_day_over_all_their_words() {
    use crate::graphics::Backend;
    use crate::phone_vulkan::{Fallback, PhoneCheck, Refusal, count};
    let check = PhoneCheck {
        verdict: Err(Refusal::Absent("no_loader")),
        driver: None,
        model: Some("HONOR ALI-NX1".to_owned()),
        android: 34,
    };
    let ok = count::key(&check, Backend::Opengl, None, false).unwrap();
    let crash = count::key(&check, Backend::Opengl, Some(Fallback::Black), true).unwrap();
    assert_ne!(ok, crash);
    let batch = |word: &str| {
        let mut more = usage::Usage::default();
        for _ in 0..14 {
            more.note(&Note::Event {
                area: Area::PhoneVulkan,
                word,
            });
        }
        more
    };
    let sum = |u: &usage::Usage| -> u32 {
        u.events
            .iter()
            .filter(|(k, _)| k.starts_with("phone_vulkan:"))
            .map(|(_, n)| *n)
            .sum()
    };
    // One batch already stays within the day's twenty.
    let mut both = batch(&ok);
    both.note(&Note::Event {
        area: Area::PhoneVulkan,
        word: &crash,
    });
    for _ in 0..10 {
        both.note(&Note::Event {
            area: Area::PhoneVulkan,
            word: &crash,
        });
    }
    assert_eq!(sum(&both), usage::MAX_PHONE_VULKAN);
    // Two batches of the same day, each under the cap, together at most twenty.
    let mut day = usage::Usage::default();
    let first = day.take(&batch(&ok));
    let second = day.take(&batch(&crash));
    assert_eq!(sum(&first), 14);
    assert_eq!(sum(&second), 6);
    assert_eq!(sum(&day), usage::MAX_PHONE_VULKAN);
}

#[tokio::test]
async fn a_full_queue_keeps_a_newcomers_steps_when_the_game_has_played() {
    let (_dir, state, stats, _fake, _clock) = setup();
    stats.init(&state);
    stats.note(&Note::Installed { repair: false });
    stats.seal(&state);
    let root = state.data_root().unwrap();
    stats.edit(&root, |saved| {
        for _ in 0..MAX_BATCHES {
            saved
                .batches
                .push(Waiting::new("2026-10-22", Some(json!({ "ui": "en" }))));
        }
        (true, ())
    });
    stats.note_played(&state);
    let steps: Vec<Value> = on_disk(&state)
        .batches
        .iter()
        .filter_map(|b| b.counts.as_ref()?.get("newcomer")?.get("steps").cloned())
        .collect();
    assert_eq!(on_disk(&state).batches.len(), MAX_BATCHES);
    assert!(
        steps
            .iter()
            .any(|s| s.as_array().unwrap().iter().any(|w| w == "install")),
        "{steps:?}"
    );
    assert!(
        steps
            .iter()
            .any(|s| s.as_array().unwrap().iter().any(|w| w == "played")),
        "{steps:?}"
    );
}

#[tokio::test]
async fn a_pass_that_read_the_setting_before_it_was_turned_off_writes_nothing_back() {
    let (_dir, state, stats, _fake, _clock) = setup();
    stats.init(&state);
    stats.note(&Note::Installed { repair: false });
    let root = state.data_root().unwrap();
    // A pass takes what waits while the statistics are on...
    let merge = stats.merge(&state);
    // ...then the player turns them off and what waited is erased...
    state.edit_settings(|s| s.stats = false).unwrap();
    stats.forget(&state);
    // ...and the pass goes on: nothing comes back.
    let wrote = stats.edit_on(&state, &root, |saved| {
        merge(saved, "2026-10-22".parse().unwrap());
        (true, ())
    });
    assert!(wrote.is_none());
    assert!(on_disk(&state).usage.is_empty());
    assert!(!stats.keep(&state));
}

/// Takes every request, and runs `meanwhile` once while the first is on its way.
type Once = Box<dyn FnOnce() + Send>;

#[derive(Clone, Default)]
struct Meanwhile(Arc<Mutex<Option<Once>>>);

impl Transport for Meanwhile {
    fn post<'a>(
        &'a self,
        _path: &'a str,
        _gzip_json: Vec<u8>,
    ) -> Boxed<'a, Result<(u16, Vec<u8>), String>> {
        Box::pin(async move {
            let meanwhile = self.0.lock().unwrap().take();
            if let Some(meanwhile) = meanwhile {
                meanwhile();
            }
            Ok((204, Vec::new()))
        })
    }
}

#[tokio::test]
async fn an_answer_for_a_batch_erased_meanwhile_keeps_nothing() {
    let (_dir, state, setup_stats, _fake, clock) = setup();
    let meanwhile = Meanwhile::default();
    let time = clock.clone();
    let stats = Arc::new(Stats::with_clock(
        Box::new(meanwhile.clone()),
        Box::new(move || *time.0.lock().unwrap()),
    ));
    drop(setup_stats);
    stats.init(&state);
    stats.note(&Note::Installed { repair: false });
    stats.seal(&state);
    let root = state.data_root().unwrap();
    let batch = on_disk(&state).batches[0].batch.clone();
    // Turned off and erased while the request is on its way; the service then takes it.
    let (erase, erase_root) = (Arc::clone(&stats), root.clone());
    *meanwhile.0.lock().unwrap() = Some(Box::new(move || {
        erase.edit(&erase_root, |saved| {
            saved.forget();
            (true, ())
        });
    }));
    let about = about(&state, system::facts());
    assert!(
        stats
            .deliver(&state, &root, Kind::Counts, &batch, &about)
            .await
    );
    let file = on_disk(&state);
    assert!(file.last_usage.is_none() && file.last_newcomer.is_none());
    assert!(file.last_counts.is_none());
}

#[tokio::test]
async fn keep_says_when_the_file_could_not_be_written() {
    let (_dir, state, stats, _fake, _clock) = setup();
    stats.init(&state);
    let root = state.data_root().unwrap();
    let dir = state_file(&root).parent().unwrap().to_owned();
    fs::remove_dir_all(&dir).unwrap();
    fs::write(&dir, b"not a folder").unwrap();
    stats.note(&Note::Installed { repair: false });
    assert!(!stats.keep(&state));
    fs::remove_file(&dir).unwrap();
    stats.note(&Note::Installed { repair: false });
    assert!(stats.keep(&state));
}

#[tokio::test]
async fn what_an_erasure_left_on_disk_goes_at_the_next_start_while_off() {
    let (_dir, state, stats, fake, clock) = setup();
    stats.init(&state);
    stats.note(&Note::Installed { repair: false });
    stats.seal(&state);
    assert!(!on_disk(&state).batches.is_empty());
    // Off, but the file still holds the batch (its erasure failed to write).
    state.edit_settings(|s| s.stats = false).unwrap();
    let time = clock.clone();
    let restarted = Stats::with_clock(
        Box::new(fake.clone()),
        Box::new(move || *time.0.lock().unwrap()),
    );
    restarted.init(&state);
    let file = on_disk(&state);
    assert!(file.batches.is_empty() && file.usage.is_empty() && file.pings.is_empty());
    assert!(file.cohort.is_some());
}

#[tokio::test]
async fn the_preview_shows_no_ping_for_a_day_before_the_last_one_sent() {
    let (_dir, state, stats, _fake, clock) = setup();
    stats.init(&state);
    stats.send_ping(&state).await;
    assert!(stats.sent(&state).next.is_none());
    // The clock set back a day: no ping goes, and none is shown.
    clock.set("2026-10-21T12:00:00Z");
    stats.send_ping(&state).await;
    assert!(on_disk(&state).pings.is_empty());
    assert!(stats.sent(&state).next.is_none());
    // The next day has one.
    clock.set("2026-10-23T12:00:00Z");
    assert!(stats.sent(&state).next.is_some());
}

#[tokio::test]
async fn a_quiet_game_counts_its_time_up_to_the_line_that_left() {
    let (_dir, state, stats, _fake, _clock) = setup();
    let connect = "[12:00:01] [Render thread/INFO]: Connecting to play.example.net, 25565";
    let minutes = |m: u64| Wait::from_secs(m * 60);
    let t0 = Instant::now();
    // Silent after connecting, kicked at minute 12, the game closed at 60: in, 12 minutes.
    let run = stats.ad_run("8");
    run.line_at(&state, connect, t0);
    run.line_at(
        &state,
        "[Render thread/WARN]: Client disconnected with reason: Kicked for spamming",
        t0 + minutes(12),
    );
    run.ended_at(&state, t0 + minutes(60));
    let counted = total(&state, "2026-10-22", "8");
    assert_eq!((counted.joined, counted.minutes), (1, 12));
    assert!(counted.refused.is_empty());
    // Silent, then another server at minute 12: the first one's time ends there.
    let run = stats.ad_run("9");
    run.line_at(&state, connect, t0);
    run.line_at(&state, connect, t0 + minutes(12));
    run.ended_at(&state, t0 + minutes(60));
    let counted = total(&state, "2026-10-22", "9");
    assert_eq!((counted.joined, counted.minutes), (1, 12));
}

#[test]
fn a_game_crash_counts_by_the_games_version_cause_and_system() {
    let os = usage::OSES
        .iter()
        .find(|o| **o == std::env::consts::OS)
        .unwrap_or(&"other");
    let word = usage::crash_game_word("1.21.1", Some("fabric"), "phone_memory").unwrap();
    assert_eq!(word, format!("1.21.1/fabric/phone_memory/{os}"));
    assert_eq!(
        usage::event_cap(&format!("crash_game:{word}")),
        Some(usage::MAX_CRASH_GAME)
    );
    // An unknown version or loader is `other`, as in the runs; a cause outside the words
    // goes nowhere.
    assert_eq!(
        usage::crash_game_word("my modpack/1", Some("quiltish"), "out_of_memory").unwrap(),
        format!("other/other/out_of_memory/{os}")
    );
    assert_eq!(
        usage::crash_game_word("1.21.1", None, "out_of_memory").unwrap(),
        format!("1.21.1/vanilla/out_of_memory/{os}")
    );
    assert_eq!(
        usage::crash_game_word("1.21.1", None, "Out Of Memory"),
        None
    );
    for junk in [
        "crash_game:1.21.1/fabric/phone_memory",
        "crash_game:1.21.1/fabric/phone_memory/android/x",
        "crash_game:1.21.1/quiltish/phone_memory/android",
        "crash_game:1.21.1/fabric/phone_memory/haiku",
        "crash_game:1.21.1/fabric/Phone Memory/android",
        "crash_game:/fabric/phone_memory/android",
        "crash_game:C:\\x/fabric/phone_memory/android",
    ] {
        assert_eq!(usage::event_cap(junk), None, "{junk}");
    }
}

#[test]
fn a_catalog_pack_counts_once_a_day_by_its_version_system_and_cause() {
    use usage::PackGame;
    const PACK: &str = "0B7E3C1A-2f4d-4c5e-8a9b-1c2d3e4f5a6b";
    let os = usage::OSES
        .iter()
        .find(|o| **o == std::env::consts::OS)
        .unwrap_or(&"other");
    let id = PACK.to_ascii_lowercase();
    for (step, word) in [
        (PackGame::Run, format!("run/{id}/{os}")),
        (PackGame::Menu, format!("menu/{id}/{os}")),
        (
            PackGame::Crash("out_of_memory"),
            format!("crash/{id}/{os}/out_of_memory"),
        ),
    ] {
        assert_eq!(usage::pack_game_word(PACK, step).unwrap(), word);
        assert_eq!(usage::event_cap(&format!("pack_game:{word}")), Some(1));
    }
    assert_eq!(usage::pack_game_word("My pack", PackGame::Run), None);
    assert_eq!(
        usage::pack_game_word(PACK, PackGame::Crash("Out Of Memory")),
        None
    );
    for junk in [
        format!("run/{id}"),
        format!("run/{id}/{os}/out_of_memory"),
        format!("crash/{id}/{os}"),
        format!("crash/{id}/{os}/a/b"),
        format!("crash/{id}/haiku/a"),
        format!("stop/{id}/{os}"),
        format!("run/{PACK}/{os}"),
        format!("run/../{os}"),
    ] {
        assert_eq!(
            usage::event_cap(&format!("pack_game:{junk}")),
            None,
            "{junk}"
        );
    }
}
