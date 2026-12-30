//! Requests to Minecraft's friends service at api.minecraftservices.com
//! with the account's Minecraft token.
//!
//! The paths are the ones Minecraft's public discovery document names
//! (`getFriends`, `updateFriends`, `updatePresence`, `getAttributes`,
//! `updateAttributes`). The client takes HTTPS only, follows no redirect (the
//! token never reaches another host), reads at most [`wire::MAX_BYTES`] of an
//! answer and never logs a body, a name or an id.

use reqwest::StatusCode;
use reqwest::header::{ACCEPT, AUTHORIZATION, ETAG, HeaderValue, IF_NONE_MATCH, RETRY_AFTER};
use serde_json::Value;

use super::wire::{self, Lists, Prefs, Presence, Refusal};

const FRIENDS: &str = "/friends";
const PRESENCE: &str = "/presence";
const ATTRIBUTES: &str = "/player/attributes";

/// Why a request gave nothing.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Fault {
    /// 401: the token is not good (any more).
    Unauthorized,
    /// 403: the account may have no Minecraft profile or no friends access.
    Forbidden,
    /// 429, with the seconds the service asked to wait.
    RateLimited(Option<u64>),
    /// 400 to an action, with what the service said.
    Refused(Refusal),
    /// 5xx, a redirect or any other status.
    Unavailable,
    /// The service could not be reached.
    Network,
    /// The answer was too long or not what the service sends.
    Junk,
}

/// An answer to a request that may carry an `ETag`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Answer<T> {
    Fresh {
        value: T,
        etag: Option<String>,
        retry_after: Option<u64>,
    },
    /// 304: what the launcher has is still right.
    Same { retry_after: Option<u64> },
}

pub struct Api {
    client: reqwest::Client,
    base: String,
}

struct Got {
    status: StatusCode,
    etag: Option<String>,
    retry_after: Option<u64>,
    body: Vec<u8>,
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
        etag: Option<&str>,
        body: Option<Value>,
    ) -> Result<Got, Fault> {
        let mut bearer =
            HeaderValue::from_str(&format!("Bearer {token}")).map_err(|_| Fault::Unauthorized)?;
        bearer.set_sensitive(true);
        let mut request = self
            .client
            .request(method, format!("{}{path}", self.base))
            .header(ACCEPT, "application/json")
            .header(AUTHORIZATION, bearer);
        if let Some(tag) = etag.and_then(|t| HeaderValue::from_str(t).ok()) {
            request = request.header(IF_NONE_MATCH, tag);
        }
        if let Some(body) = body {
            request = request.json(&body);
        }
        let mut response = crate::connectivity::send(request)
            .await
            .map_err(|_| Fault::Network)?;
        let header = |name| {
            response
                .headers()
                .get(name)
                .and_then(|v: &HeaderValue| v.to_str().ok())
                .map(str::to_owned)
        };
        let (tag, retry) = (header(ETAG), header(RETRY_AFTER));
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
        Ok(Got {
            status,
            etag: wire::etag(tag.as_deref()),
            retry_after: wire::retry_after(retry.as_deref()),
            body: bytes,
        })
    }

    /// Friends and requests; `etag` is the one of the lists the launcher has.
    pub async fn friends(&self, token: &str, etag: Option<&str>) -> Result<Answer<Lists>, Fault> {
        let got = self
            .send(reqwest::Method::GET, FRIENDS, token, etag, None)
            .await?;
        answer(got, wire::parse_lists)
    }

    /// Says the player is offline and gets the friends' statuses back.
    pub async fn presence(
        &self,
        token: &str,
        etag: Option<&str>,
        now: i64,
    ) -> Result<Answer<Vec<Presence>>, Fault> {
        let got = self
            .send(
                reqwest::Method::POST,
                PRESENCE,
                token,
                etag,
                Some(wire::presence_body()),
            )
            .await?;
        answer(got, |b| wire::parse_presence(b, now))
    }

    /// A request, accepting, declining, taking back or removing; the lists
    /// after it.
    pub async fn act(&self, token: &str, action: &wire::Action) -> Result<Lists, Fault> {
        let body = action
            .body()
            .ok_or(Fault::Refused(Refusal::UnknownProfile))?;
        let got = self
            .send(reqwest::Method::PUT, FRIENDS, token, None, Some(body))
            .await?;
        if got.status == StatusCode::BAD_REQUEST {
            return Err(Fault::Refused(wire::parse_refusal(&got.body)));
        }
        fault(&got)?;
        wire::parse_lists(&got.body).ok_or(Fault::Junk)
    }

    /// The game's two switches.
    pub async fn prefs(&self, token: &str) -> Result<Prefs, Fault> {
        let got = self
            .send(reqwest::Method::GET, ATTRIBUTES, token, None, None)
            .await?;
        fault(&got)?;
        wire::parse_prefs(&got.body).ok_or(Fault::Junk)
    }

    /// Sets the game's two switches; what the service has after it.
    pub async fn set_prefs(&self, token: &str, prefs: Prefs) -> Result<Prefs, Fault> {
        let got = self
            .send(
                reqwest::Method::POST,
                ATTRIBUTES,
                token,
                None,
                Some(wire::prefs_body(prefs)),
            )
            .await?;
        fault(&got)?;
        // An answer without the switches still means they were taken.
        Ok(wire::parse_prefs(&got.body).unwrap_or(prefs))
    }
}

fn fault(got: &Got) -> Result<(), Fault> {
    match got.status.as_u16() {
        200..=299 => Ok(()),
        401 => Err(Fault::Unauthorized),
        403 => Err(Fault::Forbidden),
        429 => Err(Fault::RateLimited(got.retry_after)),
        _ => Err(Fault::Unavailable),
    }
}

fn answer<T>(got: Got, parse: impl FnOnce(&[u8]) -> Option<T>) -> Result<Answer<T>, Fault> {
    if got.status == StatusCode::NOT_MODIFIED {
        return Ok(Answer::Same {
            retry_after: got.retry_after,
        });
    }
    fault(&got)?;
    let value = parse(&got.body).ok_or(Fault::Junk)?;
    Ok(Answer::Fresh {
        value,
        etag: got.etag,
        retry_after: got.retry_after,
    })
}
