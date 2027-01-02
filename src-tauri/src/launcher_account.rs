//! The launcher account at oauth.lapi.sh.
//!
//! Signing in and registering happen on oauth.lapi.sh's own pages, in a
//! window of the launcher with no address bar, no IPC and no other site: the
//! password never passes through the launcher's interface. The window runs an
//! OAuth authorization code flow with PKCE; when the pages finish, they go to
//! `/app/done?code=…&state=…`, which the window stops and hands to
//! [`LauncherAccount::finish`]. The refresh token then lives in the OS
//! credential vault, the access token (10 minutes) only in memory; who the
//! account is (ID, nick) is kept in `accounts.json`.

use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};
use std::time::Duration;

use serde::{Deserialize, Serialize};
use tauri::{AppHandle, Manager, Runtime};

use crate::auth::pkce::{Pkce, new_state, secrets_equal};
use crate::auth::vault::SecretStore;
use crate::secrets::SecretString;
use crate::state::AppState;
use crate::storage::models::{LauncherAccountRecord, ProfileRef};
use crate::sync::lock;

pub(crate) mod known;
mod phone;
pub use phone::{ComputerAsking, PhoneCode, link_code};

/// The window's label; it gets no capability, so its pages cannot call the
/// launcher.
pub const WINDOW: &str = "launcher-account";
/// Up to 1.2.8 the sign-in lay here, one for every data folder of the system user;
/// it moves under its account's own [`vault_key`] when it is first used.
pub(crate) const OLD_VAULT_KEY: &str = "launcher-account-refresh";
const CLIENT_ID: &str = "launcher";
const MAX_RESPONSE_BYTES: usize = 64 * 1024;
/// The account's export: its sessions and a year of events.
const MAX_EXPORT_BYTES: usize = 4 * 1024 * 1024;

/// oauth.lapi.sh on the way in use, or the server a test build was
/// made for (`LAUNCHER_ACCOUNT_URL` at build time; release builds never set it).
/// A sign-in stays on the name it began on: the server takes its code back
/// there only.
pub fn base() -> String {
    #[cfg(test)]
    if let Some(local) = tests::LOCAL_SERVER.with(std::cell::Cell::get) {
        return local.to_owned();
    }
    match option_env!("LAUNCHER_ACCOUNT_URL").filter(|u| !u.trim().is_empty()) {
        Some(test_server) => test_server.to_owned(),
        None => crate::routes::base(crate::routes::Service::Oauth),
    }
}

/// The vault entry of an account's refresh token: its own, so a launcher with
/// another data folder and another account never takes this one's sign-in.
pub(crate) fn vault_key(account: &str) -> String {
    format!("{OLD_VAULT_KEY}:{account}")
}

fn done_url(server: &str) -> String {
    format!("{server}/app/done")
}

/// What went wrong, for the interface to say in the player's language.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum AccountProblem {
    /// oauth.lapi.sh could not be reached.
    Network,
    /// The sign-in ended or was refused: sign in again.
    SignInAgain,
    NickTaken,
    NickReserved,
    NickInvalid,
    TooMany,
    /// The system credential store did not keep the sign-in.
    Vault,
    /// The export could not be written where it was asked to be saved.
    NotSaved,
    /// The sign-in from a phone was refused there ("Not me").
    Declined,
    /// The phone's code ended before anyone confirmed it.
    CodeExpired,
    /// Not an email address (a grown-up's).
    EmailInvalid,
    /// The address's domain takes no mail: it does not exist or says so
    /// (a typo such as `gmaii.com`).
    EmailNoMail,
    /// The grown-up's email given is the account's own.
    AdultOwnEmail,
    /// A confirmed grown-up's email is kept: it is removed first.
    AdultKept,
    /// The account's password typed for a change was not right.
    WrongPassword,
    /// The new address is another account's.
    EmailTaken,
    /// The change was asked without the password, and it needs it.
    PasswordNeeded,
    /// The account came back by a recovery lately: its nick stays.
    Held,
    /// The account has 2FA, which the launcher does not ask for: the change
    /// is made in the account's security settings on the web.
    SecondFactor,
    /// The change waits until the account's own email is confirmed.
    EmailNotConfirmed,
    Server,
}

/// A password typed for a change to the account's ways back: the
/// server checks it; here only that there is one, within the server's bound.
fn password_typed(password: &str) -> Result<(), AccountProblem> {
    if password.is_empty() || password.chars().count() > 1024 {
        Err(AccountProblem::WrongPassword)
    } else {
        Ok(())
    }
}

/// The longest address the server takes (its `rules::EMAIL_MAX`).
const EMAIL_MAX: usize = 254;

/// A new address for the account, as typed: one word with an `@`, within the
/// server's bound. The server checks the rest.
fn email_typed(email: &str) -> Result<&str, AccountProblem> {
    let email = email.trim();
    if email.is_empty()
        || email.len() > EMAIL_MAX
        || !email.contains('@')
        || email.chars().any(|c| c.is_whitespace() || c.is_control())
    {
        Err(AccountProblem::EmailInvalid)
    } else {
        Ok(email)
    }
}

/// What a change of the address came to. Asked without the password, a
/// refused password means the service wants it: the one change without it is
/// spent or the account is not new.
fn email_result(answer: &Answer, with_password: bool) -> Result<(), AccountProblem> {
    if answer.status == 204 {
        return Ok(());
    }
    match answer.problem() {
        AccountProblem::WrongPassword if !with_password => Err(AccountProblem::PasswordNeeded),
        problem => Err(problem),
    }
}

/// "Account protection" and security methods as the interface shows them: masked,
/// dates as RFC 3339.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct SafetyView {
    pub has_password: bool,
    pub adult_email: Option<AdultView>,
    pub code_made: Option<String>,
    /// Devices whose launcher keeps a key for the account, newest use first.
    pub devices: Vec<DeviceView>,
    /// A recovery from a known device waiting to finish, which the owner can stop.
    pub recovery: Option<RecoveryView>,
    pub totp: TotpView,
    pub passkeys: Vec<PasskeyView>,
    pub social: Vec<SocialView>,
}

impl Default for SafetyView {
    fn default() -> Self {
        Self {
            has_password: true,
            adult_email: None,
            code_made: None,
            devices: Vec::new(),
            recovery: None,
            totp: TotpView::default(),
            passkeys: Vec::new(),
            social: Vec::new(),
        }
    }
}

/// Two-factor authenticator app state.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct TotpView {
    pub enabled: bool,
    pub added: Option<String>,
    pub backup_codes_left: u32,
}

/// One registered passkey summary.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct PasskeyView {
    pub id: String,
    pub name: String,
    pub synced: bool,
    pub created: Option<String>,
    pub last_used: Option<String>,
}

/// One connected third-party sign-in provider.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct SocialView {
    pub provider: String,
    pub masked_email: String,
    pub linked: Option<String>,
    pub last_used: Option<String>,
}

/// A device that can bring the account back (stage 3).
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct DeviceView {
    pub id: String,
    /// What the device called itself; shown as text.
    pub name: String,
    /// `computer` or `phone`.
    pub kind: String,
    pub last_used: Option<String>,
    /// This launcher's own key.
    pub current: bool,
}

/// "Is this you?": a recovery waiting to finish.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct RecoveryView {
    pub id: String,
    /// Two letters, `XX` unknown.
    pub country: String,
    pub device: String,
    pub ends: String,
}

/// A short text from the server, shown as text: bounded, without control characters.
fn shown(text: Option<&serde_json::Value>, max: usize) -> Option<String> {
    text.and_then(|t| t.as_str())
        .filter(|t| t.len() <= max && !t.chars().any(char::is_control))
        .map(str::to_owned)
}

/// The account's address as the service has it (never kept here).
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct AccountEmail {
    pub email: String,
    /// A letter to it came back: no such mailbox.
    pub bounced: bool,
    /// The last letter did not fit: the mailbox is full. Another may be sent.
    pub full: bool,
    /// Letters take hours right now: the service's mail server takes none.
    pub late: bool,
}

/// The address and its marks from the service's `/v1/me`; a missing mark is none.
fn account_email(me: &serde_json::Value) -> Option<AccountEmail> {
    let marked = |key: &str| me.get(key).and_then(serde_json::Value::as_bool) == Some(true);
    Some(AccountEmail {
        email: shown(me.get("email"), EMAIL_MAX)?,
        bounced: marked("emailBounced"),
        full: marked("emailFull"),
        late: marked("emailLate"),
    })
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct AdultView {
    /// `m***@mail.ru`, as the server masked it.
    pub masked: String,
    pub confirmed: bool,
    /// When it goes, if its removal was asked.
    pub leaves: Option<String>,
}

/// Unix seconds as RFC 3339, within years a person can mean.
fn when(seconds: Option<i64>) -> Option<String> {
    seconds
        .filter(|s| (0..=253_402_300_799).contains(s))
        .and_then(|s| chrono::DateTime::from_timestamp(s, 0))
        .map(|t| t.to_rfc3339())
}

/// The server's answer about "Account protection", checked and bounded; `here`
/// is the service's id for this launcher's key.
fn safety_view(answer: Answer, here: Option<&str>) -> Result<SafetyView, AccountProblem> {
    if answer.status != 200 || !answer.body.is_object() {
        return Err(answer.problem());
    }
    let has_password = answer
        .body
        .get("hasPassword")
        .and_then(|v| v.as_bool())
        .unwrap_or(true);
    let adult = answer.body.get("adultEmail").filter(|a| a.is_object());
    let adult_email = match adult {
        None => None,
        Some(a) => {
            let masked = a
                .get("masked")
                .and_then(|m| m.as_str())
                .filter(|m| m.len() <= 260 && !m.chars().any(char::is_control))
                .ok_or(AccountProblem::Server)?;
            Some(AdultView {
                masked: masked.to_owned(),
                confirmed: a.get("confirmed").and_then(|c| c.as_bool()) == Some(true),
                leaves: when(a.get("leaves").and_then(|l| l.as_i64())),
            })
        }
    };
    let devices = answer
        .body
        .get("devices")
        .and_then(|d| d.as_array())
        .map(|list| {
            list.iter()
                .take(known::DEVICES_SHOWN)
                .filter_map(|d| {
                    let id = shown(d.get("id"), 64).filter(|id| known::is_token(id, 64))?;
                    let kind = match d.get("kind").and_then(|k| k.as_str()) {
                        Some("phone") => "phone",
                        _ => "computer",
                    };
                    Some(DeviceView {
                        current: here == Some(id.as_str()),
                        id,
                        name: shown(d.get("name"), 80).unwrap_or_default(),
                        kind: kind.to_owned(),
                        last_used: when(d.get("lastUsed").and_then(|l| l.as_i64())),
                    })
                })
                .collect()
        })
        .unwrap_or_default();
    let recovery = answer
        .body
        .get("recovery")
        .filter(|r| r.is_object())
        .and_then(|r| {
            Some(RecoveryView {
                id: shown(r.get("id"), 64).filter(|id| known::is_token(id, 64))?,
                country: shown(r.get("country"), 2)
                    .filter(|c| c.len() == 2 && c.bytes().all(|b| b.is_ascii_uppercase()))
                    .unwrap_or_else(|| "XX".to_owned()),
                device: shown(r.get("device"), 80).unwrap_or_default(),
                ends: when(r.get("ends").and_then(|e| e.as_i64()))?,
            })
        });
    let totp = answer
        .body
        .get("totp")
        .filter(|t| t.is_object())
        .map(|t| TotpView {
            enabled: t.get("enabled").and_then(|v| v.as_bool()) == Some(true),
            added: when(t.get("added").and_then(|v| v.as_i64())),
            backup_codes_left: t
                .get("backupCodesLeft")
                .and_then(|v| v.as_u64())
                .filter(|&n| n <= 32)
                .unwrap_or(0) as u32,
        })
        .unwrap_or_default();
    let passkeys = answer
        .body
        .get("passkeys")
        .and_then(|p| p.as_array())
        .map(|list| {
            list.iter()
                .take(16)
                .filter_map(|p| {
                    let id = shown(p.get("id"), 64).filter(|id| known::is_token(id, 64))?;
                    let name = shown(p.get("name"), 80)?;
                    let last = p
                        .get("lastUsed")
                        .and_then(|v| v.as_i64())
                        .filter(|&s| s > 0);
                    Some(PasskeyView {
                        id,
                        name,
                        synced: p.get("synced").and_then(|v| v.as_bool()) == Some(true),
                        created: when(p.get("created").and_then(|v| v.as_i64())),
                        last_used: when(last),
                    })
                })
                .collect()
        })
        .unwrap_or_default();
    let social = answer
        .body
        .get("social")
        .and_then(|s| s.as_array())
        .map(|list| {
            list.iter()
                .take(8)
                .filter_map(|s| {
                    let provider = match s.get("provider").and_then(|v| v.as_str()) {
                        Some("google") => "google",
                        Some("discord") => "discord",
                        _ => return None,
                    };
                    let masked_email = shown(s.get("maskedEmail"), 260)?;
                    let last = s
                        .get("lastUsed")
                        .and_then(|v| v.as_i64())
                        .filter(|&s| s > 0);
                    Some(SocialView {
                        provider: provider.to_owned(),
                        masked_email,
                        linked: when(s.get("linked").and_then(|v| v.as_i64())),
                        last_used: when(last),
                    })
                })
                .collect()
        })
        .unwrap_or_default();
    Ok(SafetyView {
        has_password,
        adult_email,
        code_made: when(answer.body.get("codeMade").and_then(|c| c.as_i64())),
        devices,
        recovery,
        totp,
        passkeys,
        social,
    })
}

/// A recovery code as the server makes it: four groups of four letters.
fn is_recovery_code(code: &str) -> bool {
    code.len() == 19
        && code.split('-').count() == 4
        && code.split('-').all(|g| {
            g.len() == 4
                && g.bytes()
                    .all(|b| b.is_ascii_uppercase() || b.is_ascii_digit())
        })
}

/// What the interface shows (part of the account summary).
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct LauncherAccountView {
    /// Signed in on this computer.
    pub id: Option<String>,
    pub nick: Option<String>,
    pub email_verified: bool,
    /// The sign-in window is open.
    pub signing_in: bool,
    /// The saved sign-in no longer works.
    pub needs_sign_in: bool,
    pub problem: Option<AccountProblem>,
    /// A sign-in from a phone waits for its code: the operation, for the
    /// window that shows the code. The code itself is never here.
    pub phone_operation_id: Option<String>,
}

/// What lives only in memory, next to `accounts.json`.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Status {
    pub signing_in: bool,
    pub needs_sign_in: bool,
    pub problem: Option<AccountProblem>,
    pub phone: Option<String>,
}

impl LauncherAccountView {
    pub fn new(record: Option<&LauncherAccountRecord>, status: &Status) -> Self {
        Self {
            id: record.map(|r| r.id.clone()),
            nick: record.map(|r| r.nick.clone()),
            email_verified: record.is_some_and(|r| r.email_verified),
            signing_in: status.signing_in,
            needs_sign_in: status.needs_sign_in && record.is_some(),
            problem: status.problem,
            phone_operation_id: status.phone.clone(),
        }
    }
}

struct Pending {
    state: SecretString,
    verifier: SecretString,
    /// The server the sign-in began on, where its code is traded.
    server: String,
    /// The redirect_uri sent in `/authorize` (either `{server}/app/done` or loopback).
    redirect_uri: String,
}

/// A sign-in from a phone in progress.
struct PhoneAttempt {
    id: String,
    cancel: tokio::sync::watch::Sender<bool>,
}

struct Access {
    token: SecretString,
    expires: std::time::Instant,
    /// The same end by the wall clock: on some systems the monotonic clock stops
    /// while the computer sleeps, and a token that ended in its sleep would look good.
    ends_at: std::time::SystemTime,
}

impl Access {
    fn new(token: SecretString, lasts: Duration) -> Self {
        Self {
            token,
            expires: std::time::Instant::now() + lasts,
            ends_at: std::time::SystemTime::now() + lasts,
        }
    }

    /// How long it is still good for, by whichever clock says less.
    fn left(&self) -> Duration {
        let by_wall = self
            .ends_at
            .duration_since(std::time::SystemTime::now())
            .unwrap_or(Duration::ZERO);
        self.expires
            .saturating_duration_since(std::time::Instant::now())
            .min(by_wall)
    }
}

#[derive(Deserialize)]
struct TokenAnswer {
    access_token: String,
    refresh_token: String,
    expires_in: u64,
    account: AccountAnswer,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct AccountAnswer {
    id: String,
    nick: String,
    #[serde(default)]
    email_verified: bool,
}

pub struct LauncherAccount {
    http: reqwest::Client,
    vault: Arc<dyn SecretStore>,
    /// The account's ID and refresh token, kept here when the vault refuses
    /// it: signed in for this session only.
    memory: Mutex<Option<(String, SecretString)>>,
    pending: Mutex<Option<Pending>>,
    /// The access token; the lock also keeps two refreshes from racing (a
    /// refresh token works once, and a second use ends the session).
    access: tokio::sync::Mutex<Option<Access>>,
    /// The log was told that the vault does not answer. A phone's answers only while the
    /// launcher's screen is there, so each call during a game would write the line again.
    vault_silent: AtomicBool,
    phone: Mutex<Option<PhoneAttempt>>,
    /// Cancels a system-browser OAuth handoff listener when superseded.
    handoff_cancel: Mutex<Option<tokio::sync::watch::Sender<bool>>>,
    /// One second of the device-code protocol; shorter in tests.
    device_unit: Duration,
}

/// An answer: its status and JSON body (bounded).
struct Answer {
    status: u16,
    body: serde_json::Value,
}

impl Answer {
    fn error(&self) -> &str {
        self.body
            .get("error")
            .and_then(serde_json::Value::as_str)
            .unwrap_or_default()
    }

    fn problem(&self) -> AccountProblem {
        match (self.status, self.error()) {
            (400 | 401, _) => AccountProblem::SignInAgain,
            (403, "wrong_password") => AccountProblem::WrongPassword,
            (403, "held") => AccountProblem::Held,
            // No code is sent: an account with TOTP or a passkey asks on the web.
            (403, "wrong_code" | "second_factor_on_web") => AccountProblem::SecondFactor,
            (403, "email_not_confirmed") => AccountProblem::EmailNotConfirmed,
            (409, "adult_kept") => AccountProblem::AdultKept,
            (409, "email_taken") => AccountProblem::EmailTaken,
            (409, _) => AccountProblem::NickTaken,
            (422, "email") => AccountProblem::EmailInvalid,
            (422, "email_no_mail") => AccountProblem::EmailNoMail,
            (422, "adult_own_email") => AccountProblem::AdultOwnEmail,
            (422, "nick_reserved") => AccountProblem::NickReserved,
            (422, e) if e.starts_with("nick_") => AccountProblem::NickInvalid,
            (429, _) => AccountProblem::TooMany,
            _ => AccountProblem::Server,
        }
    }
}

/// The client for our account and friends servers: no redirects (a token is
/// never forwarded to another host), HTTPS unless the server is a local one.
/// The one client that takes gzip: our APIs' big JSON answers (a project's
/// versions, a search) come about five times smaller. Every body it reads goes
/// through [`body_within`], which counts the unpacked bytes, so a small packed
/// answer can never grow past its bound.
pub(crate) fn our_client(app_version: &str, server: &str) -> Result<reqwest::Client, String> {
    reqwest::Client::builder()
        .gzip(true)
        .redirect(reqwest::redirect::Policy::none())
        .https_only(server.starts_with("https://"))
        .connect_timeout(Duration::from_secs(15))
        .timeout(Duration::from_secs(30))
        .tcp_keepalive(Duration::from_secs(30))
        .http2_keep_alive_interval(Duration::from_secs(30))
        .http2_keep_alive_timeout(Duration::from_secs(15))
        .pool_idle_timeout(Duration::from_secs(45))
        .user_agent(format!("Launcher/{app_version}"))
        .build()
        .map_err(|_| "The HTTPS client could not be created.".to_owned())
}

/// Why an answer's body was not read.
pub(crate) enum BodyError {
    Network,
    /// More than the caller takes: it stops reading there.
    TooLarge,
}

/// An answer's body, read a piece at a time and given up past `max` bytes.
pub(crate) async fn body_within(
    mut response: reqwest::Response,
    max: usize,
) -> Result<Vec<u8>, BodyError> {
    if response
        .content_length()
        .is_some_and(|length| length > max as u64)
    {
        return Err(BodyError::TooLarge);
    }
    let mut body = Vec::new();
    while let Some(chunk) = response.chunk().await.map_err(|_| BodyError::Network)? {
        if body.len() + chunk.len() > max {
            return Err(BodyError::TooLarge);
        }
        body.extend_from_slice(&chunk);
    }
    Ok(body)
}

/// After the launcher account left this device (signed out, or deleted on
/// the server): sync's state and the cloud sign-in belong to it and are
/// forgotten, friends hear it is gone, picked skin files are dropped, its reviews
/// leave the list, and what its other devices brought to the achievements goes.
pub async fn account_left<R: Runtime>(app: &AppHandle<R>) {
    waiting_worlds(app);
    forget_reviews(app).await;
    if let Some(root) = app.state::<AppState>().data_root() {
        crate::achievements::account::left(&root);
    }
    if let Some(sync) = app.try_state::<Arc<crate::account_sync::service::AccountSync>>() {
        let sync = Arc::clone(&sync);
        sync.forget_here(app).await;
    }
    if let Some(friends) = app.try_state::<Arc<crate::friends::Friends>>() {
        friends.wake();
    }
    if let Some(skins) = app.try_state::<Arc<crate::skins::Skins>>() {
        skins.forget();
    }
}

/// Another account signed in over the one here, without a sign-out between:
/// the old one's reviews leave the list, and the skin or cape picked for it
/// is dropped, so it never goes up under the new one; what the old one brought to
/// the achievements goes too.
async fn another_account_here<R: Runtime>(app: &AppHandle<R>) {
    forget_reviews(app).await;
    if let Some(root) = app.state::<AppState>().data_root() {
        crate::achievements::account::left(&root);
    }
    if let Some(skins) = app.try_state::<Arc<crate::skins::Skins>>() {
        skins.forget();
        skins.worn_changed();
    }
}

/// The worlds that wait for their mods are shown to, and made for, their own player only.
fn waiting_worlds<R: Runtime>(app: &AppHandle<R>) {
    if let Some(worlds) = app.try_state::<Arc<crate::worlds::app::Worlds>>() {
        worlds.account_now(&app.state::<AppState>());
    }
}

/// The reviews of the account that was signed in here leave the list: after a
/// sign-out, and after another account signed in over it.
async fn forget_reviews<R: Runtime>(app: &AppHandle<R>) {
    if let Some(reviews) = app.try_state::<Arc<crate::reviews::Reviews>>() {
        let reviews = Arc::clone(&reviews);
        let _ = reviews.forget_account(&app.state::<AppState>()).await;
    }
}

/// After a sign-in: sync's state and the cloud sign-in of another launcher
/// account are forgotten here. In the background, as a round may hold sync.
fn check_sync_account<R: Runtime>(app: &AppHandle<R>) {
    if let Some(sync) = app.try_state::<Arc<crate::account_sync::service::AccountSync>>() {
        let (sync, app) = (Arc::clone(&sync), app.clone());
        tauri::async_runtime::spawn(async move { sync.check_account(&app).await });
    }
}

impl LauncherAccount {
    pub fn new(app_version: &str, vault: Arc<dyn SecretStore>) -> Result<Self, String> {
        let http = our_client(app_version, &base())?;
        Ok(Self {
            http,
            vault,
            memory: Mutex::new(None),
            pending: Mutex::new(None),
            access: tokio::sync::Mutex::new(None),
            vault_silent: AtomicBool::new(false),
            phone: Mutex::new(None),
            handoff_cancel: Mutex::new(None),
            device_unit: Duration::from_secs(1),
        })
    }

    #[cfg(test)]
    fn with_device_unit(mut self, unit: Duration) -> Self {
        self.device_unit = unit;
        self
    }

    /// Starts a sign-in from a phone and returns its code for the window
    /// that asked. A new code replaces the one before.
    pub async fn begin_phone<R: Runtime>(
        self: &Arc<Self>,
        app: &AppHandle<R>,
    ) -> Result<PhoneCode, AccountProblem> {
        let state = app.state::<AppState>();
        let lang = state.settings().language.as_str().to_owned();
        let code = self.request_device_code(&lang).await?;
        let operation_id = uuid::Uuid::new_v4().to_string();
        let (cancel, cancelled) = tokio::sync::watch::channel(false);
        let before = lock(&self.phone).replace(PhoneAttempt {
            id: operation_id.clone(),
            cancel,
        });
        if let Some(before) = before {
            let _ = before.cancel.send(true);
        }
        state.set_launcher_account_status(|s| {
            s.phone = Some(operation_id.clone());
            s.problem = None;
        });
        let shown = phone::shown(operation_id.clone(), &code);
        let account = Arc::clone(self);
        let handle = app.clone();
        tauri::async_runtime::spawn(async move {
            let outcome = account
                .poll_device_code(&code, cancelled, account.device_unit)
                .await;
            account.phone_ended(&handle, &operation_id, outcome).await;
        });
        Ok(shown)
    }

    /// Stops the sign-in from a phone `operation_id` (its window closed).
    pub fn cancel_phone(&self, state: &AppState, operation_id: &str) {
        let mut phone = lock(&self.phone);
        if phone.as_ref().is_some_and(|p| p.id == operation_id) {
            if let Some(attempt) = phone.take() {
                let _ = attempt.cancel.send(true);
            }
            drop(phone);
            state.set_launcher_account_status(|s| {
                if s.phone.as_deref() == Some(operation_id) {
                    s.phone = None;
                }
            });
        }
    }

    /// Stops whatever sign-in from a phone runs: the account window got there first.
    fn stop_phone(&self, state: &AppState) {
        if let Some(attempt) = lock(&self.phone).take() {
            let _ = attempt.cancel.send(true);
        }
        state.set_launcher_account_status(|s| s.phone = None);
    }

    async fn phone_ended<R: Runtime>(
        &self,
        app: &AppHandle<R>,
        operation_id: &str,
        outcome: Result<Option<TokenAnswer>, AccountProblem>,
    ) {
        {
            let mut phone = lock(&self.phone);
            // Replaced by a newer code, or stopped: that one says what happens.
            if !phone.as_ref().is_some_and(|p| p.id == operation_id) {
                return;
            }
            *phone = None;
        }
        let state = app.state::<AppState>();
        let problem = match outcome {
            Ok(Some(tokens)) => {
                let replaced = self.signed_in(&state, tokens).await;
                waiting_worlds(app);
                if replaced {
                    another_account_here(app).await;
                }
                // The account window, if it was left open, has nothing to do now.
                if let Some(window) = app.get_webview_window(WINDOW) {
                    let _ = window.close();
                }
                if let Some(friends) = app.try_state::<Arc<crate::friends::Friends>>() {
                    friends.wake();
                }
                check_sync_account(app);
                None
            }
            Ok(None) => None,
            Err(problem) => Some(problem),
        };
        state.set_launcher_account_status(|s| {
            if s.phone.as_deref() == Some(operation_id) {
                s.phone = None;
            }
            if problem.is_some() {
                s.problem = problem;
            }
        });
    }

    async fn send(&self, request: reqwest::RequestBuilder) -> Result<Answer, AccountProblem> {
        let request = request.header(reqwest::header::ACCEPT, "application/json");
        let response = crate::connectivity::send(request)
            .await
            .map_err(|_| AccountProblem::Network)?;
        let status = response.status().as_u16();
        let bytes = body_within(response, MAX_RESPONSE_BYTES)
            .await
            .map_err(|e| match e {
                BodyError::Network => AccountProblem::Network,
                BodyError::TooLarge => AccountProblem::Server,
            })?;
        Ok(Answer {
            status,
            body: serde_json::from_slice(&bytes).unwrap_or(serde_json::Value::Null),
        })
    }

    /// The refresh token kept for `account`, `Ok(None)` when there is none. A
    /// vault that does not answer now (a keyring still locked) is an error: the
    /// sign-in may well be in it.
    fn refresh_token(&self, account: &str) -> Result<Option<SecretString>, AccountProblem> {
        if let Some((_, token)) = lock(&self.memory).as_ref().filter(|(id, _)| id == account) {
            return Ok(Some(SecretString::new(token.expose())));
        }
        let kept = |key: &str| self.vault.get(key).map_err(|_| AccountProblem::Server);
        match kept(&vault_key(account))? {
            Some(token) => Ok(Some(token)),
            None => kept(OLD_VAULT_KEY),
        }
    }

    fn keep_refresh_token(&self, state: &AppState, account: &str, token: &str) {
        match self
            .vault
            .put(&vault_key(account), &SecretString::new(token))
        {
            Ok(()) => *lock(&self.memory) = None,
            Err(_) => {
                state.console().warn(
                    "Launcher account: the system credential store did not keep the sign-in; it lasts until the launcher closes",
                );
                *lock(&self.memory) = Some((account.to_owned(), SecretString::new(token)));
            }
        }
    }

    /// Whether `account` has nothing of its own, so that an older launcher's
    /// entry stands for it.
    fn only_in_old_entry(&self, account: &str) -> bool {
        lock(&self.memory).is_none() && matches!(self.vault.get(&vault_key(account)), Ok(None))
    }

    /// Forgets the token [`Self::refresh_token`] gives for `account`, wherever it is.
    fn forget_tokens(&self, account: &str) {
        if self.only_in_old_entry(account) {
            let _ = self.vault.delete(OLD_VAULT_KEY);
        }
        *lock(&self.memory) = None;
        let _ = self.vault.delete(&vault_key(account));
    }

    /// Cancels any system-browser OAuth handoff listener currently waiting.
    fn cancel_handoff(&self) {
        if let Some(tx) = lock(&self.handoff_cancel).take() {
            let _ = tx.send(true);
        }
    }

    /// The player stops waiting for a sign-in: its window closes, the browser's
    /// answer is no longer taken, and the buttons are back.
    pub fn cancel_sign_in<R: Runtime>(&self, app: &AppHandle<R>) {
        self.cancel_handoff();
        *lock(&self.pending) = None;
        if let Some(window) = app.get_webview_window(WINDOW) {
            let _ = window.close();
        }
        app.state::<AppState>()
            .set_launcher_account_status(|s| s.signing_in = false);
    }

    /// The address the window or system browser opens.
    #[allow(clippy::too_many_arguments)]
    fn authorize_url_opts(
        &self,
        server_override: Option<&str>,
        redirect_override: Option<&str>,
        screen: &str,
        lang: &str,
        look: Option<&PageLook>,
        known: &str,
        go: Option<&str>,
    ) -> Result<(url::Url, SecretString), AccountProblem> {
        let pkce = Pkce::generate().map_err(|_| AccountProblem::Server)?;
        let state = new_state().map_err(|_| AccountProblem::Server)?;
        let server = server_override.map(str::to_owned).unwrap_or_else(base);
        let redirect_uri = redirect_override
            .map(str::to_owned)
            .unwrap_or_else(|| done_url(&server));
        let mut url =
            url::Url::parse(&format!("{server}/authorize")).map_err(|_| AccountProblem::Server)?;
        url.query_pairs_mut()
            .append_pair("client_id", CLIENT_ID)
            .append_pair("redirect_uri", &redirect_uri)
            .append_pair("response_type", "code")
            .append_pair("code_challenge", &pkce.challenge)
            .append_pair("code_challenge_method", "S256")
            .append_pair("state", state.expose())
            .append_pair("device", &device())
            .append_pair("lang", lang)
            .append_pair(
                "screen",
                if screen == "register" {
                    "register"
                } else {
                    "login"
                },
            );
        if let Some(look) = look {
            url.query_pairs_mut().append_pair("theme", look.code());
        }
        if !known.is_empty() {
            url.query_pairs_mut().append_pair("known", known);
        }
        if let Some(go) = go {
            url.query_pairs_mut().append_pair("go", go);
        }
        let state_copy = SecretString::new(state.expose());
        *lock(&self.pending) = Some(Pending {
            state,
            verifier: pkce.verifier,
            server,
            redirect_uri,
        });
        Ok((url, state_copy))
    }

    /// The address the window opens.
    fn authorize_url(
        &self,
        screen: &str,
        lang: &str,
        look: Option<&PageLook>,
        known: &str,
    ) -> Result<url::Url, AccountProblem> {
        self.authorize_url_opts(None, None, screen, lang, look, known, None)
            .map(|(url, _)| url)
    }

    /// Address of the account security hub on our server for opening in the system browser.
    pub fn security_url(
        section: Option<&str>,
        lang: &str,
        look: Option<&PageLook>,
    ) -> Result<url::Url, AccountProblem> {
        let path = match section.unwrap_or("security") {
            "totp" => "/account/totp",
            "passkeys" => "/account/passkeys",
            "protection" => "/account/protection",
            "social" => "/account/social",
            _ => "/account/security",
        };
        let mut url =
            url::Url::parse(&format!("{}{path}", base())).map_err(|_| AccountProblem::Server)?;
        url.query_pairs_mut().append_pair("lang", lang);
        if let Some(look) = look {
            url.query_pairs_mut().append_pair("theme", look.code());
        }
        Ok(url)
    }

    /// Opens (or brings forward) the account window on `screen`: `login`,
    /// `register`, or `delete` (the server's own page for deleting the
    /// account, where the password is typed).
    /// `look` is the launcher's look ([`PageLook`]), which the pages and the
    /// window take.
    pub fn open<R: Runtime>(
        self: &Arc<Self>,
        app: &AppHandle<R>,
        screen: &str,
        title: &str,
        look: Option<PageLook>,
        known: &str,
    ) {
        self.cancel_handoff();
        let state = app.state::<AppState>();
        if let Some(window) = app.get_webview_window(WINDOW) {
            let _ = window.set_focus();
            return;
        }
        let lang = state.settings().language.as_str().to_owned();
        let url = if screen == "delete" {
            url::Url::parse(&format!("{}/delete", base()))
                .map(|mut url| {
                    url.query_pairs_mut().append_pair("lang", &lang);
                    if let Some(look) = &look {
                        url.query_pairs_mut().append_pair("theme", look.code());
                    }
                    url
                })
                .map_err(|_| AccountProblem::Server)
        } else {
            self.authorize_url(screen, &lang, look.as_ref(), known)
        };
        let url = match url {
            Ok(url) => url,
            Err(problem) => {
                state.set_launcher_account_status(|s| s.problem = Some(problem));
                return;
            }
        };
        // A phone has one window: the pages open in a screen of the app's own.
        #[cfg(target_os = "android")]
        {
            // The screen has no title bar: the pages say what they are.
            let _ = title;
            self.open_on_phone(app, url, &lang, look, known.to_owned());
        }
        #[cfg(not(target_os = "android"))]
        self.open_window(app, url, title, lang, look, known.to_owned());
    }

    /// The computer's account window.
    #[cfg(not(target_os = "android"))]
    fn open_window<R: Runtime>(
        self: &Arc<Self>,
        app: &AppHandle<R>,
        url: url::Url,
        title: &str,
        lang: String,
        look: Option<PageLook>,
        known: String,
    ) {
        let state = app.state::<AppState>();
        let account = Arc::clone(self);
        let handle = app.clone();
        // The server the window opened on: its pages only, and its finish only.
        let server = url.origin().ascii_serialization();
        // A packaged loading page shows at once; when it is up, the server's
        // page loads behind it and replaces it (a fresh WebView2 is otherwise
        // white until the page answers).
        let _opening = crate::watchdog::busy(crate::watchdog::Work::Window(WINDOW));
        let opened = std::sync::atomic::AtomicBool::new(false);
        let handed_off = Arc::new(std::sync::atomic::AtomicBool::new(false));
        // WebKitGTK cannot show the app's own pages in a private window: the
        // loading page would read "The URL can't be shown" until the server's
        // page replaced it. There the window opens on the server's page at once,
        // over the launcher's ground colour.
        let first = if cfg!(target_os = "linux") {
            tauri::WebviewUrl::External(url.clone())
        } else {
            tauri::WebviewUrl::App(LOADING_PAGE.into())
        };
        let mut builder = tauri::WebviewWindowBuilder::new(app, WINDOW, first);
        // The full test's own build keeps this window's pages in the test's folder.
        #[cfg(all(windows, feature = "fulltest"))]
        if let Some(folder) = crate::lifecycle::fulltest::data_folder("account") {
            builder = builder.data_directory(folder);
        }
        // The launcher's light or dark and its ground from the first frame:
        // the loading page and the server's pages read the scheme from it.
        if let Some(look) = &look {
            let [r, g, b] = look.ground();
            builder = builder
                .theme(Some(if look.dark() {
                    tauri::Theme::Dark
                } else {
                    tauri::Theme::Light
                }))
                .background_color(tauri::window::Color(r, g, b, 255))
                .initialization_script(look.loading_script());
        }
        let nav_handed_off = Arc::clone(&handed_off);
        let nav_look = look.clone();
        let built = builder
            .title(title)
            .on_page_load(move |window, payload| {
                if payload.event() == tauri::webview::PageLoadEvent::Finished
                    && loading_page(payload.url())
                    && !opened.swap(true, std::sync::atomic::Ordering::SeqCst)
                {
                    let _ = window.navigate(url.clone());
                }
            })
            .inner_size(460.0, 720.0)
            .min_inner_size(360.0, 520.0)
            // Nothing of this window stays on the computer after it closes.
            .incognito(true)
            .disable_drag_drop_handler()
            .on_navigation(move |url| {
                if let Some((code, returned_state)) = finished(url, &server) {
                    let account = Arc::clone(&account);
                    let handle = handle.clone();
                    tauri::async_runtime::spawn(async move {
                        if let Some(window) = handle.get_webview_window(WINDOW) {
                            let _ = window.close();
                        }
                        account.finish(&handle, &code, &returned_state).await;
                    });
                    return false;
                }
                // Seamless handoff to the system browser for Google OAuth or passkeys
                // that cannot complete inside an embedded WebView.
                if let Some(mode) = handoff_mode(url, &server) {
                    nav_handed_off.store(true, std::sync::atomic::Ordering::SeqCst);
                    let account = Arc::clone(&account);
                    let handle = handle.clone();
                    let server = handoff_server(&mode, &server);
                    let lang = lang.clone();
                    let look = nav_look.clone();
                    let known = known.clone();
                    tauri::async_runtime::spawn(async move {
                        if let Some(window) = handle.get_webview_window(WINDOW) {
                            let _ = window.close();
                        }
                        account
                            .handoff_browser(&handle, &server, &mode, &lang, look.as_ref(), &known)
                            .await;
                    });
                    return false;
                }
                // The account was deleted on the server's page: forget it
                // here and let the page say so.
                if deleted_page(url, &server) {
                    let account = Arc::clone(&account);
                    let handle = handle.clone();
                    tauri::async_runtime::spawn(async move {
                        account.forget(&handle.state::<AppState>()).await;
                        account_left(&handle).await;
                    });
                    return true;
                }
                let ok = allowed(url, &server);
                if !ok {
                    // Scheme and host only: an address may carry a code.
                    eprintln!(
                        "launcher account window: refused {}://{}",
                        url.scheme(),
                        url.host_str().unwrap_or_default()
                    );
                }
                ok
            })
            // Links that would open another window open nothing.
            .on_new_window(|_, _| tauri::webview::NewWindowResponse::Deny)
            .build();
        match built {
            Ok(window) => {
                let handle = app.clone();
                window.on_window_event(move |event| {
                    if matches!(event, tauri::WindowEvent::Destroyed)
                        && !handed_off.load(std::sync::atomic::Ordering::SeqCst)
                    {
                        handle
                            .state::<AppState>()
                            .set_launcher_account_status(|s| s.signing_in = false);
                    }
                });
                state.set_launcher_account_status(|s| {
                    s.signing_in = true;
                    s.problem = None;
                });
            }
            Err(e) => {
                state.console().warn(format!(
                    "Launcher account: the sign-in window did not open: {e}"
                ));
                state.set_launcher_account_status(|s| s.problem = Some(AccountProblem::Server));
            }
        }
    }

    /// Continues sign-in in the system browser with a one-shot loopback listener on
    /// `http://127.0.0.1:<port>/callback`, then brings the main launcher window forward.
    #[cfg(not(target_os = "android"))]
    async fn handoff_browser<R: Runtime>(
        &self,
        app: &AppHandle<R>,
        server: &str,
        mode: &str,
        lang: &str,
        look: Option<&PageLook>,
        known: &str,
    ) {
        use tauri_plugin_opener::OpenerExt;

        self.cancel_handoff();
        let state = app.state::<AppState>();
        let listener = match crate::auth::loopback::LoopbackServer::bind().await {
            Ok(listener) => listener.with_language(lang),
            Err(_) => {
                state.set_launcher_account_status(|s| {
                    s.signing_in = false;
                    s.problem = Some(AccountProblem::Server);
                });
                return;
            }
        };
        let redirect_uri = format!("http://127.0.0.1:{}/callback", listener.port());
        let (auth_url, expected_state) = match self.authorize_url_opts(
            Some(server),
            Some(&redirect_uri),
            "login",
            lang,
            look,
            known,
            Some(mode),
        ) {
            Ok(pair) => pair,
            Err(problem) => {
                state.set_launcher_account_status(|s| {
                    s.signing_in = false;
                    s.problem = Some(problem);
                });
                return;
            }
        };
        let (cancel_tx, cancel_rx) = tokio::sync::watch::channel(false);
        // This attempt's own mark, to tell it from a newer sign-in's afterwards.
        let mine = cancel_tx.subscribe();
        *lock(&self.handoff_cancel) = Some(cancel_tx);
        if app
            .opener()
            .open_url(auth_url.as_str(), None::<&str>)
            .is_err()
        {
            self.cancel_handoff();
            state.set_launcher_account_status(|s| {
                s.signing_in = false;
                s.problem = Some(AccountProblem::Server);
            });
            return;
        }
        let outcome = listener
            .wait_path(
                "/callback",
                &expected_state,
                Duration::from_secs(300),
                cancel_rx,
            )
            .await;
        {
            let mut held = lock(&self.handoff_cancel);
            // A newer sign-in started after this one was cancelled: its cancel and its
            // spinner are its own.
            if held
                .as_ref()
                .is_some_and(|tx| !tx.subscribe().same_channel(&mine))
            {
                return;
            }
            *held = None;
        }
        if let Ok(crate::auth::loopback::Callback::Code(code)) = outcome {
            self.finish(app, code.expose(), expected_state.expose())
                .await;
            if let Some(main) = app.get_webview_window("main") {
                let _ = main.unminimize();
                let _ = main.set_focus();
            }
        }
        state.set_launcher_account_status(|s| s.signing_in = false);
    }

    /// The pages in the phone's account screen (stage 6, `crate::auth::phone`): as
    /// the computer's window, the finished address is checked here again and only then
    /// traded with this sign-in's own verifier.
    #[cfg(target_os = "android")]
    fn open_on_phone<R: Runtime>(
        self: &Arc<Self>,
        app: &AppHandle<R>,
        url: url::Url,
        lang: &str,
        look: Option<PageLook>,
        known: String,
    ) {
        let state = app.state::<AppState>();
        state.set_launcher_account_status(|s| {
            s.signing_in = true;
            s.problem = None;
        });
        let ground = look.as_ref().map(PageLook::ground);
        let account = Arc::clone(self);
        let handle = app.clone();
        let server = url.origin().ascii_serialization();
        let opened_on = server.clone();
        let lang = lang.to_owned();
        tauri::async_runtime::spawn(async move {
            let ended = tauri::async_runtime::spawn_blocking(move || {
                crate::auth::phone::pages(url.as_str(), &opened_on, ground)
            })
            .await
            .ok()
            .flatten();
            let state = handle.state::<AppState>();
            match ended {
                None => {
                    state
                        .console()
                        .warn("Launcher account: the sign-in screen did not open");
                    state.set_launcher_account_status(|s| s.problem = Some(AccountProblem::Server));
                }
                Some(end) => {
                    if end.deleted {
                        account.forget(&state).await;
                        account_left(&handle).await;
                    }
                    let mut done_url_str = end.done;
                    // The name the answer comes back on: the browser's may be another.
                    let mut finish_on = server.clone();
                    if done_url_str.is_none()
                        && let Some(mode) = end
                            .handoff
                            .as_deref()
                            .filter(|m| matches!(*m, "google" | "discord" | "passkey"))
                        && let server = handoff_server(mode, &server)
                        && let Ok((browser_url, _)) = account.authorize_url_opts(
                            Some(&server),
                            None,
                            "login",
                            &lang,
                            look.as_ref(),
                            &known,
                            Some(mode),
                        )
                    {
                        crate::tray::ensure_stay_now(&handle).await;
                        let origin = server.clone();
                        finish_on = server;
                        done_url_str = tauri::async_runtime::spawn_blocking(move || {
                            crate::auth::phone::handoff_browser(browser_url.as_str(), &origin)
                        })
                        .await
                        .ok()
                        .flatten();
                    }
                    let done = done_url_str
                        .as_deref()
                        .and_then(|done| url::Url::parse(done).ok())
                        .and_then(|done| finished(&done, &finish_on));
                    if let Some((code, returned)) = done {
                        account.finish(&handle, &code, &returned).await;
                    }
                }
            }
            state.set_launcher_account_status(|s| s.signing_in = false);
        });
    }

    /// The pages finished: trades the code for tokens.
    pub async fn finish<R: Runtime>(&self, app: &AppHandle<R>, code: &str, returned: &str) {
        let state = app.state::<AppState>();
        let pending = lock(&self.pending).take();
        let Some(pending) = pending.filter(|p| secrets_equal(p.state.expose(), returned)) else {
            state
                .console()
                .warn("Launcher account: a sign-in answer did not match; ignored");
            return;
        };
        let answer = self
            .send(
                self.http
                    .post(format!("{}/v1/token", pending.server))
                    .form(&[
                        ("grant_type", "authorization_code"),
                        ("code", code),
                        ("code_verifier", pending.verifier.expose()),
                        ("client_id", CLIENT_ID),
                        ("redirect_uri", &pending.redirect_uri),
                    ]),
            )
            .await;
        match answer {
            Ok(answer) if answer.status == 200 => match serde_json::from_value(answer.body) {
                Ok(tokens) => {
                    let replaced = self.signed_in(&state, tokens).await;
                    waiting_worlds(app);
                    if replaced {
                        another_account_here(app).await;
                    }
                    self.stop_phone(&state);
                    // Friends connect at once.
                    if let Some(friends) = app.try_state::<Arc<crate::friends::Friends>>() {
                        friends.wake();
                    }
                    check_sync_account(app);
                }
                Err(_) => {
                    state.set_launcher_account_status(|s| s.problem = Some(AccountProblem::Server))
                }
            },
            Ok(answer) => {
                let problem = answer.problem();
                state.set_launcher_account_status(|s| s.problem = Some(problem));
            }
            Err(problem) => state.set_launcher_account_status(|s| s.problem = Some(problem)),
        }
    }

    /// Keeps the new sign-in; `true` when it took the place of another account
    /// signed in here.
    async fn signed_in(&self, state: &AppState, tokens: TokenAnswer) -> bool {
        // Held until the account's record is written: a refresh in flight for the
        // account before finishes first, and never puts its token over this one.
        let mut access = self.access.lock().await;
        let before = state.accounts_file().launcher_account;
        if let Some(old) = &before {
            self.forget_tokens(&old.id);
        }
        let replaced = before.is_some_and(|old| old.id != tokens.account.id);
        self.keep_refresh_token(state, &tokens.account.id, &tokens.refresh_token);
        *access = Some(Access::new(
            SecretString::new(tokens.access_token),
            Duration::from_secs(tokens.expires_in.min(3600)),
        ));
        let account_id = tokens.account.id.clone();
        let record = LauncherAccountRecord {
            id: tokens.account.id,
            nick: tokens.account.nick,
            email_verified: tokens.account.email_verified,
        };
        // Without the nick: the log goes into reports, and a report made after a sign-out
        // no longer knows this name to hide it.
        state.console().info("Launcher account: signed in");
        let saved = state.update_accounts_file(Box::new(move |file| {
            // Another account before: installations that played as it play
            // as the default now.
            if let Some(old) = &file.launcher_account
                && old.id != record.id
            {
                file.remove(&ProfileRef::Launcher { id: old.id.clone() });
            }
            // Nobody plays by default yet: the account's nick does, rather than a
            // name the player never chose.
            if file.default_profile.is_none() {
                file.default_profile = Some(ProfileRef::Launcher {
                    id: record.id.clone(),
                });
            }
            file.launcher_account = Some(record);
        }));
        drop(access);
        state.set_launcher_account_status(|s| {
            s.needs_sign_in = false;
            s.problem = saved.is_err().then_some(AccountProblem::Server);
        });
        self.keep_device(state, &account_id).await;
        replaced
    }

    /// Keeps this launcher's key for the account with the service (stage
    /// 3), so that this device can bring the account back without its email.
    /// Kept here also after sign-out; nothing is said when it fails.
    async fn keep_device(&self, state: &AppState, account: &str) {
        if !known::is_token(account, 64) {
            return;
        }
        let vault = self.vault.as_ref();
        let Some((mut entry, rest)) = known::take(vault, account) else {
            return;
        };
        if entry.device.is_none()
            && let (Some(key), Ok(token)) = (entry.public(), self.access_token(state).await)
            && let Ok(answer) = self
                .send(
                    self.http
                        .post(format!("{}/v1/me/devices", base()))
                        .bearer_auth(token.expose())
                        .json(&serde_json::json!({
                            "key": key,
                            "name": device(),
                            "kind": if cfg!(target_os = "android") { "phone" } else { "computer" },
                        })),
                )
                .await
            && answer.status == 200
        {
            entry.device = shown(answer.body.get("id"), 64).filter(|id| known::is_token(id, 64));
        }
        known::put_first(vault, entry, rest);
    }

    /// The tickets of this device's kept keys for the sign-in window (`known`):
    /// each proves a key, so the pages can offer this device as the way back.
    /// Empty when there are none or the service does not answer in time.
    pub async fn tickets(&self) -> String {
        let work = async {
            let mut tickets = Vec::new();
            for kept in known::kept(self.vault.as_ref()) {
                let Some(device) = kept.device.clone() else {
                    continue;
                };
                let Ok(answer) = self
                    .send(
                        self.http
                            .post(format!("{}/v1/device/challenge", base()))
                            .json(&serde_json::json!({ "device": device })),
                    )
                    .await
                else {
                    break;
                };
                if answer.status == 404 {
                    // The owner removed this device: its key is offered again
                    // at the next sign-in.
                    known::drop_device(self.vault.as_ref(), &device);
                    continue;
                }
                let Some(nonce) = shown(answer.body.get("nonce"), 64)
                    .filter(|n| answer.status == 200 && known::is_token(n, 64))
                else {
                    continue;
                };
                let Some(signature) = kept.sign(&nonce) else {
                    continue;
                };
                let Ok(answer) = self
                    .send(self.http.post(format!("{}/v1/device/ticket", base())).json(
                        &serde_json::json!({
                            "device": device,
                            "nonce": nonce,
                            "signature": signature,
                        }),
                    ))
                    .await
                else {
                    break;
                };
                if let Some(ticket) = shown(answer.body.get("ticket"), 43)
                    .filter(|t| answer.status == 200 && t.len() == 43 && known::is_token(t, 43))
                {
                    tickets.push(ticket);
                }
            }
            tickets.join(".")
        };
        tokio::time::timeout(Duration::from_secs(6), work)
            .await
            .unwrap_or_default()
    }

    /// Debug builds only: the phone lab's sign-in (`services/oauth/src/lab.rs`). The
    /// lab gets a refresh token of a lab account with its key and hands it in here;
    /// it is taken like a finished sign-in. Release builds have no such way in.
    #[cfg(debug_assertions)]
    pub async fn lab_sign_in(&self, state: &AppState, refresh: &str) -> Result<(), AccountProblem> {
        if refresh.len() != 43
            || !refresh
                .bytes()
                .all(|b| b.is_ascii_alphanumeric() || b == b'-' || b == b'_')
        {
            return Err(AccountProblem::SignInAgain);
        }
        let answer = self
            .send(self.http.post(format!("{}/v1/token", base())).form(&[
                ("grant_type", "refresh_token"),
                ("refresh_token", refresh),
                ("client_id", CLIENT_ID),
            ]))
            .await?;
        if answer.status != 200 {
            return Err(answer.problem());
        }
        let tokens: TokenAnswer =
            serde_json::from_value(answer.body).map_err(|_| AccountProblem::Server)?;
        // The same account's tokens renewed: nothing of another one to forget.
        self.signed_in(state, tokens).await;
        Ok(())
    }

    /// A valid access token, refreshed when it is about to end.
    pub async fn access_token(&self, state: &AppState) -> Result<SecretString, AccountProblem> {
        let mut access = self.access.lock().await;
        if let Some(current) = access.as_ref()
            && current.left() > Duration::from_secs(30)
        {
            return Ok(SecretString::new(current.token.expose()));
        }
        let id = state
            .accounts_file()
            .launcher_account
            .map(|a| a.id)
            .unwrap_or_default();
        let kept = self.refresh_token(&id);
        if self.vault_silent.swap(kept.is_err(), Ordering::Relaxed) != kept.is_err() {
            if kept.is_err() {
                state
                    .console()
                    .warn("Launcher account: the system credential store does not answer now");
            } else {
                state
                    .console()
                    .info("Launcher account: the system credential store answers again");
            }
        }
        let kept = kept?;
        let Some(refresh) = kept else {
            // Nothing kept (the vault refused it, or it lived in memory only):
            // the account stays listed and offers to sign in again.
            state.set_launcher_account_status(|s| s.needs_sign_in = true);
            return Err(AccountProblem::SignInAgain);
        };
        let from_old = self.only_in_old_entry(&id);
        let answer = self
            .send(self.http.post(format!("{}/v1/token", base())).form(&[
                ("grant_type", "refresh_token"),
                ("refresh_token", refresh.expose()),
                ("client_id", CLIENT_ID),
            ]))
            .await?;
        if answer.status != 200 {
            let problem = answer.problem();
            if problem == AccountProblem::SignInAgain {
                self.forget_tokens(&id);
                state.set_launcher_account_status(|s| s.needs_sign_in = true);
            }
            return Err(problem);
        }
        let tokens: TokenAnswer =
            serde_json::from_value(answer.body).map_err(|_| AccountProblem::Server)?;
        self.keep_refresh_token(state, &tokens.account.id, &tokens.refresh_token);
        if from_old {
            let _ = self.vault.delete(OLD_VAULT_KEY);
        }
        if tokens.account.id != id {
            // The one entry of an older launcher held the sign-in of another data
            // folder's account: it now waits there under its own name.
            state.set_launcher_account_status(|s| s.needs_sign_in = true);
            return Err(AccountProblem::SignInAgain);
        }
        let token = SecretString::new(tokens.access_token);
        *access = Some(Access::new(
            SecretString::new(token.expose()),
            Duration::from_secs(tokens.expires_in.min(3600)),
        ));
        drop(access);
        self.remember(state, &tokens.account);
        state.set_launcher_account_status(|s| s.needs_sign_in = false);
        Ok(token)
    }

    /// How long the access token held now is still good for.
    pub async fn token_left(&self) -> Duration {
        self.access
            .lock()
            .await
            .as_ref()
            .map_or(Duration::ZERO, Access::left)
    }

    /// Keeps the nick and confirmation the server reports.
    fn remember(&self, state: &AppState, account: &AccountAnswer) {
        let (id, nick, verified) = (
            account.id.clone(),
            account.nick.clone(),
            account.email_verified,
        );
        let _ = state.update_accounts_file(Box::new(move |file| {
            if let Some(record) = file.launcher_account.as_mut()
                && record.id == id
            {
                record.nick = nick;
                record.email_verified = verified;
            }
        }));
    }

    /// At start: checks that the saved sign-in still works and refreshes the
    /// nick (it may have changed on another computer).
    pub async fn check(&self, state: &AppState) {
        if state.accounts_file().launcher_account.is_none() {
            return;
        }
        match self.access_token(state).await {
            Ok(_) | Err(AccountProblem::Network) => {}
            Err(problem) => state.set_launcher_account_status(|s| s.problem = Some(problem)),
        }
    }

    pub async fn set_nick(&self, state: &AppState, nick: &str) -> Result<(), AccountProblem> {
        let token = self.access_token(state).await?;
        let answer = self
            .send(
                self.http
                    .post(format!("{}/v1/me/nick", base()))
                    .bearer_auth(token.expose())
                    .json(&serde_json::json!({ "nick": nick })),
            )
            .await?;
        if answer.status != 200 {
            return Err(answer.problem());
        }
        if let Some(account) = answer.body.get("account")
            && let Ok(account) = serde_json::from_value::<AccountAnswer>(account.clone())
        {
            state.console().info("Launcher account: the nick changed");
            self.remember(state, &account);
        }
        if let Some(fresh) = answer.body.get("access_token").and_then(|t| t.as_str()) {
            *self.access.lock().await = Some(Access::new(
                SecretString::new(fresh),
                Duration::from_secs(9 * 60),
            ));
        }
        Ok(())
    }

    /// Asks the server again what it knows about the account (a confirmed
    /// email, a new nick): the access token kept here was made before, and the
    /// friends server reads the confirmation from it. `Ok(true)` when the email
    /// is confirmed.
    pub async fn recheck(&self, state: &AppState) -> Result<bool, AccountProblem> {
        *self.access.lock().await = None;
        self.access_token(state).await?;
        Ok(state
            .accounts_file()
            .launcher_account
            .is_some_and(|record| record.email_verified))
    }

    pub async fn resend_confirmation(&self, state: &AppState) -> Result<(), AccountProblem> {
        let token = self.access_token(state).await?;
        let answer = self
            .send(
                self.http
                    .post(format!("{}/v1/me/verify-email", base()))
                    .bearer_auth(token.expose()),
            )
            .await?;
        if answer.status == 204 {
            Ok(())
        } else {
            Err(answer.problem())
        }
    }

    /// The account's own address, to show it while it is being put right:
    /// never kept here or written to the log. `bounced` when a letter to it came
    /// back as undeliverable, so the card asks to fix it instead of resending; `full` when
    /// the mailbox had no room for it.
    pub async fn email(&self, state: &AppState) -> Result<AccountEmail, AccountProblem> {
        let token = self.access_token(state).await?;
        let answer = self
            .send(
                self.http
                    .get(format!("{}/v1/me", base()))
                    .bearer_auth(token.expose()),
            )
            .await?;
        if answer.status != 200 {
            return Err(answer.problem());
        }
        account_email(&answer.body).ok_or(AccountProblem::Server)
    }

    /// Puts a new address on the account; the service sends the letter to
    /// confirm it there. Without the password first: an address never
    /// confirmed is put right without it once early on.
    pub async fn set_email(
        &self,
        state: &AppState,
        email: &str,
        password: &str,
    ) -> Result<(), AccountProblem> {
        let email = email_typed(email)?;
        let with_password = !password.is_empty();
        if with_password {
            password_typed(password)?;
        }
        let token = self.access_token(state).await?;
        let answer = self
            .send(
                self.http
                    .post(format!("{}/v1/me/email", base()))
                    .bearer_auth(token.expose())
                    .json(&serde_json::json!({ "email": email, "password": password })),
            )
            .await?;
        email_result(&answer, with_password)?;
        state.console().info("Launcher account: the email changed");
        // What the service knows now (still not confirmed), read afresh.
        let _ = self.recheck(state).await;
        Ok(())
    }

    /// The account's "Account protection": its grown-up's email and
    /// when its recovery code was made.
    pub async fn safety(&self, state: &AppState) -> Result<SafetyView, AccountProblem> {
        let token = self.access_token(state).await?;
        let answer = self
            .send(
                self.http
                    .get(format!("{}/v1/me/safety", base()))
                    .bearer_auth(token.expose()),
            )
            .await?;
        safety_view(answer, self.here(state).as_deref())
    }

    /// Sends a confirmation link to a grown-up's address.
    pub async fn safety_adult(
        &self,
        state: &AppState,
        email: &str,
        password: &str,
    ) -> Result<SafetyView, AccountProblem> {
        if email.len() > 254 {
            return Err(AccountProblem::EmailInvalid);
        }
        password_typed(password)?;
        let token = self.access_token(state).await?;
        let answer = self
            .send(
                self.http
                    .post(format!("{}/v1/me/safety/adult", base()))
                    .bearer_auth(token.expose())
                    .json(&serde_json::json!({ "email": email, "password": password })),
            )
            .await?;
        safety_view(answer, self.here(state).as_deref())
    }

    /// Asks to remove the grown-up's email: a confirmed one goes after 7 days.
    pub async fn safety_remove_adult(
        &self,
        state: &AppState,
        password: &str,
    ) -> Result<SafetyView, AccountProblem> {
        password_typed(password)?;
        let token = self.access_token(state).await?;
        let answer = self
            .send(
                self.http
                    .delete(format!("{}/v1/me/safety/adult", base()))
                    .bearer_auth(token.expose())
                    .json(&serde_json::json!({ "password": password })),
            )
            .await?;
        safety_view(answer, self.here(state).as_deref())
    }

    /// The service's id for this launcher's key of the signed-in account.
    fn here(&self, state: &AppState) -> Option<String> {
        let account = state.accounts_file().launcher_account?.id;
        known::device_of(self.vault.as_ref(), &account)
    }

    /// Forgets this device for the signed-in account, on the server when it
    /// answers and here in any case.
    async fn forget_device(&self, state: &AppState) {
        let Some(account) = state.accounts_file().launcher_account.map(|a| a.id) else {
            return;
        };
        if let Some(id) = known::device_of(self.vault.as_ref(), &account)
            && let Ok(token) = self.access_token(state).await
        {
            let _ = self
                .send(
                    self.http
                        .delete(format!("{}/v1/me/devices/{id}", base()))
                        .bearer_auth(token.expose()),
                )
                .await;
        }
        known::remove(self.vault.as_ref(), &account);
        state
            .console()
            .info("Launcher account: this device was forgotten for the account");
    }

    /// Forgets a device: its launcher can no longer bring the account back.
    pub async fn safety_forget_device(
        &self,
        state: &AppState,
        id: &str,
    ) -> Result<SafetyView, AccountProblem> {
        if !known::is_token(id, 64) {
            return Err(AccountProblem::Server);
        }
        let token = self.access_token(state).await?;
        let answer = self
            .send(
                self.http
                    .delete(format!("{}/v1/me/devices/{id}", base()))
                    .bearer_auth(token.expose()),
            )
            .await?;
        safety_view(answer, self.here(state).as_deref())
    }

    /// "It's not me": stops a recovery waiting to finish.
    pub async fn safety_stop_recovery(
        &self,
        state: &AppState,
        id: &str,
    ) -> Result<SafetyView, AccountProblem> {
        if !known::is_token(id, 64) {
            return Err(AccountProblem::Server);
        }
        let token = self.access_token(state).await?;
        let answer = self
            .send(
                self.http
                    .post(format!("{}/v1/me/recovery/{id}/stop", base()))
                    .bearer_auth(token.expose()),
            )
            .await?;
        safety_view(answer, self.here(state).as_deref())
    }

    /// A new recovery code, shown once; the old one stops working.
    pub async fn safety_new_code(
        &self,
        state: &AppState,
        password: &str,
    ) -> Result<String, AccountProblem> {
        password_typed(password)?;
        let token = self.access_token(state).await?;
        let answer = self
            .send(
                self.http
                    .post(format!("{}/v1/me/safety/code", base()))
                    .bearer_auth(token.expose())
                    .json(&serde_json::json!({ "password": password })),
            )
            .await?;
        match answer.body.get("code").and_then(|c| c.as_str()) {
            Some(code) if answer.status == 200 && is_recovery_code(code) => Ok(code.to_owned()),
            _ => Err(answer.problem()),
        }
    }

    /// The account is gone on the server (deleted): forgets its tokens and
    /// record here, without asking the server.
    pub async fn forget(&self, state: &AppState) {
        let mut access = self.access.lock().await;
        if let Some(old) = state.accounts_file().launcher_account {
            self.forget_tokens(&old.id);
            known::remove(self.vault.as_ref(), &old.id);
        }
        *access = None;
        let _ = state.update_accounts_file(Box::new(|file| {
            if let Some(old) = file.launcher_account.clone() {
                file.remove(&ProfileRef::Launcher { id: old.id });
            }
        }));
        state.set_launcher_account_status(|s| *s = Status::default());
        state
            .console()
            .info("Launcher account: deleted on the server; forgotten here");
    }

    /// What the account service keeps about the account (for its export).
    pub async fn export(&self, state: &AppState) -> Result<serde_json::Value, AccountProblem> {
        let token = self.access_token(state).await?;
        let request = self
            .http
            .get(format!("{}/v1/me/export", base()))
            .bearer_auth(token.expose())
            .header(reqwest::header::ACCEPT, "application/json");
        let response = crate::connectivity::send(request)
            .await
            .map_err(|_| AccountProblem::Network)?;
        let status = response.status().as_u16();
        let bytes = body_within(response, MAX_EXPORT_BYTES)
            .await
            .map_err(|e| match e {
                BodyError::Network => AccountProblem::Network,
                BodyError::TooLarge => AccountProblem::Server,
            })?;
        let body: serde_json::Value =
            serde_json::from_slice(&bytes).unwrap_or(serde_json::Value::Null);
        if status == 200 && body.is_object() {
            Ok(body)
        } else {
            Err(Answer { status, body }.problem())
        }
    }

    /// Everything the advertisers' cabinet keeps about the signed-in account,
    /// proxied through oauth's `/v1/me/cabinet-export`.
    pub async fn export_cabinet(&self, state: &AppState) -> Option<serde_json::Value> {
        let token = self.access_token(state).await.ok()?;
        let request = self
            .http
            .get(format!("{}/v1/me/cabinet-export", base()))
            .bearer_auth(token.expose())
            .header(reqwest::header::ACCEPT, "application/json");
        let response = crate::connectivity::send(request).await.ok()?;
        if response.status().as_u16() != 200 {
            return None;
        }
        let bytes = body_within(response, MAX_EXPORT_BYTES).await.ok()?;
        let body: serde_json::Value = serde_json::from_slice(&bytes).ok()?;
        body.is_object().then_some(body)
    }

    /// Signs out here: ends the session on the server (when it answers) and
    /// forgets the tokens and the account. `forget_device` (a school or shared
    /// computer): this device's key goes too, here and on the server, so
    /// nobody using it later can get the account back from it.
    pub async fn sign_out(&self, state: &AppState, forget_device: bool) {
        // A code still on a phone would sign the account back in.
        self.stop_phone(state);
        if forget_device {
            self.forget_device(state).await;
        }
        // Held throughout: a refresh in flight finishes first, so the token it
        // keeps is the one revoked and forgotten here, not one left behind.
        let mut access = self.access.lock().await;
        let id = state.accounts_file().launcher_account.map(|a| a.id);
        let id = id.unwrap_or_default();
        if let Ok(Some(refresh)) = self.refresh_token(&id) {
            let _ = self
                .send(
                    self.http
                        .post(format!("{}/v1/revoke", base()))
                        .form(&[("token", refresh.expose())]),
                )
                .await;
        }
        self.forget_tokens(&id);
        *access = None;
        let _ = state.update_accounts_file(Box::new(|file| {
            if let Some(old) = file.launcher_account.clone() {
                file.remove(&ProfileRef::Launcher { id: old.id });
            }
        }));
        state.set_launcher_account_status(|s| *s = Status::default());
        state.console().info("Launcher account: signed out");
    }
}

/// `/app/done?code=…&state=…` on `server`, the one the window opened on: the
/// pages finished.
fn finished(url: &url::Url, server: &str) -> Option<(String, String)> {
    let done = url::Url::parse(&done_url(server)).ok()?;
    if url.scheme() != done.scheme()
        || url.host_str() != done.host_str()
        || url.port_or_known_default() != done.port_or_known_default()
        || url.path() != done.path()
    {
        return None;
    }
    let mut code = None;
    let mut state = None;
    for (key, value) in url.query_pairs() {
        match key.as_ref() {
            "code" if value.len() <= 128 => code = Some(value.into_owned()),
            "state" if value.len() <= 128 => state = Some(value.into_owned()),
            _ => {}
        }
    }
    Some((code?, state?))
}

/// `/app/deleted` on our server: the account was deleted there.
#[cfg_attr(target_os = "android", allow(dead_code))]
fn deleted_page(url: &url::Url, server: &str) -> bool {
    let Ok(ours) = url::Url::parse(server) else {
        return false;
    };
    url.scheme() == ours.scheme()
        && url.host_str() == ours.host_str()
        && url.port_or_known_default() == ours.port_or_known_default()
        && url.path() == "/app/deleted"
}

/// `/browser-handoff?go=google|discord|passkey` on our server: hands off from the embedded
/// account window to the system browser.
#[cfg_attr(target_os = "android", allow(dead_code))]
fn handoff_mode(url: &url::Url, server: &str) -> Option<String> {
    let ours = url::Url::parse(server).ok()?;
    if url.scheme() != ours.scheme()
        || url.host_str() != ours.host_str()
        || url.port_or_known_default() != ours.port_or_known_default()
        || url.path() != "/browser-handoff"
    {
        return None;
    }
    url.query_pairs().find_map(|(k, v)| {
        (k == "go" && matches!(v.as_ref(), "google" | "discord" | "passkey"))
            .then(|| v.into_owned())
    })
}

/// Where a sign-in goes on in the browser: a passkey belongs to the service's own
/// name and works on no edge's, so it goes there; the others stay where they began.
fn handoff_server(mode: &str, server: &str) -> String {
    use crate::routes::Service::Oauth;
    let ours = url::Url::parse(server)
        .is_ok_and(|url| crate::routes::allows(Oauth, url.host_str().unwrap_or_default()));
    if mode == "passkey" && ours {
        crate::routes::own_base(Oauth)
    } else {
        server.to_owned()
    }
}

/// The launcher's look for the account window: `l` or `d`, then the
/// colours of fourteen tokens as six lowercase hex digits each
/// (src/features/accounts/pageLook.ts). Only that shape is passed on; the
/// server reads it again and keeps it only when its text stays readable
/// (services/oauth/src/look.rs).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PageLook(String);

impl PageLook {
    const LEN: usize = 1 + 14 * 6;

    pub fn parse(code: &str) -> Option<Self> {
        let bytes = code.as_bytes();
        let shaped = bytes.len() == Self::LEN
            && matches!(bytes[0], b'l' | b'd')
            && bytes[1..]
                .iter()
                .all(|b| b.is_ascii_digit() || (b'a'..=b'f').contains(b));
        shaped.then(|| Self(code.to_owned()))
    }

    fn code(&self) -> &str {
        &self.0
    }

    #[cfg_attr(target_os = "android", allow(dead_code))]
    fn dark(&self) -> bool {
        self.0.starts_with('d')
    }

    /// The page's ground, the first colour.
    fn ground(&self) -> [u8; 3] {
        let channel = |at: usize| u8::from_str_radix(&self.0[at..at + 2], 16).unwrap_or(0);
        [channel(1), channel(3), channel(5)]
    }

    /// The colour of token `index` (the order of `PAGE_TOKENS` in pageLook.ts) as
    /// `#rrggbb`: only hex digits, as `parse` checked.
    #[cfg_attr(target_os = "android", allow(dead_code))]
    fn colour(&self, index: usize) -> String {
        let at = 1 + index * 6;
        format!("#{}", &self.0[at..at + 6])
    }

    /// A script run as each page of the window is made: on the packaged loading
    /// page only, it gives the crafting grid and the ground the theme's colours
    /// (ground, border for the cells, accent), so the wait is in the player's
    /// theme too. The colours are hex digits from `parse`; the
    /// server's pages take the look from the server and are left alone.
    #[cfg_attr(target_os = "android", allow(dead_code))]
    fn loading_script(&self) -> String {
        format!(
            "(function () {{ if (window.top !== window || location.pathname !== '/{LOADING_PAGE}') return; \
             function mark(r) {{ r.style.setProperty('--bg', '{bg}'); \
             r.style.setProperty('--cell', '{cell}'); r.style.setProperty('--accent', '{accent}'); }} \
             if (document.documentElement) {{ mark(document.documentElement); return; }} \
             var o = new MutationObserver(function () {{ \
             var r = document.documentElement; if (r) {{ o.disconnect(); mark(r); }} }}); \
             o.observe(document, {{ childList: true }}); }})();",
            bg = self.colour(0),
            cell = self.colour(3),
            accent = self.colour(7),
        )
    }
}

/// Where the window may go: our server's pages and Cloudflare Turnstile.
/// The loading page in the packaged interface (`public/`).
#[cfg_attr(target_os = "android", allow(dead_code))]
const LOADING_PAGE: &str = "account-loading.html";

/// The packaged loading page, as each system serves the interface: `tauri://localhost`
/// (macOS, Linux), `http://tauri.localhost` (Windows), the dev server in debug builds.
#[cfg_attr(target_os = "android", allow(dead_code))]
fn loading_page(url: &url::Url) -> bool {
    let packaged = matches!(
        (url.scheme(), url.host_str()),
        ("tauri", Some("localhost")) | ("http" | "https", Some("tauri.localhost"))
    );
    let dev = cfg!(debug_assertions)
        && url.scheme() == "http"
        && url.host_str() == Some("localhost")
        && url.port() == Some(1420);
    (packaged || dev) && url.path() == format!("/{LOADING_PAGE}") && url.query().is_none()
}

#[cfg_attr(target_os = "android", allow(dead_code))]
fn allowed(url: &url::Url, server: &str) -> bool {
    if loading_page(url) {
        return true;
    }
    let Ok(ours) = url::Url::parse(server) else {
        return false;
    };
    let same_server = url.scheme() == ours.scheme()
        && url.host_str() == ours.host_str()
        && url.port_or_known_default() == ours.port_or_known_default();
    let turnstile = url.scheme() == "https" && url.host_str() == Some("challenges.cloudflare.com");
    // `about:blank` and `about:srcdoc`: frames Turnstile makes, nothing loaded.
    same_server || turnstile || url.scheme() == "about"
}

/// What the sessions list on the server calls this computer.
fn device() -> String {
    let os = match std::env::consts::OS {
        "windows" => "Windows",
        "macos" => "macOS",
        "linux" => "Linux",
        other => other,
    };
    format!("{os} ({})", std::env::consts::ARCH)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_token_that_ended_in_sleep_counts_as_ended() {
        let mut access = Access::new(SecretString::new("t"), Duration::from_secs(600));
        assert!(access.left() > Duration::from_secs(590));
        // The monotonic clock stood still while the wall clock went on.
        access.ends_at = std::time::SystemTime::now() - Duration::from_secs(60);
        assert_eq!(access.left(), Duration::ZERO);
    }

    fn answer(status: u16, body: serde_json::Value) -> Answer {
        Answer { status, body }
    }

    fn read(answer: Answer) -> Result<SafetyView, AccountProblem> {
        safety_view(answer, None)
    }

    #[test]
    fn account_protection_is_read_bounded() {
        let view = read(answer(
            200,
            serde_json::json!({
                "adultEmail": {"masked": "m***@mail.ru", "confirmed": true, "leaves": 1_800_000_000},
                "codeMade": 1_790_000_000,
            }),
        ))
        .unwrap();
        let adult = view.adult_email.unwrap();
        assert_eq!(adult.masked, "m***@mail.ru");
        assert!(adult.confirmed);
        assert!(adult.leaves.unwrap().starts_with("2027-01-15"));
        assert!(view.code_made.unwrap().starts_with("2026-09-21"));

        // Nothing kept, junk dates and junk addresses.
        let none = read(answer(200, serde_json::json!({}))).unwrap();
        assert_eq!(none, SafetyView::default());
        let junk = read(answer(
            200,
            serde_json::json!({"adultEmail": {"masked": "a", "confirmed": "yes"}, "codeMade": -5}),
        ))
        .unwrap();
        assert!(!junk.adult_email.unwrap().confirmed);
        assert_eq!(junk.code_made, None);
        for masked in [
            serde_json::json!("a\u{0}b"),
            serde_json::json!("x".repeat(300)),
            serde_json::json!(7),
        ] {
            let bad = read(answer(
                200,
                serde_json::json!({"adultEmail": {"masked": masked}}),
            ));
            assert_eq!(bad, Err(AccountProblem::Server));
        }
        assert_eq!(
            read(answer(409, serde_json::json!({"error": "adult_kept"}))),
            Err(AccountProblem::AdultKept)
        );
        assert_eq!(
            read(answer(403, serde_json::json!({"error": "held"}))),
            Err(AccountProblem::Held)
        );
        assert_eq!(
            read(answer(422, serde_json::json!({"error": "adult_own_email"}))),
            Err(AccountProblem::AdultOwnEmail)
        );
        // An account with 2FA: the server asks for a code the launcher does
        // not send, or sends a passkey-only account to the web.
        for error in ["wrong_code", "second_factor_on_web"] {
            assert_eq!(
                read(answer(403, serde_json::json!({ "error": error }))),
                Err(AccountProblem::SecondFactor)
            );
        }
    }

    #[test]
    fn devices_and_a_waiting_recovery_are_read_bounded() {
        let view = safety_view(
            answer(
                200,
                serde_json::json!({
                    "devices": [
                        {"id": "dev-1", "name": "Windows (x86_64)", "kind": "computer", "lastUsed": 1_790_000_000},
                        {"id": "dev-2", "name": "Honor 200", "kind": "phone", "lastUsed": null},
                        {"id": "<bad>", "name": "x", "kind": "computer"},
                        {"id": "dev-3", "name": "a\u{7}b", "kind": "toaster"},
                    ],
                    "recovery": {"id": "rec-1", "country": "DE", "device": "Linux", "ends": 1_800_000_000},
                }),
            ),
            Some("dev-2"),
        )
        .unwrap();
        assert_eq!(
            view.devices.len(),
            3,
            "an id that is not a token is left out"
        );
        assert!(!view.devices[0].current && view.devices[1].current);
        assert_eq!(view.devices[1].kind, "phone");
        assert_eq!(view.devices[2].kind, "computer");
        assert_eq!(
            view.devices[2].name, "",
            "a name with control characters is not shown"
        );
        let recovery = view.recovery.unwrap();
        assert_eq!(
            (recovery.id.as_str(), recovery.country.as_str()),
            ("rec-1", "DE")
        );
        assert!(recovery.ends.starts_with("2027-01-15"));

        // A junk country reads as unknown; a recovery without its end is none.
        let junk = safety_view(
            answer(
                200,
                serde_json::json!({"recovery": {"id": "r", "country": "de<", "device": "", "ends": 5}}),
            ),
            None,
        )
        .unwrap();
        assert_eq!(junk.recovery.unwrap().country, "XX");
        let endless = safety_view(
            answer(
                200,
                serde_json::json!({"recovery": {"id": "r", "country": "DE"}}),
            ),
            None,
        )
        .unwrap();
        assert_eq!(endless.recovery, None);
        let many: Vec<_> = (0..50)
            .map(|n| serde_json::json!({"id": format!("d{n}"), "name": "x", "kind": "computer"}))
            .collect();
        let bounded =
            safety_view(answer(200, serde_json::json!({ "devices": many })), None).unwrap();
        assert_eq!(bounded.devices.len(), known::DEVICES_SHOWN);
    }

    #[test]
    fn only_a_code_as_the_server_makes_it_is_shown() {
        assert!(is_recovery_code("ABCD-EFGH-JKLM-2345"));
        for bad in [
            "",
            "ABCD-EFGH-JKLM",
            "abcd-efgh-jklm-2345",
            "ABCD-EFGH-JKLM-234<",
            "ABCDEFGHJKLM2345---",
        ] {
            assert!(!is_recovery_code(bad), "{bad}");
        }
    }

    thread_local! {
        /// A local account server for one test thread (others keep the real
        /// address).
        pub static LOCAL_SERVER: std::cell::Cell<Option<&'static str>> =
            const { std::cell::Cell::new(None) };
    }

    /// Answers every request with `{}` and keeps the request bodies.
    async fn local_server() -> (String, Arc<Mutex<Vec<String>>>) {
        server_that_says("{}").await
    }

    /// Answers every request with `answer` and keeps the request bodies.
    async fn server_that_says(answer: &str) -> (String, Arc<Mutex<Vec<String>>>) {
        let answer = Arc::new(format!(
            "HTTP/1.1 200 OK\r\ncontent-type: application/json\r\ncontent-length: {}\r\nconnection: close\r\n\r\n{answer}",
            answer.len()
        ));
        use tokio::io::{AsyncReadExt, AsyncWriteExt};
        let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let address = format!("http://{}", listener.local_addr().unwrap());
        let bodies = Arc::new(Mutex::new(Vec::new()));
        let kept = Arc::clone(&bodies);
        tokio::spawn(async move {
            while let Ok((mut socket, _)) = listener.accept().await {
                let (kept, answer) = (Arc::clone(&kept), Arc::clone(&answer));
                tokio::spawn(async move {
                    let mut request = Vec::new();
                    let mut buffer = [0u8; 4096];
                    loop {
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
                                lock(&kept).push(body.to_owned());
                                break;
                            }
                        }
                    }
                    let _ = socket.write_all(answer.as_bytes()).await;
                });
            }
        });
        (address, bodies)
    }

    fn url(text: &str) -> url::Url {
        url::Url::parse(text).unwrap()
    }

    /// Answers every request with `body` packed with gzip, and keeps whether
    /// the request asked for it.
    async fn packing_server(body: Vec<u8>) -> (String, Arc<Mutex<Vec<bool>>>) {
        use std::io::Write;
        use tokio::io::{AsyncReadExt, AsyncWriteExt};
        let mut packer = flate2::write::GzEncoder::new(Vec::new(), flate2::Compression::best());
        packer.write_all(&body).unwrap();
        let packed = packer.finish().unwrap();
        let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let address = format!("http://{}", listener.local_addr().unwrap());
        let asked = Arc::new(Mutex::new(Vec::new()));
        let kept = Arc::clone(&asked);
        tokio::spawn(async move {
            while let Ok((mut socket, _)) = listener.accept().await {
                let mut request = Vec::new();
                let mut buffer = [0u8; 4096];
                while !request.windows(4).any(|w| w == b"\r\n\r\n") {
                    let n = socket.read(&mut buffer).await.unwrap_or(0);
                    if n == 0 {
                        break;
                    }
                    request.extend_from_slice(&buffer[..n]);
                }
                let head = String::from_utf8_lossy(&request).to_ascii_lowercase();
                lock(&kept).push(head.contains("accept-encoding: gzip"));
                let answer = format!(
                    "HTTP/1.1 200 OK\r\ncontent-type: application/json\r\ncontent-encoding: gzip\r\ncontent-length: {}\r\nconnection: close\r\n\r\n",
                    packed.len()
                );
                let _ = socket.write_all(answer.as_bytes()).await;
                let _ = socket.write_all(&packed).await;
            }
        });
        (address, asked)
    }

    #[tokio::test]
    async fn our_client_takes_gzip_and_bounds_what_it_unpacks() {
        let json = format!("{{\"versions\":[{}]}}", vec!["{\"n\":1}"; 2000].join(","));
        let (address, asked) = packing_server(json.clone().into_bytes()).await;
        let http = our_client("test", &address).unwrap();
        let answer = http.get(format!("{address}/v1/x")).send().await.unwrap();
        let body = body_within(answer, 1 << 20).await.ok().unwrap();
        assert_eq!(body, json.as_bytes());
        assert_eq!(*lock(&asked), [true]);

        // A few KB packed that would unpack to 16 MiB: given up at the bound,
        // whatever the packed length says.
        let (address, _) = packing_server(vec![b' '; 16 << 20]).await;
        let answer = http.get(format!("{address}/v1/x")).send().await.unwrap();
        assert!(answer.content_length().is_none_or(|l| l < 1 << 20));
        assert!(matches!(
            body_within(answer, 1 << 20).await,
            Err(BodyError::TooLarge)
        ));
    }

    #[test]
    fn only_a_look_of_the_one_shape_reaches_the_pages() {
        let dark =
            "d0f171316211b121c17263a2f36503fe6efe99db3a63dd68c5be0a00e2a1e8fd9b43dd68c3a1f1cf08a7a";
        let look = PageLook::parse(dark).expect("the launcher's dark look");
        assert!(look.dark());
        assert_eq!(look.ground(), [0x0f, 0x17, 0x13]);
        assert_eq!(look.code(), dark);
        // The loading page takes the ground, the border (its cells) and the accent.
        let script = look.loading_script();
        assert!(script.contains("'--bg', '#0f1713'"));
        assert!(script.contains("'--cell', '#263a2f'"));
        assert!(script.contains("'--accent', '#3dd68c'"));
        assert!(script.contains("location.pathname !== '/account-loading.html'"));
        for junk in [
            String::new(),
            dark[..dark.len() - 1].to_owned(),
            format!("{dark}0"),
            dark.replacen('d', "x", 1),
            dark.to_uppercase(),
            dark.replacen("0f1713", "0f171;", 1),
            dark.replacen("0f1713", "&lang=", 1),
            format!("d{}", "é".repeat(42)),
        ] {
            assert_eq!(PageLook::parse(&junk), None, "{junk:?}");
        }
    }

    /// The servers a window opens on: Cloudflare's name, and an edge's.
    const CF: &str = "https://oauth.lapi.sh";
    const EDGE: &str = "https://oauth.cn.lapi.sh";

    #[test]
    fn only_our_finish_address_ends_the_window() {
        assert_eq!(
            finished(
                &url("https://oauth.lapi.sh/app/done?code=abc&state=xyz"),
                CF
            ),
            Some(("abc".into(), "xyz".into()))
        );
        for other in [
            "https://oauth.lapi.sh/app/done?code=abc",
            "https://evil.example/app/done?code=abc&state=xyz",
            "https://oauth.lapi.sh.evil.example/app/done?code=a&state=b",
            "http://oauth.lapi.sh/app/done?code=a&state=b",
            "https://oauth.lapi.sh:8443/app/done?code=a&state=b",
            "https://oauth.lapi.sh/app/done/x?code=a&state=b",
            "https://oauth.lapi.sh/login?code=a&state=b",
            // Another way's name than the one the window opened on.
            "https://oauth.cn.lapi.sh/app/done?code=a&state=b",
        ] {
            assert_eq!(finished(&url(other), CF), None, "{other}");
        }
        // A window opened on an edge's name ends there only.
        assert_eq!(
            finished(
                &url("https://oauth.cn.lapi.sh/app/done?code=a&state=b"),
                EDGE
            ),
            Some(("a".into(), "b".into()))
        );
        assert_eq!(
            finished(&url("https://oauth.lapi.sh/app/done?code=a&state=b"), EDGE),
            None
        );
    }

    #[test]
    fn only_our_deleted_page_forgets_the_account() {
        assert!(deleted_page(
            &url("https://oauth.lapi.sh/app/deleted?lang=ru"),
            CF
        ));
        assert!(deleted_page(
            &url("https://oauth.cn.lapi.sh/app/deleted"),
            EDGE
        ));
        assert!(!deleted_page(
            &url("https://oauth.cn.lapi.sh/app/deleted"),
            CF
        ));
        for bad in [
            "https://evil.example/app/deleted",
            "https://oauth.lapi.sh.evil.example/app/deleted",
            "http://oauth.lapi.sh/app/deleted",
            "https://oauth.lapi.sh/app/deleted/x",
            "https://oauth.lapi.sh/delete",
        ] {
            assert!(!deleted_page(&url(bad), CF), "{bad}");
        }
    }

    #[test]
    fn the_window_goes_nowhere_else() {
        for ok in [
            "https://oauth.lapi.sh/authorize?x=1",
            "https://oauth.lapi.sh/reset",
            "https://challenges.cloudflare.com/cdn-cgi/challenge-platform/x",
            "about:blank",
            "about:srcdoc",
            // The packaged loading page, as each system serves it.
            "tauri://localhost/account-loading.html",
            "http://tauri.localhost/account-loading.html",
        ] {
            assert!(allowed(&url(ok), CF), "{ok}");
        }
        for bad in [
            "https://evil.example/",
            "http://oauth.lapi.sh/authorize",
            "https://oauth.lapi.sh.evil.example/",
            "https://fenek.to/",
            "file:///etc/passwd",
            "javascript:alert(1)",
            "data:text/html,<script>alert(1)</script>",
            "tauri://localhost/index.html",
            "http://tauri.localhost/index.html",
            "tauri://localhost/account-loading.html?next=https://evil.example/",
            "https://evil.example/account-loading.html",
            "http://tauri.localhost.evil.example/account-loading.html",
        ] {
            assert!(!allowed(&url(bad), CF), "{bad}");
        }
        // On an edge's name, that name's pages only.
        assert!(allowed(&url("https://oauth.cn.lapi.sh/register"), EDGE));
        assert!(!allowed(&url("https://oauth.lapi.sh/register"), EDGE));
        assert!(!allowed(&url("https://oauth.eu.lapi.sh/register"), EDGE));
    }

    #[test]
    fn answers_say_what_to_do() {
        let answer = |status, error: &str| Answer {
            status,
            body: serde_json::json!({ "error": error }),
        };
        assert_eq!(
            answer(400, "invalid_grant").problem(),
            AccountProblem::SignInAgain
        );
        assert_eq!(
            answer(409, "nick_taken").problem(),
            AccountProblem::NickTaken
        );
        assert_eq!(
            answer(422, "nick_length").problem(),
            AccountProblem::NickInvalid
        );
        assert_eq!(
            answer(422, "nick_reserved").problem(),
            AccountProblem::NickReserved
        );
        assert_eq!(answer(429, "too_many").problem(), AccountProblem::TooMany);
        assert_eq!(answer(500, "").problem(), AccountProblem::Server);
        let view = LauncherAccountView::new(
            None,
            &Status {
                needs_sign_in: true,
                ..Status::default()
            },
        );
        assert!(!view.needs_sign_in, "nothing to sign in again to");
    }

    #[test]
    fn a_new_address_is_bounded_before_it_is_sent() {
        assert_eq!(
            email_typed("  steve@example.com \n"),
            Ok("steve@example.com")
        );
        let long = format!("{}@example.com", "a".repeat(EMAIL_MAX));
        for junk in [
            "",
            "   ",
            "steve",
            "steve @example.com",
            "steve@exa\u{0}mple.com",
            "steve@example.com\r\nBcc: x@example.com",
            "st\u{202e}eve@example.com\u{7}",
            long.as_str(),
        ] {
            assert_eq!(
                email_typed(junk),
                Err(AccountProblem::EmailInvalid),
                "{junk:?}"
            );
        }
        // Exactly at the bound still goes.
        let edge = format!("{}@b.c", "a".repeat(EMAIL_MAX - 4));
        assert!(email_typed(&edge).is_ok());
    }

    #[test]
    fn a_new_address_says_what_to_do() {
        let answer = |status, error: &str| Answer {
            status,
            body: serde_json::json!({ "error": error }),
        };
        assert_eq!(email_result(&answer(204, ""), false), Ok(()));
        assert_eq!(
            email_result(&answer(403, "wrong_password"), false),
            Err(AccountProblem::PasswordNeeded),
            "asked without it: the password is wanted"
        );
        assert_eq!(
            email_result(&answer(403, "wrong_password"), true),
            Err(AccountProblem::WrongPassword)
        );
        assert_eq!(
            email_result(&answer(409, "email_taken"), true),
            Err(AccountProblem::EmailTaken)
        );
        assert_eq!(
            email_result(&answer(422, "email"), false),
            Err(AccountProblem::EmailInvalid)
        );
        assert_eq!(
            email_result(&answer(429, "too_many"), false),
            Err(AccountProblem::TooMany)
        );
        assert_eq!(
            email_result(&answer(401, "unauthorized"), false),
            Err(AccountProblem::SignInAgain)
        );
        assert_eq!(
            email_result(&answer(403, "held"), true),
            Err(AccountProblem::Held)
        );
        assert_eq!(
            email_result(&answer(500, "server_error"), true),
            Err(AccountProblem::Server)
        );
        // A 200 is not the service's yes.
        assert_eq!(
            email_result(&answer(200, ""), false),
            Err(AccountProblem::Server)
        );
    }

    #[test]
    fn the_address_comes_with_its_marks() {
        let read = |v: serde_json::Value| account_email(&v);
        assert_eq!(
            read(serde_json::json!({"email": "a@b.c", "emailBounced": true})),
            Some(AccountEmail {
                email: "a@b.c".into(),
                bounced: true,
                full: false,
                late: false
            })
        );
        // An older service without the mark, or junk in it: no bounce.
        assert_eq!(
            read(serde_json::json!({"email": "a@b.c"})),
            Some(AccountEmail {
                email: "a@b.c".into(),
                bounced: false,
                full: false,
                late: false
            })
        );
        assert_eq!(
            read(serde_json::json!({"email": "a@b.c", "emailBounced": "yes"})),
            Some(AccountEmail {
                email: "a@b.c".into(),
                bounced: false,
                full: false,
                late: false
            })
        );
        assert_eq!(
            read(serde_json::json!({"email": "a@b.c", "emailBounced": false, "emailFull": true})),
            Some(AccountEmail {
                email: "a@b.c".into(),
                bounced: false,
                full: true,
                late: false
            })
        );
        assert_eq!(
            read(serde_json::json!({"email": "a@b.c", "emailLate": true})),
            Some(AccountEmail {
                email: "a@b.c".into(),
                bounced: false,
                full: false,
                late: true
            })
        );
        assert_eq!(read(serde_json::json!({"email": "a\nb"})), None);
        assert_eq!(read(serde_json::json!({"emailBounced": true})), None);
    }

    /// Junk typed never reaches the network: no sign-in is needed to refuse it.
    #[tokio::test]
    async fn junk_is_refused_before_anything_is_sent() {
        let dir = tempfile::tempdir().unwrap();
        let state = AppState::initialize(
            crate::storage::paths::DataRoot::new(dir.path().to_path_buf()),
            "test",
            crate::validation::MemoryPolicy::from_physical_bytes(16 << 30),
            Box::new(crate::state::NoopSink),
        );
        let account =
            LauncherAccount::new("test", Arc::new(crate::auth::vault::MemoryStore::default()))
                .unwrap();
        assert_eq!(
            account.set_email(&state, "no address", "").await,
            Err(AccountProblem::EmailInvalid)
        );
        assert_eq!(
            account
                .set_email(&state, "steve@example.com", &"p".repeat(1025))
                .await,
            Err(AccountProblem::WrongPassword)
        );
        // A good address goes on to the sign-in, which is not there.
        assert_eq!(
            account.set_email(&state, "steve@example.com", "").await,
            Err(AccountProblem::SignInAgain)
        );
    }

    fn list(state: &AppState, id: &str) {
        let id = id.to_owned();
        state
            .update_accounts_file(Box::new(move |file| {
                file.launcher_account = Some(LauncherAccountRecord {
                    id,
                    nick: "Steve".to_owned(),
                    email_verified: true,
                });
            }))
            .unwrap();
    }

    fn fresh_state(dir: &std::path::Path) -> AppState {
        AppState::initialize(
            crate::storage::paths::DataRoot::new(dir.to_path_buf()),
            "test",
            crate::validation::MemoryPolicy::from_physical_bytes(16 << 30),
            Box::new(crate::state::NoopSink),
        )
    }

    fn tokens_of(account: &str) -> String {
        serde_json::json!({
            "access_token": "access",
            "refresh_token": "next-refresh",
            "expires_in": 600,
            "account": { "id": account, "nick": "Steve" },
        })
        .to_string()
    }

    fn kept(vault: &crate::auth::vault::MemoryStore, key: &str) -> Option<String> {
        vault.get(key).unwrap().map(|t| t.expose().to_owned())
    }

    /// Two data folders of one system user, each with its own account: neither
    /// works as the other one, also when an older launcher left one entry for both.
    #[tokio::test]
    async fn each_account_uses_its_own_sign_in_alone() {
        let (address, _) = server_that_says(&tokens_of("acc-a")).await;
        LOCAL_SERVER.with(|s| s.set(Some(Box::leak(address.into_boxed_str()))));
        let vault = Arc::new(crate::auth::vault::MemoryStore::default());
        vault
            .put(OLD_VAULT_KEY, &SecretString::new("refresh-of-a"))
            .unwrap();
        // The folder of account B finds A's sign-in in the old entry.
        let dir = tempfile::tempdir().unwrap();
        let state = fresh_state(dir.path());
        list(&state, "acc-b");
        let b = LauncherAccount::new("test", vault.clone()).unwrap();
        assert_eq!(
            b.access_token(&state).await.err(),
            Some(AccountProblem::SignInAgain)
        );
        assert!(state.snapshot().account.launcher_account.needs_sign_in);
        assert_eq!(kept(&vault, OLD_VAULT_KEY), None);
        assert_eq!(
            kept(&vault, &vault_key("acc-a")).as_deref(),
            Some("next-refresh"),
            "A's folder still has its sign-in"
        );
        assert_eq!(
            b.access_token(&state).await.err(),
            Some(AccountProblem::SignInAgain),
            "and B's never takes it"
        );
        let dir = tempfile::tempdir().unwrap();
        let state = fresh_state(dir.path());
        list(&state, "acc-a");
        let a = LauncherAccount::new("test", vault.clone()).unwrap();
        assert!(a.access_token(&state).await.is_ok());
        // B signing in or out leaves A's sign-in alone.
        b.forget_tokens("acc-b");
        assert!(kept(&vault, &vault_key("acc-a")).is_some());
        LOCAL_SERVER.with(|s| s.set(None));
    }

    /// The sign-in an older launcher kept goes on working after the update.
    #[tokio::test]
    async fn a_sign_in_from_an_older_launcher_moves_under_its_account() {
        let (address, bodies) = server_that_says(&tokens_of("acc-a")).await;
        LOCAL_SERVER.with(|s| s.set(Some(Box::leak(address.into_boxed_str()))));
        let vault = Arc::new(crate::auth::vault::MemoryStore::default());
        vault
            .put(OLD_VAULT_KEY, &SecretString::new("refresh-of-a"))
            .unwrap();
        let dir = tempfile::tempdir().unwrap();
        let state = fresh_state(dir.path());
        list(&state, "acc-a");
        let account = LauncherAccount::new("test", vault.clone()).unwrap();
        assert!(account.access_token(&state).await.is_ok());
        LOCAL_SERVER.with(|s| s.set(None));
        assert!(lock(&bodies)[0].contains("refresh-of-a"));
        assert_eq!(kept(&vault, OLD_VAULT_KEY), None);
        assert_eq!(
            kept(&vault, &vault_key("acc-a")).as_deref(),
            Some("next-refresh")
        );
    }

    /// A new sign-in waits for the refresh of the account before, whose token
    /// then never takes the new one's place.
    #[tokio::test]
    async fn a_refresh_of_the_account_before_never_replaces_a_new_sign_in() {
        let (address, _) = local_server().await;
        LOCAL_SERVER.with(|s| s.set(Some(Box::leak(address.into_boxed_str()))));
        let dir = tempfile::tempdir().unwrap();
        let state = fresh_state(dir.path());
        list(&state, "acc-a");
        let vault = Arc::new(crate::auth::vault::MemoryStore::default());
        let account = LauncherAccount::new("test", vault.clone()).unwrap();
        account.keep_refresh_token(&state, "acc-a", "refresh-of-a");
        let refresh = async {
            let held = account.access.lock().await;
            tokio::time::sleep(Duration::from_millis(100)).await;
            assert!(kept(&vault, &vault_key("acc-b")).is_none(), "B waits");
            account.keep_refresh_token(&state, "acc-a", "next-of-a");
            drop(held);
        };
        let sign_in = async {
            tokio::time::sleep(Duration::from_millis(20)).await;
            let tokens = serde_json::from_str(&tokens_of("acc-b")).unwrap();
            assert!(account.signed_in(&state, tokens).await);
        };
        tokio::join!(refresh, sign_in);
        LOCAL_SERVER.with(|s| s.set(None));
        assert_eq!(kept(&vault, &vault_key("acc-a")), None);
        assert_eq!(
            kept(&vault, &vault_key("acc-b")).as_deref(),
            Some("next-refresh")
        );
    }

    /// A vault that does not answer (a keyring still locked) is no sign-out.
    #[tokio::test]
    async fn a_vault_that_does_not_answer_now_asks_nobody_to_sign_in() {
        #[derive(Default)]
        struct Locked(
            crate::auth::vault::MemoryStore,
            std::sync::atomic::AtomicBool,
        );
        impl SecretStore for Locked {
            fn put(&self, key: &str, secret: &SecretString) -> crate::error::LauncherResult<()> {
                self.0.put(key, secret)
            }
            fn get(&self, key: &str) -> crate::error::LauncherResult<Option<SecretString>> {
                if self.1.load(std::sync::atomic::Ordering::Relaxed) {
                    return Err(crate::error::LauncherError::internal("locked"));
                }
                self.0.get(key)
            }
            fn delete(&self, key: &str) -> crate::error::LauncherResult<()> {
                self.0.delete(key)
            }
            fn persistent(&self) -> bool {
                true
            }
        }
        let (address, _) = server_that_says(&tokens_of("acc-a")).await;
        LOCAL_SERVER.with(|s| s.set(Some(Box::leak(address.into_boxed_str()))));
        let dir = tempfile::tempdir().unwrap();
        let state = fresh_state(dir.path());
        list(&state, "acc-a");
        let vault = Arc::new(Locked::default());
        let account = LauncherAccount::new("test", vault.clone()).unwrap();
        account.keep_refresh_token(&state, "acc-a", "refresh-of-a");
        vault.1.store(true, std::sync::atomic::Ordering::Relaxed);
        assert_eq!(
            account.access_token(&state).await.err(),
            Some(AccountProblem::Server)
        );
        // The log says it once, however often the vault is asked.
        assert!(account.access_token(&state).await.is_err());
        let said = |words: &str| {
            let page = state.console().read(0);
            page.entries
                .iter()
                .filter(|l| l.text.contains(words))
                .count()
        };
        assert_eq!(said("does not answer now"), 1);
        assert!(!state.snapshot().account.launcher_account.needs_sign_in);
        vault.1.store(false, std::sync::atomic::Ordering::Relaxed);
        // Asked to sign in for another reason: a refresh that works takes it back.
        state.set_launcher_account_status(|s| s.needs_sign_in = true);
        assert!(account.access_token(&state).await.is_ok());
        assert_eq!(said("answers again"), 1);
        assert!(!state.snapshot().account.launcher_account.needs_sign_in);
        LOCAL_SERVER.with(|s| s.set(None));
    }

    /// A refresh in flight when the player signs out keeps a new token; the
    /// sign-out waits for it and revokes and forgets that one.
    #[tokio::test]
    async fn a_refresh_during_sign_out_leaves_nothing_behind() {
        let (address, bodies) = local_server().await;
        LOCAL_SERVER.with(|s| s.set(Some(Box::leak(address.into_boxed_str()))));
        let dir = tempfile::tempdir().unwrap();
        let state = AppState::initialize(
            crate::storage::paths::DataRoot::new(dir.path().to_path_buf()),
            "test",
            crate::validation::MemoryPolicy::from_physical_bytes(16 << 30),
            Box::new(crate::state::NoopSink),
        );
        let vault = Arc::new(crate::auth::vault::MemoryStore::default());
        let account = LauncherAccount::new("test", vault.clone()).unwrap();
        list(&state, "acc-1");
        account.keep_refresh_token(&state, "acc-1", "old-refresh-token");
        let refresh = async {
            let held = account.access.lock().await;
            tokio::time::sleep(Duration::from_millis(100)).await;
            account.keep_refresh_token(&state, "acc-1", "new-refresh-token");
            drop(held);
        };
        let sign_out = async {
            tokio::time::sleep(Duration::from_millis(20)).await;
            account.sign_out(&state, false).await;
        };
        tokio::join!(refresh, sign_out);
        LOCAL_SERVER.with(|s| s.set(None));
        assert!(vault.is_empty(), "nothing kept");
        let revoked = lock(&bodies).join(" ");
        assert!(revoked.contains("new-refresh-token"), "{revoked}");
    }

    #[test]
    fn a_passkey_goes_on_at_the_service_s_own_name() {
        let own = "https://oauth.lapi.sh";
        for server in [own, "https://oauth.eu.lapi.sh"] {
            assert_eq!(handoff_server("passkey", server), own);
            assert_eq!(handoff_server("google", server), server);
        }
        // A test build's server stays as it is.
        let local = "http://127.0.0.1:8080";
        assert_eq!(handoff_server("passkey", local), local);
    }

    /// A plain sign-out keeps this device's key (it can still bring the
    /// account back); "School or shared" forgets it, even with no server.
    #[tokio::test]
    async fn a_shared_computer_is_forgotten_at_sign_out() {
        let dir = tempfile::tempdir().unwrap();
        let state = AppState::initialize(
            crate::storage::paths::DataRoot::new(dir.path().to_path_buf()),
            "test",
            crate::validation::MemoryPolicy::from_physical_bytes(16 << 30),
            Box::new(crate::state::NoopSink),
        );
        let vault = Arc::new(crate::auth::vault::MemoryStore::default());
        let account = LauncherAccount::new("test", vault.clone()).unwrap();
        for (forget, kept) in [(false, true), (true, false)] {
            state
                .update_accounts_file(Box::new(|file| {
                    file.launcher_account = Some(LauncherAccountRecord {
                        id: "acc-1".to_owned(),
                        nick: "Steve".to_owned(),
                        email_verified: true,
                    });
                }))
                .unwrap();
            let (mut entry, rest) = known::take(vault.as_ref(), "acc-1").unwrap();
            entry.device = Some("dev-1".to_owned());
            known::put_first(vault.as_ref(), entry, rest);
            account.sign_out(&state, forget).await;
            assert_eq!(
                known::device_of(vault.as_ref(), "acc-1").is_some(),
                kept,
                "forget: {forget}"
            );
        }
    }

    /// A sign-in kept only in memory is gone after a restart: the account
    /// stays listed and offers to sign in again.
    #[tokio::test]
    async fn a_lost_sign_in_asks_to_sign_in_again() {
        let dir = tempfile::tempdir().unwrap();
        let state = AppState::initialize(
            crate::storage::paths::DataRoot::new(dir.path().to_path_buf()),
            "test",
            crate::validation::MemoryPolicy::from_physical_bytes(16 << 30),
            Box::new(crate::state::NoopSink),
        );
        state
            .update_accounts_file(Box::new(|file| {
                file.launcher_account = Some(LauncherAccountRecord {
                    id: "11111111-2222-4333-8444-555555555555".into(),
                    nick: "Steve_2".into(),
                    email_verified: false,
                });
            }))
            .unwrap();
        let account =
            LauncherAccount::new("test", Arc::new(crate::auth::vault::MemoryStore::default()))
                .unwrap();
        assert_eq!(
            account.access_token(&state).await.err(),
            Some(AccountProblem::SignInAgain)
        );
        let view = state.snapshot().account.launcher_account;
        assert_eq!(view.nick.as_deref(), Some("Steve_2"));
        assert!(view.needs_sign_in);
    }
}
