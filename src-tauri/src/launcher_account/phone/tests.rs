use std::sync::{Arc, Mutex};
use std::time::Duration;

use serde_json::json;

use super::*;
use crate::launcher_account::tests::LOCAL_SERVER;
use crate::sync::lock;

const DEVICE_CODE: &str = "abcdefghijklmnopqrstuvwxyzABCDEFGHIJ-_01234";

fn good(base: &str) -> serde_json::Value {
    json!({
        "device_code": DEVICE_CODE,
        "user_code": "BCDF-GH26",
        "verification_uri": format!("{base}/link"),
        "verification_uri_complete": format!("{base}/link?code=BCDF-GH26"),
        "expires_in": 600,
        "interval": 5,
    })
}

/// Answers `/v1/device` with `device` (a good answer naming this server when
/// `None`) and each `/v1/token` with the next of
/// `polls` (the last one again when they run out); keeps every request body.
async fn server(
    device: Option<serde_json::Value>,
    polls: Vec<(u16, serde_json::Value)>,
) -> (String, Arc<Mutex<Vec<String>>>) {
    use tokio::io::{AsyncReadExt, AsyncWriteExt};
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let address = format!("http://{}", listener.local_addr().unwrap());
    let bodies = Arc::new(Mutex::new(Vec::new()));
    let kept = Arc::clone(&bodies);
    let polls = Arc::new(Mutex::new(polls));
    let device = Arc::new(device.unwrap_or_else(|| good(&address)));
    tokio::spawn(async move {
        while let Ok((mut socket, _)) = listener.accept().await {
            let kept = Arc::clone(&kept);
            let polls = Arc::clone(&polls);
            let device = Arc::clone(&device);
            tokio::spawn(async move {
                let mut request = Vec::new();
                let mut buffer = [0u8; 4096];
                let (head, body) = loop {
                    let n = socket.read(&mut buffer).await.unwrap_or(0);
                    if n == 0 {
                        return;
                    }
                    request.extend_from_slice(&buffer[..n]);
                    let text = String::from_utf8_lossy(&request).into_owned();
                    if let Some((head, body)) = text.split_once("\r\n\r\n") {
                        let length = head
                            .lines()
                            .find_map(|l| {
                                l.to_ascii_lowercase()
                                    .strip_prefix("content-length:")
                                    .map(|v| v.trim().parse::<usize>().unwrap_or(0))
                            })
                            .unwrap_or(0);
                        if body.len() >= length {
                            break (head.to_owned(), body.to_owned());
                        }
                    }
                };
                lock(&kept).push(body);
                let (status, answer) = if head.starts_with("POST /v1/device ") {
                    (200, (*device).clone())
                } else {
                    let mut polls = lock(&polls);
                    if polls.len() > 1 {
                        polls.remove(0)
                    } else {
                        polls.first().cloned().unwrap_or((500, json!({})))
                    }
                };
                let answer = answer.to_string();
                let _ = socket
                    .write_all(
                        format!(
                            "HTTP/1.1 {status} X\r\ncontent-type: application/json\r\ncontent-length: {}\r\nconnection: close\r\n\r\n{answer}",
                            answer.len()
                        )
                        .as_bytes(),
                    )
                    .await;
            });
        }
    });
    (address, bodies)
}

fn account() -> LauncherAccount {
    LauncherAccount::new("test", Arc::new(crate::auth::vault::MemoryStore::default()))
        .unwrap()
        .with_device_unit(Duration::from_millis(2))
}

fn tokens() -> serde_json::Value {
    json!({
        "access_token": "access",
        "refresh_token": "refresh",
        "expires_in": 600,
        "account": { "id": "11111111-2222-4333-8444-555555555555", "nick": "Steve_2" },
    })
}

fn pending() -> (u16, serde_json::Value) {
    (400, json!({ "error": "authorization_pending" }))
}

#[test]
fn only_a_well_formed_answer_of_our_server_is_taken() {
    let base = base();
    let code = parse_device_code(&good(&base)).expect("a good answer");
    assert_eq!(code.user_code, "BCDF-GH26");
    assert_eq!(code.device_code.expose(), DEVICE_CODE);
    assert_eq!(code.expires_in, Duration::from_secs(600));
    assert_eq!(code.interval, Duration::from_secs(5));
    let with = |key: &str, value: serde_json::Value| {
        let mut answer = good(&base);
        answer[key] = value;
        answer
    };
    for junk in [
        json!(null),
        json!([]),
        json!("text"),
        with("verification_uri", json!("https://evil.example/link")),
        with("verification_uri", json!(format!("{base}/link?x=1"))),
        with("verification_uri", json!(format!("{base}/link/"))),
        with(
            "verification_uri",
            json!(format!("{base}.evil.example/link")),
        ),
        with("verification_uri", json!(null)),
        with("user_code", json!("bcdf-gh26")),
        with("user_code", json!("BCDFGH26")),
        with("user_code", json!("BCDF-GH2<")),
        with("user_code", json!("<b>F-GH26")),
        with("user_code", json!("BCDF-GH26X")),
        with("user_code", json!("БCDF-GH26")),
        with("user_code", json!(42)),
        with("device_code", json!("short")),
        with("device_code", json!(format!("{DEVICE_CODE}x"))),
        with("device_code", json!(DEVICE_CODE.replace('a', "/"))),
        with("expires_in", json!(0)),
        with("expires_in", json!(59)),
        with("expires_in", json!(1801)),
        with("expires_in", json!(u64::MAX)),
        with("expires_in", json!(-1)),
        with("expires_in", json!("600")),
        with("expires_in", json!(600.5)),
        with("interval", json!(0)),
        with("interval", json!(61)),
        with("interval", json!(null)),
    ] {
        assert!(parse_device_code(&junk).is_none(), "{junk}");
    }
}

#[test]
fn the_qr_code_holds_our_link_page_with_the_code() {
    let target = qr_target("BCDF-GH26").unwrap();
    assert_eq!(target, format!("{}/link?code=BCDF-GH26", base()));
    let code = parse_device_code(&good(&base())).unwrap();
    let shown = shown("op".into(), &code);
    assert!(shown.qr.is_some());
    assert_eq!(shown.verification_uri, format!("{}/link", base()));
    assert!(shown.expires_at > chrono::Utc::now() + chrono::Duration::seconds(590));
}

#[test]
fn poll_answers_say_what_happens() {
    let answer = |status, error: &str| Answer {
        status,
        body: json!({ "error": error }),
    };
    assert!(matches!(
        classify(answer(400, "authorization_pending")),
        Poll::Pending
    ));
    assert!(matches!(classify(answer(400, "slow_down")), Poll::SlowDown));
    assert!(matches!(classify(answer(429, "slow_down")), Poll::SlowDown));
    assert!(matches!(
        classify(answer(400, "access_denied")),
        Poll::Failed(AccountProblem::Declined)
    ));
    assert!(matches!(
        classify(answer(400, "expired_token")),
        Poll::Failed(AccountProblem::CodeExpired)
    ));
    assert!(matches!(
        classify(answer(400, "invalid_grant")),
        Poll::Failed(AccountProblem::SignInAgain)
    ));
    assert!(matches!(
        classify(answer(500, "server_error")),
        Poll::Failed(AccountProblem::Server)
    ));
    // A 200 that is not tokens ends it rather than looping.
    assert!(matches!(
        classify(Answer {
            status: 200,
            body: json!({ "access_token": 1 }),
        }),
        Poll::Failed(AccountProblem::Server)
    ));
}

/// Points the launcher at `address` for this test thread.
fn use_server(address: String) {
    let address: &'static str = Box::leak(address.into_boxed_str());
    LOCAL_SERVER.with(|s| s.set(Some(address)));
}

#[tokio::test]
async fn a_confirmed_code_gives_the_tokens_at_the_pace_asked() {
    let (address, bodies) = server(
        None,
        vec![
            pending(),
            (400, json!({ "error": "slow_down" })),
            pending(),
            (200, tokens()),
        ],
    )
    .await;
    use_server(address);
    let account = account();
    let code = account.request_device_code("ru").await.expect("a code");
    let (_keep, cancel) = tokio::sync::watch::channel(false);
    let started = std::time::Instant::now();
    let tokens = account
        .poll_device_code(&code, cancel, Duration::from_millis(2))
        .await
        .expect("no problem")
        .expect("not cancelled");
    // 5 + 5 + 10 + 10 units: slow_down added five to every poll after it.
    assert!(started.elapsed() >= Duration::from_millis(60));
    assert_eq!(tokens.account.nick, "Steve_2");
    let bodies = lock(&bodies).clone();
    assert_eq!(bodies.len(), 5);
    assert!(bodies[0].contains("client_id=launcher") && bodies[0].contains("lang=ru"));
    for poll in &bodies[1..] {
        assert!(
            poll.contains("device_code=") && poll.contains("device_code&"),
            "{poll}"
        );
        assert!(!poll.contains("BCDF"), "the short code never goes back");
    }
    LOCAL_SERVER.with(|s| s.set(None));
}

#[tokio::test]
async fn another_servers_page_is_refused() {
    let (address, _) = server(Some(good("https://evil.example")), vec![pending()]).await;
    use_server(address);
    assert_eq!(
        account().request_device_code("en").await.err(),
        Some(AccountProblem::Server)
    );
    LOCAL_SERVER.with(|s| s.set(None));
}

#[tokio::test]
async fn refused_expired_and_cancelled_codes_end() {
    for (answer, expected) in [
        (
            (400, json!({ "error": "access_denied" })),
            Err(AccountProblem::Declined),
        ),
        (
            (400, json!({ "error": "expired_token" })),
            Err(AccountProblem::CodeExpired),
        ),
        (
            (400, json!({ "error": "invalid_grant" })),
            Err(AccountProblem::SignInAgain),
        ),
        // Pending until the code's own time runs out.
        (pending(), Err(AccountProblem::CodeExpired)),
    ] {
        let (address, _) = server(None, vec![answer]).await;
        use_server(address);
        let account = account();
        let code = account.request_device_code("en").await.unwrap();
        let (_keep, cancel) = tokio::sync::watch::channel(false);
        let outcome = account
            .poll_device_code(&code, cancel, Duration::from_micros(200))
            .await
            .map(|t| t.is_some());
        assert_eq!(outcome, expected);
    }
    // Cancelled while waiting, and a dropped attempt, both stop at once.
    let (address, bodies) = server(None, vec![pending()]).await;
    use_server(address);
    let account = account();
    let code = account.request_device_code("en").await.unwrap();
    let (stop, cancel) = tokio::sync::watch::channel(false);
    let stopper = async {
        tokio::time::sleep(Duration::from_millis(30)).await;
        stop.send(true).unwrap();
    };
    let (outcome, ()) = tokio::join!(
        account.poll_device_code(&code, cancel, Duration::from_millis(2)),
        stopper
    );
    assert!(matches!(outcome, Ok(None)));
    let (stop, cancel) = tokio::sync::watch::channel(false);
    drop(stop);
    assert!(matches!(
        account
            .poll_device_code(&code, cancel, Duration::from_secs(1))
            .await,
        Ok(None)
    ));
    assert!(lock(&bodies).len() < 10);
    LOCAL_SERVER.with(|s| s.set(None));
}

#[test]
fn only_codes_of_our_alphabet_come_from_a_link() {
    assert_eq!(link_code("BCDF-GH26").as_deref(), Some("BCDF-GH26"));
    assert_eq!(link_code("bcdf gh26").as_deref(), Some("BCDF-GH26"));
    assert_eq!(link_code("BCDFGH26").as_deref(), Some("BCDF-GH26"));
    for junk in [
        "",
        "BCDF-GH2",
        "BCDF-GH266",
        "BCDE-GH26",
        "BCDF-GH20",
        "БCDF-GH26",
        "BCDF%2DGH26",
        "<script>",
        "BCDF-GH26&x=1",
        &"B".repeat(40),
    ] {
        assert_eq!(link_code(junk), None, "{junk}");
    }
}
