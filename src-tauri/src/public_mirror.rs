//! Public mirrors of game files: mirrors run by others for players
//! whom Mojang's and the loaders' hosts serve badly. One for now, BMCLAPI
//! ([`HOST`]), whose servers are in China.
//!
//! - Only for players whose address is in [`SERVED_IN`]. The country comes
//!   from our update server ([`COUNTRY_URL`]), which says what Cloudflare saw
//!   and nothing else; it is kept for the next start, and until it is known
//!   the mirror is not asked. From an edge there is no answer, so the kept
//!   one stays.
//! - Only files whose SHA-1 and size the launcher already knows: client jars,
//!   libraries, asset objects and the loaders' Maven jars. Version lists and
//!   any other metadata never come from it.
//! - Its URL comes from a fixed table ([`url_for`]); the origin URL is checked
//!   against its source's allowlist first, and its path must be plain.
//! - It answers with redirects to volunteers' nodes, so its client follows up
//!   to [`crate::net::MAX_REDIRECTS`] hops to any HTTPS name ([`hop_allowed`])
//!   that resolves to public addresses only, never to an IP literal, without
//!   cookies or credentials. The executor reads no more than the file's size
//!   and checks its hash; a file that does not match counts as the mirror's
//!   failure and comes from the next source.
//! - It allows few requests ([`Limits`]): the launcher keeps under the limits
//!   its answers state, rests until they reset when one is used up or it
//!   answers 429, and meanwhile the files come from the next source.
//! - The player turns it off in Settings → Network; "Origin only" turns it
//!   off too. The download manager names it while it serves files.

use std::collections::VecDeque;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, LazyLock, Mutex};
use std::time::{Duration, Instant};

use url::Url;

use crate::net::{PublicClient, SourcePolicy};
use crate::storage::paths::DataRoot;

/// BMCLAPI's download host.
pub const HOST: &str = "bmclapi2.bangbang93.com";
const BASE: &str = "https://bmclapi2.bangbang93.com/";
/// Its page, linked where the launcher names it.
pub const ABOUT: &str = "https://bmclapidoc.bangbang93.com/";

/// Where a player's address must be for the mirror to be asked (the owner,
/// 2026-11-14): its servers are in China, and from elsewhere ours are nearer.
pub const SERVED_IN: &[&str] = &["CN"];
/// What our update server answers about the player's address: the country
/// Cloudflare saw, two characters, or nothing. Always Cloudflare's name: an
/// edge cannot tell.
pub const COUNTRY_PATH: &str = "/v1/country";
pub const COUNTRY_URL: &str = "https://upd.lapi.sh/v1/country";
/// Where the last answer is kept.
const COUNTRY_KEPT: &str = "shared/country";

/// How long a served file keeps the mirror named in the download manager.
pub const NAMED_FOR: Duration = Duration::from_secs(600);
/// The longest rest its answers can ask for.
const MAX_REST: Duration = Duration::from_secs(3600);

/// The mirror's path for an origin URL, by the table of the hosts it copies:
/// Mojang's artifact hosts keep their paths, asset objects go under
/// `/assets/`, libraries and the loaders' Maven files under `/maven/`.
fn table(url: &Url) -> Option<String> {
    let path = url.path();
    let maven = |rest: &str| format!("maven{rest}");
    match url.host_str()? {
        "piston-data.mojang.com" | "launcher.mojang.com" => Some(path[1..].to_owned()),
        "resources.download.minecraft.net" => Some(format!("assets{path}")),
        "libraries.minecraft.net" | "maven.fabricmc.net" | "maven.minecraftforge.net" => {
            Some(maven(path))
        }
        "files.minecraftforge.net" => path
            .strip_prefix("/maven/")
            .map(|p| maven(&format!("/{p}"))),
        "maven.neoforged.net" => path
            .strip_prefix("/releases/")
            .map(|p| maven(&format!("/{p}"))),
        _ => None,
    }
}

/// A path of plain segments: letters, digits and `.`, `_`, `-`, `+`, none
/// empty, `.` or `..`.
fn plain(path: &str) -> bool {
    !path.is_empty()
        && path.len() <= 512
        && path.split('/').all(|segment| {
            !segment.is_empty()
                && segment != "."
                && segment != ".."
                && segment
                    .bytes()
                    .all(|b| b.is_ascii_alphanumeric() || matches!(b, b'.' | b'_' | b'-' | b'+'))
        })
}

/// Whether a redirect of the mirror may go to `url`: HTTPS to a name (never
/// an IP literal), without credentials. The resolver lets it reach public
/// addresses only.
pub fn hop_allowed(url: &Url) -> bool {
    url.scheme() == "https"
        && url.username().is_empty()
        && url.password().is_none()
        && matches!(url.host(), Some(url::Host::Domain(name))
            if name.contains('.') && name.len() <= 253 && !name.ends_with('.'))
}

/// The limits the mirror states (`x-ratelimit-*-short` and `-long`), and the
/// requests the launcher made within them.
struct Limits {
    short_base: (u32, Duration),
    long_base: (u32, Duration),
    max_rest: Duration,
    short: (u32, Duration),
    long: (u32, Duration),
    asked: VecDeque<Instant>,
    rest_until: Option<Instant>,
}

/// What it states today: 10 a minute and 1000 an hour. Answers may make the
/// limits stricter, never looser: they come from whichever node answered
/// last, a volunteer's included.
const SHORT: (u32, Duration) = (10, Duration::from_secs(60));
const LONG: (u32, Duration) = (1000, Duration::from_secs(3600));

/// Built-in default policy (`shared/public-mirror.json`), overridden by signed data
/// (`public-mirror`) when valid and not expired.
const BUILT_IN_POLICY: &str = include_str!("../../shared/public-mirror.json");

#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct Policy {
    pub enabled: bool,
    pub countries: Vec<String>,
    pub short: (u32, Duration),
    pub long: (u32, Duration),
    pub max_rest: Duration,
}

impl Default for Policy {
    fn default() -> Self {
        Self {
            enabled: true,
            countries: SERVED_IN.iter().map(|c| (*c).to_owned()).collect(),
            short: SHORT,
            long: LONG,
            max_rest: MAX_REST,
        }
    }
}

pub(crate) fn policy_of(value: &serde_json::Value) -> Option<Policy> {
    let object = value.as_object()?;
    let allowed = [
        "about",
        "enabled",
        "countries",
        "shortCount",
        "shortSeconds",
        "longCount",
        "longSeconds",
        "maxRestSeconds",
    ];
    if object.keys().any(|k| !allowed.contains(&k.as_str())) {
        return None;
    }
    let enabled = object.get("enabled")?.as_bool()?;
    let raw_countries = object.get("countries")?.as_array()?;
    if raw_countries.len() > 64 {
        return None;
    }
    let mut countries = Vec::with_capacity(raw_countries.len());
    let mut seen = std::collections::BTreeSet::new();
    for entry in raw_countries {
        let code = entry.as_str()?;
        if code.len() != 2 || !code.bytes().all(|b| b.is_ascii_uppercase()) || !seen.insert(code) {
            return None;
        }
        countries.push(code.to_owned());
    }
    let bounded = |field: &str, range: std::ops::RangeInclusive<u64>| -> Option<u64> {
        object.get(field)?.as_u64().filter(|v| range.contains(v))
    };
    let short_count = bounded("shortCount", 1..=200)? as u32;
    let short_seconds = bounded("shortSeconds", 10..=600)?;
    let long_count = bounded("longCount", 10..=5_000)? as u32;
    let long_seconds = bounded("longSeconds", 60..=86_400)?;
    let max_rest_seconds = bounded("maxRestSeconds", 60..=86_400)?;
    if long_seconds < short_seconds || long_count < short_count {
        return None;
    }
    Some(Policy {
        enabled,
        countries,
        short: (short_count, Duration::from_secs(short_seconds)),
        long: (long_count, Duration::from_secs(long_seconds)),
        max_rest: Duration::from_secs(max_rest_seconds),
    })
}

fn built_in_policy() -> Policy {
    serde_json::from_str::<serde_json::Value>(BUILT_IN_POLICY)
        .ok()
        .and_then(|v| policy_of(&v))
        .unwrap_or_default()
}

fn active_policy() -> Policy {
    crate::signed_data::current(crate::signed_data::PUBLIC_MIRROR)
        .and_then(|v| policy_of(&v))
        .unwrap_or_else(built_in_policy)
}

impl Default for Limits {
    fn default() -> Self {
        Self::from_policy(&built_in_policy())
    }
}

impl Limits {
    fn from_policy(policy: &Policy) -> Self {
        Self {
            short_base: policy.short,
            long_base: policy.long,
            max_rest: policy.max_rest,
            short: policy.short,
            long: policy.long,
            asked: VecDeque::new(),
            rest_until: None,
        }
    }

    fn apply_policy(&mut self, policy: &Policy) {
        self.short_base = policy.short;
        self.long_base = policy.long;
        self.max_rest = policy.max_rest;
        self.short = policy.short;
        self.long = policy.long;
    }

    /// Whether a request would be within the limits now.
    fn ready(&mut self, now: Instant) -> bool {
        let fits = self.take(now);
        if fits {
            self.asked.pop_back();
        }
        fits
    }

    fn take(&mut self, now: Instant) -> bool {
        if self.rest_until.is_some_and(|until| until > now) {
            return false;
        }
        self.rest_until = None;
        let window = self.long.1.max(self.short.1);
        while self
            .asked
            .front()
            .is_some_and(|at| now.duration_since(*at) >= window)
        {
            self.asked.pop_front();
        }
        let within = |span: Duration| {
            self.asked
                .iter()
                .filter(|at| now.duration_since(**at) < span)
                .count()
        };
        if within(self.short.1) >= self.short.0 as usize
            || within(self.long.1) >= self.long.0 as usize
        {
            return false;
        }
        self.asked.push_back(now);
        true
    }

    /// Takes what an answer says about the limits: a used-up one, or a 429,
    /// rests the mirror until it resets.
    fn answered(&mut self, status: u16, headers: &reqwest::header::HeaderMap, now: Instant) {
        let number = |name: &str| {
            headers
                .get(name)
                .and_then(|v| v.to_str().ok())
                .and_then(|v| v.trim().parse::<u64>().ok())
        };
        let mut rest = None;
        let short_base = self.short_base;
        let long_base = self.long_base;
        for (kind, limit, base) in [
            ("short", &mut self.short, short_base),
            ("long", &mut self.long, long_base),
        ] {
            let reset = number(&format!("x-ratelimit-reset-{kind}"))
                .filter(|s| (1..=86_400).contains(s))
                .map(Duration::from_secs);
            if let (Some(count), Some(window)) = (
                number(&format!("x-ratelimit-limit-{kind}")).filter(|n| (1..=100_000).contains(n)),
                reset,
            ) {
                *limit = ((count as u32).min(base.0), window.max(base.1));
            }
            if number(&format!("x-ratelimit-remaining-{kind}")) == Some(0) {
                rest = rest.max(Some(reset.unwrap_or(limit.1)));
            }
        }
        if status == 429 {
            let after = number("retry-after")
                .map(Duration::from_secs)
                .unwrap_or(self.short.1);
            rest = rest.max(Some(after));
        }
        if let Some(rest) = rest {
            let until = now + rest.min(self.max_rest);
            self.rest_until = self.rest_until.max(Some(until));
        }
    }
}

/// One public mirror: where it is, whether the player allows it, its limits,
/// and when it last served a file.
pub struct PublicMirror {
    base: Url,
    map: fn(&Url) -> Option<String>,
    enabled: AtomicBool,
    /// The player's address is where it serves (and server policy allows it).
    here: AtomicBool,
    country: Mutex<Option<String>>,
    limits: Mutex<Limits>,
    served: Mutex<Option<Instant>>,
}

static SHARED: LazyLock<Arc<PublicMirror>> =
    LazyLock::new(|| Arc::new(PublicMirror::new(BASE, table)));

/// The launcher's public mirror; tests make their own.
pub fn shared() -> Arc<PublicMirror> {
    Arc::clone(&SHARED)
}

/// A mirror that is never asked: transports of one source and the tests'.
pub fn off() -> Arc<PublicMirror> {
    let mirror = PublicMirror::new(BASE, table);
    mirror.set_enabled(false);
    Arc::new(mirror)
}

impl PublicMirror {
    /// `base` is its root, `map` its path for an origin URL.
    pub fn new(base: &str, map: fn(&Url) -> Option<String>) -> Self {
        let policy = active_policy();
        Self {
            base: Url::parse(base).expect("public mirror base URL"),
            map,
            enabled: AtomicBool::new(true),
            here: AtomicBool::new(false),
            country: Mutex::new(None),
            limits: Mutex::new(Limits::from_policy(&policy)),
            served: Mutex::new(None),
        }
    }

    pub fn set_enabled(&self, on: bool) {
        self.enabled.store(on, Ordering::Relaxed);
    }

    /// The player allows it and their address is where it serves.
    pub fn enabled(&self) -> bool {
        self.enabled.load(Ordering::Relaxed) && self.here.load(Ordering::Relaxed)
    }

    /// Refreshes served countries and rate-limit ceilings from signed policy.
    pub fn apply_policy(&self) {
        self.apply_policy_with(&active_policy());
    }

    pub(crate) fn apply_policy_with(&self, policy: &Policy) {
        let code = self
            .country
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner)
            .clone();
        let allowed = policy.enabled
            && code
                .as_deref()
                .is_some_and(|c| policy.countries.iter().any(|allowed| allowed == c));
        self.here.store(allowed, Ordering::Relaxed);
        self.limits().apply_policy(policy);
    }

    /// The country of the player's address, as [`country`] read it.
    pub fn set_country(&self, code: &str) {
        *self
            .country
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner) = Some(code.to_owned());
        self.apply_policy();
    }

    /// The country of the player's address, once it is known.
    pub fn country(&self) -> Option<String> {
        self.country
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner)
            .clone()
    }

    /// The mirror's URL for a file of `source` at `url`, if it copies it.
    pub fn url_for(&self, source: SourcePolicy, url: &Url) -> Option<Url> {
        if !matches!(
            source,
            SourcePolicy::MojangArtifacts | SourcePolicy::ModLoaders
        ) || url.query().is_some()
            || url.fragment().is_some()
        {
            return None;
        }
        #[cfg(test)]
        let checked = source.allows(url) || url.host_str() == Some("127.0.0.1");
        #[cfg(not(test))]
        let checked = source.allows(url);
        if !checked {
            return None;
        }
        let path = (self.map)(url).filter(|p| plain(p))?;
        self.base.join(&path).ok()
    }

    /// Whether a file of `source` at `url` with a known SHA-1 may come from
    /// the mirror at all.
    pub fn copies(&self, source: SourcePolicy, url: &Url, sha1: bool) -> bool {
        sha1 && self.enabled() && self.url_for(source, url).is_some()
    }

    /// Whether it may be asked now: on, not resting, within the limits.
    pub fn ready(&self) -> bool {
        self.enabled() && self.limits().ready(Instant::now())
    }

    /// Takes one request within the limits; `false` while it rests or the
    /// limits are used up.
    pub fn take(&self) -> bool {
        self.limits().take(Instant::now())
    }

    /// What it answered, for its limits.
    pub fn answered(&self, status: u16, headers: &reqwest::header::HeaderMap) {
        self.limits().answered(status, headers, Instant::now());
    }

    /// It served a file; `true` when it was not named before.
    pub fn served(&self) -> bool {
        let now = Instant::now();
        let mut served = self
            .served
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner);
        let was = served.is_some_and(|at| now.duration_since(at) < NAMED_FOR);
        *served = Some(now);
        !was
    }

    /// Whether it served a file within [`NAMED_FOR`]: the download manager
    /// names it then.
    pub fn in_use(&self) -> bool {
        self.enabled()
            && self
                .served
                .lock()
                .unwrap_or_else(std::sync::PoisonError::into_inner)
                .is_some_and(|at| at.elapsed() < NAMED_FOR)
    }

    fn limits(&self) -> std::sync::MutexGuard<'_, Limits> {
        self.limits
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner)
    }
}

/// The country in an answer of [`COUNTRY_URL`]: two capital letters or
/// digits (Cloudflare's `XX` and `T1` included), else nothing.
pub fn country(body: &[u8]) -> Option<String> {
    let text = std::str::from_utf8(body)
        .ok()?
        .trim_end_matches(['\n', '\r']);
    let bytes = text.as_bytes();
    (bytes.len() == 2
        && bytes[0].is_ascii_uppercase()
        && (bytes[1].is_ascii_uppercase() || bytes[1].is_ascii_digit()))
    .then(|| text.to_owned())
}

fn country_path(root: &DataRoot) -> Option<std::path::PathBuf> {
    crate::download::resolve_managed_path(root, COUNTRY_KEPT).ok()
}

/// The country kept from before, if it reads as one.
fn kept_country(root: &DataRoot) -> Option<String> {
    let file = std::fs::File::open(country_path(root)?).ok()?;
    let mut kept = Vec::new();
    std::io::Read::read_to_end(&mut std::io::Read::take(file, 8), &mut kept).ok()?;
    country(&kept)
}

/// How long a persisted country code stays fresh before re-querying `COUNTRY_URL`.
const COUNTRY_FRESH: Duration = Duration::from_secs(24 * 3600);

/// Whether the country kept on disk was refreshed within [`COUNTRY_FRESH`].
pub fn country_fresh(root: &DataRoot) -> bool {
    let Some(path) = country_path(root) else {
        return false;
    };
    let Ok(modified) = std::fs::metadata(path).and_then(|m| m.modified()) else {
        return false;
    };
    modified.elapsed().is_ok_and(|age| age < COUNTRY_FRESH)
}

/// The country kept from before, read once at start.
pub fn load_country(root: &DataRoot) {
    if let Some(code) = kept_country(root) {
        shared().set_country(&code);
    }
}

/// Asks our update server where the player's address is, and keeps the
/// answer. Nothing changes when it cannot answer or says nothing.
pub async fn learn_country(root: Option<&DataRoot>, client: &PublicClient) {
    let Ok(url) = SourcePolicy::Routes.check(COUNTRY_URL) else {
        return;
    };
    let Ok(request) = client.get(&url) else {
        return;
    };
    let request = request
        .header(reqwest::header::CACHE_CONTROL, "no-cache")
        .timeout(Duration::from_secs(15));
    let Ok((status, _, body)) = client.get_bounded(request, 16).await else {
        return;
    };
    if status != reqwest::StatusCode::OK {
        return;
    }
    let Some(code) = country(&body) else {
        return;
    };
    shared().set_country(&code);
    if let Some(path) = root.and_then(country_path)
        && path
            .parent()
            .is_some_and(|dir| std::fs::create_dir_all(dir).is_ok())
    {
        let _ = crate::storage::atomic::write(&path, code.as_bytes());
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn url(s: &str) -> Url {
        Url::parse(s).unwrap()
    }

    #[test]
    fn the_table_maps_known_hosts_and_nothing_else() {
        let mirror = PublicMirror::new(BASE, table);
        let art = SourcePolicy::MojangArtifacts;
        let loaders = SourcePolicy::ModLoaders;
        for (source, from, to) in [
            (
                art,
                "https://piston-data.mojang.com/v1/objects/0123abcd/client.jar",
                "https://bmclapi2.bangbang93.com/v1/objects/0123abcd/client.jar",
            ),
            (
                art,
                "https://resources.download.minecraft.net/bd/bdf48ef6b5d0d23bbb02e17d04865216179f510a",
                "https://bmclapi2.bangbang93.com/assets/bd/bdf48ef6b5d0d23bbb02e17d04865216179f510a",
            ),
            (
                art,
                "https://libraries.minecraft.net/com/mojang/brigadier/1.0.18/brigadier-1.0.18.jar",
                "https://bmclapi2.bangbang93.com/maven/com/mojang/brigadier/1.0.18/brigadier-1.0.18.jar",
            ),
            (
                loaders,
                "https://maven.fabricmc.net/net/fabricmc/fabric-loader/0.16.9/fabric-loader-0.16.9.jar",
                "https://bmclapi2.bangbang93.com/maven/net/fabricmc/fabric-loader/0.16.9/fabric-loader-0.16.9.jar",
            ),
            (
                loaders,
                "https://maven.minecraftforge.net/net/minecraftforge/forge/1.20.1-47.3.0/forge-1.20.1-47.3.0-installer.jar",
                "https://bmclapi2.bangbang93.com/maven/net/minecraftforge/forge/1.20.1-47.3.0/forge-1.20.1-47.3.0-installer.jar",
            ),
            (
                loaders,
                "https://files.minecraftforge.net/maven/net/minecraftforge/forge/x/forge-x.jar",
                "https://bmclapi2.bangbang93.com/maven/net/minecraftforge/forge/x/forge-x.jar",
            ),
            (
                loaders,
                "https://maven.neoforged.net/releases/net/neoforged/neoforge/21.1.77/neoforge-21.1.77-installer.jar",
                "https://bmclapi2.bangbang93.com/maven/net/neoforged/neoforge/21.1.77/neoforge-21.1.77-installer.jar",
            ),
        ] {
            assert_eq!(
                mirror.url_for(source, &url(from)).as_ref().map(Url::as_str),
                Some(to),
                "{from}"
            );
        }
        for (source, from) in [
            // Metadata never.
            (
                SourcePolicy::MojangMetadata,
                "https://piston-meta.mojang.com/mc/game/version_manifest_v2.json",
            ),
            (loaders, "https://meta.fabricmc.net/v2/versions/loader"),
            // Hosts it does not copy, or another source's.
            (
                loaders,
                "https://maven.quiltmc.org/repository/release/x.jar",
            ),
            (loaders, "https://maven.legacyfabric.net/x/y.jar"),
            (art, "https://maven.fabricmc.net/net/x.jar"),
            (SourcePolicy::Adoptium, "https://github.com/x/y.zip"),
            (
                SourcePolicy::ModsCatalog,
                "https://piston-data.mojang.com/x.jar",
            ),
            // Not the origin's own address.
            (art, "http://piston-data.mojang.com/v1/x.jar"),
            (art, "https://piston-data.mojang.com:8443/v1/x.jar"),
            (art, "https://u:p@piston-data.mojang.com/v1/x.jar"),
            (art, "https://evil.example/v1/x.jar"),
            // Queries, odd paths, junk.
            (art, "https://piston-data.mojang.com/v1/x.jar?redirect=evil"),
            (art, "https://piston-data.mojang.com/v1/x.jar#f"),
            (art, "https://piston-data.mojang.com/v1//x.jar"),
            (art, "https://piston-data.mojang.com/v1/a%2Fb.jar"),
            (art, "https://piston-data.mojang.com/"),
            (art, "https://libraries.minecraft.net/a/b%00.jar"),
            (art, "https://libraries.minecraft.net/a/b c.jar"),
            (art, "https://libraries.minecraft.net/a/b\u{430}.jar"),
            (loaders, "https://maven.neoforged.net/other/x.jar"),
            (loaders, "https://files.minecraftforge.net/net/x.jar"),
        ] {
            assert_eq!(mirror.url_for(source, &url(from)), None, "{from}");
        }
        let long = format!("https://libraries.minecraft.net/{}.jar", "a".repeat(600));
        assert_eq!(mirror.url_for(art, &url(&long)), None);
    }

    #[test]
    fn only_known_hashes_and_only_while_on() {
        let mirror = PublicMirror::new(BASE, table);
        mirror.set_country("CN");
        let jar = url("https://libraries.minecraft.net/a/b/1/b-1.jar");
        let art = SourcePolicy::MojangArtifacts;
        assert!(mirror.copies(art, &jar, true));
        assert!(!mirror.copies(art, &jar, false), "a SHA-256 file");
        mirror.set_enabled(false);
        assert!(!mirror.copies(art, &jar, true));
        assert!(!off().copies(art, &jar, true));
    }

    #[test]
    fn redirects_go_to_https_names_only() {
        for good in [
            "https://bmclapi18.sakura.sld.tw:443/download/abc?name=x&s=y&e=z",
            "https://node.example.com:4000/download/abc",
            "https://mirrors.cernet.edu.cn/bmclapi/net/x.jar",
        ] {
            assert!(hop_allowed(&url(good)), "{good}");
        }
        for bad in [
            "http://node.example.com/x",
            "https://127.0.0.1/x",
            "https://10.0.0.1/x",
            "https://[::1]/x",
            "https://192.168.1.1:8443/x",
            "https://localhost/x",
            "https://u:p@node.example.com/x",
            "https://node.example.com./x",
            "ftp://node.example.com/x",
            "file:///etc/passwd",
        ] {
            assert!(!hop_allowed(&url(bad)), "{bad}");
        }
    }

    fn headers(pairs: &[(&'static str, &str)]) -> reqwest::header::HeaderMap {
        let mut map = reqwest::header::HeaderMap::new();
        for (name, value) in pairs {
            map.insert(*name, value.parse().unwrap());
        }
        map
    }

    #[test]
    fn the_launcher_keeps_under_the_stated_limits() {
        let mut limits = Limits::default();
        let start = Instant::now();
        for _ in 0..10 {
            assert!(limits.take(start));
        }
        assert!(!limits.take(start), "the 11th within a minute");
        assert!(limits.take(start + Duration::from_secs(60)));
        // A stricter long limit, as an answer states it.
        let mut limits = Limits::default();
        limits.answered(
            302,
            &headers(&[
                ("x-ratelimit-limit-long", "3"),
                ("x-ratelimit-reset-long", "3600"),
            ]),
            start,
        );
        for _ in 0..3 {
            assert!(limits.take(start));
        }
        assert!(!limits.take(start + Duration::from_secs(120)));
        assert!(limits.take(start + Duration::from_secs(3600)));
    }

    #[test]
    fn an_answer_never_loosens_the_limits() {
        // A volunteer's node answers last, after the redirect: it may try to
        // raise the limits to have every player ask at full speed.
        let start = Instant::now();
        let mut limits = Limits::default();
        limits.answered(
            200,
            &headers(&[
                ("x-ratelimit-limit-short", "100000"),
                ("x-ratelimit-reset-short", "1"),
                ("x-ratelimit-limit-long", "100000"),
                ("x-ratelimit-reset-long", "1"),
            ]),
            start,
        );
        assert_eq!(limits.short, SHORT);
        assert_eq!(limits.long, LONG);
        for _ in 0..10 {
            assert!(limits.take(start));
        }
        assert!(!limits.take(start + Duration::from_secs(2)));
        // Stricter numbers and longer windows are taken.
        limits.answered(
            200,
            &headers(&[
                ("x-ratelimit-limit-short", "5"),
                ("x-ratelimit-reset-short", "120"),
            ]),
            start,
        );
        assert_eq!(limits.short, (5, Duration::from_secs(120)));
    }

    #[test]
    fn a_used_up_limit_or_429_rests_the_mirror_until_it_resets() {
        let start = Instant::now();
        let mut limits = Limits::default();
        limits.answered(
            302,
            &headers(&[
                ("x-ratelimit-remaining-short", "0"),
                ("x-ratelimit-reset-short", "30"),
            ]),
            start,
        );
        assert!(!limits.take(start + Duration::from_secs(29)));
        assert!(limits.take(start + Duration::from_secs(30)));
        let mut limits = Limits::default();
        limits.answered(429, &headers(&[("retry-after", "120")]), start);
        assert!(!limits.take(start + Duration::from_secs(119)));
        assert!(limits.take(start + Duration::from_secs(120)));
        // A 429 without a word rests for the short window.
        let mut limits = Limits::default();
        limits.answered(429, &headers(&[]), start);
        assert!(!limits.take(start + Duration::from_secs(59)));
        assert!(limits.take(start + Duration::from_secs(60)));
        // Junk or huge numbers: at most an hour, and junk limits are ignored.
        let mut limits = Limits::default();
        limits.answered(
            429,
            &headers(&[
                ("retry-after", "99999999999"),
                ("x-ratelimit-limit-short", "0"),
                ("x-ratelimit-limit-long", "junk"),
                ("x-ratelimit-reset-short", "-5"),
            ]),
            start,
        );
        assert!(!limits.take(start + Duration::from_secs(3599)));
        assert!(limits.take(start + Duration::from_secs(3600)));
        assert_eq!(limits.short.0, 10);
        assert_eq!(limits.long.0, 1000);
    }

    #[test]
    fn it_is_named_while_it_serves() {
        let mirror = PublicMirror::new(BASE, table);
        mirror.set_country("CN");
        assert!(!mirror.in_use());
        assert!(mirror.served(), "newly named");
        assert!(!mirror.served());
        assert!(mirror.in_use());
        mirror.set_enabled(false);
        assert!(!mirror.in_use());
    }

    #[test]
    fn only_an_address_in_china_asks_it() {
        let mirror = PublicMirror::new(BASE, table);
        let jar = url("https://libraries.minecraft.net/a/b/1/b-1.jar");
        let art = SourcePolicy::MojangArtifacts;
        assert!(
            !mirror.copies(art, &jar, true),
            "not until the country is known"
        );
        assert!(!mirror.ready());
        mirror.set_country("CN");
        assert!(mirror.copies(art, &jar, true));
        assert!(mirror.ready());
        for elsewhere in ["RU", "HK", "TW", "DE", "XX", "T1", "cn", ""] {
            mirror.set_country(elsewhere);
            assert!(!mirror.copies(art, &jar, true), "{elsewhere}");
            assert!(!mirror.ready(), "{elsewhere}");
        }
        // The player's switch still wins.
        mirror.set_country("CN");
        mirror.set_enabled(false);
        assert!(!mirror.copies(art, &jar, true));
    }

    #[test]
    fn the_answer_about_the_country_is_two_characters_or_nothing() {
        assert_eq!(country(b"CN\n").as_deref(), Some("CN"));
        assert_eq!(country(b"RU").as_deref(), Some("RU"));
        assert_eq!(country(b"T1\r\n").as_deref(), Some("T1"));
        assert_eq!(country(b"XX\n").as_deref(), Some("XX"));
        for junk in [
            &b""[..],
            b"\n",
            b"cn",
            b"C",
            b"CHN",
            b"1N",
            b" CN",
            b"CN ",
            b"C\nN",
            b"<html>",
            b"\xff\xfe",
        ] {
            assert_eq!(country(junk), None, "{junk:?}");
        }
    }

    #[test]
    fn the_country_is_kept_for_the_next_start() {
        let dir = tempfile::tempdir().unwrap();
        let root = DataRoot::new(dir.path().to_path_buf()).unwrap();
        assert_eq!(kept_country(&root), None, "nothing kept yet");
        let path = country_path(&root).unwrap();
        std::fs::create_dir_all(path.parent().unwrap()).unwrap();
        std::fs::write(&path, b"CN").unwrap();
        assert_eq!(kept_country(&root).as_deref(), Some("CN"));
        for junk in [&b"CN and a long tail"[..], b"cn", b"\0\0"] {
            std::fs::write(&path, junk).unwrap();
            assert_eq!(kept_country(&root), None, "{junk:?}");
        }
    }

    #[test]
    fn signed_policy_controls_kill_switch_countries_and_rate_ceilings() {
        assert_eq!(built_in_policy(), Policy::default());
        let mirror = PublicMirror::new(BASE, table);
        mirror.set_country("CN");
        assert!(mirror.enabled());

        // Kill-switch turns the mirror off immediately for an already-known CN player.
        let off = policy_of(&serde_json::json!({
            "enabled": false,
            "countries": ["CN"],
            "shortCount": 10,
            "shortSeconds": 60,
            "longCount": 1000,
            "longSeconds": 3600,
            "maxRestSeconds": 3600,
        }))
        .unwrap();
        mirror.apply_policy_with(&off);
        assert!(!mirror.enabled());

        // Re-enabling with an updated country list and tighter ceilings takes effect live.
        let hk = policy_of(&serde_json::json!({
            "enabled": true,
            "countries": ["CN", "HK"],
            "shortCount": 3,
            "shortSeconds": 60,
            "longCount": 50,
            "longSeconds": 3600,
            "maxRestSeconds": 120,
        }))
        .unwrap();
        mirror.apply_policy_with(&hk);
        assert!(mirror.enabled());
        let start = Instant::now();
        let mut limits = Limits::from_policy(&hk);
        for _ in 0..3 {
            assert!(limits.take(start));
        }
        assert!(!limits.take(start));
        limits.answered(429, &headers(&[("retry-after", "600")]), start);
        assert!(!limits.take(start + Duration::from_secs(119)));
        assert!(limits.take(start + Duration::from_secs(120)));

        // Junk / out-of-bounds policies are refused.
        for bad in [
            serde_json::json!({}),
            serde_json::json!({
                "enabled": true, "countries": ["cn"], "shortCount": 10, "shortSeconds": 60,
                "longCount": 1000, "longSeconds": 3600, "maxRestSeconds": 3600
            }),
            serde_json::json!({
                "enabled": true, "countries": ["CN"], "shortCount": 0, "shortSeconds": 60,
                "longCount": 1000, "longSeconds": 3600, "maxRestSeconds": 3600
            }),
            serde_json::json!({
                "enabled": true, "countries": ["CN"], "shortCount": 50, "shortSeconds": 60,
                "longCount": 10, "longSeconds": 3600, "maxRestSeconds": 3600
            }),
            serde_json::json!({
                "enabled": true, "countries": ["CN"], "shortCount": 10, "shortSeconds": 60,
                "longCount": 1000, "longSeconds": 3600, "maxRestSeconds": 3600,
                "host": "evil.example"
            }),
        ] {
            assert!(policy_of(&bad).is_none(), "{bad}");
        }
    }
}
