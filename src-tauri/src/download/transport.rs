//! HTTP transport for artifact downloads. Each request goes through the
//! [`PublicClient`] of its source category, so URLs and every redirect hop are
//! checked against that category's exact hosts and resolve only to public
//! addresses. No credentials are ever attached.

use std::collections::HashMap;
use std::sync::Arc;
use std::time::Duration;

use chrono::{DateTime, Utc};
use url::Url;

use crate::error::{LauncherError, LauncherResult};
use crate::mirror::{Route, Routing};
use crate::net::{self, PublicClient, SourcePolicy};
use crate::public_mirror::PublicMirror;

/// Why one download attempt failed, which decides whether it is retried.
#[derive(Debug)]
pub enum Failure {
    /// Connection problems, timeouts, short reads, 5xx and 429.
    Transient {
        // Boxed: the other variants carry the error alone, and this one would make
        // every download result twice their size.
        error: Box<LauncherError>,
        retry_after: Option<Duration>,
    },
    /// The received bytes did not match the expected size or digest.
    Integrity(LauncherError),
    /// The source answered 404 or 410: the mirror may still have it.
    Missing(LauncherError),
    /// The source refused the request with another 4xx: asking it again cannot
    /// help, but another source may give the file.
    Refused(LauncherError),
    /// The origin is very slow; the mirror may be faster.
    Slow(LauncherError),
    /// The other side of the comparison would bring the file much sooner.
    Behind,
    /// Retrying cannot help (policy violation, local storage failure).
    Fatal(LauncherError),
    Cancelled,
}

impl Failure {
    /// The source said it is asked too much (429).
    pub fn too_many(&self) -> bool {
        matches!(self, Self::Transient { error, .. } if error.code == crate::error::ErrorCode::RateLimited)
    }

    pub fn transient(error: LauncherError) -> Self {
        Self::Transient {
            error: Box::new(error),
            retry_after: None,
        }
    }
}

enum Routes {
    /// One client per source, and the public mirror's.
    Public(HashMap<SourcePolicy, PublicClient>, reqwest::Client),
    /// Plain HTTP to 127.0.0.1 for the fixture test suite only.
    #[cfg(test)]
    Loopback(reqwest::Client),
}

#[derive(Clone)]
pub struct HttpTransport {
    routes: Arc<Routes>,
    routing: Arc<Routing>,
    public: Arc<PublicMirror>,
}

#[cfg(test)]
fn is_loopback(url: &Url) -> bool {
    url.scheme() == "http" && url.host_str() == Some("127.0.0.1")
}

impl HttpTransport {
    /// One public HTTPS client per source category.
    pub fn public(app_version: &str) -> LauncherResult<Self> {
        let mut clients = HashMap::new();
        for policy in [
            SourcePolicy::MojangMetadata,
            SourcePolicy::MojangArtifacts,
            SourcePolicy::Adoptium,
            // A phone's Java 8, 17 or 21, downloaded with the installation.
            SourcePolicy::PhoneJava,
            SourcePolicy::ModLoaders,
            SourcePolicy::ModsCatalog,
            SourcePolicy::ExtraVersions,
            SourcePolicy::RtxRemix,
            // Our natives for desktop Linux ARM's LWJGL 2.
            SourcePolicy::LinuxArm,
            // A Studio mod's filming world.
            SourcePolicy::Filming,
        ] {
            clients.insert(policy, PublicClient::new(policy, app_version)?);
        }
        Ok(Self {
            routes: Arc::new(Routes::Public(
                clients,
                net::public_mirror_client(app_version)?,
            )),
            routing: crate::mirror::shared(),
            public: crate::public_mirror::shared(),
        })
    }

    /// One source category, from its origin only: never the mirror, and
    /// apart from the launcher's shared routing (the skins mod).
    pub fn origin_only(source: SourcePolicy, app_version: &str) -> LauncherResult<Self> {
        let routing = crate::mirror::origin_only();
        let client = PublicClient::with_routing(source, app_version, Arc::clone(&routing))?;
        Ok(Self {
            routes: Arc::new(Routes::Public(
                HashMap::from([(source, client)]),
                net::public_mirror_client(app_version)?,
            )),
            routing,
            public: crate::public_mirror::off(),
        })
    }

    /// Where downloads go first and how failures move them.
    pub fn routing(&self) -> &Arc<Routing> {
        &self.routing
    }

    /// The public mirror of game files these downloads may use.
    pub fn public_mirror(&self) -> &Arc<PublicMirror> {
        &self.public
    }

    /// A client for the local fixture server: plain HTTP, `127.0.0.1` only, the
    /// same redirect rules as production with the loopback host as the allowlist.
    /// Without the mirror, as before.
    #[cfg(test)]
    pub fn loopback() -> Self {
        let routing = Routing::new("http://127.0.0.1/");
        routing.set_mode(crate::mirror::DownloadSource::OriginOnly);
        Self::loopback_with(Arc::new(routing))
    }

    /// With a mirror on the fixture server (`routing`'s base).
    #[cfg(test)]
    pub fn loopback_with(routing: Arc<Routing>) -> Self {
        Self::loopback_public(routing, crate::public_mirror::off())
    }

    /// With a mirror and a public mirror on the fixture server.
    #[cfg(test)]
    pub fn loopback_public(routing: Arc<Routing>, public: Arc<PublicMirror>) -> Self {
        let client = reqwest::Client::builder()
            .no_gzip()
            .no_proxy()
            .redirect(net::redirect_policy(is_loopback))
            .connect_timeout(Duration::from_secs(2))
            .build()
            .expect("loopback client");
        Self {
            routes: Arc::new(Routes::Loopback(client)),
            routing,
            public,
        }
    }

    /// Sends the request to the origin or its mirror copy and classifies
    /// anything but `200 OK`. With `from` above zero it asks for the rest of
    /// the file from that byte and also takes `206 Partial Content`;
    /// the caller checks its `Content-Range`. Never with `Accept-Encoding`, so
    /// byte offsets are the file's own.
    ///
    /// With `cache`, a mirror copy or a catalog file on our server comes from
    /// the cache of the edge in use when there is one ([`Self::edge_cached`]),
    /// and from its own address when the cache does not have it; the caller
    /// checks the file's hash and asks again without `cache` when it does not
    /// match.
    pub async fn open(
        &self,
        source: SourcePolicy,
        url: &Url,
        route: Route,
        from: u64,
        cache: bool,
    ) -> Result<reqwest::Response, Failure> {
        // A public mirror's limits are kept before it is asked.
        if route == Route::Public && !self.public.take() {
            return Err(Failure::Missing(LauncherError::new(
                crate::error::ErrorCode::NetworkError,
                "The public mirror is paused for now.",
            )));
        }
        let cached = cache && self.edge_cached(source, url, route);
        let response = self.send(source, url, route, from, cached).await?;
        let response = if cached && response.status() == reqwest::StatusCode::NOT_FOUND {
            self.send(source, url, route, from, false).await?
        } else {
            response
        };
        let status = response.status();
        if route == Route::Public {
            self.public.answered(status.as_u16(), response.headers());
        }
        if status == reqwest::StatusCode::OK
            || (from > 0 && status == reqwest::StatusCode::PARTIAL_CONTENT)
        {
            return Ok(response);
        }
        let retry_after = response
            .headers()
            .get(reqwest::header::RETRY_AFTER)
            .and_then(|v| v.to_str().ok())
            .and_then(|v| parse_retry_after(v, Utc::now()));
        let error = net::status_error(status, "a game file");
        Err(match status.as_u16() {
            // The launcher never asks with If-None-Match or If-Modified-Since, so a
            // 304 is a cache on the way answering the wrong question: ask again,
            // then the other source, as for a 503.
            // Any 5xx, Cloudflare's 520-530 for a server down behind it among them.
            304 | 408 | 429 | 500..=599 => Failure::Transient {
                error: Box::new(error),
                retry_after,
            },
            404 | 410 => Failure::Missing(error),
            // The piece on disk is not a start the source knows: the next
            // attempt starts from zero.
            416 if from > 0 => Failure::Integrity(error),
            // This source refuses the file (a 403 from a mirror): another source
            // may still give it, and its hash is checked either way.
            400..=499 => Failure::Refused(error),
            _ => Failure::Fatal(error),
        })
    }

    /// Whether an attempt by `route` asks the cache of the edge in use first
    /// a mirror copy, or a catalog file on our server
    /// (`files-mods.lapi.sh`, its address or R2's reserve). The caller checks
    /// the file's hash and asks again without the cache when it does not match.
    pub fn edge_cached(&self, source: SourcePolicy, url: &Url, route: Route) -> bool {
        if !matches!(&*self.routes, Routes::Public(..)) || crate::routes::current().is_none() {
            return false;
        }
        match (source, route) {
            (SourcePolicy::ModsCatalog, Route::Origin) => crate::routes::cache_url(url).is_some(),
            (SourcePolicy::ModsCatalog, Route::Mirror) => crate::mods::reserve_url(url)
                .is_some_and(|reserve| crate::routes::cache_url(&reserve).is_some()),
            (SourcePolicy::ModsCatalog, Route::Public) => false,
            (_, route) => route == Route::Mirror,
        }
    }

    async fn send(
        &self,
        source: SourcePolicy,
        url: &Url,
        route: Route,
        from: u64,
        cache: bool,
    ) -> Result<reqwest::Response, Failure> {
        let request = match &*self.routes {
            Routes::Public(clients, public) => {
                let client = clients.get(&source).ok_or_else(|| {
                    Failure::Fatal(LauncherError::internal(
                        "There’s no client for this source.",
                    ))
                })?;
                match route {
                    Route::Origin if source == SourcePolicy::ModsCatalog => {
                        client.cached_get(url, cache)
                    }
                    Route::Origin => client.get(url),
                    Route::Public => self
                        .public
                        .url_for(source, url)
                        .map(|copy| public.get(copy))
                        .ok_or_else(crate::net::untrusted_url),
                    // The catalog's reserve: our server instead of R2.
                    Route::Mirror if source == SourcePolicy::ModsCatalog => {
                        match crate::mods::reserve_url(url) {
                            Some(reserve) => client.cached_get(&reserve, cache),
                            None => Err(crate::net::untrusted_url()),
                        }
                    }
                    Route::Mirror => client.mirror_get(url, cache),
                }
                .map_err(Failure::Fatal)?
            }
            #[cfg(test)]
            Routes::Loopback(client) => {
                let url = match route {
                    Route::Origin => url.clone(),
                    Route::Mirror => self.routing.mirror_url(url).ok_or_else(|| {
                        Failure::Fatal(LauncherError::internal(
                            "The mirror doesn’t have this file.",
                        ))
                    })?,
                    Route::Public => self.public.url_for(source, url).ok_or_else(|| {
                        Failure::Fatal(LauncherError::internal(
                            "The mirror doesn’t have this file.",
                        ))
                    })?,
                };
                if !is_loopback(&url) {
                    return Err(Failure::Fatal(crate::net::untrusted_url()));
                }
                client.get(url)
            }
        };
        let request = if from > 0 {
            request.header(reqwest::header::RANGE, format!("bytes={from}-"))
        } else {
            request
        };
        crate::connectivity::send(request)
            .await
            .map_err(|e| match e.error() {
                Some(error) => classify(error),
                None => Failure::transient(e.launcher_error()),
            })
    }
}

/// Transport errors: a refused redirect is a policy violation, everything else
/// (connect, timeout, reset, truncated body) is worth another attempt.
pub fn classify(error: &reqwest::Error) -> Failure {
    let mapped = net::map_transport_error(error);
    if error.is_redirect() || error.is_builder() {
        Failure::Fatal(mapped)
    } else {
        Failure::transient(mapped)
    }
}

/// Whether a `206` answers the request for bytes `from..` of a file of
/// `size` bytes exactly: `Content-Range: bytes <from>-<size - 1>/<size>`.
pub fn range_matches(value: Option<&str>, from: u64, size: u64) -> bool {
    let number = |text: &str| {
        (!text.is_empty() && text.len() <= 20 && text.bytes().all(|b| b.is_ascii_digit()))
            .then(|| text.parse::<u64>().ok())
            .flatten()
    };
    let Some(rest) = value.and_then(|v| v.trim().strip_prefix("bytes ")) else {
        return false;
    };
    let Some((span, total)) = rest.split_once('/') else {
        return false;
    };
    let Some((start, end)) = span.split_once('-') else {
        return false;
    };
    from < size
        && number(start) == Some(from)
        && number(end) == Some(size - 1)
        && number(total) == Some(size)
}

/// `Retry-After` as delta-seconds or an HTTP date; past dates mean "now".
pub fn parse_retry_after(value: &str, now: DateTime<Utc>) -> Option<Duration> {
    let value = value.trim();
    if let Ok(seconds) = value.parse::<u64>() {
        return Some(Duration::from_secs(seconds));
    }
    let date = DateTime::parse_from_rfc2822(value).ok()?;
    let delta = date.with_timezone(&Utc) - now;
    Some(delta.to_std().unwrap_or(Duration::ZERO))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn retry_after_forms() {
        let now = DateTime::parse_from_rfc3339("2026-10-17T00:00:00Z")
            .unwrap()
            .with_timezone(&Utc);
        assert_eq!(parse_retry_after("7", now), Some(Duration::from_secs(7)));
        assert_eq!(
            parse_retry_after("Sat, 17 Oct 2026 00:00:30 GMT", now),
            Some(Duration::from_secs(30))
        );
        assert_eq!(
            parse_retry_after("Fri, 16 Oct 2026 00:00:00 GMT", now),
            Some(Duration::ZERO)
        );
        assert_eq!(parse_retry_after("soon", now), None);
        assert_eq!(parse_retry_after("-5", now), None);
    }

    #[test]
    fn only_the_asked_range_of_the_whole_file_is_accepted() {
        assert!(range_matches(
            Some("bytes 1000-1913008/1913009"),
            1000,
            1_913_009
        ));
        assert!(range_matches(Some(" bytes 5-9/10 "), 5, 10));
        for bad in [
            None,
            Some(""),
            Some("bytes 5-9/*"),
            Some("bytes 4-9/10"),
            Some("bytes 5-8/10"),
            Some("bytes 5-9/11"),
            Some("bytes */10"),
            Some("items 5-9/10"),
            Some("bytes +5-9/10"),
            Some("bytes 5-9/10/10"),
            Some("bytes 5 - 9/10"),
            Some("bytes 05-9/10x"),
            Some("bytes 5-99999999999999999999999/10"),
        ] {
            assert!(!range_matches(bad, 5, 10), "{bad:?}");
        }
        assert!(!range_matches(Some("bytes 10-9/10"), 10, 10));
    }

    #[tokio::test]
    async fn production_routes_refuse_urls_outside_the_source() {
        let transport = HttpTransport::public("test").unwrap();
        for (source, url) in [
            (SourcePolicy::MojangArtifacts, "https://api.adoptium.net/x"),
            (
                SourcePolicy::Adoptium,
                "https://libraries.minecraft.net/x.jar",
            ),
            (
                SourcePolicy::MojangArtifacts,
                "http://libraries.minecraft.net/x.jar",
            ),
            (SourcePolicy::MojangArtifacts, "https://127.0.0.1/x"),
        ] {
            let result = transport
                .open(source, &Url::parse(url).unwrap(), Route::Origin, 0, false)
                .await;
            assert!(matches!(result, Err(Failure::Fatal(_))), "{url}");
        }
    }

    /// Every source an installation downloads from has its client: a phone's Java once
    /// went to the downloader without one and every install needing it stopped.
    #[tokio::test]
    async fn every_install_source_has_a_client() {
        let transport = HttpTransport::public("test").unwrap();
        for source in [
            SourcePolicy::MojangMetadata,
            SourcePolicy::MojangArtifacts,
            SourcePolicy::Adoptium,
            SourcePolicy::PhoneJava,
            SourcePolicy::ModLoaders,
            SourcePolicy::ModsCatalog,
            SourcePolicy::ExtraVersions,
            SourcePolicy::RtxRemix,
            SourcePolicy::LinuxArm,
            // A Studio mod's filming world.
            SourcePolicy::Filming,
        ] {
            // A URL the source refuses: the answer is its refusal, not a missing client.
            let result = transport
                .open(
                    source,
                    &Url::parse("https://127.0.0.1/x").unwrap(),
                    Route::Origin,
                    0,
                    false,
                )
                .await;
            match result {
                Err(Failure::Fatal(error)) => {
                    assert_ne!(error.code, crate::error::ErrorCode::Internal, "{source:?}")
                }
                _ => panic!("{source:?} took a URL it does not allow"),
            }
        }
    }

    #[tokio::test]
    async fn an_origin_only_transport_has_one_source_and_no_mirror() {
        let transport = HttpTransport::origin_only(SourcePolicy::SkinsMod, "test").unwrap();
        assert!(!transport.routing().mirror_allowed());
        assert_eq!(transport.routing().first("github.com"), Route::Origin);
        for (source, url) in [
            (
                SourcePolicy::SkinsMod,
                "https://piston-data.mojang.com/x.jar",
            ),
            (SourcePolicy::Adoptium, "https://github.com/x/y.jar"),
        ] {
            let result = transport
                .open(source, &Url::parse(url).unwrap(), Route::Origin, 0, false)
                .await;
            assert!(matches!(result, Err(Failure::Fatal(_))), "{url}");
        }
    }
}
