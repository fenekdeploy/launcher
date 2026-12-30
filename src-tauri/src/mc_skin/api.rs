//! Requests to Minecraft's profile service at api.minecraftservices.com
//! with the account's Minecraft token: read the profile, upload a
//! skin, wear or hide a cape. The client takes HTTPS only, follows no
//! redirect (the token never reaches another host), reads at most
//! [`wire::MAX_BYTES`] of an answer and never logs a body, a name or an id.

use reqwest::StatusCode;
use reqwest::header::{ACCEPT, AUTHORIZATION, CONTENT_TYPE, HeaderValue};

use super::wire::{self, Profile, Variant};

const PROFILE: &str = "/minecraft/profile";
const SKINS: &str = "/minecraft/profile/skins";
const CAPE: &str = "/minecraft/profile/capes/active";

/// Why a request gave nothing.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Fault {
    /// 401: the token is not good (any more).
    Unauthorized,
    /// 403 or 404: the account has no Minecraft profile.
    NoProfile,
    /// 429: too many changes; the launcher does not ask again by itself.
    RateLimited,
    /// 400: the service did not take the skin or the cape.
    Refused,
    /// 5xx, a redirect or any other status.
    Unavailable,
    /// The service could not be reached.
    Network,
    /// The answer was too long or not what the service sends.
    Junk,
}

enum Body {
    None,
    Json(serde_json::Value),
    Form(String, Vec<u8>),
}

pub struct Api {
    client: reqwest::Client,
    base: String,
}

impl Api {
    pub fn production(app_version: &str) -> Result<Self, String> {
        Ok(Self {
            client: crate::auth::http::https_client(app_version)?,
            base: crate::auth::contract::MINECRAFT_SERVICES.to_owned(),
        })
    }

    /// A client of a local plain-HTTP test server.
    #[cfg(test)]
    pub fn local(base: &str) -> Self {
        Self {
            client: crate::auth::http::builder("test").build().expect("client"),
            base: base.to_owned(),
        }
    }

    async fn send(
        &self,
        method: reqwest::Method,
        path: &str,
        token: &str,
        body: Body,
    ) -> Result<Profile, Fault> {
        let mut bearer =
            HeaderValue::from_str(&format!("Bearer {token}")).map_err(|_| Fault::Unauthorized)?;
        bearer.set_sensitive(true);
        let mut request = self
            .client
            .request(method, format!("{}{path}", self.base))
            .header(ACCEPT, "application/json")
            .header(AUTHORIZATION, bearer);
        request = match body {
            Body::None => request,
            Body::Json(json) => request.json(&json),
            Body::Form(kind, bytes) => request.header(CONTENT_TYPE, kind).body(bytes),
        };
        let mut response = crate::connectivity::send(request)
            .await
            .map_err(|_| Fault::Network)?;
        let status = response.status();
        if response
            .content_length()
            .is_some_and(|n| n > wire::MAX_BYTES as u64)
        {
            return Err(Fault::Junk);
        }
        let mut bytes = Vec::new();
        while let Some(chunk) = response.chunk().await.map_err(|_| Fault::Network)? {
            if bytes.len() + chunk.len() > wire::MAX_BYTES {
                return Err(Fault::Junk);
            }
            bytes.extend_from_slice(&chunk);
        }
        match status {
            StatusCode::OK => wire::profile(&bytes).ok_or(Fault::Junk),
            StatusCode::UNAUTHORIZED => Err(Fault::Unauthorized),
            StatusCode::FORBIDDEN | StatusCode::NOT_FOUND => Err(Fault::NoProfile),
            StatusCode::TOO_MANY_REQUESTS => Err(Fault::RateLimited),
            StatusCode::BAD_REQUEST => Err(Fault::Refused),
            _ => Err(Fault::Unavailable),
        }
    }

    /// The account's profile: its skin and capes.
    pub async fn profile(&self, token: &str) -> Result<Profile, Fault> {
        self.send(reqwest::Method::GET, PROFILE, token, Body::None)
            .await
    }

    /// Uploads a skin (the 64-wide PNG [`super::picture`] made).
    pub async fn upload(
        &self,
        token: &str,
        png: &[u8],
        variant: Variant,
    ) -> Result<Profile, Fault> {
        let (kind, body) = wire::upload_body(png, variant);
        self.send(reqwest::Method::POST, SKINS, token, Body::Form(kind, body))
            .await
    }

    /// Wears one of the account's capes, or none.
    pub async fn cape(&self, token: &str, id: Option<&str>) -> Result<Profile, Fault> {
        match id {
            Some(id) => {
                self.send(
                    reqwest::Method::PUT,
                    CAPE,
                    token,
                    Body::Json(wire::cape_body(id)),
                )
                .await
            }
            None => {
                self.send(reqwest::Method::DELETE, CAPE, token, Body::None)
                    .await
            }
        }
    }
}
