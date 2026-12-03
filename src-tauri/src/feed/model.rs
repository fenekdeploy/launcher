//! The feed's documents as the launcher accepts them.
//!
//! Everything from feed.lapi.sh, and from the copies kept on disk, is read
//! here field by field: lists, texts and ids are bounded, ids follow the
//! service's own rules, pictures are only names of the service's pictures and
//! links only https addresses the launcher may open. An item that does not
//! pass is dropped; the rest of the feed stays. The interface receives only
//! these types, never the server's JSON.

use std::collections::BTreeMap;

use serde::Serialize;
use serde_json::{Map, Value};

use crate::storage::models::FeedBlock;

/// The largest feed document read.
pub const MAX_FEED_BYTES: usize = 2 * 1024 * 1024;
/// The largest note (an article with its blocks) read.
pub const MAX_NOTE_BYTES: usize = 4 * 1024 * 1024;
/// The largest answer of a small request (a channel, a player's videos).
pub const MAX_SMALL_BYTES: usize = 256 * 1024;

/// Patch notes or news in one list.
const MAX_NOTES: usize = 100;
const MAX_VIDEOS: usize = 60;
const MAX_STREAMS: usize = 60;
const MAX_EDITORIAL: usize = 20;
/// Our own cards (`ours`) read at most.
const MAX_OURS: usize = 40;
/// Words on one of our buttons.
const MAX_BUTTON: usize = 40;
/// A catalog project's slug.
const MAX_SLUG: usize = 64;
/// One of our links to any site, as the feed service bounds it.
const MAX_WEB_URL: usize = 300;
const MAX_TITLE: usize = 300;
const MAX_SUMMARY: usize = 1200;
const MAX_NAME: usize = 100;
const MAX_TEXT: usize = 1000;
const MAX_URL: usize = 2000;
const MAX_VERSION: usize = 64;
const MAX_ALT: usize = 300;
/// Blocks of one note, list items included.
const MAX_BLOCKS: usize = 6000;
/// Characters of text in one note.
const MAX_NOTE_TEXT: usize = 1_000_000;
/// Runs of text in one block.
const MAX_RUNS: usize = 2000;
/// Characters of one run.
const MAX_RUN_TEXT: usize = 20_000;
/// Lists inside lists.
const MAX_DEPTH: usize = 8;
/// Viewers of a stream, at most.
const MAX_VIEWERS: u64 = 100_000_000;
/// The width or height of a picture, at most (the service's own limit).
const MAX_PICTURE_SIDE: u64 = 8192;
/// A video's length in seconds, at most (30 days, the service's own limit).
const MAX_DURATION: u64 = 30 * 24 * 3600;
/// Versions of an update cycle, at most.
const MAX_CYCLE_COUNT: u64 = 1000;
/// Items in one page of the endless list.
const MAX_PAGE_ITEMS: usize = 40;
/// The longest cursor the service makes.
const MAX_CURSOR: usize = 120;

/// The language the feed is read in: one of the launcher's own catalog tags (the
/// service translates patch notes and news into every one of them).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize)]
#[serde(transparent)]
pub struct Lang(&'static str);

#[allow(non_upper_case_globals)]
impl Lang {
    pub const En: Self = Self("en");
    pub const Ru: Self = Self("ru");
    pub const Ar: Self = Self("ar");

    pub fn as_str(self) -> &'static str {
        self.0
    }

    /// A tag the service gave: one of the launcher's catalog tags exactly.
    pub fn parse(tag: &str) -> Option<Self> {
        let known = crate::i18n::tag(tag);
        (known == tag).then_some(Self(known))
    }

    /// The feed language of an interface language tag: its catalog's, else the source one.
    pub fn of_interface(tag: &str) -> Self {
        Self(crate::i18n::tag(tag))
    }

    /// The language of what people make for the feed (channels, streams, server
    /// ads): the originals have their own, every other language reads the source one.
    pub fn people(self) -> Self {
        match self.0 {
            "ru" => Self::Ru,
            "ar" => Self::Ar,
            _ => Self::En,
        }
    }
}

/// A version's kind.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "lowercase")]
pub enum VersionKind {
    Release,
    Snapshot,
    Pre,
    Rc,
}

impl VersionKind {
    fn parse(value: &Value) -> Option<Self> {
        match value.as_str()? {
            "release" => Some(Self::Release),
            "snapshot" => Some(Self::Snapshot),
            "pre" => Some(Self::Pre),
            "rc" => Some(Self::Rc),
            _ => None,
        }
    }
}

/// Who made a note's translation: DeepL alone, or DeepL with the edits of
/// the feed's AI proofreading that the feed checked.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
pub enum Translation {
    #[serde(rename = "machine")]
    Machine,
    #[serde(rename = "machine+ai")]
    MachineAi,
}

impl Translation {
    fn parse(value: Option<&Value>) -> Option<Self> {
        match value?.as_str()? {
            "machine" => Some(Self::Machine),
            "machine+ai" => Some(Self::MachineAi),
            _ => None,
        }
    }
}

/// A patch note or a news article, as a card.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct NoteCard {
    pub id: String,
    pub title: String,
    pub date: String,
    pub summary: String,
    /// Machine-translated from the source language.
    pub translated: bool,
    /// Who translated it, when it is translated (a feed before proofreading
    /// sends none: DeepL's).
    pub translation: Option<Translation>,
    /// The game version of a patch note.
    pub version: Option<String>,
    pub kind: Option<VersionKind>,
    /// `img/<sha256>.jpg`.
    pub image: Option<String>,
    /// The picture's width and height in pixels: both or neither, only with
    /// a picture.
    pub image_width: Option<u32>,
    pub image_height: Option<u32>,
    /// The article on www.minecraft.net (news).
    pub url: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Video {
    pub id: String,
    pub channel_id: String,
    pub channel: String,
    pub title: String,
    pub date: String,
    /// A YouTube Short.
    pub short: bool,
    /// `yt/<id>.jpg` (16:9).
    pub image: Option<String>,
    /// `ys/<id>.jpg`: a Short's upright preview (9:16), only for a Short.
    pub image_tall: Option<String>,
    /// `ya/<channel id>.jpg`: the channel's picture (square).
    pub avatar: Option<String>,
    /// Its length in seconds, when the service knows it.
    pub duration: Option<u32>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Stream {
    pub login: String,
    pub name: String,
    pub title: String,
    pub viewers: u64,
    pub started: String,
    /// `tw/<login>.jpg`.
    pub image: Option<String>,
    /// `ta/<login>.jpg`: the channel's picture (square).
    pub avatar: Option<String>,
}

/// Where the current update cycle is.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Cycle {
    pub target: String,
    pub snapshots: u64,
    pub pre: u64,
    pub rc: u64,
    pub released: bool,
    pub stage: VersionKind,
    pub latest: String,
    pub date: String,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct LatestVersion {
    pub id: String,
    pub kind: VersionKind,
    pub date: String,
}

#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Latest {
    pub release: Option<LatestVersion>,
    pub snapshot: Option<LatestVersion>,
}

/// What an event is, for its card's words and buttons.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub enum EventKind {
    Live,
    Cape,
    Release,
    Other,
}

impl EventKind {
    /// The kind the service named; anything else is `Other`.
    fn of(value: Option<&Value>) -> Self {
        match value.and_then(Value::as_str) {
            Some("live") => Self::Live,
            Some("cape") => Self::Cape,
            Some("release") => Self::Release,
            _ => Self::Other,
        }
    }
}

/// The longest line under an event's title read.
const MAX_EVENT_TEXT: usize = 300;

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Event {
    pub id: String,
    pub kind: EventKind,
    pub title: String,
    pub starts: String,
    pub ends: String,
    pub url: Option<String>,
    /// A line under the title.
    pub text: Option<String>,
    /// The service's copy of its picture (`img/<sha>.jpg`).
    pub image: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Announcement {
    pub id: String,
    pub title: String,
    pub text: String,
    pub url: Option<String>,
}

/// The feed for one language.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Feed {
    /// The service's format number; parts a newer format adds are dropped.
    pub format: u64,
    pub generated: String,
    pub lang: Lang,
    pub versions: Vec<NoteCard>,
    pub news: Vec<NoteCard>,
    pub videos: Vec<Video>,
    pub streams: Vec<Stream>,
    pub cycle: Option<Cycle>,
    pub latest: Latest,
    pub events: Vec<Event>,
    pub announcements: Vec<Announcement>,
    pub tip: Option<String>,
    /// Our own cards: pinned cards, banners, articles and videos.
    pub ours: Vec<OurCard>,
    /// When each source last answered the service: mojang, youtube, twitch.
    pub fetched: BTreeMap<String, String>,
}

/// How one of our cards shows.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub enum OurMode {
    /// Over the feed, like a friend's or an outage's card.
    Pinned,
    /// A whole row above the feed.
    Banner,
    /// A tile among Minecraft's news that opens our article.
    Article,
    /// A tile of one of YouTube's videos.
    Video,
}

impl OurMode {
    fn parse(value: Option<&Value>) -> Option<Self> {
        match value?.as_str()? {
            "pinned" => Some(Self::Pinned),
            "banner" => Some(Self::Banner),
            "article" => Some(Self::Article),
            "video" => Some(Self::Video),
            _ => None,
        }
    }
}

/// What one of our buttons does: a screen of the launcher, our article, or a
/// page the feed may open in the browser.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(tag = "kind", rename_all = "camelCase")]
pub enum OurAction {
    Rtx,
    NewInstall,
    Skins,
    Worlds,
    Friends,
    Settings,
    Mod { project: String },
    Pack { project: String },
    Version { id: String },
    Article,
    Link { url: String },
}

impl OurAction {
    /// `None` for a kind we do not know or a field that does not pass.
    fn parse(value: Option<&Value>) -> Option<Self> {
        let fields = value?.as_object()?;
        let project = || id_with(fields.get("project"), slug);
        Some(match fields.get("kind")?.as_str()? {
            "rtx" => Self::Rtx,
            "newInstall" => Self::NewInstall,
            "skins" => Self::Skins,
            "worlds" => Self::Worlds,
            "friends" => Self::Friends,
            "settings" => Self::Settings,
            "mod" => Self::Mod {
                project: project()?,
            },
            "pack" => Self::Pack {
                project: project()?,
            },
            "version" => Self::Version {
                id: id_with(fields.get("id"), version_id)?,
            },
            "article" => Self::Article,
            "link" => Self::Link {
                url: optional_link(fields.get("url"), web_link)?,
            },
            _ => return None,
        })
    }
}

/// When the launcher leaves one of our cards out, checked here on the
/// player's computer.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub enum Unless {
    /// An installation with ray tracing is there already.
    Rtx,
    /// The launcher was first started more than a week ago.
    OldPlayer,
    /// No launcher account is signed in.
    SignedOut,
}

impl Unless {
    fn parse(value: &Value) -> Option<Self> {
        match value.as_str()? {
            "rtx" => Some(Self::Rtx),
            "oldPlayer" => Some(Self::OldPlayer),
            "signedOut" => Some(Self::SignedOut),
            _ => None,
        }
    }
}

/// A system one of our cards is shown on.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub enum System {
    Windows,
    Macos,
    Linux,
    Android,
}

impl System {
    fn parse(value: &Value) -> Option<Self> {
        match value.as_str()? {
            "windows" => Some(Self::Windows),
            "macos" => Some(Self::Macos),
            "linux" => Some(Self::Linux),
            "android" => Some(Self::Android),
            _ => None,
        }
    }
}

/// One of our own cards, written in the owner's panel.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct OurCard {
    /// `l-<id>`, also the id of its article.
    pub id: String,
    pub mode: OurMode,
    /// A pinned card's warning tone.
    pub important: bool,
    pub title: String,
    pub text: String,
    pub date: String,
    /// Counts the item's publications, from 1.
    pub version: u64,
    /// Empty: every system.
    pub systems: Vec<System>,
    pub open_once: bool,
    /// A second button opens the article.
    pub more: bool,
    /// Whether the card has an article to open.
    pub article: bool,
    pub action: Option<OurAction>,
    /// The action button's words; with an action only.
    pub button: Option<String>,
    pub unless: Option<Unless>,
    /// A video's YouTube id, with its preview `yt/<id>.jpg`.
    pub video: Option<String>,
    pub image: Option<String>,
    /// `img/<sha256>.jpg` and its size, both or neither.
    pub picture: Option<String>,
    pub picture_width: Option<u32>,
    pub picture_height: Option<u32>,
}

/// One item of the endless list.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(tag = "type", rename_all = "camelCase")]
pub enum FeedItem {
    Note { note: NoteCard },
    Video { video: Video },
    Stream { stream: Stream },
}

/// A page of the endless list, newest first; `next` asks for the page after.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct FeedPage {
    pub items: Vec<FeedItem>,
    pub next: Option<String>,
}

/// A run of text: bold, italic, code, or a link the launcher may open.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct Run {
    pub text: String,
    #[serde(skip_serializing_if = "is_false")]
    pub b: bool,
    #[serde(skip_serializing_if = "is_false")]
    pub i: bool,
    #[serde(skip_serializing_if = "is_false")]
    pub code: bool,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub href: Option<String>,
}

// Serde's skip_serializing_if passes a reference.
#[allow(clippy::trivially_copy_pass_by_ref)]
fn is_false(value: &bool) -> bool {
    !*value
}

/// A block of an article, in the service's own small format.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(tag = "t", rename_all = "lowercase")]
pub enum Block {
    H {
        level: u8,
        c: Vec<Run>,
    },
    P {
        c: Vec<Run>,
    },
    Ul {
        items: Vec<Vec<Block>>,
    },
    Ol {
        items: Vec<Vec<Block>>,
    },
    Img {
        src: String,
        alt: String,
    },
    /// One of YouTube's videos, in our own articles only.
    Yt {
        id: String,
    },
}

/// A whole note.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Note {
    #[serde(flatten)]
    pub card: NoteCard,
    /// A patch note's wide picture from its article on minecraft.net, shown
    /// over the whole note in place of Mojang's square one; `img/<sha256>.jpg`
    /// with its size, all three or none.
    pub hero: Option<String>,
    pub hero_width: Option<u32>,
    pub hero_height: Option<u32>,
    pub lang: Lang,
    pub blocks: Vec<Block>,
    /// Our article's button beside its title, with its words.
    pub action: Option<OurAction>,
    pub button: Option<String>,
}

/// A YouTube channel a player follows in the feed.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct OwnChannel {
    pub channel_id: String,
    pub title: String,
}

/// A Twitch channel a player follows in the feed.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct OwnStreamer {
    pub login: String,
    pub name: String,
}

/// Where a marked channel is.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "lowercase")]
pub enum MarkKind {
    Youtube,
    Twitch,
}

impl MarkKind {
    pub fn parse(kind: &str) -> Option<Self> {
        match kind {
            "youtube" => Some(Self::Youtube),
            "twitch" => Some(Self::Twitch),
            _ => None,
        }
    }

    /// The channel's id in its place: a YouTube channel id or a Twitch login.
    pub fn id(self, id: &str) -> bool {
        match self {
            Self::Youtube => channel_id(id),
            Self::Twitch => twitch_login(id),
        }
    }
}

/// A channel the player hid from the feed or put first.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct ChannelMark {
    pub kind: MarkKind,
    pub id: String,
    pub name: String,
}

/// Reads a marked channel (`{kind, id, name}`).
pub fn channel_mark(value: &Value) -> Option<ChannelMark> {
    let fields = value.as_object()?;
    let kind = MarkKind::parse(fields.get("kind")?.as_str()?)?;
    Some(ChannelMark {
        kind,
        id: id_with(fields.get("id"), |id| kind.id(id))?,
        name: text(fields.get("name"), MAX_NAME)?,
    })
}

/// A marked channel's name, as the interface gave it: cleaned and cut short.
pub fn mark_name(name: &str) -> Option<String> {
    clean_text(name, MAX_NAME)
}

// ---- Ids, names and links --------------------------------------------------

/// A note id: `j-` (patch note) or `n-` (news) and lower case letters, digits
/// and dashes, 3 to 80 characters in all; or `l-` and our own article's id
/// which may also hold `_` and `.`.
pub fn note_id(id: &str) -> bool {
    if !(3..=80).contains(&id.len()) {
        return false;
    }
    if let Some(ours) = id.strip_prefix("l-") {
        return our_id(ours);
    }
    (id.starts_with("j-") || id.starts_with("n-"))
        && id[2..]
            .bytes()
            .all(|b| b.is_ascii_lowercase() || b.is_ascii_digit() || b == b'-')
}

/// Our item's id after `l-`: letters, digits, `-`, `_` and `.`, never only dots.
fn our_id(id: &str) -> bool {
    (1..=64).contains(&id.len())
        && id.bytes().any(|b| b != b'.')
        && id
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || matches!(b, b'-' | b'_' | b'.'))
}

/// A catalog project's slug: letters, digits, `-`, `_` and `.`.
fn slug(id: &str) -> bool {
    (1..=MAX_SLUG).contains(&id.len())
        && id.bytes().any(|b| b != b'.')
        && id
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || matches!(b, b'-' | b'_' | b'.'))
}

/// A YouTube video id: 11 characters of `A-Z a-z 0-9 - _`.
pub fn video_id(id: &str) -> bool {
    id.len() == 11
        && id
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || b == b'-' || b == b'_')
}

/// A Twitch login: 3 to 25 lower case letters, digits or `_`.
pub fn twitch_login(login: &str) -> bool {
    (3..=25).contains(&login.len())
        && login
            .bytes()
            .all(|b| b.is_ascii_lowercase() || b.is_ascii_digit() || b == b'_')
}

/// A YouTube channel id: `UC` and 22 characters of `A-Z a-z 0-9 - _`.
pub fn channel_id(id: &str) -> bool {
    id.len() == 24
        && id.starts_with("UC")
        && id[2..]
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || b == b'-' || b == b'_')
}

/// A game version's id: `26.4-snapshot-4`, `1.21.4-rc1`, `25w14a`.
fn version_id(id: &str) -> bool {
    (1..=MAX_VERSION).contains(&id.len())
        && id
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || matches!(b, b'.' | b'-' | b'_'))
}

/// An editorial id (event, announcement).
pub(crate) fn editorial_id(id: &str) -> bool {
    (1..=64).contains(&id.len())
        && id
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || matches!(b, b'-' | b'_' | b'.'))
}

/// The kinds of the service's pictures.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum PictureKind {
    /// Article pictures, named by their SHA-256.
    Img,
    /// Video previews.
    Yt,
    /// Upright previews of Shorts.
    Ys,
    /// Stream previews.
    Tw,
    /// YouTube channels' pictures.
    Ya,
    /// Twitch channels' pictures.
    Ta,
}

impl PictureKind {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Img => "img",
            Self::Yt => "yt",
            Self::Ys => "ys",
            Self::Tw => "tw",
            Self::Ya => "ya",
            Self::Ta => "ta",
        }
    }

    pub fn parse(kind: &str) -> Option<Self> {
        match kind {
            "img" => Some(Self::Img),
            "yt" => Some(Self::Yt),
            "ys" => Some(Self::Ys),
            "tw" => Some(Self::Tw),
            "ya" => Some(Self::Ya),
            "ta" => Some(Self::Ta),
            _ => None,
        }
    }
}

/// A picture's file name of `kind`: `<64 hex>.jpg`, `<video id>.jpg`,
/// `<login>.jpg` or `<channel id>.jpg`.
pub fn picture_name(kind: PictureKind, name: &str) -> bool {
    let Some(stem) = name.strip_suffix(".jpg") else {
        return false;
    };
    match kind {
        PictureKind::Img => {
            stem.len() == 64
                && stem
                    .bytes()
                    .all(|b| b.is_ascii_digit() || (b'a'..=b'f').contains(&b))
        }
        PictureKind::Yt | PictureKind::Ys => video_id(stem),
        PictureKind::Tw | PictureKind::Ta => twitch_login(stem),
        PictureKind::Ya => channel_id(stem),
    }
}

/// A picture path as the feed names it: `img/<sha>.jpg`, `yt/<id>.jpg`,
/// `ys/<id>.jpg`, `tw/<login>.jpg`, `ya/<channel id>.jpg`, `ta/<login>.jpg`.
pub fn picture_path(path: &str) -> Option<(PictureKind, &str)> {
    let (kind, name) = path.split_once('/')?;
    let kind = PictureKind::parse(kind)?;
    picture_name(kind, name).then_some((kind, name))
}

/// The sites a link of the feed may lead to: Minecraft's, YouTube, Twitch
/// and the project's own pages. A subset of what the launcher may open at all
/// (`external::check_allowed`), so the feed can never send a player to, say,
/// a Microsoft sign-in page; on the project's site that is only its terms,
/// privacy and help pages.
const LINK_HOSTS: &[&str] = &[
    "www.minecraft.net",
    "help.minecraft.net",
    "fenek.to",
    "feed.lapi.sh",
    "www.youtube.com",
    "youtu.be",
    "www.twitch.tv",
];

/// A link the feed may show and open in the browser.
pub fn link(url: &str) -> bool {
    url.len() <= MAX_URL
        && crate::external::check_allowed(url)
            .is_ok_and(|u| u.host_str().is_some_and(|h| LINK_HOSTS.contains(&h)))
}

/// A link of our own cards and articles: any site, as the feed
/// service checks it (news.rs `web_link`). Only https on a public domain name:
/// no IP address, single-label or local name, port, user or password; ASCII
/// only, at most 300 characters; the host as typed is the host the parser
/// reads. Checked here again, never taken on the feed's word. It opens, in
/// its parsed form, in the player's browser only
/// (`player::open_web_link`), never in a window of the launcher.
pub fn web_link(url: &str) -> bool {
    url.len() <= MAX_WEB_URL
        && url.is_ascii()
        && !url.chars().any(|c| c.is_ascii_control() || c == ' ')
        && url::Url::parse(url).is_ok_and(|u| {
            u.scheme() == "https"
                && u.port().is_none()
                && u.username().is_empty()
                && u.password().is_none()
                && matches!(u.host(), Some(url::Host::Domain(host)) if public_domain(host))
                // The address as typed names the same host the parser found, so
                // every parser on the way agrees ("\\", "%2e" or upper case in
                // the host are refused rather than read differently).
                && url
                    .strip_prefix("https://")
                    .and_then(|rest| rest.split(['/', '?', '#']).next())
                    .is_some_and(|typed| Some(typed) == u.host_str())
                && !url.contains('\\')
        })
}

/// A public domain as the URL parser gives it (lower case, IDN as punycode):
/// two labels at least, each of letters, digits and inner hyphens, and a top
/// label that is neither all digits nor a local one.
fn public_domain(host: &str) -> bool {
    let labels: Vec<&str> = host.split('.').collect();
    labels.len() >= 2
        && host.len() <= 253
        && labels.iter().all(|l| {
            (1..=63).contains(&l.len())
                && l.bytes()
                    .all(|b| b.is_ascii_lowercase() || b.is_ascii_digit() || b == b'-')
                && !l.starts_with('-')
                && !l.ends_with('-')
        })
        && labels
            .last()
            .is_some_and(|top| !top.bytes().all(|b| b.is_ascii_digit()))
        && !matches!(
            labels.last(),
            Some(
                &("localhost"
                    | "localdomain"
                    | "local"
                    | "internal"
                    | "intranet"
                    | "corp"
                    | "lan"
                    | "home"
                    | "arpa"
                    | "test"
                    | "invalid"
                    | "onion")
            )
        )
}

/// Whether `url` is a link of our card or article `id`: its button's or one
/// in its article's text, as kept on disk. The launcher opens no other site.
pub fn our_link(card: Option<&OurCard>, note: Option<&Note>, url: &str) -> bool {
    fn in_blocks(blocks: &[Block], url: &str) -> bool {
        blocks.iter().any(|block| match block {
            Block::H { c, .. } | Block::P { c } => c.iter().any(|r| r.href.as_deref() == Some(url)),
            Block::Ul { items } | Block::Ol { items } => {
                items.iter().any(|item| in_blocks(item, url))
            }
            Block::Img { .. } | Block::Yt { .. } => false,
        })
    }
    let action = |a: Option<&OurAction>| matches!(a, Some(OurAction::Link { url: u }) if u == url);
    web_link(url)
        && (card.is_some_and(|c| c.id.starts_with("l-") && action(c.action.as_ref()))
            || note.is_some_and(|n| {
                n.card.id.starts_with("l-")
                    && (action(n.action.as_ref()) || in_blocks(&n.blocks, url))
            }))
}

/// An article on www.minecraft.net.
fn article_link(url: &str) -> bool {
    link(url) && url::Url::parse(url).is_ok_and(|u| u.host_str() == Some("www.minecraft.net"))
}

// ---- Texts and dates ---------------------------------------------------------

/// Characters that change the direction of the text around them; a title
/// must not turn the rest of the line around.
fn direction_control(c: char) -> bool {
    matches!(c, '\u{202a}'..='\u{202e}' | '\u{2066}'..='\u{2069}')
}

/// Text for the interface: control and direction characters go, spaces are
/// trimmed and a text longer than `max` characters is cut. Empty is `None`.
pub fn clean_text(raw: &str, max: usize) -> Option<String> {
    let mut out = String::with_capacity(raw.len().min(max * 4));
    let mut count = 0;
    for c in raw.chars() {
        if direction_control(c) {
            continue;
        }
        let c = if c.is_control() { ' ' } else { c };
        if count == max {
            out.push('…');
            break;
        }
        out.push(c);
        count += 1;
    }
    let trimmed = out.trim();
    (!trimmed.is_empty()).then(|| trimmed.to_owned())
}

fn text(value: Option<&Value>, max: usize) -> Option<String> {
    clean_text(value?.as_str()?, max)
}

/// A date as `YYYY-MM-DDTHH:MM:SSZ`, from any RFC 3339 form.
fn date(value: Option<&Value>) -> Option<String> {
    let raw = value?.as_str()?;
    if raw.len() > 40 {
        return None;
    }
    let parsed = chrono::DateTime::parse_from_rfc3339(raw).ok()?;
    Some(
        parsed
            .with_timezone(&chrono::Utc)
            .format("%Y-%m-%dT%H:%M:%SZ")
            .to_string(),
    )
}

fn id_with(value: Option<&Value>, rule: impl Fn(&str) -> bool) -> Option<String> {
    let id = value?.as_str()?;
    rule(id).then(|| id.to_owned())
}

fn flag(value: Option<&Value>) -> bool {
    value.and_then(Value::as_bool).unwrap_or(false)
}

fn count(value: Option<&Value>, max: u64) -> Option<u64> {
    value?.as_u64().filter(|n| *n <= max)
}

fn picture(value: Option<&Value>, kind: PictureKind) -> Option<String> {
    let path = value?.as_str()?;
    picture_path(path)
        .filter(|(k, _)| *k == kind)
        .map(|_| path.to_owned())
}

/// The picture of `kind` named exactly `<kind>/<name>.jpg`.
fn picture_of(value: Option<&Value>, kind: PictureKind, name: &str) -> Option<String> {
    picture(value, kind).filter(|path| *path == format!("{}/{name}.jpg", kind.as_str()))
}

/// A picture's width and height: both whole numbers from 1 to
/// `MAX_PICTURE_SIDE`, or neither.
fn picture_size(fields: &Map<String, Value>, width: &str, height: &str) -> Option<(u32, u32)> {
    let side = |key| {
        count(fields.get(key), MAX_PICTURE_SIDE)
            .filter(|n| *n > 0)
            .and_then(|n| u32::try_from(n).ok())
    };
    Some((side(width)?, side(height)?))
}

fn optional_link(value: Option<&Value>, rule: fn(&str) -> bool) -> Option<String> {
    let url = value?.as_str()?;
    rule(url).then(|| url.to_owned())
}

/// The valid items of a list, at most `max` of them.
fn list<T>(
    value: Option<&Value>,
    max: usize,
    item: impl Fn(&Map<String, Value>) -> Option<T>,
) -> Vec<T> {
    value
        .and_then(Value::as_array)
        .map(|items| {
            items
                .iter()
                .filter_map(Value::as_object)
                .filter_map(item)
                .take(max)
                .collect()
        })
        .unwrap_or_default()
}

// ---- Documents ---------------------------------------------------------------

/// A note card; `prefix` is `j-` for patch notes, `n-` for news.
fn note_card(fields: &Map<String, Value>, prefix: Option<&str>) -> Option<NoteCard> {
    let id = id_with(fields.get("id"), note_id)?;
    if prefix.is_some_and(|p| !id.starts_with(p)) {
        return None;
    }
    let image = picture(fields.get("image"), PictureKind::Img);
    let size = image
        .as_ref()
        .and_then(|_| picture_size(fields, "imageWidth", "imageHeight"));
    Some(NoteCard {
        title: text(fields.get("title"), MAX_TITLE)?,
        date: date(fields.get("date"))?,
        summary: text(fields.get("summary"), MAX_SUMMARY).unwrap_or_default(),
        translated: flag(fields.get("translated")),
        translation: flag(fields.get("translated"))
            .then(|| Translation::parse(fields.get("translation")).unwrap_or(Translation::Machine)),
        version: id_with(fields.get("version"), version_id),
        kind: fields.get("kind").and_then(VersionKind::parse),
        image,
        image_width: size.map(|(width, _)| width),
        image_height: size.map(|(_, height)| height),
        url: optional_link(fields.get("url"), article_link),
        id,
    })
}

fn video(fields: &Map<String, Value>) -> Option<Video> {
    let id = id_with(fields.get("id"), video_id)?;
    let channel_id = id_with(fields.get("channelId"), channel_id)?;
    let short = flag(fields.get("short"));
    Some(Video {
        channel: text(fields.get("channel"), MAX_NAME)?,
        title: text(fields.get("title"), MAX_TITLE)?,
        date: date(fields.get("date"))?,
        short,
        image: picture_of(fields.get("image"), PictureKind::Yt, &id),
        image_tall: picture_of(fields.get("imageTall"), PictureKind::Ys, &id).filter(|_| short),
        avatar: picture_of(fields.get("avatar"), PictureKind::Ya, &channel_id),
        duration: count(fields.get("duration"), MAX_DURATION)
            .filter(|s| *s > 0)
            .and_then(|s| u32::try_from(s).ok()),
        channel_id,
        id,
    })
}

fn stream(fields: &Map<String, Value>) -> Option<Stream> {
    let login = id_with(fields.get("login"), twitch_login)?;
    Some(Stream {
        name: text(fields.get("name"), MAX_NAME)?,
        title: text(fields.get("title"), MAX_TITLE).unwrap_or_default(),
        viewers: count(fields.get("viewers"), MAX_VIEWERS)?,
        started: date(fields.get("started"))?,
        image: picture_of(fields.get("image"), PictureKind::Tw, &login),
        avatar: picture_of(fields.get("avatar"), PictureKind::Ta, &login),
        login,
    })
}

fn cycle(value: Option<&Value>) -> Option<Cycle> {
    let fields = value?.as_object()?;
    Some(Cycle {
        target: id_with(fields.get("target"), version_id)?,
        snapshots: count(fields.get("snapshots"), MAX_CYCLE_COUNT)?,
        pre: count(fields.get("pre"), MAX_CYCLE_COUNT)?,
        rc: count(fields.get("rc"), MAX_CYCLE_COUNT)?,
        released: flag(fields.get("released")),
        stage: VersionKind::parse(fields.get("stage")?)?,
        latest: id_with(fields.get("latest"), version_id)?,
        date: date(fields.get("date"))?,
    })
}

fn latest_version(value: Option<&Value>, release: bool) -> Option<LatestVersion> {
    let fields = value?.as_object()?;
    let kind = VersionKind::parse(fields.get("kind")?)?;
    if (kind == VersionKind::Release) != release {
        return None;
    }
    Some(LatestVersion {
        id: id_with(fields.get("id"), version_id)?,
        kind,
        date: date(fields.get("date"))?,
    })
}

fn event(fields: &Map<String, Value>) -> Option<Event> {
    Some(Event {
        id: id_with(fields.get("id"), editorial_id)?,
        kind: EventKind::of(fields.get("kind")),
        title: text(fields.get("title"), MAX_TITLE)?,
        starts: date(fields.get("starts"))?,
        ends: date(fields.get("ends"))?,
        url: optional_link(fields.get("url"), link),
        text: text(fields.get("text"), MAX_EVENT_TEXT).filter(|t| !t.is_empty()),
        image: picture(fields.get("image"), PictureKind::Img),
    })
}

fn announcement(fields: &Map<String, Value>) -> Option<Announcement> {
    Some(Announcement {
        id: id_with(fields.get("id"), editorial_id)?,
        title: text(fields.get("title"), MAX_TITLE)?,
        text: text(fields.get("text"), MAX_TEXT).unwrap_or_default(),
        url: optional_link(fields.get("url"), link),
    })
}

fn our_card(fields: &Map<String, Value>) -> Option<OurCard> {
    let id = id_with(fields.get("id"), |id| id.starts_with("l-") && note_id(id))?;
    let mode = OurMode::parse(fields.get("mode"))?;
    // A field the launcher does not know the meaning of drops the card: it
    // must never show where the panel did not mean it to.
    let action = match fields.get("action") {
        None | Some(Value::Null) => None,
        value => Some(OurAction::parse(value)?),
    };
    let unless = match fields.get("unless") {
        None | Some(Value::Null) => None,
        Some(value) => Some(Unless::parse(value)?),
    };
    let systems = match fields.get("systems") {
        None | Some(Value::Null) => Vec::new(),
        Some(value) => {
            let mut systems = Vec::new();
            for system in value.as_array()?.iter().take(8) {
                let system = System::parse(system)?;
                if !systems.contains(&system) {
                    systems.push(system);
                }
            }
            systems
        }
    };
    let article = flag(fields.get("article"));
    let video = id_with(fields.get("video"), video_id);
    match mode {
        OurMode::Video if video.is_none() => return None,
        OurMode::Article if !article => return None,
        _ => {}
    }
    let picture = picture(fields.get("picture"), PictureKind::Img);
    let size = picture
        .as_ref()
        .and_then(|_| picture_size(fields, "pictureWidth", "pictureHeight"));
    Some(OurCard {
        mode,
        important: flag(fields.get("important")),
        title: text(fields.get("title"), MAX_TITLE)?,
        text: text(fields.get("text"), MAX_SUMMARY).unwrap_or_default(),
        date: date(fields.get("date"))?,
        version: count(fields.get("version"), u64::from(u32::MAX)).unwrap_or(0),
        systems,
        open_once: flag(fields.get("openOnce")) && article,
        more: flag(fields.get("more")) && article,
        article,
        button: action
            .as_ref()
            .and_then(|_| text(fields.get("button"), MAX_BUTTON)),
        action,
        unless,
        image: video.as_ref().map(|id| format!("yt/{id}.jpg")),
        video,
        picture_width: size.map(|(width, _)| width),
        picture_height: size.map(|(_, height)| height),
        picture,
        id,
    })
}

/// Reads a feed. `None` when it is not a feed at all (no object, a language
/// we did not ask for, no format); bad items inside are dropped.
pub fn feed(value: &Value, wanted: Lang) -> Option<Feed> {
    let fields = value.as_object()?;
    let format = fields
        .get("format")
        .and_then(Value::as_u64)
        .filter(|f| *f > 0)?;
    let lang = Lang::parse(fields.get("lang")?.as_str()?)?;
    if lang != wanted {
        return None;
    }
    let latest = fields.get("latest").and_then(Value::as_object);
    let fetched = fields
        .get("fetched")
        .and_then(Value::as_object)
        .map(|sources| {
            sources
                .iter()
                .filter(|(source, _)| matches!(source.as_str(), "mojang" | "youtube" | "twitch"))
                .filter_map(|(source, time)| Some((source.clone(), date(Some(time))?)))
                .collect()
        })
        .unwrap_or_default();
    Some(Feed {
        format,
        generated: date(fields.get("generated"))?,
        lang,
        versions: list(fields.get("versions"), MAX_NOTES, |f| {
            note_card(f, Some("j-"))
        }),
        news: list(fields.get("news"), MAX_NOTES, |f| note_card(f, Some("n-"))),
        videos: list(fields.get("videos"), MAX_VIDEOS, video),
        streams: list(fields.get("streams"), MAX_STREAMS, stream),
        cycle: cycle(fields.get("cycle")),
        latest: Latest {
            release: latest_version(latest.and_then(|l| l.get("release")), true),
            snapshot: latest_version(latest.and_then(|l| l.get("snapshot")), false),
        },
        events: list(fields.get("events"), MAX_EDITORIAL, event),
        announcements: list(fields.get("announcements"), MAX_EDITORIAL, announcement),
        tip: text(fields.get("tip"), MAX_TEXT),
        ours: list(fields.get("ours"), MAX_OURS, our_card),
        fetched,
    })
}

/// A cursor of the endless list as the service makes it: `<time>~<key>`, the
/// time `YYYY-MM-DDTHH:MM:SSZ`, the key a note id, `yt:<id>` or `tw:<login>`.
pub fn cursor(raw: &str) -> bool {
    if raw.len() > MAX_CURSOR {
        return false;
    }
    let Some((time, key)) = raw.split_once('~') else {
        return false;
    };
    let time_ok = date(Some(&Value::String(time.to_owned()))).is_some_and(|t| t == time);
    let key_ok = note_id(key)
        || key.strip_prefix("yt:").is_some_and(video_id)
        || key.strip_prefix("tw:").is_some_and(twitch_login);
    time_ok && key_ok
}

/// Reads a page of the endless list, keeping only items of `kinds`.
pub fn page(value: &Value, kinds: &[FeedBlock]) -> Option<FeedPage> {
    let fields = value.as_object()?;
    fields
        .get("format")
        .and_then(Value::as_u64)
        .filter(|f| *f > 0)?;
    let items = fields
        .get("items")?
        .as_array()?
        .iter()
        .filter_map(Value::as_object)
        .filter_map(|item| {
            if let Some(note) = item.get("note").and_then(Value::as_object) {
                // Our own articles come in `ours` only.
                let card = note_card(note, None).filter(|c| !c.id.starts_with("l-"))?;
                let kind = if card.id.starts_with("j-") {
                    FeedBlock::Versions
                } else {
                    FeedBlock::News
                };
                kinds
                    .contains(&kind)
                    .then_some(FeedItem::Note { note: card })
            } else if let Some(fields) = item.get("video").and_then(Value::as_object) {
                let video = video(fields)?;
                kinds
                    .contains(&FeedBlock::Videos)
                    .then_some(FeedItem::Video { video })
            } else {
                let stream = stream(item.get("stream")?.as_object()?)?;
                kinds
                    .contains(&FeedBlock::Streams)
                    .then_some(FeedItem::Stream { stream })
            }
        })
        .take(MAX_PAGE_ITEMS)
        .collect();
    let next = match fields.get("next") {
        None | Some(Value::Null) => None,
        Some(next) => Some(next.as_str().filter(|n| cursor(n))?.to_owned()),
    };
    Some(FeedPage { items, next })
}

/// Reads a player's videos (`{videos: [...]}`).
pub fn videos(value: &Value) -> Option<Vec<Video>> {
    let fields = value.as_object()?;
    fields.get("videos")?.as_array()?;
    Some(list(fields.get("videos"), MAX_VIDEOS, video))
}

/// Reads the live streams of a player's channels (`{streams: [...]}`).
pub fn streams(value: &Value) -> Option<Vec<Stream>> {
    let fields = value.as_object()?;
    fields.get("streams")?.as_array()?;
    Some(list(fields.get("streams"), MAX_STREAMS, stream))
}

/// Reads a found Twitch channel (`{login, name}`).
pub fn own_streamer(value: &Value) -> Option<OwnStreamer> {
    let fields = value.as_object()?;
    Some(OwnStreamer {
        login: id_with(fields.get("login"), twitch_login)?,
        name: text(fields.get("name"), MAX_NAME)?,
    })
}

/// Reads a found channel (`{channelId, title}`).
pub fn own_channel(value: &Value) -> Option<OwnChannel> {
    let fields = value.as_object()?;
    Some(OwnChannel {
        channel_id: id_with(fields.get("channelId"), channel_id)?,
        title: text(fields.get("title"), MAX_NAME)?,
    })
}

/// Counts what a note holds, so no note can be endless.
struct Budget {
    blocks: usize,
    text: usize,
    /// Our own article, which may hold videos.
    ours: bool,
}

impl Budget {
    fn full(&self) -> bool {
        self.blocks >= MAX_BLOCKS || self.text >= MAX_NOTE_TEXT
    }
}

fn run(fields: &Map<String, Value>, budget: &mut Budget) -> Option<Run> {
    let raw = fields.get("text")?.as_str()?;
    // Spaces between runs matter: only controls and direction marks go.
    let text: String = raw
        .chars()
        .filter(|c| !direction_control(*c))
        .map(|c| if c.is_control() { ' ' } else { c })
        .take(MAX_RUN_TEXT)
        .collect();
    if text.is_empty() {
        return None;
    }
    let size = text.chars().count();
    if budget.text + size > MAX_NOTE_TEXT {
        return None;
    }
    budget.text += size;
    Some(Run {
        text,
        b: flag(fields.get("b")),
        i: flag(fields.get("i")),
        code: flag(fields.get("code")),
        // Our own articles may link to any site; Mojang's only to
        // the few the feed opens.
        href: optional_link(
            fields.get("href"),
            if budget.ours { web_link } else { link },
        ),
    })
}

fn runs(value: Option<&Value>, budget: &mut Budget) -> Vec<Run> {
    let Some(items) = value.and_then(Value::as_array) else {
        return Vec::new();
    };
    let mut out = Vec::new();
    for item in items.iter().take(MAX_RUNS) {
        if let Some(run) = item.as_object().and_then(|f| run(f, budget)) {
            out.push(run);
        }
    }
    out
}

fn blocks(value: Option<&Value>, depth: usize, budget: &mut Budget) -> Vec<Block> {
    let Some(items) = value.and_then(Value::as_array) else {
        return Vec::new();
    };
    let mut out = Vec::new();
    for item in items {
        if budget.full() {
            break;
        }
        if let Some(block) = item.as_object().and_then(|f| block(f, depth, budget)) {
            budget.blocks += 1;
            out.push(block);
        }
    }
    out
}

fn block(fields: &Map<String, Value>, depth: usize, budget: &mut Budget) -> Option<Block> {
    match fields.get("t")?.as_str()? {
        "h" => {
            let level = fields
                .get("level")?
                .as_u64()
                .and_then(|l| u8::try_from(l).ok())
                .filter(|l| (1..=4).contains(l))?;
            let c = runs(fields.get("c"), budget);
            (!c.is_empty()).then_some(Block::H { level, c })
        }
        "p" => {
            let c = runs(fields.get("c"), budget);
            (!c.is_empty()).then_some(Block::P { c })
        }
        kind @ ("ul" | "ol") => {
            if depth >= MAX_DEPTH {
                return None;
            }
            let mut items = Vec::new();
            for item in fields.get("items")?.as_array()? {
                if budget.full() {
                    break;
                }
                let inner = blocks(Some(item), depth + 1, budget);
                if !inner.is_empty() {
                    items.push(inner);
                }
            }
            if items.is_empty() {
                None
            } else if kind == "ul" {
                Some(Block::Ul { items })
            } else {
                Some(Block::Ol { items })
            }
        }
        "img" => Some(Block::Img {
            src: picture(fields.get("src"), PictureKind::Img)?,
            alt: text(fields.get("alt"), MAX_ALT).unwrap_or_default(),
        }),
        "yt" if budget.ours => Some(Block::Yt {
            id: id_with(fields.get("id"), video_id)?,
        }),
        _ => None,
    }
}

/// Reads a whole note of `id` in `lang`; `None` when it is not that note.
pub fn note(value: &Value, id: &str, lang: Lang) -> Option<Note> {
    let fields = value.as_object()?;
    let card = note_card(fields, None).filter(|c| c.id == id)?;
    let ours = id.starts_with("l-");
    let mut budget = Budget {
        blocks: 0,
        text: 0,
        ours,
    };
    let action = if ours {
        OurAction::parse(fields.get("action")).filter(|a| *a != OurAction::Article)
    } else {
        None
    };
    let hero = picture(fields.get("hero"), PictureKind::Img)
        .and_then(|path| Some((path, picture_size(fields, "heroWidth", "heroHeight")?)));
    Some(Note {
        blocks: blocks(fields.get("blocks"), 0, &mut budget),
        button: action
            .as_ref()
            .and_then(|_| text(fields.get("button"), MAX_BUTTON)),
        action,
        hero_width: hero.as_ref().map(|(_, (width, _))| *width),
        hero_height: hero.as_ref().map(|(_, (_, height))| *height),
        hero: hero.map(|(path, _)| path),
        card,
        lang,
    })
}

/// Whether `bytes` look like a whole JPEG file: its start and end markers.
pub fn jpeg(bytes: &[u8]) -> bool {
    bytes.len() >= 128 && bytes.starts_with(&[0xff, 0xd8, 0xff]) && bytes.ends_with(&[0xff, 0xd9])
}

/// The largest `/v1/status` answer read.
pub const MAX_STATUS_BYTES: usize = 4 * 1024;
/// Services in one status answer.
const MAX_OUTAGES: usize = 16;

/// The services feed.lapi.sh watches, by the ids it sends.
pub const STATUS_SERVICES: [&str; 9] = [
    "microsoft",
    "sessions",
    "files",
    "oauth",
    "updates",
    "friends",
    "worlds",
    "mods",
    "skins",
];

/// A service a player needs that is down now, as feed.lapi.sh saw it.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Outage {
    /// One of [`STATUS_SERVICES`].
    pub service: &'static str,
    /// When it stopped answering.
    pub since: String,
}

/// The outages of a `/v1/status` answer: only known ids, each once, in the
/// service's order, with a time between 2020 and a day ahead of `now`.
pub fn outages(value: &Value, now: i64) -> Option<Vec<Outage>> {
    let services = value.get("services")?.as_array()?;
    if services.len() > MAX_OUTAGES {
        return None;
    }
    let mut out: Vec<Outage> = Vec::new();
    for entry in services {
        let Some(service) = entry
            .get("id")
            .and_then(Value::as_str)
            .and_then(|id| STATUS_SERVICES.iter().copied().find(|known| *known == id))
        else {
            continue;
        };
        if entry.get("state").and_then(Value::as_str) != Some("down")
            || out.iter().any(|o| o.service == service)
        {
            continue;
        }
        let Some(since) = entry
            .get("since")
            .and_then(Value::as_i64)
            .filter(|at| (1_577_836_800..=now + 86_400).contains(at))
            .and_then(|at| chrono::DateTime::from_timestamp(at, 0))
        else {
            continue;
        };
        out.push(Outage {
            service,
            since: since.to_rfc3339_opts(chrono::SecondsFormat::Secs, true),
        });
    }
    Some(out)
}
