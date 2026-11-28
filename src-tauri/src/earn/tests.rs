use std::sync::{Arc, Mutex};

use serde_json::Value;

use super::*;
use crate::validation::MemoryPolicy;

/// Method, path, JSON body and headers of one request.
type Call = (String, String, Value, Vec<(&'static str, String)>);

/// A service with set answers per path that records each request.
#[derive(Clone, Default)]
struct Fake {
    calls: Arc<Mutex<Vec<Call>>>,
    answers: Arc<Mutex<Vec<(String, u16, Value)>>>,
}

impl Fake {
    fn answer(&self, path: &str, status: u16, body: Value) {
        let mut answers = self.answers.lock().unwrap();
        answers.retain(|(p, _, _)| p != path);
        answers.push((path.to_owned(), status, body));
    }

    fn paths(&self) -> Vec<String> {
        self.calls
            .lock()
            .unwrap()
            .iter()
            .map(|c| c.1.clone())
            .collect()
    }
}

impl Transport for Fake {
    fn call<'a>(
        &'a self,
        method: &'a str,
        path: &'a str,
        body: Option<Vec<u8>>,
        headers: Vec<(&'static str, String)>,
    ) -> Boxed<'a, Result<(u16, Vec<u8>), String>> {
        Box::pin(async move {
            let body: Value = body
                .map(|b| serde_json::from_slice(&b).unwrap())
                .unwrap_or(Value::Null);
            self.calls
                .lock()
                .unwrap()
                .push((method.to_owned(), path.to_owned(), body, headers));
            let answers = self.answers.lock().unwrap();
            let Some((_, status, body)) = answers.iter().find(|(p, _, _)| p == path) else {
                return Err("offline".to_owned());
            };
            Ok((*status, serde_json::to_vec(body).unwrap()))
        })
    }
}

/// A launcher account, signed in or not.
struct Account(Mutex<Option<&'static str>>);

impl Accounts for Account {
    fn token<'a>(&'a self, _: &'a AppState) -> Boxed<'a, Token> {
        let id = *self.0.lock().unwrap();
        Box::pin(async move {
            match id {
                Some(id) => Token::Token(format!("token-{id}")),
                None => Token::SignedOut,
            }
        })
    }

    fn signed_in(&self, _: &AppState) -> Option<String> {
        self.0.lock().unwrap().map(str::to_owned)
    }
}

fn rules() -> Value {
    json!({
        "open": false, "currency": "USD", "ratePer1000Micro": 300_000,
        "ratesPer1000Micro": { "youtube": 300_000, "shorts": 100_000, "vk": 250_000,
                               "twitch": 200_000, "telegram": 150_000, "vkpost": 50_000,
                               "rutube": 250_000, "twitchclip": 120_000 },
        "thresholdMicro": 20_000_000, "windowDays": 30, "holdDays": 7, "terms": 1,
        "payouts": [{ "id": "usdt-trc20", "coin": "USDT", "network": "TRON", "memo": false,
                      "minMicro": 20_000_000, "feeMicro": 1_000_000 }],
    })
}

fn me(joined: bool) -> Value {
    json!({
        "visible": true, "tester": true, "joined": joined, "terms": 1,
        "acceptedTerms": joined.then_some(1), "adult": joined.then_some(true),
        "status": joined.then_some("active"),
        "balanceMicro": 5_000_000, "availableMicro": 5_000_000, "pendingMicro": 0,
        "paidMicro": 0, "todayMicro": 5_000_000, "thresholdMicro": 20_000_000,
        "lines": if joined {
            json!([{ "id": 1, "at": 1_793_000_000, "kind": "adjust",
                     "amountMicro": 5_000_000, "reason": "Test money" }])
        } else { json!([]) },
        "videos": [],
    })
}

fn setup(account: Option<&'static str>) -> (tempfile::TempDir, AppState, Earn, Fake, Account) {
    let dir = tempfile::tempdir().unwrap();
    let root = crate::storage::paths::DataRoot::new(dir.path().join("data")).unwrap();
    let state = AppState::initialize(
        Ok(root),
        "0.1.0",
        MemoryPolicy::from_physical_bytes(16 * 1024 * 1024 * 1024),
        Box::new(crate::state::NoopSink),
    );
    let fake = Fake::default();
    fake.answer("/v1/rules", 200, rules());
    fake.answer("/v1/me", 200, me(false));
    let earn = Earn::new(Box::new(fake.clone()));
    (dir, state, earn, fake, Account(Mutex::new(account)))
}

#[tokio::test]
async fn a_tester_sees_the_closed_program_and_others_do_not() {
    let (_dir, state, earn, fake, account) = setup(Some("a"));
    let view = earn.view(&state, &account, false).await;
    assert!(view.shown());
    assert_eq!(view.problem, None);
    assert_eq!(view.rules.as_ref().unwrap().payouts[0].coin, "USDT");
    let rates = view.rules.as_ref().unwrap().rates_per_1000_micro.unwrap();
    assert_eq!((rates.youtube, rates.shorts), (300_000, 100_000));
    assert_eq!(rates.telegram, Some(150_000));
    assert_eq!(
        (rates.vkpost, rates.rutube, rates.twitchclip),
        (Some(50_000), Some(250_000), Some(120_000))
    );
    let calls = fake.calls.lock().unwrap().clone();
    assert_eq!(
        calls[1].3,
        vec![("authorization", "Bearer token-a".to_owned())]
    );

    let (_dir, state, earn, fake, account) = setup(Some("b"));
    let mut hidden = me(false);
    hidden["visible"] = json!(false);
    hidden["tester"] = json!(false);
    fake.answer("/v1/me", 200, hidden);
    assert!(!earn.view(&state, &account, false).await.shown());

    // Signed out: only an open program shows, and the service is asked only
    // for the rules.
    let (_dir, state, earn, fake, account) = setup(None);
    let view = earn.view(&state, &account, false).await;
    assert!(!view.shown());
    assert_eq!(view.problem, Some(Problem::SignedOut));
    assert_eq!(fake.paths(), vec!["/v1/rules"]);
    let mut open = rules();
    open["open"] = json!(true);
    fake.answer("/v1/rules", 200, open);
    assert!(earn.view(&state, &account, true).await.shown());
}

#[tokio::test]
async fn a_fresh_view_is_kept_for_the_same_account_only() {
    let (_dir, state, earn, fake, account) = setup(Some("a"));
    earn.view(&state, &account, false).await;
    earn.view(&state, &account, false).await;
    assert_eq!(fake.paths().len(), 2);
    // Another account is asked for again.
    *account.0.lock().unwrap() = Some("b");
    earn.view(&state, &account, false).await;
    assert_eq!(fake.paths().len(), 4);
    // So is a refresh.
    earn.view(&state, &account, true).await;
    assert_eq!(fake.paths().len(), 6);
    earn.forget();
    earn.view(&state, &account, false).await;
    assert_eq!(fake.paths().len(), 8);
}

#[tokio::test]
async fn an_unreachable_service_hides_earn_and_is_asked_again() {
    let (_dir, state, earn, fake, account) = setup(Some("a"));
    fake.answers.lock().unwrap().clear();
    let view = earn.view(&state, &account, false).await;
    assert!(!view.shown());
    assert_eq!(view.problem, Some(Problem::Unreachable));
    fake.answer("/v1/rules", 200, rules());
    fake.answer("/v1/me", 200, me(false));
    assert!(earn.view(&state, &account, false).await.shown());

    // An ended sign-in.
    fake.answer("/v1/me", 401, json!({ "error": "token" }));
    let view = earn.view(&state, &account, true).await;
    assert_eq!(view.problem, Some(Problem::SignInAgain));
    assert!(view.cabinet.is_none());
}

#[tokio::test]
async fn rules_of_an_older_service_have_one_price() {
    let (_dir, state, earn, fake, account) = setup(Some("a"));
    let mut older = rules();
    older.as_object_mut().unwrap().remove("ratesPer1000Micro");
    fake.answer("/v1/rules", 200, older);
    let view = earn.view(&state, &account, false).await;
    let rules = view.rules.expect("rules");
    assert_eq!(rules.rate_per_1000_micro, 300_000);
    assert_eq!(rules.rates_per_1000_micro, None);
}

#[tokio::test]
async fn junk_answers_are_refused() {
    let mut junk_rules = Vec::new();
    for (key, value) in [
        ("currency", json!("RUB")),
        ("ratePer1000Micro", json!(-1)),
        ("ratePer1000Micro", json!(100_000_001)),
        ("thresholdMicro", json!(0)),
        ("windowDays", json!(0)),
        ("holdDays", json!(91)),
        ("terms", json!(0)),
        ("open", json!("yes")),
        ("ratePer1000Micro", json!(0.5)),
        ("ratePer1000Micro", json!(1e300)),
    ] {
        let mut r = rules();
        r[key] = value;
        junk_rules.push(r);
    }
    for (kind, value) in [
        ("youtube", json!(-1)),
        ("shorts", json!(100_000_001)),
        ("vk", json!("300000")),
        ("twitch", json!(0.5)),
        ("twitch", json!(null)),
        ("telegram", json!(-1)),
        ("telegram", json!(100_000_001)),
        ("telegram", json!("1")),
        ("vkpost", json!(-1)),
        ("rutube", json!(100_000_001)),
        ("twitchclip", json!(0.5)),
    ] {
        let mut r = rules();
        r["ratesPer1000Micro"][kind] = value;
        junk_rules.push(r);
    }
    for value in [json!([300_000]), json!("300000"), json!({ "youtube": 1 })] {
        let mut r = rules();
        r["ratesPer1000Micro"] = value;
        junk_rules.push(r);
    }
    for (key, value) in [
        ("id", json!("USDT TRC20")),
        ("id", json!("")),
        ("coin", json!("usdt")),
        ("coin", json!("<script>")),
        ("network", json!("TRON\u{202e}")),
        ("network", json!("x".repeat(41))),
        ("network", json!("TRON\n")),
        ("minMicro", json!(-1)),
        ("feeMicro", json!(1_000_000_001)),
    ] {
        let mut r = rules();
        r["payouts"][0][key] = value;
        junk_rules.push(r);
    }
    let mut many = rules();
    many["payouts"] = json!(vec![rules()["payouts"][0].clone(); 33]);
    junk_rules.push(many);
    for junk in junk_rules {
        let (_dir, state, earn, fake, account) = setup(Some("a"));
        fake.answer("/v1/rules", 200, junk.clone());
        let view = earn.view(&state, &account, false).await;
        assert_eq!(view.problem, Some(Problem::Unreachable), "{junk}");
        assert!(view.rules.is_none());
    }

    let mut junk_me = Vec::new();
    for (key, value) in [
        ("balanceMicro", json!(10_000_000_000_001_i64)),
        ("terms", json!(1001)),
        ("status", json!("owner")),
        ("joined", json!(false)),
        ("thresholdMicro", json!(0)),
    ] {
        let mut m = me(true);
        m[key] = value;
        junk_me.push(m);
    }
    for (key, value) in [
        ("kind", json!("gift")),
        ("at", json!(0)),
        ("id", json!(0)),
        ("reason", json!("x".repeat(301))),
        ("reason", json!("a\u{2066}b")),
        ("amountMicro", json!(i64::MIN)),
    ] {
        let mut m = me(true);
        m["lines"][0][key] = value;
        junk_me.push(m);
    }
    let mut long = me(true);
    long["lines"] = json!(vec![me(true)["lines"][0].clone(); 201]);
    junk_me.push(long);
    for junk in junk_me {
        let (_dir, state, earn, fake, account) = setup(Some("a"));
        fake.answer("/v1/me", 200, junk.clone());
        let view = earn.view(&state, &account, false).await;
        assert_eq!(view.problem, Some(Problem::Unreachable), "{junk}");
        assert!(view.cabinet.is_none());
    }

    // Not JSON at all.
    let (_dir, state, earn, fake, account) = setup(Some("a"));
    fake.answers.lock().unwrap().clear();
    fake.answer("/v1/rules", 200, json!("<html>"));
    assert!(earn.view(&state, &account, false).await.rules.is_none());
}

#[tokio::test]
async fn joining_sends_the_terms_read_and_shows_the_cabinet() {
    let (_dir, state, earn, fake, account) = setup(Some("a"));
    fake.answer("/v1/join", 200, json!({ "joined": true }));
    fake.answer("/v1/me", 200, me(true));
    let answer = earn.join(&state, &account, 1, true).await;
    let Joined::Joined { view } = answer else {
        panic!("{answer:?}");
    };
    let cabinet = view.cabinet.unwrap();
    assert_eq!(cabinet.lines[0].reason, "Test money");
    let calls = fake.calls.lock().unwrap().clone();
    let join = calls.iter().find(|c| c.1 == "/v1/join").unwrap();
    assert_eq!(join.0, "POST");
    assert_eq!(join.2, json!({ "terms": 1, "adult": true }));
}

#[tokio::test]
async fn joining_reports_each_refusal() {
    for (status, body, expected) in [
        (403, json!({ "error": "closed" }), "closed"),
        (403, json!({ "error": "blocked" }), "blocked"),
        (401, json!({ "error": "token" }), "signInAgain"),
        (409, json!({ "error": "terms" }), "newTerms"),
        (500, json!({ "error": "store" }), "unreachable"),
        (409, json!({ "error": "other" }), "unreachable"),
    ] {
        let (_dir, state, earn, fake, account) = setup(Some("a"));
        fake.answer("/v1/join", status, body);
        let answer = earn.join(&state, &account, 1, true).await;
        assert_eq!(serde_json::to_value(&answer).unwrap()["result"], expected);
    }
    // Signed out, nothing is sent.
    let (_dir, state, earn, fake, account) = setup(None);
    assert_eq!(
        earn.join(&state, &account, 1, true).await,
        Joined::SignedOut
    );
    assert!(fake.paths().is_empty());
    // A version out of bounds is never sent: the rules are read again.
    let (_dir, state, earn, fake, account) = setup(Some("a"));
    for terms in [0, -1, 1001, i64::MAX] {
        let answer = earn.join(&state, &account, terms, true).await;
        assert!(matches!(answer, Joined::NewTerms { .. }), "{terms}");
    }
    assert!(!fake.paths().iter().any(|p| p == "/v1/join"));
}

#[test]
fn only_our_service_is_reached() {
    let ok = |url: &str| crate::net::SourcePolicy::Earn.allows(&url::Url::parse(url).unwrap());
    assert!(ok("https://earn.lapi.sh/v1/rules"));
    assert!(!ok("http://earn.lapi.sh/v1/rules"));
    assert!(!ok("https://earn.lapi.sh.example.com/v1/rules"));
    assert!(!ok("https://reviews.lapi.sh/v1/rules"));
    assert!(!crate::net::SourcePolicy::Earn.mirrored());
}

fn creator() -> Value {
    let mut me = me(true);
    me["code"] = json!("abc2345");
    me["link"] = json!("https://go.fenek.to/r/abc2345");
    me["channels"] =
        json!([{ "platform": "youtube", "title": "Ann plays", "linked": 1_793_000_000 }]);
    me["platforms"] = json!([
        { "id": "youtube", "link": true, "count": true },
        { "id": "vk", "link": false, "count": false },
    ]);
    me["videos"] = json!([video()]);
    me
}

fn video() -> Value {
    json!({
        "id": 7, "platform": "youtube", "url": "https://www.youtube.com/watch?v=dQw4w9WgXcQ",
        "title": "My review", "state": "counting", "problem": "", "note": "",
        "added": 1_793_000_000, "published": 1_792_990_000, "windowEnd": 1_795_582_000,
        "views": 1000, "earnedMicro": 300_000, "checked": 1_793_000_100, "recheckAt": null,
        "kind": "shorts",
        "level": { "permille": 1375, "from": "language:hi,clicks:300,installs:40,plays:12" },
    })
}

#[tokio::test]
async fn the_cabinet_carries_videos_channels_and_the_link() {
    let (_dir, state, earn, fake, account) = setup(Some("a"));
    fake.answer("/v1/me", 200, creator());
    let view = earn.view(&state, &account, true).await;
    let cabinet = view.cabinet.expect("a cabinet");
    assert_eq!(
        cabinet.link.as_deref(),
        Some("https://go.fenek.to/r/abc2345")
    );
    assert_eq!(cabinet.videos[0].views, 1000);
    assert_eq!(cabinet.videos[0].kind, "shorts");
    assert_eq!(
        cabinet.videos[0].level,
        Some(VideoLevel {
            permille: 1375,
            from: "language:hi,clicks:300,installs:40,plays:12".into()
        })
    );
    assert_eq!(cabinet.channels[0].title, "Ann plays");
    // An older service without these fields still reads.
    fake.answer("/v1/me", 200, me(true));
    assert!(earn.view(&state, &account, true).await.cabinet.is_some());

    for (key, value) in [
        ("link", json!("https://evil.example/r/abc2345")),
        ("code", json!("ABC2345")),
        ("code", json!("abc234")),
        (
            "channels",
            json!([{ "platform": "myspace", "title": "", "linked": 1_793_000_000 }]),
        ),
        (
            "channels",
            json!([{ "platform": "vk", "title": "a\u{202E}b", "linked": 1_793_000_000 }]),
        ),
        (
            "platforms",
            json!([{ "id": "tiktok", "link": true, "count": true }]),
        ),
    ] {
        let mut junk = creator();
        junk[key] = value.clone();
        fake.answer("/v1/me", 200, junk);
        let view = earn.view(&state, &account, true).await;
        assert_eq!(view.problem, Some(Problem::Unreachable), "{key}: {value}");
    }
    for (key, value) in [
        ("url", json!("https://evil.example/watch?v=dQw4w9WgXcQ")),
        (
            "url",
            json!("https://www.youtube.com/watch?v=dQw4w9WgXcQ&x=1"),
        ),
        ("url", json!("https://vkvideo.ru/video1_2")),
        ("url", json!("javascript:alert(1)")),
        ("state", json!("paid")),
        ("problem", json!("Some Words")),
        ("title", json!("a\nb")),
        ("note", json!("x".repeat(301))),
        ("views", json!(-1)),
        ("earnedMicro", json!(1e20)),
        ("added", json!(0)),
        ("id", json!(0)),
        ("kind", json!("tiktok")),
        ("kind", json!("Shorts")),
        ("kind", json!("shorts\n")),
        ("kind", json!(1)),
        ("level", json!({ "permille": -1, "from": "" })),
        ("level", json!({ "permille": 20_001, "from": "" })),
        ("level", json!({ "permille": 1000, "from": "language:HI" })),
        (
            "level",
            json!({ "permille": 1000, "from": "language:hi,language:en" }),
        ),
        ("level", json!({ "permille": 1000, "from": "clicks:-3" })),
        (
            "level",
            json!({ "permille": 1000, "from": "clicks:1234567890" }),
        ),
        ("level", json!({ "permille": 1000, "from": "views:3" })),
        ("level", json!({ "permille": 1000, "from": "clicks:3," })),
        ("level", json!({ "permille": 1000, "from": "<b>" })),
        ("level", json!({ "permille": 1000 })),
    ] {
        let mut junk = creator();
        junk["videos"][0][key] = value.clone();
        fake.answer("/v1/me", 200, junk);
        let view = earn.view(&state, &account, true).await;
        assert_eq!(view.problem, Some(Problem::Unreachable), "{key}: {value}");
    }
}

#[test]
fn only_the_programs_own_video_addresses_open() {
    assert!(video_url(
        "youtube",
        "https://www.youtube.com/watch?v=dQw4w9WgXcQ"
    ));
    assert!(video_url("vk", "https://vkvideo.ru/video-12_34"));
    assert!(video_url("twitch", "https://www.twitch.tv/videos/123"));
    assert!(video_url("telegram", "https://t.me/ann_plays/42"));
    assert!(video_url("vkpost", "https://vk.com/wall-12_34"));
    assert!(video_url(
        "rutube",
        "https://rutube.ru/video/9ae8e8a6dc58bdad66190475f9872ecd/"
    ));
    assert!(video_url(
        "twitchclip",
        "https://clips.twitch.tv/Brave-Owl_1"
    ));
    for (platform, url) in [
        ("vk", "https://www.youtube.com/watch?v=dQw4w9WgXcQ"),
        ("youtube", "https://www.youtube.com/watch?v=dQw4w9WgXc"),
        ("youtube", "https://www.youtube.com/watch?v=dQw4w9WgXcQ#x"),
        ("vk", "https://vkvideo.ru/video-12_34/../x"),
        ("vk", "https://vkvideo.ru/video--1_2"),
        ("twitch", "https://www.twitch.tv/videos/12a"),
        ("tiktok", "https://www.tiktok.com/@a/video/1"),
        ("telegram", "https://t.me/AnnPlays/42"),
        ("telegram", "https://t.me/ann/42"),
        ("telegram", "https://t.me/annplays/042"),
        ("telegram", "https://t.me/annplays/42/1"),
        ("telegram", "https://t.me/c/1234567890/42"),
        ("telegram", "https://t.me/annplays/42?x=1"),
        ("telegram", "https://t.me.evil.example/annplays/42"),
        ("youtube", "https://t.me/annplays/42"),
        ("vkpost", "https://vk.com/wall-012_34"),
        ("vkpost", "https://vk.com/video-12_34"),
        ("vkpost", "https://vk.com/wall-12_34?x"),
        (
            "rutube",
            "https://rutube.ru/video/9ae8e8a6dc58bdad66190475f9872ecd",
        ),
        (
            "rutube",
            "https://rutube.ru/video/9AE8E8A6DC58BDAD66190475F9872ECD/",
        ),
        ("twitchclip", "https://clips.twitch.tv/a/b"),
        ("twitchclip", "https://clips.twitch.tv/"),
        ("vk", "https://vk.com/wall-12_34"),
    ] {
        assert!(!video_url(platform, url), "{platform} {url}");
    }
}

#[test]
fn a_sign_in_must_be_the_platforms_own_and_come_back_to_the_service() {
    let back =
        |p: &str| format!("redirect_uri=https%3A%2F%2Fearn.lapi.sh%2Fv1%2Flinks%2F{p}%2Fcallback");
    assert!(
        sign_in_url(
            "youtube",
            &format!(
                "https://accounts.google.com/o/oauth2/v2/auth?client_id=x&{}",
                back("youtube")
            )
        )
        .is_some()
    );
    assert!(
        sign_in_url(
            "twitch",
            &format!("https://id.twitch.tv/oauth2/authorize?{}", back("twitch"))
        )
        .is_some()
    );
    for (platform, url) in [
        (
            "youtube",
            format!("https://id.vk.com/authorize?{}", back("youtube")),
        ),
        (
            "vk",
            format!("https://id.vk.com/authorize?{}", back("twitch")),
        ),
        (
            "vk",
            "https://id.vk.com/authorize?redirect_uri=https%3A%2F%2Fevil.example%2F".to_owned(),
        ),
        ("vk", format!("http://id.vk.com/authorize?{}", back("vk"))),
        (
            "vk",
            format!("https://id.vk.com:8443/authorize?{}", back("vk")),
        ),
        (
            "vk",
            format!("https://u:p@id.vk.com/authorize?{}", back("vk")),
        ),
        (
            "vk",
            format!("https://id.vk.com/authorize/x?{}", back("vk")),
        ),
        (
            "myspace",
            format!("https://id.vk.com/authorize?{}", back("vk")),
        ),
    ] {
        assert!(sign_in_url(platform, &url).is_none(), "{platform} {url}");
    }
}

#[tokio::test]
async fn sending_videos_and_checks_say_what_happened() {
    let (_dir, state, earn, fake, account) = setup(Some("a"));
    fake.answer("/v1/videos", 200, creator());
    let done = earn
        .add_video(&state, &account, " https://youtu.be/dQw4w9WgXcQ ")
        .await;
    let VideoDone::Done { view } = done else {
        panic!("{done:?}")
    };
    assert_eq!(view.cabinet.unwrap().videos.len(), 1);
    let calls = fake.calls.lock().unwrap().clone();
    let sent = calls.iter().find(|c| c.1 == "/v1/videos").unwrap();
    assert_eq!(sent.2, json!({ "url": "https://youtu.be/dQw4w9WgXcQ" }));

    for (status, body, expected) in [
        (422, json!({ "error": "not-a-video" }), VideoDone::NotAVideo),
        (422, json!({ "error": "later" }), VideoDone::Later),
        (409, json!({ "error": "taken" }), VideoDone::Taken),
        (429, json!({ "error": "too-many" }), VideoDone::TooMany),
        (403, json!({ "error": "not-joined" }), VideoDone::NotJoined),
        (403, json!({ "error": "closed" }), VideoDone::Closed),
        (401, json!({ "error": "token" }), VideoDone::SignInAgain),
        (500, json!({}), VideoDone::Unreachable),
        (200, json!({ "junk": true }), VideoDone::Unreachable),
    ] {
        fake.answer("/v1/videos", status, body);
        assert_eq!(
            earn.add_video(&state, &account, "https://youtu.be/x").await,
            expected
        );
    }
    // Junk never leaves the launcher.
    let before = fake.paths().len();
    for junk in [
        "",
        "   ",
        &"a".repeat(501),
        "https://youtu.be/x\nHost: evil",
    ] {
        assert_eq!(
            earn.add_video(&state, &account, junk).await,
            VideoDone::NotAVideo
        );
    }
    assert_eq!(earn.recheck(&state, &account, 0).await, VideoDone::Missing);
    assert_eq!(earn.recheck(&state, &account, -5).await, VideoDone::Missing);
    assert_eq!(fake.paths().len(), before);

    fake.answer(
        "/v1/videos/7/recheck",
        429,
        json!({ "error": "wait", "retryAt": 1_793_003_600 }),
    );
    assert_eq!(
        earn.recheck(&state, &account, 7).await,
        VideoDone::Wait {
            retry_at: 1_793_003_600
        }
    );
    fake.answer("/v1/videos/7/recheck", 503, json!({ "error": "not-ready" }));
    assert_eq!(earn.recheck(&state, &account, 7).await, VideoDone::NotReady);
    *account.0.lock().unwrap() = None;
    assert_eq!(
        earn.recheck(&state, &account, 7).await,
        VideoDone::SignedOut
    );
}

#[tokio::test]
async fn linking_opens_only_the_platforms_sign_in() {
    let (_dir, state, earn, fake, account) = setup(Some("a"));
    let good = "https://id.twitch.tv/oauth2/authorize?client_id=x&redirect_uri=https%3A%2F%2Fearn.lapi.sh%2Fv1%2Flinks%2Ftwitch%2Fcallback&state=s";
    fake.answer("/v1/links/twitch/start", 200, json!({ "url": good }));
    assert_eq!(
        earn.link_channel(&state, &account, "twitch")
            .await
            .unwrap()
            .as_str(),
        good
    );
    fake.answer(
        "/v1/links/twitch/start",
        200,
        json!({ "url": "https://evil.example/?redirect_uri=x" }),
    );
    assert_eq!(
        earn.link_channel(&state, &account, "twitch").await,
        Err(LinkStart::Unreachable)
    );
    fake.answer(
        "/v1/links/twitch/start",
        503,
        json!({ "error": "not-ready" }),
    );
    assert_eq!(
        earn.link_channel(&state, &account, "twitch").await,
        Err(LinkStart::NotReady)
    );
    let before = fake.paths().len();
    assert_eq!(
        earn.link_channel(&state, &account, "../me").await,
        Err(LinkStart::NotReady)
    );
    assert_eq!(fake.paths().len(), before);
}

const TX: &str = "9f0c3a8e0b5d4c2a1f6e7d8c9b0a1f2e3d4c5b6a7f8e9d0c1b2a3f4e5d6c7b8a";

fn withdrawal() -> Value {
    json!({
        "id": 3, "rail": "usdt-trc20", "coin": "USDT", "network": "TRON",
        "address": "TR7NHqjeKQxGTCi8q8ZY4pL8otSzgjLj6t", "memo": "",
        "amountMicro": 25_000_000, "feeMicro": 1_000_000, "state": "sent",
        "asked": 1_793_000_000, "done": 1_793_003_600, "tx": TX,
        "txUrl": format!("https://tronscan.org/#/transaction/{TX}"),
        "coinAmount": "24", "note": "",
    })
}

fn paying() -> Value {
    let mut cabinet = creator();
    cabinet["payingMicro"] = json!(0);
    cabinet["paidMicro"] = json!(25_000_000);
    cabinet["payouts"] = json!([withdrawal()]);
    cabinet
}

#[tokio::test]
async fn the_cabinet_carries_payouts_with_their_transactions() {
    let (_dir, state, earn, fake, account) = setup(Some("a"));
    fake.answer("/v1/me", 200, paying());
    let view = earn.view(&state, &account, true).await;
    let cabinet = view.cabinet.unwrap();
    assert_eq!(cabinet.payouts[0].tx.as_deref(), Some(TX));
    assert_eq!(cabinet.paid_micro, 25_000_000);

    for (key, value) in [
        ("state", json!("stolen")),
        ("amountMicro", json!(0)),
        ("feeMicro", json!(25_000_000)),
        ("address", json!("TR7N hqje")),
        ("memo", json!("<b>")),
        ("rail", json!("../x")),
        ("coin", json!("usdt")),
        ("tx", json!("abc def")),
        // An explorer address that is not the transaction's, or not an explorer.
        (
            "txUrl",
            json!(format!("https://tronscan.org/#/transaction/{TX}x")),
        ),
        ("txUrl", json!(format!("https://etherscan.io/tx/{TX}"))),
        (
            "txUrl",
            json!(format!("https://evil.example/#/transaction/{TX}")),
        ),
        ("coinAmount", json!("24 USDT")),
        ("note", json!("a\u{202e}b")),
        ("done", json!(5)),
    ] {
        let mut junk = paying();
        junk["payouts"][0][key] = value.clone();
        fake.answer("/v1/me", 200, junk);
        let view = earn.view(&state, &account, true).await;
        assert!(view.cabinet.is_none(), "{key} {value}");
    }
    let mut no_tx = paying();
    no_tx["payouts"][0]["tx"] = Value::Null;
    fake.answer("/v1/me", 200, no_tx);
    assert!(earn.view(&state, &account, true).await.cabinet.is_none());
    let mut many = paying();
    many["payouts"] = json!(vec![withdrawal(); 33]);
    fake.answer("/v1/me", 200, many);
    assert!(earn.view(&state, &account, true).await.cabinet.is_none());
}

#[tokio::test]
async fn asking_for_a_payout_and_cancelling_it_say_what_happened() {
    let (_dir, state, earn, fake, account) = setup(Some("a"));
    fake.answer("/v1/payouts", 200, paying());
    let done = earn
        .payout(
            &state,
            &account,
            "usdt-trc20",
            " TR7NHqjeKQxGTCi8q8ZY4pL8otSzgjLj6t ",
            "",
            25_000_000,
        )
        .await;
    let PayoutDone::Done { view } = done else {
        panic!("{done:?}")
    };
    assert_eq!(view.cabinet.unwrap().payouts.len(), 1);
    let calls = fake.calls.lock().unwrap().clone();
    let sent = calls.iter().find(|c| c.1 == "/v1/payouts").unwrap();
    assert_eq!(
        sent.2,
        json!({ "rail": "usdt-trc20", "address": "TR7NHqjeKQxGTCi8q8ZY4pL8otSzgjLj6t",
                "memo": "", "amountMicro": 25_000_000 })
    );

    for (status, body, expected) in [
        (422, json!({ "error": "address" }), PayoutDone::Address),
        (422, json!({ "error": "memo" }), PayoutDone::Memo),
        (422, json!({ "error": "rail" }), PayoutDone::Rail),
        (
            422,
            json!({ "error": "below-minimum" }),
            PayoutDone::BelowMinimum,
        ),
        (409, json!({ "error": "short" }), PayoutDone::Short),
        (409, json!({ "error": "open" }), PayoutDone::Open),
        (409, json!({ "error": "terms" }), PayoutDone::Terms),
        (
            429,
            json!({ "error": "too many requests" }),
            PayoutDone::TooMany,
        ),
        (403, json!({ "error": "blocked" }), PayoutDone::Blocked),
        (403, json!({ "error": "held" }), PayoutDone::Held),
        (403, json!({ "error": "closed" }), PayoutDone::Closed),
        (401, json!({ "error": "token" }), PayoutDone::SignInAgain),
        (200, json!({ "junk": true }), PayoutDone::Unreachable),
    ] {
        fake.answer("/v1/payouts", status, body);
        assert_eq!(
            earn.payout(&state, &account, "usdt-trc20", "T1", "", 20_000_000)
                .await,
            expected
        );
    }
    // Junk never leaves the launcher.
    let before = fake.paths().len();
    for (rail, address, memo, amount, expected) in [
        ("../me", "T1", "", 1, PayoutDone::Rail),
        ("usdt-trc20", "", "", 1, PayoutDone::Address),
        ("usdt-trc20", "T1 T2", "", 1, PayoutDone::Address),
        ("usdt-trc20", "T1\n", "x\ny", 1, PayoutDone::Memo),
        ("usdt-trc20", "адрес", "", 1, PayoutDone::Address),
        ("usdt-trc20", &"T".repeat(101), "", 1, PayoutDone::Address),
        ("usdt-trc20", "T1", "a b", 1, PayoutDone::Memo),
        ("usdt-trc20", "T1", "", 0, PayoutDone::BelowMinimum),
        ("usdt-trc20", "T1", "", -1, PayoutDone::BelowMinimum),
        ("usdt-trc20", "T1", "", i64::MAX, PayoutDone::BelowMinimum),
    ] {
        assert_eq!(
            earn.payout(&state, &account, rail, address, memo, amount)
                .await,
            expected,
            "{address:?} {memo:?} {amount}"
        );
    }
    assert_eq!(
        earn.cancel_payout(&state, &account, 0).await,
        PayoutDone::Missing
    );
    assert_eq!(fake.paths().len(), before);

    fake.answer("/v1/payouts/3/cancel", 409, json!({ "error": "state" }));
    assert_eq!(
        earn.cancel_payout(&state, &account, 3).await,
        PayoutDone::State
    );
    fake.answer("/v1/payouts/3/cancel", 404, json!({ "error": "payout" }));
    assert_eq!(
        earn.cancel_payout(&state, &account, 3).await,
        PayoutDone::Missing
    );
    *account.0.lock().unwrap() = None;
    assert_eq!(
        earn.cancel_payout(&state, &account, 3).await,
        PayoutDone::SignedOut
    );
}

#[test]
fn only_explorers_transactions_open() {
    assert!(any_tx_url(&format!(
        "https://tronscan.org/#/transaction/{TX}"
    )));
    assert!(any_tx_url(&format!("https://etherscan.io/tx/0x{TX}")));
    for junk in [
        format!("https://tronscan.org/#/address/{TX}"),
        format!("https://etherscan.io/tx/{TX}/../../login"),
        format!("http://etherscan.io/tx/{TX}"),
        format!("https://etherscan.io.evil.example/tx/{TX}"),
        "https://etherscan.io/tx/".to_owned(),
        format!("https://evil.example/tx/{TX}"),
    ] {
        assert!(!any_tx_url(&junk), "{junk}");
    }
    for good in [
        format!("https://tronscan.org/#/transaction/{TX}"),
        format!("https://mempool.space/tx/{TX}"),
    ] {
        assert!(crate::external::check_allowed(&good).is_ok(), "{good}");
    }
    assert!(crate::external::check_allowed("https://mempool.space/address/x").is_err());
}

#[test]
fn the_creators_code_comes_from_the_files_name_only_when_it_is_one() {
    for (name, code) in [
        ("Launcher_0.2.0_amd64.r-abc2345.AppImage", "abc2345"),
        ("Launcher_0.2.0_amd64.r-abc2345 (2).AppImage", "abc2345"),
        ("Launcher_0.2.0_x64-setup.r-zzzzzzz.exe", "zzzzzzz"),
    ] {
        assert_eq!(creator_in_name(name).as_deref(), Some(code), "{name}");
    }
    for name in [
        "Launcher_0.2.0_amd64.AppImage",
        "Launcher.r-abc234.AppImage",
        "Launcher.r-Abc2345.AppImage",
        "Launcher.r-abc0345.AppImage",
        "Launcher.r-abc2345 (1x).AppImage",
        "Launcher.r-abc2345",
        "",
    ] {
        assert_eq!(creator_in_name(name), None, "{name}");
    }
    assert_eq!(
        creator_in_name(&format!("{}.r-abc2345.exe", "a".repeat(300))),
        None
    );
    assert!(creator_code("abc2345"));
    for bad in ["", "abc234", "abc23456", "abc 345", "abc2345\n", "абв2345"] {
        assert!(!creator_code(bad), "{bad:?}");
    }
}

#[tokio::test]
async fn a_launcher_by_a_creators_code_tells_its_install_and_first_game_once() {
    let (_dir, state, earn, fake, account) = setup(None);
    // Nothing to tell without a code.
    earn.tell_arrival(&state, &account, Arrival::Install).await;
    assert!(fake.paths().is_empty());
    state
        .edit_settings(|s| s.creator_code = Some("abc2345".to_owned()))
        .unwrap();
    // The service unreachable: told next time.
    earn.tell_arrival(&state, &account, Arrival::Install).await;
    assert!(!state.settings().creator_install_told);
    fake.answer("/v1/arrivals", 200, json!({ "ok": true }));
    earn.tell_arrival(&state, &account, Arrival::Install).await;
    earn.tell_arrival(&state, &account, Arrival::Install).await;
    let calls = fake.calls.lock().unwrap().clone();
    let arrivals: Vec<_> = calls.iter().filter(|c| c.1 == "/v1/arrivals").collect();
    assert_eq!(arrivals.len(), 2);
    assert_eq!(
        arrivals[1].2,
        json!({ "code": "abc2345", "step": "install" })
    );
    // An install goes without the account.
    assert!(arrivals[1].3.is_empty());
    assert!(state.settings().creator_install_told);

    // A first game waits for a launcher account, then goes with its token, once.
    earn.tell_arrival(&state, &account, Arrival::Play).await;
    assert!(!state.settings().creator_play_told);
    *account.0.lock().unwrap() = Some("a");
    earn.tell_arrival(&state, &account, Arrival::Play).await;
    earn.tell_arrival(&state, &account, Arrival::Play).await;
    let calls = fake.calls.lock().unwrap().clone();
    let plays: Vec<_> = calls
        .iter()
        .filter(|c| c.1 == "/v1/arrivals" && c.2["step"] == "play")
        .collect();
    assert_eq!(plays.len(), 1);
    assert_eq!(
        plays[0].3,
        vec![("authorization", "Bearer token-a".to_owned())]
    );
    assert!(state.settings().creator_play_told);
}

#[tokio::test]
async fn nothing_is_told_with_the_statistics_off_or_a_code_not_of_its_form() {
    let (_dir, state, earn, fake, account) = setup(Some("a"));
    fake.answer("/v1/arrivals", 200, json!({ "ok": true }));
    state
        .edit_settings(|s| {
            s.creator_code = Some("abc2345".to_owned());
            s.stats = false;
        })
        .unwrap();
    earn.tell_arrival(&state, &account, Arrival::Install).await;
    earn.tell_arrival(&state, &account, Arrival::Play).await;
    assert!(fake.paths().is_empty());
    state
        .edit_settings(|s| {
            s.stats = true;
            s.creator_code = Some("../../x".to_owned());
        })
        .unwrap();
    earn.tell_arrival(&state, &account, Arrival::Install).await;
    assert!(fake.paths().is_empty());
    // A code the service refuses is not tried again.
    state
        .edit_settings(|s| s.creator_code = Some("zzzzzzz".to_owned()))
        .unwrap();
    fake.answer("/v1/arrivals", 400, json!({ "error": "code" }));
    earn.tell_arrival(&state, &account, Arrival::Install).await;
    earn.tell_arrival(&state, &account, Arrival::Install).await;
    assert_eq!(fake.paths().len(), 1);
}
