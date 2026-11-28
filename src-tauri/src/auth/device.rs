//! Microsoft sign-in from a phone: the OAuth device authorization grant (RFC 8628).
//!
//!
//! The launcher asks Microsoft for a code pair, shows the short code (and a QR code
//! of Microsoft's own page) in its window, and polls the token endpoint at the
//! interval Microsoft names until the player has signed in on another device, has
//! declined, or the code has expired. The tokens it gets are the same as after a
//! browser sign-in; the rest of the chain is [`super::flow`].
//!
//! The secret `device_code` stays a [`SecretString`] in memory. The short user code is
//! not a credential on its own, but it is what a scammer would ask a victim to type,
//! so it never goes to logs, diagnostics or the account status; only the window that
//! asked for it gets it.

use std::time::Duration;

use serde_json::Value;
use tokio::sync::watch;
use url::Url;

use super::contract;
use super::http::AuthHttp;
use super::protocol::{self, MsaTokens};
use crate::error::{ErrorCode, LauncherError, LauncherResult};
use crate::secrets::SecretString;

/// Microsoft's answer to a device authorization request, validated.
pub struct DeviceCode {
    pub device_code: SecretString,
    /// The code the player types, for example `ABCD-EFGH`: 4–16 characters of
    /// `[A-Z0-9-]` (upper-cased).
    pub user_code: String,
    /// The page where the code is typed: HTTPS on a Microsoft host.
    pub verification_uri: String,
    pub expires_in: Duration,
    pub interval: Duration,
}

impl DeviceCode {
    /// What the QR code holds: Microsoft's link page with the code filled in, or
    /// `None` when Microsoft named another page (then the window shows the page and
    /// the code as text only).
    pub fn qr_target(&self) -> Option<String> {
        let page = Url::parse(&self.verification_uri).ok()?;
        let link = Url::parse(contract::DEVICE_LINK_URL).ok()?;
        let same_page = matches!(page.host_str(), Some("www.microsoft.com" | "microsoft.com"))
            && page.path().trim_end_matches('/') == link.path()
            && page.query().is_none();
        if !same_page {
            return None;
        }
        let mut target = link;
        target.query_pairs_mut().append_pair("otc", &self.user_code);
        Some(target.into())
    }
}

fn protocol_error() -> LauncherError {
    LauncherError::new(
        ErrorCode::AuthProtocolError,
        "The sign-in service sent a reply the launcher doesn’t understand.",
    )
    .with_detail("step", "device_code")
}

/// Form for the device authorization request.
pub fn device_code_form(client_id: &str) -> Vec<(&'static str, String)> {
    vec![
        ("client_id", client_id.to_owned()),
        ("scope", contract::SCOPES.to_owned()),
    ]
}

/// Form for one poll of the token endpoint.
pub fn poll_form(client_id: &str, device_code: &str) -> Vec<(&'static str, String)> {
    vec![
        ("client_id", client_id.to_owned()),
        ("grant_type", contract::DEVICE_CODE_GRANT.to_owned()),
        ("device_code", device_code.to_owned()),
    ]
}

fn valid_user_code(code: &str) -> bool {
    (4..=16).contains(&code.len())
        && code.bytes().all(|b| b.is_ascii_alphanumeric() || b == b'-')
        && code.bytes().any(|b| b.is_ascii_alphanumeric())
}

fn valid_verification_uri(uri: &str) -> bool {
    if uri.len() > 200 {
        return false;
    }
    let Ok(url) = Url::parse(uri) else {
        return false;
    };
    url.scheme() == "https"
        && url.username().is_empty()
        && url.password().is_none()
        && url.port().is_none()
        && url.fragment().is_none()
        && url
            .host_str()
            .is_some_and(|host| contract::DEVICE_PAGE_HOSTS.contains(&host))
}

fn seconds(value: Option<&Value>) -> Option<u64> {
    match value? {
        Value::Number(n) => n.as_u64(),
        // Some Microsoft endpoints have sent numbers as strings.
        Value::String(s) if s.len() <= 6 => s.parse().ok(),
        _ => None,
    }
}

/// Parses a successful (2xx) device authorization response strictly.
pub fn parse_device_code(body: &[u8]) -> Result<DeviceCode, LauncherError> {
    let value: Value = serde_json::from_slice(body).map_err(|_| protocol_error())?;
    let text = |key: &str| {
        value
            .get(key)
            .and_then(Value::as_str)
            .filter(|s| !s.is_empty())
            .ok_or_else(protocol_error)
    };
    let device_code = text("device_code")?;
    if device_code.len() > 4096 {
        return Err(protocol_error());
    }
    let user_code = text("user_code")?.to_ascii_uppercase();
    if !valid_user_code(&user_code) {
        return Err(protocol_error());
    }
    let verification_uri = text("verification_uri")?;
    if !valid_verification_uri(verification_uri) {
        return Err(protocol_error());
    }
    let expires_in = seconds(value.get("expires_in"))
        .filter(|s| {
            (contract::DEVICE_MIN_LIFETIME_SECONDS..=contract::DEVICE_MAX_LIFETIME_SECONDS)
                .contains(s)
        })
        .ok_or_else(protocol_error)?;
    let interval = match value.get("interval") {
        None | Some(Value::Null) => contract::DEVICE_DEFAULT_INTERVAL_SECONDS,
        some => seconds(some)
            .filter(|s| (1..=contract::DEVICE_MAX_INTERVAL_SECONDS).contains(s))
            .ok_or_else(protocol_error)?,
    };
    Ok(DeviceCode {
        device_code: SecretString::new(device_code),
        user_code,
        verification_uri: verification_uri.to_owned(),
        expires_in: Duration::from_secs(expires_in),
        interval: Duration::from_secs(interval),
    })
}

/// One poll's outcome.
pub enum Poll {
    Tokens(MsaTokens),
    /// `authorization_pending`: the player has not finished yet.
    Pending,
    /// `slow_down`: poll less often.
    SlowDown,
    /// Anything that ends the sign-in.
    Failed(LauncherError),
}

/// Classifies a token endpoint response to a device-code poll.
pub fn classify_poll(status: u16, body: &[u8]) -> Poll {
    if (200..300).contains(&status) {
        return match protocol::parse_msa_tokens(body) {
            Ok(tokens) => Poll::Tokens(tokens),
            Err(error) => Poll::Failed(error),
        };
    }
    let error = serde_json::from_slice::<Value>(body).ok().and_then(|v| {
        v.get("error")
            .and_then(Value::as_str)
            .filter(|e| e.len() <= 64)
            .map(str::to_owned)
    });
    match error.as_deref() {
        Some("authorization_pending") => Poll::Pending,
        Some("slow_down") => Poll::SlowDown,
        Some("authorization_declined" | "access_denied") => Poll::Failed(LauncherError::new(
            ErrorCode::AuthCancelled,
            "Sign-in was declined on the other device.",
        )),
        Some("expired_token") => Poll::Failed(expired()),
        Some("bad_verification_code") => Poll::Failed(
            LauncherError::new(
                ErrorCode::AuthProtocolError,
                "Microsoft didn’t recognise the sign-in code. Get a new code.",
            )
            .with_detail("oauthError", "bad_verification_code"),
        ),
        _ => Poll::Failed(protocol::classify_msa_error(status, body)),
    }
}

fn expired() -> LauncherError {
    LauncherError::new(
        ErrorCode::AuthTimeout,
        "The sign-in code has expired. Get a new one.",
    )
}

fn cancelled() -> LauncherError {
    LauncherError::new(ErrorCode::AuthCancelled, "Sign-in was cancelled.")
}

/// Asks Microsoft for a device code.
pub async fn request(http: &AuthHttp, client_id: &str) -> LauncherResult<DeviceCode> {
    let response = http
        .post_form(&http.endpoints.device_code, &device_code_form(client_id))
        .await?;
    if response.is_success() {
        parse_device_code(&response.body)
    } else {
        Err(
            protocol::classify_msa_error(response.status, &response.body)
                .with_detail("step", "device_code"),
        )
    }
}

/// Polls until the player signs in, declines, the code expires or `cancel` turns
/// true. Never polls faster than Microsoft asks; `unit` is one second in production
/// and shorter in tests. A lost connection keeps polling until the code expires.
pub async fn poll(
    http: &AuthHttp,
    client_id: &str,
    code: &DeviceCode,
    mut cancel: watch::Receiver<bool>,
    unit: Duration,
) -> LauncherResult<MsaTokens> {
    let scale = |d: Duration| unit.saturating_mul(d.as_secs().try_into().unwrap_or(u32::MAX));
    let deadline = tokio::time::Instant::now() + scale(code.expires_in);
    let mut interval = code.interval;
    let form = poll_form(client_id, code.device_code.expose());
    loop {
        if *cancel.borrow() {
            return Err(cancelled());
        }
        let wake = tokio::time::Instant::now() + scale(interval);
        if wake >= deadline {
            tokio::select! {
                () = tokio::time::sleep_until(deadline) => return Err(expired()),
                _ = cancel.changed() => return Err(cancelled()),
            }
        }
        tokio::select! {
            () = tokio::time::sleep_until(wake) => {}
            changed = cancel.changed() => {
                // A dropped sender means the attempt is gone: stop as for a cancel.
                let _ = changed;
                return Err(cancelled());
            }
        }
        let response = match http.post_form(&http.endpoints.token, &form).await {
            Ok(response) => response,
            Err(error) if error.code == ErrorCode::NetworkError => continue,
            Err(error) => return Err(error),
        };
        match classify_poll(response.status, &response.body) {
            Poll::Tokens(tokens) => return Ok(tokens),
            Poll::Pending => {}
            Poll::SlowDown => {
                interval = (interval + Duration::from_secs(contract::DEVICE_SLOW_DOWN_SECONDS))
                    .min(Duration::from_secs(contract::DEVICE_MAX_INTERVAL_SECONDS));
            }
            Poll::Failed(error) => return Err(error),
        }
    }
}

#[cfg(test)]
mod tests;
