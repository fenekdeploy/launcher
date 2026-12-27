//! The catalog of servers players add, from monitor.lapi.sh: pages
//! of it by category, filters, search and order, its menu with counts, and
//! one server opened in full. Every line is read through the rules here and
//! one that breaks any of them is left out; icons and banners come from our
//! service only, as data URLs. The servers themselves are asked nothing
//! until the player presses Play. Up to two server ads that fit the
//! filters head the first page, marked as ads, and the catalog does not
//! repeat their addresses there.

use std::collections::{HashMap, HashSet};
use std::time::{Duration, Instant};

use serde::{Deserialize, Serialize};
use serde_json::Value;
use url::Url;

use crate::feed::ads::{self, Kind, ServerAd};
use crate::feed::{FeedProblem, FeedResult};
use crate::net::{PublicClient, SourcePolicy};
use crate::storage::paths::DataRoot;
use crate::sync::lock;

pub mod build;
pub mod builds;
pub mod link_mod;
#[cfg(test)]
mod tests;
pub mod write;

/// monitor.lapi.sh on the way in use.
pub(super) fn base() -> String {
    crate::routes::base(crate::routes::Service::Monitor)
}

/// The menu's categories and the ads' tag keys each gathers, as the
/// service has them (`services/monitor/src/catalog.rs`); `all` is every
/// server.
pub const CATEGORIES: [(&str, &[&str]); 13] = [
    ("all", &[]),
    ("minigames", &["minigames", "parkour"]),
    ("survival", &["survival", "smp", "hardcore", "vanilla"]),
    ("pvp", &["pvp"]),
    ("skyblock", &["skyblock"]),
    ("bedwars", &["bedwars", "skywars"]),
    ("rpg", &["rpg", "quests", "roleplay"]),
    ("lifesteal", &["lifesteal"]),
    ("anarchy", &["anarchy"]),
    ("prison", &["prison", "factions"]),
    ("creative", &["creative"]),
    ("modded", &["modded"]),
    ("economy", &["economy"]),
];
pub const SORTS: [&str; 4] = ["online", "votes", "new", "uptime"];
/// At most this many launcher catalog languages a server listing can name.
pub const MAX_LANGS: usize = 8;
pub const PER_PAGE: usize = 30;
pub const MAX_PAGES: u32 = 50;
/// Characters a search holds at most.
pub const MAX_SEARCH: usize = 64;
/// Ads at most over the first page.
pub const ADS_ON_TOP: usize = 2;
const MAX_PAGE_BYTES: usize = 512 * 1024;
const MAX_SERVER_BYTES: usize = 64 * 1024;
const MAX_MENU_BYTES: usize = 16 * 1024;
pub(crate) const MAX_TAGS: usize = 3;

/// Whether `lang` is an exact launcher catalog language tag.
pub fn is_known_lang(lang: &str) -> bool {
    !lang.is_empty() && crate::i18n::tag(lang) == lang
}
const MAX_VERSIONS: usize = 300;
const MAX_HOURS: usize = 48;
const MAX_COUNT: i64 = 10_000_000;
/// Builds one server gives at most.
pub const MAX_BUILDS: usize = 4;
/// Mods a server bans in its builds at most (`shared/server-builds.json`).
const MAX_BANNED: usize = 50;
const MAX_BUILD_NAME: usize = 24;
/// The service's own cache time.
const FRESH: Duration = Duration::from_secs(30);
/// Pages and servers kept in memory at most.
const MAX_KEPT: usize = 32;

/// What the player asks the catalog for, as the interface sends it.
#[derive(Debug, Clone, Default, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields, default)]
pub struct MonitorQuery {
    /// A key of `CATEGORIES`; empty is `all`.
    pub category: String,
    /// A version the server must let in; empty is any.
    pub version: String,
    /// A language of `LANGS`; empty is any.
    pub lang: String,
    /// Some(true): only servers that want a Microsoft sign-in; Some(false):
    /// only those that let any name in.
    pub licensed: Option<bool>,
    pub online: bool,
    pub verified: bool,
    pub search: String,
    /// One of `SORTS`; empty is `online`.
    pub sort: String,
    /// From 1; 0 is 1.
    pub page: u32,
    /// A server a link opens: its own row stays beside its ad. Only this launcher reads
    /// it, the service is not asked for it.
    pub keep: Option<String>,
}

impl MonitorQuery {
    /// The query string the service reads, each value checked first.
    pub fn to_query(&self) -> FeedResult<String> {
        let bad = Err(FeedProblem::BadInput);
        let category = if self.category.is_empty() {
            "all"
        } else {
            self.category.as_str()
        };
        if !CATEGORIES.iter().any(|(k, _)| *k == category) {
            return bad;
        }
        if !self.version.is_empty() && !ads::version_id(&self.version) {
            return bad;
        }
        if !self.lang.is_empty() && !is_known_lang(&self.lang) {
            return bad;
        }
        let sort = if self.sort.is_empty() {
            "online"
        } else {
            self.sort.as_str()
        };
        if !SORTS.contains(&sort) {
            return bad;
        }
        let page = self.page.max(1);
        if page > MAX_PAGES {
            return bad;
        }
        let search = self.search.split_whitespace().collect::<Vec<_>>().join(" ");
        if search.chars().count() > MAX_SEARCH
            || search.chars().any(|c| c.is_control() || ads::invisible(c))
        {
            return bad;
        }
        let licensed = match self.licensed {
            None => "any",
            Some(true) => "yes",
            Some(false) => "no",
        };
        Ok(format!(
            "cat={category}&version={}&lang={}&licensed={licensed}&online={}&verified={}&q={}&sort={sort}&page={page}",
            self.version,
            self.lang,
            u8::from(self.online),
            u8::from(self.verified),
            encode(&search),
        ))
    }

    fn page(&self) -> u32 {
        self.page.max(1)
    }
}

/// Unreserved bytes as they are, everything else percent-encoded.
fn encode(text: &str) -> String {
    text.bytes()
        .map(|b| {
            if b.is_ascii_alphanumeric() || b"-._~".contains(&b) {
                (b as char).to_string()
            } else {
                format!("%{b:02X}")
            }
        })
        .collect()
}

/// One server of the catalog as the interface shows it. Who runs it is
/// never said.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct MonitorServer {
    pub id: String,
    pub name: String,
    /// `host`, `host:port` or `[IPv6]:port`, as Play joins it.
    pub address: String,
    pub oldest: String,
    pub newest: String,
    pub langs: Vec<String>,
    /// Keys of the ads' tags (`ads::TAGS`), at most three.
    pub tags: Vec<String>,
    pub modded: bool,
    /// Its owner proved the address is theirs.
    pub verified: bool,
    /// A `data:image/png;base64,…` URL, when there is an icon.
    pub icon: Option<String>,
    /// A `data:image/jpeg;base64,…` URL; only when opened in full.
    pub banner: Option<String>,
    pub up: bool,
    pub online: Option<i64>,
    pub max: Option<i64>,
    pub licensed: Option<bool>,
    /// Votes of the last 30 days.
    pub votes: i64,
    /// Percent of the last 7 days' hours it answered.
    pub uptime: Option<i64>,
    /// Unix seconds it joined the catalog.
    pub added: i64,
    /// Builds of mods it plays with, 0 to 4.
    pub build_count: u8,
}

/// A page of the catalog, with the ads over the first one.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct MonitorPage {
    pub servers: Vec<MonitorServer>,
    pub ads: Vec<ServerAd>,
    pub total: u32,
    pub page: u32,
    pub pages: u32,
    /// This page's servers shown among the ads over it instead of in the list, so the
    /// count still covers them.
    pub moved: u32,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct MonitorCategory {
    pub key: String,
    pub count: u32,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct MonitorHour {
    pub at: i64,
    pub up: bool,
    pub online: Option<i64>,
}

/// A server opened in full.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct MonitorDetails {
    pub server: MonitorServer,
    pub text: String,
    /// Players online by hour for the last day, the oldest first.
    pub hours: Vec<MonitorHour>,
    /// Every release it lets in, the newest first.
    pub versions: Vec<String>,
    /// Its category and its place there by players online, from 1.
    pub category: String,
    pub place: u32,
    /// The builds of mods it plays with, only when its owner proved
    /// the address theirs; none for a server without mods of its own.
    pub builds: Vec<ServerBuild>,
    /// The server's rules for all its builds.
    pub join: ServerJoin,
}

/// Where a build's mods come from (`shared/server-builds.md`).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum BuildKind {
    /// A modpack project of our catalog.
    Pack,
    /// The code of a shared pack (`mods::share`), its newest share.
    Code,
}

/// A build of mods a server plays with: a modpack of our catalog or
/// a share code. Only names in our catalogs, never files or addresses.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ServerBuild {
    /// Its number on the server's card, 1 to 4, kept while the build lives.
    pub n: u8,
    pub name: String,
    pub kind: BuildKind,
    /// The project's slug or ID, or the share code without dashes.
    pub source: String,
    /// Our ID of the version the server stays on; none for the newest.
    pub version: Option<String>,
    pub game: String,
    pub loader: crate::loader::LoaderKind,
    /// For computers with little memory: advised there.
    pub weak: bool,
    /// The one used when nothing names another; exactly one.
    pub main: bool,
    /// A `data:image/png;base64,…` URL, when the build has a picture.
    pub picture: Option<String>,
}

/// A server's rules for all its builds.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ServerJoin {
    /// After the download the game goes straight onto the server.
    pub now: bool,
    /// The service compares the mods a Forge or NeoForge server lists in its
    /// ping with the build (stage 5).
    pub check: bool,
    /// Projects of our catalog (slugs or IDs) never turned on in the
    /// server's installations.
    pub banned: Vec<String>,
}

/// The pictures of a line, by SHA-256, before they are fetched.
#[derive(Debug, Default, PartialEq, Eq)]
pub struct Pictures {
    pub icon: Option<String>,
    pub banner: Option<String>,
    /// Each build's picture, in the builds' order.
    pub builds: Vec<Option<String>>,
}

fn count(value: &Value, key: &str) -> Option<Option<i64>> {
    match value.get(key) {
        None | Some(Value::Null) => Some(None),
        Some(v) => v.as_i64().filter(|n| (0..=MAX_COUNT).contains(n)).map(Some),
    }
}

fn sha(value: &Value, key: &str) -> Option<Option<String>> {
    match value.get(key) {
        None | Some(Value::Null) => Some(None),
        Some(v) => Some(Some(v.as_str().filter(|s| ads::icon_name(s))?.to_owned())),
    }
}

/// Up to `max` known keys of a list, each once; unknown ones are left out.
fn keys(value: Option<&Value>, known: &[&str], max: usize) -> Option<Vec<String>> {
    let mut out: Vec<String> = Vec::new();
    for item in value?.as_array()?.iter().take(16) {
        let key = item.as_str()?;
        if known.contains(&key) && !out.iter().any(|k| k == key) && out.len() < max {
            out.push(key.to_owned());
        }
    }
    Some(out)
}

/// Up to `max` known launcher catalog language tags, each once; unknown ones are left out.
pub(crate) fn lang_keys(value: Option<&Value>, max: usize) -> Option<Vec<String>> {
    let mut out: Vec<String> = Vec::new();
    for item in value?.as_array()?.iter().take(max * 4) {
        let key = item.as_str()?;
        if is_known_lang(key) && !out.iter().any(|k| k == key) && out.len() < max {
            out.push(key.to_owned());
        }
    }
    Some(out)
}

pub(crate) fn listing_id(id: &str) -> bool {
    !id.is_empty() && id.len() <= 12 && id.bytes().all(|b| b.is_ascii_digit()) && id != "0"
}

/// A line as the service sent it, before its pictures; None when any part
/// breaks the rules.
pub fn server(value: &Value) -> Option<(MonitorServer, Pictures)> {
    let text = |key: &str| value.get(key).and_then(Value::as_str);
    let id = text("id").filter(|id| listing_id(id))?;
    let address = text("address")?;
    crate::launch::server::parse_address(address)?;
    if address.len() > 270 || address.trim() != address {
        return None;
    }
    let oldest = text("oldest").filter(|v| ads::version_id(v))?;
    let newest = text("newest").filter(|v| ads::version_id(v))?;
    let up = value.get("up")?.as_bool()?;
    let licensed = match value.get("licensed") {
        None | Some(Value::Null) => None,
        Some(v) => Some(v.as_bool()?),
    };
    let uptime = match value.get("uptime") {
        None | Some(Value::Null) => None,
        Some(v) => Some(v.as_i64().filter(|n| (0..=100).contains(n))?),
    };
    let pictures = Pictures {
        icon: sha(value, "icon")?,
        banner: sha(value, "banner")?,
        builds: Vec::new(),
    };
    Some((
        MonitorServer {
            id: id.to_owned(),
            name: ads::name(text("name")?)?,
            address: address.to_owned(),
            oldest: oldest.to_owned(),
            newest: newest.to_owned(),
            langs: lang_keys(value.get("langs"), MAX_LANGS)?,
            tags: keys(value.get("tags"), &ads::TAGS, MAX_TAGS)?,
            modded: value.get("modded")?.as_bool()?,
            verified: value.get("verified")?.as_bool()?,
            icon: None,
            banner: None,
            up,
            online: count(value, "online")?,
            max: count(value, "max")?,
            licensed,
            votes: count(value, "votes")?.unwrap_or(0),
            uptime,
            added: value.get("added")?.as_i64().filter(|n| *n > 0)?,
            // A count that breaks the rules shows no builds; the line stays.
            build_count: value
                .get("buildCount")
                .and_then(Value::as_u64)
                .filter(|n| *n <= MAX_BUILDS as u64)
                .map_or(0, |n| n as u8),
        },
        pictures,
    ))
}

/// Lines of a page with their pictures, before those are fetched.
pub type Lines = Vec<(MonitorServer, Pictures)>;

/// A page's lines that keep the rules, at most a page's worth, each once,
/// and its total, number and pages.
pub fn page(value: &Value) -> Option<(Lines, u32, u32, u32)> {
    let list = value.get("servers")?.as_array()?;
    let number = |key: &str, max: u64| {
        value
            .get(key)
            .and_then(Value::as_u64)
            .filter(|n| *n <= max)
            .map(|n| n as u32)
    };
    let total = number("total", 1_000_000)?;
    let page = number("page", u64::from(MAX_PAGES)).filter(|p| *p >= 1)?;
    let pages = number("pages", u64::from(MAX_PAGES)).filter(|p| *p >= 1)?;
    let mut seen = HashSet::new();
    let servers = list
        .iter()
        .take(PER_PAGE)
        .filter_map(server)
        .filter(|(s, _)| seen.insert(s.id.clone()))
        .collect();
    Some((servers, total, page, pages))
}

/// The menu: the known categories with their counts, in the menu's order.
pub fn categories(value: &Value) -> Option<Vec<MonitorCategory>> {
    let given: HashMap<&str, u32> = value
        .get("categories")?
        .as_array()?
        .iter()
        .take(64)
        .filter_map(|c| {
            let key = c.get("key")?.as_str()?;
            let count = c.get("count")?.as_u64().filter(|n| *n <= 1_000_000)? as u32;
            Some((key, count))
        })
        .collect();
    Some(
        CATEGORIES
            .iter()
            .map(|(key, _)| MonitorCategory {
                key: (*key).to_owned(),
                count: given.get(key).copied().unwrap_or(0),
            })
            .collect(),
    )
}

/// A server opened in full, before its pictures.
pub fn details(value: &Value) -> Option<(MonitorDetails, Pictures)> {
    let (server, pictures) = server(value)?;
    let text = ads::ad_text(value.get("text")?.as_str()?)?;
    let hours = value
        .get("hours")?
        .as_array()?
        .iter()
        .take(MAX_HOURS)
        .map(|h| {
            Some(MonitorHour {
                at: h.get("at")?.as_i64().filter(|n| *n > 0)?,
                up: h.get("up")?.as_bool()?,
                online: count(h, "online")?,
            })
        })
        .collect::<Option<Vec<_>>>()?;
    let versions: Vec<String> = value
        .get("versions")?
        .as_array()?
        .iter()
        .take(MAX_VERSIONS)
        .map(|v| v.as_str().filter(|v| ads::version_id(v)).map(str::to_owned))
        .collect::<Option<Vec<_>>>()?;
    let unique: HashSet<&String> = versions.iter().collect();
    if unique.len() != versions.len() {
        return None;
    }
    let rank = value.get("rank")?;
    let category = rank
        .get("category")?
        .as_str()
        .filter(|c| CATEGORIES.iter().any(|(k, _)| k == c))?;
    let place = rank.get("place")?.as_u64().filter(|p| *p <= 1_000_000)? as u32;
    let mut pictures = pictures;
    // Builds that break a rule are left out together: a server never plays a
    // part of what its owner set.
    let (builds, join) = if server.verified {
        builds(value).unwrap_or_default()
    } else {
        Default::default()
    };
    pictures.builds = builds.iter().map(|(_, sha)| sha.clone()).collect();
    Some((
        MonitorDetails {
            server,
            text,
            hours,
            versions,
            category: category.to_owned(),
            place,
            builds: builds.into_iter().map(|(build, _)| build).collect(),
            join,
        },
        pictures,
    ))
}

/// A short line of the owner's: trimmed, without control or invisible
/// characters, `1..=max` characters.
fn owner_line(text: &str, max: usize) -> Option<String> {
    let count = text.chars().count();
    (count > 0
        && count <= max
        && text.trim() == text
        && !text.chars().any(|c| c.is_control() || ads::invisible(c)))
    .then(|| text.to_owned())
}

/// Builds with the SHA-256 of their pictures, before those are fetched.
pub type Builds = Vec<(ServerBuild, Option<String>)>;

/// The builds of a server's card with their pictures, and its rules
/// (`shared/server-builds.md`): none when there are none; `None` when
/// any part breaks a rule. Builds on another game or loader than the main
/// one are left out.
pub fn builds(value: &Value) -> Option<(Builds, ServerJoin)> {
    let list = match value.get("builds") {
        None | Some(Value::Null) => return Some((Vec::new(), ServerJoin::default())),
        Some(list) => list.as_array()?,
    };
    if list.len() > MAX_BUILDS {
        return None;
    }
    let mut builds = Vec::with_capacity(list.len());
    for item in list {
        let text = |key: &str| item.get(key).and_then(Value::as_str);
        let n = item
            .get("n")?
            .as_u64()
            .filter(|n| (1..=MAX_BUILDS as u64).contains(n))? as u8;
        let kind: BuildKind = serde_json::from_value(item.get("kind")?.clone()).ok()?;
        let source = text("source")?;
        let source = match kind {
            BuildKind::Pack => Some(source.to_owned()).filter(|s| crate::mods::project_ref(s))?,
            BuildKind::Code => crate::mods::share::read_code(source)?,
        };
        let version = match item.get("version") {
            None | Some(Value::Null) => None,
            Some(id) => Some(
                id.as_str()
                    .filter(|id| crate::mods::our_id(id))?
                    .to_ascii_lowercase(),
            ),
        };
        let loader: crate::loader::LoaderKind =
            serde_json::from_value(item.get("loader")?.clone()).ok()?;
        if matches!(
            loader,
            crate::loader::LoaderKind::OptiFine
                | crate::loader::LoaderKind::LiteLoader
                | crate::loader::LoaderKind::Cleanroom
                | crate::loader::LoaderKind::Lwjgl3ify
        ) {
            return None;
        }
        let flag = |key: &str| match item.get(key) {
            None | Some(Value::Null) => Some(false),
            Some(v) => v.as_bool(),
        };
        let build = ServerBuild {
            n,
            name: owner_line(text("name")?, MAX_BUILD_NAME)?,
            kind,
            source,
            version,
            game: text("game").filter(|v| ads::version_id(v))?.to_owned(),
            loader,
            weak: flag("weak")?,
            main: flag("main")?,
            picture: None,
        };
        builds.push((build, sha(item, "picture")?));
    }
    let numbers: HashSet<u8> = builds.iter().map(|(b, _)| b.n).collect();
    if numbers.len() != builds.len() {
        return None;
    }
    builds.sort_by_key(|(b, _)| b.n);
    // Exactly one main build, else the first; the others play its game.
    let main = builds.iter().position(|(b, _)| b.main).unwrap_or(0);
    for (i, (b, _)) in builds.iter_mut().enumerate() {
        b.main = i == main;
    }
    if let Some((first, _)) = builds.get(main) {
        let (game, loader) = (first.game.clone(), first.loader);
        builds.retain(|(b, _)| b.game == game && b.loader == loader);
    }
    let join = match value.get("join") {
        None | Some(Value::Null) => ServerJoin::default(),
        Some(join) => {
            let flag = |key: &str| match join.get(key) {
                None | Some(Value::Null) => Some(false),
                Some(v) => v.as_bool(),
            };
            let banned = match join.get("banned") {
                None | Some(Value::Null) => Vec::new(),
                Some(list) => {
                    let list = list.as_array()?;
                    if list.len() > MAX_BANNED {
                        return None;
                    }
                    let banned = list
                        .iter()
                        .map(|id| {
                            id.as_str()
                                .filter(|id| crate::mods::project_ref(id))
                                .map(str::to_owned)
                        })
                        .collect::<Option<Vec<_>>>()?;
                    let unique: HashSet<&String> = banned.iter().collect();
                    if unique.len() != banned.len() {
                        return None;
                    }
                    banned
                }
            };
            ServerJoin {
                now: flag("now")?,
                check: flag("check")?,
                banned,
            }
        }
    };
    Some((builds, join))
}

/// Whether an ad fits what the player asked the catalog for. Ads speak the
/// interface's language already, so the language filter does not apply.
pub fn ad_fits(ad: &ServerAd, query: &MonitorQuery) -> bool {
    let tags = CATEGORIES
        .iter()
        .find(|(k, _)| *k == query.category)
        .map_or(&[][..], |(_, tags)| *tags);
    let search = query.search.trim().to_lowercase();
    (tags.is_empty() || ad.tags.iter().any(|t| tags.contains(&t.as_str())))
        && (query.version.is_empty() || ad.versions.contains(&query.version))
        && query.licensed.is_none_or(|l| ad.licensed == Some(l))
        && (!query.online || ad.up == Some(true))
        && (search.is_empty()
            || ad.name.to_lowercase().contains(&search)
            || ad.address.to_lowercase().contains(&search))
}

/// The first page: up to `ADS_ON_TOP` fitting ads over it, and none of its
/// servers at an advertised address.
pub fn with_ads(mut page: MonitorPage, ads: &[ServerAd], query: &MonitorQuery) -> MonitorPage {
    if page.page != 1 {
        return page;
    }
    page.ads = ads
        .iter()
        .filter(|ad| ad_fits(ad, query))
        .take(ADS_ON_TOP)
        .cloned()
        .collect();
    let advertised: HashSet<String> = page.ads.iter().map(|a| a.address.to_lowercase()).collect();
    let before = page.servers.len();
    page.servers.retain(|s| {
        query.keep.as_ref() == Some(&s.id) || !advertised.contains(&s.address.to_lowercase())
    });
    page.moved = u32::try_from(before - page.servers.len()).unwrap_or(u32::MAX);
    page
}

/// Kept answers, the newest at most `MAX_KEPT`.
struct Kept<T> {
    items: HashMap<String, (Instant, T)>,
}

impl<T: Clone> Kept<T> {
    fn new() -> Self {
        Self {
            items: HashMap::new(),
        }
    }

    fn get(&self, key: &str) -> Option<T> {
        self.items
            .get(key)
            .filter(|(at, _)| at.elapsed() < FRESH)
            .map(|(_, v)| v.clone())
    }

    fn put(&mut self, key: String, value: T) {
        self.items.retain(|_, (at, _)| at.elapsed() < FRESH);
        if self.items.len() >= MAX_KEPT {
            self.items.clear();
        }
        self.items.insert(key, (Instant::now(), value));
    }
}

/// The client of monitor.lapi.sh and what it answered lately.
pub struct Monitor {
    client: PublicClient,
    pages: std::sync::Mutex<Kept<MonitorPage>>,
    menu: std::sync::Mutex<Kept<Vec<MonitorCategory>>>,
    servers: std::sync::Mutex<Kept<MonitorDetails>>,
    /// The servers the catalog listed since the start, for the statistics:
    /// only these count.
    listed: std::sync::Mutex<std::collections::HashSet<String>>,
}

/// Servers remembered as listed; past it the memory starts again.
const MAX_LISTED: usize = 5000;

impl Monitor {
    pub fn new(app_version: &str) -> crate::error::LauncherResult<Self> {
        Ok(Self {
            client: PublicClient::new(SourcePolicy::Monitor, app_version)?,
            pages: std::sync::Mutex::new(Kept::new()),
            menu: std::sync::Mutex::new(Kept::new()),
            servers: std::sync::Mutex::new(Kept::new()),
            listed: std::sync::Mutex::new(std::collections::HashSet::new()),
        })
    }

    /// The catalog listed this server since the start.
    pub fn listed(&self, id: &str) -> bool {
        lock(&self.listed).contains(id)
    }

    fn remember(&self, ids: impl Iterator<Item = String>) {
        let mut listed = lock(&self.listed);
        for id in ids {
            if listed.len() >= MAX_LISTED {
                listed.clear();
            }
            listed.insert(id);
        }
    }

    async fn json(&self, path_and_query: &str, max: usize) -> FeedResult<Value> {
        let url =
            Url::parse(&format!("{}{path_and_query}", base())).map_err(|_| FeedProblem::Server)?;
        match ads::fetch(&self.client, &url, max).await? {
            (200, body, kind) if kind.starts_with("application/json") => {
                serde_json::from_slice(&body).map_err(|_| FeedProblem::Server)
            }
            (404, _, _) => Err(FeedProblem::NotFound),
            (400, _, _) => Err(FeedProblem::BadInput),
            _ => Err(FeedProblem::Server),
        }
    }

    async fn icon(&self, root: Option<&DataRoot>, sha: Option<String>) -> Option<String> {
        ads::picture(&self.client, root, &base(), &sha?, Kind::Png).await
    }

    /// A page of the catalog, without the ads; `refresh` asks again.
    pub async fn page(
        &self,
        root: Option<&DataRoot>,
        query: &MonitorQuery,
        refresh: bool,
    ) -> FeedResult<MonitorPage> {
        let asked = query.to_query()?;
        if !refresh && let Some(page) = lock(&self.pages).get(&asked) {
            return Ok(page);
        }
        let value = self
            .json(&format!("/v1/listings?{asked}"), MAX_PAGE_BYTES)
            .await?;
        let (lines, total, number, pages) = page(&value).ok_or(FeedProblem::Server)?;
        if number != query.page() {
            return Err(FeedProblem::Server);
        }
        // The icons at once: each is small, and kept on disk after.
        let icons = futures_util::future::join_all(
            lines
                .iter()
                .map(|(_, pictures)| self.icon(root, pictures.icon.clone())),
        )
        .await;
        let servers = lines
            .into_iter()
            .zip(icons)
            .map(|((mut server, _), icon)| {
                server.icon = icon;
                server
            })
            .collect();
        let shown = MonitorPage {
            servers,
            ads: Vec::new(),
            total,
            page: number,
            pages,
            moved: 0,
        };
        self.remember(shown.servers.iter().map(|server| server.id.clone()));
        lock(&self.pages).put(asked, shown.clone());
        Ok(shown)
    }

    /// The menu with each category's count.
    pub async fn categories(&self, refresh: bool) -> FeedResult<Vec<MonitorCategory>> {
        if !refresh && let Some(menu) = lock(&self.menu).get("menu") {
            return Ok(menu);
        }
        let value = self.json("/v1/categories", MAX_MENU_BYTES).await?;
        let menu = categories(&value).ok_or(FeedProblem::Server)?;
        lock(&self.menu).put("menu".to_owned(), menu.clone());
        Ok(menu)
    }

    /// The catalog number of a server that goes by a short name (`fenek.to/play/lesnoe`),
    ///as the service answers for the name; None for a name it does not know.
    pub async fn number_of(&self, name: &str) -> Option<String> {
        if !crate::monitor::write::short_ok(name) {
            return None;
        }
        let value = self
            .json(&format!("/v1/listings/{name}"), MAX_SERVER_BYTES)
            .await
            .ok()?;
        let (details, _) = details(&value)?;
        listing_id(&details.server.id).then_some(details.server.id)
    }

    /// One server in full, with its banner.
    pub async fn server(&self, root: Option<&DataRoot>, id: &str) -> FeedResult<MonitorDetails> {
        if !listing_id(id) {
            return Err(FeedProblem::BadInput);
        }
        if let Some(details) = lock(&self.servers).get(id) {
            return Ok(details);
        }
        let value = self
            .json(&format!("/v1/listings/{id}"), MAX_SERVER_BYTES)
            .await?;
        let (mut details, pictures) = details(&value).ok_or(FeedProblem::Server)?;
        if details.server.id != id {
            return Err(FeedProblem::Server);
        }
        // A server opened by a link, a shortcut or a friend's share, or one
        // listed by link only, is the catalog's too: its owner's numbers
        // count it.
        self.remember(std::iter::once(id.to_owned()));
        let (icon, banner, build_pics) = tokio::join!(
            self.icon(root, pictures.icon),
            async {
                match pictures.banner {
                    Some(sha) => ads::picture(&self.client, root, &base(), &sha, Kind::Jpeg).await,
                    None => None,
                }
            },
            futures_util::future::join_all(
                pictures.builds.into_iter().map(|sha| self.icon(root, sha)),
            ),
        );
        details.server.icon = icon;
        details.server.banner = banner;
        for (build, picture) in details.builds.iter_mut().zip(build_pics) {
            build.picture = picture;
        }
        lock(&self.servers).put(id.to_owned(), details.clone());
        Ok(details)
    }
}
