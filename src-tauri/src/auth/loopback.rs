//! Short-lived loopback listener for the OAuth redirect.
//!
//!
//! The listener binds only loopback addresses, before the browser opens. It accepts
//! exactly one valid callback: the registered path with a matching `state`. Other
//! paths, wrong or duplicated parameters and malformed requests are answered and
//! ignored without consuming the attempt. Requests are size- and time-bounded, and
//! the callback query never reaches logs or the UI.

use std::net::{Ipv4Addr, Ipv6Addr, SocketAddr};
use std::sync::LazyLock;
use std::time::Duration;

use tokio::io::{AsyncReadExt, AsyncWriteExt};
use tokio::net::{TcpListener, TcpStream};
use tokio::sync::watch;

use super::contract;
use super::pkce::secrets_equal;
use crate::error::{ErrorCode, LauncherError, LauncherResult};
use crate::secrets::SecretString;

const MAX_REQUEST_BYTES: usize = 8 * 1024;
const CONNECTION_TIMEOUT: Duration = Duration::from_secs(5);

/// Android intent URI that brings `MainActivity` (`singleTask`) back to the
/// front without carrying any tokens or query parameters.
const ANDROID_RETURN_URI: &str =
    "intent://return#Intent;scheme=fenek;package=to.fenek.launcher;end";

/// Strict Content-Security-Policy for the self-contained loopback response:
/// inline styles and the embedded brand PNG only, no scripts, no network loads.
const RESPONSE_CSP: &str = "default-src 'none'; style-src 'unsafe-inline'; img-src data:; \
     base-uri 'none'; frame-ancestors 'none'";

/// Workbench styles copied from `services/oauth/src/pages.rs` and
/// `src/styles/tokens.css` so the localhost callback matches the launcher and
/// account pages in both light and dark modes.
const PAGE_STYLE: &str = r#":root{color-scheme:light;--color-bg:#f3f5f0;--color-surface:#ffffff;--color-surface-sunken:#eef2ec;--color-border:#d6ded8;--color-border-strong:#b9c6bd;--color-text:#15231c;--color-text-muted:#5b6b61;--color-accent:#1e7a4c;--color-accent-hover:#176a41;--color-accent-contrast:#ffffff;--color-focus:#1e7a4c;--color-success-bg:#e3f1e8;--color-success-text:#145a36;--color-warning-bg:#fbefd9;--color-warning-text:#7a4b12;--color-danger-bg:#fbe4e0;--color-danger-text:#9a3b2e}
@media (prefers-color-scheme:dark){:root{color-scheme:dark;--color-bg:#0f1713;--color-surface:#16211b;--color-surface-sunken:#121c17;--color-border:#263a2f;--color-border-strong:#36503f;--color-text:#e6efe9;--color-text-muted:#9db3a6;--color-accent:#3dd68c;--color-accent-hover:#5be0a0;--color-accent-contrast:#0e2a1e;--color-focus:#3dd68c;--color-success-bg:#1a3a2a;--color-success-text:#8fd9b4;--color-warning-bg:#3a2e18;--color-warning-text:#e0a458;--color-danger-bg:#3a1f1c;--color-danger-text:#f08a7a}}
*{box-sizing:border-box}
html,body{margin:0;min-height:100%;background:var(--color-bg);color:var(--color-text);font:0.9375rem/1.5 "Public Sans","Golos Text Variable","Noto Sans Arabic Variable",system-ui,-apple-system,"Segoe UI Variable","Segoe UI",Roboto,Ubuntu,"Noto Sans",sans-serif}
main{display:grid;gap:1rem;width:100%;max-width:26rem;min-height:100vh;min-height:100dvh;align-content:center;margin:0 auto;padding:1.5rem}
.brand{display:flex;align-items:center;gap:0.5rem;line-height:1.15}
.brand svg{flex:none;width:1.75rem;height:1.75rem}
.brand strong{display:block;font-size:0.9375rem;font-weight:700}
.brand span span{color:var(--color-text-muted);font-size:0.75rem}
.card{display:grid;gap:0.75rem;padding:1.25rem 1.5rem 1.5rem;border:1px solid var(--color-border);border-radius:12px;background:var(--color-surface)}
.badge{display:grid;place-items:center;width:3.5rem;height:3.5rem;margin-inline:auto;border-radius:999px;background:var(--color-success-bg);color:var(--color-success-text)}
.badge.err{background:var(--color-danger-bg);color:var(--color-danger-text)}
.badge.warn{background:var(--color-warning-bg);color:var(--color-warning-text)}
.badge svg{width:1.5rem;height:1.5rem;fill:none;stroke:currentColor;stroke-width:2;stroke-linecap:round;stroke-linejoin:round}
h1{margin:0;font-size:1.375rem;font-weight:700;line-height:1.2}
.card>p{margin:0;color:var(--color-text-muted)}
a.button{display:inline-flex;align-items:center;justify-content:center;gap:0.5rem;inline-size:100%;min-block-size:2.75rem;margin-block-start:0.25rem;padding:0 1rem;border:0;border-radius:8px;background:var(--color-accent);color:var(--color-accent-contrast);text-decoration:none;font:inherit;font-weight:600;line-height:1.25;cursor:pointer}
a.button:hover{background:var(--color-accent-hover)}
a.button:focus-visible{outline:2px solid var(--color-focus);outline-offset:2px}
.card>p.small{font-size:0.875rem}
@media (forced-colors:active){a.button{border:1px solid ButtonText}}"#;

/// Embedded launcher brand mark (`shared/brand/mark.png`), encoded once so the
/// response stays completely self-contained after the listener closes.
static BRAND_MARK: LazyLock<String> = LazyLock::new(|| {
    use base64::Engine as _;
    format!(
        "<svg viewBox=\"0 0 96 96\" aria-hidden=\"true\" focusable=\"false\">\
         <image width=\"96\" height=\"96\" href=\"data:image/png;base64,{}\"/></svg>",
        base64::engine::general_purpose::STANDARD
            .encode(include_bytes!("../../../shared/brand/mark.png"))
    )
});

/// Concept A stroke icons matching `src/components/Icon.tsx` (`check`, `x`, `warn`).
const CHECK_ICON: &str = "<svg viewBox=\"0 0 24 24\" aria-hidden=\"true\" focusable=\"false\">\
    <path d=\"M4.5 12 9.5 17 19.5 7\"/></svg>";
const CANCEL_ICON: &str = "<svg viewBox=\"0 0 24 24\" aria-hidden=\"true\" focusable=\"false\">\
    <path d=\"m5.5 5.5 13 13M18.5 5.5l-13 13\"/></svg>";
const WARN_ICON: &str = "<svg viewBox=\"0 0 24 24\" aria-hidden=\"true\" focusable=\"false\">\
    <path d=\"m12 3.5 9 17h-18ZM12 9v4\"/>\
    <circle cx=\"12\" cy=\"17\" r=\"1\" fill=\"currentColor\" stroke=\"none\"/></svg>";

/// The single accepted result of an attempt.
#[derive(Debug)]
pub enum Callback {
    Code(SecretString),
    /// The provider redirected with an OAuth error (for example consent denied).
    ProviderError(String),
}

pub struct LoopbackServer {
    v4: TcpListener,
    v6: Option<TcpListener>,
    port: u16,
    language: Option<String>,
}

impl LoopbackServer {
    /// Binds 127.0.0.1 on an ephemeral port and, when available, ::1 on the same
    /// port, because `localhost` may resolve to either. Never binds 0.0.0.0.
    /// A port another program already holds on ::1 is never used: the browser could
    /// hand that program the answer, so another port is tried. Only a system
    /// without IPv6 goes on with 127.0.0.1 alone.
    pub async fn bind() -> LauncherResult<Self> {
        let mut last = None;
        for _ in 0..8 {
            let v4 = TcpListener::bind(SocketAddr::from((Ipv4Addr::LOCALHOST, 0)))
                .await
                .map_err(|e| LauncherError::from_io(&e, "Getting ready to sign in"))?;
            let port = v4
                .local_addr()
                .map_err(|e| LauncherError::from_io(&e, "Getting ready to sign in"))?
                .port();
            match TcpListener::bind(SocketAddr::from((Ipv6Addr::LOCALHOST, port))).await {
                Ok(v6) => {
                    return Ok(Self {
                        v4,
                        v6: Some(v6),
                        port,
                        language: None,
                    });
                }
                Err(e) if e.kind() == std::io::ErrorKind::AddrInUse => last = Some(e),
                Err(_) => {
                    return Ok(Self {
                        v4,
                        v6: None,
                        port,
                        language: None,
                    });
                }
            }
        }
        let e = last.unwrap_or_else(|| std::io::ErrorKind::AddrInUse.into());
        Err(LauncherError::from_io(&e, "Getting ready to sign in"))
    }

    /// Sets the preferred launcher language for the callback completion page.
    /// When unset or empty, the browser's `Accept-Language` header is used.
    pub fn with_language(mut self, language: impl Into<String>) -> Self {
        let language = language.into();
        if !language.trim().is_empty() {
            self.language = Some(language);
        }
        self
    }

    pub fn port(&self) -> u16 {
        self.port
    }

    pub fn redirect_uri(&self) -> String {
        format!(
            "http://{}:{}{}",
            contract::REDIRECT_HOST,
            self.port,
            contract::REDIRECT_PATH
        )
    }

    /// Waits for the matching callback, a timeout or cancellation. The listener is
    /// dropped when this returns, so later callbacks find nothing listening.
    pub async fn wait(
        self,
        expected_state: &SecretString,
        timeout: Duration,
        cancel: watch::Receiver<bool>,
    ) -> LauncherResult<Callback> {
        self.wait_path(contract::REDIRECT_PATH, expected_state, timeout, cancel)
            .await
    }

    /// Waits for a callback on an explicit path (for example `/callback`).
    pub async fn wait_path(
        self,
        expected_path: &str,
        expected_state: &SecretString,
        timeout: Duration,
        mut cancel: watch::Receiver<bool>,
    ) -> LauncherResult<Callback> {
        let deadline = tokio::time::Instant::now() + timeout;
        loop {
            let accepted = tokio::select! {
                result = self.v4.accept() => result.ok().map(|(s, _)| s),
                result = accept_optional(self.v6.as_ref()) => result,
                () = tokio::time::sleep_until(deadline) => {
                    return Err(LauncherError::new(
                        ErrorCode::AuthTimeout,
                        "Sign-in took too long. Try signing in again.",
                    ));
                }
                changed = cancel.changed() => {
                    if changed.is_err() || *cancel.borrow() {
                        return Err(LauncherError::new(
                            ErrorCode::AuthCancelled,
                            "Sign-in was cancelled.",
                        ));
                    }
                    continue;
                }
            };
            let Some(stream) = accepted else { continue };
            if let Some(callback) = handle(
                stream,
                expected_path,
                expected_state,
                self.language.as_deref(),
            )
            .await
            {
                return Ok(callback);
            }
        }
    }
}

async fn accept_optional(listener: Option<&TcpListener>) -> Option<TcpStream> {
    match listener {
        Some(listener) => listener.accept().await.ok().map(|(s, _)| s),
        None => std::future::pending().await,
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum PageOutcome {
    Ok,
    Cancelled,
    Invalid,
}

/// Reads one request and answers it. Returns a callback only for a valid match.
async fn handle(
    mut stream: TcpStream,
    expected_path: &str,
    expected_state: &SecretString,
    preferred_language: Option<&str>,
) -> Option<Callback> {
    let request = tokio::time::timeout(CONNECTION_TIMEOUT, read_head(&mut stream))
        .await
        .ok()
        .flatten();
    let (status, outcome, result) = match request
        .as_deref()
        .map(|r| evaluate(r, expected_path, expected_state))
    {
        Some(Evaluation::Accepted(callback)) => {
            let outcome = match &callback {
                Callback::Code(_) => PageOutcome::Ok,
                Callback::ProviderError(_) => PageOutcome::Cancelled,
            };
            ("200 OK", outcome, Some(callback))
        }
        Some(Evaluation::NotFound) => ("404 Not Found", PageOutcome::Invalid, None),
        Some(Evaluation::Rejected) | None => ("400 Bad Request", PageOutcome::Invalid, None),
    };
    let lang = resolve_language(preferred_language, request.as_deref());
    let page = render_page(outcome, lang, cfg!(target_os = "android"));
    let response = format!(
        "HTTP/1.1 {status}\r\nContent-Type: text/html; charset=utf-8\r\nContent-Length: {}\r\n\
         Cache-Control: no-store\r\nReferrer-Policy: no-referrer\r\n\
         X-Content-Type-Options: nosniff\r\nX-Frame-Options: DENY\r\n\
         Content-Security-Policy: {RESPONSE_CSP}\r\nConnection: close\r\n\r\n{page}",
        page.len()
    );
    let _ = tokio::time::timeout(CONNECTION_TIMEOUT, stream.write_all(response.as_bytes())).await;
    let _ = stream.shutdown().await;
    result
}

fn resolve_language(preferred: Option<&str>, request: Option<&str>) -> &'static str {
    if let Some(lang) = preferred.filter(|l| !l.trim().is_empty()) {
        return crate::i18n::tag(lang);
    }
    if let Some(request) = request
        && let Some(header) = accept_language_header(request)
    {
        let tags = parse_accept_language(header);
        if let Some(resolved) = crate::i18n::resolve_preferred(tags) {
            return resolved;
        }
    }
    "en"
}

fn accept_language_header(request: &str) -> Option<&str> {
    request.lines().skip(1).find_map(|line| {
        let (name, value) = line.split_once(':')?;
        name.trim()
            .eq_ignore_ascii_case("accept-language")
            .then_some(value.trim())
    })
}

fn parse_accept_language(header: &str) -> Vec<&str> {
    let mut ranked: Vec<(u16, usize, &str)> = header
        .split(',')
        .enumerate()
        .filter_map(|(idx, part)| {
            let mut segments = part.split(';');
            let tag = segments.next()?.trim();
            if tag.is_empty() || tag == "*" {
                return None;
            }
            let mut weight = 1000u16;
            for param in segments {
                if let Some((k, v)) = param.split_once('=')
                    && k.trim().eq_ignore_ascii_case("q")
                {
                    let parsed = v.trim().parse::<f32>().ok()?;
                    if !parsed.is_finite() || parsed <= 0.0 {
                        return None;
                    }
                    weight = (parsed.clamp(0.0, 1.0) * 1000.0).round() as u16;
                }
            }
            Some((weight, idx, tag))
        })
        .collect();
    ranked.sort_by(|a, b| b.0.cmp(&a.0).then_with(|| a.1.cmp(&b.1)));
    ranked.into_iter().map(|(_, _, tag)| tag).collect()
}

fn escape_html(text: &str) -> String {
    let mut out = String::with_capacity(text.len());
    for c in text.chars() {
        match c {
            '&' => out.push_str("&amp;"),
            '<' => out.push_str("&lt;"),
            '>' => out.push_str("&gt;"),
            '"' => out.push_str("&quot;"),
            '\'' => out.push_str("&#39;"),
            _ => out.push(c),
        }
    }
    out
}

fn render_page(outcome: PageOutcome, language: &str, android: bool) -> String {
    let lang = crate::i18n::tag(language);
    let dir = crate::i18n::dir(lang);
    let subtitle = crate::i18n::t(lang, "authCallback.subtitle");
    let (badge_class, icon, heading, body, cta, footnote, auto_return) = match outcome {
        PageOutcome::Ok => (
            "badge",
            CHECK_ICON,
            crate::i18n::t(lang, "authCallback.okTitle"),
            crate::i18n::t(
                lang,
                if android {
                    "authCallback.okBodyAndroid"
                } else {
                    "authCallback.okBodyDesktop"
                },
            ),
            android.then(|| crate::i18n::t(lang, "authCallback.returnButton")),
            android.then(|| crate::i18n::t(lang, "authCallback.closeTab")),
            android,
        ),
        PageOutcome::Cancelled => (
            "badge err",
            CANCEL_ICON,
            crate::i18n::t(lang, "authCallback.cancelTitle"),
            crate::i18n::t(
                lang,
                if android {
                    "authCallback.cancelBodyAndroid"
                } else {
                    "authCallback.cancelBodyDesktop"
                },
            ),
            android.then(|| crate::i18n::t(lang, "authCallback.returnButton")),
            android.then(|| crate::i18n::t(lang, "authCallback.closeTab")),
            android,
        ),
        PageOutcome::Invalid => (
            "badge warn",
            WARN_ICON,
            crate::i18n::t(lang, "authCallback.invalidTitle"),
            crate::i18n::t(
                lang,
                if android {
                    "authCallback.invalidBodyAndroid"
                } else {
                    "authCallback.invalidBodyDesktop"
                },
            ),
            android.then(|| crate::i18n::t(lang, "authCallback.openButton")),
            None,
            false,
        ),
    };
    let refresh = if auto_return {
        format!("<meta http-equiv=\"refresh\" content=\"0;url={ANDROID_RETURN_URI}\">")
    } else {
        String::new()
    };
    let mut actions = String::new();
    if let Some(label) = cta {
        actions.push_str(&format!(
            "<a class=\"button\" href=\"{ANDROID_RETURN_URI}\">{}</a>",
            escape_html(label)
        ));
    }
    if let Some(note) = footnote
        && !note.is_empty()
    {
        actions.push_str(&format!("<p class=\"small\">{}</p>", escape_html(note)));
    }
    format!(
        "<!doctype html><html lang=\"{lang}\" dir=\"{dir}\"><head>\
         <meta charset=\"utf-8\">\
         <meta name=\"viewport\" content=\"width=device-width,initial-scale=1\">\
         <meta name=\"color-scheme\" content=\"light dark\">\
         {refresh}\
         <title>Fenek — {title}</title>\
         <style>{PAGE_STYLE}</style></head>\
         <body><main>\
         <div class=\"brand\">{mark}<span><strong>Fenek</strong><span>{subtitle}</span></span></div>\
         <div class=\"card\"><div class=\"{badge_class}\">{icon}</div>\
         <h1>{title}</h1><p>{body}</p>{actions}</div>\
         </main></body></html>",
        lang = escape_html(lang),
        dir = escape_html(dir),
        title = escape_html(heading),
        mark = *BRAND_MARK,
        subtitle = escape_html(subtitle),
        body = escape_html(body),
    )
}

async fn read_head(stream: &mut TcpStream) -> Option<String> {
    let mut buffer = Vec::with_capacity(1024);
    let mut chunk = [0u8; 1024];
    loop {
        let read = stream.read(&mut chunk).await.ok()?;
        if read == 0 {
            return None;
        }
        buffer.extend_from_slice(&chunk[..read]);
        if buffer.windows(4).any(|w| w == b"\r\n\r\n") {
            return String::from_utf8(buffer).ok();
        }
        if buffer.len() > MAX_REQUEST_BYTES {
            return None;
        }
    }
}

enum Evaluation {
    Accepted(Callback),
    NotFound,
    Rejected,
}

fn evaluate(request: &str, expected_path: &str, expected_state: &SecretString) -> Evaluation {
    let Some(line) = request.lines().next() else {
        return Evaluation::Rejected;
    };
    let mut parts = line.split(' ');
    let (Some("GET"), Some(target), Some(version), None) =
        (parts.next(), parts.next(), parts.next(), parts.next())
    else {
        return Evaluation::Rejected;
    };
    if !version.starts_with("HTTP/1.") {
        return Evaluation::Rejected;
    }
    let (path, query) = target.split_once('?').unwrap_or((target, ""));
    if path != expected_path {
        return Evaluation::NotFound;
    }
    let mut state = None;
    let mut code = None;
    let mut error = None;
    for (key, value) in url::form_urlencoded::parse(query.as_bytes()) {
        let slot = match key.as_ref() {
            "state" => &mut state,
            "code" => &mut code,
            "error" => &mut error,
            _ => continue,
        };
        if slot.is_some() {
            return Evaluation::Rejected; // duplicated parameter
        }
        *slot = Some(value.into_owned());
    }
    let Some(state) = state else {
        return Evaluation::Rejected;
    };
    if !secrets_equal(&state, expected_state.expose()) {
        return Evaluation::Rejected;
    }
    match (code, error) {
        (Some(code), None) if !code.is_empty() => {
            Evaluation::Accepted(Callback::Code(SecretString::new(code)))
        }
        (None, Some(error)) => Evaluation::Accepted(Callback::ProviderError(
            // Only a short, safe identifier is kept, never the description.
            error
                .chars()
                .take(64)
                .filter(|c| c.is_ascii_alphanumeric() || *c == '_')
                .collect(),
        )),
        _ => Evaluation::Rejected,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    async fn send(port: u16, request: &str) -> String {
        let mut stream = TcpStream::connect(("127.0.0.1", port)).await.unwrap();
        stream.write_all(request.as_bytes()).await.unwrap();
        let mut response = String::new();
        let _ = stream.read_to_string(&mut response).await;
        response
    }

    fn get(path: &str) -> String {
        format!("GET {path} HTTP/1.1\r\nHost: localhost\r\n\r\n")
    }

    #[tokio::test]
    async fn accepts_only_the_matching_callback() {
        let server = LoopbackServer::bind().await.unwrap();
        let port = server.port();
        assert!(server.redirect_uri().starts_with("http://localhost:"));
        let state = SecretString::new("expected-state");
        let (_cancel_tx, cancel_rx) = watch::channel(false);
        let waiter = tokio::spawn(async move {
            server
                .wait(&state, Duration::from_secs(10), cancel_rx)
                .await
        });

        assert!(
            send(port, &get("/favicon.ico"))
                .await
                .starts_with("HTTP/1.1 404")
        );
        assert!(
            send(port, &get("/?code=x&state=wrong"))
                .await
                .starts_with("HTTP/1.1 400")
        );
        assert!(
            send(port, &get("/?code=x&code=y&state=expected-state"))
                .await
                .starts_with("HTTP/1.1 400")
        );
        assert!(
            send(port, "garbage\r\n\r\n")
                .await
                .starts_with("HTTP/1.1 400")
        );
        let ok = send(port, &get("/?code=the-code&state=expected-state")).await;
        assert!(ok.starts_with("HTTP/1.1 200"));
        assert!(ok.contains("Cache-Control: no-store"));
        assert!(!ok.contains("the-code"), "the code is never echoed");

        match waiter.await.unwrap().unwrap() {
            Callback::Code(code) => assert_eq!(code.expose(), "the-code"),
            other => panic!("{other:?}"),
        }
        // The attempt is over: nothing listens any more.
        assert!(TcpStream::connect(("127.0.0.1", port)).await.is_err());
    }

    #[tokio::test]
    async fn provider_error_ends_the_attempt() {
        let server = LoopbackServer::bind().await.unwrap();
        let port = server.port();
        let state = SecretString::new("s");
        let (_tx, rx) = watch::channel(false);
        let waiter =
            tokio::spawn(async move { server.wait(&state, Duration::from_secs(10), rx).await });
        send(
            port,
            &get("/?error=access_denied&error_description=user+said+no&state=s"),
        )
        .await;
        match waiter.await.unwrap().unwrap() {
            Callback::ProviderError(error) => assert_eq!(error, "access_denied"),
            other => panic!("{other:?}"),
        }
    }

    #[tokio::test]
    async fn timeout_and_cancel_are_reported() {
        let server = LoopbackServer::bind().await.unwrap();
        let (_tx, rx) = watch::channel(false);
        let error = server
            .wait(&SecretString::new("s"), Duration::from_millis(100), rx)
            .await
            .unwrap_err();
        assert_eq!(error.code, ErrorCode::AuthTimeout);

        let server = LoopbackServer::bind().await.unwrap();
        let port = server.port();
        let (tx, rx) = watch::channel(false);
        let waiter = tokio::spawn(async move {
            server
                .wait(&SecretString::new("s"), Duration::from_secs(10), rx)
                .await
        });
        tx.send(true).unwrap();
        assert_eq!(
            waiter.await.unwrap().unwrap_err().code,
            ErrorCode::AuthCancelled
        );
        // A late callback after cancel reaches no listener.
        assert!(TcpStream::connect(("127.0.0.1", port)).await.is_err());
    }

    #[tokio::test]
    async fn oversized_requests_are_rejected() {
        let server = LoopbackServer::bind().await.unwrap();
        let port = server.port();
        let (_tx, rx) = watch::channel(false);
        let waiter = tokio::spawn(async move {
            server
                .wait(&SecretString::new("s"), Duration::from_secs(5), rx)
                .await
        });
        let huge = format!("GET /?state=s&code={} HTTP/1.1\r\n\r\n", "a".repeat(10_000));
        let response = send(port, &huge).await;
        assert!(response.is_empty() || response.starts_with("HTTP/1.1 400"));
        send(port, &get("/?state=s&code=ok")).await;
        assert!(matches!(waiter.await.unwrap().unwrap(), Callback::Code(_)));
    }

    #[tokio::test]
    async fn callback_page_is_styled_localized_and_locked_down() {
        let server = LoopbackServer::bind().await.unwrap().with_language("ru");
        let port = server.port();
        let state = SecretString::new("expected-state");
        let (_tx, rx) = watch::channel(false);
        let waiter =
            tokio::spawn(async move { server.wait(&state, Duration::from_secs(10), rx).await });

        let response = send(port, &get("/?code=secret-code&state=expected-state")).await;
        assert!(response.starts_with("HTTP/1.1 200 OK"));
        assert!(response.contains("Cache-Control: no-store"));
        assert!(response.contains("Referrer-Policy: no-referrer"));
        assert!(response.contains("X-Frame-Options: DENY"));
        assert!(response.contains("X-Content-Type-Options: nosniff"));
        assert!(response.contains(RESPONSE_CSP));
        assert!(response.contains("<html lang=\"ru\" dir=\"ltr\">"));
        assert!(response.contains("name=\"viewport\""));
        assert!(response.contains("data:image/png;base64,"));
        assert!(response.contains(crate::i18n::t("ru", "authCallback.okTitle")));
        assert!(!response.contains("<script"));
        assert!(!response.contains("secret-code"));
        assert!(!response.contains("expected-state"));
        assert!(matches!(waiter.await.unwrap().unwrap(), Callback::Code(_)));
    }

    #[test]
    fn accept_language_fallback_and_rtl_direction_work() {
        let req = "GET / HTTP/1.1\r\nHost: localhost\r\nAccept-Language: zz-ZZ;q=0.9, ru-RU;q=0.8, en;q=0.7\r\n\r\n";
        assert_eq!(resolve_language(None, Some(req)), "ru");
        assert_eq!(resolve_language(Some("de"), Some(req)), "de");
        assert_eq!(
            resolve_language(
                None,
                Some("GET / HTTP/1.1\r\nAccept-Language: ru;q=0, ar-SA;q=0.9\r\n\r\n")
            ),
            "ar"
        );
        let rtl_page = render_page(PageOutcome::Ok, "ar", false);
        assert!(rtl_page.contains("<html lang=\"ar\" dir=\"rtl\">"));
    }

    #[test]
    fn android_page_includes_return_button_and_safe_refresh_only_for_callbacks() {
        let ok_android = render_page(PageOutcome::Ok, "en", true);
        assert!(ok_android.contains(&format!(
            "<meta http-equiv=\"refresh\" content=\"0;url={ANDROID_RETURN_URI}\">"
        )));
        assert!(ok_android.contains(&format!(
            "<a class=\"button\" href=\"{ANDROID_RETURN_URI}\">"
        )));
        assert!(ok_android.contains(crate::i18n::t("en", "authCallback.returnButton")));

        let cancel_android = render_page(PageOutcome::Cancelled, "en", true);
        assert!(cancel_android.contains("http-equiv=\"refresh\""));
        assert!(cancel_android.contains("badge err"));
        assert!(cancel_android.contains(&escape_html(crate::i18n::t(
            "en",
            "authCallback.cancelTitle"
        ))));

        let invalid_android = render_page(PageOutcome::Invalid, "en", true);
        assert!(!invalid_android.contains("http-equiv=\"refresh\""));
        assert!(invalid_android.contains("badge warn"));
        assert!(invalid_android.contains(crate::i18n::t("en", "authCallback.openButton")));

        let ok_desktop = render_page(PageOutcome::Ok, "en", false);
        assert!(!ok_desktop.contains("http-equiv=\"refresh\""));
        assert!(!ok_desktop.contains(ANDROID_RETURN_URI));
        assert!(ok_desktop.contains(crate::i18n::t("en", "authCallback.okBodyDesktop")));
    }

    #[test]
    fn html_escaping_handles_all_special_characters() {
        assert_eq!(
            escape_html(r#"<script>"x"&'y'</script>"#),
            "&lt;script&gt;&quot;x&quot;&amp;&#39;y&#39;&lt;/script&gt;"
        );
    }
}
