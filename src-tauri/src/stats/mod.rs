//! Anonymous statistics without IDs, sent to stats.lapi.sh: once a
//! UTC day a ping with flags (the first of the day, the week, the month,
//! ever) and the week this launcher was installed, and the counts of the
//! server ads the player saw and played. Nothing names the computer
//! or the player: no ID, account, nick, address, path or text of a server;
//! the service adds the country. On by default; Settings → Privacy turns
//! them off, which stops sending and erases what waits here. The day of the
//! last ping and the install week stay, so turning them on again is not a
//! new install.
//!
//! Since stage 2 the launcher also counts its own use (`usage.rs`): runs of
//! the game by version and loader, installs, files by source, the error
//! codes the player saw, and a newcomer's first steps in the weeks after the
//! install. Those go as batches of their own, never with the ad counts.
//!
//! Everything waits in `stats/state.json` until the service has it: the
//! pings of today and yesterday, and the ad counts, sealed into a batch every
//! hour and at exit and kept up to 7 days. Each request carries a random
//! batch ID, so a resend after a lost answer counts once, and a small proof
//! of work. The player sees the last ones as they went in Settings →
//! Privacy → What is sent.

pub mod run;
pub mod system;
pub mod usage;

use std::collections::{BTreeMap, HashMap};
use std::fs;
use std::future::Future;
use std::path::{Path, PathBuf};
use std::pin::Pin;
use std::sync::{Arc, Mutex, OnceLock};
use std::time::Duration;

use chrono::{DateTime, Datelike, NaiveDate, Utc};
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use sha2::{Digest, Sha256};

use crate::error::LauncherResult;
use crate::state::AppState;
use crate::state::dto::NetworkStatus;
use crate::storage::paths::DataRoot;
use crate::sync::lock;

pub use run::AdRun;
pub use usage::{
    Area, Ending, FileSource, Note, PackGame, Section, TOUCH, Usage, crash_game_word,
    phone_title_range,
};

/// stats.lapi.sh on the way in use.
fn base() -> String {
    crate::routes::base(crate::routes::Service::Stats)
}
const SCHEMA: u32 = 1;
/// The wording of the line about the statistics: it shows again, once, when
/// what is counted widens (2: the launcher's own use, stage 2).
/// 3: updates, tabs, mods, worlds and calls; 4: the server catalog, skins,
/// themes, the feed and speed; 5: the catalog's servers by their number, and
/// where ads were seen; 6: the creator's code at the install and the first
/// game.
pub const STATS_NOTICE: u32 = 6;
/// How often what waits is tried.
pub const EVERY: Duration = Duration::from_secs(10 * 60);
/// Ad counts go into a batch this often, and at exit.
const SEAL_EVERY_SECS: i64 = 3600;
/// Batches the service still takes: counts of the last 7 days.
const KEEP_DAYS: i64 = 7;
const MAX_BATCHES: usize = 200;
/// Ads in one batch (the service's limit).
const MAX_ADS: usize = 50;
/// What one ad may count here in a day (the service's limits of a batch).
const MAX_SHOWN: u32 = 300;
const MAX_CLICKS: u32 = 50;
const MAX_PLAYS: u32 = 20;
const MAX_MINUTES: u32 = 24 * 60;
/// Ten minutes on a server count as having played there.
const PLAYED_MINUTES: u32 = 10;
/// The same ad counts as shown again 5 minutes later at the earliest.
const SHOWN_AGAIN_SECS: i64 = 5 * 60;
/// Ads remembered for "seen today", "seen before" and "played before".
const MAX_REMEMBERED: usize = 1000;
const REMEMBER_DAYS: i64 = 400;
/// The work asked for unless the service says otherwise, and the most this
/// launcher does (a few seconds).
const DEFAULT_BITS: u32 = 20;
const MAX_BITS: u32 = 24;
const MAX_ANSWER_BYTES: usize = 16 * 1024;
const MAX_FILE_BYTES: u64 = 8 * 1024 * 1024;

/// A press or a view in a server ad's tile, as the interface tells it.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum AdEvent {
    /// Half of the tile was in view for a second.
    Shown,
    /// The ⋯ menu opened.
    Menu,
    /// The list of the server's versions opened.
    VersionList,
    Copy,
    Report,
    Play,
    /// Play stopped: the server wants a Microsoft account.
    License,
    /// The version Play needed was installed, or its install failed.
    Installed,
    InstallFailed,
    /// The server's card opened: on the Servers tab, a row of the catalog
    /// unfolded, or a row of the feed's servers tile that opens the tab.
    Open,
}

/// Where in the launcher an ad was seen or pressed.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum AdSurface {
    /// The big tile of the feed, Worlds or Installations.
    Tile,
    /// A row of the Servers tab's list.
    List,
    /// The Servers tab's card of the chosen server.
    Card,
    /// A row of the feed's servers tile.
    FeedList,
    /// A paid row over the catalog's first page.
    Catalog,
}

impl AdSurface {
    pub fn word(self) -> &'static str {
        match self {
            AdSurface::Tile => "tile",
            AdSurface::List => "list",
            AdSurface::Card => "card",
            AdSurface::FeedList => "feed_list",
            AdSurface::Catalog => "catalog",
        }
    }
}

/// The places bought on the Servers list: 1 to 15, and the
/// rest as one.
pub const MAX_POSITION: u32 = 15;

/// Where an ad was when it was seen or pressed: the surface, and its place
/// in the service's order of its place (1 first), when it has one.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct AdSpot {
    pub surface: AdSurface,
    #[serde(default)]
    pub position: Option<u32>,
}

impl AdSpot {
    /// `1` to `15`, `16+` past them; none for none or a zero.
    pub fn position_word(self) -> Option<String> {
        match self.position? {
            0 => None,
            n if n <= MAX_POSITION => Some(n.to_string()),
            _ => Some(format!("{}+", MAX_POSITION + 1)),
        }
    }
}

/// Views, card openings and Play of an ad on one surface or at one place.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct SpotCounts {
    #[serde(default, skip_serializing_if = "zero")]
    pub shown: u32,
    #[serde(default, skip_serializing_if = "zero")]
    pub open: u32,
    #[serde(default, skip_serializing_if = "zero")]
    pub play: u32,
}

impl SpotCounts {
    fn add(&mut self, other: &Self) {
        self.shown = self.shown.saturating_add(other.shown);
        self.open = self.open.saturating_add(other.open);
        self.play = self.play.saturating_add(other.play);
    }
}

fn zero(n: &u32) -> bool {
    *n == 0
}

/// What one ad counted on one day, in the service's words.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct AdCounts {
    #[serde(default, skip_serializing_if = "zero")]
    pub shown: u32,
    /// `day`: seen here for the first time today; `ever`: at all.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub reach: Vec<String>,
    #[serde(default, skip_serializing_if = "zero")]
    pub menu: u32,
    #[serde(default, skip_serializing_if = "zero")]
    pub version_list: u32,
    #[serde(default, skip_serializing_if = "zero")]
    pub copy: u32,
    #[serde(default, skip_serializing_if = "zero")]
    pub report: u32,
    #[serde(default, skip_serializing_if = "zero")]
    pub play: u32,
    #[serde(default, skip_serializing_if = "zero")]
    pub license: u32,
    #[serde(default, skip_serializing_if = "zero")]
    pub installed: u32,
    #[serde(default, skip_serializing_if = "zero")]
    pub install_failed: u32,
    #[serde(default, skip_serializing_if = "zero")]
    pub started: u32,
    #[serde(default, skip_serializing_if = "zero")]
    pub joined: u32,
    /// Why the server turned the game away, one word each.
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    pub refused: BTreeMap<String, u32>,
    /// Ten minutes on the server or more.
    #[serde(default, skip_serializing_if = "zero")]
    pub played: u32,
    #[serde(default, skip_serializing_if = "zero")]
    pub minutes: u32,
    /// `day`, `week`: Play pressed again a day or a week after the first time.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub back: Vec<String>,
    /// The versions started, with how often.
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    pub picked: BTreeMap<String, u32>,
    #[serde(default, skip_serializing_if = "zero")]
    pub open: u32,
    /// The views, openings and Play above by surface (`list`, `card`, …).
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    pub surfaces: BTreeMap<String, SpotCounts>,
    /// The same by place in the service's order (`1` to `15`, `16+`).
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    pub positions: BTreeMap<String, SpotCounts>,
}

impl AdCounts {
    fn is_empty(&self) -> bool {
        *self == Self::default()
    }

    fn add(&mut self, other: &Self) {
        let sum = |a: &mut u32, b: u32| *a = a.saturating_add(b);
        sum(&mut self.shown, other.shown);
        sum(&mut self.menu, other.menu);
        sum(&mut self.version_list, other.version_list);
        sum(&mut self.copy, other.copy);
        sum(&mut self.report, other.report);
        sum(&mut self.play, other.play);
        sum(&mut self.license, other.license);
        sum(&mut self.installed, other.installed);
        sum(&mut self.install_failed, other.install_failed);
        sum(&mut self.started, other.started);
        sum(&mut self.joined, other.joined);
        sum(&mut self.played, other.played);
        sum(&mut self.minutes, other.minutes);
        sum(&mut self.open, other.open);
        for (map, more) in [
            (&mut self.surfaces, &other.surfaces),
            (&mut self.positions, &other.positions),
        ] {
            for (key, n) in more {
                map.entry(key.clone()).or_default().add(n);
            }
        }
        for (flags, more) in [
            (&mut self.reach, &other.reach),
            (&mut self.back, &other.back),
        ] {
            for flag in more {
                if !flags.contains(flag) {
                    flags.push(flag.clone());
                }
            }
        }
        for (map, more) in [
            (&mut self.refused, &other.refused),
            (&mut self.picked, &other.picked),
        ] {
            for (key, n) in more {
                sum(map.entry(key.clone()).or_default(), *n);
            }
        }
    }
}

/// Something counted for an ad.
enum Change<'a> {
    Event(AdEvent),
    /// The game started with this version.
    Started(&'a str),
    Joined,
    Refused(&'static str),
    /// Minutes on the server.
    Played(u32),
}

impl Change<'_> {
    /// What this adds to an ad's day that counted `total` so far: nothing
    /// past the day's limits. A view, an opening or Play counts at `spot` too.
    fn within(&self, total: &AdCounts, spot: Option<AdSpot>) -> AdCounts {
        let one = |n: u32, max: u32| u32::from(n < max);
        let mut add = AdCounts::default();
        match *self {
            Change::Event(event) => match event {
                AdEvent::Shown => add.shown = one(total.shown, MAX_SHOWN),
                AdEvent::Menu => add.menu = one(total.menu, MAX_CLICKS),
                AdEvent::VersionList => add.version_list = one(total.version_list, MAX_CLICKS),
                AdEvent::Copy => add.copy = one(total.copy, MAX_CLICKS),
                AdEvent::Report => add.report = one(total.report, MAX_CLICKS),
                AdEvent::Play => add.play = one(total.play, MAX_PLAYS),
                AdEvent::License => add.license = one(total.license, MAX_PLAYS),
                AdEvent::Installed => add.installed = one(total.installed, MAX_PLAYS),
                AdEvent::InstallFailed => {
                    add.install_failed = one(total.install_failed, MAX_PLAYS);
                }
                AdEvent::Open => add.open = one(total.open, MAX_CLICKS),
            },
            Change::Started(version) => {
                add.started = one(total.started, MAX_PLAYS);
                let room =
                    total.picked.len() < MAX_PLAYS as usize || total.picked.contains_key(version);
                if add.started > 0 && room && crate::feed::ads::version_id(version) {
                    add.picked.insert(version.to_owned(), 1);
                }
            }
            Change::Joined => add.joined = one(total.joined, MAX_PLAYS),
            Change::Refused(reason) => {
                if total.refused.values().sum::<u32>() < MAX_PLAYS {
                    add.refused.insert(reason.to_owned(), 1);
                }
            }
            Change::Played(minutes) => {
                add.minutes = minutes.min(MAX_MINUTES.saturating_sub(total.minutes));
                if minutes >= PLAYED_MINUTES {
                    add.played = one(total.played, MAX_PLAYS);
                }
            }
        }
        if let (Change::Event(event), Some(spot)) = (self, spot) {
            let counted = SpotCounts {
                shown: add.shown,
                open: add.open,
                play: add.play,
            };
            if *event != AdEvent::Shown && *event != AdEvent::Open && *event != AdEvent::Play
                || counted == SpotCounts::default()
            {
                return add;
            }
            // Few surfaces and places: the day's limits above bound their sums.
            add.surfaces
                .insert(spot.surface.word().to_owned(), counted.clone());
            if let Some(position) = spot.position_word() {
                add.positions.insert(position, counted);
            }
        }
        add
    }
}

/// A ping or a batch of counts waiting for the service.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
struct Waiting {
    batch: String,
    day: String,
    /// The work done, and for how many bits.
    #[serde(default)]
    work: Option<(u32, String)>,
    /// The interface language and the ads of a batch; none for a ping, which
    /// is written when it goes.
    #[serde(default)]
    counts: Option<Value>,
}

/// At most `MAX_BATCHES` wait: the oldest go first, a newcomer's steps last, since a
/// phone offline for long seals a batch at each trip to the background and a newcomer's
/// steps are sent only once.
fn trim_batches(batches: &mut Vec<Waiting>) {
    while batches.len() > MAX_BATCHES {
        let newcomer = |b: &Waiting| {
            b.counts
                .as_ref()
                .is_some_and(|c| c.get("newcomer").is_some())
        };
        let at = batches.iter().position(|b| !newcomer(b)).unwrap_or(0);
        batches.remove(at);
    }
}

impl Waiting {
    fn new(day: &str, counts: Option<Value>) -> Self {
        Self {
            batch: uuid::Uuid::new_v4().to_string(),
            day: day.to_owned(),
            work: None,
            counts,
        }
    }

    fn valid(&self) -> bool {
        self.batch.len() == 36
            && uuid::Uuid::parse_str(&self.batch).is_ok()
            && parse_day(&self.day).is_some()
            && self.counts.as_ref().is_none_or(Value::is_object)
            && self.work.as_ref().is_none_or(|(bits, nonce)| {
                *bits <= MAX_BITS
                    && (1..=20).contains(&nonce.len())
                    && nonce.bytes().all(|b| b.is_ascii_digit())
            })
    }
}

/// What happened to a server of the catalog that its owners see in
/// "My servers" → "Statistics".
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ServerEvent {
    /// Half of its row in sight for a second.
    Shown,
    /// Opened in full.
    Open,
    /// The game started for it from the catalog.
    Play,
    Joined,
    /// Ten minutes on it or more.
    Played,
    /// A step of a join with the server's pack.
    Pack(PackStep),
    /// Where a join with the server's pack began.
    From(PackFrom),
}

/// The steps of a join with a server's pack, as its owners see them
/// in "Statistics".
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum PackStep {
    /// The window that asks before the first join showed.
    Asked,
    /// The server's pack was installed, or updated before a join.
    Installed,
    Updated,
    /// The game started for the server with its pack: which of its packs,
    /// 1 to 4 (another number counts only the start).
    Play(u8),
    /// "Join right away from now on" was given.
    Trusted,
    /// The 3 seconds' countdown was cancelled.
    Cancelled,
    /// A shortcut to the server was made.
    Shortcut,
    /// The first start of a launcher downloaded from the server's page, with
    /// the server it remembered.
    FirstStart,
}

impl PackStep {
    fn words(self) -> &'static [&'static str] {
        match self {
            Self::Asked => &["pack_asked"],
            Self::Installed => &["pack_installed"],
            Self::Updated => &["pack_updated"],
            Self::Play(1) => &["pack_play", "pack_1"],
            Self::Play(2) => &["pack_play", "pack_2"],
            Self::Play(3) => &["pack_play", "pack_3"],
            Self::Play(4) => &["pack_play", "pack_4"],
            Self::Play(_) => &["pack_play"],
            Self::Trusted => &["pack_trusted"],
            Self::Cancelled => &["pack_cancelled"],
            Self::Shortcut => &["pack_shortcut"],
            Self::FirstStart => &["pack_first_start"],
        }
    }
}

/// Where a join with a server's pack began.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum PackFrom {
    /// A link's `from` word: the server's own site, Discord, YouTube,
    /// Telegram, VK, a QR code.
    Site,
    Discord,
    Youtube,
    Telegram,
    Vk,
    Qr,
    /// A link without a word of the list.
    Link,
    /// The launcher's catalog of servers.
    Catalog,
    /// A shortcut (`--play <n>`).
    Shortcut,
    /// A friend's "Invite friends".
    Friend,
}

impl PackFrom {
    /// A link's `from`: only a word of the list, anything else is `Link`.
    pub fn of_link(from: Option<&str>) -> Self {
        match from {
            Some("site") => Self::Site,
            Some("discord") => Self::Discord,
            Some("youtube") => Self::Youtube,
            Some("telegram") => Self::Telegram,
            Some("vk") => Self::Vk,
            Some("qr") => Self::Qr,
            _ => Self::Link,
        }
    }

    fn word(self) -> &'static str {
        match self {
            Self::Site => "from_site",
            Self::Discord => "from_discord",
            Self::Youtube => "from_youtube",
            Self::Telegram => "from_telegram",
            Self::Vk => "from_vk",
            Self::Qr => "from_qr",
            Self::Link => "from_link",
            Self::Catalog => "from_catalog",
            Self::Shortcut => "from_shortcut",
            Self::Friend => "from_friend",
        }
    }
}

/// The words of a join with a pack the launcher counts, each with
/// its most a day; the window and the sources as presses, the rest as runs.
pub const PACK_WORDS: [(&str, u32); 22] = [
    ("pack_asked", MAX_CLICKS),
    ("pack_installed", MAX_PLAYS),
    ("pack_updated", MAX_PLAYS),
    ("pack_play", MAX_PLAYS),
    ("pack_trusted", MAX_PLAYS),
    ("pack_cancelled", MAX_PLAYS),
    ("pack_shortcut", MAX_PLAYS),
    ("pack_first_start", MAX_PLAYS),
    ("pack_1", MAX_PLAYS),
    ("pack_2", MAX_PLAYS),
    ("pack_3", MAX_PLAYS),
    ("pack_4", MAX_PLAYS),
    ("from_site", MAX_CLICKS),
    ("from_discord", MAX_CLICKS),
    ("from_youtube", MAX_CLICKS),
    ("from_telegram", MAX_CLICKS),
    ("from_vk", MAX_CLICKS),
    ("from_qr", MAX_CLICKS),
    ("from_link", MAX_CLICKS),
    ("from_catalog", MAX_CLICKS),
    ("from_shortcut", MAX_CLICKS),
    ("from_friend", MAX_CLICKS),
];

fn pack_most(word: &str) -> Option<u32> {
    PACK_WORDS
        .iter()
        .find(|(w, _)| *w == word)
        .map(|(_, most)| *most)
}

/// A catalog server's counts of one day, in the service's words.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ServerCounts {
    #[serde(default, skip_serializing_if = "zero")]
    pub shown: u32,
    #[serde(default, skip_serializing_if = "zero")]
    pub open: u32,
    #[serde(default, skip_serializing_if = "zero")]
    pub play: u32,
    #[serde(default, skip_serializing_if = "zero")]
    pub joined: u32,
    #[serde(default, skip_serializing_if = "zero")]
    pub played: u32,
    /// The join with the server's pack, by `PACK_WORDS`.
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    pub funnel: BTreeMap<String, u32>,
}

impl ServerCounts {
    fn is_empty(&self) -> bool {
        *self == Self::default()
    }

    fn add(&mut self, other: &Self) {
        let sum = |a: &mut u32, b: u32| *a = a.saturating_add(b);
        sum(&mut self.shown, other.shown);
        sum(&mut self.open, other.open);
        sum(&mut self.play, other.play);
        sum(&mut self.joined, other.joined);
        sum(&mut self.played, other.played);
        for (word, n) in &other.funnel {
            sum(self.funnel.entry(word.clone()).or_default(), *n);
        }
    }

    /// Only the words of the list, each within its most, none at 0.
    fn tidy(&mut self) {
        self.funnel.retain(|word, n| match pack_most(word) {
            Some(most) => {
                *n = (*n).min(most);
                *n > 0
            }
            None => false,
        });
    }

    /// One more of `event` on a day that counted `self`, within the limits
    /// of an ad's day.
    fn one_more(&self, event: ServerEvent) -> Self {
        let one = |n: u32, max: u32| u32::from(n < max);
        let mut add = Self::default();
        match event {
            ServerEvent::Shown => add.shown = one(self.shown, MAX_SHOWN),
            ServerEvent::Open => add.open = one(self.open, MAX_CLICKS),
            ServerEvent::Play => add.play = one(self.play, MAX_PLAYS),
            ServerEvent::Joined => add.joined = one(self.joined, MAX_PLAYS),
            ServerEvent::Played => add.played = one(self.played, MAX_PLAYS),
            ServerEvent::Pack(step) => {
                for word in step.words() {
                    self.one_word(&mut add, word);
                }
            }
            ServerEvent::From(from) => self.one_word(&mut add, from.word()),
        }
        add
    }

    fn one_word(&self, add: &mut Self, word: &'static str) {
        let Some(most) = pack_most(word) else {
            return;
        };
        if self.funnel.get(word).copied().unwrap_or(0) < most {
            add.funnel.insert(word.to_owned(), 1);
        }
    }
}

/// A server of the catalog: its number there.
pub fn server_id(id: &str) -> bool {
    ad_id(id)
}

/// The ad counts of one day.
#[derive(Debug, Clone, Default, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
struct Day {
    /// Counted since the last batch.
    #[serde(default)]
    open: BTreeMap<String, AdCounts>,
    /// Counted all day, for the limits.
    #[serde(default)]
    total: BTreeMap<String, AdCounts>,
    /// The catalog's servers, by their number: since the last batch
    /// and all day.
    #[serde(default)]
    servers_open: BTreeMap<String, ServerCounts>,
    #[serde(default)]
    servers_total: BTreeMap<String, ServerCounts>,
}

/// An ad played here: the first day, and which returns were counted.
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
struct Played {
    first: String,
    #[serde(default)]
    back_day: bool,
    #[serde(default)]
    back_week: bool,
}

/// `stats/state.json`.
#[derive(Debug, Clone, Default, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
struct Saved {
    /// The week this launcher first ran (`2026-W43`), `old` for one that ran
    /// before the statistics.
    #[serde(default)]
    cohort: Option<String>,
    /// The short link this launcher's file came by (settings' `link_code`), sent
    /// with a newcomer's steps.
    #[serde(default)]
    link: Option<String>,
    /// The day of the last ping the service took, and whether one carried
    /// `ever`.
    #[serde(default)]
    sent_day: Option<String>,
    #[serde(default)]
    ever_sent: bool,
    /// The work the service asked for last.
    #[serde(default)]
    bits: Option<u32>,
    #[serde(default)]
    pings: Vec<Waiting>,
    #[serde(default)]
    batches: Vec<Waiting>,
    #[serde(default)]
    days: BTreeMap<String, Day>,
    /// Ads seen here, with the last day.
    #[serde(default)]
    seen: BTreeMap<String, String>,
    #[serde(default)]
    played: BTreeMap<String, Played>,
    /// When counts last went into a batch.
    #[serde(default)]
    sealed: Option<DateTime<Utc>>,
    /// The last ping and batch the service took, as they went.
    #[serde(default)]
    last_ping: Option<Value>,
    #[serde(default)]
    last_counts: Option<Value>,
    /// The launcher's own use, by day: since the last batch, and all day.
    #[serde(default)]
    usage: BTreeMap<String, UsageDay>,
    /// A newcomer's steps counted (each once ever), and those not in a batch
    /// yet.
    #[serde(default)]
    steps: Vec<String>,
    #[serde(default)]
    steps_open: Vec<String>,
    #[serde(default)]
    last_usage: Option<Value>,
    #[serde(default)]
    last_newcomer: Option<Value>,
}

/// One day of the launcher's own use.
#[derive(Debug, Clone, Default, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
struct UsageDay {
    #[serde(default)]
    open: Usage,
    #[serde(default)]
    total: Usage,
}

/// Each of the newcomer's steps once, in their order.
fn steps_of(steps: &[String]) -> Vec<String> {
    usage::STEPS
        .iter()
        .filter(|s| steps.iter().any(|t| t == *s))
        .map(|s| (*s).to_owned())
        .collect()
}

/// An ad's number as the ads service writes it.
pub fn ad_id(id: &str) -> bool {
    (1..=12).contains(&id.len()) && id.bytes().all(|b| b.is_ascii_digit()) && !id.starts_with('0')
}

fn day_text(day: NaiveDate) -> String {
    day.format("%Y-%m-%d").to_string()
}

fn parse_day(text: &str) -> Option<NaiveDate> {
    (text.len() == 10)
        .then(|| NaiveDate::parse_from_str(text, "%Y-%m-%d").ok())
        .flatten()
}

/// `2026-W43`, the ISO week of a day.
pub fn week_of(day: NaiveDate) -> String {
    let week = day.iso_week();
    format!("{}-W{:02}", week.year(), week.week())
}

fn cohort_valid(text: &str) -> bool {
    text == "old"
        || text.split_once("-W").is_some_and(|(year, week)| {
            year.len() == 4
                && week.len() == 2
                && year.bytes().chain(week.bytes()).all(|b| b.is_ascii_digit())
        })
}

impl Saved {
    /// Whatever the file says, within the limits.
    fn bound(&mut self) {
        self.pings.retain(Waiting::valid);
        self.pings.truncate(4);
        self.batches.retain(Waiting::valid);
        trim_batches(&mut self.batches);
        self.days.retain(|day, _| parse_day(day).is_some());
        while self.days.len() > KEEP_DAYS as usize + 2 {
            self.days.pop_first();
        }
        for day in self.days.values_mut() {
            for ads in [&mut day.open, &mut day.total] {
                ads.retain(|ad, _| ad_id(ad));
                while ads.len() > MAX_REMEMBERED {
                    ads.pop_last();
                }
            }
            for servers in [&mut day.servers_open, &mut day.servers_total] {
                servers.retain(|id, _| server_id(id));
                servers.values_mut().for_each(ServerCounts::tidy);
                while servers.len() > MAX_REMEMBERED {
                    servers.pop_last();
                }
            }
        }
        self.seen
            .retain(|ad, day| ad_id(ad) && parse_day(day).is_some());
        self.played
            .retain(|ad, played| ad_id(ad) && parse_day(&played.first).is_some());
        // A file that lost its week is not a new install.
        if self.cohort.as_deref().is_some_and(|c| !cohort_valid(c)) {
            self.cohort = Some("old".to_owned());
        }
        if self
            .sent_day
            .as_deref()
            .is_some_and(|d| parse_day(d).is_none())
        {
            self.sent_day = None;
        }
        self.bits = self.bits.filter(|b| *b <= MAX_BITS);
        self.usage.retain(|day, _| parse_day(day).is_some());
        while self.usage.len() > KEEP_DAYS as usize + 2 {
            self.usage.pop_first();
        }
        for day in self.usage.values_mut() {
            day.open.bound();
            day.total.bound();
        }
        self.steps = steps_of(&self.steps);
        self.steps_open = steps_of(&self.steps_open);
        self.forget_old(None);
    }

    /// Ads not seen or played for a long time, and the oldest past the limit.
    fn forget_old(&mut self, today: Option<NaiveDate>) {
        if let Some(today) = today {
            let recent =
                |day: &str| parse_day(day).is_some_and(|d| (today - d).num_days() <= REMEMBER_DAYS);
            self.seen.retain(|_, day| recent(day));
            self.played.retain(|_, played| recent(&played.first));
        }
        while self.seen.len() > MAX_REMEMBERED {
            let oldest = self
                .seen
                .iter()
                .min_by(|a, b| a.1.cmp(b.1))
                .map(|(ad, _)| ad.clone());
            if let Some(ad) = oldest {
                self.seen.remove(&ad);
            }
        }
        while self.played.len() > MAX_REMEMBERED {
            let oldest = self
                .played
                .iter()
                .min_by(|a, b| a.1.first.cmp(&b.1.first))
                .map(|(ad, _)| ad.clone());
            if let Some(ad) = oldest {
                self.played.remove(&ad);
            }
        }
    }

    /// The counts of each day into batches of at most 50 ads.
    fn seal(&mut self, now: DateTime<Utc>, ui: &str, os: &str) {
        for (day, counts) in &mut self.days {
            let ads: Vec<Value> = std::mem::take(&mut counts.open)
                .into_iter()
                .filter(|(_, c)| !c.is_empty())
                .filter_map(|(ad, c)| {
                    let mut value = serde_json::to_value(c).ok()?;
                    value["ad"] = json!(ad);
                    Some(value)
                })
                .collect();
            for chunk in ads.chunks(MAX_ADS) {
                self.batches
                    .push(Waiting::new(day, Some(json!({ "ui": ui, "ads": chunk }))));
            }
            // The catalog's servers: batches of their own, as many a batch.
            let servers: Vec<Value> = std::mem::take(&mut counts.servers_open)
                .into_iter()
                .filter(|(_, c)| !c.is_empty())
                .filter_map(|(id, c)| {
                    let mut value = serde_json::to_value(c).ok()?;
                    value["server"] = json!(id);
                    Some(value)
                })
                .collect();
            for chunk in servers.chunks(MAX_ADS) {
                self.batches.push(Waiting::new(
                    day,
                    Some(json!({ "ui": ui, "catalog": chunk })),
                ));
            }
        }
        // The launcher's own use and a newcomer's steps: batches of their own.
        for (day, counts) in &mut self.usage {
            let open = std::mem::take(&mut counts.open);
            if !open.is_empty() {
                self.batches
                    .push(Waiting::new(day, Some(json!({ "ui": ui, "usage": open }))));
            }
        }
        self.seal_newcomer(now, ui, os);
        self.sealed = Some(now);
    }

    /// A newcomer's steps into their own batch as soon as any are reached,
    /// without waiting an hour: a launcher sends at most five steps ever, and on
    /// a phone the system may end the process without running `RunEvent::Exit`.
    fn seal_newcomer(&mut self, now: DateTime<Utc>, ui: &str, os: &str) {
        let steps = std::mem::take(&mut self.steps_open);
        let today = now.date_naive();
        if !steps.is_empty() && usage::newcomer(self.cohort.as_deref(), today) {
            let mut newcomer = json!({ "cohort": self.cohort, "steps": steps, "os": os });
            if let Some(link) = self
                .link
                .as_deref()
                .filter(|l| crate::setup_choices::link_code(l))
            {
                newcomer["link"] = json!(link);
            }
            self.batches.push(Waiting::new(
                &day_text(today),
                Some(json!({ "ui": ui, "newcomer": newcomer })),
            ));
        }
    }

    /// Whether `today` has a ping to send: a day after the last one the service took,
    /// so a clock set back past midnight sends no day (and its week and month) again.
    /// The queue and Settings → Privacy's preview both ask this.
    fn ping_due(&self, today: NaiveDate) -> bool {
        self.sent_day
            .as_deref()
            .and_then(parse_day)
            .is_none_or(|sent| sent < today)
    }

    /// Keeps recent pending pings and queues today's ping when it has not been sent yet.
    /// Returns whether `self.pings` changed.
    fn ensure_ping(&mut self, today: NaiveDate) -> bool {
        let today_text = day_text(today);
        let before = self.pings.len();
        // The service takes pings of yesterday, today and tomorrow (clocks differ).
        self.pings.retain(|p| {
            parse_day(&p.day).is_some_and(|d| (-1..=1).contains(&(today - d).num_days()))
        });
        let mut changed = self.pings.len() != before;
        if self.ping_due(today) && !self.pings.iter().any(|p| p.day == today_text) {
            self.pings.push(Waiting::new(&today_text, None));
            changed = true;
        }
        changed
    }

    /// Today's ping, the counts of the past hour (`seal` at once), and
    /// nothing the service no longer takes.
    fn tidy(&mut self, now: DateTime<Utc>, ui: &str, os: &str, seal: bool) {
        let today = now.date_naive();
        let today_text = day_text(today);
        self.ensure_ping(today);
        let due = seal
            || self
                .sealed
                .is_none_or(|at| at > now || (now - at).num_seconds() >= SEAL_EVERY_SECS);
        if due {
            self.seal(now, ui, os);
        } else if !self.steps_open.is_empty() {
            self.seal_newcomer(now, ui, os);
        }
        self.batches.retain(|b| {
            parse_day(&b.day).is_some_and(|d| (-1..=KEEP_DAYS).contains(&(today - d).num_days()))
        });
        trim_batches(&mut self.batches);
        // Past days are in batches now; today's stay for its limits.
        self.days.retain(|day, counts| {
            *day == today_text || !counts.open.is_empty() || !counts.servers_open.is_empty()
        });
        self.usage.retain(|day, counts| {
            parse_day(day).is_some_and(|d| (-1..=KEEP_DAYS).contains(&(today - d).num_days()))
                && (*day == today_text || !counts.open.is_empty())
        });
        self.forget_old(Some(today));
    }

    /// Erases what waits; the dates and the week stay.
    fn forget(&mut self) {
        *self = Self {
            cohort: self.cohort.take(),
            sent_day: self.sent_day.take(),
            ever_sent: self.ever_sent,
            bits: self.bits,
            // Steps once counted are not a newcomer's first again.
            steps: std::mem::take(&mut self.steps),
            ..Self::default()
        };
    }

    fn waiting(&mut self, kind: Kind, batch: &str) -> Option<&mut Waiting> {
        match kind {
            Kind::Ping => &mut self.pings,
            Kind::Counts => &mut self.batches,
        }
        .iter_mut()
        .find(|w| w.batch == batch)
    }

    fn remove(&mut self, kind: Kind, batch: &str) {
        match kind {
            Kind::Ping => &mut self.pings,
            Kind::Counts => &mut self.batches,
        }
        .retain(|w| w.batch != batch);
    }

    /// The flags of a ping of `day`, after the last one the service took.
    fn first(&self, day: NaiveDate) -> Vec<&'static str> {
        let sent = self.sent_day.as_deref().and_then(parse_day);
        let mut first = vec!["day"];
        // Only a later week or month is a first one: a clock set back is not.
        if sent.is_none_or(|s| s < day && s.iso_week() != day.iso_week()) {
            first.push("week");
        }
        if sent.is_none_or(|s| s < day && (s.year(), s.month()) != (day.year(), day.month())) {
            first.push("month");
        }
        if !self.ever_sent && self.cohort.as_deref().is_some_and(|c| c != "old") {
            first.push("ever");
        }
        first
    }
}

/// What a ping says besides its flags.
struct About {
    launcher: String,
    channel: &'static str,
    ui: String,
    ram: &'static str,
    accounts: Vec<&'static str>,
    facts: &'static system::Facts,
}

/// The primary subtag of the interface language: `pt` of `pt-BR`.
fn ui_language(state: &AppState) -> String {
    let tag = state.settings().language;
    tag.as_str()
        .split('-')
        .next()
        .unwrap_or(crate::storage::models::Language::ENGLISH)
        .to_owned()
}

fn about(state: &AppState, facts: &'static system::Facts) -> About {
    let settings = state.settings();
    let accounts = state.accounts_file();
    About {
        launcher: state.app_version().to_owned(),
        channel: settings.update_channel.path(),
        ui: ui_language(state),
        ram: system::ram(state.physical_mib()),
        accounts: [
            (!accounts.accounts.is_empty(), "microsoft"),
            (accounts.launcher_account.is_some(), "launcher"),
            (!accounts.notoken_profiles.is_empty(), "notoken"),
        ]
        .into_iter()
        .filter_map(|(has, name)| has.then_some(name))
        .collect(),
        facts,
    }
}

fn ping_body(saved: &Saved, waiting: &Waiting, nonce: Option<&str>, about: &About) -> Value {
    let day = parse_day(&waiting.day).unwrap_or_default();
    let mut body = json!({
        "schema": SCHEMA,
        "batch": waiting.batch,
        "day": waiting.day,
        "first": saved.first(day),
        "cohort": saved.cohort.as_deref().unwrap_or("old"),
        "launcher": about.launcher,
        "channel": about.channel,
        "os": about.facts.os,
        "osVersion": about.facts.os_version,
        "arch": about.facts.arch,
        "bundle": about.facts.bundle,
        "ui": about.ui,
        "system": about.facts.language,
        "tz": about.facts.time_zone,
        "ram": about.ram,
        "cores": about.facts.cores,
        "accounts": about.accounts,
    });
    if let Some(nonce) = nonce {
        body["nonce"] = json!(nonce);
    }
    body
}

fn counts_body(waiting: &Waiting, nonce: &str) -> Value {
    let mut body = waiting.counts.clone().unwrap_or_else(|| json!({}));
    body["schema"] = json!(SCHEMA);
    body["batch"] = json!(waiting.batch);
    body["day"] = json!(waiting.day);
    body["nonce"] = json!(nonce);
    body
}

/// Leading zero bits of a digest.
pub(crate) fn zeros(digest: &[u8]) -> u32 {
    let mut bits = 0;
    for byte in digest {
        if *byte == 0 {
            bits += 8;
        } else {
            return bits + byte.leading_zeros();
        }
    }
    bits
}

/// The service's proof of work: a number whose SHA-256 with the batch and
/// the day starts with `bits` zero bits.
pub fn solve(batch: &str, day: &str, bits: u32) -> String {
    let bits = bits.min(MAX_BITS);
    let mut n: u64 = 0;
    loop {
        let nonce = n.to_string();
        let digest = Sha256::digest(format!("stats.lapi.sh|{batch}|{day}|{nonce}").as_bytes());
        if zeros(&digest) >= bits {
            return nonce;
        }
        n += 1;
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Kind {
    Ping,
    Counts,
}

impl Kind {
    fn path(self) -> &'static str {
        match self {
            Self::Ping => "/v1/ping",
            Self::Counts => "/v1/counts",
        }
    }
}

/// What the service said.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Answer {
    Taken,
    /// More work: this many bits.
    Work(u32),
    /// Never taken: dropped.
    Refused,
    Later,
}

fn answer(status: u16, body: &[u8]) -> Answer {
    match status {
        200..=299 => Answer::Taken,
        422 => {
            let value: Value = serde_json::from_slice(body).unwrap_or(Value::Null);
            if value["error"] == "work" {
                Answer::Work(
                    value["bits"]
                        .as_u64()
                        .and_then(|b| u32::try_from(b).ok())
                        .unwrap_or(u32::MAX),
                )
            } else {
                Answer::Refused
            }
        }
        400 | 413 | 415 => Answer::Refused,
        _ => Answer::Later,
    }
}

type Boxed<'a, T> = Pin<Box<dyn Future<Output = T> + Send + 'a>>;

/// Posts gzipped JSON to the service: the answer's status and body. Tests
/// put a fake service here.
pub trait Transport: Send + Sync {
    fn post<'a>(
        &'a self,
        path: &'a str,
        gzip_json: Vec<u8>,
    ) -> Boxed<'a, Result<(u16, Vec<u8>), String>>;
}

pub struct Http(crate::net::PublicClient);

impl Http {
    pub fn new(app_version: &str) -> LauncherResult<Self> {
        crate::net::PublicClient::new(crate::net::SourcePolicy::Stats, app_version).map(Self)
    }
}

impl Transport for Http {
    fn post<'a>(
        &'a self,
        path: &'a str,
        gzip_json: Vec<u8>,
    ) -> Boxed<'a, Result<(u16, Vec<u8>), String>> {
        Box::pin(async move {
            let url = url::Url::parse(&format!("{}{path}", base())).map_err(|e| e.to_string())?;
            let request = self
                .0
                .post(&url)
                .map_err(|e| e.message)?
                .header(reqwest::header::CONTENT_TYPE, "application/json")
                .header(reqwest::header::CONTENT_ENCODING, "gzip")
                .timeout(Duration::from_secs(30))
                .body(gzip_json);
            let (status, _, body) = self
                .0
                .get_bounded(request, MAX_ANSWER_BYTES)
                .await
                .map_err(|e| e.message)?;
            Ok((status.as_u16(), body))
        })
    }
}

/// What Settings → Privacy → What is sent shows.
#[derive(Debug, Clone, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct SentView {
    /// The last ping and the last batch of ad counts the service took, as
    /// they went.
    pub ping: Option<Value>,
    pub counts: Option<Value>,
    /// Today's ping when it has not gone yet.
    pub next: Option<Value>,
    /// Pings and batches waiting here.
    pub waiting: usize,
    /// The last batches of the launcher's own use and of a newcomer's steps
    /// the service took, as they went.
    pub usage: Option<Value>,
    pub newcomer: Option<Value>,
    /// The launcher's own use counted today so far, as it will go.
    pub today: Option<Value>,
}

fn state_file(root: &DataRoot) -> PathBuf {
    root.path().join("stats").join("state.json")
}

fn read(path: &Path) -> Saved {
    let mut saved: Saved = fs::metadata(path)
        .ok()
        .filter(|m| m.len() <= MAX_FILE_BYTES)
        .and_then(|_| fs::read(path).ok())
        .and_then(|bytes| serde_json::from_slice(&bytes).ok())
        .unwrap_or_default();
    saved.bound();
    saved
}

/// Whether the file now holds `saved`.
fn write(path: &Path, saved: &Saved) -> bool {
    if let Some(dir) = path.parent() {
        let _ = fs::create_dir_all(dir);
    }
    serde_json::to_vec(saved).is_ok_and(|bytes| crate::storage::atomic::write(path, &bytes).is_ok())
}

pub struct Stats {
    transport: Box<dyn Transport>,
    clock: Box<dyn Fn() -> DateTime<Utc> + Send + Sync>,
    /// The file, read once per data folder.
    saved: Mutex<Option<(PathBuf, Saved)>>,
    /// When each ad last counted as shown.
    shown: Mutex<HashMap<String, DateTime<Utc>>>,
    /// One sending at a time.
    sending: tokio::sync::Mutex<()>,
    /// The launcher's own use by day, and a newcomer's steps reached, since
    /// the last pass; they join the file only while the statistics are on.
    pending: Mutex<BTreeMap<String, Usage>>,
    reached: Mutex<Vec<&'static str>>,
}

/// The launcher's statistics, for the parts that count their own use
/// without the app's state at hand (the downloads, the game's runs).
static GLOBAL: OnceLock<Arc<Stats>> = OnceLock::new();
/// When the process started, for the time to its first screen (stage 4).
static STARTED: OnceLock<std::time::Instant> = OnceLock::new();
/// The first screen was counted in this process.
static FIRST_SCREEN: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);

/// Marks the process's start; the first call holds.
pub fn mark_start() {
    let _ = STARTED.set(std::time::Instant::now());
}

/// The interface showed its first screen: once a process, the seconds since
/// the start (`START_TIMES`) and the space free where the data is
/// (`FREE_SPACE`), each a range.
pub fn first_screen(state: &AppState) {
    if FIRST_SCREEN.swap(true, std::sync::atomic::Ordering::SeqCst) {
        return;
    }
    if let Some(started) = STARTED.get() {
        let range = usage::start_range(started.elapsed().as_millis());
        event(state, Area::Start, range);
    }
    if let Some(free) = state
        .data_root()
        .and_then(|root| crate::download::available_space(root.path()))
    {
        event(state, Area::Space, usage::space_range(free));
    }
}

/// Made once at start (`lib.rs`).
pub fn set_global(stats: &Arc<Stats>) {
    let _ = GLOBAL.set(Arc::clone(stats));
}

/// Counts something about the launcher's own use, unless the player turned
/// the statistics off.
pub fn note(state: &AppState, note: &Note) {
    heard(note);
    if !state.settings().stats {
        return;
    }
    if let Some(stats) = GLOBAL.get() {
        stats.note(note);
    }
}

/// What was counted joins the statistics' file at once ([`Stats::keep`]): whether
/// it is there now.
pub fn keep(state: &AppState) -> bool {
    GLOBAL.get().is_some_and(|stats| stats.keep(state))
}

/// Records that a running game reached [`usage::PLAYED_MINUTES`] minutes of play
/// and persists the `"played"` newcomer step immediately so an abrupt exit (such as
/// Android swiping the app away or LMK) does not lose it.
pub fn played(state: &AppState) {
    if !state.settings().stats {
        return;
    }
    if let Some(stats) = GLOBAL.get() {
        stats.note_played(state);
    }
}

/// The achievements count some words, kept on this computer only and so
/// even with the statistics off.
fn heard(note: &Note) {
    if let Note::Event { area, word } = note {
        crate::achievements::heard(area.name(), word);
    }
}

/// A file downloaded, from its origin or from our mirror. Counted in memory
/// only; it joins the file at the next pass only while the statistics are
/// on.
pub fn file_downloaded(source: FileSource) {
    count(&Note::File { source });
}

/// What the way to our servers did, as `usage::ROUTES` names it.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum RouteStep {
    /// A measurement moved the launcher to an edge.
    ToEdge,
    /// A measurement moved it back to Cloudflare.
    ToCloudflare,
    /// Cloudflare did not bring the probe in a measurement.
    CloudflareFailed,
    /// No way brought it.
    NothingAnswered,
    /// The way in use kept failing: measured again.
    Failing,
    /// The player's pick in Settings → Network.
    PickedCloudflare,
    PickedEdge,
    PickedAuto,
}

impl RouteStep {
    pub const ALL: [Self; 8] = [
        Self::ToEdge,
        Self::ToCloudflare,
        Self::CloudflareFailed,
        Self::NothingAnswered,
        Self::Failing,
        Self::PickedCloudflare,
        Self::PickedEdge,
        Self::PickedAuto,
    ];

    pub fn word(self) -> &'static str {
        match self {
            Self::ToEdge => "to_edge",
            Self::ToCloudflare => "to_cloudflare",
            Self::CloudflareFailed => "cloudflare_failed",
            Self::NothingAnswered => "nothing_answered",
            Self::Failing => "failing",
            Self::PickedCloudflare => "picked_cloudflare",
            Self::PickedEdge => "picked_edge",
            Self::PickedAuto => "picked_auto",
        }
    }
}

/// One more of what the way to our servers did; never which edge, an
/// address or a time. 30 a day each at most, off with the statistics.
pub fn route(state: &AppState, step: RouteStep) {
    event(state, Area::Route, step.word());
}

/// The way in use today, Cloudflare or an edge: once a day each.
pub fn route_day(state: &AppState, edge: bool) {
    event(
        state,
        Area::RouteDay,
        if edge { "edge" } else { "cloudflare" },
    );
}

/// Counts `note` where the settings are out of reach (the tunnel, the call
/// thread): in memory only, joining the file at the next pass only while the
/// statistics are on.
pub fn count(note: &Note) {
    heard(note);
    if let Some(stats) = GLOBAL.get() {
        stats.note(note);
    }
}

/// One of an area's words (stage 3), unless the statistics are off.
pub fn event(state: &AppState, area: Area, word: &str) {
    note(state, &Note::Event { area, word });
}

/// How a catalog's modpack went, by its version's ID in the catalog.
pub fn pack_game(state: &AppState, version_id: &str, step: usage::PackGame<'_>) {
    if let Some(word) = usage::pack_game_word(version_id, step) {
        event(state, Area::PackGame, &word);
    }
}

/// A single-player world opened to friends, as its host's launcher
/// counts it: nothing of the world or of a guest, only that it happened.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SoloWorld {
    /// The host opened the world to friends (once a time it is opened).
    Opened,
    /// A guest came into it through the tunnel.
    Guest,
}

/// One more of a single-player world opened to friends, within the
/// day's most of `world` and off with the statistics. Counted like `count`:
/// the guest's count comes from the tunnel, out of the settings' reach.
pub fn solo_world(step: SoloWorld) {
    count(&Note::Event {
        area: Area::World,
        word: step.word(),
    });
}

/// A step with the worlds of an installation, as `usage::SAVES` names it.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SaveStep {
    /// Opened at once by "Play" (`--quickPlaySingleplayer`).
    Played,
    Details,
    Copied,
    Renamed,
    Icon,
    ZipSaved,
    ZipAdded,
    /// Deleted after a backup, or without one when the backup failed.
    Deleted,
    DeletedNoCopy,
    BroughtBack,
    PackOff,
    PackOn,
    /// A world's rules changed in its details: the difficulty, its lock,
    /// cheats, the player's mode, hardcore made normal, game rules, or "Put it back".
    Difficulty,
    Lock,
    Cheats,
    Mode,
    NotHardcore,
    RulesBack,
    GameRule,
}

impl SaveStep {
    pub const ALL: [Self; 19] = [
        Self::Played,
        Self::Details,
        Self::Copied,
        Self::Renamed,
        Self::Icon,
        Self::ZipSaved,
        Self::ZipAdded,
        Self::Deleted,
        Self::DeletedNoCopy,
        Self::BroughtBack,
        Self::PackOff,
        Self::PackOn,
        Self::Difficulty,
        Self::Lock,
        Self::Cheats,
        Self::Mode,
        Self::NotHardcore,
        Self::RulesBack,
        Self::GameRule,
    ];

    pub fn word(self) -> &'static str {
        match self {
            Self::Played => "played",
            Self::Details => "details",
            Self::Copied => "copied",
            Self::Renamed => "renamed",
            Self::Icon => "icon",
            Self::ZipSaved => "zip_saved",
            Self::ZipAdded => "zip_added",
            Self::Deleted => "deleted",
            Self::DeletedNoCopy => "deleted_no_copy",
            Self::BroughtBack => "brought_back",
            Self::PackOff => "pack_off",
            Self::PackOn => "pack_on",
            Self::Difficulty => "difficulty",
            Self::Lock => "lock",
            Self::Cheats => "cheats",
            Self::Mode => "mode",
            Self::NotHardcore => "not_hardcore",
            Self::RulesBack => "rules_back",
            Self::GameRule => "game_rule",
        }
    }
}

/// One more step with an installation's worlds; nothing of the world, its name or
/// its folder. 50 a day each at most, off with the statistics.
pub fn save(state: &AppState, step: SaveStep) {
    event(state, Area::Save, step.word());
}

/// What compatibility mode did, as `usage::COMPATS` names it.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum CompatStep {
    /// The player turned it on: the installation's switch or the crash button.
    On,
    Off,
    /// The check before the first game turned it on.
    OnCheck,
    /// The launcher turned it on after a game crashed for want of OpenGL.
    OnCrash,
    /// A game started with the fast driver: Direct3D 12, or Zink on Linux.
    Fast,
    Software,
    /// Mesa could not be had; the game started without it.
    Missing,
    /// The game's window opened in the mode.
    OpenedFast,
    OpenedSoftware,
    /// The fast driver did not open the game: LLVMpipe next.
    Retry,
    /// LLVMpipe did not open the game either.
    Failed,
}

impl CompatStep {
    pub const ALL: [Self; 11] = [
        Self::On,
        Self::Off,
        Self::OnCheck,
        Self::OnCrash,
        Self::Fast,
        Self::Software,
        Self::Missing,
        Self::OpenedFast,
        Self::OpenedSoftware,
        Self::Retry,
        Self::Failed,
    ];

    pub fn word(self) -> &'static str {
        match self {
            Self::On => "on",
            Self::Off => "off",
            Self::OnCheck => "on_check",
            Self::OnCrash => "on_crash",
            Self::Fast => "fast",
            Self::Software => "software",
            Self::Missing => "missing",
            Self::OpenedFast => "opened_fast",
            Self::OpenedSoftware => "opened_software",
            Self::Retry => "retry",
            Self::Failed => "failed",
        }
    }

    /// A game started with this driver.
    pub fn started(driver: crate::compat::Driver) -> Self {
        match driver {
            crate::compat::Driver::Fast => Self::Fast,
            crate::compat::Driver::Software => Self::Software,
        }
    }

    /// The game's window opened with this driver.
    pub fn opened(driver: crate::compat::Driver) -> Self {
        match driver {
            crate::compat::Driver::Fast => Self::OpenedFast,
            crate::compat::Driver::Software => Self::OpenedSoftware,
        }
    }
}

/// One more of what compatibility mode did; nothing of the computer, its graphics
/// card or the game. 20 a day each at most, off with the statistics.
pub fn compat(state: &AppState, step: CompatStep) {
    event(state, Area::Compat, step.word());
}

/// A step with the favourites in the catalog, as `usage::FAVS` names it.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum FavStep {
    Saved,
    Folder,
    Shared,
    Followed,
    Installed,
    NewInstallation,
    Pack,
    Waited,
    Collection,
    Reordered,
}

impl FavStep {
    pub const ALL: [Self; 10] = [
        Self::Saved,
        Self::Folder,
        Self::Shared,
        Self::Followed,
        Self::Installed,
        Self::NewInstallation,
        Self::Pack,
        Self::Waited,
        Self::Collection,
        Self::Reordered,
    ];

    pub fn word(self) -> &'static str {
        match self {
            Self::Saved => "saved",
            Self::Folder => "folder",
            Self::Shared => "shared",
            Self::Followed => "followed",
            Self::Installed => "installed",
            Self::NewInstallation => "new_installation",
            Self::Pack => "pack",
            Self::Waited => "waited",
            Self::Collection => "collection",
            Self::Reordered => "reordered",
        }
    }
}

/// A step with duplicated installations, as `usage::DUPLICATES` names it.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum DuplicateStep {
    /// Made in the "Duplicate" dialog.
    Made,
    /// With its worlds.
    Worlds,
    /// With its screenshots.
    Screenshots,
    /// Stopped before it was ready.
    Stopped,
    /// Made for "First on a duplicate" before an update.
    FirstUpdate,
    /// A whole-installation backup restored as a new installation.
    BackupNew,
}

impl DuplicateStep {
    pub const ALL: [Self; 6] = [
        Self::Made,
        Self::Worlds,
        Self::Screenshots,
        Self::Stopped,
        Self::FirstUpdate,
        Self::BackupNew,
    ];

    pub fn word(self) -> &'static str {
        match self {
            Self::Made => "made",
            Self::Worlds => "worlds",
            Self::Screenshots => "screenshots",
            Self::Stopped => "stopped",
            Self::FirstUpdate => "first_update",
            Self::BackupNew => "backup_new",
        }
    }
}

/// One more step with duplicated installations; nothing of the installation, its
/// name, worlds or sizes. 50 a day each at most, off with the statistics.
pub fn duplicate(state: &AppState, step: DuplicateStep) {
    event(state, Area::Duplicate, step.word());
}

/// One more step of moving an installation to a phone; nothing of the
/// installation, the devices or the network. 20 a day each at most, off with the
/// statistics.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum TransferStep {
    /// The computer gave an installation.
    Given,
    /// The phone made the installation it took.
    Taken,
    /// The player stopped it on the phone.
    Stopped,
    /// Taking failed half way.
    Failed,
    /// The phone did not reach the computer.
    NoNetwork,
    /// Taking started on a straight path, or through the relay (stage 6).
    Direct,
    Relay,
    /// At home (stage 7): an update taken, a waiting world taken, a world given back.
    Updated,
    HomeWorld,
    WorldBack,
}

impl TransferStep {
    pub const ALL: [Self; 10] = [
        Self::Given,
        Self::Taken,
        Self::Stopped,
        Self::Failed,
        Self::NoNetwork,
        Self::Direct,
        Self::Relay,
        Self::Updated,
        Self::HomeWorld,
        Self::WorldBack,
    ];

    pub fn word(self) -> &'static str {
        match self {
            Self::Given => "given",
            Self::Taken => "taken",
            Self::Stopped => "stopped",
            Self::Failed => "failed",
            Self::NoNetwork => "no_network",
            Self::Direct => "direct",
            Self::Relay => "relay",
            Self::Updated => "updated",
            Self::HomeWorld => "home_world",
            Self::WorldBack => "world_back",
        }
    }
}

/// A step with key-binding conflicts, as `usage::KEYS` names it.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum KeysStep {
    /// An installation's page showed its conflicts.
    Shown,
    /// A key changed in the list.
    Changed,
    /// A key cleared in the list.
    Cleared,
    /// A conflict marked "Not in the way".
    Fine,
}

impl KeysStep {
    pub const ALL: [Self; 4] = [Self::Shown, Self::Changed, Self::Cleared, Self::Fine];

    pub fn word(self) -> &'static str {
        match self {
            Self::Shown => "shown",
            Self::Changed => "changed",
            Self::Cleared => "cleared",
            Self::Fine => "fine",
        }
    }
}

pub fn transfer(state: &AppState, step: TransferStep) {
    event(state, Area::Transfer, step.word());
}

/// A step of exporting a server pack, as `usage::SERVER_PACKS` names it.
/// Nothing of the installation, its mods, the world, players or sizes.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ServerPackStep {
    Zip,
    Folder,
    /// The loader of the pack.
    Vanilla,
    Fabric,
    Quilt,
    Forge,
    NeoForge,
    /// Made from a world with friends.
    World,
    /// The start check on this computer.
    Started,
    Failed,
    /// Not checked: the EULA was not accepted.
    Unchecked,
    /// Made again at the same place, after a mod was taken off.
    Again,
}

impl ServerPackStep {
    pub const ALL: [Self; 12] = [
        Self::Zip,
        Self::Folder,
        Self::Vanilla,
        Self::Fabric,
        Self::Quilt,
        Self::Forge,
        Self::NeoForge,
        Self::World,
        Self::Started,
        Self::Failed,
        Self::Unchecked,
        Self::Again,
    ];

    pub fn word(self) -> &'static str {
        match self {
            Self::Zip => "zip",
            Self::Folder => "folder",
            Self::Vanilla => "vanilla",
            Self::Fabric => "fabric",
            Self::Quilt => "quilt",
            Self::Forge => "forge",
            Self::NeoForge => "neoforge",
            Self::World => "world",
            Self::Started => "started",
            Self::Failed => "failed",
            Self::Unchecked => "unchecked",
            Self::Again => "again",
        }
    }
}

/// One more step of a server pack export; 20 a day each at most, off with
/// the statistics.
pub fn server_pack(state: &AppState, step: ServerPackStep) {
    event(state, Area::ServerPack, step.word());
}

/// What the certificates Java trusts did, as `usage::TRUSTS` names it.
/// Nothing of the certificates, the antivirus, the sites or the game.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum TrustStep {
    /// A game started with the launcher's file.
    Store,
    /// Its file holds roots of the system beyond Mozilla's list.
    SystemRoots,
    /// The file could not be written: the game started with Java's own list.
    Failed,
    /// The game's log still said `PKIX path building failed`, on this system.
    Pkix,
}

impl TrustStep {
    pub const ALL: [Self; 4] = [Self::Store, Self::SystemRoots, Self::Failed, Self::Pkix];

    pub fn word(self) -> &'static str {
        match self {
            Self::Store => "store",
            Self::SystemRoots => "system_roots",
            Self::Failed => "failed",
            Self::Pkix => {
                if cfg!(windows) {
                    "pkix_windows"
                } else if cfg!(target_os = "macos") {
                    "pkix_macos"
                } else if cfg!(target_os = "linux") {
                    "pkix_linux"
                } else {
                    "pkix_other"
                }
            }
        }
    }
}

/// One more of what the certificates Java trusts did; 100 a day each at most, off
/// with the statistics.
pub fn trust(state: &AppState, step: TrustStep) {
    event(state, Area::Trust, step.word());
}

/// What the mod sandbox did, as `usage::SANDBOXES` names it. Nothing of the
/// files, the mods or the game.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SandboxStep {
    /// A game started closed in.
    Closed,
    /// A game started closed in with no network.
    Offline,
    /// A game started with the player's sandbox off.
    Off,
    /// The system could not close the game in.
    Unavailable,
    /// The game crashed on a file the sandbox kept it from.
    Denied,
    /// The player turned the sandbox off for an installation.
    TurnedOff,
    /// Linux closed the game's files, but not its view of `/run` and `/tmp` (no user
    /// namespaces here).
    FilesOnly,
}

impl SandboxStep {
    pub const ALL: [Self; 7] = [
        Self::Closed,
        Self::Offline,
        Self::Off,
        Self::Unavailable,
        Self::Denied,
        Self::TurnedOff,
        Self::FilesOnly,
    ];

    pub fn word(self) -> &'static str {
        let os = |windows, macos, linux| {
            if cfg!(windows) {
                windows
            } else if cfg!(target_os = "macos") {
                macos
            } else {
                linux
            }
        };
        match self {
            Self::Closed => os("closed_windows", "closed_macos", "closed_linux"),
            Self::Offline => "offline",
            Self::Off => "off",
            Self::Unavailable => os(
                "unavailable_windows",
                "unavailable_macos",
                "unavailable_linux",
            ),
            Self::Denied => "denied",
            Self::TurnedOff => "turned_off",
            Self::FilesOnly => "files_only_linux",
        }
    }

    /// What a start did.
    pub fn of(applied: crate::sandbox::Applied) -> Self {
        match applied {
            crate::sandbox::Applied::Off => Self::Off,
            crate::sandbox::Applied::Closed { offline: true } => Self::Offline,
            crate::sandbox::Applied::Closed { offline: false } => Self::Closed,
            crate::sandbox::Applied::FilesOnly { .. } => Self::FilesOnly,
            crate::sandbox::Applied::Unavailable => Self::Unavailable,
            // Not started: the launch fails before this is counted.
            crate::sandbox::Applied::Busy | crate::sandbox::Applied::Refused => Self::Unavailable,
        }
    }
}

/// A step of the parental control, as `usage::PARENTAL` names it.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ParentalStep {
    On,
    Off,
    Limit,
    Bedtime,
    ChatOff,
    MoreTime,
    Recovered,
    ClosedLimit,
    ClosedBedtime,
    GameEnded,
}

impl ParentalStep {
    pub const ALL: [Self; 10] = [
        Self::On,
        Self::Off,
        Self::Limit,
        Self::Bedtime,
        Self::ChatOff,
        Self::MoreTime,
        Self::Recovered,
        Self::ClosedLimit,
        Self::ClosedBedtime,
        Self::GameEnded,
    ];

    pub fn word(self) -> &'static str {
        match self {
            Self::On => "on",
            Self::Off => "off",
            Self::Limit => "limit",
            Self::Bedtime => "bedtime",
            Self::ChatOff => "chat_off",
            Self::MoreTime => "more_time",
            Self::Recovered => "recovered",
            Self::ClosedLimit => "closed_limit",
            Self::ClosedBedtime => "closed_bedtime",
            Self::GameEnded => "game_ended",
        }
    }
}

/// One more of what the mod sandbox did; 100 a day each at most, off with the
/// statistics.
pub fn sandbox(state: &AppState, step: SandboxStep) {
    event(state, Area::Sandbox, step.word());
}

/// One more step of the parental control; nothing of the PIN, the rules' times or the
/// minutes played. 20 a day each at most, off with the statistics.
pub fn parental(state: &AppState, step: ParentalStep) {
    event(state, Area::Parental, step.word());
}

/// One more step with key-binding conflicts; nothing of the keys, actions, mods or
/// installation. 20 a day each at most, off with the statistics.
pub fn keys(state: &AppState, step: KeysStep) {
    event(state, Area::Keys, step.word());
}

/// A step of starting installations from outside or of the gamepad mode, as
/// `usage::DECK` names it.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum DeckStep {
    ShortcutDesktop,
    ShortcutMenu,
    StartShortcut,
    StartSteam,
    SteamAdded,
    SteamRemoved,
    SteamLauncher,
    PadMode,
    SteamOs,
    /// The big screen opened (stage 8).
    BigScreen,
    /// The launcher's own keyboard opened for a field (stage 7).
    PadKeyboard,
}

impl DeckStep {
    pub const ALL: [Self; 11] = [
        Self::ShortcutDesktop,
        Self::ShortcutMenu,
        Self::StartShortcut,
        Self::StartSteam,
        Self::SteamAdded,
        Self::SteamRemoved,
        Self::SteamLauncher,
        Self::PadMode,
        Self::SteamOs,
        Self::BigScreen,
        Self::PadKeyboard,
    ];

    pub fn word(self) -> &'static str {
        match self {
            Self::ShortcutDesktop => "shortcut_desktop",
            Self::ShortcutMenu => "shortcut_menu",
            Self::StartShortcut => "start_shortcut",
            Self::StartSteam => "start_steam",
            Self::SteamAdded => "steam_added",
            Self::SteamRemoved => "steam_removed",
            Self::SteamLauncher => "steam_launcher",
            Self::PadMode => "pad_mode",
            Self::SteamOs => "steamos",
            Self::BigScreen => "big_screen",
            Self::PadKeyboard => "pad_keyboard",
        }
    }

    /// The steps the interface itself counts (`stats_pad_part`); none else.
    pub fn of_interface(word: &str) -> Option<Self> {
        [Self::BigScreen, Self::PadKeyboard]
            .into_iter()
            .find(|step| step.word() == word)
    }
}

/// One more step of never the installation, its name, Steam's account or a
/// path. 20 a day each at most, off with the statistics.
pub fn deck(state: &AppState, step: DeckStep) {
    event(state, Area::Deck, step.word());
}

/// What a room's FTB Quests did, as `usage::ROOM_QUESTS` names it.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum RoomQuestsStep {
    /// The host's launcher sent the room's book to worlds.lapi.sh.
    Book,
    /// The host's launcher sent a member's progress.
    Progress,
    /// A member's launcher showed the quests the host sent.
    Shown,
}

impl RoomQuestsStep {
    pub const ALL: [Self; 3] = [Self::Book, Self::Progress, Self::Shown];

    pub fn word(self) -> &'static str {
        match self {
            Self::Book => "book",
            Self::Progress => "progress",
            Self::Shown => "shown",
        }
    }
}

/// One more step with the favourites; nothing of a folder, its name, its projects
/// or its code. 50 a day each at most, off with the statistics.
pub fn fav(state: &AppState, step: FavStep) {
    event(state, Area::Favs, step.word());
}

/// One more of what a room's quests did; nothing of the room, its book, its
/// quests or its members. 20 a day each at most, off with the statistics.
/// Counted where the settings are out of reach (the hosting's renewals).
pub fn room_quests(step: RoomQuestsStep) {
    count(&Note::Event {
        area: Area::RoomQuests,
        word: step.word(),
    });
}

/// What became of a screenshot ("Screenshot to a friend"): copied to the clipboard or
/// sent to a friend.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ShotStep {
    Copied,
    Sent,
}

/// Where the player gave the screenshot on: the launcher's gallery or the
/// game's chat (our mod's [Copy] and [To a friend]).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ShotFrom {
    Gallery,
    Game,
}

/// The word of a screenshot given on, as `usage::SCREENSHOTS` names it.
pub fn shot_word(step: ShotStep, from: ShotFrom) -> &'static str {
    match (step, from) {
        (ShotStep::Copied, ShotFrom::Gallery) => "copied_gallery",
        (ShotStep::Copied, ShotFrom::Game) => "copied_game",
        (ShotStep::Sent, ShotFrom::Gallery) => "sent_gallery",
        (ShotStep::Sent, ShotFrom::Game) => "sent_game",
    }
}

/// One more screenshot copied or sent, by where from; nothing of the picture,
/// its file or the friend. 50 a day at most, off with the statistics.
pub fn screenshot(state: &AppState, step: ShotStep, from: ShotFrom) {
    event(state, Area::Screenshot, shot_word(step, from));
}

/// A step of a world kept open for friends ("World on duty").
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Duty {
    /// The owner switched "Keep the world open" on, or off.
    On,
    Off,
    /// The host's launcher started the sleeping world for a friend.
    Woken,
    /// The empty world saved, backed up and stopped.
    Slept,
    /// The server crashed and came back up; closed after too many.
    Restarted,
    GaveUp,
    /// A backup during a long session.
    Backup,
    /// A friend's launcher: "Join" on a sleeping world, then cancelled or
    /// failed to wake it.
    WakeAsked,
    WakeCancelled,
    WakeFailed,
    /// Any hosted world's server froze and was restarted.
    Hung,
    /// A friend's game joined the restarted world by itself.
    Rejoined,
}

impl Duty {
    /// Its word in `usage::DUTY`.
    pub fn word(self) -> &'static str {
        match self {
            Self::On => "on",
            Self::Off => "off",
            Self::Woken => "woken",
            Self::Slept => "slept",
            Self::Restarted => "restarted",
            Self::GaveUp => "gave_up",
            Self::Backup => "backup",
            Self::WakeAsked => "wake_asked",
            Self::WakeCancelled => "wake_cancelled",
            Self::WakeFailed => "wake_failed",
            Self::Hung => "hung",
            Self::Rejoined => "rejoined",
        }
    }
}

/// One more step of a world on duty; nothing of the world, its room or the
/// friend. 50 a day at most, off with the statistics.
pub fn duty(state: &AppState, step: Duty) {
    event(state, Area::Duty, step.word());
}

/// The host's launcher keeps a world on duty: counts once a day, however
/// often it is called (each lease renewal may call it).
pub fn duty_standing(state: &AppState) {
    event(state, Area::DutyDay, "standing");
}

/// The range of `usage::WAKE_TIMES` a wake of `seconds` falls in.
pub fn wake_range(seconds: u64) -> &'static str {
    match seconds {
        0..15 => "0-15",
        15..30 => "15-30",
        30..60 => "30-60",
        60..120 => "60-120",
        _ => "120+",
    }
}

/// How long a woken world took, from the friend's "Join" to its server
/// ready, counted on the host's launcher as a range.
pub fn duty_wake_time(state: &AppState, seconds: u64) {
    event(state, Area::DutyWake, wake_range(seconds));
}

impl SoloWorld {
    pub fn word(self) -> &'static str {
        match self {
            Self::Opened => "solo_opened",
            Self::Guest => "solo_guest",
        }
    }
}

impl Stats {
    pub fn new(transport: Box<dyn Transport>) -> Self {
        Self::with_clock(transport, Box::new(Utc::now))
    }

    pub fn with_clock(
        transport: Box<dyn Transport>,
        clock: Box<dyn Fn() -> DateTime<Utc> + Send + Sync>,
    ) -> Self {
        Self {
            transport,
            clock,
            saved: Mutex::new(None),
            shown: Mutex::new(HashMap::new()),
            sending: tokio::sync::Mutex::new(()),
            pending: Mutex::new(BTreeMap::new()),
            reached: Mutex::new(Vec::new()),
        }
    }

    /// What waits in memory goes: counted while the statistics were off, or
    /// as they are turned on again.
    pub fn drop_pending(&self) {
        lock(&self.pending).clear();
        lock(&self.reached).clear();
    }

    /// Counts `note` for today, and the newcomer's step it may be.
    pub fn note(&self, note: &Note) {
        let day = day_text((self.clock)().date_naive());
        {
            let mut pending = lock(&self.pending);
            if !pending.contains_key(&day) && pending.len() >= KEEP_DAYS as usize {
                pending.pop_first();
            }
            pending.entry(day).or_default().note(note);
        }
        let step = match *note {
            Note::Installed { repair: false } => Some("install"),
            Note::Started { .. } => Some("launch"),
            Note::Ended { minutes, .. } if minutes >= usage::PLAYED_MINUTES => Some("played"),
            _ => None,
        };
        if let Some(step) = step {
            let mut reached = lock(&self.reached);
            if !reached.contains(&step) {
                reached.push(step);
            }
        }
    }

    /// Records the `"played"` newcomer step while a game is still running and persists
    /// any reached newcomer steps into a sealed batch immediately so an abrupt process
    /// exit (e.g. Android swiping away or LMK) cannot drop them.
    pub fn note_played(&self, state: &AppState) {
        if !state.settings().stats {
            return;
        }
        let Some(root) = state.data_root() else {
            return;
        };
        let mut reached = std::mem::take(&mut *lock(&self.reached));
        if !reached.contains(&"played") {
            reached.push("played");
        }
        let settings = state.settings();
        if settings.onboarding.welcome_done {
            reached.push("welcome");
        }
        let accounts = state.accounts_file();
        if !accounts.accounts.is_empty()
            || accounts.launcher_account.is_some()
            || !accounts.notoken_profiles.is_empty()
        {
            reached.push("account");
        }
        let (now, ui) = ((self.clock)(), ui_language(state));
        let today = now.date_naive();
        let os = system::os(std::env::consts::OS);
        let link = settings.link_code;
        self.edit_on(state, &root, |saved| {
            if !usage::newcomer(saved.cohort.as_deref(), today) {
                return (false, ());
            }
            let mut added = false;
            for step in reached {
                if !saved.steps.iter().any(|s| s == step) {
                    saved.steps.push(step.to_owned());
                    saved.steps_open.push(step.to_owned());
                    added = true;
                }
            }
            if !added {
                return (false, ());
            }
            saved.steps = steps_of(&saved.steps);
            saved.steps_open = steps_of(&saved.steps_open);
            saved.link = link;
            saved.seal_newcomer(now, &ui, os);
            // As every sealing trims: a newcomer's steps, sent only once, stay.
            trim_batches(&mut saved.batches);
            (true, ())
        });
    }

    /// What waits in memory joins the file, while the statistics are on;
    /// else it goes. The welcome and an account count as a newcomer's steps
    /// when they are there.
    fn merge(&self, state: &AppState) -> impl FnOnce(&mut Saved, NaiveDate) + use<> {
        let pending = std::mem::take(&mut *lock(&self.pending));
        let mut reached = std::mem::take(&mut *lock(&self.reached));
        let settings = state.settings();
        let on = settings.stats;
        if settings.onboarding.welcome_done {
            reached.push("welcome");
        }
        let accounts = state.accounts_file();
        if !accounts.accounts.is_empty()
            || accounts.launcher_account.is_some()
            || !accounts.notoken_profiles.is_empty()
        {
            reached.push("account");
        }
        move |saved: &mut Saved, today: NaiveDate| {
            if !on {
                return;
            }
            for (day, counts) in pending {
                let recent = parse_day(&day)
                    .is_some_and(|d| (-1..=KEEP_DAYS).contains(&(today - d).num_days()));
                if !recent || counts.is_empty() {
                    continue;
                }
                let held = saved.usage.entry(day).or_default();
                let added = held.total.take(&counts);
                held.open.add(&added);
            }
            if usage::newcomer(saved.cohort.as_deref(), today) {
                for step in reached {
                    if !saved.steps.iter().any(|s| s == step) {
                        saved.steps.push(step.to_owned());
                        saved.steps_open.push(step.to_owned());
                    }
                }
                saved.steps = steps_of(&saved.steps);
                saved.steps_open = steps_of(&saved.steps_open);
            }
        }
    }

    /// Changes the file; written when `change` says it changed something.
    fn edit<T>(&self, root: &DataRoot, change: impl FnOnce(&mut Saved) -> (bool, T)) -> T {
        self.edit_stored(root, change).0
    }

    /// [`Self::edit`], and whether the file holds the change (true when nothing
    /// changed).
    fn edit_stored<T>(
        &self,
        root: &DataRoot,
        change: impl FnOnce(&mut Saved) -> (bool, T),
    ) -> (T, bool) {
        let path = state_file(root);
        let mut held = lock(&self.saved);
        if held.as_ref().is_some_and(|(at, _)| *at != path) {
            *held = None;
        }
        let (_, saved) = held.get_or_insert_with(|| (path.clone(), read(&path)));
        let (changed, result) = change(saved);
        let stored = !changed || write(&path, saved);
        (result, stored)
    }

    /// [`Self::edit_stored`] only while the statistics are on, as the setting is under
    /// the file's lock: a pass that read it before Settings → Privacy turned them off
    /// and [`Self::forget`] erased what waited writes nothing back. `None` when off.
    fn edit_on<T>(
        &self,
        state: &AppState,
        root: &DataRoot,
        change: impl FnOnce(&mut Saved) -> (bool, T),
    ) -> Option<(T, bool)> {
        let (result, stored) = self.edit_stored(root, |saved| {
            if !state.settings().stats {
                return (false, None);
            }
            let (changed, result) = change(saved);
            (changed, Some(result))
        });
        result.map(|result| (result, stored))
    }

    fn look<T>(&self, root: &DataRoot, see: impl FnOnce(&Saved) -> T) -> T {
        self.edit(root, |saved| (false, see(saved)))
    }

    /// At start, before the update check notes this version: the install
    /// week of a launcher that never ran before, `old` for one that did.
    pub fn init(&self, state: &AppState) {
        let Some(root) = state.data_root() else {
            return;
        };
        // Settings of an earlier version, installations or accounts: it ran.
        let accounts = state.accounts_file();
        let ran_before = state.settings().last_version.is_some()
            || !state.instance_ids().is_empty()
            || !accounts.accounts.is_empty()
            || !accounts.notoken_profiles.is_empty();
        let week = week_of((self.clock)().date_naive());
        let off = !state.settings().stats;
        self.edit(&root, |saved| {
            let mut changed = false;
            // Off, yet something waits: the erasure when they were turned off did not
            // reach the disk. It is done again before anything can go.
            if off {
                let before = serde_json::to_vec(&*saved).unwrap_or_default();
                saved.forget();
                changed = serde_json::to_vec(&*saved).unwrap_or_default() != before;
            }
            if saved.cohort.is_none() {
                saved.cohort = Some(if ran_before { "old".to_owned() } else { week });
                changed = true;
            }
            (changed, ())
        });
    }

    /// A run of the game started from the ad `ad`.
    pub fn ad_run(self: &Arc<Self>, ad: &str) -> AdRun {
        AdRun::new(Arc::clone(self), ad.to_owned())
    }

    /// A run of the game started from the catalog of servers, for
    /// its server `server`.
    pub fn catalog_run(self: &Arc<Self>, server: &str) -> AdRun {
        AdRun::catalog(Arc::clone(self), server.to_owned())
    }

    /// A view, an opening or a run of a server of the catalog, for
    /// its owners' "Statistics". A view counts again 5 minutes later at the
    /// earliest; only the server's number and the event are kept.
    pub fn server_event(&self, state: &AppState, server: &str, event: ServerEvent) {
        if !state.settings().stats || !server_id(server) {
            return;
        }
        if event == ServerEvent::Shown {
            let now = (self.clock)();
            let key = format!("catalog:{server}");
            let mut shown = lock(&self.shown);
            if shown
                .get(&key)
                .is_some_and(|at| (now - *at).num_seconds().abs() < SHOWN_AGAIN_SECS)
            {
                return;
            }
            if shown.len() >= MAX_REMEMBERED {
                shown.clear();
            }
            shown.insert(key, now);
        }
        let Some(root) = state.data_root() else {
            return;
        };
        let day = day_text((self.clock)().date_naive());
        self.edit_on(state, &root, |saved| {
            let counts = saved.days.entry(day).or_default();
            if counts.servers_total.len() >= MAX_REMEMBERED
                && !counts.servers_total.contains_key(server)
            {
                return (false, ());
            }
            let total = counts.servers_total.entry(server.to_owned()).or_default();
            let add = total.one_more(event);
            if add.is_empty() {
                return (false, ());
            }
            total.add(&add);
            counts
                .servers_open
                .entry(server.to_owned())
                .or_default()
                .add(&add);
            (true, ())
        });
    }

    /// A press or a view in an ad's tile. A view counts again 5 minutes
    /// later at the earliest.
    pub fn ad_event(&self, state: &AppState, ad: &str, event: AdEvent) {
        self.ad_event_at(state, ad, event, None);
    }

    /// As `ad_event`, with where the ad was: a view, an opening and Play
    /// count by surface and place too.
    pub fn ad_event_at(&self, state: &AppState, ad: &str, event: AdEvent, spot: Option<AdSpot>) {
        if !state.settings().stats || !ad_id(ad) {
            return;
        }
        if event == AdEvent::Shown {
            let now = (self.clock)();
            let mut shown = lock(&self.shown);
            if shown
                .get(ad)
                .is_some_and(|at| (now - *at).num_seconds().abs() < SHOWN_AGAIN_SECS)
            {
                return;
            }
            if shown.len() >= MAX_REMEMBERED {
                shown.clear();
            }
            shown.insert(ad.to_owned(), now);
        }
        self.count_at(state, ad, &Change::Event(event), spot);
    }

    fn count(&self, state: &AppState, ad: &str, change: &Change) {
        self.count_at(state, ad, change, None);
    }

    fn count_at(&self, state: &AppState, ad: &str, change: &Change, spot: Option<AdSpot>) {
        if !state.settings().stats || !ad_id(ad) {
            return;
        }
        let Some(root) = state.data_root() else {
            return;
        };
        let today = (self.clock)().date_naive();
        let day = day_text(today);
        self.edit_on(state, &root, |saved| {
            let total = saved
                .days
                .get(&day)
                .and_then(|d| d.total.get(ad))
                .cloned()
                .unwrap_or_default();
            let mut add = change.within(&total, spot);
            match change {
                Change::Event(AdEvent::Shown) if add.shown > 0 => {
                    match saved.seen.get(ad) {
                        None => add.reach = vec!["day".into(), "ever".into()],
                        Some(last) if *last != day => add.reach = vec!["day".into()],
                        Some(_) => {}
                    }
                    saved.seen.insert(ad.to_owned(), day.clone());
                }
                Change::Event(AdEvent::Play) => {
                    let played = saved.played.entry(ad.to_owned()).or_insert_with(|| Played {
                        first: day.clone(),
                        back_day: false,
                        back_week: false,
                    });
                    let after =
                        parse_day(&played.first).map_or(0, |first| (today - first).num_days());
                    if after >= 1 && !played.back_day {
                        played.back_day = true;
                        add.back.push("day".into());
                    }
                    if after >= 7 && !played.back_week {
                        played.back_week = true;
                        add.back.push("week".into());
                    }
                }
                _ => {}
            }
            if add.is_empty() {
                return (false, ());
            }
            let counts = saved.days.entry(day).or_default();
            if counts.total.len() >= MAX_REMEMBERED && !counts.total.contains_key(ad) {
                return (false, ());
            }
            counts.open.entry(ad.to_owned()).or_default().add(&add);
            counts.total.entry(ad.to_owned()).or_default().add(&add);
            (true, ())
        });
    }

    /// What waits in memory joins the file now, no batch sealed: it outlives an end
    /// before the next send (a crash soon after start, a launcher with no network).
    /// Whether it is on disk now: false while the statistics are off or the file
    /// could not be written.
    pub fn keep(&self, state: &AppState) -> bool {
        if !state.settings().stats {
            self.drop_pending();
            return false;
        }
        let Some(root) = state.data_root() else {
            return false;
        };
        let now = (self.clock)();
        let merge = self.merge(state);
        self.edit_on(state, &root, |saved| {
            merge(saved, now.date_naive());
            (true, ())
        })
        .is_some_and(|((), stored)| stored)
    }

    /// Puts what was counted into a batch, to go now or at the next start.
    pub fn seal(&self, state: &AppState) {
        if !state.settings().stats {
            self.drop_pending();
            return;
        }
        let Some(root) = state.data_root() else {
            return;
        };
        let (now, ui) = ((self.clock)(), ui_language(state));
        let os = system::os(std::env::consts::OS);
        let merge = self.merge(state);
        let link = state.settings().link_code;
        self.edit_on(state, &root, |saved| {
            merge(saved, now.date_naive());
            saved.link = link;
            saved.tidy(now, &ui, os, true);
            (true, ())
        });
    }

    /// Settings → Privacy turned the statistics off: what waits goes.
    pub fn forget(&self, state: &AppState) {
        lock(&self.shown).clear();
        self.drop_pending();
        let Some(root) = state.data_root() else {
            return;
        };
        let ((), stored) = self.edit_stored(&root, |saved| {
            saved.forget();
            (true, ())
        });
        // What waits is gone from memory; the next write or start ([`Self::init`])
        // erases it from the disk.
        if !stored {
            state
                .console()
                .warn("The statistics' file could not be erased; it is tried again");
        }
    }

    pub fn sent(&self, state: &AppState) -> SentView {
        let Some(root) = state.data_root() else {
            return SentView {
                ping: None,
                counts: None,
                next: None,
                waiting: 0,
                usage: None,
                newcomer: None,
                today: None,
            };
        };
        let on = state.settings().stats;
        let about = about(state, system::facts());
        let today_date = (self.clock)().date_naive();
        let today = day_text(today_date);
        let pending = lock(&self.pending).get(&today).cloned();
        self.look(&root, |saved| {
            // What today counted: in the file, and in memory within its limits.
            let mut counted = saved
                .usage
                .get(&today)
                .map(|d| d.total.clone())
                .unwrap_or_default();
            if let Some(pending) = &pending {
                counted.take(pending);
            }
            let counted = (on && !counted.is_empty())
                .then(|| serde_json::to_value(&counted).ok())
                .flatten();
            let next = on
                .then(|| {
                    if !saved.ping_due(today_date) {
                        return None;
                    }
                    let waiting = saved
                        .pings
                        .iter()
                        .find(|p| p.day == today)
                        .cloned()
                        .unwrap_or_else(|| Waiting::new(&today, None));
                    let nonce = waiting.work.as_ref().map(|(_, n)| n.as_str());
                    Some(ping_body(saved, &waiting, nonce, &about))
                })
                .flatten();
            SentView {
                ping: saved.last_ping.clone(),
                counts: saved.last_counts.clone(),
                next,
                waiting: saved.pings.len() + saved.batches.len(),
                usage: saved.last_usage.clone(),
                newcomer: saved.last_newcomer.clone(),
                today: counted,
            }
        })
    }

    /// Sends what waits: today's ping and the ad counts, oldest first. Stops
    /// at the first failure; the next pass tries again.
    pub async fn send(&self, state: &AppState) {
        let _one = self.sending.lock().await;
        // The full test's build starts from an empty folder on our own machines, pass
        // after pass: its starts are not players', as the update test and the
        // phone lab turn the statistics off for theirs.
        if cfg!(feature = "fulltest") || !state.settings().stats {
            self.drop_pending();
            return;
        }
        if state.network() == NetworkStatus::Offline {
            self.keep(state);
            return;
        }
        let Some(root) = state.data_root() else {
            return;
        };
        let (now, ui) = ((self.clock)(), ui_language(state));
        let os = system::os(std::env::consts::OS);
        let merge = self.merge(state);
        // The newcomer's steps are sealed here too: with the site's link, as at exit.
        let link = state.settings().link_code;
        let Some((queue, _)) = self.edit_on(state, &root, |saved| {
            merge(saved, now.date_naive());
            saved.link = link;
            saved.tidy(now, &ui, os, false);
            let queue = saved
                .pings
                .iter()
                .map(|w| (Kind::Ping, w.batch.clone()))
                .chain(
                    saved
                        .batches
                        .iter()
                        .map(|w| (Kind::Counts, w.batch.clone())),
                )
                .collect::<Vec<(Kind, String)>>();
            (true, queue)
        }) else {
            return;
        };
        if queue.is_empty() {
            return;
        }
        let Ok(facts) = tokio::task::spawn_blocking(system::facts).await else {
            return;
        };
        let about = about(state, facts);
        for (kind, batch) in queue {
            if !self.deliver(state, &root, kind, &batch, &about).await {
                break;
            }
        }
    }

    /// Prepares today's ping in the background (collecting system facts and solving its
    /// proof of work even while offline) and sends pending pings right away when online,
    /// without sealing or sending heavier usage/ad batches.
    pub async fn send_ping(&self, state: &AppState) {
        let _one = self.sending.lock().await;
        if cfg!(feature = "fulltest") || !state.settings().stats {
            self.drop_pending();
            return;
        }
        let Some(root) = state.data_root() else {
            return;
        };
        let today = (self.clock)().date_naive();
        let Some((queue, _)) = self.edit_on(state, &root, |saved| {
            let changed = saved.ensure_ping(today);
            let queue: Vec<String> = saved.pings.iter().map(|w| w.batch.clone()).collect();
            (changed, queue)
        }) else {
            return;
        };
        if queue.is_empty() {
            return;
        }
        let Ok(facts) = tokio::task::spawn_blocking(system::facts).await else {
            return;
        };
        for batch in &queue {
            if !state.settings().stats {
                return;
            }
            if self.ensure_work(&root, Kind::Ping, batch).await.is_none() {
                return;
            }
        }
        if !state.settings().stats || state.network() == NetworkStatus::Offline {
            return;
        }
        let about = about(state, facts);
        for batch in queue {
            if !self.deliver(state, &root, Kind::Ping, &batch, &about).await {
                break;
            }
        }
    }

    /// Returns the solved nonce for a queued ping or batch, computing and storing it when
    /// missing or below the current difficulty.
    async fn ensure_work(
        &self,
        root: &DataRoot,
        kind: Kind,
        batch: &str,
    ) -> Option<(Waiting, String)> {
        let (waiting, bits) = self.look(root, |saved| {
            let list = match kind {
                Kind::Ping => &saved.pings,
                Kind::Counts => &saved.batches,
            };
            let bits = saved.bits.unwrap_or(DEFAULT_BITS);
            list.iter()
                .find(|w| w.batch == batch)
                .cloned()
                .map(|w| (w, bits))
        })?;
        let nonce = match &waiting.work {
            Some((done, nonce)) if *done >= bits => nonce.clone(),
            _ => {
                let (b, day) = (waiting.batch.clone(), waiting.day.clone());
                let nonce = tokio::task::spawn_blocking(move || solve(&b, &day, bits))
                    .await
                    .ok()?;
                self.edit(root, |saved| match saved.waiting(kind, batch) {
                    Some(w) => {
                        w.work = Some((bits, nonce.clone()));
                        (true, ())
                    }
                    None => (false, ()),
                });
                nonce
            }
        };
        Some((waiting, nonce))
    }

    /// One ping or batch: its work, then the request. False to stop the
    /// pass and try later.
    async fn deliver(
        &self,
        state: &AppState,
        root: &DataRoot,
        kind: Kind,
        batch: &str,
        about: &About,
    ) -> bool {
        // A second round when the service asks for more work.
        for _ in 0..2 {
            let Some((waiting, nonce)) = self.ensure_work(root, kind, batch).await else {
                // Already removed (e.g. stats turned off) or worker failed.
                let still_queued = self.look(root, |saved| {
                    let list = match kind {
                        Kind::Ping => &saved.pings,
                        Kind::Counts => &saved.batches,
                    };
                    list.iter().any(|w| w.batch == batch)
                });
                return !still_queued;
            };
            if !state.settings().stats {
                return false;
            }
            let body = match kind {
                Kind::Ping => self.look(root, |saved| {
                    ping_body(saved, &waiting, Some(nonce.as_str()), about)
                }),
                Kind::Counts => counts_body(&waiting, &nonce),
            };
            let bytes = crate::reports::gzip(&serde_json::to_vec(&body).unwrap_or_default());
            let result = self.transport.post(kind.path(), bytes).await;
            let said = match &result {
                Ok((status, answer_body)) => answer(*status, answer_body),
                Err(_) => Answer::Later,
            };
            match said {
                Answer::Taken => {
                    self.edit(root, |saved| {
                        // An answer to a batch no longer waiting (the statistics were
                        // turned off and it was erased meanwhile) keeps nothing.
                        if saved.waiting(kind, batch).is_none() {
                            return (false, ());
                        }
                        saved.remove(kind, batch);
                        match kind {
                            Kind::Ping => {
                                if saved
                                    .sent_day
                                    .as_deref()
                                    .is_none_or(|d| d < waiting.day.as_str())
                                {
                                    saved.sent_day = Some(waiting.day.clone());
                                }
                                saved.ever_sent |= body["first"]
                                    .as_array()
                                    .is_some_and(|f| f.iter().any(|v| v == "ever"));
                                saved.last_ping = Some(body.clone());
                            }
                            Kind::Counts if body.get("usage").is_some() => {
                                saved.last_usage = Some(body.clone());
                            }
                            Kind::Counts if body.get("newcomer").is_some() => {
                                saved.last_newcomer = Some(body.clone());
                            }
                            Kind::Counts => saved.last_counts = Some(body.clone()),
                        }
                        (true, ())
                    });
                    return true;
                }
                Answer::Work(asked) if asked <= MAX_BITS => {
                    self.edit(root, |saved| {
                        saved.bits = Some(asked);
                        (true, ())
                    });
                }
                Answer::Work(_) | Answer::Later => return false,
                Answer::Refused => {
                    let status = result.map(|(s, _)| s).unwrap_or_default();
                    state.console().warn(format!(
                        "The statistics service refused {} (HTTP {status}); it was dropped",
                        match kind {
                            Kind::Ping => "a ping",
                            Kind::Counts => "a batch of counts",
                        }
                    ));
                    self.edit(root, |saved| {
                        saved.remove(kind, batch);
                        (true, ())
                    });
                    return true;
                }
            }
        }
        false
    }
}

#[cfg(test)]
mod tests;
