use std::collections::HashMap;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::{Arc, Mutex};

use serde_json::json;

use super::api::{self, Api, Fault, Status};
use super::words::{self, Words};
use super::*;
use crate::auth::test_server::{Recorded, TestServer};

const ID: &str = "0123456789abcdef0123456789abcdef";

type Routes = Arc<Mutex<HashMap<String, (u16, String)>>>;

async fn server(routes: &Routes) -> TestServer {
    let r = Arc::clone(routes);
    TestServer::start(Arc::new(move |req: &Recorded| {
        r.lock()
            .unwrap()
            .get(&format!("{} {}", req.method, req.path))
            .cloned()
            .unwrap_or((404, "{}".into()))
    }))
    .await
}

fn routes(list: &[(&str, u16, serde_json::Value)]) -> Routes {
    Arc::new(Mutex::new(
        list.iter()
            .map(|(k, s, b)| ((*k).to_owned(), (*s, b.to_string())))
            .collect(),
    ))
}

// ---- the rule and the wire --------------------------------------------------

#[test]
fn only_minecrafts_rule_makes_a_nick() {
    for good in ["Abc", "Swift_Fox_42", "a_b", "ABCDEFGHIJKLMNOP"] {
        assert!(api::is_nick(good), "{good}");
    }
    for bad in [
        "",
        "ab",
        "ABCDEFGHIJKLMNOPQ",
        "a/b",
        "..",
        "../x",
        "a%2F",
        "a b",
        "Маша",
        "nick😀",
        "a?b=c",
        "a#b",
        "a\nb",
        "a-b",
        "a.b",
    ] {
        assert!(!api::is_nick(bad), "{bad:?}");
    }
}

#[tokio::test]
async fn availability_is_read_and_junk_refused() {
    let r = routes(&[
        (
            "GET /minecraft/profile/name/Free_1/available",
            200,
            json!({"status": "AVAILABLE"}),
        ),
        (
            "GET /minecraft/profile/name/Taken/available",
            200,
            json!({"status": "DUPLICATE"}),
        ),
        (
            "GET /minecraft/profile/name/Rude/available",
            200,
            json!({"status": "NOT_ALLOWED"}),
        ),
        (
            "GET /minecraft/profile/name/Junk/available",
            200,
            json!({"status": "MAYBE"}),
        ),
        (
            "GET /minecraft/profile/name/Often/available",
            429,
            json!({}),
        ),
        (
            "GET /minecraft/profile/name/Expired/available",
            401,
            json!({}),
        ),
        (
            "GET /minecraft/profile/name/Huge/available",
            200,
            json!({"status": "x".repeat(api::MAX_BYTES)}),
        ),
    ]);
    let s = server(&r).await;
    let a = Api::local(&s.base);
    assert_eq!(a.available("t", "Free_1").await, Ok(Status::Available));
    assert_eq!(a.available("t", "Taken").await, Ok(Status::Taken));
    assert_eq!(a.available("t", "Rude").await, Ok(Status::NotAllowed));
    assert_eq!(a.available("t", "Junk").await, Err(Fault::Junk));
    assert_eq!(a.available("t", "Often").await, Err(Fault::RateLimited));
    assert_eq!(a.available("t", "Expired").await, Err(Fault::Unauthorized));
    assert_eq!(a.available("t", "Huge").await, Err(Fault::Junk));
    assert_eq!(a.available("t", "Missing").await, Err(Fault::Unavailable));
    // A nick off the rule is never asked about: no request leaves.
    let before = s.requests.lock().unwrap().len();
    for bad in ["../profile", "a b", "Маша", "a%2Fb", "x/../../y", "😀😀😀"] {
        assert_eq!(a.available("t", bad).await, Ok(Status::NotAllowed));
        assert_eq!(a.create("t", bad).await, Err(Fault::NotAllowed));
        assert_eq!(a.change("t", bad).await, Err(Fault::NotAllowed));
    }
    assert_eq!(s.requests.lock().unwrap().len(), before);
    // The token goes as a bearer only.
    let first = s.requests.lock().unwrap()[0].clone();
    assert_eq!(first.headers.get("authorization").unwrap(), "Bearer t");
}

#[tokio::test]
async fn making_and_changing_say_why_they_failed() {
    let r = routes(&[
        (
            "POST /minecraft/profile",
            200,
            json!({"id": ID, "name": "Swift_Fox", "skins": []}),
        ),
        (
            "PUT /minecraft/profile/name/Taken",
            403,
            json!({"details": {"status": "DUPLICATE"}}),
        ),
        (
            "PUT /minecraft/profile/name/Rude",
            400,
            json!({"details": {"status": "NOT_ALLOWED"}}),
        ),
        (
            "PUT /minecraft/profile/name/Soon",
            403,
            json!({"error": "x"}),
        ),
        (
            "PUT /minecraft/profile/name/Other_Id",
            200,
            json!({"id": "../../x", "name": "Other_Id"}),
        ),
        (
            "GET /minecraft/profile/namechange",
            200,
            json!({"changedAt": "2026-11-10T10:00:00Z", "createdAt": "2020-01-01T00:00:00Z",
                   "nameChangeAllowed": false}),
        ),
    ]);
    let s = server(&r).await;
    let a = Api::local(&s.base);
    let made = a.create("t", "Swift_Fox").await.unwrap();
    assert_eq!(made.id, ID);
    assert_eq!(made.name, "Swift_Fox");
    let sent = s.requests.lock().unwrap()[0].body.clone();
    assert_eq!(
        serde_json::from_str::<serde_json::Value>(&sent).unwrap(),
        json!({"profileName": "Swift_Fox"})
    );
    assert_eq!(a.change("t", "Taken").await, Err(Fault::Taken));
    assert_eq!(a.change("t", "Rude").await, Err(Fault::NotAllowed));
    assert_eq!(a.change("t", "Soon").await, Err(Fault::TooSoon));
    assert_eq!(a.change("t", "Other_Id").await, Err(Fault::Junk));
    let info = a.change_info("t").await.unwrap();
    assert!(!info.allowed);
    assert_eq!(
        info.changed_at,
        Some(
            chrono::DateTime::parse_from_rfc3339("2026-11-10T10:00:00Z")
                .unwrap()
                .timestamp()
        )
    );
    // A child account's refusal, a duplicate while making, a rule.
    r.lock().unwrap().insert(
        "POST /minecraft/profile".into(),
        (403, json!({"errorMessage": "x"}).to_string()),
    );
    assert_eq!(a.create("t", "Swift_Fox").await, Err(Fault::Refused));
    r.lock().unwrap().insert(
        "POST /minecraft/profile".into(),
        (400, json!({"details": {"status": "DUPLICATE"}}).to_string()),
    );
    assert_eq!(a.create("t", "Swift_Fox").await, Err(Fault::Taken));
    r.lock()
        .unwrap()
        .insert("POST /minecraft/profile".into(), (503, "{}".into()));
    assert_eq!(a.create("t", "Swift_Fox").await, Err(Fault::Unavailable));
}

// ---- the words ----------------------------------------------------------------

#[test]
fn the_repositorys_words_are_read_and_make_nicks() {
    let data: serde_json::Value =
        serde_json::from_str(include_str!("../../../shared/nick-words.json")).unwrap();
    let w = words::read(&data).expect("the repository's words");
    assert!(w.adjectives.len() > 20 && w.nouns.len() > 20);
    for _ in 0..200 {
        for nick in w.candidates(6) {
            assert!(api::is_nick(&nick), "{nick}");
            assert!(!w.rude(&nick), "{nick}");
        }
    }
    // No joined pair of the repository's words holds a stop word by chance.
    for a in &w.adjectives {
        for n in &w.nouns {
            assert!(!w.rude(&format!("{a}{n}")), "{a}{n}");
        }
    }
    assert!(!words::current().adjectives.is_empty());
}

#[test]
fn a_real_name_with_an_age_gets_the_hint() {
    let w = Words {
        adjectives: vec!["Swift".into()],
        nouns: vec!["Fox".into()],
        stop: vec!["badword".into()],
        names: vec!["masha".into(), "ivan".into()],
    };
    for personal in ["Masha_2015", "ivan12", "IVAN_7", "xMasha2009x"] {
        assert!(w.personal(personal), "{personal}");
    }
    for not in ["Masha", "SwiftFox_42", "Ivanhoe", "Fox2015", "Masha_123456"] {
        assert!(!w.personal(not), "{not}");
    }
    assert!(w.rude("xxBadWordxx"));
}

#[test]
fn junk_words_fall_back_to_the_built_in_ones() {
    let fine = json!({"adjectives": ["Swift"], "nouns": ["Fox"], "stop": [], "names": []});
    assert!(words::read(&fine).is_some());
    for junk in [
        json!([]),
        json!({"adjectives": [], "nouns": ["Fox"], "stop": [], "names": []}),
        json!({"adjectives": ["Swift"], "nouns": ["Fox"], "stop": []}),
        json!({"adjectives": ["Sw ift"], "nouns": ["Fox"], "stop": [], "names": []}),
        json!({"adjectives": ["Swift"], "nouns": ["../x"], "stop": [], "names": []}),
        json!({"adjectives": ["Swift"], "nouns": ["Лиса"], "stop": [], "names": []}),
        json!({"adjectives": ["Swift"], "nouns": ["Fox"], "stop": ["BAD"], "names": []}),
        json!({"adjectives": ["Swift"], "nouns": ["Fox"], "stop": [], "names": ["ali"]}),
        json!({"adjectives": vec!["Ab"; 2_001], "nouns": ["Fox"], "stop": [], "names": []}),
        json!({"adjectives": ["Swift"], "nouns": ["Fox"], "stop": [], "names": [], "x": 1}),
    ] {
        assert_eq!(words::read(&junk), None, "{junk}");
    }
}

// ---- earlier nicks --------------------------------------------------------------

#[test]
fn earlier_nicks_are_kept_bounded_and_checked() {
    let dir = tempfile::tempdir().unwrap();
    assert!(history::file(dir.path(), "../x").is_none());
    let file = history::file(dir.path(), ID).unwrap();
    for i in 0..15 {
        history::remember(&file, &format!("Nick_{i}"), "Now_Nick").unwrap();
    }
    let kept = history::load(&file);
    assert_eq!(kept.len(), history::KEPT);
    assert_eq!(kept[0], "Nick_14");
    history::remember(&file, "Nick_10", "Now_Nick").unwrap();
    assert_eq!(history::load(&file)[0], "Nick_10");
    assert_eq!(
        history::load(&file)
            .iter()
            .filter(|n| *n == "Nick_10")
            .count(),
        1
    );
    // Junk read back is dropped.
    std::fs::write(&file, json!(["../x", "Good_One", "a b", 5]).to_string()).unwrap();
    assert!(history::load(&file).is_empty());
    std::fs::write(&file, json!(["../x", "Good_One", "good_one"]).to_string()).unwrap();
    assert_eq!(history::load(&file), vec!["Good_One"]);
    std::fs::write(&file, vec![b' '; 10_000]).unwrap();
    assert!(history::load(&file).is_empty());
}

// ---- the service -------------------------------------------------------------------

struct FakeHost {
    waiting: Mutex<bool>,
    /// The check after a nick is made fails.
    unchecked: bool,
    accounts: Mutex<Vec<(String, String)>>,
    root: tempfile::TempDir,
    counted: Mutex<Vec<&'static str>>,
    tokens: AtomicUsize,
    fresh: AtomicUsize,
}

impl Host for Arc<FakeHost> {
    fn token(
        &self,
        _profile_id: Option<&str>,
        fresh: bool,
    ) -> BoxFuture<'_, Result<SecretString, TokenProblem>> {
        self.tokens.fetch_add(1, Ordering::SeqCst);
        if fresh {
            self.fresh.fetch_add(1, Ordering::SeqCst);
        }
        Box::pin(async move { Ok(SecretString::new(if fresh { "fresh" } else { "old" })) })
    }
    fn waiting(&self) -> bool {
        *self.waiting.lock().unwrap()
    }
    fn accounts(&self) -> Vec<(String, String)> {
        self.accounts.lock().unwrap().clone()
    }
    fn created(&self) -> BoxFuture<'_, Result<(), TokenProblem>> {
        Box::pin(async move {
            if self.unchecked {
                return Err(TokenProblem::Network);
            }
            *self.waiting.lock().unwrap() = false;
            Ok(())
        })
    }
    fn renamed(&self, profile_id: &str, name: &str) {
        for a in self.accounts.lock().unwrap().iter_mut() {
            if a.0 == profile_id {
                a.1 = name.to_owned();
            }
        }
    }
    fn root(&self) -> Option<PathBuf> {
        Some(self.root.path().to_path_buf())
    }
    fn count(&self, word: &'static str) {
        assert!(crate::stats::usage::NICK.contains(&word), "{word}");
        self.counted.lock().unwrap().push(word);
    }
    fn now(&self) -> i64 {
        1_800_000_000
    }
}

fn host(waiting: bool) -> Arc<FakeHost> {
    Arc::new(FakeHost {
        waiting: Mutex::new(waiting),
        unchecked: false,
        accounts: Mutex::new(vec![(ID.to_owned(), "Old_Nick".to_owned())]),
        root: tempfile::tempdir().unwrap(),
        counted: Mutex::default(),
        tokens: AtomicUsize::new(0),
        fresh: AtomicUsize::new(0),
    })
}

#[tokio::test]
async fn a_waiting_sign_in_gets_its_nick_and_a_saved_one_changes_it() {
    let r = routes(&[
        (
            "POST /minecraft/profile",
            200,
            json!({"id": ID, "name": "Swift_Fox"}),
        ),
        (
            "PUT /minecraft/profile/name/Brave_Otter",
            200,
            json!({"id": ID, "name": "Brave_Otter"}),
        ),
        (
            "GET /minecraft/profile/namechange",
            200,
            json!({"changedAt": "2026-11-10T10:00:00Z", "nameChangeAllowed": true}),
        ),
    ]);
    let s = server(&r).await;
    let h = host(true);
    let nick = Nick::new(Api::local(&s.base), Box::new(Arc::clone(&h)));
    let view = nick.view(None).await.unwrap();
    assert_eq!(view.profile_id, None);
    let made = nick.create("Swift_Fox", true).await.unwrap();
    assert_eq!(made.current.as_deref(), Some("Swift_Fox"));
    assert!(!h.waiting());
    // Nothing waits any more: a second make is refused without a request.
    let asked = s.requests.lock().unwrap().len();
    assert_eq!(
        nick.create("Swift_Fox", false).await,
        Err(Problem::NoAccount)
    );
    assert_eq!(s.requests.lock().unwrap().len(), asked);

    let view = nick.view(Some(ID)).await.unwrap();
    assert!(view.change_allowed);
    assert_eq!(view.current.as_deref(), Some("Old_Nick"));
    let changed = nick.change(ID, "Brave_Otter", false).await.unwrap();
    assert_eq!(changed.current.as_deref(), Some("Brave_Otter"));
    assert_eq!(changed.earlier, vec!["Old_Nick"]);
    assert_eq!(h.accounts()[0].1, "Brave_Otter");
    assert_eq!(
        *h.counted.lock().unwrap(),
        vec!["opened", "created", "suggested", "opened", "changed"]
    );
    // An account that is not saved here is never asked about.
    assert_eq!(
        nick.view(Some("ffffffffffffffffffffffffffffffff")).await,
        Err(Problem::NoAccount)
    );
    assert_eq!(
        nick.change("../x", "Abc", false).await,
        Err(Problem::NoAccount)
    );
}

#[tokio::test]
async fn a_nick_made_counts_though_the_check_after_it_fails() {
    let r = routes(&[(
        "POST /minecraft/profile",
        200,
        json!({"id": ID, "name": "Swift_Fox"}),
    )]);
    let s = server(&r).await;
    let mut h = host(true);
    Arc::get_mut(&mut h).unwrap().unchecked = true;
    let nick = Nick::new(Api::local(&s.base), Box::new(Arc::clone(&h)));
    let made = nick.create("Swift_Fox", false).await.unwrap();
    assert_eq!(made.current.as_deref(), Some("Swift_Fox"));
}

#[tokio::test]
async fn a_refused_token_is_renewed_once_and_failures_are_counted() {
    let r = routes(&[
        ("GET /minecraft/profile/namechange", 401, json!({})),
        ("PUT /minecraft/profile/name/Soon_Nick", 403, json!({})),
    ]);
    let s = server(&r).await;
    let h = host(false);
    let nick = Nick::new(Api::local(&s.base), Box::new(Arc::clone(&h)));
    assert_eq!(nick.view(Some(ID)).await, Err(Problem::SignIn));
    assert_eq!(h.fresh.load(Ordering::SeqCst), 1);
    assert_eq!(h.tokens.load(Ordering::SeqCst), 2);
    assert_eq!(
        nick.change(ID, "Soon_Nick", false).await,
        Err(Problem::TooSoon)
    );
    assert_eq!(nick.view(None).await, Err(Problem::NoAccount));
    assert_eq!(*h.counted.lock().unwrap(), vec!["opened", "too_soon"]);
}

#[tokio::test]
async fn a_change_not_allowed_yet_says_when() {
    let r = routes(&[(
        "GET /minecraft/profile/namechange",
        200,
        json!({"changedAt": "2027-01-01T00:00:00Z", "nameChangeAllowed": false}),
    )]);
    let s = server(&r).await;
    let h = host(false);
    let nick = Nick::new(Api::local(&s.base), Box::new(Arc::clone(&h)));
    let view = nick.view(Some(ID)).await.unwrap();
    assert!(!view.change_allowed);
    assert_eq!(view.next_change.as_deref(), Some("2027-01-31T00:00:00Z"));
}

#[tokio::test]
async fn suggestions_are_only_free_nicks() {
    // Every nick is free here: three come back, each asked about first.
    let free = Arc::new(Mutex::new(0usize));
    let f = Arc::clone(&free);
    let s = TestServer::start(Arc::new(move |req: &Recorded| {
        assert_eq!(req.method, "GET");
        assert!(req.path.ends_with("/available"));
        *f.lock().unwrap() += 1;
        (200, json!({"status": "AVAILABLE"}).to_string())
    }))
    .await;
    let h = host(true);
    let nick = Nick::new(Api::local(&s.base), Box::new(Arc::clone(&h)));
    let got = nick.suggest(None).await.unwrap();
    assert_eq!(got.len(), 3);
    assert!(got.iter().all(|n| api::is_nick(n)));
    assert_eq!(*free.lock().unwrap(), 3);
    // Minecraft refuses at once: the refusal is the answer.
    let s = TestServer::start(Arc::new(|_: &Recorded| (429, "{}".to_owned()))).await;
    let nick = Nick::new(Api::local(&s.base), Box::new(host(true)));
    assert_eq!(nick.suggest(None).await, Err(Problem::RateLimited));
    // A check of a typed nick off the rule asks nothing.
    let c = nick.check(None, "a b").await.unwrap();
    assert_eq!(c.status, CheckStatus::NotAllowed);
    assert!(s.requests.lock().unwrap().len() <= 1);
}
