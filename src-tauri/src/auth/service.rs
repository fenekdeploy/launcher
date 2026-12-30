//! Account transactions,
//! for any number of
//! Microsoft accounts.
//!
//! - One login or refresh transaction at a time (`transaction`).
//! - Every async result is bound to a generation: a sign-in to the login
//!   generation (advanced by cancel), a refresh to its account's generation
//!   (advanced by that account's sign-out), so a late callback or refresh can never
//!   restore a signed-out account.
//! - The generation check and every vault write happen under `commit`, the same lock
//!   sign-out holds while deleting credentials.
//! - Launch authorization is always re-verified with a fresh entitlement response.

use std::collections::HashMap;
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Arc, Mutex};
use std::time::Duration;

use chrono::{DateTime, Utc};
use tokio::sync::watch;
use url::Url;

use super::client_id::{self, ClientId};
use super::contract;
use super::decision::state_for_error;
use super::device;
use super::flow::{self, MinecraftSession};
use super::http::AuthHttp;
use super::loopback::{Callback, LoopbackServer};
use super::pkce::{self, Pkce};
use super::protocol::Profile;
use super::vault::{MemoryStore, SecretStore};
use crate::error::{ErrorCode, LauncherError, LauncherResult};
use crate::secrets::SecretString;
use crate::state::dto::{AccountState, AuthStatus, MicrosoftAccount, NickSetup, PendingSignOut};
use crate::storage::models::{AccountRecord, AccountsFile, ProfileRef};
use crate::sync::lock;

/// What the auth service needs from application state. Implemented for `AppState`.
pub trait AccountHost: Send + Sync {
    fn auth_status(&self) -> AuthStatus;
    fn set_auth_status(&self, status: AuthStatus);
    fn accounts_file(&self) -> AccountsFile;
    /// Changes `accounts.json` in one step under the state lock.
    fn update_accounts_file(
        &self,
        change: Box<dyn FnOnce(&mut AccountsFile) + Send + '_>,
    ) -> LauncherResult<()>;
    /// True while a launch preflight, game or test run owns the accounts.
    fn launch_owns_account(&self) -> bool;
    /// A sign-in ended with this error shown (the anonymous statistics count
    /// its code).
    fn sign_in_failed(&self, _code: ErrorCode) {}
    /// Current launcher UI language tag for localized browser callback pages.
    fn language(&self) -> String {
        "en".to_owned()
    }
    /// Brings the launcher window back to the front after the browser callback
    /// lands (desktop platforms).
    fn bring_to_front(&self) {}
}

/// Opens the system browser. Production uses the opener plugin with an allowlist.
pub type BrowserOpener = Box<dyn Fn(&str) -> LauncherResult<()> + Send + Sync>;

/// Everything a launch needs from the account. Never serialized.
pub struct LaunchAuthorization {
    pub profile: Profile,
    pub access_token: SecretString,
    pub xuid: Option<String>,
    pub client_id: String,
    /// Started without the online check because the services could not be
    /// reached.
    pub offline: bool,
}

/// The game's access token when an account plays offline without a token from
/// this run; Minecraft accepts any value for single-player.
const OFFLINE_TOKEN: &str = "0";

struct Session {
    profile: Profile,
    vault_key: String,
    minecraft: MinecraftSession,
}

/// A sign-in that owns Minecraft but cannot be saved yet: it has no
/// Minecraft profile (no nick), or first no Xbox profile. It is kept in memory
/// only, until the nick is made, the account is checked again with a profile, a
/// new sign-in starts or the launcher closes; nothing of it reaches the vault.
struct Setup {
    generation: u64,
    kind: NickSetup,
    refresh_token: SecretString,
    /// The Minecraft token, once the Xbox part passed.
    minecraft: Option<MinecraftSession>,
}

/// One sign-in that adds an account. It has up to two legs, the browser on this
/// computer and a code typed on another device: the first leg to finish
/// wins and stops the other; it fails only when every started leg has failed.
struct Attempt {
    operation_id: String,
    cancel: watch::Sender<bool>,
    generation: u64,
    browser: bool,
    /// The running phone leg's code, as its window shows it.
    phone: Option<PhoneLogin>,
}

/// A running sign-in from another device, for the window that asked for it only:
/// never part of [`AuthStatus`], logs or diagnostics.
#[derive(Debug, Clone, PartialEq, Eq, serde::Serialize)]
#[serde(rename_all = "camelCase")]
pub struct PhoneLogin {
    pub operation_id: String,
    pub user_code: String,
    pub verification_uri: String,
    /// What the QR code holds, when Microsoft named its usual link page.
    pub qr_target: Option<String>,
    /// That QR code, drawn ([`super::qr`]).
    pub qr: Option<super::qr::Qr>,
    pub expires_at: DateTime<Utc>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Leg {
    Browser,
    Phone,
}

/// Which work a result belongs to; it commits only while still current.
enum Ticket {
    Login(u64),
    Account(String, u64),
    /// The sign-in that waited for its nick or Xbox profile.
    Setup(u64),
}

pub struct AuthService {
    http: AuthHttp,
    client_id: Result<Option<ClientId>, client_id::InvalidClientId>,
    host: Arc<dyn AccountHost>,
    opener: BrowserOpener,
    store: Arc<dyn SecretStore>,
    /// Secrets of accounts whose vault write failed: they stay signed in until the
    /// end of this session, while the other accounts keep using the vault.
    held: MemoryStore,
    login_generation: AtomicU64,
    generations: Mutex<HashMap<String, u64>>,
    transaction: tokio::sync::Mutex<()>,
    commit: Mutex<()>,
    sessions: Mutex<HashMap<String, Session>>,
    /// What each account's Microsoft family allows, from its last check.
    families: Mutex<HashMap<String, crate::state::dto::FamilyView>>,
    attempt: Mutex<Option<Attempt>>,
    /// The sign-in waiting for its nick or Xbox profile.
    setup: Mutex<Option<Setup>>,
    setup_generation: AtomicU64,
    status: Mutex<AuthStatus>,
    login_timeout: Duration,
    /// One second of a device-code interval or lifetime; shorter in tests.
    device_unit: Duration,
}

fn vault_key(profile_id: &str) -> String {
    format!("msa-refresh:{profile_id}")
}

fn superseded() -> LauncherError {
    LauncherError::new(
        ErrorCode::AuthCancelled,
        "This sign-in was canceled because you did something else with your accounts.",
    )
}

fn no_setup() -> LauncherError {
    LauncherError::new(
        ErrorCode::OperationNotFound,
        "There’s no sign-in waiting for a nick. Add your Microsoft account again.",
    )
}

fn sign_in_to_play() -> LauncherError {
    LauncherError::new(ErrorCode::AuthReauthRequired, "Sign in to play.")
}

impl AuthService {
    pub fn new(
        http: AuthHttp,
        client_id: Result<Option<ClientId>, client_id::InvalidClientId>,
        host: Arc<dyn AccountHost>,
        opener: BrowserOpener,
        store: Arc<dyn SecretStore>,
    ) -> Self {
        let status = host.auth_status();
        Self {
            http,
            client_id,
            host,
            opener,
            store,
            held: MemoryStore::default(),
            login_generation: AtomicU64::new(0),
            generations: Mutex::default(),
            transaction: tokio::sync::Mutex::new(()),
            commit: Mutex::new(()),
            sessions: Mutex::default(),
            families: Mutex::default(),
            attempt: Mutex::new(None),
            setup: Mutex::new(None),
            setup_generation: AtomicU64::new(0),
            status: Mutex::new(status),
            login_timeout: Duration::from_secs(contract::LOGIN_TIMEOUT_SECONDS),
            device_unit: Duration::from_secs(1),
        }
    }

    #[cfg(test)]
    pub fn with_login_timeout(mut self, timeout: Duration) -> Self {
        self.login_timeout = timeout;
        self
    }

    #[cfg(test)]
    pub fn with_device_unit(mut self, unit: Duration) -> Self {
        self.device_unit = unit;
        self
    }

    /// The saved refresh token: the session-only copy first, then the vault.
    fn secret(&self, key: &str) -> LauncherResult<Option<SecretString>> {
        match self.held.get(key)? {
            Some(secret) => Ok(Some(secret)),
            None => self.store.get(key),
        }
    }

    /// Deletes a saved refresh token from both places.
    fn delete_secret(&self, key: &str) -> LauncherResult<()> {
        self.held.delete(key)?;
        self.store.delete(key)
    }

    fn session_only(&self) -> bool {
        !self.store.persistent() || !self.held.is_empty()
    }

    fn client_id(&self) -> LauncherResult<ClientId> {
        match &self.client_id {
            Ok(Some(id)) => Ok(id.clone()),
            Ok(None) => Err(LauncherError::new(
                ErrorCode::AuthNotConfigured,
                "Microsoft sign-in is not configured in this build. The project owner must \
                 supply this launcher's own Microsoft application ID.",
            )),
            Err(_) => Err(LauncherError::new(
                ErrorCode::AuthNotConfigured,
                "The Microsoft application ID in this build is invalid.",
            )),
        }
    }

    fn generation(&self, profile_id: &str) -> u64 {
        lock(&self.generations)
            .get(profile_id)
            .copied()
            .unwrap_or(0)
    }

    fn current(&self, ticket: &Ticket) -> bool {
        match ticket {
            Ticket::Login(g) => self.login_generation.load(Ordering::SeqCst) == *g,
            Ticket::Account(id, g) => self.generation(id) == *g,
            Ticket::Setup(g) => {
                self.setup_generation.load(Ordering::SeqCst) == *g && lock(&self.setup).is_some()
            }
        }
    }

    /// Changes the reported status and hands it to the host, in order.
    fn update_status(&self, change: impl FnOnce(&mut AuthStatus)) {
        let mut status = lock(&self.status);
        change(&mut status);
        status.session_only = self.session_only();
        self.host.set_auth_status(status.clone());
    }

    async fn note_family(&self, profile: &Profile, token: &SecretString) {
        match flow::family(&self.http, token).await {
            Some(family) => lock(&self.families).insert(profile.id.clone(), family),
            None => lock(&self.families).remove(&profile.id),
        };
    }

    fn publish_account(
        &self,
        profile: &Profile,
        state: AccountState,
        error: Option<LauncherError>,
    ) {
        self.update_status(|status| {
            status.upsert(MicrosoftAccount {
                profile_id: profile.id.clone(),
                profile_name: profile.name.clone(),
                state,
                error,
                family: lock(&self.families)
                    .get(&profile.id)
                    .copied()
                    .filter(|f| !f.multiplayer || !f.chat),
            });
        });
    }

    /// Reports an error for a known account, keeping its name.
    fn publish_account_error(&self, profile_id: &str, error: &LauncherError) {
        self.update_status(|status| {
            if let Some(account) = status
                .accounts
                .iter_mut()
                .find(|a| a.profile_id == profile_id)
            {
                account.state = state_for_error(error.code);
                account.error = Some(error.clone());
            }
        });
    }

    fn publish_login(&self, operation_id: Option<String>, error: Option<LauncherError>) {
        if let Some(error) = &error
            && !matches!(
                error.code,
                ErrorCode::AuthCancelled | ErrorCode::OperationCancelled
            )
        {
            self.host.sign_in_failed(error.code);
        }
        self.update_status(|status| {
            status.login_state = match (&operation_id, &error) {
                (Some(_), _) => AccountState::SigningIn,
                (None, Some(error)) => state_for_error(error.code),
                (None, None) => AccountState::SignedOut,
            };
            status.login_operation_id = operation_id;
            status.login_error = error;
            status.login_phone_error = None;
        });
    }

    fn refuse_while_launching(&self) -> LauncherResult<()> {
        if self.host.launch_owns_account() {
            return Err(LauncherError::new(
                ErrorCode::AppBusy,
                "You can’t switch accounts while a game is starting or running.",
            ));
        }
        Ok(())
    }

    /// Adds a leg to the running attempt, or starts one. `None` when that leg is
    /// already running (a concurrent call started it). Returns the operation ID, the
    /// attempt's generation and its cancel signal.
    fn join_attempt(
        &self,
        leg: Leg,
        phone: Option<&dyn Fn(&str) -> PhoneLogin>,
    ) -> Option<(String, u64, watch::Receiver<bool>)> {
        let mut attempt = lock(&self.attempt);
        let started = match attempt.as_mut() {
            Some(a) => {
                let running = match leg {
                    Leg::Browser => a.browser,
                    Leg::Phone => a.phone.is_some(),
                };
                if running {
                    return None;
                }
                false
            }
            None => {
                let (cancel, _) = watch::channel(false);
                *attempt = Some(Attempt {
                    operation_id: uuid::Uuid::new_v4().to_string(),
                    cancel,
                    generation: self.login_generation.load(Ordering::SeqCst),
                    browser: false,
                    phone: None,
                });
                true
            }
        };
        let a = attempt.as_mut()?;
        match leg {
            Leg::Browser => a.browser = true,
            Leg::Phone => a.phone = phone.map(|make| make(&a.operation_id)),
        }
        let joined = (a.operation_id.clone(), a.generation, a.cancel.subscribe());
        drop(attempt);
        if started {
            // A new sign-in replaces one that waited for its nick.
            self.drop_setup();
            self.publish_login(Some(joined.0.clone()), None);
        } else if leg == Leg::Phone {
            self.update_status(|status| status.login_phone_error = None);
        }
        Some(joined)
    }

    /// A leg ended. Success ends the attempt and stops the other leg; a failure
    /// ends it only when no other leg is still running.
    fn leg_done(&self, operation_id: &str, leg: Leg, result: LauncherResult<()>) {
        let mut attempt = lock(&self.attempt);
        let Some(a) = attempt.as_mut().filter(|a| a.operation_id == operation_id) else {
            // Cancelled, or another leg already won.
            return;
        };
        match leg {
            Leg::Browser => a.browser = false,
            Leg::Phone => a.phone = None,
        }
        if let Err(error) = &result
            && (a.browser || a.phone.is_some())
        {
            drop(attempt);
            if leg == Leg::Phone {
                let error = error.clone();
                self.update_status(|status| status.login_phone_error = Some(error));
            }
            return;
        }
        let ended = attempt.take();
        drop(attempt);
        if let Some(ended) = ended {
            let _ = ended.cancel.send(true);
        }
        self.publish_login(None, result.err());
    }

    /// Starts a browser sign-in that adds an account (or renews a saved one) and
    /// returns its operation ID. A second call while the browser leg is pending
    /// returns the same ID; while a phone leg runs, the browser joins its attempt.
    pub async fn begin_login(self: &Arc<Self>) -> LauncherResult<String> {
        let client_id = self.client_id()?;
        self.refuse_while_launching()?;
        if let Some(attempt) = lock(&self.attempt).as_ref()
            && attempt.browser
        {
            return Ok(attempt.operation_id.clone());
        }
        let server = LoopbackServer::bind()
            .await?
            .with_language(self.host.language());
        let pkce = Pkce::generate()?;
        let state = pkce::new_state()?;
        let redirect_uri = server.redirect_uri();
        let mut url = Url::parse(&self.http.endpoints.authorize)
            .map_err(|_| LauncherError::internal("The sign-in address isn’t valid."))?;
        url.query_pairs_mut()
            .append_pair("client_id", client_id.as_str())
            .append_pair("response_type", "code")
            .append_pair("redirect_uri", &redirect_uri)
            .append_pair("response_mode", "query")
            .append_pair("scope", contract::SCOPES)
            .append_pair("state", state.expose())
            .append_pair("code_challenge", &pkce.challenge)
            .append_pair("code_challenge_method", "S256")
            .append_pair("prompt", "select_account");

        let Some((operation_id, generation, cancel_rx)) = self.join_attempt(Leg::Browser, None)
        else {
            return lock(&self.attempt)
                .as_ref()
                .map(|a| a.operation_id.clone())
                .ok_or_else(superseded);
        };
        if let Err(error) = (self.opener)(url.as_str()) {
            self.leg_done(&operation_id, Leg::Browser, Err(error.clone()));
            return Err(error);
        }

        let this = Arc::clone(self);
        let op = operation_id.clone();
        // The loopback listener belongs to the current runtime; finish there.
        tokio::spawn(async move {
            let result = this
                .complete_login(
                    server,
                    pkce,
                    state,
                    redirect_uri,
                    cancel_rx,
                    client_id,
                    generation,
                )
                .await;
            this.leg_done(&op, Leg::Browser, result);
        });
        Ok(operation_id)
    }

    /// Starts a sign-in from another device: asks Microsoft for a code and
    /// polls until the player has signed in with it. A second call while the code
    /// is pending returns the same code; while a browser leg runs, this joins its
    /// attempt. Only a press in the launcher's own window calls this.
    pub async fn begin_phone_login(self: &Arc<Self>) -> LauncherResult<PhoneLogin> {
        let client_id = self.client_id()?;
        self.refuse_while_launching()?;
        if let Some(phone) = lock(&self.attempt).as_ref().and_then(|a| a.phone.clone()) {
            return Ok(phone);
        }
        let code = match device::request(&self.http, client_id.as_str()).await {
            Ok(code) => code,
            Err(error) => {
                if lock(&self.attempt).is_none() {
                    self.publish_login(None, Some(error.clone()));
                }
                return Err(error);
            }
        };
        let expires_at = Utc::now()
            + chrono::Duration::from_std(code.expires_in).unwrap_or(chrono::Duration::zero());
        let qr_target = code.qr_target();
        let qr = qr_target.as_deref().and_then(super::qr::encode);
        let make = |operation_id: &str| PhoneLogin {
            operation_id: operation_id.to_owned(),
            user_code: code.user_code.clone(),
            verification_uri: code.verification_uri.clone(),
            qr_target: qr_target.clone(),
            qr: qr.clone(),
            expires_at,
        };
        let Some((operation_id, generation, cancel_rx)) =
            self.join_attempt(Leg::Phone, Some(&make))
        else {
            // A concurrent call won; its code stands and this one lapses unused.
            return lock(&self.attempt)
                .as_ref()
                .and_then(|a| a.phone.clone())
                .ok_or_else(superseded);
        };
        let shown = make(&operation_id);
        let this = Arc::clone(self);
        tokio::spawn(async move {
            let result = this
                .complete_phone_login(code, cancel_rx, client_id, generation)
                .await;
            this.leg_done(&operation_id, Leg::Phone, result);
        });
        Ok(shown)
    }

    async fn complete_phone_login(
        &self,
        code: device::DeviceCode,
        cancel: watch::Receiver<bool>,
        client_id: ClientId,
        generation: u64,
    ) -> LauncherResult<()> {
        let tokens = device::poll(
            &self.http,
            client_id.as_str(),
            &code,
            cancel,
            self.device_unit,
        )
        .await?;
        let _transaction = self.transaction.lock().await;
        if self.login_generation.load(Ordering::SeqCst) != generation {
            return Err(superseded());
        }
        self.finish_sign_in(tokens, generation).await
    }

    /// The common end of both legs: Xbox, Minecraft, the access check and commit.
    async fn finish_sign_in(
        &self,
        tokens: super::protocol::MsaTokens,
        generation: u64,
    ) -> LauncherResult<()> {
        let Some(refresh_token) = tokens.refresh_token else {
            return Err(LauncherError::new(
                ErrorCode::AuthProtocolError,
                "Microsoft didn’t send the data needed to keep you signed in.",
            ));
        };
        let minecraft = match flow::minecraft_session(&self.http, &tokens.access_token).await {
            Ok(minecraft) => minecraft,
            Err(error) => {
                // No Xbox profile yet: the sign-in waits for it.
                if error.code == ErrorCode::ProfileSetupRequired {
                    self.hold_setup(generation, NickSetup::Xbox, refresh_token, None);
                }
                return Err(error);
            }
        };
        let profile = match flow::check_access(&self.http, &minecraft.access_token).await {
            Ok(profile) => profile,
            Err(error) => {
                // It owns Minecraft but has no nick yet: the nick window makes one.
                if error.code == ErrorCode::ProfileSetupRequired {
                    self.hold_setup(generation, NickSetup::Nick, refresh_token, Some(minecraft));
                }
                return Err(error);
            }
        };
        self.note_family(&profile, &minecraft.access_token).await;
        self.commit_session(
            &Ticket::Login(generation),
            Some(refresh_token),
            profile,
            minecraft,
        )
    }

    /// Keeps a sign-in that owns Minecraft but waits for a nick or an Xbox
    /// profile, while it is still the current sign-in.
    fn hold_setup(
        &self,
        login_generation: u64,
        kind: NickSetup,
        refresh_token: SecretString,
        minecraft: Option<MinecraftSession>,
    ) {
        let _commit = lock(&self.commit);
        if !self.current(&Ticket::Login(login_generation)) {
            return;
        }
        let generation = self.setup_generation.fetch_add(1, Ordering::SeqCst) + 1;
        *lock(&self.setup) = Some(Setup {
            generation,
            kind,
            refresh_token,
            minecraft,
        });
        self.update_status(|status| status.nick_setup = Some(kind));
    }

    /// Forgets the sign-in that waited for its nick.
    fn drop_setup(&self) {
        let _commit = lock(&self.commit);
        self.setup_generation.fetch_add(1, Ordering::SeqCst);
        if lock(&self.setup).take().is_some() {
            self.update_status(|status| status.nick_setup = None);
        }
    }

    /// What the last sign-in waits for, if anything.
    pub fn nick_setup(&self) -> Option<NickSetup> {
        lock(&self.setup).as_ref().map(|s| s.kind)
    }

    /// The Minecraft token of the sign-in waiting for its nick: the one
    /// it got while still valid with the skew margin, else a new one from its
    /// refresh token. Never the token of a saved account.
    pub async fn setup_token(&self, fresh: bool) -> LauncherResult<SecretString> {
        let cached = || {
            lock(&self.setup).as_ref().and_then(|s| {
                let minecraft = s.minecraft.as_ref()?;
                (s.kind == NickSetup::Nick
                    && minecraft.expires_at
                        - chrono::Duration::seconds(contract::EXPIRY_SKEW_SECONDS)
                        > Utc::now())
                .then(|| SecretString::new(minecraft.access_token.expose()))
            })
        };
        if !fresh && let Some(token) = cached() {
            return Ok(token);
        }
        let _transaction = self.transaction.lock().await;
        if !fresh && let Some(token) = cached() {
            return Ok(token);
        }
        let (generation, kind, refresh_token) = self.setup_parts()?;
        if kind != NickSetup::Nick {
            return Err(no_setup());
        }
        let (refresh_token, minecraft) = self.setup_session(generation, &refresh_token).await?;
        let token = SecretString::new(minecraft.access_token.expose());
        self.renew_setup(generation, NickSetup::Nick, refresh_token, Some(minecraft));
        Ok(token)
    }

    /// Checks the sign-in that waits for its nick or Xbox profile again:
    /// after its nick was made, or the player came back from xbox.com. With a
    /// Minecraft profile now it is saved as any sign-in; still without one it
    /// waits on (for its nick, once the Xbox profile is there).
    pub async fn recheck_setup(&self) -> LauncherResult<()> {
        let _transaction = self.transaction.lock().await;
        let (generation, kind, refresh_token) = self.setup_parts()?;
        let cached = (kind == NickSetup::Nick)
            .then(|| {
                lock(&self.setup).as_ref().and_then(|s| {
                    let m = s.minecraft.as_ref()?;
                    (m.expires_at - chrono::Duration::seconds(contract::EXPIRY_SKEW_SECONDS)
                        > Utc::now())
                    .then(|| MinecraftSession {
                        access_token: SecretString::new(m.access_token.expose()),
                        expires_at: m.expires_at,
                        xuid: m.xuid.clone(),
                    })
                })
            })
            .flatten();
        let (refresh_token, minecraft) = match cached {
            Some(minecraft) => (refresh_token, minecraft),
            None => match self.setup_session(generation, &refresh_token).await {
                Ok(got) => got,
                Err(error) => {
                    self.publish_setup_error(generation, &error);
                    return Err(error);
                }
            },
        };
        match flow::check_access(&self.http, &minecraft.access_token).await {
            Ok(profile) => {
                self.note_family(&profile, &minecraft.access_token).await;
                self.commit_session(
                    &Ticket::Setup(generation),
                    Some(refresh_token),
                    profile,
                    minecraft,
                )?;
                self.publish_login(None, None);
                Ok(())
            }
            Err(error) => {
                if error.code == ErrorCode::ProfileSetupRequired {
                    self.renew_setup(generation, NickSetup::Nick, refresh_token, Some(minecraft));
                }
                self.publish_setup_error(generation, &error);
                Err(error)
            }
        }
    }

    fn setup_parts(&self) -> LauncherResult<(u64, NickSetup, SecretString)> {
        lock(&self.setup)
            .as_ref()
            .map(|s| {
                (
                    s.generation,
                    s.kind,
                    SecretString::new(s.refresh_token.expose()),
                )
            })
            .ok_or_else(no_setup)
    }

    /// A new Minecraft session for the waiting sign-in from its refresh token.
    /// Still without an Xbox profile, it keeps waiting for one.
    async fn setup_session(
        &self,
        generation: u64,
        refresh_token: &SecretString,
    ) -> LauncherResult<(SecretString, MinecraftSession)> {
        let client_id = self.client_id()?;
        let tokens = flow::refresh(
            &self.http,
            client_id.as_str(),
            refresh_token,
            contract::SCOPES,
        )
        .await?;
        let refresh_token = tokens
            .refresh_token
            .unwrap_or_else(|| SecretString::new(refresh_token.expose()));
        match flow::minecraft_session(&self.http, &tokens.access_token).await {
            Ok(minecraft) => Ok((refresh_token, minecraft)),
            Err(error) => {
                if error.code == ErrorCode::ProfileSetupRequired {
                    self.renew_setup(generation, NickSetup::Xbox, refresh_token, None);
                }
                Err(error)
            }
        }
    }

    /// Keeps what a recheck learnt, while the same sign-in still waits.
    fn renew_setup(
        &self,
        generation: u64,
        kind: NickSetup,
        refresh_token: SecretString,
        minecraft: Option<MinecraftSession>,
    ) {
        let _commit = lock(&self.commit);
        let mut setup = lock(&self.setup);
        let Some(held) = setup.as_mut().filter(|s| s.generation == generation) else {
            return;
        };
        held.kind = kind;
        held.refresh_token = refresh_token;
        held.minecraft = minecraft;
        drop(setup);
        self.update_status(|status| status.nick_setup = Some(kind));
    }

    /// The waiting sign-in's error, as the sign-in's own, while it still waits.
    fn publish_setup_error(&self, generation: u64, error: &LauncherError) {
        if !self.current(&Ticket::Setup(generation)) || lock(&self.attempt).is_some() {
            return;
        }
        let error = error.clone();
        self.update_status(|status| {
            status.login_state = state_for_error(error.code);
            status.login_error = Some(error);
        });
    }

    /// A saved account's nick changed: its name is kept and shown at once.
    pub fn renamed(&self, profile_id: &str, name: &str) -> LauncherResult<()> {
        let _commit = lock(&self.commit);
        let profile = {
            let mut sessions = lock(&self.sessions);
            let session = sessions.get_mut(profile_id).ok_or_else(sign_in_to_play)?;
            session.profile.name = name.to_owned();
            session.profile.clone()
        };
        let id = profile_id.to_owned();
        let new_name = name.to_owned();
        self.host.update_accounts_file(Box::new(move |file| {
            if let Some(record) = file.accounts.iter_mut().find(|a| a.profile_id == id) {
                record.profile_name = new_name;
            }
        }))?;
        self.publish_account(&profile, AccountState::VerifiedAccess, None);
        Ok(())
    }

    #[allow(clippy::too_many_arguments)]
    async fn complete_login(
        &self,
        server: LoopbackServer,
        pkce: Pkce,
        state: SecretString,
        redirect_uri: String,
        cancel: watch::Receiver<bool>,
        client_id: ClientId,
        generation: u64,
    ) -> LauncherResult<()> {
        let callback = server.wait(&state, self.login_timeout, cancel).await?;
        self.host.bring_to_front();
        let code = match callback {
            Callback::Code(code) => code,
            Callback::ProviderError(error) if error == "access_denied" => {
                return Err(LauncherError::new(
                    ErrorCode::AuthCancelled,
                    "Sign-in was declined in the browser.",
                ));
            }
            Callback::ProviderError(error) => {
                return Err(LauncherError::new(
                    ErrorCode::AuthForbidden,
                    "Microsoft didn’t finish signing you in.",
                )
                .with_detail("oauthError", error));
            }
        };
        let _transaction = self.transaction.lock().await;
        if self.login_generation.load(Ordering::SeqCst) != generation {
            return Err(superseded());
        }
        let tokens = flow::exchange_code(
            &self.http,
            client_id.as_str(),
            &code,
            &redirect_uri,
            &pkce.verifier,
            contract::SCOPES,
        )
        .await?;
        self.finish_sign_in(tokens, generation).await
    }

    /// Stores the session if `ticket` is still current. Holds `commit` across the
    /// generation check and the vault write.
    fn commit_session(
        &self,
        ticket: &Ticket,
        refresh_token: Option<SecretString>,
        profile: Profile,
        minecraft: MinecraftSession,
    ) -> LauncherResult<()> {
        let _commit = lock(&self.commit);
        if !self.current(ticket) {
            return Err(superseded());
        }
        if let Ticket::Account(id, _) = ticket
            && *id != profile.id
        {
            return Err(LauncherError::new(
                ErrorCode::AuthProtocolError,
                "The account sent back a different Minecraft profile.",
            ));
        }
        let key = vault_key(&profile.id);
        if let Some(refresh_token) = &refresh_token {
            match self.store.put(&key, refresh_token) {
                Ok(()) => self.held.delete(&key)?,
                Err(error)
                    if error.code == ErrorCode::SecretStoreUnavailable
                        && self.store.persistent() =>
                {
                    // Session-only for this account: its secret stays in memory and
                    // its saved record goes, since a restart could not restore it.
                    // The other accounts keep their vault entries and records.
                    self.held.put(&key, refresh_token)?;
                }
                Err(error) => return Err(error),
            }
        }
        let persistent = self.store.persistent() && self.held.get(&key)?.is_none();
        let record = AccountRecord {
            profile_id: profile.id.clone(),
            profile_name: profile.name.clone(),
            vault_key: key.clone(),
        };
        let first = self.host.accounts_file().default_profile.is_none();
        self.host.update_accounts_file(Box::new(move |file| {
            if persistent {
                match file
                    .accounts
                    .iter_mut()
                    .find(|a| a.profile_id == record.profile_id)
                {
                    Some(existing) => *existing = record.clone(),
                    None => file.accounts.push(record.clone()),
                }
            } else {
                file.accounts.retain(|a| a.profile_id != record.profile_id);
            }
            // Signed in again: an earlier failed removal must not erase it on restore.
            file.pending_sign_outs
                .retain(|a| a.profile_id != record.profile_id);
            if first {
                file.default_profile = Some(ProfileRef::Microsoft {
                    id: record.profile_id,
                });
            }
        }))?;
        self.update_status(|status| {
            status
                .pending_sign_outs
                .retain(|a| a.profile_id != profile.id);
        });
        if let Ticket::Login(_) = ticket {
            // One sign-in adds one account: once it is saved, the other leg of this
            // attempt, finishing late, is superseded. A failed save leaves it running.
            self.login_generation.fetch_add(1, Ordering::SeqCst);
        }
        if let Ticket::Setup(_) = ticket {
            // The sign-in that waited for its nick is saved now.
            *lock(&self.setup) = None;
            self.setup_generation.fetch_add(1, Ordering::SeqCst);
            self.update_status(|status| status.nick_setup = None);
        }
        lock(&self.sessions).insert(
            profile.id.clone(),
            Session {
                profile: profile.clone(),
                vault_key: key,
                minecraft,
            },
        );
        self.publish_account(&profile, AccountState::VerifiedAccess, None);
        Ok(())
    }

    /// Cancels the pending attempt, both legs. Late callbacks then find no listener
    /// and polling stops.
    pub fn cancel_login(&self, operation_id: &str) -> LauncherResult<()> {
        let attempt = lock(&self.attempt).take();
        match attempt {
            Some(attempt) if attempt.operation_id == operation_id => {
                self.login_generation.fetch_add(1, Ordering::SeqCst);
                let _ = attempt.cancel.send(true);
                self.publish_login(
                    None,
                    Some(LauncherError::new(
                        ErrorCode::AuthCancelled,
                        "Sign-in was cancelled.",
                    )),
                );
                Ok(())
            }
            other => {
                *lock(&self.attempt) = other;
                Err(LauncherError::new(
                    ErrorCode::OperationNotFound,
                    "There’s no sign-in with that identifier.",
                ))
            }
        }
    }

    /// Restores saved accounts at startup: finishes pending sign-outs first, then
    /// refreshes and re-verifies each account. Network failures keep the account.
    pub async fn restore(&self) {
        let file = self.host.accounts_file();
        for record in file.pending_sign_outs.clone() {
            let _ = self.complete_sign_out(&record.profile_id, Some(record.clone()));
        }
        if let Err(error) = self.client_id() {
            for record in &file.accounts {
                self.publish_account(
                    &Profile {
                        id: record.profile_id.clone(),
                        name: record.profile_name.clone(),
                    },
                    AccountState::ReauthRequired,
                    Some(error.clone()),
                );
            }
            return;
        }
        let _transaction = self.transaction.lock().await;
        let file = self.host.accounts_file();
        for record in &file.accounts {
            // Removed by the player while an earlier account was being checked.
            let listed = self
                .host
                .accounts_file()
                .accounts
                .iter()
                .any(|a| a.profile_id == record.profile_id);
            if !listed {
                continue;
            }
            let fresh = lock(&self.sessions)
                .get(&record.profile_id)
                .is_some_and(|s| {
                    s.minecraft.expires_at
                        - chrono::Duration::seconds(contract::EXPIRY_SKEW_SECONDS)
                        > Utc::now()
                });
            if fresh {
                continue;
            }
            let generation = self.generation(&record.profile_id);
            let profile = Profile {
                id: record.profile_id.clone(),
                name: record.profile_name.clone(),
            };
            self.publish_account(&profile, AccountState::Refreshing, None);
            let ticket = Ticket::Account(record.profile_id.clone(), generation);
            if let Err(error) = self.refresh_locked(&ticket, &record.vault_key).await
                && self.current(&ticket)
            {
                self.publish_account(&profile, state_for_error(error.code), Some(error));
            }
        }
    }

    /// Full refresh chain; the caller holds `transaction`.
    async fn refresh_locked(&self, ticket: &Ticket, vault_key: &str) -> LauncherResult<()> {
        let client_id = self.client_id()?;
        let refresh_token = self.secret(vault_key)?.ok_or_else(|| {
            LauncherError::new(
                ErrorCode::AuthReauthRequired,
                "Couldn’t find a saved sign-in. Please sign in again.",
            )
        })?;
        let tokens = match flow::refresh(
            &self.http,
            client_id.as_str(),
            &refresh_token,
            contract::SCOPES,
        )
        .await
        {
            Ok(tokens) => tokens,
            Err(error) if error.code == ErrorCode::AuthReauthRequired => {
                // Confirmed revocation or invalid grant: clear the saved login.
                self.forget_revoked(ticket, vault_key);
                return Err(error);
            }
            Err(error) => return Err(error),
        };
        let minecraft = flow::minecraft_session(&self.http, &tokens.access_token).await?;
        let profile = flow::check_access(&self.http, &minecraft.access_token).await?;
        self.note_family(&profile, &minecraft.access_token).await;
        // Persist a rotated refresh token before the old one is discarded; when the
        // response does not rotate it, the existing vault entry stays.
        self.commit_session(ticket, tokens.refresh_token, profile, minecraft)
    }

    /// Forgets a revoked login; the account stays listed so it can sign in again.
    fn forget_revoked(&self, ticket: &Ticket, vault_key: &str) {
        let _commit = lock(&self.commit);
        let Ticket::Account(id, _) = ticket else {
            return;
        };
        if !self.current(ticket) {
            return;
        }
        if self.delete_secret(vault_key).is_ok() {
            let id = id.clone();
            let _ = self.host.update_accounts_file(Box::new(move |file| {
                file.accounts.retain(|a| a.profile_id != id);
            }));
        }
        lock(&self.sessions).remove(id);
    }

    /// Re-verifies current access of one account for one launch attempt (doc 03
    /// "Timing and refresh"). Uses the cached Minecraft token only while it is
    /// valid with a skew margin, and always asks for fresh entitlements and profile.
    /// Without a connection, an account that proved it owns Minecraft when it was
    /// signed in still starts, offline ([`Self::offline_authorization`]).
    pub async fn verify_for_launch(&self, profile_id: &str) -> LauncherResult<LaunchAuthorization> {
        let client_id = self.client_id()?;
        match self.verify_online(profile_id, &client_id).await {
            Err(error) if error.code == ErrorCode::NetworkError => self
                .offline_authorization(profile_id, &client_id)
                .ok_or(error),
            other => other,
        }
    }

    /// The Minecraft token of one saved account for Minecraft's friends
    /// service, never for a launch: the cached token while it is valid
    /// with the skew margin, else one refresh. `fresh` refreshes even a valid
    /// one, after the service refused it. Entitlements are not asked: the
    /// friends service answers for the account itself.
    pub async fn services_token(
        &self,
        profile_id: &str,
        fresh: bool,
    ) -> LauncherResult<SecretString> {
        let cached = || {
            lock(&self.sessions).get(profile_id).and_then(|s| {
                (s.minecraft.expires_at - chrono::Duration::seconds(contract::EXPIRY_SKEW_SECONDS)
                    > Utc::now())
                .then(|| SecretString::new(s.minecraft.access_token.expose()))
            })
        };
        if !fresh && let Some(token) = cached() {
            return Ok(token);
        }
        let _transaction = self.transaction.lock().await;
        // Another request may have refreshed it while this one waited.
        if !fresh && let Some(token) = cached() {
            return Ok(token);
        }
        let ticket = Ticket::Account(profile_id.to_owned(), self.generation(profile_id));
        let vault_key = lock(&self.sessions)
            .get(profile_id)
            .map(|s| s.vault_key.clone())
            .or_else(|| {
                self.host
                    .accounts_file()
                    .accounts
                    .into_iter()
                    .find(|a| a.profile_id == profile_id)
                    .map(|a| a.vault_key)
            })
            .ok_or_else(sign_in_to_play)?;
        self.refresh_locked(&ticket, &vault_key).await?;
        lock(&self.sessions)
            .get(profile_id)
            .map(|s| SecretString::new(s.minecraft.access_token.expose()))
            .ok_or_else(superseded)
    }

    /// Offline play: a saved account starts without the online check
    /// while the sign-in and Minecraft services cannot be reached. It was
    /// checked for a Minecraft licence when it was signed in; the game gets the
    /// last Minecraft token of this run, which may have expired, or a placeholder.
    /// Single-player works; multiplayer and Realms need the connection.
    fn offline_authorization(
        &self,
        profile_id: &str,
        client_id: &crate::auth::client_id::ClientId,
    ) -> Option<LaunchAuthorization> {
        let record = self
            .host
            .accounts_file()
            .accounts
            .into_iter()
            .find(|a| a.profile_id == profile_id)?;
        let sessions = lock(&self.sessions);
        let session = sessions.get(profile_id);
        Some(LaunchAuthorization {
            profile: session.map_or_else(
                || Profile {
                    id: record.profile_id.clone(),
                    name: record.profile_name.clone(),
                },
                |s| s.profile.clone(),
            ),
            access_token: SecretString::new(
                session.map_or(OFFLINE_TOKEN, |s| s.minecraft.access_token.expose()),
            ),
            xuid: session.and_then(|s| s.minecraft.xuid.clone()),
            client_id: client_id.as_str().to_owned(),
            offline: true,
        })
    }

    async fn verify_online(
        &self,
        profile_id: &str,
        client_id: &crate::auth::client_id::ClientId,
    ) -> LauncherResult<LaunchAuthorization> {
        let _transaction = self.transaction.lock().await;
        let ticket = Ticket::Account(profile_id.to_owned(), self.generation(profile_id));
        // A saved account whose restore failed (for example offline) refreshes now.
        let vault_key = lock(&self.sessions)
            .get(profile_id)
            .map(|s| s.vault_key.clone())
            .or_else(|| {
                self.host
                    .accounts_file()
                    .accounts
                    .into_iter()
                    .find(|a| a.profile_id == profile_id)
                    .map(|a| a.vault_key)
            })
            .ok_or_else(sign_in_to_play)?;
        let token_valid = |expires_at: DateTime<Utc>| {
            expires_at - chrono::Duration::seconds(contract::EXPIRY_SKEW_SECONDS) > Utc::now()
        };
        let cached = lock(&self.sessions).get(profile_id).and_then(|s| {
            token_valid(s.minecraft.expires_at)
                .then(|| SecretString::new(s.minecraft.access_token.expose()))
        });
        let fail = |e: LauncherError| {
            self.publish_account_error(profile_id, &e);
            e
        };
        match cached {
            None => self
                .refresh_locked(&ticket, &vault_key)
                .await
                .map_err(fail)?,
            Some(token) => match flow::check_access(&self.http, &token).await {
                Ok(profile) => {
                    let _commit = lock(&self.commit);
                    if !self.current(&ticket) {
                        return Err(superseded());
                    }
                    if let Some(session) = lock(&self.sessions).get_mut(profile_id) {
                        session.profile = profile.clone();
                    }
                    self.publish_account(&profile, AccountState::VerifiedAccess, None);
                }
                // An expired or revoked Minecraft token: refresh once, then retry.
                Err(error) if error.code == ErrorCode::AuthReauthRequired => {
                    self.refresh_locked(&ticket, &vault_key)
                        .await
                        .map_err(fail)?;
                }
                Err(error) => return Err(fail(error)),
            },
        }
        let sessions = lock(&self.sessions);
        let session = sessions.get(profile_id).ok_or_else(superseded)?;
        Ok(LaunchAuthorization {
            profile: session.profile.clone(),
            access_token: SecretString::new(session.minecraft.access_token.expose()),
            xuid: session.minecraft.xuid.clone(),
            client_id: client_id.as_str().to_owned(),
            offline: false,
        })
    }

    /// Local sign-out of one account, or a retry of a pending one. Refused while a
    /// launch or game owns the accounts.
    pub async fn sign_out(&self, profile_id: &str) -> LauncherResult<()> {
        if self.host.launch_owns_account() {
            return Err(LauncherError::new(
                ErrorCode::AppBusy,
                "You can’t sign out while a game is starting or running.",
            ));
        }
        // Invalidate pending work first so no late result can repopulate the vault.
        *lock(&self.generations)
            .entry(profile_id.to_owned())
            .or_default() += 1;
        let file = self.host.accounts_file();
        let record = file
            .accounts
            .iter()
            .chain(&file.pending_sign_outs)
            .find(|a| a.profile_id == profile_id)
            .cloned()
            .or_else(|| {
                lock(&self.sessions).get(profile_id).map(|s| AccountRecord {
                    profile_id: s.profile.id.clone(),
                    profile_name: s.profile.name.clone(),
                    vault_key: s.vault_key.clone(),
                })
            });
        self.complete_sign_out(profile_id, record)
    }

    fn complete_sign_out(
        &self,
        profile_id: &str,
        record: Option<AccountRecord>,
    ) -> LauncherResult<()> {
        let _commit = lock(&self.commit);
        lock(&self.sessions).remove(profile_id);
        let forget = |status: &mut AuthStatus| {
            status.accounts.retain(|a| a.profile_id != profile_id);
            status
                .pending_sign_outs
                .retain(|a| a.profile_id != profile_id);
        };
        let id = profile_id.to_owned();
        let Some(record) = record else {
            let _ = self.host.update_accounts_file(Box::new(move |file| {
                file.remove(&ProfileRef::Microsoft { id });
            }));
            self.update_status(forget);
            return Ok(());
        };
        match self.delete_secret(&record.vault_key) {
            Ok(()) => {
                self.host.update_accounts_file(Box::new(move |file| {
                    file.remove(&ProfileRef::Microsoft { id: id.clone() });
                    file.pending_sign_outs.retain(|a| a.profile_id != id);
                }))?;
                self.update_status(forget);
                Ok(())
            }
            Err(error) => {
                // Keep a non-secret marker so restart retries deletion and never
                // restores the credential.
                let pending = record.clone();
                let _ = self.host.update_accounts_file(Box::new(move |file| {
                    file.remove(&ProfileRef::Microsoft { id: id.clone() });
                    if !file.pending_sign_outs.iter().any(|a| a.profile_id == id) {
                        file.pending_sign_outs.push(pending);
                    }
                }));
                self.update_status(|status| {
                    forget(status);
                    status.pending_sign_outs.push(PendingSignOut {
                        profile_id: record.profile_id.clone(),
                        profile_name: record.profile_name.clone(),
                    });
                    status.login_error = Some(error.clone());
                    status.login_state = AccountState::SignOutPending;
                });
                Err(error)
            }
        }
    }
}

#[cfg(test)]
mod tests;
