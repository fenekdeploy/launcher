//! Device-code protocol tests: strict parsing, junk and hostile answers, and the
//! polling loop against a local fixture server.

use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::{Arc, Mutex};

use serde_json::json;

use super::*;
use crate::auth::test_server::{Recorded, TestServer};

fn answer(overrides: Value) -> Vec<u8> {
    let mut base = json!({
        "device_code": "secret-device-code",
        "user_code": "abcd-efgh",
        "verification_uri": "https://www.microsoft.com/link",
        "expires_in": 900,
        "interval": 5,
        "message": "To sign in, use a web browser to open the page https://www.microsoft.com/link"
    });
    for (key, value) in overrides.as_object().unwrap() {
        if value.is_null() {
            base.as_object_mut().unwrap().remove(key);
        } else {
            base[key] = value.clone();
        }
    }
    base.to_string().into_bytes()
}

#[test]
fn a_valid_answer_is_parsed_and_the_qr_is_built_from_our_constant() {
    let code = parse_device_code(&answer(json!({}))).unwrap();
    assert_eq!(code.user_code, "ABCD-EFGH");
    assert_eq!(code.device_code.expose(), "secret-device-code");
    assert_eq!(code.expires_in, Duration::from_secs(900));
    assert_eq!(code.interval, Duration::from_secs(5));
    assert_eq!(
        code.qr_target().as_deref(),
        Some("https://www.microsoft.com/link?otc=ABCD-EFGH")
    );

    // No interval: the RFC default.
    let code = parse_device_code(&answer(json!({"interval": null}))).unwrap();
    assert_eq!(code.interval, Duration::from_secs(5));
    // Numbers as strings are accepted.
    let code = parse_device_code(&answer(json!({"expires_in": "900", "interval": "3"}))).unwrap();
    assert_eq!(code.interval, Duration::from_secs(3));
}

#[test]
fn another_microsoft_page_is_shown_as_text_without_a_qr() {
    for uri in [
        "https://microsoft.com/devicelogin",
        "https://login.microsoftonline.com/common/oauth2/deviceauth",
        "https://www.microsoft.com/link?x=1",
    ] {
        let code = parse_device_code(&answer(json!({ "verification_uri": uri }))).unwrap();
        assert_eq!(code.qr_target(), None, "{uri}");
    }
    let code = parse_device_code(&answer(
        json!({"verification_uri": "https://microsoft.com/link/"}),
    ))
    .unwrap();
    assert_eq!(
        code.qr_target().as_deref(),
        Some("https://www.microsoft.com/link?otc=ABCD-EFGH")
    );
}

#[test]
fn junk_and_hostile_answers_are_protocol_errors() {
    let bad = [
        json!({"device_code": null}),
        json!({"device_code": ""}),
        json!({"device_code": 5}),
        json!({"device_code": "x".repeat(5000)}),
        json!({"user_code": null}),
        json!({"user_code": "AB"}),
        json!({"user_code": "ABCD EFGH"}),
        json!({"user_code": "ABCD<script>"}),
        json!({"user_code": "----"}),
        json!({"user_code": "ABCDEFGHIJKLMNOPQ"}),
        json!({"user_code": "АБВГ-ДЕЖЗ"}),
        json!({"verification_uri": null}),
        json!({"verification_uri": "http://www.microsoft.com/link"}),
        json!({"verification_uri": "https://evil.example/link"}),
        json!({"verification_uri": "https://www.microsoft.com.evil.example/link"}),
        json!({"verification_uri": "https://user@www.microsoft.com/link"}),
        json!({"verification_uri": "https://www.microsoft.com:444/link"}),
        json!({"verification_uri": "https://www.microsoft.com/link#x"}),
        json!({"verification_uri": "javascript:alert(1)"}),
        json!({"verification_uri": format!("https://www.microsoft.com/{}", "a".repeat(300))}),
        json!({"expires_in": null}),
        json!({"expires_in": 0}),
        json!({"expires_in": 59}),
        json!({"expires_in": 999_999}),
        json!({"expires_in": -1}),
        json!({"expires_in": 1.5}),
        json!({"interval": 0}),
        json!({"interval": 61}),
        json!({"interval": "soon"}),
        json!({"interval": []}),
    ];
    for overrides in bad {
        let error = parse_device_code(&answer(overrides.clone()))
            .err()
            .unwrap_or_else(|| panic!("accepted {overrides}"));
        assert_eq!(error.code, ErrorCode::AuthProtocolError, "{overrides}");
    }
    for body in [&b""[..], b"null", b"[]", b"{", b"\xff\xfe"] {
        assert!(parse_device_code(body).is_err());
    }
}

#[test]
fn every_poll_answer_is_classified() {
    let error = |e: &str| json!({"error": e, "error_description": "trace 123"}).to_string();
    assert!(matches!(
        classify_poll(400, error("authorization_pending").as_bytes()),
        Poll::Pending
    ));
    assert!(matches!(
        classify_poll(400, error("slow_down").as_bytes()),
        Poll::SlowDown
    ));
    let failed = |body: String| match classify_poll(400, body.as_bytes()) {
        Poll::Failed(error) => error,
        _ => panic!("not a failure: {body}"),
    };
    assert_eq!(
        failed(error("authorization_declined")).code,
        ErrorCode::AuthCancelled
    );
    assert_eq!(failed(error("expired_token")).code, ErrorCode::AuthTimeout);
    assert_eq!(
        failed(error("bad_verification_code")).code,
        ErrorCode::AuthProtocolError
    );
    assert_eq!(
        failed(error("invalid_client")).code,
        ErrorCode::AuthForbidden
    );
    assert_eq!(failed("<html>".into()).code, ErrorCode::AuthProtocolError);
    // The description never reaches the error.
    let shown = format!("{:?}", failed(error("expired_token")));
    assert!(!shown.contains("trace 123"));
    // A 2xx without a usable token is a failure, not a success.
    assert!(matches!(classify_poll(200, b"{}"), Poll::Failed(_)));
    let tokens = json!({"token_type": "Bearer", "expires_in": 3600,
                        "access_token": "a", "refresh_token": "r"})
    .to_string();
    assert!(matches!(
        classify_poll(200, tokens.as_bytes()),
        Poll::Tokens(_)
    ));
}

const UNIT: Duration = Duration::from_millis(20);

fn short_code(expires: u64, interval: u64) -> DeviceCode {
    DeviceCode {
        device_code: SecretString::new("dev-code"),
        user_code: "ABCD-EFGH".into(),
        verification_uri: contract::DEVICE_LINK_URL.into(),
        expires_in: Duration::from_secs(expires),
        interval: Duration::from_secs(interval),
    }
}

/// A token endpoint that answers from a script, then repeats its last line.
async fn scripted(script: Vec<(u16, Value)>) -> (TestServer, Arc<AtomicUsize>) {
    let calls = Arc::new(AtomicUsize::new(0));
    let c = Arc::clone(&calls);
    let script = Arc::new(script);
    let server = TestServer::start(Arc::new(move |_: &Recorded| {
        let n = c.fetch_add(1, Ordering::SeqCst);
        let (status, body) = &script[n.min(script.len() - 1)];
        (*status, body.to_string())
    }))
    .await;
    (server, calls)
}

#[tokio::test]
async fn polling_waits_for_the_player_and_honours_slow_down() {
    let (server, _) = scripted(vec![
        (400, json!({"error": "authorization_pending"})),
        (400, json!({"error": "slow_down"})),
        (400, json!({"error": "authorization_pending"})),
        (
            200,
            json!({"token_type": "Bearer", "expires_in": 3600,
                   "access_token": "msa", "refresh_token": "r"}),
        ),
    ])
    .await;
    let http = AuthHttp::local(&server.base);
    let (_tx, rx) = watch::channel(false);
    let started = tokio::time::Instant::now();
    let tokens = poll(&http, "client", &short_code(900, 1), rx, UNIT)
        .await
        .unwrap();
    assert_eq!(tokens.access_token.expose(), "msa");
    // 1 + 1 + (1 + 5) + (1 + 5) units at least: slow_down stays in force.
    assert!(started.elapsed() >= UNIT * 14, "{:?}", started.elapsed());
    let requests = server.requests.lock().unwrap();
    assert_eq!(requests.len(), 4);
    let form: std::collections::HashMap<_, _> =
        url::form_urlencoded::parse(requests[0].body.as_bytes())
            .into_owned()
            .collect();
    assert_eq!(form["grant_type"], contract::DEVICE_CODE_GRANT);
    assert_eq!(form["device_code"], "dev-code");
    assert_eq!(form["client_id"], "client");
    assert!(!form.contains_key("client_secret"));
}

#[tokio::test]
async fn polling_stops_on_decline_expiry_and_cancel() {
    let (server, _) = scripted(vec![(400, json!({"error": "authorization_declined"}))]).await;
    let http = AuthHttp::local(&server.base);
    let (_tx, rx) = watch::channel(false);
    let error = poll(&http, "c", &short_code(900, 1), rx, UNIT)
        .await
        .err()
        .unwrap();
    assert_eq!(error.code, ErrorCode::AuthCancelled);
    assert_eq!(server.requests.lock().unwrap().len(), 1);

    // The code's own lifetime ends polling even while Microsoft keeps saying "pending".
    let (server, calls) = scripted(vec![(400, json!({"error": "authorization_pending"}))]).await;
    let http = AuthHttp::local(&server.base);
    let (_tx, rx) = watch::channel(false);
    let error = poll(&http, "c", &short_code(60, 10), rx, UNIT)
        .await
        .err()
        .unwrap();
    assert_eq!(error.code, ErrorCode::AuthTimeout);
    assert!(calls.load(Ordering::SeqCst) <= 6);

    // Cancel stops at once; a dropped sender too.
    let (server, calls) = scripted(vec![(400, json!({"error": "authorization_pending"}))]).await;
    let http = Arc::new(AuthHttp::local(&server.base));
    let (tx, rx) = watch::channel(false);
    let h = Arc::clone(&http);
    let task = tokio::spawn(async move { poll(&h, "c", &short_code(900, 1), rx, UNIT).await });
    tokio::time::sleep(UNIT * 3).await;
    tx.send(true).unwrap();
    let error = task.await.unwrap().err().unwrap();
    assert_eq!(error.code, ErrorCode::AuthCancelled);
    let after = calls.load(Ordering::SeqCst);
    tokio::time::sleep(UNIT * 5).await;
    assert_eq!(calls.load(Ordering::SeqCst), after);

    let (tx, rx) = watch::channel(false);
    let h = Arc::clone(&http);
    let task = tokio::spawn(async move { poll(&h, "c", &short_code(900, 1), rx, UNIT).await });
    drop(tx);
    assert_eq!(
        task.await.unwrap().err().unwrap().code,
        ErrorCode::AuthCancelled
    );
}

#[tokio::test]
async fn a_lost_connection_keeps_polling_until_the_code_expires() {
    let http = AuthHttp::local("http://127.0.0.1:1");
    let (_tx, rx) = watch::channel(false);
    let error = poll(&http, "c", &short_code(60, 5), rx, UNIT)
        .await
        .err()
        .unwrap();
    assert_eq!(error.code, ErrorCode::AuthTimeout);
}

#[tokio::test]
async fn request_reports_a_refused_registration() {
    let seen = Arc::new(Mutex::new(String::new()));
    let s = Arc::clone(&seen);
    let server = TestServer::start(Arc::new(move |r: &Recorded| {
        *s.lock().unwrap() = r.body.clone();
        (
            400,
            json!({"error": "unauthorized_client", "error_codes": [700016]}).to_string(),
        )
    }))
    .await;
    let http = AuthHttp::local(&server.base);
    let error = request(&http, "client").await.err().unwrap();
    assert_eq!(error.code, ErrorCode::AuthForbidden);
    let form: std::collections::HashMap<_, _> =
        url::form_urlencoded::parse(seen.lock().unwrap().as_bytes())
            .into_owned()
            .collect();
    assert_eq!(form["scope"], contract::SCOPES);
    assert_eq!(form["client_id"], "client");
}
