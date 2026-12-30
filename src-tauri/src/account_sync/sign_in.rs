//! Connecting the player's cloud for the worlds: a browser sign-in of
//! its own that asks only for the launcher's folder there, so it may be
//! another account than the game's.
//!
//! - OneDrive: the launcher's Microsoft app (the game's client ID), scopes
//!   [`contract::ONEDRIVE_SCOPES`].
//! - Google Drive: the launcher's Google Desktop app ([`google_app`], compiled
//!   in from `LAUNCHER_GOOGLE_CLIENT_ID` and `LAUNCHER_GOOGLE_CLIENT_SECRET`),
//!   scope [`contract::GOOGLE_DRIVE_SCOPES`]. Google gives a Desktop app's
//!   secret to every copy of it and does not treat it as one; PKCE guards the
//!   code.
//!
//! The refresh token stays in this device's vault under the provider's
//! and launcher account's [`vault_key`], the access token only in memory; neither ever reaches the
//! sync service.

use std::sync::{Arc, Mutex};
use std::time::Duration;

use chrono::{DateTime, Utc};
use tokio::sync::watch;
use url::Url;

use super::cloud::{Access, Provider};
use super::worlds::CloudProblem;
use crate::auth::contract;
use crate::auth::http::AuthHttp;
use crate::auth::loopback::{Callback, LoopbackServer};
use crate::auth::pkce::{self, Pkce};
use crate::auth::protocol::{self, MsaTokens};
use crate::auth::vault::SecretStore;
use crate::error::{ErrorCode, LauncherError, LauncherResult};
use crate::secrets::SecretString;

type Boxed<'a, T> = std::pin::Pin<Box<dyn std::future::Future<Output = T> + Send + 'a>>;

const GOOGLE_CLIENT_ID: Option<&str> = option_env!("LAUNCHER_GOOGLE_CLIENT_ID");
const GOOGLE_CLIENT_SECRET: Option<&str> = option_env!("LAUNCHER_GOOGLE_CLIENT_SECRET");

/// The vault entry of a cloud's refresh token for one launcher account: a
/// launcher with another data folder and another account has its own.
pub fn vault_key(provider: Provider, account: &str) -> String {
    format!("{}:{account}", old_vault_key(provider))
}

/// Up to 1.2.8 a cloud's sign-in lay here, one for every data folder of the
/// system user; [`CloudSignIn::adopt_old`] moves it.
pub fn old_vault_key(provider: Provider) -> &'static str {
    match provider {
        Provider::OneDrive => "cloud-refresh:onedrive",
        Provider::Google => "cloud-refresh:google",
    }
}

/// The launcher's app at a cloud's sign-in.
pub struct App {
    client_id: String,
    /// Google's Desktop apps have one; Microsoft's public client has none.
    secret: Option<SecretString>,
}

impl App {
    pub fn onedrive(client_id: &crate::auth::client_id::ClientId) -> Self {
        Self {
            client_id: client_id.as_str().to_owned(),
            secret: None,
        }
    }

    /// Google's Desktop app from its two values, when both look like Google's.
    pub fn google(client_id: &str, secret: &str) -> Option<Self> {
        let (id, secret) = (client_id.trim(), secret.trim());
        let (number, rest) = id
            .strip_suffix(".apps.googleusercontent.com")?
            .split_once('-')?;
        let id_ok = (1..=30).contains(&number.len())
            && number.bytes().all(|b| b.is_ascii_digit())
            && (1..=64).contains(&rest.len())
            && rest
                .bytes()
                .all(|b| b.is_ascii_lowercase() || b.is_ascii_digit());
        let secret_ok = (8..=128).contains(&secret.len())
            && secret
                .bytes()
                .all(|b| b.is_ascii_alphanumeric() || b == b'-' || b == b'_');
        (id_ok && secret_ok).then(|| Self {
            client_id: id.to_owned(),
            secret: Some(SecretString::new(secret)),
        })
    }
}

/// Google's app compiled into this build, when both values are there and sound.
pub fn google_app() -> Option<App> {
    App::google(GOOGLE_CLIENT_ID?, GOOGLE_CLIENT_SECRET?)
}

pub struct CloudSignIn {
    provider: Provider,
    http: AuthHttp,
    app: Option<App>,
    store: Arc<dyn SecretStore>,
    /// The launcher account whose sign-in this is.
    owner: Mutex<Option<String>>,
    /// The access token and when it ends.
    access: Mutex<Option<(SecretString, DateTime<Utc>)>>,
    /// One renewal at a time, so a rotated refresh token is never lost.
    renewing: tokio::sync::Mutex<()>,
    timeout: Duration,
}

fn lock<T>(mutex: &Mutex<T>) -> std::sync::MutexGuard<'_, T> {
    mutex
        .lock()
        .unwrap_or_else(std::sync::PoisonError::into_inner)
}

impl CloudSignIn {
    pub fn new(
        provider: Provider,
        http: AuthHttp,
        app: Option<App>,
        store: Arc<dyn SecretStore>,
    ) -> Self {
        Self {
            provider,
            http,
            app,
            store,
            owner: Mutex::new(None),
            access: Mutex::new(None),
            renewing: tokio::sync::Mutex::new(()),
            timeout: Duration::from_secs(contract::LOGIN_TIMEOUT_SECONDS),
        }
    }

    #[cfg(test)]
    fn with_timeout(mut self, timeout: Duration) -> Self {
        self.timeout = timeout;
        self
    }

    pub fn provider(&self) -> Provider {
        self.provider
    }

    /// The vault entry of the launcher account this works for, if any.
    fn key(&self) -> Option<String> {
        let owner = lock(&self.owner);
        owner.as_deref().map(|id| vault_key(self.provider, id))
    }

    /// Works for this launcher account from now on.
    pub fn belong_to(&self, account: Option<&str>) {
        let mut owner = lock(&self.owner);
        if owner.as_deref() != account {
            *owner = account.map(str::to_owned);
            *lock(&self.access) = None;
        }
    }

    /// Takes the sign-in an older launcher kept, when this account has none.
    pub fn adopt_old(&self) {
        let old = old_vault_key(self.provider);
        if let Some(key) = self.key()
            && matches!(self.store.get(&key), Ok(None))
            && let Ok(Some(token)) = self.store.get(old)
            && self.store.put(&key, &token).is_ok()
        {
            let _ = self.store.delete(old);
        }
    }

    fn scopes(&self) -> &'static str {
        match self.provider {
            Provider::OneDrive => contract::ONEDRIVE_SCOPES,
            Provider::Google => contract::GOOGLE_DRIVE_SCOPES,
        }
    }

    fn token_url(&self) -> &str {
        match self.provider {
            Provider::OneDrive => &self.http.endpoints.token,
            Provider::Google => &self.http.endpoints.google_token,
        }
    }

    fn app(&self) -> LauncherResult<&App> {
        self.app.as_ref().ok_or_else(|| {
            LauncherError::new(
                ErrorCode::AuthNotConfigured,
                "This build of the launcher can’t connect to this cloud service.",
            )
        })
    }

    /// Whether this device keeps a sign-in to this cloud.
    pub fn connected(&self) -> bool {
        self.key()
            .is_some_and(|key| matches!(self.store.get(&key), Ok(Some(_))))
    }

    /// The authorization page, with this attempt's redirect, state and challenge.
    fn authorize_url(
        &self,
        app: &App,
        redirect_uri: &str,
        state: &SecretString,
        pkce: &Pkce,
    ) -> LauncherResult<Url> {
        let page = match self.provider {
            Provider::OneDrive => &self.http.endpoints.authorize,
            Provider::Google => &self.http.endpoints.google_authorize,
        };
        let mut url = Url::parse(page)
            .map_err(|_| LauncherError::internal("The sign-in address isn’t valid."))?;
        {
            let mut query = url.query_pairs_mut();
            query
                .append_pair("client_id", &app.client_id)
                .append_pair("response_type", "code")
                .append_pair("redirect_uri", redirect_uri)
                .append_pair("scope", self.scopes())
                .append_pair("state", state.expose())
                .append_pair("code_challenge", &pkce.challenge)
                .append_pair("code_challenge_method", "S256");
            match self.provider {
                Provider::OneDrive => {
                    query
                        .append_pair("response_mode", "query")
                        .append_pair("prompt", "select_account");
                }
                // Offline access and a fresh consent: Google sends a refresh
                // token only then.
                Provider::Google => {
                    query
                        .append_pair("access_type", "offline")
                        .append_pair("prompt", "select_account consent");
                }
            }
        }
        Ok(url)
    }

    /// The form of a code exchange or a renewal; Google's takes the app's
    /// secret and no scope.
    fn form(&self, app: &App, grant: Vec<(&'static str, String)>) -> Vec<(&'static str, String)> {
        let mut form = vec![("client_id", app.client_id.clone())];
        form.extend(grant);
        match (&app.secret, self.provider) {
            (Some(secret), Provider::Google) => {
                form.push(("client_secret", secret.expose().to_owned()));
            }
            _ => form.push(("scope", self.scopes().to_owned())),
        }
        form
    }

    async fn tokens(&self, form: &[(&str, String)]) -> LauncherResult<MsaTokens> {
        let response = self.http.post_form(self.token_url(), form).await?;
        if response.is_success() {
            protocol::parse_msa_tokens(&response.body)
        } else {
            Err(protocol::classify_msa_error(
                response.status,
                &response.body,
            ))
        }
    }

    /// Signs in to the cloud in the browser `open` shows, and keeps the sign-in.
    pub async fn connect(
        &self,
        open: &(dyn Fn(&str) -> LauncherResult<()> + Send + Sync),
        cancel: watch::Receiver<bool>,
    ) -> LauncherResult<()> {
        self.connect_with_language(open, cancel, "").await
    }

    /// Signs in to the cloud in the browser `open` shows, rendering the
    /// localhost completion page in `language` when provided.
    pub async fn connect_with_language(
        &self,
        open: &(dyn Fn(&str) -> LauncherResult<()> + Send + Sync),
        cancel: watch::Receiver<bool>,
        language: &str,
    ) -> LauncherResult<()> {
        let app = self.app()?;
        let server = LoopbackServer::bind().await?.with_language(language);
        let pkce = Pkce::generate()?;
        let state = pkce::new_state()?;
        let redirect_uri = server.redirect_uri();
        let url = self.authorize_url(app, &redirect_uri, &state, &pkce)?;
        open(url.as_str())?;
        let code = match server.wait(&state, self.timeout, cancel.clone()).await? {
            Callback::Code(code) => code,
            Callback::ProviderError(error) if error == "access_denied" => {
                return Err(LauncherError::new(
                    ErrorCode::AuthCancelled,
                    "Couldn’t connect the cloud: the sign-in was declined.",
                ));
            }
            Callback::ProviderError(error) => {
                return Err(LauncherError::new(
                    ErrorCode::AuthForbidden,
                    "The cloud didn’t finish signing you in.",
                )
                .with_detail("oauthError", error));
            }
        };
        let form = self.form(
            app,
            vec![
                ("grant_type", "authorization_code".to_owned()),
                ("code", code.expose().to_owned()),
                ("redirect_uri", redirect_uri.clone()),
                ("code_verifier", pkce.verifier.expose().to_owned()),
            ],
        );
        let tokens = self.tokens(&form).await?;
        let refresh = tokens.refresh_token.ok_or_else(|| {
            LauncherError::new(
                ErrorCode::AuthProtocolError,
                "The sign-in service sent a reply the launcher doesn’t understand.",
            )
            .with_detail("step", "cloud_token")
        })?;
        let _renewing = self.renewing.lock().await;
        // Cancelled, or replaced by a newer sign-in, while the code was
        // traded: this one never takes the newer one's place.
        if *cancel.borrow() {
            return Err(LauncherError::new(
                ErrorCode::AuthCancelled,
                "Sign-in was cancelled.",
            ));
        }
        let key = self.key().ok_or_else(|| {
            LauncherError::new(ErrorCode::AuthCancelled, "Sign-in was cancelled.")
        })?;
        self.store.put(&key, &refresh)?;
        *lock(&self.access) = Some((tokens.access_token, tokens.expires_at));
        Ok(())
    }

    /// Forgets this device's sign-in to the cloud; what is there stays.
    pub fn disconnect(&self) -> LauncherResult<()> {
        *lock(&self.access) = None;
        match self.key() {
            Some(key) => self.store.delete(&key),
            None => Ok(()),
        }
    }

    async fn renew(&self) -> Result<SecretString, CloudProblem> {
        let app = self.app().map_err(|_| CloudProblem::SignedOut)?;
        let key = self.key().ok_or(CloudProblem::SignedOut)?;
        let refresh = self
            .store
            .get(&key)
            .map_err(|_| CloudProblem::Later)?
            .ok_or(CloudProblem::SignedOut)?;
        let form = self.form(
            app,
            vec![
                ("grant_type", "refresh_token".to_owned()),
                ("refresh_token", refresh.expose().to_owned()),
            ],
        );
        match self.tokens(&form).await {
            Ok(tokens) => {
                // A rotated refresh token is kept before the old one is let go.
                if let Some(rotated) = &tokens.refresh_token {
                    self.store
                        .put(&key, rotated)
                        .map_err(|_| CloudProblem::Later)?;
                }
                let token = SecretString::new(tokens.access_token.expose());
                *lock(&self.access) = Some((tokens.access_token, tokens.expires_at));
                Ok(token)
            }
            Err(error) => match error.code {
                ErrorCode::AuthReauthRequired => {
                    let _ = self.disconnect();
                    Err(CloudProblem::SignedOut)
                }
                ErrorCode::NetworkError | ErrorCode::ServiceUnavailable => Err(CloudProblem::Later),
                _ => Err(CloudProblem::SignedOut),
            },
        }
    }
}

impl Access for CloudSignIn {
    fn token(&self, renew: bool) -> Boxed<'_, Result<String, CloudProblem>> {
        Box::pin(async move {
            let _renewing = self.renewing.lock().await;
            let skew = chrono::Duration::seconds(contract::EXPIRY_SKEW_SECONDS);
            if !renew
                && let Some((token, ends)) = lock(&self.access).as_ref()
                && *ends - skew > Utc::now()
            {
                return Ok(token.expose().to_owned());
            }
            self.renew().await.map(|token| token.expose().to_owned())
        })
    }
}

#[cfg(test)]
mod tests {
    use std::collections::HashMap;

    use tokio::io::{AsyncReadExt, AsyncWriteExt};

    use super::*;
    use crate::auth::client_id::ClientId;
    use crate::auth::test_server::{Recorded, TestServer};
    use crate::auth::vault::MemoryStore;

    const OWNER: &str = "acc-1";

    fn key(provider: Provider) -> String {
        vault_key(provider, OWNER)
    }

    const CLIENT: &str = "00000000-0000-0000-0000-000000000001";

    fn tokens(access: &str, refresh: Option<&str>) -> String {
        let mut value = serde_json::json!({
            "token_type": "Bearer",
            "expires_in": 3600,
            "access_token": access,
        });
        if let Some(refresh) = refresh {
            value["refresh_token"] = refresh.into();
        }
        value.to_string()
    }

    fn form(request: &Recorded) -> HashMap<String, String> {
        url::form_urlencoded::parse(request.body.as_bytes())
            .into_owned()
            .collect()
    }

    const GOOGLE_ID: &str = "123456789012-abcdef0123456789.apps.googleusercontent.com";
    const GOOGLE_SECRET: &str = "GOCSPX-test_secret-1";

    async fn service(answer: fn(&Recorded) -> (u16, String)) -> (TestServer, CloudSignIn) {
        on(Provider::OneDrive, answer).await
    }

    async fn on(
        provider: Provider,
        answer: fn(&Recorded) -> (u16, String),
    ) -> (TestServer, CloudSignIn) {
        let server = TestServer::start(Arc::new(answer)).await;
        let app = match provider {
            Provider::OneDrive => App::onedrive(&ClientId::parse(CLIENT).unwrap()),
            Provider::Google => App::google(GOOGLE_ID, GOOGLE_SECRET).unwrap(),
        };
        let drive = CloudSignIn::new(
            provider,
            AuthHttp::local(&server.base),
            Some(app),
            Arc::new(MemoryStore::default()),
        )
        .with_timeout(Duration::from_secs(5));
        drive.belong_to(Some(OWNER));
        (server, drive)
    }

    /// Acts as the browser: answers the authorization page's redirect.
    async fn browse(url: &str, query: impl Fn(&str) -> String) {
        let url = Url::parse(url).unwrap();
        let params: HashMap<_, _> = url.query_pairs().into_owned().collect();
        let scopes = if url.path().starts_with("/google/") {
            contract::GOOGLE_DRIVE_SCOPES
        } else {
            contract::ONEDRIVE_SCOPES
        };
        assert_eq!(params["scope"], scopes);
        assert_eq!(params["code_challenge_method"], "S256");
        let redirect = Url::parse(&params["redirect_uri"]).unwrap();
        let path = format!("{}?{}", redirect.path(), query(&params["state"]));
        let mut stream = tokio::net::TcpStream::connect(("127.0.0.1", redirect.port().unwrap()))
            .await
            .unwrap();
        stream
            .write_all(format!("GET {path} HTTP/1.1\r\nHost: localhost\r\n\r\n").as_bytes())
            .await
            .unwrap();
        let mut answer = String::new();
        let _ = stream.read_to_string(&mut answer).await;
    }

    async fn connect(drive: &CloudSignIn, query: fn(&str) -> String) -> LauncherResult<()> {
        let opened = Arc::new(Mutex::new(None::<String>));
        let o = Arc::clone(&opened);
        let open = move |url: &str| {
            *o.lock().unwrap() = Some(url.to_owned());
            Ok(())
        };
        let (_cancel, cancelled) = watch::channel(false);
        let connecting = drive.connect(&open, cancelled);
        let browsing = async {
            loop {
                let url = opened.lock().unwrap().clone();
                if let Some(url) = url {
                    browse(&url, query).await;
                    return;
                }
                tokio::time::sleep(Duration::from_millis(10)).await;
            }
        };
        let (result, ()) = tokio::join!(connecting, browsing);
        result
    }

    #[tokio::test]
    async fn a_connected_onedrive_keeps_only_its_refresh_token_and_renews_it() {
        let (server, drive) = service(|request| match form(request)["grant_type"].as_str() {
            "authorization_code" => (200, tokens("a1", Some("r1"))),
            _ => (200, tokens("a2", Some("r2"))),
        })
        .await;
        assert!(!drive.connected());
        connect(&drive, |state| format!("code=c1&state={state}"))
            .await
            .unwrap();
        assert!(drive.connected());
        let exchange = form(&server.requests.lock().unwrap()[0]);
        assert_eq!(exchange["scope"], contract::ONEDRIVE_SCOPES);
        assert_eq!(exchange["client_id"], CLIENT);
        assert_eq!(
            drive
                .store
                .get(&key(Provider::OneDrive))
                .unwrap()
                .unwrap()
                .expose(),
            "r1"
        );

        // The fresh token is used as it is, a renewal goes with the kept one.
        assert_eq!(drive.token(false).await.unwrap(), "a1");
        assert_eq!(drive.token(true).await.unwrap(), "a2");
        let refresh = form(&server.requests.lock().unwrap()[1]);
        assert_eq!(refresh["refresh_token"], "r1");
        assert_eq!(refresh["scope"], contract::ONEDRIVE_SCOPES);
        assert_eq!(
            drive
                .store
                .get(&key(Provider::OneDrive))
                .unwrap()
                .unwrap()
                .expose(),
            "r2"
        );

        drive.disconnect().unwrap();
        assert!(!drive.connected());
        assert_eq!(drive.token(false).await, Err(CloudProblem::SignedOut));
    }

    #[test]
    fn each_launcher_account_has_its_own_cloud_sign_in() {
        let store = Arc::new(MemoryStore::default());
        let drive = CloudSignIn::new(
            Provider::OneDrive,
            AuthHttp::local("http://127.0.0.1:1"),
            None,
            store.clone(),
        );
        // An older launcher's one entry goes to the account that takes it.
        let old = old_vault_key(Provider::OneDrive);
        store.put(old, &SecretString::new("kept")).unwrap();
        assert!(!drive.connected(), "nobody's yet");
        drive.belong_to(Some("acc-b"));
        assert!(!drive.connected());
        drive.belong_to(Some(OWNER));
        drive.adopt_old();
        assert!(drive.connected());
        assert!(store.get(old).unwrap().is_none());
        // Another account neither sees nor removes it.
        drive.belong_to(Some("acc-b"));
        drive.adopt_old();
        assert!(!drive.connected());
        drive.disconnect().unwrap();
        drive.belong_to(Some(OWNER));
        assert!(drive.connected());
    }

    #[tokio::test]
    async fn a_revoked_sign_in_is_forgotten_and_a_down_service_is_later() {
        let (_server, drive) = service(|_| {
            (
                400,
                r#"{"error":"invalid_grant","error_codes":[70000]}"#.to_owned(),
            )
        })
        .await;
        drive
            .store
            .put(&key(Provider::OneDrive), &SecretString::new("old"))
            .unwrap();
        assert_eq!(drive.token(false).await, Err(CloudProblem::SignedOut));
        assert!(!drive.connected());

        let (_server, drive) =
            service(|_| (503, r#"{"error":"temporarily_unavailable"}"#.to_owned())).await;
        drive
            .store
            .put(&key(Provider::OneDrive), &SecretString::new("kept"))
            .unwrap();
        assert_eq!(drive.token(true).await, Err(CloudProblem::Later));
        assert!(
            drive.connected(),
            "a down service does not forget the sign-in"
        );
    }

    #[tokio::test]
    async fn a_sign_in_cancelled_during_its_exchange_keeps_the_newer_one() {
        let (_server, drive) = service(|_| (200, tokens("a1", Some("r1")))).await;
        let opened = Arc::new(Mutex::new(None::<String>));
        let o = Arc::clone(&opened);
        let open = move |url: &str| {
            *o.lock().unwrap() = Some(url.to_owned());
            Ok(())
        };
        let (cancel, cancelled) = watch::channel(false);
        // A newer sign-in holds the vault while this one's code is traded.
        let newer = drive.renewing.lock().await;
        let connecting = drive.connect(&open, cancelled);
        let newer_finishes = async {
            loop {
                let url = opened.lock().unwrap().clone();
                if let Some(url) = url {
                    browse(&url, |state| format!("code=c1&state={state}")).await;
                    break;
                }
                tokio::time::sleep(Duration::from_millis(10)).await;
            }
            // The exchange is done and waits on the vault; the newer sign-in
            // keeps its token and replaces this attempt.
            tokio::time::sleep(Duration::from_millis(200)).await;
            drive
                .store
                .put(&key(Provider::OneDrive), &SecretString::new("r2"))
                .unwrap();
            cancel.send(true).unwrap();
            drop(newer);
        };
        let (result, ()) = tokio::join!(connecting, newer_finishes);
        assert_eq!(result.unwrap_err().code, ErrorCode::AuthCancelled);
        assert_eq!(
            drive
                .store
                .get(&key(Provider::OneDrive))
                .unwrap()
                .unwrap()
                .expose(),
            "r2"
        );
    }

    #[tokio::test]
    async fn a_declined_or_short_sign_in_keeps_nothing() {
        let (server, drive) = service(|_| (200, tokens("a1", Some("r1")))).await;
        let declined = connect(&drive, |state| format!("error=access_denied&state={state}")).await;
        assert_eq!(declined.unwrap_err().code, ErrorCode::AuthCancelled);
        assert!(!drive.connected());
        assert_eq!(server.requests.lock().unwrap().len(), 0);

        // Without a refresh token the sign-in would end within the hour.
        let (_server, drive) = service(|_| (200, tokens("a1", None))).await;
        let short = connect(&drive, |state| format!("code=c&state={state}")).await;
        assert_eq!(short.unwrap_err().code, ErrorCode::AuthProtocolError);
        assert!(!drive.connected());
    }

    #[tokio::test]
    async fn a_build_without_the_app_cannot_connect() {
        let drive = CloudSignIn::new(
            Provider::Google,
            AuthHttp::local("http://127.0.0.1:1"),
            None,
            Arc::new(MemoryStore::default()),
        );
        let (_cancel, cancelled) = watch::channel(false);
        let open = |_: &str| -> LauncherResult<()> { panic!("no browser without the app") };
        let refused = drive.connect(&open, cancelled).await.unwrap_err();
        assert_eq!(refused.code, ErrorCode::AuthNotConfigured);
    }

    #[tokio::test]
    async fn google_drive_asks_for_its_app_folder_offline_and_sends_the_app_s_secret() {
        let (server, drive) = on(Provider::Google, |request| {
            assert_eq!(request.path, "/google/token");
            match form(request)["grant_type"].as_str() {
                "authorization_code" => (200, tokens("g1", Some("gr1"))),
                // Google sends no new refresh token on a renewal.
                _ => (200, tokens("g2", None)),
            }
        })
        .await;
        let opened = Arc::new(Mutex::new(None::<String>));
        let o = Arc::clone(&opened);
        let open = move |url: &str| {
            *o.lock().unwrap() = Some(url.to_owned());
            Ok(())
        };
        let (_cancel, cancelled) = watch::channel(false);
        let browsing = async {
            loop {
                let url = opened.lock().unwrap().clone();
                if let Some(url) = url {
                    let page = Url::parse(&url).unwrap();
                    assert_eq!(page.path(), "/google/authorize");
                    let params: HashMap<_, _> = page.query_pairs().into_owned().collect();
                    assert_eq!(params["client_id"], GOOGLE_ID);
                    assert_eq!(params["access_type"], "offline");
                    assert!(params["prompt"].contains("consent"));
                    assert!(
                        !params.contains_key("client_secret"),
                        "never in the browser"
                    );
                    browse(&url, |state| format!("code=c1&state={state}")).await;
                    return;
                }
                tokio::time::sleep(Duration::from_millis(10)).await;
            }
        };
        let (result, ()) = tokio::join!(drive.connect(&open, cancelled), browsing);
        result.unwrap();
        assert!(drive.connected());
        let exchange = form(&server.requests.lock().unwrap()[0]);
        assert_eq!(exchange["client_id"], GOOGLE_ID);
        assert_eq!(exchange["client_secret"], GOOGLE_SECRET);
        assert!(!exchange.contains_key("scope"));
        assert!(exchange.contains_key("code_verifier"));
        assert_eq!(
            drive
                .store
                .get(&key(Provider::Google))
                .unwrap()
                .unwrap()
                .expose(),
            "gr1"
        );
        assert!(matches!(
            drive.store.get(&key(Provider::OneDrive)),
            Ok(None)
        ));

        // A renewal keeps the refresh token Google did not replace.
        assert_eq!(drive.token(true).await.unwrap(), "g2");
        let refresh = form(&server.requests.lock().unwrap()[1]);
        assert_eq!(refresh["refresh_token"], "gr1");
        assert_eq!(refresh["client_secret"], GOOGLE_SECRET);
        assert_eq!(
            drive
                .store
                .get(&key(Provider::Google))
                .unwrap()
                .unwrap()
                .expose(),
            "gr1"
        );
    }

    #[test]
    fn only_values_shaped_like_google_s_make_its_app() {
        assert!(App::google(GOOGLE_ID, GOOGLE_SECRET).is_some());
        assert!(App::google(&format!(" {GOOGLE_ID}\n"), GOOGLE_SECRET).is_some());
        for (id, secret) in [
            ("", GOOGLE_SECRET),
            (GOOGLE_ID, ""),
            ("123-abc.apps.example.com", GOOGLE_SECRET),
            ("abc-def.apps.googleusercontent.com", GOOGLE_SECRET),
            ("123-ABC.apps.googleusercontent.com", GOOGLE_SECRET),
            ("123-a/b.apps.googleusercontent.com", GOOGLE_SECRET),
            ("123.apps.googleusercontent.com", GOOGLE_SECRET),
            (GOOGLE_ID, "short"),
            (GOOGLE_ID, "GOCSPX-has space"),
            (GOOGLE_ID, "GOCSPX-quote\"x"),
            (GOOGLE_ID, &"x".repeat(129)),
        ] {
            assert!(App::google(id, secret).is_none(), "{id} / {secret}");
        }
    }
}
