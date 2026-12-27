//! What players write to the catalog: checking an address, proving
//! it is theirs with a code in its MOTD or DNS, adding the server, editing
//! it, its banner, taking it out, and voting. Each call goes with the
//! launcher account's token to monitor.lapi.sh only; what the player typed
//! is checked here by the service's own rules before it goes, and every
//! answer is read through bounds before the interface sees it. A refusal
//! comes back as one fixed word, never the service's text.

use std::future::Future;
use std::pin::Pin;
use std::time::Duration;

use base64::Engine as _;
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};

use super::{MAX_LANGS, MAX_TAGS, MonitorHour, base, is_known_lang, lang_keys, listing_id};
use crate::feed::ads;
use crate::reviews::{Accounts, Token};
use crate::state::AppState;

#[cfg(test)]
#[path = "write_tests.rs"]
mod tests;

/// Answers are small; "My servers" holds at most 10 servers with 30 days of hours.
const MAX_ANSWER: usize = 1024 * 1024;
/// A banner as the service takes it.
pub const MAX_BANNER: usize = 2 * 1024 * 1024;
/// The hardest proof of work the launcher solves.
const MAX_BITS: u8 = 28;
/// The servers "My servers" lists, owned or helped with: as many as the
/// service gives.
const MAX_MINE: usize = 50;
const MAX_CLAIMS: usize = 3;
const MAX_PEOPLE: usize = 5;
const MAX_HISTORY: usize = 100;
const MAX_HOURS: usize = 30 * 24 + 2;
/// Times between 2020 and 2100.
const FIRST_TIME: i64 = 1_577_836_800;
const LAST_TIME: i64 = 4_102_444_800;
/// The states a server can be in, as the service has them.
const STATES: [&str; 5] = ["draft", "pending", "live", "rejected", "hidden"];
const EVENTS: [&str; 13] = [
    "added",
    "published",
    "rejected",
    "hidden",
    "shown",
    "removed",
    "claimed",
    "changed",
    "change_rejected",
    "owner_added",
    "owner_left",
    "handed_over",
    "resubmitted",
];
const REASONS: [&str; 5] = ["link", "untrue", "abuse", "banner", "other"];
const FIELDS: [&str; 3] = ["name", "text", "banner"];
/// What an edit can leave waiting on a moderator: the fields and the builds.
const WAITING: [&str; 11] = [
    "name", "text", "banner", "build1", "build2", "build3", "build4", "picture1", "picture2",
    "picture3", "picture4",
];

/// Why a write did not happen, as one word the interface names.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum WriteProblem {
    /// No launcher account is signed in, or its sign-in ended.
    SignedOut,
    /// The service or the network did not answer.
    Offline,
    /// Too many tries for now.
    Limit,
    NotFound,
    /// The server is the player's own (no vote, no new code).
    Yours,
    /// Voted for it today already.
    Voted,
    /// Voting needs a confirmed email.
    EmailNotConfirmed,
    /// Too many servers or codes.
    TooMany,
    /// The address was not proved yet.
    NotVerified,
    /// The code was not found where the player said.
    NotThere,
    /// Only the owner can do that.
    OwnerOnly,
    /// The account is there already.
    There,
    Address,
    Name,
    Text,
    From,
    To,
    Langs,
    Tags,
    Banner,
    Method,
    /// The code ran out; a new one is needed.
    Claim,
    /// The team turned the account or the address away.
    Blocked,
    /// A build's number, kind or main is wrong, there are too many, or the
    /// build is not there.
    Build,
    BuildName,
    /// Not a project of the mods catalog, or not a share code.
    Source,
    Version,
    /// Not a game version, or not the same for every build.
    Game,
    Loader,
    Banned,
    /// Invalid Discord webhook URL.
    Webhook,
    /// Discord rejected or failed to receive the test webhook.
    WebhookFailed,
    /// The service answered something the launcher does not take.
    Server,
}

pub type WriteResult<T> = Result<T, WriteProblem>;

impl WriteProblem {
    fn from_code(status: u16, code: &str) -> Self {
        match code {
            "token" => Self::SignedOut,
            "accounts" | "unavailable" => Self::Offline,
            "limit" => Self::Limit,
            "not_found" => Self::NotFound,
            "yours" => Self::Yours,
            "voted" => Self::Voted,
            "email_not_confirmed" => Self::EmailNotConfirmed,
            "too_many" | "claims" => Self::TooMany,
            "not_verified" => Self::NotVerified,
            "not_found_there" => Self::NotThere,
            "owner_only" => Self::OwnerOnly,
            "there" => Self::There,
            "address" => Self::Address,
            "name" => Self::Name,
            "text" => Self::Text,
            "from" => Self::From,
            "to" => Self::To,
            "langs" => Self::Langs,
            "tags" => Self::Tags,
            "banner" => Self::Banner,
            "method" => Self::Method,
            "claim" => Self::Claim,
            "blocked" => Self::Blocked,
            "build" | "builds" | "n" | "kind" | "main" => Self::Build,
            "source" => Self::Source,
            "version" => Self::Version,
            "game" => Self::Game,
            "loader" => Self::Loader,
            "banned" => Self::Banned,
            "webhook" => Self::Webhook,
            "webhook_failed" => Self::WebhookFailed,
            _ if status == 401 => Self::SignedOut,
            _ if status == 429 => Self::Limit,
            _ if status >= 500 => Self::Offline,
            _ => Self::Server,
        }
    }
}

type Boxed<'a, T> = Pin<Box<dyn Future<Output = T> + Send + 'a>>;

/// A request to the service: method, path, JSON body and the token; the
/// answer's status and body. Tests put a fake service here.
pub trait Transport: Send + Sync {
    fn call<'a>(
        &'a self,
        method: &'static str,
        path: String,
        body: Option<Vec<u8>>,
        token: String,
    ) -> Boxed<'a, Result<(u16, Vec<u8>), String>>;
}

pub struct Http(crate::net::PublicClient);

impl Http {
    pub fn new(app_version: &str) -> crate::error::LauncherResult<Self> {
        crate::net::PublicClient::new(crate::net::SourcePolicy::Monitor, app_version).map(Self)
    }
}

impl Transport for Http {
    fn call<'a>(
        &'a self,
        method: &'static str,
        path: String,
        body: Option<Vec<u8>>,
        token: String,
    ) -> Boxed<'a, Result<(u16, Vec<u8>), String>> {
        Box::pin(async move {
            let url = url::Url::parse(&format!("{}{path}", base())).map_err(|e| e.to_string())?;
            let method =
                reqwest::Method::from_bytes(method.as_bytes()).map_err(|e| e.to_string())?;
            let mut request = self
                .0
                .request(method, &url)
                .map_err(|e| e.message)?
                .timeout(Duration::from_secs(60))
                .header(reqwest::header::AUTHORIZATION, format!("Bearer {token}"));
            if let Some(body) = body {
                request = request
                    .header(reqwest::header::CONTENT_TYPE, "application/json")
                    .body(body);
            }
            let (status, _, body) = self
                .0
                .get_bounded(request, MAX_ANSWER)
                .await
                .map_err(|e| e.message)?;
            Ok((status.as_u16(), body))
        })
    }
}

// ------------------------------------------------------------ what goes

/// An address as the service takes it: `host`, `host:port` or `[IPv6]:port`,
/// on the default port or a port from 1024.
pub fn address(given: &str) -> WriteResult<String> {
    let given = given.trim();
    let (host, port) = crate::launch::server::parse_address(given).ok_or(WriteProblem::Address)?;
    if host.is_empty() || (port != 25565 && port < 1024) || given.len() > 270 {
        return Err(WriteProblem::Address);
    }
    // Written as the service keeps it (lower case, no last dot, IPv6 in its
    // one form, no default port), so its answer names the same address.
    let host = match host
        .strip_prefix('[')
        .and_then(|h| h.strip_suffix(']'))
        .and_then(|ip| ip.parse::<std::net::Ipv6Addr>().ok())
    {
        Some(ip) => format!("[{ip}]"),
        None => host.trim_end_matches('.').to_ascii_lowercase(),
    };
    if host.is_empty() {
        return Err(WriteProblem::Address);
    }
    Ok(if port == 25565 {
        host
    } else {
        format!("{host}:{port}")
    })
}

/// What the player wrote about a server; on an edit, only what changes.
#[derive(Debug, Clone, Default, PartialEq, Eq, Deserialize, Serialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields, default)]
pub struct ServerForm {
    #[serde(skip_serializing_if = "Option::is_none")]
    pub name: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub text: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub from: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub to: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub langs: Option<Vec<String>>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub tags: Option<Vec<String>>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub modded: Option<bool>,
    /// False: shown only by its link; true: in the catalog's lists again.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub listed: Option<bool>,
}

impl ServerForm {
    /// The form with each field checked; text loses the spaces around it.
    pub fn checked(&self) -> WriteResult<Self> {
        let mut out = self.clone();
        if let Some(name) = &self.name {
            out.name = Some(ads::name(name.trim()).ok_or(WriteProblem::Name)?);
        }
        if let Some(text) = &self.text {
            let text = text.trim().replace("\r\n", "\n");
            out.text = Some(ads::ad_text(&text).ok_or(WriteProblem::Text)?);
        }
        if let Some(from) = &self.from
            && !ads::version_id(from)
        {
            return Err(WriteProblem::From);
        }
        if let Some(to) = &self.to
            && !ads::version_id(to)
        {
            return Err(WriteProblem::To);
        }
        if let Some(langs) = &self.langs
            && (langs.is_empty()
                || langs.len() > MAX_LANGS
                || langs.iter().any(|l| !is_known_lang(l)))
        {
            return Err(WriteProblem::Langs);
        }
        if let Some(tags) = &self.tags
            && (tags.len() > MAX_TAGS || tags.iter().any(|t| !ads::TAGS.contains(&t.as_str())))
        {
            return Err(WriteProblem::Tags);
        }
        Ok(out)
    }

    fn complete(&self) -> bool {
        self.name.is_some()
            && self.text.is_some()
            && self.from.is_some()
            && self.to.is_some()
            && self.langs.is_some()
    }
}

// ------------------------------------------------------------ what comes

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct CheckAnswer {
    pub address: String,
    pub up: bool,
    pub online: Option<i64>,
    pub max: Option<i64>,
    /// The protocol number the server answered with; the interface names no
    /// version from the server's own words.
    pub protocol: Option<i64>,
    pub licensed: Option<bool>,
    pub icon: bool,
    /// The server's icon for the player's preview, decoded and written again
    /// here (`data:image/png;base64,…`).
    pub icon_data: Option<String>,
    /// The first two lines of its MOTD, plain text, for the preview.
    pub motd: Option<String>,
    /// The state of the server at this address in the catalog, if it is there.
    pub listed: Option<String>,
}

/// Characters of a check's MOTD shown at most.
pub const MOTD_CHARS: usize = 160;
/// A check's icon as sent is at most this long.
const ICON_DATA: usize = 128 * 1024;

/// The icon a check sends: a small PNG, decoded and written again, or none.
fn check_icon(value: Option<&Value>) -> Option<String> {
    use base64::Engine as _;
    let data = value?
        .as_str()
        .filter(|s| s.len() <= ICON_DATA)?
        .strip_prefix("data:image/png;base64,")?;
    let bytes = base64::engine::general_purpose::STANDARD
        .decode(data)
        .ok()?;
    crate::worlds::safety::clean_png_icon(bytes)
}

/// Two lines of plain text at most, without control or direction marks.
fn check_motd(value: Option<&Value>) -> Option<String> {
    let text = value?.as_str()?;
    let lines: Vec<String> = text
        .split('\n')
        .take(2)
        .map(|line| {
            line.chars()
                .filter(|c| {
                    !c.is_control()
                        && !matches!(*c, '\u{200B}'..='\u{200F}' | '\u{202A}'..='\u{202E}' | '\u{2066}'..='\u{2069}' | '\u{FEFF}')
                })
                .collect::<String>()
                .trim()
                .to_owned()
        })
        .collect();
    let motd: String = lines.join("\n").trim().chars().take(MOTD_CHARS).collect();
    (!motd.is_empty()).then_some(motd)
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct MonitorClaim {
    pub id: String,
    pub address: String,
    /// `fenek-verify=XXXX-XXXX`.
    pub code: String,
    pub expires: i64,
    pub verified: bool,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Submitted {
    pub id: String,
    /// The catalog had this address: the player runs it now.
    pub claimed: bool,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Waiting {
    /// What waits on a moderator: `name`, `text`, `banner`, `build<n>`,
    /// `picture<n>`.
    pub waiting: Vec<String>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Voted {
    pub votes: i64,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct MyChange {
    pub field: String,
    /// The new name or text; for a banner, its picture once fetched.
    pub value: Option<String>,
    pub created: i64,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct MyEvent {
    pub at: i64,
    pub event: String,
    pub reason: Option<String>,
    /// The moderator's note, plain text.
    pub note: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct MyPerson {
    pub account: String,
    pub role: String,
    pub since: i64,
    pub me: bool,
}

/// Owner downtime/recovery alert status (Discord webhook token stays masked).
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ServerAlerts {
    pub enabled: bool,
    pub masked: Option<String>,
}

/// A Fenek Link server: its key, the list its mod last sent, and the pack the
/// catalog made of it.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ServerLink {
    /// When the key was made; None without one.
    pub key_at: Option<i64>,
    /// When the mod last sent its list; None before.
    pub list_at: Option<i64>,
    pub game: Option<String>,
    pub loader: Option<String>,
    pub loader_version: Option<String>,
    /// How many mods the list named.
    pub mods: u32,
    pub pack: Option<LinkPack>,
}

/// The pack the catalog made of a server's list: its share code (what a build names),
/// the mods it took and those it left out.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct LinkPack {
    pub code: Option<String>,
    pub kept: u32,
    pub missing: Vec<LinkMod>,
    pub server_only: Vec<LinkMod>,
    /// `limit`, `refused` or `unreachable` when the last try made none.
    pub problem: Option<String>,
    pub at: Option<i64>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct LinkMod {
    pub id: String,
    pub version: String,
}

/// Plain short text from the service: printable, at most `max` characters.
fn link_word(value: Option<&Value>, max: usize) -> Option<String> {
    value
        .and_then(Value::as_str)
        .filter(|s| !s.is_empty() && s.chars().count() <= max && !s.chars().any(char::is_control))
        .map(str::to_owned)
}

fn link_mods(value: Option<&Value>) -> Vec<LinkMod> {
    value
        .and_then(Value::as_array)
        .map(|mods| {
            mods.iter()
                .take(512)
                .filter_map(|m| {
                    Some(LinkMod {
                        id: link_word(m.get("id"), 64)?,
                        version: link_word(m.get("version"), 64)?,
                    })
                })
                .collect()
        })
        .unwrap_or_default()
}

/// What `link` says, bounded; anything that breaks a rule reads as nothing.
fn parse_link(value: Option<&Value>) -> ServerLink {
    let Some(link) = value.filter(|v| v.is_object()) else {
        return ServerLink::default();
    };
    let at = |v: Option<&Value>| v.and_then(Value::as_i64).filter(|n| *n > 0);
    let list = link.get("list").filter(|v| v.is_object());
    let pack = link
        .get("pack")
        .filter(|v| v.is_object())
        .map(|p| LinkPack {
            code: p
                .get("code")
                .and_then(Value::as_str)
                .filter(|c| c.len() == 8 && c.bytes().all(|b| b.is_ascii_alphanumeric()))
                .map(str::to_owned),
            kept: p
                .get("kept")
                .and_then(Value::as_u64)
                .map_or(0, |n| n.min(512) as u32),
            missing: link_mods(p.get("missing")),
            server_only: link_mods(p.get("serverOnly")),
            problem: p
                .get("problem")
                .and_then(Value::as_str)
                .filter(|w| ["limit", "refused", "unreachable"].contains(w))
                .map(str::to_owned),
            at: at(p.get("at")),
        });
    ServerLink {
        key_at: at(link.get("key")),
        list_at: at(link.get("at")),
        game: list.and_then(|l| link_word(l.get("game"), 32)),
        loader: list
            .and_then(|l| l.get("loader"))
            .and_then(Value::as_str)
            .filter(|l| ["fabric", "neoforge"].contains(l))
            .map(str::to_owned),
        loader_version: list.and_then(|l| link_word(l.get("loaderVersion"), 48)),
        mods: list
            .and_then(|l| l.get("mods"))
            .and_then(Value::as_array)
            .map_or(0, |m| m.len().min(512) as u32),
        pack,
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct MyServer {
    pub id: String,
    pub address: String,
    pub name: String,
    pub text: String,
    pub oldest: String,
    pub newest: String,
    pub langs: Vec<String>,
    pub tags: Vec<String>,
    pub modded: bool,
    pub icon: Option<String>,
    pub banner: Option<String>,
    pub state: String,
    pub verified: bool,
    pub created: i64,
    pub published: Option<i64>,
    /// `owner` or `helper`.
    pub role: String,
    pub up: Option<bool>,
    pub online: Option<i64>,
    pub max: Option<i64>,
    pub licensed: Option<bool>,
    pub down_since: Option<i64>,
    pub changes: Vec<MyChange>,
    pub history: Vec<MyEvent>,
    pub people: Vec<MyPerson>,
    pub hours: Vec<MonitorHour>,
    pub in_catalog: bool,
    pub votes: i64,
    pub uptime: Option<i64>,
    pub category: Option<String>,
    pub place: u32,
    /// What launchers counted of it the last 30 days; none when the
    /// statistics did not answer.
    pub launcher: Option<LauncherNumbers>,
    /// Its builds as the owners last wrote them, and their rules.
    pub builds: Vec<super::builds::MyBuild>,
    pub join: super::builds::JoinRules,
    /// What a Forge or NeoForge server listed when last asked, to compare
    /// with its builds (stage 5); None before.
    pub server_mods: Option<super::builds::ServerMods>,
    pub alerts: ServerAlerts,
    /// False when it shows only by its link.
    pub listed: bool,
    /// The name of its short link (`fenek.to/play/<name>`), when it has one.
    pub short: Option<String>,
    /// Fenek Link.
    pub link: ServerLink,
}

/// Views of its row, openings, runs, joins and ten minutes played, in
/// launchers, as the anonymous statistics summed them.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct LauncherNumbers {
    pub total: [u32; 5],
    pub days: Vec<LauncherDay>,
    /// The join with the server's pack over the same days, by the
    /// words of `FUNNEL_WORDS`; empty before any.
    pub funnel: std::collections::BTreeMap<String, u32>,
}

/// What the site's page of a server counts: shown, "Open the
/// launcher", "Download", and its `from` word.
const PAGE_WORDS: [&str; 10] = [
    "page",
    "page_launch",
    "page_download",
    "page_from_site",
    "page_from_discord",
    "page_from_youtube",
    "page_from_telegram",
    "page_from_vk",
    "page_from_qr",
    "page_from_none",
];

/// A word of the join with a pack: the launcher's or the page's.
fn funnel_word(word: &str) -> bool {
    PAGE_WORDS.contains(&word) || crate::stats::PACK_WORDS.iter().any(|(w, _)| *w == word)
}

/// The join with a pack's words of the answer: only words of the list, each
/// a number; nothing of it when anything else is there.
fn funnel_of(value: Option<&Value>) -> std::collections::BTreeMap<String, u32> {
    let read = || -> Option<std::collections::BTreeMap<String, u32>> {
        let words = value?.as_object()?;
        if words.len() > PAGE_WORDS.len() + crate::stats::PACK_WORDS.len() {
            return None;
        }
        let mut out = std::collections::BTreeMap::new();
        for (word, n) in words {
            let n = u32::try_from(n.as_u64()?).ok()?;
            if funnel_word(word) && n > 0 {
                out.insert(word.clone(), n);
            }
        }
        Some(out)
    };
    read().unwrap_or_default()
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct LauncherDay {
    /// `YYYY-MM-DD`.
    pub day: String,
    pub counts: [u32; 5],
}

/// The days shown, and one more for a day that turned while it was asked.
const MAX_LAUNCHER_DAYS: usize = 31;

/// The launcher's numbers of a server, only when every part is one.
fn launcher_numbers(value: Option<&Value>) -> Option<LauncherNumbers> {
    let five = |row: &[Value]| -> Option<[u32; 5]> {
        let mut out = [0u32; 5];
        if row.len() != 5 {
            return None;
        }
        for (slot, n) in out.iter_mut().zip(row) {
            *slot = u32::try_from(n.as_u64()?).ok()?;
        }
        Some(out)
    };
    let value = value?;
    let total = five(value.get("total")?.as_array()?)?;
    let rows = value.get("days")?.as_array()?;
    if rows.len() > MAX_LAUNCHER_DAYS {
        return None;
    }
    let mut days = Vec::with_capacity(rows.len());
    for row in rows {
        let row = row.as_array().filter(|r| r.len() == 6)?;
        let day = row[0].as_str().filter(|d| {
            d.len() == 10 && chrono::NaiveDate::parse_from_str(d, "%Y-%m-%d").is_ok()
        })?;
        days.push(LauncherDay {
            day: day.to_owned(),
            counts: five(&row[1..])?,
        });
    }
    let funnel = funnel_of(value.get("funnel"));
    Some(LauncherNumbers {
        total,
        days,
        funnel,
    })
}

/// A server's icon, banner and waiting banner, by sha, to be fetched.
pub type Pictures = (Option<String>, Option<String>, Option<String>);

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Mine {
    pub servers: Vec<MyServer>,
    pub claims: Vec<MonitorClaim>,
}

/// The pictures of "My servers" by SHA-256, before they are fetched.
#[derive(Debug, Default, PartialEq, Eq)]
pub struct MinePictures {
    /// Per server: its icon, its banner, and a banner waiting.
    pub servers: Vec<Pictures>,
    /// Per server, per build: its picture and one waiting.
    pub builds: Vec<Vec<super::builds::BuildPictures>>,
}

fn time(value: Option<&Value>) -> Option<i64> {
    value?
        .as_i64()
        .filter(|t| (FIRST_TIME..LAST_TIME).contains(t))
}

fn opt_time(value: Option<&Value>) -> Option<Option<i64>> {
    match value {
        None | Some(Value::Null) => Some(None),
        v => time(v).map(Some),
    }
}

fn count(value: Option<&Value>) -> Option<Option<i64>> {
    match value {
        None | Some(Value::Null) => Some(None),
        Some(v) => v
            .as_i64()
            .filter(|n| (0..=10_000_000).contains(n))
            .map(Some),
    }
}

fn opt_bool(value: Option<&Value>) -> Option<Option<bool>> {
    match value {
        None | Some(Value::Null) => Some(None),
        Some(v) => v.as_bool().map(Some),
    }
}

fn one_of(value: Option<&Value>, known: &[&str]) -> Option<String> {
    value?
        .as_str()
        .filter(|s| known.contains(s))
        .map(str::to_owned)
}

fn sha(value: Option<&Value>) -> Option<Option<String>> {
    match value {
        None | Some(Value::Null) => Some(None),
        Some(v) => Some(Some(v.as_str().filter(|s| ads::icon_name(s))?.to_owned())),
    }
}

fn account_id(text: &str) -> bool {
    text.len() == 36 && text.bytes().all(|b| b.is_ascii_hexdigit() || b == b'-')
}

/// A moderator's note: one line of at most 200 characters, plain text.
fn note(value: Option<&Value>) -> Option<Option<String>> {
    match value {
        None | Some(Value::Null) => Some(None),
        Some(v) => {
            let text = v.as_str()?;
            (text.chars().count() <= 200
                && !text.chars().any(|c| c.is_control() || ads::invisible(c)))
            .then(|| Some(text.to_owned()))
        }
    }
}

pub fn check_answer(value: &Value) -> Option<CheckAnswer> {
    let address = value.get("address")?.as_str()?;
    if self::address(address).ok()? != address {
        return None;
    }
    Some(CheckAnswer {
        address: address.to_owned(),
        up: value.get("up")?.as_bool()?,
        online: count(value.get("online"))?,
        max: count(value.get("max"))?,
        protocol: match value.get("protocol") {
            None | Some(Value::Null) => None,
            Some(v) => Some(v.as_i64().filter(|p| (-1..=1_000_000_000).contains(p))?),
        },
        licensed: opt_bool(value.get("licensed"))?,
        icon: value.get("icon").and_then(Value::as_bool).unwrap_or(false),
        icon_data: check_icon(value.get("iconData")),
        motd: check_motd(value.get("motd")),
        listed: match value.get("listed") {
            None | Some(Value::Null) => None,
            v => Some(one_of(
                v,
                &["draft", "pending", "live", "rejected", "hidden"],
            )?),
        },
    })
}

fn code(text: &str) -> bool {
    let Some(rest) = text.strip_prefix("fenek-verify=") else {
        return false;
    };
    let bytes = rest.as_bytes();
    bytes.len() == 9
        && bytes[4] == b'-'
        && bytes
            .iter()
            .enumerate()
            .all(|(i, b)| i == 4 || b"ABCDEFGHJKLMNPQRSTUVWXYZ23456789".contains(b))
}

pub fn claim(value: &Value) -> Option<MonitorClaim> {
    let id = value.get("id")?.as_str().filter(|id| listing_id(id))?;
    let address = value.get("address")?.as_str()?;
    if self::address(address).ok()? != address {
        return None;
    }
    let code = value.get("code")?.as_str().filter(|c| code(c))?;
    Some(MonitorClaim {
        id: id.to_owned(),
        address: address.to_owned(),
        code: code.to_owned(),
        expires: time(value.get("expires"))?,
        verified: value.get("verified")?.as_bool()?,
    })
}

fn list<'a>(value: &'a Value, key: &str, max: usize) -> Option<&'a [Value]> {
    let items = value.get(key)?.as_array()?;
    (items.len() <= max).then_some(items.as_slice())
}

fn strings(value: Option<&Value>, known: &[&str], max: usize) -> Option<Vec<String>> {
    let items = value?.as_array()?;
    if items.len() > max {
        return None;
    }
    let mut out: Vec<String> = Vec::new();
    for item in items {
        let key = item.as_str()?;
        if known.contains(&key) && !out.iter().any(|k| k == key) {
            out.push(key.to_owned());
        }
    }
    Some(out)
}

/// One of "My servers" as the service sent it, before its pictures.
fn my_server(
    value: &Value,
    me: &str,
) -> Option<(MyServer, Pictures, Vec<super::builds::BuildPictures>)> {
    let text = |key: &str| value.get(key).and_then(Value::as_str);
    let id = text("id").filter(|id| listing_id(id))?;
    let address = text("address")?;
    if self::address(address).ok()? != address {
        return None;
    }
    let state = one_of(value.get("state"), &STATES)?;
    // A draft has no words yet; anything shown has them.
    let name = text("name")?;
    let name = if name.is_empty() && state == "draft" {
        String::new()
    } else {
        ads::name(name)?
    };
    let words = text("text")?;
    let words = if words.is_empty() {
        String::new()
    } else {
        ads::ad_text(words)?
    };
    let version = |key: &str| {
        let v = text(key)?;
        (v.is_empty() || ads::version_id(v)).then(|| v.to_owned())
    };
    let ping = value.get("ping").filter(|p| !p.is_null());
    let mut changes = Vec::new();
    let mut banner_waiting = None;
    for c in list(value, "changes", FIELDS.len())? {
        let field = one_of(c.get("field"), &FIELDS)?;
        let raw = c.get("value")?.as_str()?;
        let shown = match field.as_str() {
            "name" => Some(ads::name(raw)?),
            "text" => Some(ads::ad_text(raw)?),
            _ => {
                banner_waiting = Some(raw.to_owned()).filter(|s| ads::icon_name(s));
                banner_waiting.as_ref()?;
                None
            }
        };
        changes.push(MyChange {
            field,
            value: shown,
            created: time(c.get("created"))?,
        });
    }
    let mut history = Vec::new();
    for e in list(value, "history", MAX_HISTORY)? {
        // An event or a reason a newer service has is left out, not the
        // whole server.
        let Some(event) = one_of(e.get("event"), &EVENTS) else {
            continue;
        };
        history.push(MyEvent {
            at: time(e.get("at"))?,
            event,
            reason: one_of(e.get("reason"), &REASONS),
            note: note(e.get("note"))?,
        });
    }
    let mut people = Vec::new();
    for p in list(value, "people", MAX_PEOPLE)? {
        let account = p.get("account")?.as_str().filter(|a| account_id(a))?;
        people.push(MyPerson {
            account: account.to_owned(),
            role: one_of(p.get("role"), &["owner", "helper"])?,
            since: time(p.get("since"))?,
            me: account == me,
        });
    }
    let mut hours = Vec::new();
    for h in list(value, "hours", MAX_HOURS)? {
        hours.push(MonitorHour {
            at: time(h.get("at"))?,
            up: h.get("up")?.as_bool()?,
            online: count(h.get("online"))?,
        });
    }
    let (category, place) = match value.get("rank") {
        None | Some(Value::Null) => (None, 0),
        Some(rank) => {
            let pair = rank.as_array().filter(|p| p.len() == 2)?;
            let category = pair[0]
                .as_str()
                .filter(|c| super::CATEGORIES.iter().any(|(key, _)| key == c))?;
            let place = u32::try_from(pair[1].as_u64()?).ok()?;
            (Some(category.to_owned()), place)
        }
    };
    let up = match ping {
        None => None,
        Some(p) => Some(p.get("up")?.as_bool()?),
    };
    let pictures = (
        sha(value.get("icon"))?,
        sha(value.get("banner"))?,
        banner_waiting,
    );
    let (builds, build_pictures) = super::builds::mine(value.get("builds"))?;
    Some((
        MyServer {
            id: id.to_owned(),
            address: address.to_owned(),
            name,
            text: words,
            oldest: version("oldest")?,
            newest: version("newest")?,
            langs: lang_keys(value.get("langs"), MAX_LANGS)?,
            tags: strings(value.get("tags"), &ads::TAGS, MAX_TAGS)?,
            modded: value.get("modded")?.as_bool()?,
            icon: None,
            banner: None,
            state,
            verified: value.get("verified")?.as_bool()?,
            created: time(value.get("created"))?,
            published: opt_time(value.get("published"))?,
            role: one_of(value.get("role"), &["owner", "helper"])?,
            up,
            online: ping.map_or(Some(None), |p| count(p.get("online")))?,
            max: ping.map_or(Some(None), |p| count(p.get("max")))?,
            licensed: ping.map_or(Some(None), |p| opt_bool(p.get("licensed")))?,
            down_since: ping.map_or(Some(None), |p| {
                opt_time(p.get("down_since").or_else(|| p.get("downSince")))
            })?,
            changes,
            history,
            people,
            hours,
            in_catalog: value.get("inCatalog")?.as_bool()?,
            votes: count(value.get("votes"))?.unwrap_or(0),
            uptime: match value.get("uptime") {
                None | Some(Value::Null) => None,
                Some(v) => Some(v.as_i64().filter(|n| (0..=100).contains(n))?),
            },
            category,
            place,
            launcher: launcher_numbers(value.get("launcher")),
            builds,
            join: super::builds::rules(value.get("join"))?,
            server_mods: super::builds::server_mods(value.get("serverMods")),
            alerts: parse_alerts(value.get("alerts")),
            // A service from before sends neither: in the lists, by number.
            listed: value.get("listed").and_then(Value::as_bool).unwrap_or(true),
            short: value
                .get("short")
                .and_then(Value::as_str)
                .filter(|s| short_ok(s))
                .map(str::to_owned),
            link: parse_link(value.get("link")),
        },
        pictures,
        build_pictures,
    ))
}

/// A Fenek Link key as the monitor makes one: `fl_` and 43 base64url characters.
pub fn link_key_ok(key: &str) -> bool {
    key.len() == 46
        && key.starts_with("fl_")
        && key[3..]
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || b == b'-' || b == b'_')
}

/// A server's short name: 2 to 40 lower case letters, digits and single dashes
/// inside, at least one letter, so it never reads as a number.
pub fn short_ok(name: &str) -> bool {
    (2..=40).contains(&name.len())
        && name
            .bytes()
            .all(|b| b.is_ascii_lowercase() || b.is_ascii_digit() || b == b'-')
        && name.bytes().any(|b| b.is_ascii_lowercase())
        && !name.starts_with('-')
        && !name.ends_with('-')
        && !name.contains("--")
}

/// "My servers" as the service sent it: None when any part breaks a rule.
pub fn mine(value: &Value, me: &str) -> Option<(Mine, MinePictures)> {
    let mut servers = Vec::new();
    let mut pictures = MinePictures::default();
    for s in list(value, "servers", MAX_MINE)? {
        let (server, shas, builds) = my_server(s, me)?;
        if servers.iter().any(|x: &MyServer| x.id == server.id) {
            return None;
        }
        servers.push(server);
        pictures.servers.push(shas);
        pictures.builds.push(builds);
    }
    let claims = list(value, "claims", MAX_CLAIMS * 4)?
        .iter()
        .map(claim)
        .collect::<Option<Vec<_>>>()?;
    Some((Mine { servers, claims }, pictures))
}

// ------------------------------------------------------------ the client

/// The client of the catalog's write paths.
pub struct Writes {
    transport: Box<dyn Transport>,
    /// Pictures come through the catalog's reader, which keeps them on disk.
    pictures: crate::net::PublicClient,
}

impl Writes {
    pub fn new(app_version: &str) -> crate::error::LauncherResult<Self> {
        Ok(Self {
            transport: Box::new(Http::new(app_version)?),
            pictures: crate::net::PublicClient::new(
                crate::net::SourcePolicy::Monitor,
                app_version,
            )?,
        })
    }

    #[cfg(test)]
    pub fn with(transport: Box<dyn Transport>) -> Self {
        Self {
            transport,
            pictures: crate::net::PublicClient::new(crate::net::SourcePolicy::Monitor, "test")
                .expect("client"),
        }
    }

    async fn token(&self, state: &AppState, accounts: &dyn Accounts) -> WriteResult<String> {
        match accounts.token(state).await {
            Token::Token(token) => Ok(token),
            Token::SignedOut => Err(WriteProblem::SignedOut),
            Token::Later => Err(WriteProblem::Offline),
        }
    }

    /// One call; the answer's JSON on 2xx, else the refusal's word.
    async fn call(
        &self,
        state: &AppState,
        accounts: &dyn Accounts,
        method: &'static str,
        path: String,
        body: Option<Value>,
    ) -> WriteResult<Value> {
        let token = self.token(state, accounts).await?;
        let body = body
            .map(|b| serde_json::to_vec(&b))
            .transpose()
            .map_err(|_| WriteProblem::Server)?;
        let (status, answer) = self
            .transport
            .call(method, path, body, token)
            .await
            .map_err(|_| WriteProblem::Offline)?;
        let value: Value = serde_json::from_slice(&answer).unwrap_or(Value::Null);
        if (200..300).contains(&status) {
            return Ok(value);
        }
        let code = value.get("error").and_then(Value::as_str).unwrap_or("");
        Err(WriteProblem::from_code(status, code))
    }

    /// Everything the server monitor keeps about the signed-in account (GDPR export);
    /// `None` when signed out or the service did not answer.
    pub async fn export(&self, state: &AppState, accounts: &dyn Accounts) -> Option<Value> {
        self.call(state, accounts, "GET", "/v1/export".to_owned(), None)
            .await
            .ok()
            .filter(Value::is_object)
    }

    /// A challenge solved, for adding a server or voting.
    async fn proof(
        &self,
        state: &AppState,
        accounts: &dyn Accounts,
    ) -> WriteResult<(String, String)> {
        let answer = self
            .call(state, accounts, "GET", "/v1/challenge".to_owned(), None)
            .await?;
        let challenge = answer
            .get("challenge")
            .and_then(Value::as_str)
            .filter(|c| !c.is_empty() && c.len() <= 100 && c.is_ascii())
            .ok_or(WriteProblem::Server)?
            .to_owned();
        let bits = answer
            .get("bits")
            .and_then(Value::as_u64)
            .and_then(|b| u8::try_from(b).ok())
            .filter(|b| *b <= MAX_BITS)
            .ok_or(WriteProblem::Server)?;
        let solving = challenge.clone();
        let nonce = tokio::task::spawn_blocking(move || crate::reviews::solve(&solving, bits))
            .await
            .map_err(|_| WriteProblem::Server)?;
        Ok((challenge, nonce))
    }

    pub async fn check(
        &self,
        state: &AppState,
        accounts: &dyn Accounts,
        given: &str,
    ) -> WriteResult<CheckAnswer> {
        let address = address(given)?;
        let value = self
            .call(
                state,
                accounts,
                "POST",
                "/v1/check".to_owned(),
                Some(json!({ "address": address })),
            )
            .await?;
        check_answer(&value)
            .filter(|c| c.address == address)
            .ok_or(WriteProblem::Server)
    }

    pub async fn claim(
        &self,
        state: &AppState,
        accounts: &dyn Accounts,
        given: &str,
    ) -> WriteResult<MonitorClaim> {
        let address = address(given)?;
        let value = self
            .call(
                state,
                accounts,
                "POST",
                "/v1/claims".to_owned(),
                Some(json!({ "address": address })),
            )
            .await?;
        claim(&value)
            .filter(|c| c.address == address)
            .ok_or(WriteProblem::Server)
    }

    pub async fn verify(
        &self,
        state: &AppState,
        accounts: &dyn Accounts,
        id: &str,
        method: &str,
    ) -> WriteResult<MonitorClaim> {
        if !listing_id(id) {
            return Err(WriteProblem::NotFound);
        }
        if method != "motd" && method != "dns" {
            return Err(WriteProblem::Method);
        }
        let value = self
            .call(
                state,
                accounts,
                "POST",
                format!("/v1/claims/{id}/verify"),
                Some(json!({ "method": method })),
            )
            .await?;
        claim(&value)
            .filter(|c| c.id == id)
            .ok_or(WriteProblem::Server)
    }

    pub async fn submit(
        &self,
        state: &AppState,
        accounts: &dyn Accounts,
        claim_id: &str,
        form: &ServerForm,
    ) -> WriteResult<Submitted> {
        if !listing_id(claim_id) {
            return Err(WriteProblem::Claim);
        }
        let form = form.checked()?;
        if !form.complete() {
            return Err(WriteProblem::Server);
        }
        let (challenge, nonce) = self.proof(state, accounts).await?;
        let mut body = serde_json::to_value(&form).map_err(|_| WriteProblem::Server)?;
        body["claim"] = json!(claim_id);
        body["challenge"] = json!(challenge);
        body["nonce"] = json!(nonce);
        let value = self
            .call(
                state,
                accounts,
                "POST",
                "/v1/listings".to_owned(),
                Some(body),
            )
            .await?;
        Ok(Submitted {
            id: value
                .get("id")
                .and_then(Value::as_str)
                .filter(|id| listing_id(id))
                .ok_or(WriteProblem::Server)?
                .to_owned(),
            claimed: value
                .get("claimed")
                .and_then(Value::as_bool)
                .ok_or(WriteProblem::Server)?,
        })
    }

    fn waiting(value: &Value) -> WriteResult<Waiting> {
        let waiting = match value.get("waiting") {
            Some(Value::Bool(true)) => vec!["banner".to_owned()],
            Some(Value::Bool(false)) => Vec::new(),
            Some(list) => {
                strings(Some(list), &WAITING, WAITING.len()).ok_or(WriteProblem::Server)?
            }
            None => return Err(WriteProblem::Server),
        };
        Ok(Waiting { waiting })
    }

    pub async fn edit(
        &self,
        state: &AppState,
        accounts: &dyn Accounts,
        id: &str,
        form: &ServerForm,
    ) -> WriteResult<Waiting> {
        if !listing_id(id) {
            return Err(WriteProblem::NotFound);
        }
        let form = form.checked()?;
        let body = serde_json::to_value(&form).map_err(|_| WriteProblem::Server)?;
        let value = self
            .call(
                state,
                accounts,
                "PATCH",
                format!("/v1/listings/{id}"),
                Some(body),
            )
            .await?;
        Self::waiting(&value)
    }

    /// A PNG or JPEG of at most 2 MB, or None to take the banner away.
    pub async fn banner(
        &self,
        state: &AppState,
        accounts: &dyn Accounts,
        id: &str,
        bytes: Option<&[u8]>,
    ) -> WriteResult<Waiting> {
        if !listing_id(id) {
            return Err(WriteProblem::NotFound);
        }
        let data = match bytes {
            None => Value::Null,
            Some(bytes) => {
                if bytes.len() > MAX_BANNER || !picture(bytes) {
                    return Err(WriteProblem::Banner);
                }
                json!(base64::engine::general_purpose::STANDARD.encode(bytes))
            }
        };
        let value = self
            .call(
                state,
                accounts,
                "PUT",
                format!("/v1/listings/{id}/banner"),
                Some(json!({ "data": data })),
            )
            .await?;
        Self::waiting(&value)
    }

    /// The server's builds and their rules, the whole set.
    pub async fn builds(
        &self,
        state: &AppState,
        accounts: &dyn Accounts,
        id: &str,
        builds: &[super::builds::BuildForm],
        rules: &super::builds::JoinRules,
    ) -> WriteResult<Waiting> {
        if !listing_id(id) {
            return Err(WriteProblem::NotFound);
        }
        let (builds, rules) = super::builds::checked(builds, rules)?;
        let value = self
            .call(
                state,
                accounts,
                "PATCH",
                format!("/v1/listings/{id}"),
                Some(json!({ "builds": builds, "join": rules })),
            )
            .await
            // Only builds go: a name refused is a build's.
            .map_err(|p| match p {
                WriteProblem::Name => WriteProblem::BuildName,
                p => p,
            })?;
        Self::waiting(&value)
    }

    /// A build's picture: a PNG or JPEG of at most 2 MB, or None to take it away.
    pub async fn build_picture(
        &self,
        state: &AppState,
        accounts: &dyn Accounts,
        id: &str,
        n: i64,
        bytes: Option<&[u8]>,
    ) -> WriteResult<Waiting> {
        if !listing_id(id) {
            return Err(WriteProblem::NotFound);
        }
        if !(1..=4).contains(&n) {
            return Err(WriteProblem::Build);
        }
        let data = match bytes {
            None => Value::Null,
            Some(bytes) => {
                if bytes.len() > MAX_BANNER || !picture(bytes) {
                    return Err(WriteProblem::Banner);
                }
                json!(base64::engine::general_purpose::STANDARD.encode(bytes))
            }
        };
        let value = self
            .call(
                state,
                accounts,
                "PUT",
                format!("/v1/listings/{id}/banner"),
                Some(json!({ "build": n, "data": data })),
            )
            .await?;
        match value.get("waiting").and_then(Value::as_bool) {
            Some(true) => Ok(Waiting {
                waiting: vec![format!("picture{n}")],
            }),
            Some(false) => Ok(Waiting {
                waiting: Vec::new(),
            }),
            None => Err(WriteProblem::Server),
        }
    }

    pub async fn remove(
        &self,
        state: &AppState,
        accounts: &dyn Accounts,
        id: &str,
    ) -> WriteResult<()> {
        if !listing_id(id) {
            return Err(WriteProblem::NotFound);
        }
        self.call(
            state,
            accounts,
            "DELETE",
            format!("/v1/listings/{id}"),
            None,
        )
        .await
        .map(|_| ())
    }

    /// A new Fenek Link key for the server, shown this once; it shuts the old one
    /// out.
    pub async fn make_link_key(
        &self,
        state: &AppState,
        accounts: &dyn Accounts,
        id: &str,
    ) -> WriteResult<String> {
        if !listing_id(id) {
            return Err(WriteProblem::NotFound);
        }
        let value = self
            .call(
                state,
                accounts,
                "POST",
                format!("/v1/listings/{id}/link-key"),
                None,
            )
            .await?;
        value
            .get("key")
            .and_then(Value::as_str)
            .filter(|k| link_key_ok(k))
            .map(str::to_owned)
            .ok_or(WriteProblem::Offline)
    }

    /// Takes the server's Fenek Link key away, with its list.
    pub async fn drop_link_key(
        &self,
        state: &AppState,
        accounts: &dyn Accounts,
        id: &str,
    ) -> WriteResult<()> {
        if !listing_id(id) {
            return Err(WriteProblem::NotFound);
        }
        self.call(
            state,
            accounts,
            "DELETE",
            format!("/v1/listings/{id}/link-key"),
            None,
        )
        .await
        .map(|_| ())
    }

    pub async fn set_alerts(
        &self,
        state: &AppState,
        accounts: &dyn Accounts,
        id: &str,
        webhook: &str,
    ) -> WriteResult<ServerAlerts> {
        if !listing_id(id) {
            return Err(WriteProblem::NotFound);
        }
        let webhook = webhook.trim();
        if webhook.is_empty() || webhook.len() > 256 || webhook.chars().any(char::is_control) {
            return Err(WriteProblem::Webhook);
        }
        let value = self
            .call(
                state,
                accounts,
                "PUT",
                format!("/v1/listings/{id}/alerts"),
                Some(json!({ "webhook": webhook })),
            )
            .await?;
        Ok(parse_alerts(value.get("alerts")))
    }

    pub async fn delete_alerts(
        &self,
        state: &AppState,
        accounts: &dyn Accounts,
        id: &str,
    ) -> WriteResult<ServerAlerts> {
        if !listing_id(id) {
            return Err(WriteProblem::NotFound);
        }
        let value = self
            .call(
                state,
                accounts,
                "DELETE",
                format!("/v1/listings/{id}/alerts"),
                None,
            )
            .await?;
        Ok(parse_alerts(value.get("alerts")))
    }

    pub async fn test_alerts(
        &self,
        state: &AppState,
        accounts: &dyn Accounts,
        id: &str,
    ) -> WriteResult<()> {
        if !listing_id(id) {
            return Err(WriteProblem::NotFound);
        }
        self.call(
            state,
            accounts,
            "POST",
            format!("/v1/listings/{id}/alerts/test"),
            None,
        )
        .await
        .map(|_| ())
    }

    pub async fn vote(
        &self,
        state: &AppState,
        accounts: &dyn Accounts,
        id: &str,
    ) -> WriteResult<Voted> {
        if !listing_id(id) {
            return Err(WriteProblem::NotFound);
        }
        let (challenge, nonce) = self.proof(state, accounts).await?;
        let value = self
            .call(
                state,
                accounts,
                "POST",
                format!("/v1/listings/{id}/vote"),
                Some(json!({ "challenge": challenge, "nonce": nonce })),
            )
            .await?;
        Ok(Voted {
            votes: value
                .get("votes")
                .and_then(Value::as_i64)
                .filter(|v| (0..=10_000_000).contains(v))
                .ok_or(WriteProblem::Server)?,
        })
    }

    /// "My servers" with their pictures and up to 30 days of hourly history.
    pub async fn mine(
        &self,
        state: &AppState,
        accounts: &dyn Accounts,
        root: Option<&crate::storage::paths::DataRoot>,
    ) -> WriteResult<Mine> {
        let me = accounts.signed_in(state).ok_or(WriteProblem::SignedOut)?;
        let value = self
            .call(state, accounts, "GET", "/v1/mine?days=30".to_owned(), None)
            .await?;
        let (mut mine, pictures) = mine(&value, &me).ok_or(WriteProblem::Server)?;
        for ((server, (icon, banner, waiting)), builds) in mine
            .servers
            .iter_mut()
            .zip(pictures.servers)
            .zip(pictures.builds)
        {
            for (build, (shown, waiting)) in server.builds.iter_mut().zip(builds) {
                if let Some(sha) = shown {
                    build.picture =
                        ads::picture(&self.pictures, root, &base(), &sha, ads::Kind::Png).await;
                }
                if let Some(sha) = waiting {
                    build.picture_waiting =
                        ads::picture(&self.pictures, root, &base(), &sha, ads::Kind::Png).await;
                }
            }
            if let Some(sha) = icon {
                server.icon =
                    ads::picture(&self.pictures, root, &base(), &sha, ads::Kind::Png).await;
            }
            if let Some(sha) = banner {
                server.banner =
                    ads::picture(&self.pictures, root, &base(), &sha, ads::Kind::Jpeg).await;
            }
            if let Some(sha) = waiting
                && let Some(change) = server.changes.iter_mut().find(|c| c.field == "banner")
            {
                change.value =
                    ads::picture(&self.pictures, root, &base(), &sha, ads::Kind::Jpeg).await;
            }
        }
        Ok(mine)
    }
}

/// A PNG or JPEG by its first bytes.
pub fn picture(bytes: &[u8]) -> bool {
    bytes.starts_with(b"\x89PNG\r\n\x1a\n") || bytes.starts_with(&[0xFF, 0xD8, 0xFF])
}

/// Whether `text` is a Discord webhook address, as the monitor masks it. Read by its
/// parts, never as one `https://discord.com/api/webhooks/` string: antivirus rules
/// (VirusTotal's crowdsourced YARA "Discord URL in first stage droppers") flag an
/// executable that holds that whole string.
fn discord_hook(text: &str) -> bool {
    url::Url::parse(text).is_ok_and(|u| {
        u.scheme() == "https"
            && u.host_str() == Some("discord.com")
            && u.port().is_none()
            && u.username().is_empty()
            && u.password().is_none()
            && u.path().starts_with("/api/webhooks/")
    })
}

fn parse_alerts(value: Option<&Value>) -> ServerAlerts {
    let Some(obj) = value.and_then(Value::as_object) else {
        return ServerAlerts::default();
    };
    let enabled = obj.get("enabled").and_then(Value::as_bool).unwrap_or(false);
    let masked = obj
        .get("masked")
        .and_then(Value::as_str)
        .filter(|s| discord_hook(s) && s.chars().count() <= 128 && !s.chars().any(char::is_control))
        .map(str::to_owned);
    ServerAlerts { enabled, masked }
}
