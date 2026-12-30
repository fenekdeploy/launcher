//! The launcher account's skin and cape at skins.lapi.sh (stage 2).
//!
//! The player picks a PNG, GIF or animated PNG in a native dialog, or drops
//! one on the page (which sends its name and bytes); the core reads it
//! (never more than an import may weigh), makes an animation one PNG strip
//! (`skins_import`), checks it against the service's rules and keeps it in
//! memory until the player uploads it or picks another. The interface never
//! sends a path: it names the kind, and the core uploads what was picked for
//! it. The service stays the authority; the checks here only say what is
//! wrong before anything is sent.
//!
//! Textures are shown from `GET /v1/textures/{sha256}`, fetched here (the
//! window's CSP loads no remote image) and checked against their hash.
//! Other players' heads and skins are looked up by nick (`POST /v1/profiles`,
//! `GET /v1/profile/{nick}`), the Microsoft accounts' heads at Mojang
//! (`mojang`). The wardrobe the account keeps on the service is read and
//! changed here too; every answer is checked before the page sees it.
//! Nothing about a player, a nick included, goes into the log.

pub mod decor;
pub mod heads;
pub mod mojang;

use std::collections::{BTreeMap, HashMap, VecDeque};
use std::io::{Cursor, Read};
use std::path::Path;
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use futures_util::StreamExt as _;

use base64::Engine as _;
use serde::{Deserialize, Serialize};
use serde_json::Value;
use sha2::{Digest, Sha256};
use tauri::{AppHandle, Manager, Runtime};

use crate::launcher_account::{AccountProblem, BodyError, LauncherAccount, body_within};
use crate::skins_import::{self, IMPORT_MAX_BYTES, Imported, Note, Source};
use crate::state::AppState;
use crate::sync::lock;

/// A profile answer: two textures' descriptions.
const MAX_PROFILE_BYTES: usize = 64 * 1024;
/// An answer to the account's own requests: its wardrobe of up to 40
/// textures and 20 sets, each with up to 32 frame durations.
const MAX_ANSWER_BYTES: usize = 512 * 1024;
/// How long a texture may take to go or come, all of it: 2 MiB on a slow line
/// (150 kbit/s) take two minutes, while a small answer has the client's 30 seconds.
const PICTURE_DEADLINE: Duration = Duration::from_secs(120);

/// A request that carries a texture either way.
fn picture_time(request: reqwest::RequestBuilder) -> reqwest::RequestBuilder {
    request.timeout(PICTURE_DEADLINE)
}

/// Most items and sets taken from a wardrobe answer (the service keeps 30
/// skins, 10 capes and 20 sets), and the most a limit may say.
const MAX_KEPT: usize = 128;
const MAX_LIMIT: u32 = 1000;
/// A time the service may name: up to the year 3000 (seconds since 1970).
const MAX_TIME: i64 = 32_503_680_000;
/// The longest name of a wardrobe item or set, in characters (the
/// service's rule).
pub const WARDROBE_NAME_CHARS: usize = 32;

/// Largest file per kind, as the service takes it.
pub const SKIN_MAX_BYTES: usize = 2 * 1024 * 1024;
pub const CAPE_MAX_BYTES: usize = 1024 * 1024;
/// Widths of a frame: standard and HD (×2, ×4, ×8).
pub const WIDTHS: [u32; 4] = [64, 128, 256, 512];
/// Frames of an animation, a vertical strip.
pub const MAX_FRAMES: u32 = 32;
/// No image larger than this is taken, whatever its shape.
pub const MAX_PIXELS: u64 = 16_777_216;
/// Duration of a frame, in milliseconds.
pub const FRAME_MS_MIN: u32 = 50;
pub const FRAME_MS_MAX: u32 = 10_000;
/// What the decoder may allocate for itself; the image buffer is bounded by
/// the size rules.
pub(crate) const DECODER_BYTES: usize = 4 * 1024 * 1024;
/// Textures kept for the preview, as `data:` URLs: enough for a wardrobe's
/// grid and a page of the catalog, never more than this many characters in all.
const TEXTURES_KEPT: usize = 160;
const TEXTURES_KEPT_CHARS: usize = 48 * 1024 * 1024;
/// Most nicks in one `skins_heads`, and in one `POST /v1/profiles`.
pub const MAX_HEAD_NICKS: usize = 200;
const PROFILES_AT_ONCE: usize = 50;
/// A batch of profiles: 50 of them with two textures each.
const MAX_PROFILES_BYTES: usize = 256 * 1024;
/// How long a nick's lookup holds: the service's own cache time.
const LOOKUP_HOLDS: Duration = Duration::from_secs(60);
const LOOKUPS_KEPT: usize = 2048;
/// Heads kept by their skin's hash (a few kilobytes each).
const HEADS_KEPT: usize = 512;
/// Skins fetched at once for heads.
const HEADS_AT_ONCE: usize = 4;
/// How long a Microsoft account's head is kept before Mojang is asked again.
const MICROSOFT_HOLDS: Duration = Duration::from_secs(10 * 60);
/// Microsoft accounts whose heads are asked at once (the launcher keeps a
/// handful).
pub const MAX_MICROSOFT: usize = 16;
/// The longest file name shown for a picked file.
const NAME_CHARS: usize = 80;
/// The longest name a dropped file may have.
pub const DROPPED_NAME_BYTES: usize = 1024;
/// What a dropped file's name ends with (its content says what it is).
const DROPPED_ENDINGS: [&str; 3] = [".png", ".gif", ".apng"];
/// A picture of the character to save: at most this wide and high, and
/// this heavy.
pub const PICTURE_MAX_SIDE: u32 = 2048;
pub const PICTURE_MAX_BYTES: usize = 16 * 1024 * 1024;
/// The longest name offered for a saved picture, before `.png`.
const PICTURE_NAME_CHARS: usize = 32;

pub(crate) const PNG_SIGNATURE: &[u8; 8] = b"\x89PNG\r\n\x1a\n";

/// skins.lapi.sh on the way in use, or the server a test build was made for
/// (`LAUNCHER_SKINS_URL` at build time; release builds never set it).
fn base() -> String {
    #[cfg(test)]
    if let Some(local) = tests::LOCAL_SERVER.with(std::cell::Cell::get) {
        return local.to_owned();
    }
    option_env!("LAUNCHER_SKINS_URL")
        .filter(|u| !u.trim().is_empty())
        .map(str::to_owned)
        .unwrap_or_else(|| crate::routes::base(crate::routes::Service::Skins))
}

/// An answer's status and body.
type Got = Option<(u16, Vec<u8>)>;

/// How Mojang is asked for the Microsoft accounts' skins: through the
/// public client and its host list, or a test's answers by URL.
enum MojangHttp {
    Public(crate::net::PublicClient),
    #[cfg(test)]
    Canned(Arc<dyn Fn(&str) -> Got + Send + Sync>),
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Kind {
    Skin,
    Cape,
}

impl Kind {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Skin => "skin",
            Self::Cape => "cape",
        }
    }

    pub fn max_bytes(self) -> usize {
        match self {
            Self::Skin => SKIN_MAX_BYTES,
            Self::Cape => CAPE_MAX_BYTES,
        }
    }

    fn slot(self) -> usize {
        match self {
            Self::Skin => 0,
            Self::Cape => 1,
        }
    }
}

/// What went wrong, for the interface to say in the player's language. The
/// service's own refusals keep its codes.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum SkinsProblem {
    /// No launcher account, or its sign-in ended.
    SignedOut,
    Network,
    /// The picked file could not be read.
    Unreadable,
    /// Not a PNG, or a broken one.
    BadPng,
    /// A size the rules do not take.
    BadSize,
    /// More than 32 frames, or not the number the file has.
    BadFrames,
    /// A frame duration outside 50–10 000 ms, or more than one per frame.
    BadFrameMs,
    BadModel,
    /// Heavier than the kind may be, or than a file to import.
    TooLarge,
    /// An animation of more than 256 frames, or too many for its size.
    TooManyFrames,
    /// Ten uploads an hour.
    RateLimited,
    /// A picture of this account was banned: no uploads for a while,
    /// or until the owner lifts it.
    UploadsBlocked,
    /// The moderators removed this very picture: it cannot be uploaded again.
    Banned,
    /// Nothing picked for that kind, or a request the core refuses to make.
    Invalid,
    /// A picture could not be saved.
    NotSaved,
    /// Nobody with that nick wears a skin (or a cape) of ours.
    NotFound,
    /// The wardrobe has as many skins, capes or sets as it may.
    WardrobeFull,
    /// Nothing worn to keep in the wardrobe.
    NothingWorn,
    /// A wardrobe name longer than 32 characters, or with control or
    /// direction characters.
    BadName,
    /// That wardrobe item or set is gone (removed on another computer).
    Gone,
    /// The same pictures wait in the catalog or are shown there already.
    AlreadySent,
    /// The account has as many waiting in the catalog as it may.
    TooManyWaiting,
    /// A picture is someone else's in the catalog: only an author sends their own.
    NotOwn,
    /// A cosmetic that is a reward or a gift the account has not got yet.
    Locked,
    Server,
}

fn problem_of(status: u16, body: &Value) -> SkinsProblem {
    match (status, body["error"].as_str().unwrap_or_default()) {
        (401, _) => SkinsProblem::SignedOut,
        (429, _) => SkinsProblem::RateLimited,
        (403, "uploads_blocked") => SkinsProblem::UploadsBlocked,
        (403, "banned") => SkinsProblem::Banned,
        // A broken glow mask is a damaged file too.
        (_, "bad_png" | "bad_glow") => SkinsProblem::BadPng,
        (_, "bad_size") => SkinsProblem::BadSize,
        (_, "bad_frames") => SkinsProblem::BadFrames,
        (_, "bad_frame_ms") => SkinsProblem::BadFrameMs,
        (_, "bad_model") => SkinsProblem::BadModel,
        (413, _) | (_, "too_large") => SkinsProblem::TooLarge,
        (_, "wardrobe_full") => SkinsProblem::WardrobeFull,
        (_, "nothing_worn") => SkinsProblem::NothingWorn,
        (_, "bad_name" | "bad_title") => SkinsProblem::BadName,
        (409, "already_sent") => SkinsProblem::AlreadySent,
        (409, "too_many_waiting") => SkinsProblem::TooManyWaiting,
        (409, "not_own") => SkinsProblem::NotOwn,
        (403, "locked") => SkinsProblem::Locked,
        (404, "not_found") => SkinsProblem::Gone,
        (400 | 404, _) => SkinsProblem::Invalid,
        _ => SkinsProblem::Server,
    }
}

/// A worn texture, as the interface shows it.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Worn {
    /// SHA-256 of the PNG the service keeps; what `skins_texture` fetches.
    pub hash: String,
    /// Skins only: the slim (3-pixel) arms.
    pub slim: bool,
    pub width: u32,
    pub height: u32,
    pub frames: u32,
    /// One per frame; empty for a single frame.
    pub frame_ms: Vec<u32>,
    /// The account's own, while the skin check is on: others do not
    /// see it yet. None once it passed, or for another player's.
    pub check: Option<SkinCheck>,
}

/// Where the skin check is with a picture the account wears.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "lowercase")]
pub enum SkinCheck {
    /// The bot has not looked at it yet.
    Waiting,
    /// Held for a moderator.
    Held,
}

/// What the account wears, and the uploads it has left this hour (none
/// for another player's profile).
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Wardrobe {
    pub skin: Option<Worn>,
    pub cape: Option<Worn>,
    pub uploads: Option<Uploads>,
}

/// Uploads left of the hour's ten, and in how many seconds the count starts
/// over (0 when none was made this hour).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Uploads {
    pub left: u32,
    pub reset_seconds: u64,
    /// Uploads stopped after a banned picture.
    pub blocked: Option<UploadsBlocked>,
}

/// Until when uploads are stopped (seconds since 1970); none: until the
/// owner lifts it.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
pub struct UploadsBlocked {
    pub until: Option<i64>,
}

/// A skin or cape kept in the account's wardrobe. Times are seconds since
/// 1970; `worn` is 0 for one never worn.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct WardrobeItem {
    pub id: String,
    pub kind: Kind,
    pub name: String,
    pub favourite: bool,
    pub created: i64,
    pub worn: i64,
    pub texture: Worn,
    /// The shown catalog entry the editor made it from (a remix).
    pub based_on: Option<BasedOn>,
    /// The recipe "Create" drew it from, for "Similar".
    pub recipe: Option<crate::skins_create::OwnRecipe>,
}

/// A shown catalog entry a remix was made from (stage 4): the wardrobe
/// names its ID and title; the catalog names its authors and licence too.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct BasedOn {
    pub id: String,
    pub title: String,
    pub author: Option<String>,
    pub credit: Option<String>,
    pub license: Option<String>,
}

#[derive(Deserialize)]
struct BasedOnAnswer {
    id: String,
    title: String,
    #[serde(default)]
    author: Option<String>,
    #[serde(default)]
    credit: Option<String>,
    #[serde(default)]
    license: Option<String>,
}

/// What a remix is based on, checked like a catalog entry's own fields;
/// none when anything in it is off (the remix still shows, without it).
fn based_on_of(value: Option<Value>) -> Option<BasedOn> {
    let b: BasedOnAnswer = serde_json::from_value(value?).ok()?;
    if !is_catalog_id(&b.id) {
        return None;
    }
    Some(BasedOn {
        id: b.id,
        title: catalog_text(&b.title)?,
        author: match b.author {
            Some(a) => Some(is_nick(&a).then_some(a)?),
            None => None,
        },
        credit: credit_of(b.credit)?,
        license: match b.license {
            Some(l) => Some(catalog_license(l)?),
            None => None,
        },
    })
}

/// A licence's short name as the catalog gives it (`CC-BY-SA-3.0`, …).
fn catalog_license(l: String) -> Option<String> {
    (!l.is_empty()
        && l.len() <= 24
        && l.bytes()
            .all(|b| b.is_ascii_alphanumeric() || b == b'-' || b == b'.'))
    .then_some(l)
}

/// A skin and a cape (or one of them) kept to be worn together.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct WardrobeSet {
    pub id: String,
    pub name: String,
    pub favourite: bool,
    pub created: i64,
    pub worn: i64,
    pub skin: Option<Worn>,
    pub cape: Option<Worn>,
}

/// How many skins, capes and sets a wardrobe may keep.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub struct WardrobeLimits {
    pub skins: u32,
    pub capes: u32,
    pub sets: u32,
}

/// The account's wardrobe, the same on every computer: what it wears, what
/// it keeps, and how much it may keep.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Closet {
    pub worn: Wardrobe,
    pub items: Vec<WardrobeItem>,
    pub sets: Vec<WardrobeSet>,
    pub limits: WardrobeLimits,
}

/// Whether a wardrobe change names an item or a set.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Of {
    Item,
    Set,
}

impl Of {
    fn path(self) -> &'static str {
        match self {
            Self::Item => "items",
            Self::Set => "sets",
        }
    }
}

/// A change to the wardrobe, as the interface asks for it. Keeping and
/// wearing what is in it are never uploads.
#[derive(Debug, Clone, PartialEq, Eq, Deserialize)]
#[serde(tag = "action", rename_all = "camelCase", deny_unknown_fields)]
pub enum WardrobeChange {
    /// Keeps the skin or cape worn now.
    KeepWorn {
        kind: Kind,
        name: String,
    },
    /// Keeps the skin and cape worn now (or named wardrobe items) as a set.
    KeepSet {
        name: String,
        #[serde(rename = "skinId", default, skip_serializing_if = "Option::is_none")]
        skin_id: Option<String>,
        #[serde(rename = "capeId", default, skip_serializing_if = "Option::is_none")]
        cape_id: Option<String>,
    },
    Rename {
        of: Of,
        id: String,
        name: String,
    },
    Favourite {
        of: Of,
        id: String,
        favourite: bool,
    },
    Delete {
        of: Of,
        id: String,
    },
    /// Puts an item on, or a set (taking off what it lacks).
    Wear {
        of: Of,
        id: String,
    },
    /// Puts on a skin or cape of the catalog: its picture is the
    /// catalog's, so not an upload.
    CatalogWear {
        id: String,
    },
    /// Keeps a skin or cape of the catalog in the wardrobe.
    CatalogKeep {
        id: String,
        name: String,
    },
}

impl WardrobeChange {
    /// What the log may say of it: a fixed word.
    pub fn word(&self) -> &'static str {
        match self {
            Self::KeepWorn { .. } => "kept",
            Self::KeepSet { .. } => "kept as a set",
            Self::Rename { .. } => "renamed",
            Self::Favourite { .. } => "marked",
            Self::Delete { .. } => "removed from the wardrobe",
            Self::Wear { .. } => "put on from the wardrobe",
            Self::CatalogWear { .. } => "put on from the catalog",
            Self::CatalogKeep { .. } => "kept from the catalog",
        }
    }
}

#[derive(Deserialize)]
struct TextureAnswer {
    hash: String,
    #[serde(default)]
    model: Option<String>,
    width: u32,
    height: u32,
    frames: u32,
    #[serde(default)]
    frame_ms: Vec<u32>,
    #[serde(default)]
    check: Option<String>,
}

#[derive(Deserialize)]
struct UploadsAnswer {
    left: u32,
    reset: u64,
    /// Absent: not blocked; null: until the owner lifts it; a time: until then.
    #[serde(default, deserialize_with = "present")]
    blocked: Option<Option<i64>>,
}

/// A field that is there, even as null.
fn present<'de, D: serde::Deserializer<'de>>(to: D) -> Result<Option<Option<i64>>, D::Error> {
    Option::<i64>::deserialize(to).map(Some)
}

#[derive(Deserialize)]
struct ProfileAnswer {
    #[serde(default)]
    skin: Option<TextureAnswer>,
    #[serde(default)]
    cape: Option<TextureAnswer>,
    #[serde(default)]
    uploads: Option<UploadsAnswer>,
}

#[derive(Deserialize)]
struct ItemAnswer {
    id: String,
    kind: Kind,
    name: String,
    favourite: bool,
    created: i64,
    worn: i64,
    #[serde(default, rename = "basedOn")]
    based_on: Option<Value>,
    #[serde(default)]
    recipe: Option<Value>,
    #[serde(flatten)]
    texture: TextureAnswer,
}

#[derive(Deserialize)]
struct SetAnswer {
    id: String,
    name: String,
    favourite: bool,
    created: i64,
    worn: i64,
    #[serde(default)]
    skin: Option<TextureAnswer>,
    #[serde(default)]
    cape: Option<TextureAnswer>,
}

#[derive(Deserialize)]
struct ClosetAnswer {
    items: Vec<ItemAnswer>,
    sets: Vec<SetAnswer>,
    limits: WardrobeLimits,
}

/// A texture the service described, checked: one that breaks the rules is
/// not one it would have kept.
fn worn_of(kind: Kind, t: TextureAnswer) -> Result<Worn, SkinsProblem> {
    if !is_hash(&t.hash)
        || frames_of(kind, t.width, t.height) != Ok(t.frames)
        || t.frame_ms.len() > MAX_FRAMES as usize
    {
        return Err(SkinsProblem::Server);
    }
    Ok(Worn {
        hash: t.hash,
        slim: kind == Kind::Skin && t.model.as_deref() == Some("slim"),
        width: t.width,
        height: t.height,
        frames: t.frames,
        frame_ms: t
            .frame_ms
            .into_iter()
            .map(|ms| ms.clamp(FRAME_MS_MIN, FRAME_MS_MAX))
            .collect(),
        // Any other word (ok, or one this build does not know) says nothing.
        check: match t.check.as_deref() {
            Some("waiting") => Some(SkinCheck::Waiting),
            Some("held") => Some(SkinCheck::Held),
            _ => None,
        },
    })
}

/// The service's answer, checked.
fn wardrobe_of(value: Value) -> Result<Wardrobe, SkinsProblem> {
    let answer: ProfileAnswer = serde_json::from_value(value).map_err(|_| SkinsProblem::Server)?;
    Ok(Wardrobe {
        skin: answer.skin.map(|t| worn_of(Kind::Skin, t)).transpose()?,
        cape: answer.cape.map(|t| worn_of(Kind::Cape, t)).transpose()?,
        uploads: answer.uploads.map(|u| Uploads {
            left: u.left.min(MAX_LIMIT),
            reset_seconds: u.reset.min(24 * 3600),
            blocked: u.blocked.map(|until| UploadsBlocked {
                until: until.filter(|t| (0..=MAX_TIME).contains(t)),
            }),
        }),
    })
}

/// The service's wardrobe document, checked as the worn textures are: IDs
/// and names by the service's own rules, and no more than a wardrobe holds.
fn closet_of(value: Value) -> Result<Closet, SkinsProblem> {
    let worn = wardrobe_of(value.clone())?;
    let answer: ClosetAnswer = serde_json::from_value(value).map_err(|_| SkinsProblem::Server)?;
    let limits = answer.limits;
    if answer.items.len() > MAX_KEPT
        || answer.sets.len() > MAX_KEPT
        || [limits.skins, limits.capes, limits.sets]
            .iter()
            .any(|n| *n > MAX_LIMIT)
    {
        return Err(SkinsProblem::Server);
    }
    let plain = |id: &str, name: &str, created: i64, worn: i64| {
        is_wardrobe_id(id)
            && wardrobe_name(name).as_deref() == Some(name)
            && created >= 0
            && worn >= 0
    };
    let items = answer
        .items
        .into_iter()
        .map(|i| {
            if !plain(&i.id, &i.name, i.created, i.worn) {
                return Err(SkinsProblem::Server);
            }
            Ok(WardrobeItem {
                texture: worn_of(i.kind, i.texture)?,
                id: i.id,
                kind: i.kind,
                name: i.name,
                favourite: i.favourite,
                created: i.created,
                worn: i.worn,
                based_on: based_on_of(i.based_on),
                recipe: i
                    .recipe
                    .and_then(crate::skins_create::OwnRecipe::checked)
                    .filter(|r| r.matches_kind(i.kind)),
            })
        })
        .collect::<Result<Vec<_>, _>>()?;
    let sets = answer
        .sets
        .into_iter()
        .map(|s| {
            if !plain(&s.id, &s.name, s.created, s.worn) || (s.skin.is_none() && s.cape.is_none()) {
                return Err(SkinsProblem::Server);
            }
            Ok(WardrobeSet {
                skin: s.skin.map(|t| worn_of(Kind::Skin, t)).transpose()?,
                cape: s.cape.map(|t| worn_of(Kind::Cape, t)).transpose()?,
                id: s.id,
                name: s.name,
                favourite: s.favourite,
                created: s.created,
                worn: s.worn,
            })
        })
        .collect::<Result<Vec<_>, _>>()?;
    Ok(Closet {
        worn,
        items,
        sets,
        limits,
    })
}

/// A wardrobe item's or set's ID: 32 lowercase hex digits.
pub fn is_wardrobe_id(text: &str) -> bool {
    text.len() == 32 && text.bytes().all(|b| matches!(b, b'0'..=b'9' | b'a'..=b'f'))
}

/// A wardrobe name as the service keeps it: trimmed, up to 32 characters,
/// without control, zero-width or direction characters. Empty is allowed
/// (the interface then shows its own name).
pub fn wardrobe_name(text: &str) -> Option<String> {
    let name = text.trim();
    let plain = name.chars().all(|c| !c.is_control() && !is_hidden_mark(c));
    (plain && name.chars().count() <= WARDROBE_NAME_CHARS).then(|| name.to_owned())
}

/// A catalog entry's ID: 12 lowercase hex digits.
pub fn is_catalog_id(text: &str) -> bool {
    text.len() == 12 && text.bytes().all(|b| matches!(b, b'0'..=b'9' | b'a'..=b'f'))
}

/// A texture's name: 64 lowercase hex digits.
pub fn is_hash(text: &str) -> bool {
    text.len() == 64 && text.bytes().all(|b| matches!(b, b'0'..=b'9' | b'a'..=b'f'))
}

/// A launcher account's nick, as the service takes it: 3–16 Latin letters,
/// digits and `_`. Nothing else is ever sent as one.
pub fn is_nick(text: &str) -> bool {
    (3..=16).contains(&text.len()) && text.bytes().all(|b| b.is_ascii_alphanumeric() || b == b'_')
}

/// The frames of an image of this size, if its shape is one the service
/// takes: a frame is `w`×`w` for a skin (or `w`×`w/2`, the layout before 1.8,
/// alone) and `w`×`w/2` for a cape, stacked into a vertical strip of 1–32.
pub fn frames_of(kind: Kind, width: u32, height: u32) -> Result<u32, SkinsProblem> {
    if u64::from(width) * u64::from(height) > MAX_PIXELS || !WIDTHS.contains(&width) {
        return Err(SkinsProblem::BadSize);
    }
    // The layout before 1.8 (64×32, or HD like 512×256) is one frame only: a strip of
    // them would read the same as a strip of square frames.
    if kind == Kind::Skin && u64::from(height) * 2 == u64::from(width) {
        return Ok(1);
    }
    let frame = match kind {
        Kind::Skin => width,
        Kind::Cape => width / 2,
    };
    if height == 0 || !height.is_multiple_of(frame) {
        return Err(SkinsProblem::BadSize);
    }
    let frames = height / frame;
    if frames > MAX_FRAMES {
        return Err(SkinsProblem::BadFrames);
    }
    Ok(frames)
}

/// The size a PNG's header gives, read from the bytes alone: the signature,
/// then IHDR as the first chunk with sound fields.
pub fn header_size(bytes: &[u8]) -> Result<(u32, u32), SkinsProblem> {
    let bad = SkinsProblem::BadPng;
    // Signature (8), IHDR length (4), type (4), data (13), CRC (4).
    if bytes.len() < 33 || !bytes.starts_with(PNG_SIGNATURE) {
        return Err(bad);
    }
    if bytes[8..12] != [0, 0, 0, 13] || &bytes[12..16] != b"IHDR" {
        return Err(bad);
    }
    let word =
        |at: usize| u32::from_be_bytes([bytes[at], bytes[at + 1], bytes[at + 2], bytes[at + 3]]);
    let (width, height) = (word(16), word(20));
    let (depth, color, compression, filter, interlace) =
        (bytes[24], bytes[25], bytes[26], bytes[27], bytes[28]);
    let sound_depth = match color {
        0 => matches!(depth, 1 | 2 | 4 | 8 | 16),
        3 => matches!(depth, 1 | 2 | 4 | 8),
        2 | 4 | 6 => matches!(depth, 8 | 16),
        _ => false,
    };
    if !sound_depth || compression != 0 || filter != 0 || interlace > 1 {
        return Err(bad);
    }
    Ok((width, height))
}

/// A worn texture as the service may serve it: the PNG its hash names, in a
/// size a skin or a cape can have. The rail draws the player's head from it at
/// every start, so a larger image is never handed to the page to decode.
fn check_worn(png: &[u8], hash: &str) -> Result<(), SkinsProblem> {
    if !png.starts_with(PNG_SIGNATURE) || hex::encode(Sha256::digest(png)) != hash {
        return Err(SkinsProblem::Server);
    }
    let (width, height) = header_size(png).map_err(|_| SkinsProblem::Server)?;
    if frames_of(Kind::Skin, width, height).is_err()
        && frames_of(Kind::Cape, width, height).is_err()
    {
        return Err(SkinsProblem::Server);
    }
    Ok(())
}

/// A picked file's shape, once it passed every check.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Shape {
    pub width: u32,
    pub height: u32,
    pub frames: u32,
}

/// Checks a file against the rules of its kind: its weight, its header, its
/// shape, then the whole image (so a broken or cut-off file is caught here,
/// not after the upload).
pub fn check(kind: Kind, bytes: &[u8]) -> Result<Shape, SkinsProblem> {
    if bytes.len() > kind.max_bytes() {
        return Err(SkinsProblem::TooLarge);
    }
    let (width, height) = header_size(bytes)?;
    let frames = frames_of(kind, width, height)?;
    decodes(bytes, width, height).ok_or(SkinsProblem::BadPng)?;
    Ok(Shape {
        width,
        height,
        frames,
    })
}

/// A PNG's reader with the decoder's limits set, giving 8-bit RGBA or grey
/// with alpha. The limits bound the decoder's own memory only, not the image
/// the caller makes room for: [`frame_buffer`] bounds that.
pub(crate) fn png_reader(bytes: &[u8]) -> Option<png::Reader<Cursor<&[u8]>>> {
    let mut decoder = png::Decoder::new_with_limits(
        Cursor::new(bytes),
        png::Limits {
            bytes: DECODER_BYTES,
        },
    );
    decoder.set_transformations(
        png::Transformations::EXPAND | png::Transformations::ALPHA | png::Transformations::STRIP_16,
    );
    decoder.set_ignore_text_chunk(true);
    decoder.set_ignore_iccp_chunk(true);
    decoder.read_info().ok()
}

/// Room for a whole frame of the reader's image: none past `MAX_PIXELS`
/// pixels of four bytes, whatever size its header claims.
pub(crate) fn frame_buffer(reader: &png::Reader<Cursor<&[u8]>>) -> Option<Vec<u8>> {
    let info = reader.info();
    if u64::from(info.width) * u64::from(info.height) > MAX_PIXELS {
        return None;
    }
    let size = reader.output_buffer_size()?;
    (size <= (MAX_PIXELS as usize) * 4).then(|| vec![0; size])
}

/// Hands `each` the first `count` rows of the reader's image (their number,
/// then the row's bytes, at least `row_bytes` of them). Rows are read one by
/// one; an interlaced PNG spreads every row across its passes, so it is
/// decoded whole first, within [`frame_buffer`]'s bound.
pub(crate) fn first_rows(
    reader: &mut png::Reader<Cursor<&[u8]>>,
    count: u32,
    row_bytes: usize,
    mut each: impl FnMut(u32, &[u8]),
) -> Option<()> {
    if reader.info().interlaced {
        let mut buffer = frame_buffer(reader)?;
        let line = reader.next_frame(&mut buffer).ok()?.line_size;
        if line == 0 || line < row_bytes || buffer.len() / line < count as usize {
            return None;
        }
        for (y, row) in (0..count).zip(buffer.chunks_exact(line)) {
            each(y, row);
        }
        return Some(());
    }
    for y in 0..count {
        let row = reader.next_row().ok()??;
        let row = row.data();
        if row.len() < row_bytes {
            return None;
        }
        each(y, row);
    }
    Some(())
}

/// The image decodes to its end, with the decoder's limits set first.
fn decodes(bytes: &[u8], width: u32, height: u32) -> Option<()> {
    let mut reader = png_reader(bytes)?;
    if reader.info().width != width || reader.info().height != height {
        return None;
    }
    let mut buffer = frame_buffer(&reader)?;
    reader.next_frame(&mut buffer).ok()?;
    reader.finish().ok()?;
    Some(())
}

/// The query of an upload: `model` (skins), `frames` and, for an
/// animation, `frame_ms` (one for every frame, or one per frame). Only
/// digits and the words `default` and `slim` ever go into it.
pub fn upload_query(
    kind: Kind,
    slim: bool,
    frames: u32,
    frame_ms: Option<&[u32]>,
) -> Result<String, SkinsProblem> {
    if !(1..=MAX_FRAMES).contains(&frames) {
        return Err(SkinsProblem::BadFrames);
    }
    let mut parts = Vec::new();
    if kind == Kind::Skin {
        parts.push(format!("model={}", if slim { "slim" } else { "default" }));
    }
    parts.push(format!("frames={frames}"));
    if frames > 1
        && let Some(list) = frame_ms
    {
        if list.is_empty()
            || (list.len() != 1 && list.len() != frames as usize)
            || list
                .iter()
                .any(|ms| !(FRAME_MS_MIN..=FRAME_MS_MAX).contains(ms))
        {
            return Err(SkinsProblem::BadFrameMs);
        }
        let list: Vec<String> = list.iter().map(u32::to_string).collect();
        parts.push(format!("frame_ms={}", list.join(",")));
    }
    Ok(parts.join("&"))
}

/// A picked file's name as shown: plain text, short.
fn shown_name(path: &Path) -> String {
    plain_name(
        &path
            .file_name()
            .map(|n| n.to_string_lossy())
            .unwrap_or_default(),
    )
}

/// A dropped file's name as shown, without any folders before it.
fn dropped_name(name: &str) -> String {
    plain_name(name.rsplit(['/', '\\']).next().unwrap_or_default())
}

/// A name without control characters or bidi formatting (which could show
/// `gnp.exe` as `exe.png`), short.
fn plain_name(name: &str) -> String {
    name.chars()
        .filter(|c| !c.is_control() && !is_bidi_format(*c))
        .take(NAME_CHARS)
        .collect()
}

fn is_bidi_format(c: char) -> bool {
    matches!(
        c,
        '\u{200E}' | '\u{200F}' | '\u{202A}'..='\u{202E}' | '\u{2066}'..='\u{2069}'
    )
}

/// A mark that changes how text runs or hides in it: bidi formatting and the
/// invisible ones (zero widths, the word joiner, the soft hyphen, the BOM).
pub(crate) fn is_hidden_mark(c: char) -> bool {
    is_bidi_format(c) || skin_recipe::is_hidden_mark(c)
}

/// A dropped file is taken only by the name of a picture it may be.
fn is_picture_name(name: &str) -> bool {
    let name = name.to_ascii_lowercase();
    DROPPED_ENDINGS.iter().any(|ending| name.ends_with(ending))
}

/// Characters base64 needs for `bytes` bytes.
pub const fn base64_len(bytes: usize) -> usize {
    bytes.div_ceil(3) * 4
}

/// A picture of the character the page drew (base64 of a PNG, without the
/// `data:` prefix): a whole PNG of at most 2048×2048, checked before
/// anything is written. Not a skin: no skin rule applies.
pub fn picture(data: &str) -> Result<Vec<u8>, SkinsProblem> {
    let bad = SkinsProblem::Invalid;
    if data.len() > base64_len(PICTURE_MAX_BYTES) {
        return Err(bad);
    }
    let png = base64::engine::general_purpose::STANDARD
        .decode(data)
        .map_err(|_| bad)?;
    if png.len() > PICTURE_MAX_BYTES {
        return Err(bad);
    }
    let (width, height) = header_size(&png).map_err(|_| bad)?;
    let sides = 1..=PICTURE_MAX_SIDE;
    if !sides.contains(&width) || !sides.contains(&height) {
        return Err(bad);
    }
    decodes(&png, width, height).ok_or(bad)?;
    Ok(png)
}

/// A skin or cape file to save as it is (base64 of a PNG, without the `data:`
/// prefix): it must pass the same checks as one picked to wear.
pub fn texture(kind: Kind, data: &str) -> Result<Vec<u8>, SkinsProblem> {
    let bad = SkinsProblem::Invalid;
    if data.len() > base64_len(kind.max_bytes()) {
        return Err(bad);
    }
    let png = base64::engine::general_purpose::STANDARD
        .decode(data)
        .map_err(|_| bad)?;
    check(kind, &png).map_err(|_| bad)?;
    Ok(png)
}

/// The name the save dialog offers for a picture: letters, digits, `_` and
/// `-` of `name` (or `skin`), then `.png`.
pub fn picture_file_name(name: &str) -> String {
    let stem: String = name
        .chars()
        .filter(|c| c.is_ascii_alphanumeric() || matches!(c, '_' | '-'))
        .take(PICTURE_NAME_CHARS)
        .collect();
    format!("{}.png", if stem.is_empty() { "skin" } else { &stem })
}

/// A file picked in the dialog as it is, for the page to fix (fixFile.ts) and hand
/// to `skins_take`: its name as shown and its bytes as base64.
#[derive(Serialize, Debug)]
pub struct PickedFile {
    pub name: String,
    pub data: String,
}

/// Reads a picked file, at most `IMPORT_MAX_BYTES`, without checking what it is:
/// `skins_take` does that once the page has fixed it.
pub async fn read_picked(path: std::path::PathBuf) -> Result<PickedFile, SkinsProblem> {
    let name = shown_name(&path);
    let bytes = tauri::async_runtime::spawn_blocking(move || {
        read_within(&path, crate::skins_import::IMPORT_MAX_BYTES)
    })
    .await
    .map_err(|_| SkinsProblem::Unreadable)??;
    Ok(PickedFile {
        name,
        data: base64::engine::general_purpose::STANDARD.encode(bytes),
    })
}

/// Reads a file, never more than `max` bytes of it.
pub fn read_within(path: &Path, max: usize) -> Result<Vec<u8>, SkinsProblem> {
    let file = std::fs::File::open(path).map_err(|_| SkinsProblem::Unreadable)?;
    let meta = file.metadata().map_err(|_| SkinsProblem::Unreadable)?;
    if !meta.is_file() {
        return Err(SkinsProblem::Unreadable);
    }
    if meta.len() > max as u64 {
        return Err(SkinsProblem::TooLarge);
    }
    let mut bytes = Vec::with_capacity(usize::try_from(meta.len()).unwrap_or(max).min(max));
    file.take(max as u64 + 1)
        .read_to_end(&mut bytes)
        .map_err(|_| SkinsProblem::Unreadable)?;
    if bytes.len() > max {
        return Err(SkinsProblem::TooLarge);
    }
    Ok(bytes)
}

pub(crate) fn data_url(png: &[u8]) -> String {
    format!(
        "data:image/png;base64,{}",
        base64::engine::general_purpose::STANDARD.encode(png)
    )
}

/// What a request to the service carries.
enum Payload {
    None,
    Png(Vec<u8>),
    Json(Value),
}

/// The request a wardrobe change makes, its IDs and names checked first:
/// only 32 hex digits ever go into the address.
/// A catalog entry's address at the service, for a well-formed ID only.
fn catalog_at(id: &str) -> Result<String, SkinsProblem> {
    if is_catalog_id(id) {
        Ok(format!("/v1/me/catalog/{id}"))
    } else {
        Err(SkinsProblem::Invalid)
    }
}

fn change_request(
    change: &WardrobeChange,
) -> Result<(reqwest::Method, String, Payload), SkinsProblem> {
    let name_of = |name: &str| wardrobe_name(name).ok_or(SkinsProblem::BadName);
    let at = |of: Of, id: &str| {
        if is_wardrobe_id(id) {
            Ok(format!("/v1/me/wardrobe/{}/{id}", of.path()))
        } else {
            Err(SkinsProblem::Invalid)
        }
    };
    Ok(match change {
        WardrobeChange::KeepWorn { kind, name } => (
            reqwest::Method::POST,
            "/v1/me/wardrobe/save".to_owned(),
            Payload::Json(serde_json::json!({ "kind": kind, "name": name_of(name)? })),
        ),
        WardrobeChange::KeepSet {
            name,
            skin_id,
            cape_id,
        } => {
            let mut body = serde_json::json!({ "name": name_of(name)? });
            if let Some(id) = skin_id {
                if !is_wardrobe_id(id) {
                    return Err(SkinsProblem::Invalid);
                }
                body["skin_id"] = serde_json::json!(id);
            }
            if let Some(id) = cape_id {
                if !is_wardrobe_id(id) {
                    return Err(SkinsProblem::Invalid);
                }
                body["cape_id"] = serde_json::json!(id);
            }
            (
                reqwest::Method::POST,
                "/v1/me/wardrobe/sets".to_owned(),
                Payload::Json(body),
            )
        }
        WardrobeChange::Rename { of, id, name } => (
            reqwest::Method::PATCH,
            at(*of, id)?,
            Payload::Json(serde_json::json!({ "name": name_of(name)? })),
        ),
        WardrobeChange::Favourite { of, id, favourite } => (
            reqwest::Method::PATCH,
            at(*of, id)?,
            Payload::Json(serde_json::json!({ "favourite": favourite })),
        ),
        WardrobeChange::Delete { of, id } => (reqwest::Method::DELETE, at(*of, id)?, Payload::None),
        WardrobeChange::Wear { of, id } => (
            reqwest::Method::POST,
            format!("{}/wear", at(*of, id)?),
            Payload::None,
        ),
        WardrobeChange::CatalogWear { id } => (
            reqwest::Method::POST,
            format!("{}/wear", catalog_at(id)?),
            Payload::None,
        ),
        WardrobeChange::CatalogKeep { id, name } => (
            reqwest::Method::POST,
            format!("{}/keep", catalog_at(id)?),
            Payload::Json(serde_json::json!({ "name": name_of(name)? })),
        ),
    })
}

/// A file the player picked and has not uploaded yet: the PNG to send.
struct Picked {
    /// Which pick this is (they count up), so an upload forgets only its own.
    made: u64,
    bytes: Vec<u8>,
    shape: Shape,
    /// The file's own durations, one per frame; empty for a single frame.
    frame_ms: Vec<u32>,
    /// The catalog entry the editor changed it from (a remix, stage 4).
    based_on: Option<String>,
    /// The recipe "Create" drew it from: kept with it after the upload.
    recipe: Option<crate::skins_create::OwnRecipe>,
}

/// What comes with a picked file besides its pixels.
#[derive(Default)]
struct Extra {
    /// The catalog entry the editor changed it from.
    based_on: Option<String>,
    /// The recipe "Create" drew it from.
    recipe: Option<crate::skins_create::OwnRecipe>,
}

/// A pick as it goes to the service.
struct Upload {
    made: u64,
    bytes: Vec<u8>,
    query: String,
    recipe: Option<crate::skins_create::OwnRecipe>,
}

/// What the interface shows of a picked file.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct PickedView {
    pub kind: Kind,
    pub name: String,
    pub width: u32,
    pub height: u32,
    pub frames: u32,
    /// The file's durations, one per frame; empty for a single frame.
    pub frame_ms: Vec<u32>,
    pub source: Source,
    /// What the import changed.
    pub notes: Vec<Note>,
    /// The weight of the PNG to upload.
    pub bytes: usize,
    /// The PNG to upload (the strip, for a GIF or an animated PNG) as a
    /// `data:` URL, for the preview.
    pub preview: String,
    /// A skin taken by nick: whether its owner wears it with slim arms.
    /// None for a file, whose model the player chooses.
    pub slim: Option<bool>,
}

pub struct Skins {
    http: reqwest::Client,
    /// For Mojang's session server and texture host.
    mojang: MojangHttp,
    /// The picked file per kind (skin, cape).
    picked: Mutex<[Option<Picked>; 2]>,
    /// The picks made so far, to number the next.
    picks: AtomicU64,
    /// One upload of a picked file per kind at a time.
    uploading: [tokio::sync::Mutex<()>; 2],
    /// Recently shown textures as `data:` URLs, by hash; the last used last.
    textures: Mutex<VecDeque<(String, String)>>,
    /// Nicks looked up for heads (in lowercase): when, and their skin's hash.
    lookups: Mutex<HashMap<String, (Instant, Option<String>)>>,
    /// Heads as `data:` URLs, by their skin's hash (`mojang:<id>` for a
    /// Mojang texture).
    heads: Mutex<VecDeque<(String, String)>>,
    /// The player's Microsoft accounts' heads, by profile ID: when asked,
    /// and the head (none for Mojang's default skin).
    microsoft: Mutex<HashMap<String, (Instant, Option<String>)>>,
    /// The cosmetics' catalog and files.
    decor: decor::Cache,
}

impl Skins {
    pub fn new(app_version: &str) -> Result<Self, String> {
        let http = crate::launcher_account::our_client(app_version, &base())?;
        let mojang = MojangHttp::Public(
            crate::net::PublicClient::new(crate::net::SourcePolicy::MojangSkins, app_version)
                .map_err(|e| e.message)?,
        );
        Ok(Self {
            http,
            mojang,
            picked: Mutex::new([None, None]),
            picks: AtomicU64::new(0),
            uploading: [tokio::sync::Mutex::new(()), tokio::sync::Mutex::new(())],
            textures: Mutex::new(VecDeque::new()),
            lookups: Mutex::new(HashMap::new()),
            heads: Mutex::new(VecDeque::new()),
            microsoft: Mutex::new(HashMap::new()),
            decor: decor::Cache::default(),
        })
    }

    /// Forgets the picked files (signed out).
    pub fn forget(&self) {
        *lock(&self.picked) = [None, None];
    }

    async fn token<R: Runtime>(&self, app: &AppHandle<R>) -> Result<String, SkinsProblem> {
        let account = Arc::clone(&app.state::<Arc<LauncherAccount>>());
        match account.access_token(&app.state::<AppState>()).await {
            Ok(token) => Ok(token.expose().to_owned()),
            Err(AccountProblem::Network) => Err(SkinsProblem::Network),
            // The account service failing or busy is not a sign-out: try again.
            Err(AccountProblem::Server | AccountProblem::TooMany) => Err(SkinsProblem::Server),
            Err(_) => Err(SkinsProblem::SignedOut),
        }
    }

    /// Calls the API with the account's token; the answer's JSON.
    async fn call(
        &self,
        token: &str,
        method: reqwest::Method,
        path: &str,
        payload: Payload,
    ) -> Result<Value, SkinsProblem> {
        let mut request = self
            .http
            .request(method, format!("{}{path}", base()))
            .bearer_auth(token)
            .header(reqwest::header::ACCEPT, "application/json");
        match payload {
            Payload::None => {}
            Payload::Png(png) => {
                request = picture_time(request)
                    .header(reqwest::header::CONTENT_TYPE, "image/png")
                    .body(png);
            }
            Payload::Json(json) => request = request.json(&json),
        }
        let response = crate::connectivity::send(request).await.map_err(|e| {
            e.log("skins");
            SkinsProblem::Network
        })?;
        let status = response.status().as_u16();
        let bytes = body_within(response, MAX_ANSWER_BYTES)
            .await
            .map_err(|e| match e {
                BodyError::Network => SkinsProblem::Network,
                BodyError::TooLarge => SkinsProblem::Server,
            })?;
        let value: Value = serde_json::from_slice(&bytes).unwrap_or(Value::Null);
        if (200..300).contains(&status) {
            Ok(value)
        } else {
            Err(problem_of(status, &value))
        }
    }

    /// Everything the skins service keeps about the signed-in account (GDPR export).
    pub async fn export<R: Runtime>(&self, app: &AppHandle<R>) -> Option<Value> {
        let token = self.token(app).await.ok()?;
        self.call(&token, reqwest::Method::GET, "/v1/export", Payload::None)
            .await
            .ok()
            .filter(Value::is_object)
    }

    /// "Create" (stage 3): a call whose refusals are answers the
    /// interface shows (`skins_create`), not problems: the status and the
    /// JSON, bounded. Only the paths `skins_create` builds come here.
    pub async fn create_call<R: Runtime>(
        &self,
        app: &AppHandle<R>,
        post: Option<Value>,
        path: &str,
    ) -> Result<(u16, Value), SkinsProblem> {
        let token = self.token(app).await?;
        let mut request = self
            .http
            .request(
                if post.is_some() {
                    reqwest::Method::POST
                } else {
                    reqwest::Method::GET
                },
                format!("{}{path}", base()),
            )
            .bearer_auth(&token)
            .header(reqwest::header::ACCEPT, "application/json");
        if let Some(body) = post {
            request = request.json(&body);
        }
        let response = crate::connectivity::send(request)
            .await
            .map_err(|_| SkinsProblem::Network)?;
        let status = response.status().as_u16();
        let bytes = body_within(response, MAX_ANSWER_BYTES)
            .await
            .map_err(|e| match e {
                BodyError::Network => SkinsProblem::Network,
                BodyError::TooLarge => SkinsProblem::Server,
            })?;
        if status == 401 {
            return Err(SkinsProblem::SignedOut);
        }
        Ok((
            status,
            serde_json::from_slice(&bytes).unwrap_or(Value::Null),
        ))
    }

    /// What the account wears now.
    pub async fn mine<R: Runtime>(&self, app: &AppHandle<R>) -> Result<Wardrobe, SkinsProblem> {
        let token = self.token(app).await?;
        self.mine_with(&token).await
    }

    async fn mine_with(&self, token: &str) -> Result<Wardrobe, SkinsProblem> {
        wardrobe_of(
            self.call(token, reqwest::Method::GET, "/v1/me", Payload::None)
                .await?,
        )
    }

    /// Reads and checks a file, and keeps it for upload, as `skins_take` does with
    /// what the page fixed; the tests pick files from disk with it.
    #[cfg(test)]
    pub async fn pick(
        &self,
        kind: Kind,
        path: std::path::PathBuf,
    ) -> Result<PickedView, SkinsProblem> {
        let name = shown_name(&path);
        let imported = tauri::async_runtime::spawn_blocking(move || {
            let bytes = read_within(&path, IMPORT_MAX_BYTES)?;
            skins_import::import(kind, &bytes)
        })
        .await
        .map_err(|_| SkinsProblem::Unreadable)??;
        Ok(self.keep(kind, name, imported, None, Extra::default()))
    }

    /// Checks a file dropped on the page, by its name and bytes, and keeps
    /// it for upload as a picked one; one the editor made from a catalog
    /// entry names it, so the upload remembers both authors.
    pub async fn take(
        &self,
        kind: Kind,
        name: &str,
        bytes: Vec<u8>,
        based_on: Option<&str>,
    ) -> Result<PickedView, SkinsProblem> {
        if name.len() > DROPPED_NAME_BYTES || based_on.is_some_and(|id| !is_catalog_id(id)) {
            return Err(SkinsProblem::Invalid);
        }
        if !is_picture_name(name) {
            return Err(SkinsProblem::BadPng);
        }
        if bytes.len() > IMPORT_MAX_BYTES {
            return Err(SkinsProblem::TooLarge);
        }
        let name = dropped_name(name);
        let imported =
            tauri::async_runtime::spawn_blocking(move || skins_import::import(kind, &bytes))
                .await
                .map_err(|_| SkinsProblem::Unreadable)??;
        let based_on = based_on.map(str::to_owned);
        Ok(self.keep(
            kind,
            name,
            imported,
            None,
            Extra {
                based_on,
                recipe: None,
            },
        ))
    }

    /// The skin or cape another player wears, by nick, kept for upload as a
    /// picked one: the texture the service keeps, checked against its hash,
    /// with its owner's frame durations and, for a skin, arms.
    pub async fn by_nick(&self, kind: Kind, nick: &str) -> Result<PickedView, SkinsProblem> {
        if !is_nick(nick) {
            return Err(SkinsProblem::Invalid);
        }
        let request = self
            .http
            .get(format!("{}/v1/profile/{nick}", base()))
            .header(reqwest::header::ACCEPT, "application/json");
        let response = crate::connectivity::send(request)
            .await
            .map_err(|_| SkinsProblem::Network)?;
        let status = response.status().as_u16();
        if status == 404 {
            return Err(SkinsProblem::NotFound);
        }
        let bytes = body_within(response, MAX_PROFILE_BYTES)
            .await
            .map_err(|e| match e {
                BodyError::Network => SkinsProblem::Network,
                BodyError::TooLarge => SkinsProblem::Server,
            })?;
        if status != 200 {
            return Err(SkinsProblem::Server);
        }
        let value: Value = serde_json::from_slice(&bytes).map_err(|_| SkinsProblem::Server)?;
        let wardrobe = wardrobe_of(value)?;
        let worn = match kind {
            Kind::Skin => wardrobe.skin,
            Kind::Cape => wardrobe.cape,
        }
        .ok_or(SkinsProblem::NotFound)?;
        let png = self.texture_png(&worn.hash).await?;
        let mut imported =
            tauri::async_runtime::spawn_blocking(move || skins_import::import(kind, &png))
                .await
                .map_err(|_| SkinsProblem::Unreadable)??;
        // What the service keeps is a strip: its durations come with the profile.
        if imported.shape.frames != worn.frames {
            return Err(SkinsProblem::Server);
        }
        if worn.frames > 1 && worn.frame_ms.len() == worn.frames as usize {
            imported.frame_ms = worn.frame_ms;
        }
        let slim = (kind == Kind::Skin).then_some(worn.slim);
        Ok(self.keep(kind, nick.to_owned(), imported, slim, Extra::default()))
    }

    /// A skin drawn from a recipe here (skins_create.rs), kept for upload as
    /// a picked one with its arms.
    pub fn keep_drawn(
        &self,
        name: String,
        imported: Imported,
        slim: bool,
        recipe: crate::skins_create::OwnRecipe,
    ) -> PickedView {
        let recipe = Some(recipe);
        self.keep(
            Kind::Skin,
            name,
            imported,
            Some(slim),
            Extra {
                based_on: None,
                recipe,
            },
        )
    }

    /// A cape drawn from a recipe here (skins_create.rs), kept for upload as
    /// a picked cape with its recipe.
    pub fn keep_drawn_cape(
        &self,
        name: String,
        imported: Imported,
        recipe: crate::skins_create::OwnRecipe,
    ) -> PickedView {
        let recipe = Some(recipe);
        self.keep(
            Kind::Cape,
            name,
            imported,
            None,
            Extra {
                based_on: None,
                recipe,
            },
        )
    }

    /// Keeps a picked file with what came with it, in place of the one
    /// picked before, in one step.
    fn keep(
        &self,
        kind: Kind,
        name: String,
        imported: Imported,
        slim: Option<bool>,
        extra: Extra,
    ) -> PickedView {
        let Imported {
            png,
            shape,
            frame_ms,
            source,
            notes,
        } = imported;
        let view = PickedView {
            kind,
            name,
            width: shape.width,
            height: shape.height,
            frames: shape.frames,
            frame_ms: frame_ms.clone(),
            source,
            notes,
            bytes: png.len(),
            preview: data_url(&png),
            slim,
        };
        lock(&self.picked)[kind.slot()] = Some(Picked {
            made: self.picks.fetch_add(1, Ordering::Relaxed),
            bytes: png,
            shape,
            frame_ms,
            based_on: extra.based_on,
            recipe: extra.recipe,
        });
        view
    }

    /// Uploads what was picked for `kind`; it is forgotten once the service
    /// took it.
    pub async fn upload<R: Runtime>(
        &self,
        app: &AppHandle<R>,
        kind: Kind,
        slim: bool,
        frame_ms: Option<&[u32]>,
    ) -> Result<Wardrobe, SkinsProblem> {
        let token = self.token(app).await?;
        self.upload_with(&token, kind, slim, frame_ms).await
    }

    async fn upload_with(
        &self,
        token: &str,
        kind: Kind,
        slim: bool,
        frame_ms: Option<&[u32]>,
    ) -> Result<Wardrobe, SkinsProblem> {
        let _one = self.uploading[kind.slot()].lock().await;
        let upload = self.picked_upload(kind, slim, frame_ms)?;
        let answer = self
            .call(
                token,
                reqwest::Method::PUT,
                &format!("/v1/me/{}?{}", kind.as_str(), upload.query),
                Payload::Png(upload.bytes),
            )
            .await?;
        let wardrobe = wardrobe_of(answer)?;
        self.uploaded(kind, upload.made);
        self.worn_changed();
        self.keep_recipe(token, upload.recipe).await;
        Ok(wardrobe)
    }

    /// The PNG picked for `kind`, the query to upload it with and its recipe,
    /// all of the same pick.
    fn picked_upload(
        &self,
        kind: Kind,
        slim: bool,
        frame_ms: Option<&[u32]>,
    ) -> Result<Upload, SkinsProblem> {
        let (made, bytes, shape, own_ms, based_on, recipe) = {
            let picked = lock(&self.picked);
            let picked = picked[kind.slot()].as_ref().ok_or(SkinsProblem::Invalid)?;
            (
                picked.made,
                picked.bytes.clone(),
                picked.shape,
                picked.frame_ms.clone(),
                picked.based_on.clone(),
                picked.recipe.clone(),
            )
        };
        // No durations from the interface: the file's own, if it has them.
        let frame_ms = frame_ms.or((!own_ms.is_empty()).then_some(own_ms.as_slice()));
        let mut query = upload_query(kind, slim, shape.frames, frame_ms)?;
        // Twelve hex digits only (checked when it was taken).
        if let Some(id) = based_on.filter(|id| is_catalog_id(id)) {
            query.push_str("&based_on=");
            query.push_str(&id);
        }
        Ok(Upload {
            made,
            bytes,
            query,
            recipe,
        })
    }

    /// The pick `made` was uploaded: forgotten, unless another took its place
    /// in the meantime.
    fn uploaded(&self, kind: Kind, made: u64) {
        let mut picked = lock(&self.picked);
        if picked[kind.slot()].as_ref().is_some_and(|p| p.made == made) {
            picked[kind.slot()] = None;
        }
    }

    /// The account's wardrobe.
    pub async fn closet<R: Runtime>(&self, app: &AppHandle<R>) -> Result<Closet, SkinsProblem> {
        let token = self.token(app).await?;
        closet_of(
            self.call(
                &token,
                reqwest::Method::GET,
                "/v1/me/wardrobe",
                Payload::None,
            )
            .await?,
        )
    }

    /// Uploads what was picked for `kind` into the wardrobe without wearing
    /// it (an upload, counted like one); it is forgotten once kept.
    pub async fn keep_picked<R: Runtime>(
        &self,
        app: &AppHandle<R>,
        kind: Kind,
        slim: bool,
        frame_ms: Option<&[u32]>,
        name: &str,
    ) -> Result<Closet, SkinsProblem> {
        let token = self.token(app).await?;
        self.keep_picked_with(&token, kind, slim, frame_ms, name)
            .await
    }

    async fn keep_picked_with(
        &self,
        token: &str,
        kind: Kind,
        slim: bool,
        frame_ms: Option<&[u32]>,
        name: &str,
    ) -> Result<Closet, SkinsProblem> {
        let name = wardrobe_name(name).ok_or(SkinsProblem::BadName)?;
        let _one = self.uploading[kind.slot()].lock().await;
        let mut upload = self.picked_upload(kind, slim, frame_ms)?;
        if !name.is_empty() {
            upload.query.push_str("&name=");
            upload
                .query
                .extend(url::form_urlencoded::byte_serialize(name.as_bytes()));
        }
        let answer = self
            .call(
                token,
                reqwest::Method::POST,
                &format!("/v1/me/{}?{}", kind.as_str(), upload.query),
                Payload::Png(upload.bytes),
            )
            .await?;
        let closet = closet_of(answer)?;
        self.uploaded(kind, upload.made);
        // Kept with its recipe: the wardrobe as it is then shows "Similar".
        if self.keep_recipe(token, upload.recipe).await
            && let Ok(answer) = self
                .call(
                    token,
                    reqwest::Method::GET,
                    "/v1/me/wardrobe",
                    Payload::None,
                )
                .await
            && let Ok(fresh) = closet_of(answer)
        {
            return Ok(fresh);
        }
        Ok(closet)
    }

    /// Asks the service to keep the recipe with the skin just uploaded; it
    /// draws it again and keeps it only for that very picture. Whether it was
    /// kept; a failure costs the upload nothing.
    async fn keep_recipe(
        &self,
        token: &str,
        recipe: Option<crate::skins_create::OwnRecipe>,
    ) -> bool {
        let Some(recipe) = recipe.and_then(|r| serde_json::to_value(r).ok()) else {
            return false;
        };
        self.call(
            token,
            reqwest::Method::POST,
            "/v1/me/recipe",
            Payload::Json(recipe),
        )
        .await
        .is_ok_and(|answer| answer.get("kept") == Some(&Value::Bool(true)))
    }

    /// Changes the wardrobe; the wardrobe as it is then.
    pub async fn change<R: Runtime>(
        &self,
        app: &AppHandle<R>,
        change: &WardrobeChange,
    ) -> Result<Closet, SkinsProblem> {
        let (method, path, payload) = change_request(change)?;
        let token = self.token(app).await?;
        let closet = closet_of(self.call(&token, method, &path, payload).await?)?;
        if matches!(
            change,
            WardrobeChange::Wear { .. } | WardrobeChange::CatalogWear { .. }
        ) {
            self.worn_changed();
        }
        Ok(closet)
    }

    /// What the account wears changed: the nicks looked up for heads are
    /// asked again, so its own head (the rail's) shows the change at once.
    pub(crate) fn worn_changed(&self) {
        lock(&self.lookups).clear();
    }

    /// Takes the skin or cape off.
    pub async fn remove<R: Runtime>(
        &self,
        app: &AppHandle<R>,
        kind: Kind,
    ) -> Result<Wardrobe, SkinsProblem> {
        let token = self.token(app).await?;
        let wardrobe = wardrobe_of(
            self.call(
                &token,
                reqwest::Method::DELETE,
                &format!("/v1/me/{}", kind.as_str()),
                Payload::None,
            )
            .await?,
        )?;
        self.worn_changed();
        Ok(wardrobe)
    }

    /// Reports the skin or cape another player is seen in: reports by
    /// three players hold it for a moderator. `Gone` when they are seen in
    /// none of ours (or it is the account's own nick).
    pub async fn report<R: Runtime>(
        &self,
        app: &AppHandle<R>,
        kind: Kind,
        nick: &str,
    ) -> Result<(), SkinsProblem> {
        if !is_nick(nick) {
            return Err(SkinsProblem::Invalid);
        }
        let token = self.token(app).await?;
        self.call(
            &token,
            reqwest::Method::POST,
            "/v1/me/skin-reports",
            Payload::Json(serde_json::json!({ "nick": nick, "kind": kind.as_str() })),
        )
        .await
        .map(|_| ())
    }

    /// What the account sent to the catalog, after a change when one is
    /// asked: sending a wardrobe item or set, or taking one back.
    pub async fn catalog_mine<R: Runtime>(
        &self,
        app: &AppHandle<R>,
        change: Option<&CatalogMineChange>,
    ) -> Result<Vec<SentEntry>, SkinsProblem> {
        let (method, path, payload) = match change {
            None => (
                reqwest::Method::GET,
                "/v1/me/catalog".to_owned(),
                Payload::None,
            ),
            Some(change) => mine_change_request(change)?,
        };
        let token = self.token(app).await?;
        sent_list_of(self.call(&token, method, &path, payload).await?)
    }

    /// Reports a shown catalog entry of someone else's: `rights` or
    /// `picture`.
    pub async fn catalog_report<R: Runtime>(
        &self,
        app: &AppHandle<R>,
        id: &str,
        reason: &str,
    ) -> Result<(), SkinsProblem> {
        if !is_catalog_id(id) || !CATALOG_REPORT_REASONS.contains(&reason) {
            return Err(SkinsProblem::Invalid);
        }
        let token = self.token(app).await?;
        self.call(
            &token,
            reqwest::Method::POST,
            &format!("/v1/me/catalog/{id}/report"),
            Payload::Json(serde_json::json!({ "reason": reason })),
        )
        .await
        .map(|_| ())
    }

    /// A worn texture as a `data:` URL; it must be the PNG its hash names.
    pub async fn texture(&self, hash: &str) -> Result<String, SkinsProblem> {
        if !is_hash(hash) {
            return Err(SkinsProblem::Invalid);
        }
        {
            let mut cache = lock(&self.textures);
            if let Some(at) = cache.iter().position(|(h, _)| h == hash) {
                let entry = cache.remove(at).expect("found above");
                let url = entry.1.clone();
                cache.push_back(entry);
                return Ok(url);
            }
        }
        let url = data_url(&self.texture_png(hash).await?);
        let mut cache = lock(&self.textures);
        let mut chars: usize = cache.iter().map(|(_, u)| u.len()).sum();
        while !cache.is_empty()
            && (cache.len() >= TEXTURES_KEPT || chars + url.len() > TEXTURES_KEPT_CHARS)
        {
            chars -= cache.pop_front().map_or(0, |(_, u)| u.len());
        }
        cache.push_back((hash.to_owned(), url.clone()));
        Ok(url)
    }

    /// A page of the catalog: anyone may look, no account is needed.
    pub async fn catalog(&self, query: &CatalogQuery) -> Result<CatalogPage, SkinsProblem> {
        let path = catalog_path(query)?;
        let request = self
            .http
            .get(format!("{}{path}", base()))
            .header(reqwest::header::ACCEPT, "application/json");
        let response = crate::connectivity::send(request)
            .await
            .map_err(|_| SkinsProblem::Network)?;
        let status = response.status().as_u16();
        let bytes = body_within(response, MAX_ANSWER_BYTES)
            .await
            .map_err(|e| match e {
                BodyError::Network => SkinsProblem::Network,
                BodyError::TooLarge => SkinsProblem::Server,
            })?;
        let value: Value = serde_json::from_slice(&bytes).unwrap_or(Value::Null);
        if status != 200 {
            return Err(problem_of(status, &value));
        }
        catalog_page_of(value, query.kind)
    }

    /// The PNG a hash names, from the service; it must be that PNG.
    pub(crate) async fn texture_png(&self, hash: &str) -> Result<Vec<u8>, SkinsProblem> {
        if !is_hash(hash) {
            return Err(SkinsProblem::Server);
        }
        let request = picture_time(self.http.get(format!("{}/v1/textures/{hash}", base())));
        let response = crate::connectivity::send(request)
            .await
            .map_err(|_| SkinsProblem::Network)?;
        if response.status().as_u16() != 200 {
            return Err(SkinsProblem::Server);
        }
        let png = body_within(response, SKIN_MAX_BYTES)
            .await
            .map_err(|e| match e {
                BodyError::Network => SkinsProblem::Network,
                BodyError::TooLarge => SkinsProblem::Server,
            })?;
        check_worn(&png, hash)?;
        Ok(png)
    }

    /// The heads of these players, by nick as asked: a square PNG as a
    /// `data:` URL, or none for a nick nobody has, a player without a skin
    /// of ours, or a skin that could not be fetched now. A nick that cannot
    /// be one is never sent and has none.
    pub async fn heads(
        &self,
        nicks: &[String],
    ) -> Result<BTreeMap<String, Option<String>>, SkinsProblem> {
        if nicks.len() > MAX_HEAD_NICKS {
            return Err(SkinsProblem::Invalid);
        }
        let hashes = self.skins_of(nicks).await?;
        let mut wanted: Vec<String> = hashes.values().flatten().cloned().collect();
        wanted.sort();
        wanted.dedup();
        // Those kept go to the end of the queue: the new ones push out what
        // was not asked for the longest.
        let mut found: BTreeMap<String, String> = BTreeMap::new();
        let mut missing: Vec<String> = Vec::new();
        {
            let mut heads = lock(&self.heads);
            for hash in wanted {
                if let Some(at) = heads.iter().position(|(k, _)| *k == hash)
                    && let Some((hash, url)) = heads.remove(at)
                {
                    heads.push_back((hash.clone(), url.clone()));
                    found.insert(hash, url);
                } else {
                    missing.push(hash);
                }
            }
        }
        let made: Vec<(String, String)> = futures_util::stream::iter(missing)
            .map(|hash| async move {
                let png = self.texture_png(&hash).await.ok()?;
                let head = tauri::async_runtime::spawn_blocking(move || heads::head(&png))
                    .await
                    .ok()?
                    .ok()?;
                Some((hash, data_url(&head)))
            })
            .buffer_unordered(HEADS_AT_ONCE)
            .filter_map(std::future::ready)
            .collect()
            .await;
        {
            let mut heads = lock(&self.heads);
            for (hash, url) in &made {
                if heads.len() >= HEADS_KEPT {
                    heads.pop_front();
                }
                heads.push_back((hash.clone(), url.clone()));
            }
        }
        found.extend(made);
        Ok(hashes
            .into_iter()
            .map(|(nick, hash)| {
                let head = hash.and_then(|h| found.get(&h).cloned());
                (nick, head)
            })
            .collect())
    }

    /// The heads of the player's own Microsoft accounts, by profile ID: the
    /// skin Mojang serves for each, cut as `heads` cuts ours, or none for
    /// Mojang's default skin or one that cannot be had now (the interface
    /// draws the default). Kept ten minutes; IDs that cannot be one are
    /// never sent.
    pub async fn microsoft_heads(&self, ids: &[String]) -> BTreeMap<String, Option<String>> {
        let now = Instant::now();
        let mut out = BTreeMap::new();
        let mut ask = Vec::new();
        {
            let kept = lock(&self.microsoft);
            for id in ids.iter().take(MAX_MICROSOFT) {
                if !mojang::is_profile_id(id) || out.contains_key(id) || ask.contains(id) {
                    continue;
                }
                match kept.get(id) {
                    Some((at, head)) if now.duration_since(*at) < MICROSOFT_HOLDS => {
                        out.insert(id.clone(), head.clone());
                    }
                    _ => ask.push(id.clone()),
                }
            }
        }
        let found: Vec<(String, Option<Option<String>>)> = futures_util::stream::iter(ask)
            .map(|id| async move {
                let head = self.microsoft_head(&id).await;
                (id, head)
            })
            .buffer_unordered(HEADS_AT_ONCE)
            .collect()
            .await;
        let mut kept = lock(&self.microsoft);
        kept.retain(|_, (at, _)| now.duration_since(*at) < MICROSOFT_HOLDS);
        for (id, head) in found {
            // Mojang not reached now: asked again next time.
            if let Some(head) = &head {
                kept.insert(id.clone(), (now, head.clone()));
            }
            out.insert(id, head.flatten());
        }
        out
    }

    /// One Microsoft account's head: `None` when Mojang could not be asked
    /// now, `Some(None)` for its default skin or an answer that is not a
    /// skin's.
    async fn microsoft_head(&self, id: &str) -> Option<Option<String>> {
        let (status, body) = self
            .mojang_get(
                &format!("{}/session/minecraft/profile/{id}", mojang::SESSION),
                mojang::MAX_SESSION_BYTES,
            )
            .await?;
        match status {
            200 => {}
            // No such profile any more.
            204 | 404 => return Some(None),
            _ => return None,
        }
        let Some(mojang::Wears::Skin(texture)) = mojang::wears(id, &body) else {
            return Some(None);
        };
        let key = format!("mojang:{texture}");
        if let Some((_, head)) = lock(&self.heads).iter().find(|(k, _)| *k == key) {
            return Some(Some(head.clone()));
        }
        let (status, png) = self
            .mojang_get(
                &format!("{}/texture/{texture}", mojang::TEXTURES),
                mojang::MAX_SKIN_BYTES,
            )
            .await?;
        if status != 200 {
            return None;
        }
        if !png.starts_with(PNG_SIGNATURE) {
            return Some(None);
        }
        let Ok(head) = tauri::async_runtime::spawn_blocking(move || heads::head(&png))
            .await
            .ok()?
        else {
            return Some(None);
        };
        let url = data_url(&head);
        let mut heads = lock(&self.heads);
        if heads.len() >= HEADS_KEPT {
            heads.pop_front();
        }
        heads.push_back((key, url.clone()));
        Some(Some(url))
    }

    /// Forgets a Microsoft account's head, after its skin changed.
    pub(crate) fn forget_microsoft_head(&self, id: &str) {
        lock(&self.microsoft).remove(id);
    }

    /// The picked skin's PNG, for Minecraft: none while no skin is picked.
    pub(crate) fn picked_skin(&self) -> Option<Vec<u8>> {
        lock(&self.picked)[Kind::Skin.slot()]
            .as_ref()
            .map(|p| p.bytes.clone())
    }

    /// A texture's PNG at textures.minecraft.net, by its id of 1 to
    /// 64 hex digits; none when it cannot be had now or is not a PNG.
    pub(crate) async fn mojang_texture(&self, id: &str) -> Option<Vec<u8>> {
        if !(1..=64).contains(&id.len()) || !id.bytes().all(|b| b.is_ascii_hexdigit()) {
            return None;
        }
        let (status, png) = self
            .mojang_get(
                &format!("{}/texture/{id}", mojang::TEXTURES),
                mojang::MAX_SKIN_BYTES,
            )
            .await?;
        (status == 200 && png.starts_with(PNG_SIGNATURE)).then_some(png)
    }

    /// A GET of Mojang's: the status and body (up to `max` bytes), or none
    /// without an answer. Only the hosts of `MojangSkins` are asked.
    async fn mojang_get(&self, url: &str, max: usize) -> Got {
        match &self.mojang {
            MojangHttp::Public(client) => {
                let url = url::Url::parse(url).ok()?;
                let (status, _, body) =
                    client.get_bounded(client.get(&url).ok()?, max).await.ok()?;
                Some((status.as_u16(), body))
            }
            #[cfg(test)]
            MojangHttp::Canned(answer) => answer(url).filter(|(_, body)| body.len() <= max),
        }
    }

    /// The hash of the skin each nick wears, from lookups of the last minute
    /// or from the service, 50 nicks a request.
    async fn skins_of(
        &self,
        nicks: &[String],
    ) -> Result<BTreeMap<String, Option<String>>, SkinsProblem> {
        let now = Instant::now();
        let mut out = BTreeMap::new();
        let mut ask: Vec<&str> = Vec::new();
        {
            let lookups = lock(&self.lookups);
            for nick in nicks {
                if out.contains_key(nick) {
                    continue;
                }
                if !is_nick(nick) {
                    out.insert(nick.clone(), None);
                    continue;
                }
                match lookups.get(&nick.to_ascii_lowercase()) {
                    Some((at, hash)) if now.duration_since(*at) < LOOKUP_HOLDS => {
                        out.insert(nick.clone(), hash.clone());
                    }
                    _ if !ask.iter().any(|n| n.eq_ignore_ascii_case(nick)) => ask.push(nick),
                    _ => {}
                }
            }
        }
        for batch in ask.chunks(PROFILES_AT_ONCE) {
            let request = self
                .http
                .post(format!("{}/v1/profiles", base()))
                .header(reqwest::header::ACCEPT, "application/json")
                .json(&serde_json::json!({ "nicks": batch }));
            let response = crate::connectivity::send(request)
                .await
                .map_err(|_| SkinsProblem::Network)?;
            let status = response.status().as_u16();
            let bytes = body_within(response, MAX_PROFILES_BYTES)
                .await
                .map_err(|e| match e {
                    BodyError::Network => SkinsProblem::Network,
                    BodyError::TooLarge => SkinsProblem::Server,
                })?;
            if status == 429 {
                return Err(SkinsProblem::RateLimited);
            }
            if status != 200 {
                return Err(SkinsProblem::Server);
            }
            let value: Value = serde_json::from_slice(&bytes).map_err(|_| SkinsProblem::Server)?;
            let profiles = value["profiles"].as_object().ok_or(SkinsProblem::Server)?;
            let mut lookups = lock(&self.lookups);
            if lookups.len() + batch.len() > LOOKUPS_KEPT {
                lookups.retain(|_, (at, _)| now.duration_since(*at) < LOOKUP_HOLDS);
                if lookups.len() + batch.len() > LOOKUPS_KEPT {
                    lookups.clear();
                }
            }
            for &nick in batch {
                // A profile that breaks the rules is no skin.
                let hash = profiles
                    .get(nick)
                    .filter(|p| !p.is_null())
                    .and_then(|p| wardrobe_of(p.clone()).ok())
                    .and_then(|w| w.skin)
                    .map(|s| s.hash);
                lookups.insert(nick.to_ascii_lowercase(), (now, hash.clone()));
                out.insert(nick.to_owned(), hash);
            }
        }
        // Asked twice in other cases: both get the answer.
        for nick in nicks {
            if !out.contains_key(nick) {
                let hash = lock(&self.lookups)
                    .get(&nick.to_ascii_lowercase())
                    .and_then(|(_, h)| h.clone());
                out.insert(nick.clone(), hash);
            }
        }
        Ok(out)
    }
}

// --- The catalog: the shown skins and capes of every player and import ---

/// The catalog's styles, as the service and the site name them.
pub const CATALOG_CATEGORIES: [&str; 13] = [
    "animals", "warriors", "mages", "mobs", "fantasy", "simple", "holidays", "girls", "anime",
    "hoodies", "robots", "military", "cats",
];
/// The longest search the service takes, in characters.
pub const CATALOG_QUERY_CHARS: usize = 64;
/// The last page the service gives.
pub const CATALOG_MAX_PAGE: u32 = 500;
/// Entries in one of the service's pages, at most.
const CATALOG_PAGE: usize = 48;
/// The longest catalog title, author or credit the interface is given.
const CATALOG_TEXT_CHARS: usize = 80;

/// What the catalog is asked for.
#[derive(Debug, Clone, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct CatalogQuery {
    pub kind: Kind,
    #[serde(default)]
    pub category: Option<String>,
    #[serde(default)]
    pub query: String,
    #[serde(default)]
    pub page: u32,
    /// The interface's language: an imported one comes titled in it.
    #[serde(default)]
    pub lang: Option<String>,
}

/// One skin or cape of the catalog, as the interface shows it.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct CatalogEntry {
    pub id: String,
    pub kind: Kind,
    pub category: String,
    /// A player's title, or an imported one's in the asked language (else
    /// the source language), from its description.
    pub title: String,
    /// The player who sent it, when they asked to be named.
    pub author: Option<String>,
    /// An imported one's author, as its source names them.
    pub credit: Option<String>,
    /// An imported one's licence (`CC-BY-SA-3.0`, …).
    pub license: Option<String>,
    pub texture: Worn,
    /// A remix's base, with its authors: both are named.
    pub based_on: Option<BasedOn>,
}

/// A page of the catalog.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct CatalogPage {
    pub entries: Vec<CatalogEntry>,
    pub total: u32,
    pub more: bool,
}

#[derive(Deserialize)]
struct CatalogEntryAnswer {
    id: String,
    kind: Kind,
    category: String,
    title: String,
    #[serde(default)]
    author: Option<String>,
    #[serde(default)]
    credit: Option<String>,
    #[serde(default)]
    license: Option<String>,
    #[serde(default)]
    skin: Option<TextureAnswer>,
    #[serde(default)]
    cape: Option<TextureAnswer>,
    #[serde(default, rename = "basedOn")]
    based_on: Option<Value>,
}

#[derive(Deserialize)]
struct CatalogAnswer {
    entries: Vec<Value>,
    total: u64,
    more: bool,
}

/// A text from the catalog fit to show: plain, not empty, within bounds. The
/// joiners (U+200C, U+200D) are part of how some languages are spelled.
fn catalog_text(text: &str) -> Option<String> {
    let text = text.trim();
    (!text.is_empty()
        && text.chars().count() <= CATALOG_TEXT_CHARS
        && text.chars().all(|c| {
            matches!(c, '\u{200C}' | '\u{200D}') || (!c.is_control() && !is_hidden_mark(c))
        }))
    .then(|| text.to_owned())
}

/// A credit from the catalog: a blank one (the service gives `""` for what it made
/// itself, such as the generator's) is none; any other must be fit to show.
/// `None` when it is not fit, `Some(None)` when there is none.
fn credit_of(credit: Option<String>) -> Option<Option<String>> {
    match credit {
        Some(c) if c.trim().is_empty() => Some(None),
        Some(c) => catalog_text(&c).map(Some),
        None => Some(None),
    }
}

/// One entry of the service's page, checked; none when anything in it is off.
fn catalog_entry_of(value: Value, kind: Kind) -> Option<CatalogEntry> {
    let e: CatalogEntryAnswer = serde_json::from_value(value).ok()?;
    if !is_catalog_id(&e.id) || e.kind != kind || !CATALOG_CATEGORIES.contains(&e.category.as_str())
    {
        return None;
    }
    let picture = match kind {
        Kind::Skin => e.skin?,
        Kind::Cape => e.cape?,
    };
    let license = match e.license {
        Some(l) => Some(catalog_license(l)?),
        None => None,
    };
    // A remix of itself is none.
    let based_on = based_on_of(e.based_on).filter(|b| b.id != e.id);
    Some(CatalogEntry {
        id: e.id,
        kind,
        category: e.category,
        title: catalog_text(&e.title)?,
        author: match e.author {
            Some(a) => Some(is_nick(&a).then_some(a)?),
            None => None,
        },
        credit: credit_of(e.credit)?,
        license,
        texture: worn_of(kind, picture).ok()?,
        based_on,
    })
}

/// The service's page, checked: an entry that breaks the rules is left out.
fn catalog_page_of(value: Value, kind: Kind) -> Result<CatalogPage, SkinsProblem> {
    let answer: CatalogAnswer = serde_json::from_value(value).map_err(|_| SkinsProblem::Server)?;
    if answer.entries.len() > CATALOG_PAGE {
        return Err(SkinsProblem::Server);
    }
    Ok(CatalogPage {
        entries: answer
            .entries
            .into_iter()
            .filter_map(|e| catalog_entry_of(e, kind))
            .collect(),
        total: u32::try_from(answer.total)
            .unwrap_or(u32::MAX)
            .min(1_000_000),
        more: answer.more,
    })
}

/// A search as the service takes it; none when it is not one.
pub fn catalog_query(text: &str) -> Option<String> {
    let text = text.trim();
    (text.chars().count() <= CATALOG_QUERY_CHARS
        && text.split_whitespace().count() <= 8
        && text.chars().all(|c| !c.is_control() && !is_hidden_mark(c)))
    .then(|| text.to_owned())
}

/// The licence a player gives what they send.
pub const CATALOG_LICENSE: &str = "CC-BY-SA-4.0";
/// Why a catalog entry may be reported.
pub const CATALOG_REPORT_REASONS: [&str; 2] = ["rights", "picture"];
/// What the account sent, at most (the service keeps fewer).
const SENT_MAX: usize = 200;

/// A change to what the account sent to the catalog.
#[derive(Debug, Clone, PartialEq, Eq, Deserialize)]
#[serde(tag = "action", rename_all = "camelCase", deny_unknown_fields)]
pub enum CatalogMineChange {
    /// Sends a wardrobe item or set to the moderators, under the licence.
    #[serde(rename_all = "camelCase")]
    Send {
        /// `item` or `set`.
        from: String,
        id: String,
        title: String,
        category: String,
        by_nick: bool,
        license: String,
    },
    /// Takes one back.
    Withdraw { id: String },
}

/// The request a change makes, for checked words only.
fn mine_change_request(
    change: &CatalogMineChange,
) -> Result<(reqwest::Method, String, Payload), SkinsProblem> {
    match change {
        CatalogMineChange::Send {
            from,
            id,
            title,
            category,
            by_nick,
            license,
        } => {
            let title = wardrobe_name(title)
                .filter(|t| !t.is_empty())
                .ok_or(SkinsProblem::BadName)?;
            if !matches!(from.as_str(), "item" | "set")
                || !is_wardrobe_id(id)
                || !CATALOG_CATEGORIES.contains(&category.as_str())
                || license != CATALOG_LICENSE
            {
                return Err(SkinsProblem::Invalid);
            }
            Ok((
                reqwest::Method::POST,
                "/v1/me/catalog".to_owned(),
                Payload::Json(serde_json::json!({
                    "from": from,
                    "id": id,
                    "title": title,
                    "category": category,
                    "byNick": by_nick,
                    "license": license,
                })),
            ))
        }
        CatalogMineChange::Withdraw { id } => {
            if !is_catalog_id(id) {
                return Err(SkinsProblem::Invalid);
            }
            Ok((
                reqwest::Method::DELETE,
                format!("/v1/me/catalog/{id}"),
                Payload::None,
            ))
        }
    }
}

/// One thing the account sent, and where it stands.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct SentEntry {
    pub id: String,
    /// `skin`, `cape` or `set`.
    pub kind: String,
    pub title: String,
    pub category: String,
    pub by_nick: bool,
    pub license: Option<String>,
    /// `waiting`, `shown`, `refused` or `removed`.
    pub state: String,
    pub created: i64,
    pub skin: Option<Worn>,
    pub cape: Option<Worn>,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct SentAnswer {
    id: String,
    kind: String,
    title: String,
    category: String,
    by_nick: bool,
    #[serde(default)]
    license: Option<String>,
    state: String,
    created: i64,
    #[serde(default)]
    skin: Option<TextureAnswer>,
    #[serde(default)]
    cape: Option<TextureAnswer>,
}

/// One sent thing, checked; none when anything in it is off.
fn sent_entry_of(value: Value) -> Option<SentEntry> {
    let e: SentAnswer = serde_json::from_value(value).ok()?;
    if !is_catalog_id(&e.id)
        || !matches!(e.kind.as_str(), "skin" | "cape" | "set")
        || !CATALOG_CATEGORIES.contains(&e.category.as_str())
        || !matches!(
            e.state.as_str(),
            "waiting" | "shown" | "refused" | "removed"
        )
        || e.license.as_deref().is_some_and(|l| l != CATALOG_LICENSE)
    {
        return None;
    }
    let skin = match e.skin {
        Some(t) => Some(worn_of(Kind::Skin, t).ok()?),
        None => None,
    };
    let cape = match e.cape {
        Some(t) => Some(worn_of(Kind::Cape, t).ok()?),
        None => None,
    };
    let fits = match e.kind.as_str() {
        "skin" => skin.is_some() && cape.is_none(),
        "cape" => cape.is_some() && skin.is_none(),
        _ => skin.is_some() && cape.is_some(),
    };
    fits.then_some(SentEntry {
        id: e.id,
        kind: e.kind,
        title: catalog_text(&e.title)?,
        category: e.category,
        by_nick: e.by_nick,
        license: e.license,
        state: e.state,
        created: e.created,
        skin,
        cape,
    })
}

/// The service's list of what the account sent, checked entry by entry.
fn sent_list_of(value: Value) -> Result<Vec<SentEntry>, SkinsProblem> {
    let list = value["catalog"].as_array().ok_or(SkinsProblem::Server)?;
    if list.len() > SENT_MAX {
        return Err(SkinsProblem::Server);
    }
    Ok(list.iter().cloned().filter_map(sent_entry_of).collect())
}

/// The address of a page of the catalog, for a checked query only.
fn catalog_path(query: &CatalogQuery) -> Result<String, SkinsProblem> {
    let search = catalog_query(&query.query).ok_or(SkinsProblem::Invalid)?;
    if query.page > CATALOG_MAX_PAGE
        || query
            .category
            .as_deref()
            .is_some_and(|c| !CATALOG_CATEGORIES.contains(&c))
    {
        return Err(SkinsProblem::Invalid);
    }
    let mut url = url::Url::parse("http://x/v1/catalog").map_err(|_| SkinsProblem::Invalid)?;
    {
        let mut pairs = url.query_pairs_mut();
        pairs.append_pair("kind", query.kind.as_str());
        if let Some(category) = &query.category {
            pairs.append_pair("category", category);
        }
        if !search.is_empty() {
            pairs.append_pair("q", &search);
        }
        if query.page > 0 {
            pairs.append_pair("page", &query.page.to_string());
        }
        let lang = crate::i18n::tag(query.lang.as_deref().unwrap_or("en"));
        if lang != "en" {
            pairs.append_pair("lang", lang);
        }
    }
    Ok(format!("/v1/catalog?{}", url.query().unwrap_or_default()))
}

/// PNGs the encoder does not write, for tests: interlaced ones, and headers
/// that claim another size.
#[cfg(test)]
pub(crate) mod test_png {
    use std::io::Write as _;

    fn crc(bytes: &[u8]) -> u32 {
        let mut crc = !0u32;
        for &b in bytes {
            crc ^= u32::from(b);
            for _ in 0..8 {
                crc = if crc & 1 == 1 {
                    (crc >> 1) ^ 0xEDB8_8320
                } else {
                    crc >> 1
                };
            }
        }
        !crc
    }

    fn chunk(out: &mut Vec<u8>, kind: &[u8; 4], data: &[u8]) {
        out.extend_from_slice(&u32::try_from(data.len()).unwrap().to_be_bytes());
        let start = out.len();
        out.extend_from_slice(kind);
        out.extend_from_slice(data);
        let sum = crc(&out[start..]);
        out.extend_from_slice(&sum.to_be_bytes());
    }

    fn header(width: u32, height: u32, interlace: u8) -> Vec<u8> {
        let mut ihdr = Vec::new();
        ihdr.extend_from_slice(&width.to_be_bytes());
        ihdr.extend_from_slice(&height.to_be_bytes());
        ihdr.extend_from_slice(&[8, 6, 0, 0, interlace]);
        ihdr
    }

    /// RGBA pixels as an Adam7 interlaced PNG.
    pub fn interlaced(width: u32, height: u32, rgba: &[u8]) -> Vec<u8> {
        const PASSES: [(u32, u32, u32, u32); 7] = [
            (0, 0, 8, 8),
            (4, 0, 8, 8),
            (0, 4, 4, 8),
            (2, 0, 4, 4),
            (0, 2, 2, 4),
            (1, 0, 2, 2),
            (0, 1, 1, 2),
        ];
        let mut raw = Vec::new();
        for (x0, y0, dx, dy) in PASSES {
            if x0 >= width || y0 >= height {
                continue;
            }
            for y in (y0..height).step_by(dy as usize) {
                raw.push(0);
                for x in (x0..width).step_by(dx as usize) {
                    let at = ((y * width + x) * 4) as usize;
                    raw.extend_from_slice(&rgba[at..at + 4]);
                }
            }
        }
        let mut z = flate2::write::ZlibEncoder::new(Vec::new(), flate2::Compression::fast());
        z.write_all(&raw).unwrap();
        let mut out = super::PNG_SIGNATURE.to_vec();
        chunk(&mut out, b"IHDR", &header(width, height, 1));
        chunk(&mut out, b"IDAT", &z.finish().unwrap());
        chunk(&mut out, b"IEND", &[]);
        out
    }

    /// A small PNG whose header claims `width`×`height`, with a sound CRC.
    pub fn claiming(width: u32, height: u32) -> Vec<u8> {
        let mut z = flate2::write::ZlibEncoder::new(Vec::new(), flate2::Compression::fast());
        z.write_all(&[0; 64]).unwrap();
        let mut out = super::PNG_SIGNATURE.to_vec();
        chunk(&mut out, b"IHDR", &header(width, height, 0));
        chunk(&mut out, b"IDAT", &z.finish().unwrap());
        chunk(&mut out, b"IEND", &[]);
        out
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    thread_local! {
        /// A local skins server for one test thread (others keep the real
        /// address).
        pub static LOCAL_SERVER: std::cell::Cell<Option<&'static str>> =
            const { std::cell::Cell::new(None) };
    }

    /// A PNG of this size, RGBA, every pixel the same.
    fn png_of(width: u32, height: u32) -> Vec<u8> {
        let mut out = Vec::new();
        let mut encoder = png::Encoder::new(&mut out, width, height);
        encoder.set_color(png::ColorType::Rgba);
        encoder.set_depth(png::BitDepth::Eight);
        let mut writer = encoder.write_header().unwrap();
        writer
            .write_image_data(&vec![120; (width * height * 4) as usize])
            .unwrap();
        writer.finish().unwrap();
        out
    }

    #[test]
    fn a_texture_has_longer_than_a_small_answer() {
        let http = crate::launcher_account::our_client("test", "http://127.0.0.1").unwrap();
        let time = |r: reqwest::RequestBuilder| r.build().unwrap().timeout().copied();
        assert_eq!(time(http.get("http://127.0.0.1/v1/me")), None);
        assert_eq!(
            time(picture_time(http.get("http://127.0.0.1/v1/textures/x"))),
            Some(PICTURE_DEADLINE)
        );
    }

    /// Only the header of a PNG claiming this size (no image data).
    fn header_only(width: u32, height: u32) -> Vec<u8> {
        let mut out = PNG_SIGNATURE.to_vec();
        out.extend_from_slice(&[0, 0, 0, 13]);
        out.extend_from_slice(b"IHDR");
        out.extend_from_slice(&width.to_be_bytes());
        out.extend_from_slice(&height.to_be_bytes());
        out.extend_from_slice(&[8, 6, 0, 0, 0]);
        out.extend_from_slice(&[0, 0, 0, 0]);
        out
    }

    #[test]
    fn good_skins_standard_hd_and_strips() {
        for (w, h, frames) in [
            (64, 64, 1),
            (64, 32, 1),
            (128, 64, 1),
            (256, 128, 1),
            (512, 256, 1),
            (128, 128, 1),
            (256, 256, 1),
            (512, 512, 1),
            (64, 64 * 4, 4),
            (64, 64 * 32, 32),
            (128, 128 * 8, 8),
        ] {
            assert_eq!(
                check(Kind::Skin, &png_of(w, h)),
                Ok(Shape {
                    width: w,
                    height: h,
                    frames
                }),
                "{w}×{h}"
            );
        }
    }

    #[test]
    fn good_capes_standard_hd_and_strips() {
        for (w, h, frames) in [
            (64, 32, 1),
            (128, 64, 1),
            (512, 256, 1),
            (64, 64, 2),
            (64, 32 * 32, 32),
        ] {
            assert_eq!(
                check(Kind::Cape, &png_of(w, h)).map(|s| s.frames),
                Ok(frames),
                "{w}×{h}"
            );
        }
    }

    #[test]
    fn bad_sizes_are_refused_before_decoding() {
        for (w, h) in [
            (65, 65),
            (64, 48),
            (64, 100),
            (64, 96),
            (32, 32),
            (1024, 1024),
            (128, 32),
            (512, 128),
            (0, 0),
            (64, 0),
            (30_000, 30_000),
            (u32::MAX, u32::MAX),
        ] {
            assert_eq!(
                check(Kind::Skin, &header_only(w, h)),
                Err(SkinsProblem::BadSize),
                "{w}×{h}"
            );
        }
        assert_eq!(
            check(Kind::Skin, &header_only(64, 64 * 33)),
            Err(SkinsProblem::BadFrames)
        );
        assert_eq!(
            check(Kind::Cape, &header_only(64, 32 * 33)),
            Err(SkinsProblem::BadFrames)
        );
        assert_eq!(
            check(Kind::Cape, &header_only(64, 48)),
            Err(SkinsProblem::BadSize)
        );
        // A skin's shape is not a cape's, past the one both share.
        assert_eq!(frames_of(Kind::Cape, 64, 96), Ok(3));
        assert_eq!(frames_of(Kind::Skin, 64, 96), Err(SkinsProblem::BadSize));
        assert_eq!(frames_of(Kind::Skin, 512, 512 * 32), Ok(32));
        // The old layout alone: two of them stacked are one square frame.
        assert_eq!(frames_of(Kind::Skin, 512, 256), Ok(1));
        assert_eq!(
            frames_of(Kind::Skin, 512, 256 * 3),
            Err(SkinsProblem::BadSize)
        );
    }

    #[test]
    fn junk_is_not_a_png() {
        for junk in [
            Vec::new(),
            b"hello".to_vec(),
            b"GIF89a\x01\x00\x01\x00".to_vec(),
            b"<svg onload=alert(1)>".to_vec(),
            PNG_SIGNATURE.to_vec(),
            vec![0u8; 4096],
            vec![0xff; 100],
        ] {
            assert_eq!(check(Kind::Skin, &junk), Err(SkinsProblem::BadPng));
        }
        // A sound signature, then something other than IHDR.
        let mut other = header_only(64, 64);
        other[12..16].copy_from_slice(b"tEXt");
        assert_eq!(check(Kind::Skin, &other), Err(SkinsProblem::BadPng));
        // An IHDR with fields no PNG has.
        for (at, value) in [(24, 7), (25, 5), (26, 1), (27, 1), (28, 2)] {
            let mut bad = header_only(64, 64);
            bad[at] = value;
            assert_eq!(check(Kind::Skin, &bad), Err(SkinsProblem::BadPng), "{at}");
        }
    }

    #[test]
    fn a_cut_off_or_damaged_png_is_caught_here() {
        let good = png_of(64, 64);
        for len in [33, 40, good.len() / 2, good.len() - 12] {
            assert_eq!(
                check(Kind::Skin, &good[..len]),
                Err(SkinsProblem::BadPng),
                "{len}"
            );
        }
        // The header alone: a size we take, no image.
        assert_eq!(
            check(Kind::Skin, &header_only(64, 64)),
            Err(SkinsProblem::BadPng)
        );
        // A header that lies about the size the image data has.
        let mut lying = good.clone();
        lying[16..20].copy_from_slice(&128u32.to_be_bytes());
        lying[20..24].copy_from_slice(&128u32.to_be_bytes());
        assert_eq!(check(Kind::Skin, &lying), Err(SkinsProblem::BadPng));
    }

    #[test]
    fn heavy_files_are_refused() {
        let mut heavy = png_of(64, 64);
        heavy.resize(SKIN_MAX_BYTES + 1, 0);
        assert_eq!(check(Kind::Skin, &heavy), Err(SkinsProblem::TooLarge));
        heavy.truncate(CAPE_MAX_BYTES + 1);
        assert_eq!(check(Kind::Cape, &heavy), Err(SkinsProblem::TooLarge));

        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("big.png");
        std::fs::write(&path, vec![0u8; SKIN_MAX_BYTES + 1]).unwrap();
        assert_eq!(
            read_within(&path, SKIN_MAX_BYTES),
            Err(SkinsProblem::TooLarge)
        );
        std::fs::write(&path, png_of(64, 64)).unwrap();
        assert_eq!(read_within(&path, SKIN_MAX_BYTES), Ok(png_of(64, 64)));
        assert_eq!(
            read_within(dir.path(), SKIN_MAX_BYTES),
            Err(SkinsProblem::Unreadable)
        );
        assert_eq!(
            read_within(&dir.path().join("missing.png"), SKIN_MAX_BYTES),
            Err(SkinsProblem::Unreadable)
        );
    }

    #[test]
    fn queries_carry_only_numbers_and_the_model() {
        assert_eq!(
            upload_query(Kind::Skin, false, 1, None),
            Ok("model=default&frames=1".into())
        );
        assert_eq!(
            upload_query(Kind::Skin, true, 1, Some(&[300])),
            Ok("model=slim&frames=1".into()),
            "one frame has no duration"
        );
        assert_eq!(
            upload_query(Kind::Skin, true, 4, Some(&[120])),
            Ok("model=slim&frames=4&frame_ms=120".into())
        );
        assert_eq!(
            upload_query(Kind::Cape, true, 3, Some(&[50, 10_000, 200])),
            Ok("frames=3&frame_ms=50,10000,200".into()),
            "a cape has no model"
        );
        assert_eq!(
            upload_query(Kind::Cape, false, 2, None),
            Ok("frames=2".into())
        );
        for (frames, list) in [
            (4, vec![49]),
            (4, vec![10_001]),
            (4, vec![0]),
            (4, vec![u32::MAX]),
            (4, vec![]),
            (4, vec![100, 100]),
            (2, vec![100; 33]),
        ] {
            assert_eq!(
                upload_query(Kind::Skin, false, frames, Some(&list)),
                Err(SkinsProblem::BadFrameMs),
                "{list:?}"
            );
        }
        for frames in [0, 33, u32::MAX] {
            assert_eq!(
                upload_query(Kind::Skin, false, frames, None),
                Err(SkinsProblem::BadFrames)
            );
        }
    }

    #[test]
    fn refusals_become_problems() {
        let body = |e: &str| json!({ "error": e });
        assert_eq!(
            problem_of(401, &body("unauthorized")),
            SkinsProblem::SignedOut
        );
        assert_eq!(
            problem_of(429, &body("rate_limited")),
            SkinsProblem::RateLimited
        );
        assert_eq!(problem_of(403, &body("banned")), SkinsProblem::Banned);
        assert_eq!(
            problem_of(403, &body("uploads_blocked")),
            SkinsProblem::UploadsBlocked
        );
        assert_eq!(problem_of(400, &body("bad_png")), SkinsProblem::BadPng);
        assert_eq!(problem_of(400, &body("bad_size")), SkinsProblem::BadSize);
        assert_eq!(
            problem_of(400, &body("bad_frames")),
            SkinsProblem::BadFrames
        );
        assert_eq!(
            problem_of(400, &body("bad_frame_ms")),
            SkinsProblem::BadFrameMs
        );
        assert_eq!(problem_of(400, &body("bad_model")), SkinsProblem::BadModel);
        assert_eq!(problem_of(413, &body("too_large")), SkinsProblem::TooLarge);
        // nginx refusing the body says it in HTML.
        assert_eq!(problem_of(413, &Value::Null), SkinsProblem::TooLarge);
        assert_eq!(problem_of(400, &body("bad_query")), SkinsProblem::Invalid);
        assert_eq!(problem_of(503, &body("unavailable")), SkinsProblem::Server);
        assert_eq!(problem_of(500, &Value::Null), SkinsProblem::Server);
        assert_eq!(problem_of(502, &body("<b>x</b>")), SkinsProblem::Server);
    }

    #[test]
    fn answers_are_checked_before_they_are_shown() {
        let hash = "a".repeat(64);
        let wardrobe = wardrobe_of(json!({
            "nick": "Steve",
            "skin": { "hash": hash, "model": "slim", "width": 64, "height": 256,
                      "frames": 4, "frame_ms": [100, 200, 300, 400], "url": "https://x" },
            "cape": null,
        }))
        .unwrap();
        let skin = wardrobe.skin.unwrap();
        assert!(skin.slim);
        assert_eq!(skin.frames, 4);
        assert_eq!(skin.frame_ms, [100, 200, 300, 400]);
        assert!(wardrobe.cape.is_none());
        // A cape is never slim, whatever the answer says.
        let cape = wardrobe_of(json!({
            "skin": null,
            "cape": { "hash": hash, "model": "slim", "width": 64, "height": 32, "frames": 1 },
        }))
        .unwrap()
        .cape
        .unwrap();
        assert!(!cape.slim);
        assert_eq!(
            wardrobe_of(json!({ "nick": "x", "skin": null, "cape": null })),
            Ok(Wardrobe::default())
        );
        for bad in [
            json!({ "skin": { "hash": "../../etc/passwd", "width": 64, "height": 64, "frames": 1 } }),
            json!({ "skin": { "hash": hash.to_uppercase(), "width": 64, "height": 64, "frames": 1 } }),
            json!({ "skin": { "hash": hash, "width": 64, "height": 64, "frames": 2 } }),
            json!({ "skin": { "hash": hash, "width": 4096, "height": 4096, "frames": 1 } }),
            json!({ "skin": { "hash": hash, "width": 64, "height": 128, "frames": 2,
                              "frame_ms": vec![100; 40] } }),
            json!({ "skin": "x" }),
            json!("<html>"),
            Value::Null,
        ] {
            assert_eq!(wardrobe_of(bad.clone()), Err(SkinsProblem::Server), "{bad}");
        }
    }

    #[test]
    fn names_are_plain_and_short() {
        assert_eq!(shown_name(Path::new("/x/my skin.png")), "my skin.png");
        assert_eq!(shown_name(Path::new("/x/a\u{1b}[2Jb\n.png")), "a[2Jb.png");
        assert_eq!(
            shown_name(Path::new(&format!("/x/{}.png", "n".repeat(500))))
                .chars()
                .count(),
            NAME_CHARS
        );
        // Bidi formatting cannot make one ending read as another.
        assert_eq!(
            shown_name(Path::new("/x/skin\u{202E}gnp.exe")),
            "skingnp.exe"
        );
        assert_eq!(
            plain_name(
                "a\u{200E}b\u{200F}c\u{202A}d\u{202B}e\u{202C}f\u{202D}g\u{202E}h\u{2066}i\u{2067}j\u{2068}k\u{2069}l"
            ),
            "abcdefghijkl"
        );
        assert_eq!(plain_name("Скин 皮肤 ✓.png"), "Скин 皮肤 ✓.png");
        assert_eq!(dropped_name("C:\\Users\\x\\my.png"), "my.png");
        assert_eq!(dropped_name("../../a\u{2066}b.gif"), "ab.gif");
        assert_eq!(
            dropped_name(&format!("{}.gif", "n".repeat(500)))
                .chars()
                .count(),
            NAME_CHARS
        );
    }

    /// A GIF of full frames in turns of black, red, green and blue, one per
    /// delay (hundredths of a second).
    fn gif_of(width: u16, height: u16, delays: &[u16]) -> Vec<u8> {
        let palette = [0, 0, 0, 255, 0, 0, 0, 255, 0, 0, 0, 255];
        let mut encoder = gif::Encoder::new(Vec::new(), width, height, &palette).unwrap();
        for (i, &delay) in delays.iter().enumerate() {
            let pixels = vec![(i % 4) as u8; usize::from(width) * usize::from(height)];
            encoder
                .write_frame(&gif::Frame {
                    delay,
                    width,
                    height,
                    buffer: pixels.into(),
                    ..gif::Frame::default()
                })
                .unwrap();
        }
        encoder.into_inner().unwrap()
    }

    #[tokio::test]
    async fn dropped_and_picked_animations_become_strips() {
        let skins = Skins::new("test").unwrap();
        let gif = gif_of(64, 64, &[10, 20]);
        for name in [
            "skin.jpg",
            "skin.svg",
            "skin",
            "skin.png.exe",
            "skin.gif\u{200E}",
            "",
        ] {
            assert_eq!(
                skins.take(Kind::Skin, name, gif.clone(), None).await,
                Err(SkinsProblem::BadPng),
                "{name}"
            );
        }
        assert_eq!(
            skins
                .take(Kind::Skin, &"a".repeat(2000), gif.clone(), None)
                .await,
            Err(SkinsProblem::Invalid)
        );
        assert_eq!(
            skins
                .take(Kind::Cape, "x.png", b"<svg/>".to_vec(), None)
                .await,
            Err(SkinsProblem::BadPng)
        );
        assert_eq!(
            skins
                .take(Kind::Cape, "x.gif", vec![0; IMPORT_MAX_BYTES + 1], None)
                .await,
            Err(SkinsProblem::TooLarge)
        );
        assert!(lock(&skins.picked).iter().all(Option::is_none));
        for name in ["a.apng", "B.GIF", "c.Png"] {
            assert!(is_picture_name(name), "{name}");
        }

        // The content says what a file is, whatever its name.
        let view = skins
            .take(Kind::Skin, "C:\\x\\My\u{202E}fig.PNG", gif.clone(), None)
            .await
            .unwrap();
        assert_eq!(view.name, "Myfig.PNG");
        assert_eq!(view.source, Source::Gif);
        assert_eq!((view.width, view.height, view.frames), (64, 128, 2));
        assert_eq!(view.frame_ms, [100, 200]);
        assert!(view.notes.is_empty());
        {
            let picked = lock(&skins.picked);
            let picked = picked[0].as_ref().unwrap();
            assert_eq!(view.bytes, picked.bytes.len());
            assert_eq!(view.preview, data_url(&picked.bytes));
            assert_eq!(picked.frame_ms, [100, 200]);
        }
        let mut keys: Vec<String> = serde_json::to_value(&view)
            .unwrap()
            .as_object()
            .unwrap()
            .keys()
            .cloned()
            .collect();
        keys.sort();
        assert_eq!(
            keys,
            [
                "bytes", "frameMs", "frames", "height", "kind", "name", "notes", "preview", "slim",
                "source", "width"
            ]
        );

        // Picked in the dialog, by its path.
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("cape.gif");
        std::fs::write(&path, gif_of(64, 32, &[5, 5, 5])).unwrap();
        let view = skins.pick(Kind::Cape, path).await.unwrap();
        assert_eq!((view.name.as_str(), view.frames), ("cape.gif", 3));
        assert_eq!(view.frame_ms, [50, 50, 50]);
        let path = dir.path().join("big.gif");
        std::fs::write(&path, vec![0u8; IMPORT_MAX_BYTES + 1]).unwrap();
        assert_eq!(
            skins.pick(Kind::Cape, path).await,
            Err(SkinsProblem::TooLarge)
        );
    }

    #[tokio::test]
    async fn an_animation_is_uploaded_with_its_own_durations() {
        let (address, requests) = local_server(200, json!({ "skin": null, "cape": null })).await;
        LOCAL_SERVER.with(|s| s.set(Some(Box::leak(address.into_boxed_str()))));
        let skins = Skins::new("test").unwrap();
        let gif = gif_of(64, 64, &[10, 20]);
        let first = skins
            .take(Kind::Skin, "a.gif", gif.clone(), None)
            .await
            .unwrap();
        skins
            .upload_with("token", Kind::Skin, true, None)
            .await
            .unwrap();
        // Durations from the interface win.
        skins.take(Kind::Skin, "a.gif", gif, None).await.unwrap();
        skins
            .upload_with("token", Kind::Skin, false, Some(&[300]))
            .await
            .unwrap();
        LOCAL_SERVER.with(|s| s.set(None));
        let requests = lock(&requests).clone();
        assert_eq!(requests.len(), 2);
        assert!(
            requests[0]
                .0
                .starts_with("PUT /v1/me/skin?model=slim&frames=2&frame_ms=100,200 HTTP/1.1"),
            "{}",
            requests[0].0
        );
        assert!(
            requests[1]
                .0
                .starts_with("PUT /v1/me/skin?model=default&frames=2&frame_ms=300 HTTP/1.1"),
            "{}",
            requests[1].0
        );
        // The strip is sent, not the GIF.
        assert!(requests[0].1.starts_with(PNG_SIGNATURE));
        assert_eq!(requests[0].1.len(), first.bytes);
    }

    #[tokio::test]
    async fn an_editors_remix_names_its_catalog_entry_once() {
        let (address, requests) = local_server(200, json!({ "skin": null, "cape": null })).await;
        LOCAL_SERVER.with(|s| s.set(Some(Box::leak(address.into_boxed_str()))));
        let skins = Skins::new("test").unwrap();
        let png = png_of(64, 64);
        for junk in [
            "",
            "0123456789AB",
            "0123456789abc",
            "0123456789a",
            "0123456789ab&x=1",
            "../0123456789",
            "0123456789a\u{202E}",
        ] {
            assert_eq!(
                skins
                    .take(Kind::Skin, "editor.png", png.clone(), Some(junk))
                    .await,
                Err(SkinsProblem::Invalid),
                "{junk}"
            );
        }
        skins
            .take(Kind::Skin, "editor.png", png.clone(), Some("0123456789ab"))
            .await
            .unwrap();
        skins
            .upload_with("token", Kind::Skin, false, None)
            .await
            .unwrap();
        // A file picked after it is no remix.
        skins
            .take(Kind::Skin, "other.png", png, None)
            .await
            .unwrap();
        skins
            .upload_with("token", Kind::Skin, false, None)
            .await
            .unwrap();
        LOCAL_SERVER.with(|s| s.set(None));
        let requests = lock(&requests).clone();
        assert!(
            requests[0].0.starts_with(
                "PUT /v1/me/skin?model=default&frames=1&based_on=0123456789ab HTTP/1.1"
            ),
            "{}",
            requests[0].0
        );
        assert!(
            requests[1]
                .0
                .starts_with("PUT /v1/me/skin?model=default&frames=1 HTTP/1.1"),
            "{}",
            requests[1].0
        );
    }

    #[test]
    fn pictures_to_save_are_whole_pngs_of_a_bounded_size() {
        let encode = |bytes: &[u8]| base64::engine::general_purpose::STANDARD.encode(bytes);
        // Not a skin's size: a picture has no skin rules.
        let good = png_of(300, 200);
        assert_eq!(picture(&encode(&good)), Ok(good.clone()));
        let wide = png_of(2048, 2);
        assert_eq!(picture(&encode(&wide)), Ok(wide));
        for bad in [
            String::new(),
            "not base64!".to_owned(),
            encode(b"<svg onload=alert(1)>"),
            encode(&header_only(4096, 4096)),
            encode(&header_only(2049, 10)),
            encode(&header_only(10, 2049)),
            encode(&header_only(0, 0)),
            encode(&header_only(64, 64)),
            encode(&good[..good.len() / 2]),
            encode(&good[..good.len() - 12]),
            format!("data:image/png;base64,{}", encode(&good)),
            "A".repeat(base64_len(PICTURE_MAX_BYTES) + 4),
        ] {
            assert_eq!(picture(&bad), Err(SkinsProblem::Invalid));
        }
        assert_eq!(base64_len(0), 0);
        assert_eq!(base64_len(1), 4);
        assert_eq!(base64_len(3), 4);
        assert_eq!(base64_len(4), 8);
        assert_eq!(picture_file_name("Steve"), "Steve.png");
        assert_eq!(picture_file_name("my_skin-2"), "my_skin-2.png");
        assert_eq!(picture_file_name("../../etc/passwd"), "etcpasswd.png");
        assert_eq!(picture_file_name("con.png\u{202E}"), "conpng.png");
        assert_eq!(picture_file_name(""), "skin.png");
        assert_eq!(picture_file_name("Скин"), "skin.png");
        assert_eq!(
            picture_file_name(&"n".repeat(100)),
            format!("{}.png", "n".repeat(32))
        );
    }

    #[test]
    fn texture_files_to_save_pass_the_rules_of_their_kind() {
        let encode = |bytes: &[u8]| base64::engine::general_purpose::STANDARD.encode(bytes);
        let skin = png_of(64, 64);
        assert_eq!(texture(Kind::Skin, &encode(&skin)), Ok(skin.clone()));
        let cape = png_of(64, 32);
        assert_eq!(texture(Kind::Cape, &encode(&cape)), Ok(cape));
        for bad in [
            String::new(),
            "not base64!".to_owned(),
            encode(b"<svg onload=alert(1)>"),
            // A picture of the character is no skin.
            encode(&png_of(300, 200)),
            encode(&header_only(64, 64)),
            encode(&skin[..skin.len() / 2]),
            format!("data:image/png;base64,{}", encode(&skin)),
            "A".repeat(base64_len(SKIN_MAX_BYTES) + 4),
        ] {
            assert_eq!(texture(Kind::Skin, &bad), Err(SkinsProblem::Invalid));
        }
    }

    #[test]
    fn new_problems_have_their_codes() {
        assert_eq!(
            serde_json::to_value([
                SkinsProblem::TooManyFrames,
                SkinsProblem::NotSaved,
                SkinsProblem::NotFound
            ])
            .unwrap(),
            json!(["too_many_frames", "not_saved", "not_found"])
        );
    }

    /// Answers each request with `status` and `body`; keeps each request's
    /// head and body.
    async fn local_server(
        status: u16,
        body: Value,
    ) -> (String, Arc<Mutex<Vec<(String, Vec<u8>)>>>) {
        use tokio::io::{AsyncReadExt, AsyncWriteExt};
        let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let address = format!("http://{}", listener.local_addr().unwrap());
        let requests = Arc::new(Mutex::new(Vec::new()));
        let kept = Arc::clone(&requests);
        let answer = body.to_string();
        tokio::spawn(async move {
            while let Ok((mut socket, _)) = listener.accept().await {
                let kept = Arc::clone(&kept);
                let answer = answer.clone();
                tokio::spawn(async move {
                    let mut request = Vec::new();
                    let mut buffer = [0u8; 16 * 1024];
                    loop {
                        let n = socket.read(&mut buffer).await.unwrap_or(0);
                        if n == 0 {
                            return;
                        }
                        request.extend_from_slice(&buffer[..n]);
                        let Some(end) = request.windows(4).position(|w| w == b"\r\n\r\n") else {
                            continue;
                        };
                        let head = String::from_utf8_lossy(&request[..end]).into_owned();
                        let length = head
                            .lines()
                            .find_map(|l| {
                                l.to_ascii_lowercase()
                                    .strip_prefix("content-length:")
                                    .map(|v| v.trim().parse::<usize>().unwrap_or(0))
                            })
                            .unwrap_or(0);
                        if request.len() - end - 4 >= length {
                            lock(&kept).push((head, request[end + 4..].to_vec()));
                            break;
                        }
                    }
                    let reply = format!(
                        "HTTP/1.1 {status} X\r\ncontent-type: application/json\r\ncontent-length: {}\r\nconnection: close\r\n\r\n{answer}",
                        answer.len()
                    );
                    let _ = socket.write_all(reply.as_bytes()).await;
                });
            }
        });
        (address, requests)
    }

    /// Answers by path: the first route whose path begins the request's
    /// gets its status, type and body; others get 404. Keeps each request's
    /// head and body.
    async fn routed_server(
        routes: Vec<(String, u16, &'static str, Vec<u8>)>,
    ) -> (String, Arc<Mutex<Vec<(String, Vec<u8>)>>>) {
        use tokio::io::{AsyncReadExt, AsyncWriteExt};
        let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let address = format!("http://{}", listener.local_addr().unwrap());
        let requests = Arc::new(Mutex::new(Vec::new()));
        let kept = Arc::clone(&requests);
        let routes = Arc::new(routes);
        tokio::spawn(async move {
            while let Ok((mut socket, _)) = listener.accept().await {
                let kept = Arc::clone(&kept);
                let routes = Arc::clone(&routes);
                tokio::spawn(async move {
                    let mut request = Vec::new();
                    let mut buffer = [0u8; 16 * 1024];
                    let head = loop {
                        let n = socket.read(&mut buffer).await.unwrap_or(0);
                        if n == 0 {
                            return;
                        }
                        request.extend_from_slice(&buffer[..n]);
                        let Some(end) = request.windows(4).position(|w| w == b"\r\n\r\n") else {
                            continue;
                        };
                        let head = String::from_utf8_lossy(&request[..end]).into_owned();
                        let length = head
                            .lines()
                            .find_map(|l| {
                                l.to_ascii_lowercase()
                                    .strip_prefix("content-length:")
                                    .map(|v| v.trim().parse::<usize>().unwrap_or(0))
                            })
                            .unwrap_or(0);
                        if request.len() - end - 4 >= length {
                            lock(&kept).push((head.clone(), request[end + 4..].to_vec()));
                            break head;
                        }
                    };
                    let path = head.split(' ').nth(1).unwrap_or_default().to_owned();
                    let (status, kind, body) = routes
                        .iter()
                        .find(|(prefix, ..)| path.starts_with(prefix.as_str()))
                        .map_or((404, "application/json", b"{}".to_vec()), |(_, s, k, b)| {
                            (*s, *k, b.clone())
                        });
                    let mut reply = format!(
                        "HTTP/1.1 {status} X\r\ncontent-type: {kind}\r\ncontent-length: {}\r\nconnection: close\r\n\r\n",
                        body.len()
                    )
                    .into_bytes();
                    reply.extend_from_slice(&body);
                    let _ = socket.write_all(&reply).await;
                });
            }
        });
        (address, requests)
    }

    fn sha(png: &[u8]) -> String {
        hex::encode(Sha256::digest(png))
    }

    fn profile(hash: &str, slim: bool, height: u32, frame_ms: &[u32]) -> Value {
        json!({ "nick": "x", "cape": null, "skin": {
            "hash": hash, "model": if slim { "slim" } else { "default" }, "width": 64,
            "height": height, "frames": height / 64, "frame_ms": frame_ms } })
    }

    #[tokio::test]
    async fn heads_are_looked_up_in_batches_and_kept() {
        let steve = png_of(64, 64);
        let alex = png_of(64, 128);
        let (steve_hash, alex_hash) = (sha(&steve), sha(&alex));
        let lying = "c".repeat(64);
        let profiles = json!({ "profiles": {
            "Steve": profile(&steve_hash, false, 64, &[]),
            "Alex": profile(&alex_hash, true, 128, &[100, 100]),
            "Bob": profile(&steve_hash, false, 64, &[]),
            "Lies": profile(&lying, false, 64, &[]),
            "Nobody": null,
            "Junky": { "skin": { "hash": "../../v1/me", "width": 64, "height": 64, "frames": 1 } },
        } });
        let (address, requests) = routed_server(vec![
            (
                "/v1/profiles".into(),
                200,
                "application/json",
                profiles.to_string().into_bytes(),
            ),
            (
                format!("/v1/textures/{steve_hash}"),
                200,
                "image/png",
                steve,
            ),
            (format!("/v1/textures/{alex_hash}"), 200, "image/png", alex),
            (
                format!("/v1/textures/{lying}"),
                200,
                "image/png",
                png_of(64, 64),
            ),
        ])
        .await;
        LOCAL_SERVER.with(|s| s.set(Some(Box::leak(address.into_boxed_str()))));
        let skins = Skins::new("test").unwrap();
        let nicks: Vec<String> = [
            "Steve", "Alex", "Bob", "Lies", "Nobody", "Junky", "../x", "Steve",
        ]
        .map(String::from)
        .to_vec();
        let heads = skins.heads(&nicks).await.unwrap();
        let again = skins.heads(&nicks[..3]).await.unwrap();
        LOCAL_SERVER.with(|s| s.set(None));

        assert_eq!(heads.len(), 7);
        let steve_head = heads["Steve"].clone().unwrap();
        assert!(steve_head.starts_with("data:image/png;base64,"));
        assert_eq!(heads["Bob"].as_deref(), Some(steve_head.as_str()));
        assert!(heads["Alex"].is_some());
        for none in ["Lies", "Nobody", "Junky", "../x"] {
            assert_eq!(heads[none], None, "{none}");
        }
        assert_eq!(again["Steve"].as_deref(), Some(steve_head.as_str()));
        let requests = lock(&requests).clone();
        let posts: Vec<_> = requests
            .iter()
            .filter(|(h, _)| h.starts_with("POST "))
            .collect();
        // Asked once, junk left out; the second call is answered from what is kept.
        assert_eq!(posts.len(), 1);
        let asked: Value = serde_json::from_slice(&posts[0].1).unwrap();
        assert_eq!(
            asked,
            json!({ "nicks": ["Steve", "Alex", "Bob", "Lies", "Nobody", "Junky"] })
        );
        // Each texture once: Bob wears Steve's.
        assert_eq!(requests.len(), 4);
        // A nick goes nowhere but the request's body.
        assert!(requests.iter().all(|(h, _)| !h.contains("Steve")));

        assert_eq!(
            skins
                .heads(&vec!["Steve".to_owned(); MAX_HEAD_NICKS + 1])
                .await,
            Err(SkinsProblem::Invalid)
        );
    }

    #[tokio::test]
    async fn many_nicks_go_fifty_at_a_time() {
        let (address, requests) = routed_server(vec![(
            "/v1/profiles".into(),
            200,
            "application/json",
            br#"{"profiles":{}}"#.to_vec(),
        )])
        .await;
        LOCAL_SERVER.with(|s| s.set(Some(Box::leak(address.into_boxed_str()))));
        let skins = Skins::new("test").unwrap();
        let nicks: Vec<String> = (0..120).map(|i| format!("player_{i}")).collect();
        let heads = skins.heads(&nicks).await.unwrap();
        LOCAL_SERVER.with(|s| s.set(None));
        assert_eq!(heads.len(), 120);
        assert!(heads.values().all(Option::is_none));
        let sizes: Vec<usize> = lock(&requests)
            .iter()
            .map(|(_, body)| {
                serde_json::from_slice::<Value>(body).unwrap()["nicks"]
                    .as_array()
                    .unwrap()
                    .len()
            })
            .collect();
        assert_eq!(sizes, [50, 50, 20]);
    }

    #[tokio::test]
    async fn a_skin_is_taken_by_nick_with_its_arms_and_durations() {
        let strip = png_of(64, 128);
        let hash = sha(&strip);
        let (address, requests) = routed_server(vec![
            (
                "/v1/profile/Alex".into(),
                200,
                "application/json",
                profile(&hash, true, 128, &[120, 240])
                    .to_string()
                    .into_bytes(),
            ),
            (
                "/v1/profile/Liar".into(),
                200,
                "application/json",
                profile(&"d".repeat(64), true, 64, &[])
                    .to_string()
                    .into_bytes(),
            ),
            (
                format!("/v1/textures/{hash}"),
                200,
                "image/png",
                strip.clone(),
            ),
            (
                format!("/v1/textures/{}", "d".repeat(64)),
                200,
                "image/png",
                strip.clone(),
            ),
            (
                "/v1/me/skin".into(),
                200,
                "application/json",
                br#"{"skin":null,"cape":null}"#.to_vec(),
            ),
        ])
        .await;
        LOCAL_SERVER.with(|s| s.set(Some(Box::leak(address.into_boxed_str()))));
        let skins = Skins::new("test").unwrap();
        let view = skins.by_nick(Kind::Skin, "Alex").await.unwrap();
        let cape = skins.by_nick(Kind::Cape, "Alex").await;
        let missing = skins.by_nick(Kind::Skin, "Nobody").await;
        let lying = skins.by_nick(Kind::Skin, "Liar").await;
        let junk = skins.by_nick(Kind::Skin, "../../v1/me").await;
        let uploaded = skins.upload_with("token", Kind::Skin, true, None).await;
        LOCAL_SERVER.with(|s| s.set(None));

        assert_eq!((view.name.as_str(), view.frames), ("Alex", 2));
        assert_eq!(view.frame_ms, [120, 240]);
        assert_eq!(view.slim, Some(true));
        assert_eq!(view.preview, data_url(&strip));
        assert_eq!(cape, Err(SkinsProblem::NotFound));
        assert_eq!(missing, Err(SkinsProblem::NotFound));
        assert_eq!(lying, Err(SkinsProblem::Server));
        assert_eq!(junk, Err(SkinsProblem::Invalid));
        assert!(uploaded.is_ok());
        let requests = lock(&requests).clone();
        assert!(requests.iter().all(|(h, _)| !h.contains("../")));
        let (head, body) = requests.last().unwrap();
        assert!(
            head.starts_with("PUT /v1/me/skin?model=slim&frames=2&frame_ms=120,240 HTTP/1.1"),
            "{head}"
        );
        assert_eq!(body, &strip);
    }

    #[tokio::test]
    async fn previews_are_kept_by_count_and_size() {
        let textures: Vec<Vec<u8>> = (0..TEXTURES_KEPT as u32 + 2)
            .map(|i| {
                png_of(64, 64 * (1 + i % 2))
                    .into_iter()
                    .chain([i as u8])
                    .collect()
            })
            .collect();
        let routes = textures
            .iter()
            .map(|t| {
                (
                    format!("/v1/textures/{}", sha(t)),
                    200,
                    "image/png",
                    t.clone(),
                )
            })
            .collect();
        let (address, requests) = routed_server(routes).await;
        LOCAL_SERVER.with(|s| s.set(Some(Box::leak(address.into_boxed_str()))));
        let skins = Skins::new("test").unwrap();
        for t in &textures {
            skins.texture(&sha(t)).await.unwrap();
        }
        // The last one again, from what is kept; the first one went.
        skins.texture(&sha(textures.last().unwrap())).await.unwrap();
        skins.texture(&sha(&textures[0])).await.unwrap();
        LOCAL_SERVER.with(|s| s.set(None));
        assert_eq!(lock(&requests).len(), textures.len() + 1);
        assert_eq!(lock(&skins.textures).len(), TEXTURES_KEPT);
    }

    #[tokio::test]
    async fn an_upload_sends_the_picked_png_with_its_query() {
        let hash = "b".repeat(64);
        let (address, requests) = local_server(
            200,
            json!({ "nick": "Steve", "cape": null, "skin": {
                "hash": hash, "model": "default", "width": 64, "height": 128,
                "frames": 2, "frame_ms": [250, 250] } }),
        )
        .await;
        LOCAL_SERVER.with(|s| s.set(Some(Box::leak(address.into_boxed_str()))));
        let skins = Skins::new("test").unwrap();
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("strip.png");
        let png = png_of(64, 128);
        std::fs::write(&path, &png).unwrap();

        // Nothing picked yet: nothing is sent.
        assert_eq!(
            skins.upload_with("token", Kind::Skin, false, None).await,
            Err(SkinsProblem::Invalid)
        );
        let picked = skins.pick(Kind::Skin, path).await.unwrap();
        assert_eq!((picked.frames, picked.name.as_str()), (2, "strip.png"));
        assert!(picked.preview.starts_with("data:image/png;base64,"));
        // A cape was not picked: the skin's file is not sent as one.
        assert_eq!(
            skins.upload_with("token", Kind::Cape, false, None).await,
            Err(SkinsProblem::Invalid)
        );
        lock(&skins.lookups).insert("steve".into(), (Instant::now(), None));
        let wardrobe = skins
            .upload_with("token", Kind::Skin, false, Some(&[250]))
            .await
            .unwrap();
        LOCAL_SERVER.with(|s| s.set(None));
        assert_eq!(wardrobe.skin.unwrap().hash, hash);
        assert!(lock(&skins.lookups).is_empty(), "heads asked again");
        let requests = lock(&requests).clone();
        assert_eq!(requests.len(), 1);
        let (head, body) = &requests[0];
        assert!(
            head.starts_with("PUT /v1/me/skin?model=default&frames=2&frame_ms=250 HTTP/1.1"),
            "{head}"
        );
        let head = head.to_ascii_lowercase();
        assert!(head.contains("content-type: image/png"), "{head}");
        assert!(head.contains("authorization: bearer token"), "{head}");
        assert_eq!(body, &png);
        // Uploaded: forgotten.
        assert_eq!(
            skins.upload_with("token", Kind::Skin, false, None).await,
            Err(SkinsProblem::Invalid)
        );
    }

    #[tokio::test]
    async fn a_refused_upload_keeps_the_pick_and_says_why() {
        let (address, _) = local_server(429, json!({ "error": "rate_limited" })).await;
        LOCAL_SERVER.with(|s| s.set(Some(Box::leak(address.into_boxed_str()))));
        let skins = Skins::new("test").unwrap();
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("cape.png");
        std::fs::write(&path, png_of(64, 32)).unwrap();
        skins.pick(Kind::Cape, path).await.unwrap();
        let first = skins.upload_with("token", Kind::Cape, false, None).await;
        let again = skins.upload_with("token", Kind::Cape, false, None).await;
        LOCAL_SERVER.with(|s| s.set(None));
        assert_eq!(first, Err(SkinsProblem::RateLimited));
        assert_eq!(again, Err(SkinsProblem::RateLimited), "still picked");
    }

    #[tokio::test]
    async fn a_bad_pick_replaces_nothing_and_textures_need_a_hash() {
        let skins = Skins::new("test").unwrap();
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("x.png");
        std::fs::write(&path, b"<script>alert(1)</script>").unwrap();
        assert_eq!(
            skins.pick(Kind::Skin, path).await.map(|v| v.frames),
            Err(SkinsProblem::BadPng)
        );
        assert!(lock(&skins.picked)[0].is_none());
        for hash in ["", "../../v1/me", &"A".repeat(64), &"a".repeat(65)] {
            assert_eq!(skins.texture(hash).await, Err(SkinsProblem::Invalid));
        }
    }

    fn texture_json(hash: &str, height: u32) -> Value {
        json!({ "hash": hash, "model": "slim", "width": 64, "height": height,
            "frames": height / 64, "frame_ms": if height > 64 { json!([100, 200]) } else { json!([]) },
            "url": format!("https://skins.lapi.sh/v1/textures/{hash}") })
    }

    /// A wardrobe document as the service sends it.
    fn closet_json() -> Value {
        let (skin, cape) = ("a".repeat(64), "b".repeat(64));
        let mut item = texture_json(&skin, 128);
        for (key, value) in [
            ("id", json!("0123456789abcdef0123456789abcdef")),
            ("kind", json!("skin")),
            ("name", json!("Летний")),
            ("favourite", json!(true)),
            ("created", json!(1_760_000_000)),
            ("worn", json!(0)),
        ] {
            item[key] = value;
        }
        let mut cape_item = json!({ "hash": cape, "width": 64, "height": 32, "frames": 1,
            "frame_ms": [], "id": "f".repeat(32), "kind": "cape", "name": "",
            "favourite": false, "created": 1_760_000_001, "worn": 1_760_000_002 });
        cape_item["url"] = json!("x");
        json!({
            "nick": "Steve",
            "skin": texture_json(&skin, 128),
            "cape": null,
            "uploads": { "left": 7, "reset": 1800 },
            "items": [item, cape_item],
            "sets": [{ "id": "e".repeat(32), "name": "Всё", "favourite": false,
                "created": 1_760_000_003, "worn": 0, "skin": texture_json(&skin, 128),
                "cape": null }],
            "limits": { "skins": 30, "capes": 10, "sets": 20 },
        })
    }

    #[test]
    fn the_skin_check_and_an_upload_ban_reach_the_page() {
        let shown = |change: &dyn Fn(&mut Value)| {
            let mut answer = closet_json();
            change(&mut answer);
            serde_json::to_value(closet_of(answer).unwrap()).unwrap()["worn"].clone()
        };
        for (word, page) in [
            (json!("waiting"), json!("waiting")),
            (json!("held"), json!("held")),
            // Passed, banned, unknown or junk: nothing to say.
            (json!("ok"), Value::Null),
            (json!("banned"), Value::Null),
            (json!("HELD"), Value::Null),
            (json!(7), Value::Null),
        ] {
            if word.is_string() {
                let worn = shown(&|a| a["skin"]["check"] = word.clone());
                assert_eq!(worn["skin"]["check"], page, "{word}");
            } else {
                // A check that is not a word breaks the answer, as any wrong field.
                let mut answer = closet_json();
                answer["skin"]["check"] = word.clone();
                assert_eq!(closet_of(answer).err(), Some(SkinsProblem::Server));
            }
        }
        let worn = shown(&|a| a["uploads"]["blocked"] = json!(1_800_000_000));
        assert_eq!(
            worn["uploads"]["blocked"],
            json!({ "until": 1_800_000_000 })
        );
        // Null: until the owner lifts it; a time out of bounds says the same.
        for until in [Value::Null, json!(-5), json!(i64::MAX)] {
            let worn = shown(&|a| a["uploads"]["blocked"] = until.clone());
            assert_eq!(
                worn["uploads"]["blocked"],
                json!({ "until": null }),
                "{until}"
            );
        }
        let mut answer = closet_json();
        answer["uploads"]["blocked"] = json!("soon");
        assert_eq!(closet_of(answer).err(), Some(SkinsProblem::Server));
        assert_eq!(
            problem_of(403, &json!({ "error": "uploads_blocked", "until": null })),
            SkinsProblem::UploadsBlocked
        );
        assert_eq!(
            problem_of(403, &json!({ "error": "other" })),
            SkinsProblem::Server
        );
    }

    #[test]
    fn a_kept_recipe_reaches_the_wardrobe_only_when_we_draw_it() {
        let recipe = serde_json::to_value(crate::skins_create::random(7)[0].clone()).unwrap();
        let with = |recipe: Value, kind: &str| {
            let mut answer = closet_json();
            answer["items"][0]["recipe"] = recipe;
            answer["items"][1]["recipe"] =
                json!({ "recipe": crate::skins_create::random(7)[0].clone() });
            answer["items"][0]["kind"] = json!(kind);
            closet_of(answer).map(|c| c.items[0].recipe.clone())
        };
        let plain = with(json!({ "recipe": recipe }), "skin").unwrap().unwrap();
        assert_eq!(plain.finish(), None);
        let finished = json!({ "recipe": recipe, "finish": { "size": 256, "animation": "blink" } });
        let hd = with(finished, "skin").unwrap().unwrap();
        assert_eq!(hd.finish().unwrap().size, 256);
        // A skin recipe on a cape item is dropped, while a cape recipe is kept.
        let closet = {
            let mut answer = closet_json();
            answer["items"][1]["recipe"] = json!({ "recipe": recipe });
            closet_of(answer).unwrap()
        };
        assert_eq!(closet.items[1].recipe, None);
        let cape_r = crate::skins_create::cape_random(3)[0].clone();
        let cape_closet = {
            let mut answer = closet_json();
            answer["items"][1]["recipe"] = json!({ "cape": cape_r, "size": 128 });
            closet_of(answer).unwrap()
        };
        assert!(matches!(
            cape_closet.items[1].recipe,
            Some(crate::skins_create::OwnRecipe::Cape {
                size: Some(128),
                ..
            })
        ));
        // Junk is left out; the wardrobe itself still shows.
        let mut unknown = recipe.clone();
        unknown["hair"] = json!("../../x");
        for junk in [
            json!("x"),
            json!({}),
            json!({ "recipe": unknown }),
            json!({ "recipe": recipe, "more": 1 }),
            json!({ "recipe": recipe, "finish": { "size": 512, "animation": "none" } }),
            json!({ "recipe": recipe, "finish": { "size": 128, "animation": "dance" } }),
        ] {
            assert_eq!(with(junk.clone(), "skin").unwrap(), None, "{junk}");
        }
        // Kept from a drawing: the finish only when not 64 and still.
        let base = crate::skins_create::random(7)[0].clone();
        let own = crate::skins_create::OwnRecipe::of(base.clone(), &Default::default());
        assert_eq!(own.finish(), None);
        let blink = crate::skins_create::Finish {
            size: 128,
            animation: "blink".into(),
        };
        let own = crate::skins_create::OwnRecipe::of(base, &blink);
        assert_eq!(own.finish(), Some(&blink));
    }

    #[test]
    fn a_wardrobe_answer_is_checked() {
        let closet = closet_of(closet_json()).unwrap();
        assert_eq!(
            closet.worn.uploads,
            Some(Uploads {
                left: 7,
                reset_seconds: 1800,
                blocked: None,
            })
        );
        assert_eq!(closet.worn.skin.as_ref().unwrap().check, None);
        assert!(closet.worn.skin.as_ref().unwrap().slim);
        assert_eq!(closet.items.len(), 2);
        let item = &closet.items[0];
        assert_eq!(
            (item.kind, item.name.as_str(), item.favourite),
            (Kind::Skin, "Летний", true)
        );
        assert_eq!(
            (item.texture.frames, &item.texture.frame_ms[..]),
            (2, &[100, 200][..])
        );
        // A cape has no arms, whatever the answer says.
        assert!(!closet.items[1].texture.slim);
        assert_eq!(closet.sets[0].skin, closet.worn.skin);
        assert_eq!(
            closet.limits,
            WardrobeLimits {
                skins: 30,
                capes: 10,
                sets: 20
            }
        );
        // As the page gets it.
        let shown = serde_json::to_value(&closet).unwrap();
        assert_eq!(
            shown["worn"]["uploads"],
            json!({ "left": 7, "resetSeconds": 1800, "blocked": null })
        );
        assert_eq!(shown["items"][0]["texture"]["frameMs"], json!([100, 200]));
        // The old service's profile has no uploads: none, not an error.
        let mut old = closet_json();
        old.as_object_mut().unwrap().remove("uploads");
        assert_eq!(closet_of(old).unwrap().worn.uploads, None);

        let junk: [(&str, Value); 11] = [
            ("/items/0/id", json!("../../v1/me")),
            ("/items/0/id", json!("0123456789ABCDEF0123456789ABCDEF")),
            ("/items/0/name", json!("a\u{202E}gnp.exe")),
            ("/items/0/name", json!("x".repeat(33))),
            ("/items/0/name", json!(" padded ")),
            ("/items/0/kind", json!("hat")),
            ("/items/0/hash", json!("../x")),
            ("/items/0/height", json!(100)),
            ("/items/0/created", json!(-1)),
            ("/sets/0/skin", Value::Null),
            ("/limits/sets", json!(100_000)),
        ];
        for (at, value) in junk {
            let mut bad = closet_json();
            *bad.pointer_mut(at).unwrap() = value;
            assert_eq!(closet_of(bad), Err(SkinsProblem::Server), "{at}");
        }
        let mut many = closet_json();
        let item = many["items"][0].clone();
        many["items"] = json!(vec![item; MAX_KEPT + 1]);
        assert_eq!(closet_of(many), Err(SkinsProblem::Server));
        let mut no_items = closet_json();
        no_items.as_object_mut().unwrap().remove("items");
        assert_eq!(closet_of(no_items), Err(SkinsProblem::Server));
    }

    #[test]
    fn wardrobe_names_follow_the_services_rule() {
        assert_eq!(wardrobe_name("  Летний  ").as_deref(), Some("Летний"));
        assert_eq!(wardrobe_name("").as_deref(), Some(""));
        assert_eq!(
            wardrobe_name(&"я".repeat(32)).map(|n| n.chars().count()),
            Some(32)
        );
        for bad in [
            "я".repeat(33),
            "a\nb".into(),
            "a\u{200B}b".into(),
            "a\u{2066}b".into(),
            "\u{FEFF}a".into(),
            "a\u{0}".into(),
        ] {
            assert_eq!(wardrobe_name(&bad), None, "{bad:?}");
        }
    }

    #[test]
    fn catalog_sends_carry_only_checked_words() {
        let id = "0123456789abcdef0123456789abcdef";
        let send = |over: Value| {
            let mut change = json!({
                "action": "send", "from": "item", "id": id, "title": " Лесной маг ",
                "category": "girls", "byNick": true, "license": "CC-BY-SA-4.0"
            });
            for (k, v) in over.as_object().unwrap() {
                change[k] = v.clone();
            }
            serde_json::from_value::<CatalogMineChange>(change)
                .map_err(|_| SkinsProblem::Invalid)
                .and_then(|c| mine_change_request(&c))
                .map(|(method, path, payload)| {
                    let body = match payload {
                        Payload::Json(json) => json,
                        _ => Value::Null,
                    };
                    (method.to_string(), path, body)
                })
        };
        assert_eq!(
            send(json!({})).unwrap(),
            (
                "POST".into(),
                "/v1/me/catalog".into(),
                json!({ "from": "item", "id": id, "title": "Лесной маг", "category": "girls",
                    "byNick": true, "license": "CC-BY-SA-4.0" })
            )
        );
        for (junk, problem) in [
            (json!({ "license": "CC0-1.0" }), SkinsProblem::Invalid),
            (json!({ "license": "" }), SkinsProblem::Invalid),
            (json!({ "from": "worn" }), SkinsProblem::Invalid),
            (json!({ "id": "../../etc/passwd" }), SkinsProblem::Invalid),
            (json!({ "id": id.to_uppercase() }), SkinsProblem::Invalid),
            (json!({ "category": "weapons" }), SkinsProblem::Invalid),
            (json!({ "title": "  " }), SkinsProblem::BadName),
            (json!({ "title": "a\u{202E}b" }), SkinsProblem::BadName),
            (json!({ "title": "x".repeat(33) }), SkinsProblem::BadName),
            (json!({ "byNick": "yes" }), SkinsProblem::Invalid),
            (json!({ "extra": 1 }), SkinsProblem::Invalid),
        ] {
            assert_eq!(send(junk.clone()), Err(problem), "{junk}");
        }
        let withdraw = |id: &str| {
            mine_change_request(&CatalogMineChange::Withdraw { id: id.to_owned() })
                .map(|(m, p, _)| (m.to_string(), p))
        };
        assert_eq!(
            withdraw("abcdef012345"),
            Ok(("DELETE".into(), "/v1/me/catalog/abcdef012345".into()))
        );
        for bad in ["ABCDEF012345", "abc", "../abcdef0123", ""] {
            assert_eq!(withdraw(bad), Err(SkinsProblem::Invalid), "{bad}");
        }
        for (status, code, problem) in [
            (409, "already_sent", SkinsProblem::AlreadySent),
            (409, "too_many_waiting", SkinsProblem::TooManyWaiting),
            (409, "not_own", SkinsProblem::NotOwn),
            (400, "bad_title", SkinsProblem::BadName),
            (400, "bad_license", SkinsProblem::Invalid),
        ] {
            assert_eq!(
                problem_of(status, &json!({ "error": code })),
                problem,
                "{code}"
            );
        }
    }

    #[test]
    fn what_was_sent_is_checked_entry_by_entry() {
        let entry = |over: Value| {
            let mut e = json!({
                "id": "abcdef012345", "kind": "skin", "title": "Лесной маг", "category": "mages",
                "byNick": true, "license": "CC-BY-SA-4.0", "state": "waiting", "created": 1,
                "skin": texture_json(&"a".repeat(64), 64), "cape": null
            });
            for (k, v) in over.as_object().unwrap() {
                e[k] = v.clone();
            }
            e
        };
        let list = sent_list_of(json!({ "catalog": [
            entry(json!({})),
            entry(json!({ "id": "../x" })),
            entry(json!({ "kind": "hat" })),
            entry(json!({ "state": "deleted" })),
            entry(json!({ "category": "weapons" })),
            entry(json!({ "license": "CC0-1.0" })),
            entry(json!({ "title": "a\u{202E}b" })),
            entry(json!({ "kind": "set" })),
            entry(json!({ "skin": { "hash": "zz", "width": 64, "height": 64, "frames": 1 } })),
            entry(json!({ "license": null, "id": "abcdef000000" })),
        ] }))
        .unwrap();
        assert_eq!(
            list.iter().map(|e| e.id.as_str()).collect::<Vec<_>>(),
            ["abcdef012345", "abcdef000000"]
        );
        assert_eq!(list[0].license.as_deref(), Some("CC-BY-SA-4.0"));
        assert_eq!(list[1].license, None);
        assert_eq!(sent_list_of(json!({ "x": [] })), Err(SkinsProblem::Server));
        let many: Vec<Value> = (0..=SENT_MAX).map(|_| entry(json!({}))).collect();
        assert_eq!(
            sent_list_of(json!({ "catalog": many })),
            Err(SkinsProblem::Server)
        );
    }

    #[test]
    fn wardrobe_changes_make_their_requests() {
        let id = "0123456789abcdef0123456789abcdef";
        let request = |change: Value| {
            let change: WardrobeChange = serde_json::from_value(change).unwrap();
            let (method, path, payload) = change_request(&change).unwrap();
            let body = match payload {
                Payload::None => Value::Null,
                Payload::Json(json) => json,
                Payload::Png(_) => unreachable!(),
            };
            (method.to_string(), path, body)
        };
        assert_eq!(
            request(json!({ "action": "keepWorn", "kind": "cape", "name": " Плащ " })),
            (
                "POST".into(),
                "/v1/me/wardrobe/save".into(),
                json!({ "kind": "cape", "name": "Плащ" })
            )
        );
        assert_eq!(
            request(json!({ "action": "keepSet", "name": "" })),
            (
                "POST".into(),
                "/v1/me/wardrobe/sets".into(),
                json!({ "name": "" })
            )
        );
        assert_eq!(
            request(json!({ "action": "rename", "of": "set", "id": id, "name": "Б" })),
            (
                "PATCH".into(),
                format!("/v1/me/wardrobe/sets/{id}"),
                json!({ "name": "Б" })
            )
        );
        assert_eq!(
            request(json!({ "action": "favourite", "of": "item", "id": id, "favourite": true })),
            (
                "PATCH".into(),
                format!("/v1/me/wardrobe/items/{id}"),
                json!({ "favourite": true })
            )
        );
        assert_eq!(
            request(json!({ "action": "delete", "of": "item", "id": id })),
            (
                "DELETE".into(),
                format!("/v1/me/wardrobe/items/{id}"),
                Value::Null
            )
        );
        assert_eq!(
            request(json!({ "action": "wear", "of": "set", "id": id })),
            (
                "POST".into(),
                format!("/v1/me/wardrobe/sets/{id}/wear"),
                Value::Null
            )
        );
        assert_eq!(
            request(json!({ "action": "catalogWear", "id": "0123456789ab" })),
            (
                "POST".into(),
                "/v1/me/catalog/0123456789ab/wear".into(),
                Value::Null
            )
        );
        assert_eq!(
            request(json!({ "action": "catalogKeep", "id": "0123456789ab", "name": " Гоблин " })),
            (
                "POST".into(),
                "/v1/me/catalog/0123456789ab/keep".into(),
                json!({ "name": "Гоблин" })
            )
        );
        for bad_id in ["", "../../me/x", "0123456789AB", "0123456789abc", id] {
            let change = WardrobeChange::CatalogWear {
                id: bad_id.to_owned(),
            };
            assert!(
                matches!(change_request(&change), Err(SkinsProblem::Invalid)),
                "{bad_id}"
            );
        }
        let change = WardrobeChange::CatalogKeep {
            id: "0123456789ab".into(),
            name: "я".repeat(33),
        };
        assert!(matches!(
            change_request(&change),
            Err(SkinsProblem::BadName)
        ));
        // IDs and names are checked before anything is sent.
        for bad_id in [
            "",
            "../../me",
            &id.to_uppercase(),
            &format!("{id}0"),
            "0123456789abcdef0123456789abcde/",
        ] {
            let change = WardrobeChange::Wear {
                of: Of::Item,
                id: bad_id.to_owned(),
            };
            assert!(
                matches!(change_request(&change), Err(SkinsProblem::Invalid)),
                "{bad_id}"
            );
        }
        let change = WardrobeChange::KeepSet {
            name: "x\u{202E}".into(),
            skin_id: None,
            cape_id: None,
        };
        assert!(matches!(
            change_request(&change),
            Err(SkinsProblem::BadName)
        ));
        // The page cannot send what no change is.
        for junk in [
            json!({ "action": "upload", "kind": "skin" }),
            json!({ "action": "wear", "of": "hat", "id": id }),
            json!({ "action": "wear", "of": "item", "id": id, "path": "/v1/me" }),
            json!({ "action": "favourite", "of": "item", "id": id }),
            json!({ "of": "item", "id": id }),
        ] {
            assert!(
                serde_json::from_value::<WardrobeChange>(junk.clone()).is_err(),
                "{junk}"
            );
        }
    }

    fn catalog_entry(id: &str, hash: &str) -> Value {
        json!({
            "id": id,
            "kind": "skin",
            "category": "fantasy",
            "title": "Зелёный гоблин",
            "credit": "Someone",
            "license": "CC-BY-SA-3.0",
            "source": "skinsdb",
            "author": null,
            "skin": { "hash": hash, "width": 64, "height": 64, "frames": 1, "frame_ms": [], "model": "slim" },
            "cape": null,
        })
    }

    #[test]
    fn catalog_queries_carry_only_checked_words() {
        let query = |q: Value| catalog_path(&serde_json::from_value::<CatalogQuery>(q).unwrap());
        assert_eq!(
            query(json!({ "kind": "skin" })).unwrap(),
            "/v1/catalog?kind=skin"
        );
        assert_eq!(
            query(
                json!({ "kind": "cape", "category": "mages", "query": " рыцарь &x=1 ", "page": 2 })
            )
            .unwrap(),
            "/v1/catalog?kind=cape&category=mages&q=%D1%80%D1%8B%D1%86%D0%B0%D1%80%D1%8C+%26x%3D1&page=2"
        );
        // The interface's language, as a catalog tag; the source language is the service's own.
        for (lang, path) in [
            ("ru", "/v1/catalog?kind=skin&lang=ru"),
            ("pt-BR", "/v1/catalog?kind=skin&lang=pt-BR"),
            ("en", "/v1/catalog?kind=skin"),
            ("xx&page=9", "/v1/catalog?kind=skin"),
        ] {
            assert_eq!(
                query(json!({ "kind": "skin", "lang": lang })).unwrap(),
                path,
                "{lang}"
            );
        }
        for junk in [
            json!({ "kind": "skin", "category": "weapons" }),
            json!({ "kind": "skin", "category": "../x" }),
            json!({ "kind": "skin", "query": "a".repeat(65) }),
            json!({ "kind": "skin", "query": "a\u{202E}b" }),
            json!({ "kind": "skin", "query": "a\nb" }),
            json!({ "kind": "skin", "query": "a b c d e f g h i" }),
            json!({ "kind": "skin", "page": 501 }),
        ] {
            assert_eq!(query(junk.clone()), Err(SkinsProblem::Invalid), "{junk}");
        }
        for junk in [
            json!({ "kind": "set" }),
            json!({ "kind": "skin", "page": -1 }),
            json!({ "kind": "skin", "path": "/v1/me" }),
            json!({}),
        ] {
            assert!(
                serde_json::from_value::<CatalogQuery>(junk.clone()).is_err(),
                "{junk}"
            );
        }
    }

    #[test]
    fn a_catalog_page_is_checked_entry_by_entry() {
        let hash = "a".repeat(64);
        let good = catalog_entry("0123456789ab", &hash);
        let with = |f: &dyn Fn(&mut Value)| {
            let mut v = good.clone();
            f(&mut v);
            v
        };
        let page = catalog_page_of(
            json!({
                "entries": [
                    good,
                    with(&|v| v["id"] = json!("../x")),
                    with(&|v| v["kind"] = json!("cape")),
                    with(&|v| v["category"] = json!("weapons")),
                    with(&|v| v["title"] = json!("a\u{202E}b")),
                    with(&|v| v["title"] = json!("")),
                    with(&|v| v["title"] = json!("x".repeat(81))),
                    with(&|v| v["author"] = json!("not a nick!")),
                    with(&|v| v["license"] = json!("<b>")),
                    with(&|v| v["skin"]["hash"] = json!("zz")),
                    with(&|v| v["skin"]["width"] = json!(65)),
                    with(&|v| v["skin"] = Value::Null),
                    with(&|v| { v["credit"] = Value::Null; v["license"] = Value::Null; v["author"] = json!("Alice"); }),
                    // The generator's own: the service gives a blank credit.
                    with(&|v| v["credit"] = json!("")),
                    with(&|v| v["credit"] = json!("  ")),
                    with(&|v| v["credit"] = json!("a\u{202E}b")),
                ],
                "total": 13,
                "more": false,
            }),
            Kind::Skin,
        )
        .unwrap();
        assert_eq!(page.entries.len(), 4, "{:?}", page.entries);
        assert_eq!(page.entries[2].credit, None);
        assert_eq!(page.entries[3].credit, None);
        let first = &page.entries[0];
        assert_eq!(first.title, "Зелёный гоблин");
        assert_eq!(first.credit.as_deref(), Some("Someone"));
        assert!(first.texture.slim);
        assert_eq!(page.entries[1].author.as_deref(), Some("Alice"));
        assert_eq!(page.total, 13);
        // A page of more than the service gives is not one.
        let many: Vec<Value> = (0..49).map(|_| good.clone()).collect();
        assert_eq!(
            catalog_page_of(
                json!({ "entries": many, "total": 49, "more": true }),
                Kind::Skin
            ),
            Err(SkinsProblem::Server)
        );
        assert_eq!(
            catalog_page_of(json!({ "entries": {} }), Kind::Skin),
            Err(SkinsProblem::Server)
        );
    }

    #[tokio::test]
    async fn the_catalog_is_asked_without_a_token() {
        let hash = "b".repeat(64);
        let page =
            json!({ "entries": [catalog_entry("0123456789ab", &hash)], "total": 1, "more": false });
        let (address, requests) = routed_server(vec![
            (
                "/v1/catalog?kind=skin&q=".into(),
                200,
                "application/json",
                page.to_string().into_bytes(),
            ),
            (
                "/v1/catalog?kind=cape".into(),
                429,
                "application/json",
                br#"{"error":"rate_limited"}"#.to_vec(),
            ),
        ])
        .await;
        LOCAL_SERVER.with(|s| s.set(Some(Box::leak(address.into_boxed_str()))));
        let skins = Skins::new("test").unwrap();
        let ask = |kind: &str, q: &str| CatalogQuery {
            kind: if kind == "skin" {
                Kind::Skin
            } else {
                Kind::Cape
            },
            category: None,
            query: q.to_owned(),
            page: 0,
            lang: None,
        };
        let found = skins.catalog(&ask("skin", "гоблин")).await;
        let refused = skins.catalog(&ask("cape", "")).await;
        let junk = skins.catalog(&ask("skin", &"x".repeat(65))).await;
        LOCAL_SERVER.with(|s| s.set(None));
        assert_eq!(found.unwrap().entries[0].texture.hash, hash);
        assert_eq!(refused, Err(SkinsProblem::RateLimited));
        assert_eq!(junk, Err(SkinsProblem::Invalid));
        let requests = lock(&requests).clone();
        assert_eq!(requests.len(), 2, "junk is never sent");
        assert!(
            requests
                .iter()
                .all(|(h, _)| !h.to_ascii_lowercase().contains("authorization")),
            "no token goes with it"
        );
    }

    #[test]
    fn wardrobe_refusals_have_their_codes() {
        for (status, code, problem) in [
            (409, "wardrobe_full", SkinsProblem::WardrobeFull),
            (409, "nothing_worn", SkinsProblem::NothingWorn),
            (400, "bad_name", SkinsProblem::BadName),
            (404, "not_found", SkinsProblem::Gone),
            (404, "", SkinsProblem::Invalid),
            (429, "rate_limited", SkinsProblem::RateLimited),
        ] {
            assert_eq!(
                problem_of(status, &json!({ "error": code })),
                problem,
                "{code}"
            );
        }
        assert_eq!(
            serde_json::to_value([
                SkinsProblem::WardrobeFull,
                SkinsProblem::NothingWorn,
                SkinsProblem::BadName,
                SkinsProblem::Gone
            ])
            .unwrap(),
            json!(["wardrobe_full", "nothing_worn", "bad_name", "gone"])
        );
    }

    #[tokio::test]
    async fn a_pick_is_kept_in_the_wardrobe_with_its_name() {
        let (address, requests) = local_server(200, closet_json()).await;
        LOCAL_SERVER.with(|s| s.set(Some(Box::leak(address.into_boxed_str()))));
        let skins = Skins::new("test").unwrap();
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("skin.png");
        let png = png_of(64, 64);
        std::fs::write(&path, &png).unwrap();
        skins.pick(Kind::Skin, path).await.unwrap();

        // A bad name sends nothing and keeps the pick.
        assert_eq!(
            skins
                .keep_picked_with("token", Kind::Skin, true, None, &"x".repeat(33))
                .await,
            Err(SkinsProblem::BadName)
        );
        assert!(lock(&requests).is_empty());
        let closet = skins
            .keep_picked_with("token", Kind::Skin, true, None, " Мой скин & co ")
            .await
            .unwrap();
        assert_eq!(closet.items.len(), 2);
        // Without a name, no name goes.
        let again = skins
            .keep_picked_with("token", Kind::Skin, false, None, "")
            .await;
        LOCAL_SERVER.with(|s| s.set(None));
        assert_eq!(again, Err(SkinsProblem::Invalid), "kept: forgotten");
        let requests = lock(&requests).clone();
        assert_eq!(requests.len(), 1);
        let (head, body) = &requests[0];
        assert!(
            head.starts_with(
                "POST /v1/me/skin?model=slim&frames=1&name=%D0%9C%D0%BE%D0%B9+%D1%81%D0%BA%D0%B8%D0%BD+%26+co HTTP/1.1"
            ),
            "{head}"
        );
        assert!(
            head.to_ascii_lowercase()
                .contains("content-type: image/png")
        );
        assert_eq!(body, &png);
    }

    #[tokio::test]
    async fn a_wardrobe_change_sends_json_and_reads_the_wardrobe() {
        let (address, requests) = local_server(200, closet_json()).await;
        LOCAL_SERVER.with(|s| s.set(Some(Box::leak(address.into_boxed_str()))));
        let skins = Skins::new("test").unwrap();
        let change = WardrobeChange::Rename {
            of: Of::Item,
            id: "f".repeat(32),
            name: "Новое".into(),
        };
        let (method, path, payload) = change_request(&change).unwrap();
        let closet = closet_of(skins.call("token", method, &path, payload).await.unwrap());
        LOCAL_SERVER.with(|s| s.set(None));
        assert_eq!(closet.unwrap().sets.len(), 1);
        let (head, body) = lock(&requests)[0].clone();
        assert!(
            head.starts_with(&format!(
                "PATCH /v1/me/wardrobe/items/{} HTTP/1.1",
                "f".repeat(32)
            )),
            "{head}"
        );
        assert!(
            head.to_ascii_lowercase()
                .contains("content-type: application/json")
        );
        assert_eq!(
            serde_json::from_slice::<Value>(&body).unwrap(),
            json!({ "name": "Новое" })
        );
    }

    #[tokio::test]
    async fn microsoft_heads_come_from_mojang_and_are_kept() {
        let (mine, plain, away) = (
            "0123456789abcdef0123456789abcdef",
            "f".repeat(32),
            "e".repeat(32),
        );
        let skin = png_of(64, 64);
        let asked = Arc::new(Mutex::new(Vec::<String>::new()));
        let mut skins = Skins::new("test").unwrap();
        let (seen, plain_id, away_id) = (Arc::clone(&asked), plain.clone(), away.clone());
        skins.mojang = MojangHttp::Canned(Arc::new(move |url: &str| {
            lock(&seen).push(url.to_owned());
            let session = "https://sessionserver.mojang.com/session/minecraft/profile/";
            match url.strip_prefix(session) {
                Some(id) if id == mine => Some((
                    200,
                    mojang::tests::answer(
                        mine,
                        json!({ "SKIN": { "url": "http://textures.minecraft.net/texture/ABC" } }),
                    ),
                )),
                Some(id) if id == plain_id => {
                    Some((200, mojang::tests::answer(&plain_id, json!({}))))
                }
                // Mojang does not answer for this one now.
                Some(id) if id == away_id => None,
                _ if url == "https://textures.minecraft.net/texture/abc" => {
                    Some((200, skin.clone()))
                }
                _ => Some((404, Vec::new())),
            }
        }));
        let ids: Vec<String> = [mine, &plain, &away, "../../v1/me", mine]
            .iter()
            .map(|s| (*s).to_owned())
            .collect();
        let heads = skins.microsoft_heads(&ids).await;
        assert!(
            heads[mine]
                .as_deref()
                .unwrap()
                .starts_with("data:image/png;base64,")
        );
        assert_eq!(heads[&plain], None);
        assert_eq!(heads[&away], None);
        assert!(!heads.contains_key("../../v1/me"), "never asked");
        assert_eq!(lock(&asked).len(), 4, "{:?}", lock(&asked));
        // Kept for ten minutes, but the one Mojang did not answer is asked again.
        let again = skins.microsoft_heads(&ids).await;
        assert_eq!(again, heads);
        let asked = lock(&asked).clone();
        assert_eq!(asked.len(), 5);
        assert!(asked[4].ends_with(&away));
        // Only these hosts are allowed for it, by the public client's list.
        let policy = crate::net::SourcePolicy::MojangSkins;
        for url in &asked[..2] {
            assert!(policy.allows(&url::Url::parse(url).unwrap()), "{url}");
        }
        assert!(!policy.allows(&url::Url::parse("https://skins.lapi.sh/v1/me").unwrap()));
        assert!(!policy.mirrored());
    }

    #[test]
    fn a_worn_texture_is_its_hash_and_a_size_the_service_takes() {
        let hash_of = |png: &[u8]| hex::encode(Sha256::digest(png));
        for (width, height) in [(64, 64), (64, 32), (512, 256), (64, 128)] {
            let png = png_of(width, height);
            assert_eq!(check_worn(&png, &hash_of(&png)), Ok(()), "{width}×{height}");
        }
        let skin = png_of(64, 64);
        assert_eq!(
            check_worn(&skin, &hash_of(&png_of(64, 32))),
            Err(SkinsProblem::Server)
        );
        for png in [png_of(100, 100), png_of(64, 48)] {
            assert_eq!(check_worn(&png, &hash_of(&png)), Err(SkinsProblem::Server));
        }
        // A header that claims a huge image: refused before anything decodes it.
        let mut huge = skin;
        huge[16..20].copy_from_slice(&23_000u32.to_be_bytes());
        huge[20..24].copy_from_slice(&23_000u32.to_be_bytes());
        assert_eq!(
            check_worn(&huge, &hash_of(&huge)),
            Err(SkinsProblem::Server)
        );
        let text = b"<script>alert(1)</script>".to_vec();
        assert_eq!(
            check_worn(&text, &hash_of(&text)),
            Err(SkinsProblem::Server)
        );
    }

    #[test]
    fn names_and_searches_refuse_what_the_service_refuses() {
        // The service and the wardrobe page refuse every zero-width mark,
        // the joiners too: a name the core passed would only come back 400.
        for c in [
            '\u{200B}', '\u{200C}', '\u{200D}', '\u{200E}', '\u{2066}', '\u{FEFF}',
        ] {
            let text = format!("a{c}b");
            assert!(wardrobe_name(&text).is_none(), "{c:?}");
            assert!(catalog_query(&text).is_none(), "{c:?}");
            // A shown text may join letters, as some scripts need; nothing else.
            let joins = matches!(c, '\u{200C}' | '\u{200D}');
            assert_eq!(catalog_text(&text).is_some(), joins, "{c:?}");
        }
        assert_eq!(wardrobe_name(" ملابس ").as_deref(), Some("ملابس"));
        assert_eq!(catalog_query("скин рыцарь").as_deref(), Some("скин рыцарь"));
    }

    #[test]
    fn no_room_is_made_past_the_pixel_bound() {
        let bomb = test_png::claiming(16_384, 1_000_000);
        let reader = png_reader(&bomb).unwrap();
        assert!(frame_buffer(&reader).is_none());
        let fits = test_png::claiming(64, 64);
        assert_eq!(
            frame_buffer(&png_reader(&fits).unwrap()).unwrap().len(),
            64 * 64 * 4
        );
    }

    #[test]
    fn interlaced_rows_read_as_plain_ones() {
        let rgba: Vec<u8> = (0..64u32 * 64)
            .flat_map(|i| [(i % 64) as u8, (i / 64) as u8, 7, 255])
            .collect();
        for png in [
            crate::skins_import::encode(64, 64, &rgba).unwrap(),
            test_png::interlaced(64, 64, &rgba),
        ] {
            let mut reader = png_reader(&png).unwrap();
            let mut rows = Vec::new();
            first_rows(&mut reader, 10, 64 * 4, |y, row| {
                rows.push((y, row[..256].to_vec()))
            })
            .unwrap();
            assert_eq!(rows.len(), 10);
            for (y, row) in rows {
                assert_eq!(row, rgba[(y * 256) as usize..((y + 1) * 256) as usize]);
            }
        }
        // More rows than the image has: none is handed out half.
        let png = test_png::interlaced(64, 64, &rgba);
        let mut reader = png_reader(&png).unwrap();
        let mut seen = 0;
        assert!(first_rows(&mut reader, 65, 256, |_, _| seen += 1).is_none());
        assert_eq!(seen, 0);
    }

    #[test]
    fn an_upload_forgets_only_its_own_pick() {
        let skins = Skins::new("test").unwrap();
        let pick = |skins: &Skins, based_on: Option<&str>| {
            let imported = crate::skins_import::import(
                Kind::Skin,
                &crate::skins_import::encode(64, 64, &[9; 64 * 64 * 4]).unwrap(),
            )
            .unwrap();
            skins.keep(
                Kind::Skin,
                "a.png".into(),
                imported,
                None,
                Extra {
                    based_on: based_on.map(str::to_owned),
                    recipe: None,
                },
            );
        };
        pick(&skins, Some("0123456789ab"));
        let first = skins.picked_upload(Kind::Skin, false, None).unwrap();
        assert!(first.query.ends_with("&based_on=0123456789ab"));
        // Another file picked while the first went up: it stays, with its own word.
        pick(&skins, None);
        skins.uploaded(Kind::Skin, first.made);
        let second = skins.picked_upload(Kind::Skin, false, None).unwrap();
        assert_ne!(second.made, first.made);
        assert!(!second.query.contains("based_on"));
        skins.uploaded(Kind::Skin, second.made);
        assert!(lock(&skins.picked)[Kind::Skin.slot()].is_none());
    }
}
