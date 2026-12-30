use std::sync::{Arc, Mutex};

use super::*;
use crate::validation::MemoryPolicy;

const KEY: &str = "0123456789abcdef0123456789abcdef0123456789abcdef0123456789abcdef";

/// Method, path, JSON body and headers of one request.
type Call = (String, String, Value, Vec<(&'static str, String)>);

/// A service that answers with fixed statuses and records each request.
#[derive(Clone, Default)]
struct Fake {
    calls: Arc<Mutex<Vec<Call>>>,
    review_status: Arc<Mutex<u16>>,
    statuses: Arc<Mutex<Value>>,
    /// What `/v1/reviews/7/hint` answers; null is "nothing to show".
    hint: Arc<Mutex<Value>>,
    /// Set: `/v1/status` waits for it before it answers.
    gate: Arc<Mutex<Option<Arc<tokio::sync::Notify>>>>,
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
            let gate = self.gate.lock().unwrap().clone();
            if let (Some(gate), "/v1/status") = (gate, path) {
                gate.notified().await;
            }
            let answer = match (method, path) {
                ("GET", "/v1/challenge") => (200, json!({ "challenge": "8.1.ab.cd", "bits": 8 })),
                ("POST", "/v1/reviews") => {
                    let status = *self.review_status.lock().unwrap();
                    (status, json!({ "id": 7, "key": KEY }))
                }
                ("POST", "/v1/status") => (200, self.statuses.lock().unwrap().clone()),
                ("POST", "/v1/reviews/7/hint") => {
                    let hint = self.hint.lock().unwrap().clone();
                    (if hint.is_null() { 204 } else { 200 }, hint)
                }
                ("GET", "/v1/export") => (200, json!({ "reviews": [{ "id": 7 }] })),
                ("DELETE", _) => (204, Value::Null),
                _ => (404, Value::Null),
            };
            Ok((answer.0, serde_json::to_vec(&answer.1).unwrap()))
        })
    }
}

struct NoAccount;

impl Accounts for NoAccount {
    fn token<'a>(&'a self, _: &'a AppState) -> Boxed<'a, Token> {
        Box::pin(async { Token::Token("account-token".into()) })
    }

    fn signed_in(&self, _: &AppState) -> Option<String> {
        Some("account-a".into())
    }
}

fn setup(status: u16) -> (tempfile::TempDir, AppState, Reviews, Fake) {
    let dir = tempfile::tempdir().unwrap();
    let root = DataRoot::new(dir.path().join("data")).unwrap();
    let state = AppState::initialize(
        Ok(root),
        "0.1.0",
        MemoryPolicy::from_physical_bytes(16 * 1024 * 1024 * 1024),
        Box::new(crate::state::NoopSink),
    );
    let fake = Fake::default();
    *fake.review_status.lock().unwrap() = status;
    let reviews = Reviews::new(Box::new(fake.clone()));
    (dir, state, reviews, fake)
}

fn draft(files: Vec<DraftFile>) -> Draft {
    Draft {
        kind: "bug".into(),
        category: "launch".into(),
        subcategory: Some("crashes".into()),
        subject: None,
        message: "The game closes when I open a world with Sodium.".into(),
        rating: Some(5),
        link_account: false,
        diagnostic_id: None,
        ad: None,
        listing: None,
        reason: None,
        files,
    }
}

fn text(name: &str, text: &str) -> DraftFile {
    DraftFile {
        name: name.into(),
        kind: "text".into(),
        text: Some(text.into()),
        data: None,
    }
}

#[test]
fn the_proof_of_work_is_what_the_service_checks() {
    let nonce = solve("12.1.ab.cd", 12);
    let hash = Sha256::digest(format!("12.1.ab.cd:{nonce}").as_bytes());
    assert!(zeros(&hash) >= 12);
    assert_eq!(zeros(&[0, 0b0001_0000]), 11);
}

#[test]
fn only_text_files_by_name() {
    assert_eq!(
        text_name("C:\\Users\\a\\latest.log").as_deref(),
        Some("latest.log")
    );
    assert_eq!(
        text_name("sodium-options.JSON").as_deref(),
        Some("sodium-options.JSON")
    );
    assert_eq!(text_name("mod.jar"), None);
    assert_eq!(text_name(".env.txt"), None);
    assert_eq!(text_name("README"), None);
}

#[tokio::test]
async fn a_review_is_sent_scrubbed_and_remembered() {
    let (_dir, state, reviews, fake) = setup(201);
    let png = base64::engine::general_purpose::STANDARD.encode(b"\x89PNG\r\n\x1a\nrest");
    let delivery = reviews
        .send(
            &state,
            &NoAccount,
            draft(vec![
                text(
                    "/home/jurgen/latest.log",
                    "[Render thread/INFO]: Setting user: Steve_Secret\nConnecting to 203.0.113.5, 25565\n",
                ),
                DraftFile {
                    name: "shot.png".into(),
                    kind: "image".into(),
                    text: None,
                    data: Some(png),
                },
            ]),
            Some(Path::new("/home/jurgen")),
        )
        .await
        .unwrap();
    assert_eq!(delivery, Delivery::Sent);
    let calls = fake.calls.lock().unwrap().clone();
    let (_, _, body, headers) = &calls[1];
    assert!(headers.is_empty(), "not linked: no token");
    assert_eq!(body["challenge"], "8.1.ab.cd");
    assert_eq!(body["rating"], Value::Null, "only impressions are rated");
    assert_eq!(body["installId"], json!(state.install_id().unwrap()));
    let log = body["files"][0]["text"].as_str().unwrap();
    assert_eq!(body["files"][0]["name"], "latest.log");
    assert!(
        !log.contains("Steve_Secret") && !log.contains("203.0.113.5"),
        "{log}"
    );

    assert!(
        body.get("subject").is_none_or(Value::is_null),
        "no subject given"
    );

    let mine = reviews.mine(&state, &NoAccount, false).await.unwrap();
    assert_eq!(mine.reviews.len(), 1);
    assert_eq!(mine.reviews[0].id, 7);
    assert_eq!(mine.reviews[0].subject, None);
    assert_eq!(read_sent(&state.data_root().unwrap()).reviews[0].key, KEY);
    assert_eq!(mine.waiting, 0);
    // The key never reaches the interface.
    assert!(!serde_json::to_string(&mine).unwrap().contains(KEY));
}

#[tokio::test]
async fn answers_are_fetched_and_seen() {
    let (_dir, state, reviews, fake) = setup(201);
    reviews
        .send(&state, &NoAccount, draft(Vec::new()), None)
        .await
        .unwrap();
    *fake.statuses.lock().unwrap() = json!({ "reviews": [
        { "id": 7, "received": 1, "status": "answered", "reply": "Fixed in 0.9.2\u{1b}[2J", "replied": 1_800_000_000 }
    ]});
    let mine = reviews.mine(&state, &NoAccount, true).await.unwrap();
    assert_eq!(mine.unseen, 1);
    assert_eq!(mine.reviews[0].status, "answered");
    assert_eq!(mine.reviews[0].reply.as_deref(), Some("Fixed in 0.9.2[2J"));
    let status_calls: Vec<_> = fake
        .calls
        .lock()
        .unwrap()
        .iter()
        .filter(|c| c.1 == "/v1/status")
        .cloned()
        .collect();
    let anon_call = status_calls
        .iter()
        .find(|c| c.3.is_empty())
        .expect("anonymous review checked without account Bearer header");
    assert_eq!(
        anon_call.2["reviews"][0]["key"], KEY,
        "the key goes in the unauthenticated status request"
    );
    // An account-linked check (if sent on refresh) never carries the anonymous key.
    for auth_call in status_calls.iter().filter(|c| !c.3.is_empty()) {
        assert_eq!(auth_call.2["reviews"], json!([]));
    }

    // Thirty minutes have not passed and review is already answered: nothing is asked without a refresh.
    let before = fake.calls.lock().unwrap().len();
    reviews.mine(&state, &NoAccount, false).await.unwrap();
    assert_eq!(fake.calls.lock().unwrap().len(), before);

    reviews.seen(&state).await.unwrap();
    assert_eq!(
        reviews
            .mine(&state, &NoAccount, false)
            .await
            .unwrap()
            .unseen,
        0
    );

    reviews.delete(&state, &NoAccount, 7).await.unwrap();
    let last = fake.calls.lock().unwrap().last().unwrap().clone();
    assert_eq!(
        (last.0.as_str(), last.1.as_str()),
        ("DELETE", "/v1/reviews/7")
    );
    assert_eq!(last.3, vec![("x-review-key", KEY.to_owned())]);
    assert!(
        reviews
            .mine(&state, &NoAccount, false)
            .await
            .unwrap()
            .reviews
            .is_empty()
    );
}

#[tokio::test]
async fn a_review_waits_while_the_service_cannot_take_it() {
    let (_dir, state, reviews, fake) = setup(503);
    let mut linked = draft(Vec::new());
    linked.link_account = true;
    let delivery = reviews
        .send(&state, &NoAccount, linked, None)
        .await
        .unwrap();
    assert_eq!(delivery, Delivery::Queued);
    let calls = fake.calls.lock().unwrap().clone();
    assert_eq!(
        calls[1].3,
        vec![("authorization", "Bearer account-token".to_owned())]
    );
    assert_eq!(
        reviews
            .mine(&state, &NoAccount, false)
            .await
            .unwrap()
            .waiting,
        1
    );

    // Due later: a flush now sends nothing; once due, it goes.
    reviews.flush(&state, &NoAccount).await;
    assert_eq!(fake.calls.lock().unwrap().len(), 2);
    let root = state.data_root().unwrap();
    let path = fs::read_dir(outbox(&root))
        .unwrap()
        .next()
        .unwrap()
        .unwrap()
        .path();
    // The draft holds the review and the linked account: only the player reads it.
    assert_private(&path);
    let mut pending: Pending = serde_json::from_slice(&fs::read(&path).unwrap()).unwrap();
    pending.next = Utc::now();
    fs::write(&path, serde_json::to_vec(&pending).unwrap()).unwrap();
    *fake.review_status.lock().unwrap() = 201;
    reviews.flush(&state, &NoAccount).await;
    let mine = reviews.mine(&state, &NoAccount, false).await.unwrap();
    assert_eq!((mine.waiting, mine.reviews.len()), (0, 1));
    assert!(mine.reviews[0].account);
    // The sent reviews' keys delete them on the service: only the player reads them.
    assert_private(&sent_path(&root));
}

#[cfg(unix)]
fn assert_private(path: &std::path::Path) {
    use std::os::unix::fs::PermissionsExt;
    assert_eq!(
        fs::metadata(path).unwrap().permissions().mode() & 0o777,
        0o600,
        "{}",
        path.display()
    );
}

#[cfg(not(unix))]
fn assert_private(_path: &std::path::Path) {}

#[tokio::test]
async fn junk_drafts_are_refused() {
    let (_dir, state, reviews, _fake) = setup(201);
    let mut short = draft(Vec::new());
    short.message = " ab ".into();
    let mut kind = draft(Vec::new());
    kind.kind = "Bug; drop".into();
    let bad_picture = DraftFile {
        name: "a.png".into(),
        kind: "image".into(),
        text: None,
        data: Some(base64::engine::general_purpose::STANDARD.encode(b"MZ\x90\x00")),
    };
    for bad in [
        short,
        kind,
        draft(vec![text("run.exe", "MZ")]),
        draft(vec![bad_picture]),
        draft((0..14).map(|n| text(&format!("{n}.log"), "x")).collect()),
    ] {
        assert!(reviews.send(&state, &NoAccount, bad, None).await.is_err());
    }
    assert!(reviews.text_file(&state, "a.log", "a\0b", None).is_err());
    let found = reviews
        .text_file(&state, "options.txt", "lastServer:play.example.net\n", None)
        .unwrap();
    assert_eq!(found.files[0].name, "options.txt");
}

#[test]
fn logs_hold_the_latest_files_scrubbed() {
    let (_dir, state, reviews, _fake) = setup(201);
    let root = state.data_root().unwrap();
    fs::create_dir_all(root.logs_dir()).unwrap();
    fs::write(
        root.logs_dir().join(crate::journal::LOG_FILE),
        "INFO Setting user: Steve_Secret\n",
    )
    .unwrap();
    let run = uuid::Uuid::new_v4();
    let logs = root.run_logs(run);
    fs::create_dir_all(&logs).unwrap();
    fs::write(logs.join("output.log"), "line\n".repeat(3000)).unwrap();
    let found = reviews
        .logs(&state, None, Some(&run.to_string()), None)
        .unwrap();
    let names: Vec<&str> = found.files.iter().map(|f| f.name.as_str()).collect();
    assert_eq!(names, ["launcher.log", "output.log", "system.txt"]);
    assert!(
        !found.files[0]
            .text
            .as_deref()
            .unwrap()
            .contains("Steve_Secret")
    );
    assert_eq!(
        found.files[1].text.as_deref().unwrap().lines().count(),
        LOG_LINES
    );
    assert!(
        found.files[2]
            .text
            .as_deref()
            .unwrap()
            .starts_with("Launcher 0.1.0")
    );
    assert!(reviews.logs(&state, Some("../x"), None, None).is_err());
}

struct SignedOut;

impl Accounts for SignedOut {
    fn token<'a>(&'a self, _: &'a AppState) -> Boxed<'a, Token> {
        Box::pin(async { Token::SignedOut })
    }

    fn signed_in(&self, _: &AppState) -> Option<String> {
        None
    }
}

/// Another launcher account signed in after the review was queued.
struct Another;

impl Accounts for Another {
    fn token<'a>(&'a self, _: &'a AppState) -> Boxed<'a, Token> {
        Box::pin(async { Token::Token("another-token".into()) })
    }

    fn signed_in(&self, _: &AppState) -> Option<String> {
        Some("account-b".into())
    }
}

#[tokio::test]
async fn a_queued_review_goes_only_with_the_account_that_linked_it() {
    let (_dir, state, reviews, fake) = setup(503);
    let mut linked = draft(Vec::new());
    linked.link_account = true;
    reviews
        .send(&state, &NoAccount, linked, None)
        .await
        .unwrap();
    let root = state.data_root().unwrap();
    let path = fs::read_dir(outbox(&root))
        .unwrap()
        .next()
        .unwrap()
        .unwrap()
        .path();
    let mut pending: Pending = serde_json::from_slice(&fs::read(&path).unwrap()).unwrap();
    assert_eq!(pending.account.as_deref(), Some("account-a"));
    pending.next = Utc::now();
    fs::write(&path, serde_json::to_vec(&pending).unwrap()).unwrap();
    // Account A signed out and B signed in: the review goes without either.
    *fake.review_status.lock().unwrap() = 201;
    reviews.flush(&state, &Another).await;
    let calls = fake.calls.lock().unwrap().clone();
    let last = calls.last().unwrap();
    assert_eq!(last.1, "/v1/reviews");
    assert!(last.3.is_empty(), "no token: {:?}", last.3);
    let mine = reviews.mine(&state, &Another, false).await.unwrap();
    assert_eq!((mine.waiting, mine.reviews.len()), (0, 1));
    assert!(!mine.reviews[0].account);
}

#[tokio::test]
async fn a_review_queued_before_accounts_were_recorded_goes_without_one() {
    let (_dir, state, reviews, fake) = setup(201);
    let root = state.data_root().unwrap();
    fs::create_dir_all(outbox(&root)).unwrap();
    let old = json!({
        "created": Utc::now(), "attempts": 1, "next": Utc::now(),
        "linkAccount": true, "body": { "kind": "bug", "message": "old" },
    });
    fs::write(outbox(&root).join("old.json"), old.to_string()).unwrap();
    reviews.flush(&state, &NoAccount).await;
    let calls = fake.calls.lock().unwrap().clone();
    assert!(calls.last().unwrap().3.is_empty());
}

#[tokio::test]
async fn the_accounts_reviews_are_exported_with_its_token() {
    let (_dir, state, reviews, fake) = setup(201);
    let data = reviews.export(&state, &NoAccount).await.unwrap();
    assert_eq!(data["reviews"][0]["id"], 7);
    let calls = fake.calls.lock().unwrap().clone();
    assert_eq!(calls.len(), 1);
    assert_eq!(
        (calls[0].0.as_str(), calls[0].1.as_str()),
        ("GET", "/v1/export")
    );
    assert!(
        calls[0]
            .3
            .contains(&("authorization", "Bearer account-token".to_owned()))
    );
    // Signed out: nothing is asked.
    assert_eq!(reviews.export(&state, &SignedOut).await, None);
    assert_eq!(fake.calls.lock().unwrap().len(), 1);
}

#[tokio::test]
async fn the_subject_is_one_short_line() {
    let (_dir, state, reviews, fake) = setup(201);
    let mut titled = draft(Vec::new());
    titled.subject = Some("  Crash\nwith\u{202E}\t shaders \u{1b}[2J ".into());
    reviews
        .send(&state, &NoAccount, titled, None)
        .await
        .unwrap();
    let body = fake.calls.lock().unwrap()[1].2.clone();
    assert_eq!(body["subject"], "Crash with shaders [2J");
    let mine = reviews.mine(&state, &NoAccount, false).await.unwrap();
    assert_eq!(
        mine.reviews[0].subject.as_deref(),
        Some("Crash with shaders [2J")
    );

    let mut blank = draft(Vec::new());
    blank.subject = Some(" \n ".into());
    reviews.send(&state, &NoAccount, blank, None).await.unwrap();
    assert!(fake.calls.lock().unwrap()[3].2["subject"].is_null());

    let mut long = draft(Vec::new());
    long.subject = Some("ж".repeat(81));
    assert!(reviews.send(&state, &NoAccount, long, None).await.is_err());
    let mut fits = draft(Vec::new());
    fits.subject = Some("ж".repeat(80));
    assert!(reviews.send(&state, &NoAccount, fits, None).await.is_ok());
}

/// What the game left in its own folder never steers what the logs read: a pipe
/// in place of latest.log is passed over at once, a link is never followed, and mods/
/// is counted only where it is the game folder's own.
#[cfg(unix)]
#[test]
fn a_games_links_and_pipes_are_never_read_into_the_logs() {
    use crate::state::dto::{CreateInstancePayload, MutationRequest};
    let (_dir, state, reviews, _fake) = setup(201);
    let id = state
        .create_instance(MutationRequest {
            request_id: uuid::Uuid::new_v4().to_string(),
            payload: CreateInstancePayload {
                liteloader: false,
                display_name: "Survival".into(),
                version_id: "1.21.1".into(),
                loader: None,
            },
        })
        .unwrap()
        .id;
    let root = state.data_root().unwrap();
    let game = root.game_dir(id);
    let logs = game.join("logs");
    fs::create_dir_all(&logs).unwrap();
    let outside = tempfile::tempdir().unwrap();
    fs::write(outside.path().join("secret.txt"), "outside words\n").unwrap();
    fs::write(outside.path().join("a.jar"), "x").unwrap();
    let names =
        |found: &Found| -> Vec<String> { found.files.iter().map(|f| f.name.clone()).collect() };
    let system = |found: &Found| -> String {
        found
            .files
            .iter()
            .find(|f| f.name == "system.txt")
            .and_then(|f| f.text.clone())
            .unwrap()
    };
    let instance = id.to_string();
    // A pipe: a plain open would wait for a writer forever.
    crate::test_script::fifo(logs.join("latest.log"));
    let (sent, got) = std::sync::mpsc::channel();
    std::thread::scope(|scope| {
        scope.spawn(|| sent.send(reviews.logs(&state, Some(&instance), None, None)));
        let found = got
            .recv_timeout(std::time::Duration::from_secs(10))
            .expect("the logs never wait on a pipe")
            .unwrap();
        assert!(!names(&found).contains(&"latest.log".to_owned()));
    });
    // A link to a file outside.
    fs::remove_file(logs.join("latest.log")).unwrap();
    std::os::unix::fs::symlink(outside.path().join("secret.txt"), logs.join("latest.log")).unwrap();
    // mods/ as a link to a folder outside.
    let _ = fs::remove_dir_all(game.join("mods"));
    std::os::unix::fs::symlink(outside.path(), game.join("mods")).unwrap();
    let found = reviews.logs(&state, Some(&instance), None, None).unwrap();
    assert!(!names(&found).contains(&"latest.log".to_owned()));
    assert!(system(&found).contains("Mods 0\n"), "{}", system(&found));
    // The game's own latest.log and mods/ are read.
    fs::remove_file(logs.join("latest.log")).unwrap();
    fs::write(logs.join("latest.log"), "game line\n").unwrap();
    fs::remove_file(game.join("mods")).unwrap();
    fs::create_dir_all(game.join("mods")).unwrap();
    fs::write(game.join("mods/b.jar"), "x").unwrap();
    let found = reviews.logs(&state, Some(&instance), None, None).unwrap();
    assert!(names(&found).contains(&"latest.log".to_owned()));
    assert!(system(&found).contains("Mods 1\n"));
}

#[tokio::test]
async fn an_answer_read_during_a_check_stays_read() {
    let (_dir, state, reviews, fake) = setup(201);
    reviews
        .send(&state, &NoAccount, draft(Vec::new()), None)
        .await
        .unwrap();
    *fake.statuses.lock().unwrap() = json!({ "reviews": [
        { "id": 7, "received": 1_700_000_000, "status": "answered", "reply": "Fixed", "replied": Utc::now().timestamp() }
    ]});
    let mine = reviews.mine(&state, &NoAccount, true).await.unwrap();
    assert_eq!(mine.unseen, 1);
    // The next check still waits for the service when the player opens the answer.
    let gate = Arc::new(tokio::sync::Notify::new());
    *fake.gate.lock().unwrap() = Some(Arc::clone(&gate));
    let (checked, seen, ()) = tokio::join!(
        reviews.mine(&state, &NoAccount, true),
        async {
            tokio::time::sleep(std::time::Duration::from_millis(50)).await;
            reviews.seen(&state).await
        },
        async {
            tokio::time::sleep(std::time::Duration::from_millis(100)).await;
            *fake.gate.lock().unwrap() = None;
            gate.notify_one();
        }
    );
    checked.unwrap();
    seen.unwrap();
    let mine = reviews.mine(&state, &NoAccount, false).await.unwrap();
    assert_eq!(mine.unseen, 0);
}

#[tokio::test]
async fn zero_network_calls_when_no_open_reviews() {
    let (_dir, state, reviews, fake) = setup(201);
    // Empty sent.json: neither mine(false) nor poll_answers makes any network call.
    let mine = reviews.mine(&state, &NoAccount, false).await.unwrap();
    assert_eq!(mine.unseen, 0);
    assert!(mine.reviews.is_empty());
    assert!(reviews.poll_answers(&state, &NoAccount).await.is_none());
    assert!(fake.calls.lock().unwrap().is_empty());
}

#[tokio::test]
async fn poll_answers_fetches_open_review_and_a_second_reply_after_it() {
    let (_dir, state, reviews, fake) = setup(201);
    reviews
        .send(&state, &NoAccount, draft(Vec::new()), None)
        .await
        .unwrap();
    let calls_after_send = fake.calls.lock().unwrap().len();

    // First poll runs immediately (checked is None) and sees a new reply.
    *fake.statuses.lock().unwrap() = json!({ "reviews": [
        { "id": 7, "received": 1_700_000_000, "status": "answered", "reply": "Fixed in 1.0.6", "replied": Utc::now().timestamp() }
    ]});
    let outcome = reviews
        .poll_answers(&state, &NoAccount)
        .await
        .expect("open review reply reported");
    assert_eq!(outcome.unseen, 1);
    assert_eq!(
        outcome.fresh_replies,
        vec![FreshReply {
            id: 7,
            reply: "Fixed in 1.0.6".to_owned(),
        }]
    );
    assert_eq!(fake.calls.lock().unwrap().len(), calls_after_send + 1);

    // Marking notified prevents duplicate OS toasts; an answered review is asked about
    // rarely, and long after its answer never.
    reviews.mark_notified(&state, &[7]).await.unwrap();
    let root = state.data_root().unwrap();
    let checked_ago = |hours: i64, replied_days: i64| {
        let mut file = read_sent(&root);
        file.checked = Some(Utc::now() - chrono::Duration::hours(hours));
        file.reviews[0].replied = Some(Utc::now() - chrono::Duration::days(replied_days));
        write_sent(&root, &file).unwrap();
    };
    *fake.statuses.lock().unwrap() = json!({ "reviews": [
        { "id": 7, "received": 1_700_000_000, "status": "answered", "reply": "1.0.6 is out", "replied": Utc::now().timestamp() }
    ]});
    let calls_before = fake.calls.lock().unwrap().len();
    for (hours, replied_days) in [(3, 1), (24, 31)] {
        checked_ago(hours, replied_days);
        assert!(reviews.poll_answers(&state, &NoAccount).await.is_none());
    }
    assert_eq!(fake.calls.lock().unwrap().len(), calls_before);

    checked_ago(7, 1);
    let outcome = reviews
        .poll_answers(&state, &NoAccount)
        .await
        .expect("second reply reported");
    assert_eq!(outcome.unseen, 1);
    assert_eq!(outcome.fresh_replies[0].reply, "1.0.6 is out");
    assert_eq!(fake.calls.lock().unwrap().len(), calls_before + 1);
}

#[tokio::test]
async fn cross_device_reviews_are_imported_on_refresh_and_deleted_by_account() {
    let (_dir, state, reviews, fake) = setup(201);
    *fake.statuses.lock().unwrap() = json!({ "reviews": [
        {
            "id": 42,
            "received": 1_750_000_000,
            "status": "answered",
            "subject": "Crash on Android",
            "reply": "Updated in 1.0.6",
            "replied": 1_750_003_600
        }
    ]});
    // Explicit refresh (e.g. one-time sync on sign-in or manual Refresh) pulls the
    // account's reviews from other devices even when local sent.json is empty.
    let mine = reviews.mine(&state, &NoAccount, true).await.unwrap();
    assert_eq!(mine.unseen, 1);
    assert_eq!(mine.reviews.len(), 1);
    assert_eq!(mine.reviews[0].id, 42);
    assert_eq!(mine.reviews[0].subject.as_deref(), Some("Crash on Android"));
    assert_eq!(mine.reviews[0].reply.as_deref(), Some("Updated in 1.0.6"));
    assert!(mine.reviews[0].account);

    // Deleting a synced review (empty local key) authenticates with the account Bearer token.
    reviews.delete(&state, &NoAccount, 42).await.unwrap();
    let last = fake.calls.lock().unwrap().last().unwrap().clone();
    assert_eq!(
        (last.0.as_str(), last.1.as_str()),
        ("DELETE", "/v1/reviews/42")
    );
    assert_eq!(
        last.3,
        vec![("authorization", "Bearer account-token".to_owned())]
    );
    assert!(
        reviews
            .mine(&state, &NoAccount, false)
            .await
            .unwrap()
            .reviews
            .is_empty()
    );
}

#[tokio::test]
async fn the_accounts_reviews_leave_with_it() {
    let (_dir, state, reviews, _fake) = setup(201);
    let root = state.require_data_root().unwrap();
    let mut file = SentFile::default();
    apply_status_items(
        &mut file.reviews,
        &json!({ "reviews": [{ "id": 3, "status": "answered", "reply": "Fixed.", "received": 1 }] }),
        true,
    );
    let mut own = file.reviews[0].clone();
    own.id = 4;
    own.key = KEY.into();
    own.account = false;
    file.reviews.push(own);
    write_sent(&root, &file).unwrap();

    reviews.forget_account(&state).await.unwrap();
    let left: Vec<i64> = read_sent(&root).reviews.iter().map(|r| r.id).collect();
    assert_eq!(left, vec![4]);
}

#[tokio::test]
async fn fenek_s_place_is_kept_with_the_review_until_it_is_seen() {
    let (_dir, state, reviews, fake) = setup(201);
    assert_eq!(reviews.hint(&state).await, None, "nothing was sent");
    reviews
        .send(&state, &NoAccount, draft(Vec::new()), None)
        .await
        .unwrap();
    assert_eq!(reviews.hint(&state).await, None, "nothing to show");
    let show = json!({ "screen": "instance-settings", "ring": "memory" });
    // A screen this launcher does not show, or no words: nothing.
    for odd in [
        json!({ "text": "It is there.", "show": { "screen": "nowhere", "ring": "memory" } }),
        json!({ "text": " \u{1b} ", "show": show }),
        json!({ "text": "x".repeat(201), "show": show }),
        json!({ "show": show }),
    ] {
        *fake.hint.lock().unwrap() = odd;
        assert_eq!(reviews.hint(&state).await, None);
    }
    *fake.hint.lock().unwrap() = json!({ "text": "You can set it yourself.", "show": show });
    let hint = reviews.hint(&state).await.unwrap();
    assert_eq!(hint.text, "You can set it yourself.");
    let call = fake.calls.lock().unwrap().last().unwrap().clone();
    assert_eq!(call.3, vec![("x-review-key", KEY.to_owned())]);
    // Left before it came: marked as new under My reviews.
    let mine = reviews.mine(&state, &NoAccount, false).await.unwrap();
    assert_eq!((mine.unseen, mine.reviews[0].hint.clone()), (1, Some(hint)));
    // Seen under the form, an answer that is not read keeps its mark.
    *fake.statuses.lock().unwrap() = json!({ "reviews": [
        { "id": 7, "received": 1, "status": "answered", "reply": "Here.", "replied": 1_800_000_000,
          "show": show }
    ]});
    reviews.mine(&state, &NoAccount, true).await.unwrap();
    reviews.hints_seen(&state).await.unwrap();
    let mine = reviews.mine(&state, &NoAccount, false).await.unwrap();
    assert_eq!((mine.unseen, mine.reviews[0].hint_seen), (1, true));
    assert_eq!(mine.reviews[0].reply_show.as_ref().unwrap().ring, "memory");
    reviews.seen(&state).await.unwrap();
    let mine = reviews.mine(&state, &NoAccount, false).await.unwrap();
    assert_eq!(mine.unseen, 0);
}
