//! The launcher account from a phone (stage 5): the OAuth device
//! authorization grant against oauth.lapi.sh (`POST /v1/device`, `/link`, the
//! device-code grant of `/v1/token`).
//!
//! The launcher shows a short code and a QR code of `/link?code=…`; the player
//! signs in on the phone with the account's password and confirms, and the
//! launcher's poll gets the same tokens as after a sign-in in its window. The
//! secret `device_code` stays a [`SecretString`]; the short code goes only to the
//! window that asked for it, never to logs or the account status.

use std::time::Duration;

use chrono::{DateTime, Utc};
use serde::Serialize;
use tokio::sync::watch;

use super::{AccountProblem, Answer, CLIENT_ID, LauncherAccount, TokenAnswer, base, device};
use crate::auth::qr::{self, Qr};
use crate::secrets::SecretString;

pub(super) const GRANT: &str = "urn:ietf:params:oauth:grant-type:device_code";
/// Bounds on what the server names, so a wrong answer cannot make the launcher
/// poll forever or hammer the server.
const MIN_LIFETIME: u64 = 60;
const MAX_LIFETIME: u64 = 1800;
const MAX_INTERVAL: u64 = 60;
const SLOW_DOWN: u64 = 5;

/// What the window that asked shows: never stored or sent anywhere.
#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct PhoneCode {
    pub operation_id: String,
    /// `XXXX-XXXX`.
    pub user_code: String,
    /// The page where the code is typed (our `/link`).
    pub verification_uri: String,
    /// `/link?code=…`, built here from our own address, never taken from the answer.
    pub qr: Option<Qr>,
    pub expires_at: DateTime<Utc>,
}

/// The server's answer to `POST /v1/device`, validated.
pub(super) struct DeviceCode {
    pub device_code: SecretString,
    pub user_code: String,
    pub expires_in: Duration,
    pub interval: Duration,
}

fn seconds(value: Option<&serde_json::Value>) -> Option<u64> {
    value?.as_u64()
}

fn valid_user_code(code: &str) -> bool {
    let bytes = code.as_bytes();
    bytes.len() == 9
        && bytes[4] == b'-'
        && bytes
            .iter()
            .enumerate()
            .all(|(i, b)| i == 4 || b.is_ascii_uppercase() || b.is_ascii_digit())
}

/// The secret code: 43 characters of URL-safe base64, as the server makes them.
fn valid_device_code(code: &str) -> bool {
    code.len() == 43
        && code
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || b == b'-' || b == b'_')
}

/// The page where the code is typed: exactly our server's `/link`.
pub(super) fn link_page() -> String {
    format!("{}/link", base())
}

/// What the QR code holds.
pub(super) fn qr_target(user_code: &str) -> Option<String> {
    let mut url = url::Url::parse(&link_page()).ok()?;
    url.query_pairs_mut().append_pair("code", user_code);
    Some(url.into())
}

/// Parses a 200 answer of `POST /v1/device` strictly.
pub(super) fn parse_device_code(body: &serde_json::Value) -> Option<DeviceCode> {
    let text = |key: &str| body.get(key).and_then(serde_json::Value::as_str);
    let device_code = text("device_code").filter(|c| valid_device_code(c))?;
    let user_code = text("user_code").filter(|c| valid_user_code(c))?;
    // Another page would be a server that is not ours, or a mistake: refuse it
    // rather than send the player there.
    if text("verification_uri")? != link_page() {
        return None;
    }
    let expires_in =
        seconds(body.get("expires_in")).filter(|s| (MIN_LIFETIME..=MAX_LIFETIME).contains(s))?;
    let interval = seconds(body.get("interval")).filter(|s| (1..=MAX_INTERVAL).contains(s))?;
    Some(DeviceCode {
        device_code: SecretString::new(device_code),
        user_code: user_code.to_owned(),
        expires_in: Duration::from_secs(expires_in),
        interval: Duration::from_secs(interval),
    })
}

/// One poll's outcome.
pub(super) enum Poll {
    Tokens(Box<TokenAnswer>),
    Pending,
    SlowDown,
    Failed(AccountProblem),
}

pub(super) fn classify(answer: Answer) -> Poll {
    if answer.status == 200 {
        return match serde_json::from_value(answer.body) {
            Ok(tokens) => Poll::Tokens(Box::new(tokens)),
            Err(_) => Poll::Failed(AccountProblem::Server),
        };
    }
    match (answer.status, answer.error()) {
        (400, "authorization_pending") => Poll::Pending,
        (400 | 429, "slow_down") => Poll::SlowDown,
        (400, "access_denied") => Poll::Failed(AccountProblem::Declined),
        (400, "expired_token") => Poll::Failed(AccountProblem::CodeExpired),
        _ => Poll::Failed(answer.problem()),
    }
}

impl LauncherAccount {
    /// Asks the server for a code pair.
    pub(super) async fn request_device_code(
        &self,
        lang: &str,
    ) -> Result<DeviceCode, AccountProblem> {
        let answer = self
            .send(self.http.post(format!("{}/v1/device", base())).form(&[
                ("client_id", CLIENT_ID),
                ("device", &device()),
                ("lang", lang),
            ]))
            .await?;
        if answer.status != 200 {
            return Err(answer.problem());
        }
        parse_device_code(&answer.body).ok_or(AccountProblem::Server)
    }

    /// Polls until the player confirms, refuses, the code ends or `cancel` turns
    /// true (`Ok(None)`). Never faster than the server asks; `unit` is a second in
    /// production. A lost connection keeps polling until the code ends.
    pub(super) async fn poll_device_code(
        &self,
        code: &DeviceCode,
        mut cancel: watch::Receiver<bool>,
        unit: Duration,
    ) -> Result<Option<TokenAnswer>, AccountProblem> {
        let scale = |d: Duration| unit.saturating_mul(d.as_secs().try_into().unwrap_or(u32::MAX));
        let deadline = tokio::time::Instant::now() + scale(code.expires_in);
        let mut interval = code.interval;
        loop {
            if *cancel.borrow() {
                return Ok(None);
            }
            let wake = tokio::time::Instant::now() + scale(interval);
            if wake >= deadline {
                tokio::select! {
                    () = tokio::time::sleep_until(deadline) => return Err(AccountProblem::CodeExpired),
                    _ = cancel.changed() => return Ok(None),
                }
            }
            tokio::select! {
                () = tokio::time::sleep_until(wake) => {}
                // A dropped sender means the attempt is gone: stop as for a cancel.
                _ = cancel.changed() => return Ok(None),
            }
            let answer = self
                .send(self.http.post(format!("{}/v1/token", base())).form(&[
                    ("grant_type", GRANT),
                    ("device_code", code.device_code.expose()),
                    ("client_id", CLIENT_ID),
                ]))
                .await;
            let answer = match answer {
                Ok(answer) => answer,
                Err(AccountProblem::Network) => continue,
                Err(problem) => return Err(problem),
            };
            match classify(answer) {
                Poll::Tokens(tokens) => return Ok(Some(*tokens)),
                Poll::Pending => {}
                Poll::SlowDown => {
                    interval = (interval + Duration::from_secs(SLOW_DOWN))
                        .min(Duration::from_secs(MAX_INTERVAL));
                }
                Poll::Failed(problem) => return Err(problem),
            }
        }
    }
}

/// The server's short-code alphabet: consonants without look-alikes, 2 and 6.
const CODE_ALPHABET: &[u8] = b"BCDFGHJKMNPQRTVWXZ26";

/// A code from a link or typed: `XXXX-XXXX` of our alphabet, or `None`.
pub fn link_code(typed: &str) -> Option<String> {
    if typed.len() > 32 {
        return None;
    }
    let code: Vec<u8> = typed
        .bytes()
        .filter(|b| !matches!(b, b' ' | b'-'))
        .map(|b| b.to_ascii_uppercase())
        .collect();
    (code.len() == 8 && code.iter().all(|b| CODE_ALPHABET.contains(b))).then(|| {
        let text = String::from_utf8_lossy(&code).into_owned();
        format!("{}-{}", &text[..4], &text[4..])
    })
}

/// Which computer a code asks for, for the phone's confirmation (stage 6).
#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ComputerAsking {
    /// What the computer calls itself, such as `Windows (x86_64)`: at most 64
    /// characters, shown as text.
    pub device: String,
    /// When it asked, RFC 3339.
    pub asked_at: DateTime<Utc>,
    /// Where it asked from and where this phone is, two letters (`XX` unknown).
    pub country: String,
    pub here: String,
    /// They differ (or one is unknown): confirming takes "Sign in anyway".
    pub other_country: bool,
}

fn country_code(value: Option<&serde_json::Value>) -> Option<String> {
    value?
        .as_str()
        .filter(|c| c.len() == 2 && c.bytes().all(|b| b.is_ascii_uppercase()))
        .map(str::to_owned)
}

impl LauncherAccount {
    /// Asks which computer `code` names, with the account signed in on this phone.
    pub async fn computer_asking(
        &self,
        state: &crate::state::AppState,
        code: &str,
    ) -> Result<ComputerAsking, AccountProblem> {
        let code = link_code(code).ok_or(AccountProblem::CodeExpired)?;
        let token = self.access_token(state).await?;
        let answer = self
            .send(
                self.http
                    .post(format!("{}/v1/device/look", base()))
                    .bearer_auth(token.expose())
                    .json(&serde_json::json!({ "code": code })),
            )
            .await?;
        if answer.status != 200 {
            return Err(phone_problem(&answer));
        }
        let device = answer
            .body
            .get("device")
            .and_then(serde_json::Value::as_str)
            .filter(|d| {
                !d.is_empty() && d.chars().count() <= 64 && !d.chars().any(char::is_control)
            })
            .ok_or(AccountProblem::Server)?
            .to_owned();
        let asked_at = answer
            .body
            .get("created")
            .and_then(serde_json::Value::as_i64)
            .and_then(|at| DateTime::<Utc>::from_timestamp(at, 0))
            .ok_or(AccountProblem::Server)?;
        let country = country_code(answer.body.get("country")).ok_or(AccountProblem::Server)?;
        let here = country_code(answer.body.get("here")).ok_or(AccountProblem::Server)?;
        // Never fewer warnings than the server's own answer, or than the countries say.
        let other_country = answer
            .body
            .get("otherCountry")
            .and_then(serde_json::Value::as_bool)
            .unwrap_or(true)
            || country != here
            || country == "XX";
        Ok(ComputerAsking {
            device,
            asked_at,
            country,
            here,
            other_country,
        })
    }

    /// Confirms (`approve`) or refuses the computer's sign-in `code` names.
    pub async fn decide_computer(
        &self,
        state: &crate::state::AppState,
        code: &str,
        approve: bool,
        anyway: bool,
    ) -> Result<(), AccountProblem> {
        let code = link_code(code).ok_or(AccountProblem::CodeExpired)?;
        let token = self.access_token(state).await?;
        let answer = self
            .send(
                self.http
                    .post(format!("{}/v1/device/decide", base()))
                    .bearer_auth(token.expose())
                    .json(
                        &serde_json::json!({ "code": code, "approve": approve, "anyway": anyway }),
                    ),
            )
            .await?;
        if answer.status != 200 {
            return Err(phone_problem(&answer));
        }
        state.console().info(if approve {
            "Launcher account: a computer's sign-in was confirmed from this phone"
        } else {
            "Launcher account: a computer's sign-in was refused from this phone"
        });
        Ok(())
    }
}

/// An unknown or used code reads as an expired one: the computer gets a new code.
fn phone_problem(answer: &Answer) -> AccountProblem {
    match (answer.status, answer.error()) {
        (404, _) => AccountProblem::CodeExpired,
        // A session made with such a code confirms nothing until a password sign-in.
        (403, "password_needed") => AccountProblem::SignInAgain,
        (409, _) => AccountProblem::Server,
        _ => answer.problem(),
    }
}

/// The code for the window, with its QR code.
pub(super) fn shown(operation_id: String, code: &DeviceCode) -> PhoneCode {
    let expires = chrono::Duration::from_std(code.expires_in).unwrap_or_default();
    PhoneCode {
        operation_id,
        user_code: code.user_code.clone(),
        verification_uri: link_page(),
        qr: qr_target(&code.user_code).and_then(|target| qr::encode(&target)),
        expires_at: Utc::now() + expires,
    }
}

#[cfg(test)]
mod tests;
