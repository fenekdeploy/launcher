//! Connecting the player's OneDrive: a browser sign-in of its own with
//! the launcher's Microsoft app (the game's client ID) that asks only for
//! OneDrive's app folder ([`contract::ONEDRIVE_SCOPES`]), so it may be another
//! Microsoft account than the game's. Its refresh token stays in this device's
//! vault under [`VAULT_KEY`], its access token only in memory; neither ever
//! reaches the sync service.

use std::sync::{Arc, Mutex};
use std::time::Duration;

use chrono::{DateTime, Utc};
use tokio::sync::watch;
use url::Url;

use super::cloud::Access;
use super::worlds::CloudProblem;
use crate::auth::client_id::ClientId;
use crate::auth::contract;
use crate::auth::flow;
use crate::auth::http::AuthHttp;
use crate::auth::loopback::{Callback, LoopbackServer};
use crate::auth::pkce::{self, Pkce};
use crate::auth::vault::SecretStore;
use crate::error::{ErrorCode, LauncherError, LauncherResult};
use crate::secrets::SecretString;

type Boxed<'a, T> = std::pin::Pin<Box<dyn std::future::Future<Output = T> + Send + 'a>>;

/// The vault entry of OneDrive's refresh token.
pub const VAULT_KEY: &str = "cloud-refresh:onedrive";

pub struct OneDrive {
    http: AuthHttp,
    client_id: Option<ClientId>,
    store: Arc<dyn SecretStore>,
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

impl OneDrive {
    pub fn new(http: AuthHttp, client_id: Option<ClientId>, store: Arc<dyn SecretStore>) -> Self {
        Self {
            http,
            client_id,
            store,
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

    fn client_id(&self) -> LauncherResult<&ClientId> {
        self.client_id.as_ref().ok_or_else(|| {
            LauncherError::new(
                ErrorCode::AuthNotConfigured,
                "This build of the launcher can’t sign in to Microsoft.",
            )
        })
    }

    /// Whether this device keeps a OneDrive sign-in.
    pub fn connected(&self) -> bool {
        matches!(self.store.get(VAULT_KEY), Ok(Some(_)))
    }

    /// Signs in to OneDrive in the browser `open` shows, and keeps the sign-in.
    pub async fn connect(
        &self,
        open: &(dyn Fn(&str) -> LauncherResult<()> + Send + Sync),
        cancel: watch::Receiver<bool>,
    ) -> LauncherResult<()> {
        let client_id = self.client_id()?;
        let server = LoopbackServer::bind().await?;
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
            .append_pair("scope", contract::ONEDRIVE_SCOPES)
            .append_pair("state", state.expose())
            .append_pair("code_challenge", &pkce.challenge)
            .append_pair("code_challenge_method", "S256")
            .append_pair("prompt", "select_account");
        open(url.as_str())?;
        let code = match server.wait(&state, self.timeout, cancel.clone()).await? {
            Callback::Code(code) => code,
            Callback::ProviderError(error) if error == "access_denied" => {
                return Err(LauncherError::new(
                    ErrorCode::AuthCancelled,
                    "Couldn’t connect OneDrive: the sign-in was declined.",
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
        let tokens = flow::exchange_code(
            &self.http,
            client_id.as_str(),
            &code,
            &redirect_uri,
            &pkce.verifier,
            contract::ONEDRIVE_SCOPES,
        )
        .await?;
        let refresh = tokens.refresh_token.ok_or_else(|| {
            LauncherError::new(
                ErrorCode::AuthProtocolError,
                "The sign-in service sent a reply the launcher doesn’t understand.",
            )
            .with_detail("step", "onedrive_token")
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
        self.store.put(VAULT_KEY, &refresh)?;
        *lock(&self.access) = Some((tokens.access_token, tokens.expires_at));
        Ok(())
    }

    /// Forgets this device's OneDrive sign-in; what is in OneDrive stays.
    pub fn disconnect(&self) -> LauncherResult<()> {
        *lock(&self.access) = None;
        self.store.delete(VAULT_KEY)
    }

    async fn renew(&self) -> Result<SecretString, CloudProblem> {
        let client_id = self.client_id().map_err(|_| CloudProblem::SignedOut)?;
        let refresh = self
            .store
            .get(VAULT_KEY)
            .map_err(|_| CloudProblem::Later)?
            .ok_or(CloudProblem::SignedOut)?;
        match flow::refresh(
            &self.http,
            client_id.as_str(),
            &refresh,
            contract::ONEDRIVE_SCOPES,
        )
        .await
        {
            Ok(tokens) => {
                // A rotated refresh token is kept before the old one is let go.
                if let Some(rotated) = &tokens.refresh_token {
                    self.store
                        .put(VAULT_KEY, rotated)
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

impl Access for OneDrive {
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
    use crate::auth::test_server::{Recorded, TestServer};
    use crate::auth::vault::MemoryStore;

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

    async fn service(answer: fn(&Recorded) -> (u16, String)) -> (TestServer, OneDrive) {
        let server = TestServer::start(Arc::new(answer)).await;
        let drive = OneDrive::new(
            AuthHttp::local(&server.base),
            Some(ClientId::parse(CLIENT).unwrap()),
            Arc::new(MemoryStore::default()),
        )
        .with_timeout(Duration::from_secs(5));
        (server, drive)
    }

    /// Acts as the browser: answers the authorization page's redirect.
    async fn browse(url: &str, query: impl Fn(&str) -> String) {
        let url = Url::parse(url).unwrap();
        let params: HashMap<_, _> = url.query_pairs().into_owned().collect();
        assert_eq!(params["scope"], contract::ONEDRIVE_SCOPES);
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

    async fn connect(drive: &OneDrive, query: fn(&str) -> String) -> LauncherResult<()> {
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
        assert_eq!(drive.store.get(VAULT_KEY).unwrap().unwrap().expose(), "r1");

        // The fresh token is used as it is, a renewal goes with the kept one.
        assert_eq!(drive.token(false).await.unwrap(), "a1");
        assert_eq!(drive.token(true).await.unwrap(), "a2");
        let refresh = form(&server.requests.lock().unwrap()[1]);
        assert_eq!(refresh["refresh_token"], "r1");
        assert_eq!(refresh["scope"], contract::ONEDRIVE_SCOPES);
        assert_eq!(drive.store.get(VAULT_KEY).unwrap().unwrap().expose(), "r2");

        drive.disconnect().unwrap();
        assert!(!drive.connected());
        assert_eq!(drive.token(false).await, Err(CloudProblem::SignedOut));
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
            .put(VAULT_KEY, &SecretString::new("old"))
            .unwrap();
        assert_eq!(drive.token(false).await, Err(CloudProblem::SignedOut));
        assert!(!drive.connected());

        let (_server, drive) =
            service(|_| (503, r#"{"error":"temporarily_unavailable"}"#.to_owned())).await;
        drive
            .store
            .put(VAULT_KEY, &SecretString::new("kept"))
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
                .put(VAULT_KEY, &SecretString::new("r2"))
                .unwrap();
            cancel.send(true).unwrap();
            drop(newer);
        };
        let (result, ()) = tokio::join!(connecting, newer_finishes);
        assert_eq!(result.unwrap_err().code, ErrorCode::AuthCancelled);
        assert_eq!(drive.store.get(VAULT_KEY).unwrap().unwrap().expose(), "r2");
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
        let drive = OneDrive::new(
            AuthHttp::local("http://127.0.0.1:1"),
            None,
            Arc::new(MemoryStore::default()),
        );
        let (_cancel, cancelled) = watch::channel(false);
        let open = |_: &str| -> LauncherResult<()> { panic!("no browser without the app") };
        let refused = drive.connect(&open, cancelled).await.unwrap_err();
        assert_eq!(refused.code, ErrorCode::AuthNotConfigured);
    }
}
