//! Credential-bearing HTTP client for the auth services
//! doc 03 "Request construction contract").
//!
//! This client is separate from any artifact download client. It accepts HTTPS only,
//! follows no redirects (an unexpected redirect is a protocol error, so a token is
//! never forwarded to another host), bounds response sizes and never logs bodies.

use std::time::Duration;

use reqwest::header::{ACCEPT, AUTHORIZATION, CONTENT_TYPE, HeaderMap, HeaderValue};
use serde_json::Value;

use super::contract;
use crate::error::{ErrorCode, LauncherError, LauncherResult};

const MAX_RESPONSE_BYTES: usize = 1024 * 1024;

/// Service URLs. Production values are fixed; tests substitute a local server.
#[derive(Debug, Clone)]
pub struct Endpoints {
    pub authorize: String,
    pub token: String,
    pub device_code: String,
    pub xbox_user: String,
    pub xsts: String,
    pub minecraft_login: String,
    pub entitlements: String,
    pub profile: String,
    pub attributes: String,
    /// Google's sign-in for the player's Google Drive.
    pub google_authorize: String,
    pub google_token: String,
}

impl Endpoints {
    pub fn production() -> Self {
        Self {
            authorize: contract::AUTHORIZE_URL.into(),
            token: contract::TOKEN_URL.into(),
            device_code: contract::DEVICE_CODE_URL.into(),
            xbox_user: contract::XBOX_USER_URL.into(),
            xsts: contract::XSTS_URL.into(),
            minecraft_login: contract::MINECRAFT_LOGIN_URL.into(),
            entitlements: contract::ENTITLEMENTS_URL.into(),
            profile: contract::PROFILE_URL.into(),
            attributes: contract::ATTRIBUTES_URL.into(),
            google_authorize: contract::GOOGLE_AUTHORIZE_URL.into(),
            google_token: contract::GOOGLE_TOKEN_URL.into(),
        }
    }

    /// Test-only endpoints on a local plain-HTTP server.
    #[cfg(test)]
    pub fn local(base: &str) -> Self {
        Self {
            authorize: format!("{base}/authorize"),
            token: format!("{base}/token"),
            device_code: format!("{base}/devicecode"),
            xbox_user: format!("{base}/xbox/user"),
            xsts: format!("{base}/xsts"),
            minecraft_login: format!("{base}/launcher/login"),
            entitlements: format!("{base}/entitlements/license"),
            profile: format!("{base}/minecraft/profile"),
            attributes: format!("{base}/player/attributes"),
            google_authorize: format!("{base}/google/authorize"),
            google_token: format!("{base}/google/token"),
        }
    }
}

/// A response status and bounded body.
pub struct Response {
    pub status: u16,
    pub body: Vec<u8>,
}

impl Response {
    pub fn is_success(&self) -> bool {
        (200..300).contains(&self.status)
    }
}

pub struct AuthHttp {
    client: reqwest::Client,
    pub endpoints: Endpoints,
}

/// The client settings of every call to Microsoft and Minecraft services: no
/// redirects, bounded times and the launcher's user agent.
pub(crate) fn builder(app_version: &str) -> reqwest::ClientBuilder {
    reqwest::Client::builder()
        .no_gzip()
        .redirect(reqwest::redirect::Policy::none())
        .connect_timeout(Duration::from_secs(15))
        .timeout(Duration::from_secs(30))
        .user_agent(format!("Launcher/{app_version}"))
}

/// [`builder`]'s client for HTTPS only, as the Minecraft services' calls use it.
pub(crate) fn https_client(app_version: &str) -> Result<reqwest::Client, String> {
    builder(app_version)
        .https_only(true)
        .build()
        .map_err(|_| "The HTTPS client could not be created.".to_owned())
}

impl AuthHttp {
    pub fn production(app_version: &str) -> LauncherResult<Self> {
        let client = builder(app_version)
            .https_only(true)
            .build()
            .map_err(|_| LauncherError::internal(
                "Couldn’t create the HTTPS client. Check that your system’s CA certificates are installed.",
            ))?;
        Ok(Self {
            client,
            endpoints: Endpoints::production(),
        })
    }

    /// Test-only client that may talk plain HTTP to a local fixture server.
    #[cfg(test)]
    pub fn local(base: &str) -> Self {
        Self {
            client: builder("test").build().expect("client"),
            endpoints: Endpoints::local(base),
        }
    }

    pub async fn post_form(&self, url: &str, form: &[(&str, String)]) -> LauncherResult<Response> {
        let request = self
            .client
            .post(url)
            .header(ACCEPT, "application/json")
            .form(form);
        send(request).await
    }

    pub async fn post_json(
        &self,
        url: &str,
        body: &Value,
        xbl_contract: bool,
    ) -> LauncherResult<Response> {
        let mut headers = HeaderMap::new();
        headers.insert(ACCEPT, HeaderValue::from_static("application/json"));
        headers.insert(CONTENT_TYPE, HeaderValue::from_static("application/json"));
        if xbl_contract {
            headers.insert("x-xbl-contract-version", HeaderValue::from_static("1"));
        }
        send(self.client.post(url).headers(headers).json(body)).await
    }

    pub async fn get_bearer(&self, url: &str, token: &str) -> LauncherResult<Response> {
        let mut value = HeaderValue::from_str(&format!("Bearer {token}")).map_err(|_| {
            LauncherError::new(ErrorCode::AuthProtocolError, "The token isn’t valid.")
        })?;
        value.set_sensitive(true);
        send(
            self.client
                .get(url)
                .header(ACCEPT, "application/json")
                .header(AUTHORIZATION, value),
        )
        .await
    }
}

async fn send(request: reqwest::RequestBuilder) -> LauncherResult<Response> {
    let mut response = crate::connectivity::send(request).await.map_err(|e| {
        e.error()
            .map_or_else(|| e.launcher_error(), map_transport_error)
    })?;
    let status = response.status().as_u16();
    if (300..400).contains(&status) {
        return Err(LauncherError::new(
            ErrorCode::AuthProtocolError,
            "The sign-in service answered with an unexpected redirect.",
        )
        .with_detail("httpStatus", i64::from(status)));
    }
    let mut body = Vec::new();
    while let Some(chunk) = response
        .chunk()
        .await
        .map_err(|e| map_transport_error(&e))?
    {
        if body.len() + chunk.len() > MAX_RESPONSE_BYTES {
            return Err(LauncherError::new(
                ErrorCode::AuthProtocolError,
                "The sign-in service sent back too much data.",
            ));
        }
        body.extend_from_slice(&chunk);
    }
    Ok(Response { status, body })
}

fn map_transport_error(error: &reqwest::Error) -> LauncherError {
    // The error's Display can include the request URL; only its category is kept,
    // with the service it was for and whether a certificate was refused, as fixed
    // words: a player's report then says which step of the sign-in did not answer.
    let kind = if certificate_refused(error) {
        "certificate"
    } else if error.is_timeout() {
        "timeout"
    } else if error.is_connect() {
        "connect"
    } else if error.is_request() {
        "request"
    } else {
        "transport"
    };
    LauncherError::new(
        ErrorCode::NetworkError,
        "Couldn’t reach the sign-in service. Check your internet connection and try again.",
    )
    .with_detail("transport", kind)
    .with_detail(
        "service",
        service_of(error.url().and_then(|u| u.host_str())),
    )
}

/// The sign-in service a host belongs to, as a fixed word.
fn service_of(host: Option<&str>) -> &'static str {
    let Some(host) = host else {
        return "unknown";
    };
    let host = host.to_ascii_lowercase();
    let under = |domain: &str| host == domain || host.ends_with(&format!(".{domain}"));
    if under("microsoftonline.com") || under("live.com") || under("microsoft.com") {
        "microsoft"
    } else if under("xboxlive.com") {
        "xbox"
    } else if under("minecraftservices.com") {
        "minecraft"
    } else if under("googleapis.com") || under("google.com") {
        "google"
    } else {
        "other"
    }
}

/// Whether the connection failed on the server's certificate (a wrong clock on the
/// device, or something on the network that answers in the service's place).
fn certificate_refused(error: &reqwest::Error) -> bool {
    let mut source: Option<&(dyn std::error::Error + 'static)> = Some(error);
    for _ in 0..16 {
        let Some(e) = source else { break };
        if e.downcast_ref::<rustls::Error>()
            .is_some_and(|e| matches!(e, rustls::Error::InvalidCertificate(_)))
        {
            return true;
        }
        if let Some(io) = e.downcast_ref::<std::io::Error>()
            && io
                .get_ref()
                .and_then(|inner| inner.downcast_ref::<rustls::Error>())
                .is_some_and(|e| matches!(e, rustls::Error::InvalidCertificate(_)))
        {
            return true;
        }
        source = e.source();
    }
    false
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_host_is_named_by_its_service_only() {
        assert_eq!(service_of(Some("login.microsoftonline.com")), "microsoft");
        assert_eq!(service_of(Some("xsts.auth.xboxlive.com")), "xbox");
        assert_eq!(service_of(Some("API.minecraftservices.com")), "minecraft");
        assert_eq!(service_of(Some("oauth2.googleapis.com")), "google");
        assert_eq!(service_of(Some("127.0.0.1")), "other");
        // A look-alike is not the service.
        assert_eq!(service_of(Some("xboxlive.com.example.net")), "other");
        assert_eq!(service_of(Some("notxboxlive.com")), "other");
        assert_eq!(service_of(None), "unknown");
    }

    #[tokio::test]
    async fn a_refused_connection_says_where_and_how_without_the_address() {
        // A port nothing listens on: the connection is refused at once.
        let listener = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
        let port = listener.local_addr().unwrap().port();
        drop(listener);
        let client = reqwest::Client::new();
        let error = client
            .get(format!("http://127.0.0.1:{port}/token"))
            .send()
            .await
            .unwrap_err();
        let error = map_transport_error(&error);
        assert_eq!(error.code, ErrorCode::NetworkError);
        let details = error.safe_details.unwrap();
        assert_eq!(details["transport"].to_string(), "connect");
        assert_eq!(details["service"].to_string(), "other");
        assert!(!error.message.contains("127.0.0.1"));
    }
}
