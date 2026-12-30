//! Requests to Minecraft's profile service at api.minecraftservices.com about
//! the nick, with the account's Minecraft token: whether a nick is
//! free, making the profile with its first nick, when the nick may change and
//! changing it. The same requests Prism Launcher's ProfileSetupDialog makes.
//! The client takes HTTPS only, follows no redirect (the token never reaches
//! another host), reads at most [`MAX_BYTES`] of an answer and never logs a
//! body, a nick or an id. A nick goes into a path only after [`is_nick`].

use reqwest::StatusCode;
use reqwest::header::{ACCEPT, AUTHORIZATION, HeaderValue};
use serde_json::Value;

const PROFILE: &str = "/minecraft/profile";
const NAME_CHANGE: &str = "/minecraft/profile/namechange";
/// The longest answer read: the profile and the name answers are small.
pub const MAX_BYTES: usize = 64 * 1024;

/// Minecraft's own rule for a nick: 3 to 16 of `A-Z a-z 0-9 _`.
pub fn is_nick(name: &str) -> bool {
    (3..=16).contains(&name.len()) && name.bytes().all(|b| b.is_ascii_alphanumeric() || b == b'_')
}

/// What Minecraft says of a nick.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Status {
    Available,
    Taken,
    NotAllowed,
}

/// Why a request gave nothing.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Fault {
    /// 401: the token is not good (any more).
    Unauthorized,
    /// The nick is taken (`DUPLICATE`).
    Taken,
    /// Minecraft does not allow the nick (`NOT_ALLOWED`, or 400 to a change).
    NotAllowed,
    /// A change Minecraft does not allow yet (403 to a change, without a word about the nick).
    TooSoon,
    /// 403 to making a profile: the account may not (a child account).
    Refused,
    /// 404 to a change: the account has no profile.
    NoProfile,
    /// 429.
    RateLimited,
    /// 5xx, a redirect or any other status.
    Unavailable,
    Network,
    /// Too long, or not what the service sends.
    Junk,
}

/// A Minecraft profile's id and nick, as the service answered them.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Profile {
    pub id: String,
    pub name: String,
}

/// When the nick may change, from `/minecraft/profile/namechange`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Change {
    /// The last change (or the profile's making), seconds since 1970.
    pub changed_at: Option<i64>,
    pub allowed: bool,
}

pub struct Api {
    client: reqwest::Client,
    base: String,
}

/// The `details.status` word of an error answer (`DUPLICATE`, `NOT_ALLOWED`).
fn detail(body: &[u8]) -> Option<String> {
    let value: Value = serde_json::from_slice(body).ok()?;
    let word = value.get("details")?.get("status")?.as_str()?;
    (word.len() <= 32).then(|| word.to_owned())
}

fn profile(body: &[u8]) -> Option<Profile> {
    let value: Value = serde_json::from_slice(body).ok()?;
    let id = value.get("id")?.as_str()?.to_ascii_lowercase();
    let name = value.get("name")?.as_str()?;
    (crate::skins::mojang::is_profile_id(&id) && is_nick(name)).then(|| Profile {
        id,
        name: name.to_owned(),
    })
}

fn word_fault(body: &[u8]) -> Option<Fault> {
    match detail(body).as_deref() {
        Some("DUPLICATE") => Some(Fault::Taken),
        Some("NOT_ALLOWED") => Some(Fault::NotAllowed),
        _ => None,
    }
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
        json: Option<Value>,
    ) -> Result<(StatusCode, Vec<u8>), Fault> {
        let mut bearer =
            HeaderValue::from_str(&format!("Bearer {token}")).map_err(|_| Fault::Unauthorized)?;
        bearer.set_sensitive(true);
        let mut request = self
            .client
            .request(method, format!("{}{path}", self.base))
            .header(ACCEPT, "application/json")
            .header(AUTHORIZATION, bearer);
        if let Some(json) = json {
            request = request.json(&json);
        }
        let mut response = crate::connectivity::send(request)
            .await
            .map_err(|_| Fault::Network)?;
        let status = response.status();
        if response
            .content_length()
            .is_some_and(|n| n > MAX_BYTES as u64)
        {
            return Err(Fault::Junk);
        }
        let mut bytes = Vec::new();
        while let Some(chunk) = response.chunk().await.map_err(|_| Fault::Network)? {
            if bytes.len() + chunk.len() > MAX_BYTES {
                return Err(Fault::Junk);
            }
            bytes.extend_from_slice(&chunk);
        }
        match status {
            StatusCode::UNAUTHORIZED => Err(Fault::Unauthorized),
            StatusCode::TOO_MANY_REQUESTS => Err(Fault::RateLimited),
            s if s.is_server_error() || s.is_redirection() => Err(Fault::Unavailable),
            _ => Ok((status, bytes)),
        }
    }

    /// Whether a nick is free.
    pub async fn available(&self, token: &str, name: &str) -> Result<Status, Fault> {
        if !is_nick(name) {
            return Ok(Status::NotAllowed);
        }
        let path = format!("{PROFILE}/name/{name}/available");
        let (status, body) = self.send(reqwest::Method::GET, &path, token, None).await?;
        if status != StatusCode::OK {
            return Err(Fault::Unavailable);
        }
        let value: Value = serde_json::from_slice(&body).map_err(|_| Fault::Junk)?;
        match value.get("status").and_then(Value::as_str) {
            Some("AVAILABLE") => Ok(Status::Available),
            Some("DUPLICATE") => Ok(Status::Taken),
            Some("NOT_ALLOWED") => Ok(Status::NotAllowed),
            _ => Err(Fault::Junk),
        }
    }

    /// Makes the account's Minecraft profile with its first nick.
    pub async fn create(&self, token: &str, name: &str) -> Result<Profile, Fault> {
        if !is_nick(name) {
            return Err(Fault::NotAllowed);
        }
        let (status, body) = self
            .send(
                reqwest::Method::POST,
                PROFILE,
                token,
                Some(serde_json::json!({ "profileName": name })),
            )
            .await?;
        match status {
            StatusCode::OK => profile(&body).ok_or(Fault::Junk),
            StatusCode::BAD_REQUEST => Err(word_fault(&body).unwrap_or(Fault::NotAllowed)),
            StatusCode::FORBIDDEN => Err(word_fault(&body).unwrap_or(Fault::Refused)),
            _ => Err(Fault::Unavailable),
        }
    }

    /// When the nick may change.
    pub async fn change_info(&self, token: &str) -> Result<Change, Fault> {
        let (status, body) = self
            .send(reqwest::Method::GET, NAME_CHANGE, token, None)
            .await?;
        match status {
            StatusCode::OK => {}
            StatusCode::NOT_FOUND | StatusCode::FORBIDDEN => return Err(Fault::NoProfile),
            _ => return Err(Fault::Unavailable),
        }
        let value: Value = serde_json::from_slice(&body).map_err(|_| Fault::Junk)?;
        let allowed = value
            .get("nameChangeAllowed")
            .and_then(Value::as_bool)
            .ok_or(Fault::Junk)?;
        let at = |key: &str| {
            value
                .get(key)
                .and_then(Value::as_str)
                .filter(|s| s.len() <= 64)
                .and_then(|s| chrono::DateTime::parse_from_rfc3339(s).ok())
                .map(|t| t.timestamp())
        };
        Ok(Change {
            changed_at: at("changedAt").or_else(|| at("createdAt")),
            allowed,
        })
    }

    /// Changes the nick.
    pub async fn change(&self, token: &str, name: &str) -> Result<Profile, Fault> {
        if !is_nick(name) {
            return Err(Fault::NotAllowed);
        }
        let path = format!("{PROFILE}/name/{name}");
        let (status, body) = self.send(reqwest::Method::PUT, &path, token, None).await?;
        match status {
            StatusCode::OK => profile(&body).ok_or(Fault::Junk),
            StatusCode::BAD_REQUEST => Err(word_fault(&body).unwrap_or(Fault::NotAllowed)),
            StatusCode::FORBIDDEN => Err(word_fault(&body).unwrap_or(Fault::TooSoon)),
            StatusCode::NOT_FOUND => Err(Fault::NoProfile),
            _ => Err(Fault::Unavailable),
        }
    }
}
