//! App-owned persistent documents.
//!
//! None of these types may hold a token, authorization code or other secret. The
//! account document stores only display metadata and a credential-vault lookup key.

use chrono::{DateTime, Utc};
use serde::{Deserialize, Serialize};

use super::document::SCHEMA_VERSION;
use super::paths::{ImageType, InstanceId, JavaProvider, Sha1, Sha256, TargetArch, TargetOs};
use crate::error::ErrorCode;
use crate::loader::{LoaderChoice, LoaderKind};

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Default)]
#[serde(rename_all = "snake_case")]
pub enum Theme {
    #[default]
    System,
    Light,
    Dark,
}

/// Interface language as a BCP 47 tag such as `en` or `pt-BR`
/// The core checks only the form; the interface knows which languages
/// it has and falls back to the source language for the rest, which is the default.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(transparent)]
pub struct Language(String);

impl Language {
    pub const ENGLISH: &'static str = "en";

    /// `language[-Script][-REGION]`: `en`, `zh-Hant`, `pt-BR`, `es-419`.
    pub fn parse(tag: &str) -> Option<Self> {
        let mut parts = tag.split('-');
        let language = parts.next()?;
        let mut ok =
            (2..=3).contains(&language.len()) && language.bytes().all(|b| b.is_ascii_lowercase());
        let mut seen_region = false;
        for part in parts {
            let script = part.len() == 4
                && part.as_bytes()[0].is_ascii_uppercase()
                && part.bytes().skip(1).all(|b| b.is_ascii_lowercase());
            let region = (part.len() == 2 && part.bytes().all(|b| b.is_ascii_uppercase()))
                || (part.len() == 3 && part.bytes().all(|b| b.is_ascii_digit()));
            ok &= !seen_region && (script || region);
            seen_region |= region;
        }
        (ok && tag.len() <= 16).then(|| Self(tag.to_owned()))
    }

    pub fn as_str(&self) -> &str {
        &self.0
    }
}

impl Default for Language {
    fn default() -> Self {
        Self(Self::ENGLISH.to_owned())
    }
}

/// A malformed tag in `settings.json` means the source language, not unreadable settings.
impl<'de> Deserialize<'de> for Language {
    fn deserialize<D: serde::Deserializer<'de>>(deserializer: D) -> Result<Self, D::Error> {
        let tag = String::deserialize(deserializer)?;
        Ok(Self::parse(&tag).unwrap_or_default())
    }
}

/// The screen the launcher opens at start (Settings → General). `Last` reopens
/// the screen remembered in [`Settings::last_view`]. Screens the interface does
/// not have yet open Installations.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Default)]
#[serde(rename_all = "snake_case")]
pub enum StartView {
    /// The news feed.
    #[default]
    Feed,
    /// Installations.
    Home,
    Mods,
    Skins,
    Account,
    /// The screen open when the launcher was last used.
    Last,
}

impl StartView {
    pub const ALL: [Self; 6] = [
        Self::Feed,
        Self::Home,
        Self::Mods,
        Self::Skins,
        Self::Account,
        Self::Last,
    ];

    pub fn as_str(self) -> &'static str {
        match self {
            Self::Feed => "feed",
            Self::Home => "home",
            Self::Mods => "mods",
            Self::Skins => "skins",
            Self::Account => "account",
            Self::Last => "last",
        }
    }

    /// One of the closed set of names; anything else is `None`.
    pub fn parse(value: &str) -> Option<Self> {
        Self::ALL.into_iter().find(|view| view.as_str() == value)
    }

    /// A screen that can be remembered as the last one opened: every start
    /// view but `Last` itself.
    pub fn parse_remembered(value: &str) -> Option<Self> {
        Self::parse(value).filter(|view| *view != Self::Last)
    }
}

/// An unknown or damaged value in `settings.json` means the feed, not
/// unreadable settings.
impl<'de> Deserialize<'de> for StartView {
    fn deserialize<D: serde::Deserializer<'de>>(deserializer: D) -> Result<Self, D::Error> {
        let value = serde_json::Value::deserialize(deserializer)?;
        Ok(value.as_str().and_then(Self::parse).unwrap_or_default())
    }
}

/// `Settings::last_view`: as [`StartView`], but `last` is not a screen.
fn automatic_route() -> String {
    crate::routes::Pick::AUTOMATIC.to_owned()
}

fn read_route<'de, D: serde::Deserializer<'de>>(deserializer: D) -> Result<String, D::Error> {
    let value = serde_json::Value::deserialize(deserializer)?;
    Ok(value
        .as_str()
        .and_then(crate::routes::Pick::parse)
        .map_or_else(automatic_route, |pick| pick.name().to_owned()))
}

fn remembered_view<'de, D: serde::Deserializer<'de>>(
    deserializer: D,
) -> Result<StartView, D::Error> {
    let value = serde_json::Value::deserialize(deserializer)?;
    Ok(value
        .as_str()
        .and_then(StartView::parse_remembered)
        .unwrap_or_default())
}

/// Maximum video and stream languages a player can choose at once.
pub const MAX_VIDEO_LANGUAGES: usize = 8;

/// A tab of the feed.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Default)]
#[serde(rename_all = "snake_case")]
pub enum FeedTab {
    #[default]
    All,
    Mine,
    Versions,
    News,
    Videos,
    Shorts,
    Streams,
}

/// Which tab opens first when the player enters the feed.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Default)]
#[serde(rename_all = "snake_case")]
pub enum FeedStartTab {
    #[default]
    All,
    Mine,
    Versions,
    News,
    Videos,
    Shorts,
    Streams,
    /// Whichever tab was open last (`FeedSettings::last_tab`).
    Last,
}

/// Where a video or stream plays: the launcher's player window or the
/// system browser.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Default)]
#[serde(rename_all = "snake_case")]
pub enum PlayerMode {
    #[default]
    Window,
    Browser,
}

/// A part of the feed the player can hide.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum FeedBlock {
    Versions,
    News,
    Videos,
    Streams,
}

impl FeedBlock {
    pub const ALL: [Self; 4] = [Self::Versions, Self::News, Self::Videos, Self::Streams];
}

/// A step of «Where to start» the launcher cannot tell from what it holds, so it
/// is marked when done. The name and the first installation are read
/// from the players and the installations.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum OnboardingTask {
    /// Something put in from the catalog.
    Mod,
    /// A skin worn.
    Skin,
    /// A world with friends made or joined.
    World,
    /// A theme chosen.
    Theme,
}

impl OnboardingTask {
    pub const ALL: [Self; 4] = [Self::Mod, Self::Skin, Self::World, Self::Theme];
}

/// A screen with a hint the first time it opens.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum HintScreen {
    Mods,
    Skins,
    /// The home card offering a move from another phone launcher.
    PhoneMove,
    /// What the mod sandbox does, before it is turned on the first time.
    Sandbox,
}

impl HintScreen {
    pub const ALL: [Self; 4] = [Self::Mods, Self::Skins, Self::PhoneMove, Self::Sandbox];
}

/// The first start: the two-step welcome, «Where to start» on the
/// feed, and the hints of the screens. A damaged stored value reads as its
/// default, never as unreadable settings.
#[derive(Debug, Clone, PartialEq, Eq, Default, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Onboarding {
    /// The welcome was gone through. Until then it opens while nobody is set
    /// to play or there is no installation.
    pub welcome_done: bool,
    /// «Where to start» shows on the feed: on after the welcome, off once it
    /// is hidden.
    pub checklist: bool,
    /// Steps marked done; sorted, each once.
    pub done: Vec<OnboardingTask>,
    /// Screens whose hint was read; sorted, each once.
    pub hints_seen: Vec<HintScreen>,
}

impl Onboarding {
    /// Each item once, in a fixed order.
    pub fn set_of<T: Ord>(items: impl IntoIterator<Item = T>) -> Vec<T> {
        let mut list: Vec<T> = items.into_iter().collect();
        list.sort();
        list.dedup();
        list
    }
}

impl<'de> Deserialize<'de> for Onboarding {
    fn deserialize<D: serde::Deserializer<'de>>(deserializer: D) -> Result<Self, D::Error> {
        let value = serde_json::Value::deserialize(deserializer)?;
        let Some(fields) = value.as_object() else {
            return Ok(Self::default());
        };
        let flag = |name: &str| {
            fields
                .get(name)
                .and_then(serde_json::Value::as_bool)
                .unwrap_or(false)
        };
        fn names<T: serde::de::DeserializeOwned + Ord>(
            value: Option<&serde_json::Value>,
            most: usize,
        ) -> Vec<T> {
            value
                .and_then(serde_json::Value::as_array)
                .map(|items| {
                    Onboarding::set_of(
                        items
                            .iter()
                            .take(most * 4)
                            .filter(|item| item.is_string())
                            .filter_map(|item| T::deserialize(item).ok()),
                    )
                })
                .unwrap_or_default()
        }
        Ok(Self {
            welcome_done: flag("welcomeDone"),
            checklist: flag("checklist"),
            done: names(fields.get("done"), OnboardingTask::ALL.len()),
            hints_seen: names(fields.get("hintsSeen"), HintScreen::ALL.len()),
        })
    }
}

/// The feed's settings (Settings → Feed). A damaged stored value
/// reads as its default, never as unreadable settings.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct FeedSettings {
    /// False hides the Feed tab, and the launcher asks the feed for nothing.
    pub enabled: bool,
    /// Which tab opens when entering Feed (`All` by default, or `Last`).
    pub start_tab: FeedStartTab,
    /// Last tab the player opened in Feed (used when `start_tab` is `Last`).
    pub last_tab: FeedTab,
    /// Snapshots, pre-releases and release candidates in the feed.
    pub snapshots: bool,
    /// Selected video and stream languages (empty = interface language; at most
    /// [`MAX_VIDEO_LANGUAGES`] valid catalog tags, unique in order).
    pub video_languages: Vec<String>,
    /// YouTube Shorts among the videos.
    pub shorts: bool,
    /// Patch notes and news machine-translated into the interface language.
    pub machine_translation: bool,
    pub player: PlayerMode,
    /// Parts of the feed not shown; sorted, each once.
    pub hidden: Vec<FeedBlock>,
    /// A system notification when a favourite Twitch channel goes live.
    pub live_notifications: bool,
    /// A card when the player's installations have newer mods or modpacks.
    pub mod_updates: bool,
    /// Cards about friends: invites, open worlds, requests.
    pub friends: bool,
    /// The card asking to sign in to see friends, until the player closes it.
    pub friends_sign_in: bool,
    /// A card when a world the player plays has had no backup for a while.
    pub world_backups: bool,
    /// Now and then, a screenshot the player took a month or a year ago (or recent shots).
    pub memories: bool,
    /// Minecraft events coming up and outages of the services a player needs.
    pub alerts: bool,
    /// Early in a week, how the week before went (counted on this computer).
    pub week: bool,
    /// "Continue playing" recent installations card on For you.
    pub for_you_resume: bool,
    /// Compatible mods, shaders and packs card on For you.
    pub for_you_mods: bool,
    /// Live servers matching the player's version on For you.
    pub for_you_servers: bool,
    /// Videos and live streams from favourite and added channels on For you.
    pub for_you_channels: bool,
    /// Tip of the day card on For you.
    pub for_you_tip: bool,
}

impl Default for FeedSettings {
    fn default() -> Self {
        Self {
            enabled: true,
            start_tab: FeedStartTab::All,
            last_tab: FeedTab::All,
            snapshots: true,
            video_languages: Vec::new(),
            shorts: false,
            machine_translation: true,
            player: PlayerMode::Window,
            hidden: Vec::new(),
            live_notifications: false,
            mod_updates: true,
            friends: true,
            friends_sign_in: true,
            world_backups: true,
            memories: true,
            alerts: true,
            week: true,
            for_you_resume: true,
            for_you_mods: true,
            for_you_servers: true,
            for_you_channels: true,
            for_you_tip: true,
        }
    }
}

impl FeedSettings {
    /// Each block once, in a fixed order.
    pub fn hidden_set(blocks: impl IntoIterator<Item = FeedBlock>) -> Vec<FeedBlock> {
        let mut hidden: Vec<FeedBlock> = blocks.into_iter().collect();
        hidden.sort();
        hidden.dedup();
        hidden
    }

    /// Valid catalog language tags, each once in order, capped at [`MAX_VIDEO_LANGUAGES`].
    pub fn video_languages_set<'a>(tags: impl IntoIterator<Item = &'a str>) -> Vec<String> {
        let mut out = Vec::new();
        for raw in tags {
            let trimmed = raw.trim();
            let canonical = crate::i18n::tag(trimmed);
            if canonical == trimmed && !out.iter().any(|existing| existing == canonical) {
                out.push(canonical.to_owned());
                if out.len() >= MAX_VIDEO_LANGUAGES {
                    break;
                }
            }
        }
        out
    }
}

impl<'de> Deserialize<'de> for FeedSettings {
    fn deserialize<D: serde::Deserializer<'de>>(deserializer: D) -> Result<Self, D::Error> {
        let value = serde_json::Value::deserialize(deserializer)?;
        let default = Self::default();
        let Some(fields) = value.as_object() else {
            return Ok(default);
        };
        let flag = |name: &str, default: bool| {
            fields
                .get(name)
                .and_then(serde_json::Value::as_bool)
                .unwrap_or(default)
        };
        fn named<T: serde::de::DeserializeOwned>(value: Option<&serde_json::Value>) -> Option<T> {
            value
                .filter(|v| v.is_string())
                .and_then(|v| T::deserialize(v).ok())
        }
        let hidden = fields
            .get("hidden")
            .and_then(serde_json::Value::as_array)
            .map(|items| {
                Self::hidden_set(
                    items
                        .iter()
                        .take(FeedBlock::ALL.len() * 4)
                        .filter_map(|item| named::<FeedBlock>(Some(item))),
                )
            })
            .unwrap_or_default();
        let video_languages = if let Some(items) = fields
            .get("videoLanguages")
            .and_then(serde_json::Value::as_array)
        {
            Self::video_languages_set(
                items
                    .iter()
                    .take(MAX_VIDEO_LANGUAGES * 4)
                    .filter_map(serde_json::Value::as_str),
            )
        } else if let Some(legacy) = fields
            .get("videoLanguage")
            .and_then(serde_json::Value::as_str)
        {
            // Legacy migration from the old single-language enum.
            if legacy == "ui" {
                Vec::new()
            } else {
                Self::video_languages_set([legacy])
            }
        } else {
            Vec::new()
        };
        Ok(Self {
            enabled: flag("enabled", default.enabled),
            start_tab: named(fields.get("startTab")).unwrap_or(default.start_tab),
            last_tab: named(fields.get("lastTab")).unwrap_or(default.last_tab),
            snapshots: flag("snapshots", default.snapshots),
            video_languages,
            shorts: flag("shorts", default.shorts),
            machine_translation: flag("machineTranslation", default.machine_translation),
            player: named(fields.get("player")).unwrap_or(default.player),
            hidden,
            live_notifications: flag("liveNotifications", default.live_notifications),
            mod_updates: flag("modUpdates", default.mod_updates),
            friends: flag("friends", default.friends),
            friends_sign_in: flag("friendsSignIn", default.friends_sign_in),
            world_backups: flag("worldBackups", default.world_backups),
            memories: flag("memories", default.memories),
            alerts: flag("alerts", default.alerts),
            week: flag("week", default.week),
            for_you_resume: flag("forYouResume", default.for_you_resume),
            for_you_mods: flag("forYouMods", default.for_you_mods),
            for_you_servers: flag("forYouServers", default.for_you_servers),
            for_you_channels: flag("forYouChannels", default.for_you_channels),
            for_you_tip: flag("forYouTip", default.for_you_tip),
        })
    }
}

/// Voice calls with friends (Settings → Voice). A damaged stored
/// value reads as its default, never as unreadable settings.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct VoiceSettings {
    /// The microphone's device ID; none for the system's default.
    pub input: Option<String>,
    /// The speakers' device ID; none for the system's default.
    pub output: Option<String>,
    pub activation: crate::voice::capture::Activation,
    /// For voice activation: the level that opens the microphone, in dBFS.
    pub threshold_db: i32,
    pub noise_suppression: bool,
    /// Automatic gain control: levels quiet and loud microphones.
    pub auto_gain: bool,
    /// The microphone's and the speakers' volume, in percent (0 to 200).
    pub input_volume: u32,
    pub output_volume: u32,
    /// Calls go through the relay only, so friends never learn this
    /// computer's address.
    pub relay_only: bool,
    /// The push-to-talk key's name (voice::key); none until one is chosen.
    pub push_key: Option<String>,
    /// Global hotkey to toggle microphone mute during a call; none until chosen.
    pub mute_key: Option<String>,
    /// Global hotkey to toggle deafen during a call; none until chosen.
    pub deafen_key: Option<String>,
}

impl VoiceSettings {
    pub const THRESHOLD_DB: std::ops::RangeInclusive<i32> = -80..=0;
    pub const VOLUME: std::ops::RangeInclusive<u32> = 0..=200;
    /// Longest device ID kept.
    pub const MAX_DEVICE: usize = 512;
}

impl Default for VoiceSettings {
    fn default() -> Self {
        Self {
            input: None,
            output: None,
            activation: crate::voice::capture::Activation::Voice,
            threshold_db: -50,
            noise_suppression: true,
            auto_gain: true,
            input_volume: 100,
            output_volume: 100,
            relay_only: false,
            push_key: None,
            mute_key: None,
            deafen_key: None,
        }
    }
}

impl<'de> Deserialize<'de> for VoiceSettings {
    fn deserialize<D: serde::Deserializer<'de>>(deserializer: D) -> Result<Self, D::Error> {
        let value = serde_json::Value::deserialize(deserializer)?;
        let default = Self::default();
        let Some(fields) = value.as_object() else {
            return Ok(default);
        };
        let device = |name: &str| {
            fields
                .get(name)
                .and_then(serde_json::Value::as_str)
                .filter(|id| !id.is_empty() && id.len() <= Self::MAX_DEVICE)
                .map(str::to_owned)
        };
        let key = |name: &str| {
            fields
                .get(name)
                .and_then(serde_json::Value::as_str)
                .filter(|key_name| crate::voice::key::PushKey::parse(key_name).is_some())
                .map(str::to_owned)
        };
        let number = |name: &str| fields.get(name).and_then(serde_json::Value::as_i64);
        let volume = |name: &str, default: u32| {
            number(name)
                .and_then(|v| u32::try_from(v).ok())
                .filter(|v| Self::VOLUME.contains(v))
                .unwrap_or(default)
        };
        let flag = |name: &str, default: bool| {
            fields
                .get(name)
                .and_then(serde_json::Value::as_bool)
                .unwrap_or(default)
        };
        Ok(Self {
            input: device("input"),
            output: device("output"),
            activation: fields
                .get("activation")
                .filter(|v| v.is_string())
                .and_then(|v| crate::voice::capture::Activation::deserialize(v).ok())
                .unwrap_or(default.activation),
            threshold_db: number("thresholdDb")
                .and_then(|v| i32::try_from(v).ok())
                .filter(|v| Self::THRESHOLD_DB.contains(v))
                .unwrap_or(default.threshold_db),
            noise_suppression: flag("noiseSuppression", default.noise_suppression),
            auto_gain: flag("autoGain", default.auto_gain),
            input_volume: volume("inputVolume", default.input_volume),
            output_volume: volume("outputVolume", default.output_volume),
            relay_only: flag("relayOnly", default.relay_only),
            push_key: key("pushKey"),
            mute_key: key("muteKey"),
            deafen_key: key("deafenKey"),
        })
    }
}

/// What happens to the launcher window while a game runs.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Default)]
#[serde(rename_all = "snake_case")]
pub enum DuringGameMode {
    #[default]
    UnloadAndReturn,
    KeepOpen,
    /// Quit the launcher once the game window is up; the game keeps running.
    CloseLauncher,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub struct Resolution {
    pub width: u32,
    pub height: u32,
}

impl Default for Resolution {
    fn default() -> Self {
        Self {
            width: 1280,
            height: 720,
        }
    }
}

/// `settings.json`
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Settings {
    pub schema_version: u64,
    #[serde(default)]
    pub theme: Theme,
    #[serde(default)]
    pub during_game_mode: DuringGameMode,
    #[serde(default)]
    pub selected_instance_id: Option<InstanceId>,
    /// Default maximum heap for new instances; `None` uses the recommended value
    /// derived from physical memory.
    #[serde(default)]
    pub default_max_heap_mib: Option<u32>,
    #[serde(default)]
    pub default_resolution: Resolution,
    /// Provider for runtimes of new installations. Installed versions keep
    /// the runtime recorded in their lock.
    #[serde(default)]
    pub java_provider: JavaProvider,
    #[serde(default)]
    pub language: Language,
    /// Back up the worlds a game session changed, after it ends.
    #[serde(default)]
    pub backup_after_play: bool,
    /// Automatic backups kept per world; older ones are deleted.
    #[serde(default = "default_backup_keep")]
    pub backup_keep: u32,
    /// The connection is metered: big downloads ask first.
    #[serde(default)]
    pub metered: bool,
    /// On a metered connection, downloads of at least this many MiB ask first.
    #[serde(default = "default_metered_warn_mib")]
    pub metered_warn_mib: u32,
    /// Monthly traffic limit in MiB on a metered connection; 0 is no limit.
    #[serde(default)]
    pub monthly_limit_mib: u32,
    /// New installations start the game in fullscreen.
    #[serde(default)]
    pub default_fullscreen: bool,
    /// Installations open the console window when their game starts.
    #[serde(default)]
    pub default_open_console: bool,
    /// Compatibility mode for every installation that shares it.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub default_compat: bool,
    /// The game's resolution on a phone for every installation that shares it;
    /// junk reads as "auto".
    #[serde(
        default,
        deserialize_with = "crate::phone_resolution::read_lenient",
        skip_serializing_if = "crate::phone_resolution::PhoneResolution::is_auto"
    )]
    pub default_phone_resolution: crate::phone_resolution::PhoneResolution,
    /// Random ID sent with crash reports; made with the first report,
    /// replaced on request. Never the account or player.
    #[serde(default)]
    pub install_id: Option<String>,
    /// Anonymous statistics without IDs, with the counts of crashes
    /// (stage 3); on unless the player turns them off. The earlier
    /// `shareStats`, off by default, is not read.
    #[serde(default = "on")]
    pub stats: bool,
    /// The line saying so was read (Got it, or Settings). Launchers before
    /// stage 2 of the statistics wrote only this.
    #[serde(default)]
    pub stats_notice_seen: bool,
    /// Which wording of that line was read: it shows again when what is
    /// counted widens (`STATS_NOTICE`).
    #[serde(default)]
    pub stats_notice_read: u32,
    /// Where downloads come from: origins, the mirror as fallback, or the
    /// mirror first.
    #[serde(default)]
    pub download_source: crate::mirror::DownloadSource,
    /// Public mirrors of game files may serve files with a known hash
    /// on unless the player turns them off.
    #[serde(default = "on")]
    pub public_mirrors: bool,
    /// The way to our servers: `automatic`, `cloudflare` or an edge's
    /// id ([`crate::routes::Pick`]). Junk reads as `automatic`.
    #[serde(default = "automatic_route", deserialize_with = "read_route")]
    pub server_route: String,
    /// Download updates and install them on close, only tell, or never check
    ///
    #[serde(default)]
    pub update_mode: crate::update::UpdateMode,
    /// Random, never sent: decides whether this install is within a release's
    /// rollout percent.
    #[serde(default)]
    pub update_seed: Option<u32>,
    /// The version that last ran, to notice the first start of a new one.
    #[serde(default)]
    pub last_version: Option<String>,
    /// Stable versions, or beta ones first.
    #[serde(default)]
    pub update_channel: crate::update::UpdateChannel,
    /// A version that did not start here; it is not offered again.
    #[serde(default)]
    pub skipped_version: Option<String>,
    /// A short sound when a chat message or friend request comes while the
    /// launcher is in front.
    #[serde(default = "on")]
    pub chat_sound: bool,
    /// A system notification for one while the launcher is not in front.
    #[serde(default = "on")]
    pub chat_notifications: bool,
    /// Opt-in sharing of the public multiplayer server address in friends presence.
    #[serde(default)]
    pub friends_share_server: bool,
    /// A system notification to the owner when a friend wakes a world kept
    /// open.
    #[serde(default = "on")]
    pub wake_notifications: bool,
    #[serde(default = "on")]
    pub launcher_account_offline: bool,
    /// The same for the profiles without an account.
    #[serde(default = "on")]
    pub notoken_offline: bool,
    /// The screen opened at start.
    #[serde(default)]
    pub start_view: StartView,
    /// The last screen opened among the start views, for `StartView::Last`.
    /// Never `Last` itself.
    #[serde(default, deserialize_with = "remembered_view")]
    pub last_view: StartView,
    /// The start page feed.
    #[serde(default)]
    pub feed: FeedSettings,
    /// Worlds with friends connect through the relay only, never directly,
    /// so other players do not learn this computer's address.
    #[serde(default)]
    pub worlds_relay_only: bool,
    /// The theme and what holds for every theme.
    #[serde(default)]
    pub appearance: crate::appearance::Appearance,
    /// The first start: welcome, «Where to start» and hints.
    #[serde(default)]
    pub onboarding: Onboarding,
    /// Voice calls with friends.
    #[serde(default)]
    pub voice: VoiceSettings,
    /// Rooms whose world opening is told in a notification (worlds::watch).
    #[serde(default)]
    pub worlds_watch: Vec<String>,
    /// What closing the main window does.
    #[serde(default)]
    pub close_window: CloseWindow,
    /// Closing the window while a world is open to friends asks first; false
    /// once the player chose to remember «keep it open».
    #[serde(default = "on")]
    pub ask_when_hosting: bool,
    /// The launcher starts with the system, into the tray (`autostart`).
    #[serde(default)]
    pub start_with_system: bool,
    /// The running game shows in the player's Discord status.
    #[serde(default = "on")]
    pub discord_presence: bool,
    /// The status also names the build; off unless the player turns it on.
    #[serde(default)]
    pub discord_build_name: bool,
    /// The status also names the server; off unless the player turns it on.
    #[serde(default)]
    pub discord_server: bool,
    /// The status also shows the last advancement for 10 minutes;
    /// off unless the player turns it on.
    #[serde(default)]
    pub discord_advancement: bool,
    /// Before an installation's first start, Minecraft's accessibility screen is
    /// skipped when no screen reader is on.
    #[serde(default = "on")]
    pub skip_accessibility_screen: bool,
    /// Shared game settings between installations: on unless turned off.
    #[serde(default)]
    pub game_settings: crate::game_settings::Choice,
    /// The creator's code this launcher came by: from
    /// the installer's or the AppImage's file name, read once. Told to the creator
    /// program once at install and once at the launcher account's first game, only
    /// while the statistics are on. A value not of a code's form is never used.
    #[serde(default)]
    pub creator_code: Option<String>,
    /// The short link this launcher's file came by:
    /// from the installer's or the AppImage's file name, read once, the first one
    /// kept. Sent with a newcomer's steps, only while the statistics are on.
    #[serde(default)]
    pub link_code: Option<String>,
    /// The install was told (or there was nothing to tell).
    #[serde(default)]
    pub creator_install_told: bool,
    /// A first game was told.
    #[serde(default)]
    pub creator_play_told: bool,
    /// The player's labels for installations.
    #[serde(
        default,
        deserialize_with = "crate::shelf::read_labels",
        skip_serializing_if = "Vec::is_empty"
    )]
    pub instance_labels: Vec<crate::shelf::InstanceLabel>,
    /// The groups folded in the list of installations; `""` is the
    /// section without a group.
    #[serde(
        default,
        deserialize_with = "crate::shelf::read_collapsed",
        skip_serializing_if = "Vec::is_empty"
    )]
    pub collapsed_groups: Vec<String>,
}

/// What closing the main window does.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Default)]
#[serde(rename_all = "snake_case")]
pub enum CloseWindow {
    /// Not chosen yet: the first close asks.
    #[default]
    Ask,
    /// The launcher stays in the tray: chats, requests and worlds still come.
    Tray,
    /// The launcher ends, unless a game or a world still runs.
    Quit,
}

impl CloseWindow {
    pub const ALL: [Self; 3] = [Self::Ask, Self::Tray, Self::Quit];

    pub fn as_str(self) -> &'static str {
        match self {
            Self::Ask => "ask",
            Self::Tray => "tray",
            Self::Quit => "quit",
        }
    }

    /// One of the closed set of names; anything else is `None`.
    pub fn parse(value: &str) -> Option<Self> {
        Self::ALL.into_iter().find(|close| close.as_str() == value)
    }
}

/// An unknown or damaged value in `settings.json` asks again.
impl<'de> Deserialize<'de> for CloseWindow {
    fn deserialize<D: serde::Deserializer<'de>>(deserializer: D) -> Result<Self, D::Error> {
        let value = serde_json::Value::deserialize(deserializer)?;
        Ok(value.as_str().and_then(Self::parse).unwrap_or_default())
    }
}

fn on() -> bool {
    true
}

fn default_metered_warn_mib() -> u32 {
    crate::traffic::DEFAULT_WARN_MIB
}

fn default_backup_keep() -> u32 {
    crate::backup::DEFAULT_KEEP
}

impl Default for Settings {
    fn default() -> Self {
        Self {
            schema_version: SCHEMA_VERSION,
            theme: Theme::default(),
            during_game_mode: DuringGameMode::default(),
            selected_instance_id: None,
            default_max_heap_mib: None,
            default_resolution: Resolution::default(),
            java_provider: JavaProvider::default(),
            language: Language::default(),
            backup_after_play: false,
            backup_keep: default_backup_keep(),
            metered: false,
            metered_warn_mib: default_metered_warn_mib(),
            monthly_limit_mib: 0,
            default_fullscreen: false,
            default_open_console: false,
            default_compat: false,
            default_phone_resolution: Default::default(),
            install_id: None,
            stats: true,
            stats_notice_seen: false,
            stats_notice_read: 0,
            download_source: crate::mirror::DownloadSource::Automatic,
            public_mirrors: true,
            server_route: automatic_route(),
            update_mode: crate::update::UpdateMode::Auto,
            update_seed: None,
            last_version: None,
            update_channel: crate::update::UpdateChannel::Stable,
            skipped_version: None,
            chat_sound: true,
            chat_notifications: true,
            friends_share_server: false,
            wake_notifications: true,
            launcher_account_offline: true,
            notoken_offline: true,
            start_view: StartView::Feed,
            last_view: StartView::Feed,
            feed: FeedSettings::default(),
            worlds_relay_only: false,
            appearance: crate::appearance::Appearance::default(),
            onboarding: Onboarding::default(),
            voice: VoiceSettings::default(),
            worlds_watch: Vec::new(),
            close_window: CloseWindow::Ask,
            ask_when_hosting: true,
            start_with_system: false,
            discord_presence: true,
            discord_build_name: false,
            discord_server: false,
            discord_advancement: false,
            skip_accessibility_screen: true,
            game_settings: crate::game_settings::Choice::default(),
            creator_code: None,
            link_code: None,
            creator_install_told: false,
            creator_play_told: false,
            instance_labels: Vec::new(),
            collapsed_groups: Vec::new(),
        }
    }
}

/// The signed-in account's non-secret identity. Tokens live only in the OS
/// credential vault under `vault_key`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct AccountRecord {
    pub profile_id: String,
    pub profile_name: String,
    pub vault_key: String,
}

/// A local player name for Minecraft's demo, playable without an account.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct NoTokenRecord {
    pub id: String,
    pub name: String,
}

/// The launcher account signed in on this computer: who it is, never
/// a token (the refresh token is in the OS credential vault).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct LauncherAccountRecord {
    pub id: String,
    pub nick: String,
    #[serde(default)]
    pub email_verified: bool,
}

/// Who plays: a Microsoft account (by Minecraft profile ID), a no-token
/// profile, or the launcher account.
#[derive(Debug, Clone, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum ProfileRef {
    Microsoft {
        id: String,
    },
    #[serde(rename = "notoken")]
    NoToken {
        id: String,
    },
    Launcher {
        id: String,
    },
}

/// `accounts.json`
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct AccountsFile {
    pub schema_version: u64,
    /// The single account of launchers before moved into `accounts` on load.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub active: Option<AccountRecord>,
    /// Before `active` could not be signed out yet.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub sign_out_pending: bool,
    /// Saved Microsoft accounts, in the order they were added.
    #[serde(default)]
    pub accounts: Vec<AccountRecord>,
    #[serde(default)]
    pub notoken_profiles: Vec<NoTokenRecord>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub launcher_account: Option<LauncherAccountRecord>,
    /// The profile installations play as unless they name another one.
    #[serde(default)]
    pub default_profile: Option<ProfileRef>,
    /// Accounts whose vault credential could not be deleted at sign-out (doc 03):
    /// retried at start and never restored.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub pending_sign_outs: Vec<AccountRecord>,
}

impl Default for AccountsFile {
    fn default() -> Self {
        Self {
            schema_version: SCHEMA_VERSION,
            active: None,
            sign_out_pending: false,
            accounts: Vec::new(),
            notoken_profiles: Vec::new(),
            launcher_account: None,
            default_profile: None,
            pending_sign_outs: Vec::new(),
        }
    }
}

impl AccountsFile {
    /// Moves the single account of the earlier format into the account list.
    pub fn migrated(mut self) -> Self {
        if let Some(active) = self.active.take() {
            if self.sign_out_pending {
                self.pending_sign_outs.push(active);
            } else if !self
                .accounts
                .iter()
                .any(|a| a.profile_id == active.profile_id)
            {
                self.default_profile.get_or_insert(ProfileRef::Microsoft {
                    id: active.profile_id.clone(),
                });
                self.accounts.push(active);
            }
        }
        self.sign_out_pending = false;
        self
    }

    /// Whether `profile` names a saved account or profile.
    pub fn contains(&self, profile: &ProfileRef) -> bool {
        match profile {
            ProfileRef::Microsoft { id } => self.accounts.iter().any(|a| a.profile_id == *id),
            ProfileRef::NoToken { id } => self.notoken_profiles.iter().any(|p| p.id == *id),
            ProfileRef::Launcher { id } => {
                self.launcher_account.as_ref().is_some_and(|a| a.id == *id)
            }
        }
    }

    /// Forgets a removed account or profile, and the default if it named it.
    pub fn remove(&mut self, profile: &ProfileRef) {
        match profile {
            ProfileRef::Microsoft { id } => self.accounts.retain(|a| a.profile_id != *id),
            ProfileRef::NoToken { id } => self.notoken_profiles.retain(|p| p.id != *id),
            ProfileRef::Launcher { id } => {
                if self.launcher_account.as_ref().is_some_and(|a| a.id == *id) {
                    self.launcher_account = None;
                }
            }
        }
        if self.default_profile.as_ref() == Some(profile) {
            // Another of the player's own names plays by default, if there is one.
            self.default_profile = self
                .launcher_account
                .as_ref()
                .map(|a| ProfileRef::Launcher { id: a.id.clone() })
                .or_else(|| {
                    self.accounts.first().map(|a| ProfileRef::Microsoft {
                        id: a.profile_id.clone(),
                    })
                })
                .or_else(|| {
                    self.notoken_profiles
                        .first()
                        .map(|p| ProfileRef::NoToken { id: p.id.clone() })
                });
        }
    }
}

/// Persistent installation health, separate from operation progress (doc 06).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Default)]
#[serde(rename_all = "snake_case")]
pub enum InstallationHealth {
    #[default]
    NotInstalled,
    Ready,
    NeedsVerification,
    RepairRequired,
    Unsupported,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum OperationKind {
    Install,
    Repair,
    Launch,
    /// Copying the launcher data to another folder.
    Relocate,
    /// Making or deleting a backup.
    Backup,
    /// Restoring a backup.
    Restore,
    /// Duplicating an installation.
    Duplicate,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Outcome {
    Succeeded,
    Failed,
    Cancelled,
    Interrupted,
}

/// The last terminal result recorded for an instance.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct LastResult {
    pub kind: OperationKind,
    pub outcome: Outcome,
    pub finished_at: DateTime<Utc>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub error_code: Option<ErrorCode>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub exit_code: Option<i32>,
    /// Advancements the game took, for a game.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub advancements: Option<u16>,
}

/// `instances/<uuid>/instance.json`: the user-facing instance definition and a
/// derived health summary. `install.lock.json` is authoritative for installation.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct InstanceFile {
    pub schema_version: u64,
    pub id: InstanceId,
    pub display_name: String,
    /// Immutable for the instance's lifetime.
    pub version_id: String,
    /// Null for a draft until initial resolution pins a verified descriptor.
    pub manifest_sha1: Option<Sha1>,
    pub created_at: DateTime<Utc>,
    #[serde(default)]
    pub last_played_at: Option<DateTime<Utc>>,
    /// Seconds this installation's games were open, all together.
    #[serde(default, skip_serializing_if = "is_zero_u64")]
    pub played_seconds: u64,
    pub max_heap_mib: u32,
    /// The memory is chosen before each launch from this computer's memory
    /// and the mods in the game folder; `max_heap_mib` is kept for
    /// when the player sets it again. Off for installations from before it.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub memory_auto: bool,
    pub resolution: Resolution,
    #[serde(default)]
    pub health: InstallationHealth,
    #[serde(default)]
    pub last_result: Option<LastResult>,
    /// The private Java runtime of the last verified install or repair; display
    /// only (the lock is authoritative).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub java: Option<InstalledJava>,
    /// The mod loader and loader version; immutable like the game version
    /// None for vanilla.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub loader: Option<LoaderChoice>,
    /// LiteLoader next to Forge: the pinned build whose jar the launcher
    /// keeps in `mods/`, where Forge loads it. None without it.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub liteloader: Option<String>,
    /// The player's own jar mods, laid over the game's jar after the
    /// loader's parts, in this order; their files are in the folder's `jarmods/`.
    #[serde(
        default,
        deserialize_with = "crate::jar_mods::read_lenient",
        skip_serializing_if = "Vec::is_empty"
    )]
    pub jar_mods: Vec<crate::jar_mods::OwnJarMod>,
    /// The user's own notes about the installation.
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub notes: String,
    /// A provider for the private runtime that the next install or repair
    /// switches to; cleared once the lock records it.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub java_provider: Option<JavaProvider>,
    /// The user's own Java, used instead of the private runtime.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub custom_java: Option<CustomJava>,
    /// A newer Java than the version declares, for mods built for it: the
    /// private runtime of this major after the next repair. None keeps the
    /// version's own.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub java_major: Option<u16>,
    /// What "Smooth play" changed, until it is turned off.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub smooth: Option<crate::smooth::SmoothRecord>,
    /// The player turned "Smooth play" off here: it never turns itself on again.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub smooth_declined: bool,
    /// What "Gamepad" added, until it is turned off.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub gamepad: Option<crate::gamepad::GamepadRecord>,
    /// NVIDIA's RTX Remix: an installation made for it; its jar is in the
    /// launcher's own files and loaded from there.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub rtx: Option<crate::rtx::Record>,
    /// How the last counted game of this installation ran, on this computer only.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub frames: Option<crate::frames::FrameSample>,
    /// "Stop the broken thing" (variant C): the player turned the guard on after a
    /// crash in a world; the game then starts with it while the pinned mod has it.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub guard: bool,
    /// What the guard stopped in the last game that stopped anything, until the player
    /// has seen it or turns the guard off.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub guarded: Option<crate::guard::Guarded>,
    /// What our skins mod goes without after it crashed the game here.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub skins_eased: Option<crate::skins_ease::Record>,
    /// OpenGL or Vulkan for 26.2+.
    #[serde(default, skip_serializing_if = "crate::graphics::Record::is_empty")]
    pub graphics: crate::graphics::Record,
    /// Compatibility mode: Mesa's OpenGL; only the player turns it on.
    #[serde(default, skip_serializing_if = "crate::compat::Record::is_off")]
    pub compat: crate::compat::Record,
    /// The mod sandbox: off unless the player turned it on.
    #[serde(default, skip_serializing_if = "crate::sandbox::Record::is_default")]
    pub sandbox: crate::sandbox::Record,
    /// Extra JVM options as the user typed them, added after the version's own.
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub jvm_arguments: String,
    /// Who plays this installation; `None` uses the default profile.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub profile: Option<ProfileRef>,
    /// Extra Minecraft (game) arguments as the user typed them.
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub game_arguments: String,
    /// Start the game in fullscreen.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub fullscreen: bool,
    /// Open the console window when the game starts.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub open_console: bool,
    /// "Retina sharpness" turned off by the player on a Mac: the game's window
    /// draws one pixel a point. Only "off" is written.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub retina_off: bool,
    /// The game's resolution on a phone: "auto" by the phone's tier, or a
    /// percent of each side. Only "own" percents are written; junk reads as "auto".
    #[serde(
        default,
        deserialize_with = "crate::phone_resolution::read_lenient",
        skip_serializing_if = "crate::phone_resolution::PhoneResolution::is_auto"
    )]
    pub phone_resolution: crate::phone_resolution::PhoneResolution,
    /// The percent of the phone's screen the last counted game was drawn at; none
    /// on a computer. Junk reads as none.
    #[serde(
        default,
        deserialize_with = "crate::phone_resolution::read_percent",
        skip_serializing_if = "Option::is_none"
    )]
    pub frames_resolution: Option<u8>,
    /// Draw with zink on an Adreno phone (stage 8, `crate::phone_mesa`): the
    /// player's choice; the launcher gives it only where the list offers it.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub zink: bool,
    /// Built-in OpenGL renderer override on Android (`auto` follows `Renderer::for_game`);
    /// kept synchronized with legacy `zink`.
    #[serde(
        default,
        deserialize_with = "crate::launch::phone::PhoneRendererChoice::read_lenient",
        skip_serializing_if = "crate::launch::phone::PhoneRendererChoice::is_auto"
    )]
    pub phone_renderer: crate::launch::phone::PhoneRendererChoice,
    /// Add Fenek Skins to the game where a jar exists for it. On
    /// by default: a file without the field, from before it, reads as on, and
    /// only "off" is written.
    #[serde(default = "launcher_skins_default", skip_serializing_if = "is_on")]
    pub launcher_skins: bool,
    /// This installation keeps its own game settings instead of the shared ones
    /// only "own" is written.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub own_game_settings: bool,
    /// A room instance: made by the world flow for one room of worlds with
    /// friends, launched only into that room, never with the
    /// player's typed arguments.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub world_room: Option<String>,
    /// The build of a catalog server this installation plays: made
    /// by Play of that server, brought to the build's newest version before
    /// each join, with the mods the server bans kept off.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub server_build: Option<ServerBuildLink>,
    /// The picture the installation shows in lists; none lets the
    /// launcher choose one from its version and loader.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub icon: Option<InstanceIcon>,
    /// The group the list shows it in; empty is none.
    #[serde(
        default,
        deserialize_with = "crate::shelf::read_group",
        skip_serializing_if = "String::is_empty"
    )]
    pub group: String,
    /// The ids of the player's labels it carries, at most three.
    #[serde(
        default,
        deserialize_with = "crate::shelf::read_instance_labels",
        skip_serializing_if = "Vec::is_empty"
    )]
    pub labels: Vec<String>,
    /// Which of memory, window size and fullscreen follow "Shared for installations"
    /// the fields above then hold the shared values, so a launcher from
    /// before it still plays them. None in a file from before settled at load.
    #[serde(
        default,
        deserialize_with = "read_shared",
        skip_serializing_if = "Option::is_none"
    )]
    pub shared: Option<SharedSettings>,
}

/// The installation settings that follow the shared ones: true is shared,
/// false is the installation's own value.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct SharedSettings {
    #[serde(default)]
    pub memory: bool,
    #[serde(default)]
    pub resolution: bool,
    #[serde(default)]
    pub fullscreen: bool,
    /// "Open the console when the game starts". A file from before it reads as
    /// shared: its installations had the shared value, off.
    #[serde(default = "follows")]
    pub console: bool,
    /// Compatibility mode; a file from before it follows the shared one,
    /// which was off like every installation's.
    #[serde(default = "follows")]
    pub compat: bool,
    /// The game's resolution on a phone; a file from before it follows the shared
    /// one, "auto" like every installation's.
    #[serde(default = "follows")]
    pub phone_resolution: bool,
}

fn follows() -> bool {
    true
}

/// `instance.json`'s shared settings, read leniently: junk reads as a file from
/// before and is settled again from the values, never losing the installation.
fn read_shared<'de, D: serde::Deserializer<'de>>(
    deserializer: D,
) -> Result<Option<SharedSettings>, D::Error> {
    let value = serde_json::Value::deserialize(deserializer)?;
    Ok(value
        .is_object()
        .then(|| serde_json::from_value(value).ok())
        .flatten())
}

impl SharedSettings {
    pub const ALL: Self = Self {
        memory: true,
        resolution: true,
        fullscreen: true,
        console: true,
        compat: true,
        phone_resolution: true,
    };
}

/// A catalog server's build an installation plays.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ServerBuildLink {
    /// The server's number in the catalog of servers.
    pub server: String,
    /// The build's number on its card, 1 to 4.
    pub build: u8,
    /// What the player last agreed to install: a later version that brings
    /// more mods or much more to download asks again.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub agreed: Option<BuildAgreed>,
}

/// A version of a server's build the player agreed to.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct BuildAgreed {
    pub version: String,
    pub mods: u32,
    pub bytes: u64,
}

/// An installation's own picture.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "camelCase")]
pub enum InstanceIcon {
    /// One of the launcher's pixel pictures, by its key, on a ground colour
    /// (`#rrggbb`).
    #[serde(rename_all = "camelCase")]
    Art { key: String, ground: String },
    /// The player's own picture or a world's, kept as `icon.png` beside
    /// `instance.json`; the hash names the version of the file.
    #[serde(rename_all = "camelCase")]
    Picture { sha256: String },
}

fn launcher_skins_default() -> bool {
    true
}

fn is_on(value: &bool) -> bool {
    *value
}

impl InstanceFile {
    /// "Minecraft 1.21.1", or "Minecraft 1.21.1 · Fabric 0.16.14" with a loader;
    /// for logs and records, not translated.
    pub fn version_label(&self) -> String {
        match &self.loader {
            Some(loader) => format!(
                "Minecraft {} · {} {}",
                self.version_id,
                loader.kind.name(),
                loader.version
            ),
            None => format!("Minecraft {}", self.version_id),
        }
    }

    /// The player's switch "Launcher skins": turning it on also ends what the launcher took
    /// from the mod after its crash.
    pub fn turn_launcher_skins(&mut self, on: bool) {
        self.launcher_skins = on;
        if on {
            self.skins_eased = None;
        }
    }

    /// Whether the launcher starts this installation without its skins mod after the mod's
    /// crash, though the player has it on.
    pub fn without_skins_mod(&self) -> bool {
        self.skins_eased
            .as_ref()
            .is_some_and(|record| record.step == crate::skins_ease::Step::All)
    }

    /// Effective Android OpenGL renderer choice, honoring legacy `zink: true` files
    /// written before `phone_renderer` existed.
    pub fn effective_phone_renderer(&self) -> crate::launch::phone::PhoneRendererChoice {
        use crate::launch::phone::PhoneRendererChoice;
        if self.phone_renderer.is_auto() && self.zink {
            PhoneRendererChoice::Zink
        } else {
            self.phone_renderer
        }
    }

    /// Sets the Android OpenGL renderer choice and keeps legacy `zink` in sync.
    pub fn set_phone_renderer(&mut self, choice: crate::launch::phone::PhoneRendererChoice) {
        self.phone_renderer = choice;
        self.zink = choice == crate::launch::phone::PhoneRendererChoice::Zink;
    }
}

/// A Java installation the user chose for an installation.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct CustomJava {
    pub path: std::path::PathBuf,
    /// What the Java reported when it was chosen.
    pub java_version: String,
    pub major: u16,
    /// Compatibility warnings the user accepted.
    #[serde(default)]
    pub accepted: Vec<JavaIssue>,
}

/// Why a Java may not suit a game version.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum JavaIssue {
    /// Older than the version the game was built for: it will not start.
    Older,
    /// Newer: recent versions usually run, older versions and mod loaders often do not.
    Newer,
    /// Built for another processor architecture.
    Architecture,
}

/// Which private Java runtime an installation uses, for display.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct InstalledJava {
    pub provider: JavaProvider,
    pub major: u16,
    /// Provider release label, e.g. `21.0.7` or `jdk-21.0.12.1+1`.
    pub release: String,
    /// One of the phone's own Javas (25 in the APK, 8, 17 and 21 downloaded);
    /// `provider` then means nothing, as Settings → Java has no choice on a phone.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub phone: bool,
}

impl InstalledJava {
    pub fn from_lock(runtime: &LockedRuntime) -> Option<Self> {
        let phone = runtime.provider == crate::runtime::app::PROVIDER;
        Some(Self {
            provider: if phone {
                JavaProvider::default()
            } else {
                JavaProvider::parse(&runtime.provider)?
            },
            major: runtime.major,
            release: runtime.release_name.clone(),
            phone,
        })
    }
}

/// Locked descriptor identity.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct LockedDescriptor {
    pub url: String,
    pub sha1: Sha1,
}

/// Locked private Java runtime identity.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct LockedRuntime {
    pub provider: String,
    pub release_name: String,
    pub major: u16,
    pub image_type: ImageType,
    pub archive_url: String,
    pub archive_sha256: Sha256,
    pub archive_size: u64,
    /// SHA-256 of the canonical extracted-tree receipt document.
    pub tree_receipt_sha256: Sha256,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ArtifactRole {
    Client,
    Library,
    AssetIndex,
    AssetObject,
    LoggingConfig,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum HashAlgorithm {
    Sha1,
    Sha256,
}

/// One verified managed artifact.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct LockedArtifact {
    pub role: ArtifactRole,
    /// Path relative to DATA_ROOT, using `/` separators.
    pub path: String,
    pub size: u64,
    pub algorithm: HashAlgorithm,
    pub digest: String,
    pub url: String,
    /// Original Maven coordinate or logical name, kept as provenance only.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub provenance: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct LockedAssetIndex {
    pub id: String,
    pub sha1: Sha1,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct LockedLogging {
    pub id: String,
    pub sha1: Sha1,
    pub argument: String,
}

/// `instances/<uuid>/install.lock.json`: the authoritative completed installation
/// generation. Contains no tokens and no launch command.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct InstallLock {
    pub schema_version: u64,
    pub instance_id: InstanceId,
    pub version_id: String,
    pub descriptor: LockedDescriptor,
    pub java_major: u16,
    pub os: TargetOs,
    pub arch: TargetArch,
    pub runtime: LockedRuntime,
    /// Ordered classpath entries, relative to DATA_ROOT.
    pub classpath: Vec<String>,
    pub asset_index: LockedAssetIndex,
    #[serde(default)]
    pub logging: Option<LockedLogging>,
    pub artifacts: Vec<LockedArtifact>,
    /// The mod loader of a loader installation.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub loader: Option<LockedLoader>,
    pub validated_at: DateTime<Utc>,
    pub complete: bool,
}

/// The resolved mod loader of an installation.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct LockedLoader {
    pub kind: LoaderKind,
    pub version: String,
    /// SHA-1 of the stored loader manifest the plan derives from.
    pub manifest_sha1: Sha1,
    /// Files the loader's installer produced (unpacked or built by its
    /// processors), verified after it ran. Their `url` is empty.
    #[serde(default)]
    pub generated: Vec<LockedArtifact>,
}

impl LockedLoader {
    pub fn choice(&self) -> LoaderChoice {
        LoaderChoice {
            kind: self.kind,
            version: self.version.clone(),
        }
    }
}

#[allow(clippy::trivially_copy_pass_by_ref)]
fn is_zero_u64(value: &u64) -> bool {
    *value == 0
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn settings_defaults_fill_missing_fields() {
        let settings: Settings = serde_json::from_str(r#"{"schemaVersion":1}"#).unwrap();
        assert_eq!(settings, Settings::default());
        assert_eq!(settings.during_game_mode, DuringGameMode::UnloadAndReturn);
        let closing: Settings =
            serde_json::from_str(r#"{"schemaVersion":1,"duringGameMode":"close_launcher"}"#)
                .unwrap();
        assert_eq!(closing.during_game_mode, DuringGameMode::CloseLauncher);
        assert_eq!(settings.language.as_str(), "en", "English unless chosen");
        let arabic: Settings =
            serde_json::from_str(r#"{"schemaVersion":1,"language":"ar"}"#).unwrap();
        assert_eq!(arabic.language.as_str(), "ar");
        let broken: Settings =
            serde_json::from_str(r#"{"schemaVersion":1,"language":"../x"}"#).unwrap();
        assert_eq!(broken.language.as_str(), "en", "a bad tag means English");
        assert_eq!(settings.server_route, "automatic");
        for (text, read) in [
            (r#""cn""#, "cn"),
            (r#""cloudflare""#, "cloudflare"),
            (r#""CN""#, "automatic"),
            (r#""upd""#, "automatic"),
            (r#""cn.evil.com""#, "automatic"),
            ("7", "automatic"),
            ("null", "automatic"),
            (r#"{"edge":"cn"}"#, "automatic"),
        ] {
            let settings: Settings =
                serde_json::from_str(&format!(r#"{{"schemaVersion":1,"serverRoute":{text}}}"#))
                    .unwrap();
            assert_eq!(settings.server_route, read, "{text}");
        }
    }

    #[test]
    fn start_view_is_a_closed_set_and_junk_reads_as_feed() {
        let default: Settings = serde_json::from_str(r#"{"schemaVersion":1}"#).unwrap();
        assert_eq!(default.start_view, StartView::Feed);
        assert_eq!(default.last_view, StartView::Feed);
        for view in StartView::ALL {
            let json = format!(r#"{{"schemaVersion":1,"startView":"{}"}}"#, view.as_str());
            let read: Settings = serde_json::from_str(&json).unwrap();
            assert_eq!(read.start_view, view);
        }
        for junk in [
            r#""Home""#,
            "\"\"",
            r#""../feed""#,
            r#""feed ""#,
            r#""settings""#,
            r#""about""#,
            "42",
            "null",
            "true",
            r#"["home"]"#,
            r#"{"view":"home"}"#,
        ] {
            let json = format!(r#"{{"schemaVersion":1,"startView":{junk},"lastView":{junk}}}"#);
            let read: Settings = serde_json::from_str(&json).unwrap();
            assert_eq!(read.start_view, StartView::Feed, "{junk}");
            assert_eq!(read.last_view, StartView::Feed, "{junk}");
        }
        // `last` is a start view, not a remembered screen.
        let last: Settings =
            serde_json::from_str(r#"{"schemaVersion":1,"startView":"last","lastView":"last"}"#)
                .unwrap();
        assert_eq!(last.start_view, StartView::Last);
        assert_eq!(last.last_view, StartView::Feed);
    }

    #[test]
    fn onboarding_default_and_junk_reads_as_default() {
        let default: Settings = serde_json::from_str(r#"{"schemaVersion":1}"#).unwrap();
        assert_eq!(default.onboarding, Onboarding::default());
        assert!(!default.onboarding.welcome_done && !default.onboarding.checklist);
        for junk in [
            "null",
            "7",
            r#""done""#,
            "[]",
            r#"{"welcomeDone":"yes","checklist":1,"done":"mod","hintsSeen":{"a":1}}"#,
            r#"{"done":[1,null,{"a":1},"<script>"],"hintsSeen":["feed",7]}"#,
        ] {
            let json = format!(r#"{{"schemaVersion":1,"theme":"dark","onboarding":{junk}}}"#);
            let read: Settings = serde_json::from_str(&json).unwrap();
            assert_eq!(read.onboarding, Onboarding::default(), "{junk}");
            assert_eq!(read.theme, Theme::Dark, "{junk}");
        }
        let many = vec!["\"theme\""; 10_000].join(",");
        let read: Settings = serde_json::from_str(
            r#"{"schemaVersion":1,"onboarding":{"welcomeDone":true,"checklist":true,
            "done":["world","mod","world","bogus","theme"],"hintsSeen":["skins","mods","skins"],"future":1}}"#,
        )
        .unwrap();
        assert_eq!(
            read.onboarding,
            Onboarding {
                welcome_done: true,
                checklist: true,
                done: vec![
                    OnboardingTask::Mod,
                    OnboardingTask::World,
                    OnboardingTask::Theme
                ],
                hints_seen: vec![HintScreen::Mods, HintScreen::Skins],
            }
        );
        // A long list is read only so far.
        let long: Settings = serde_json::from_str(&format!(
            r#"{{"schemaVersion":1,"onboarding":{{"done":[{many},"skin"]}}}}"#
        ))
        .unwrap();
        assert_eq!(long.onboarding.done, [OnboardingTask::Theme]);
        let json = serde_json::to_value(&read).unwrap();
        assert_eq!(json["onboarding"]["welcomeDone"], true);
        assert_eq!(
            json["onboarding"]["done"],
            serde_json::json!(["mod", "world", "theme"])
        );
        assert_eq!(
            json["onboarding"]["hintsSeen"],
            serde_json::json!(["mods", "skins"])
        );
        let back: Settings = serde_json::from_value(json).unwrap();
        assert_eq!(back.onboarding, read.onboarding);
    }

    #[test]
    fn feed_settings_default_and_junk_reads_as_default() {
        let default: Settings = serde_json::from_str(r#"{"schemaVersion":1}"#).unwrap();
        assert_eq!(default.feed, FeedSettings::default());
        assert!(default.feed.enabled && default.feed.snapshots);
        assert!(default.feed.machine_translation && !default.feed.shorts);
        assert_eq!(default.feed.start_tab, FeedStartTab::All);
        assert_eq!(default.feed.last_tab, FeedTab::All);
        assert_eq!(default.feed.player, PlayerMode::Window);
        assert!(default.feed.video_languages.is_empty());
        assert!(default.feed.hidden.is_empty());
        assert!(!default.feed.live_notifications);
        assert!(
            default.feed.for_you_resume
                && default.feed.for_you_mods
                && default.feed.for_you_servers
                && default.feed.for_you_channels
                && default.feed.for_you_tip
        );
        for junk in [
            "null",
            "7",
            r#""feed""#,
            "[]",
            r#"{"enabled":"no","startTab":"bogus","lastTab":9,"snapshots":1,"shorts":null,"player":"popup","videoLanguage":"xx","videoLanguages":"ru","hidden":"videos","machineTranslation":[],"liveNotifications":"yes","modUpdates":"no","friends":0,"friendsSignIn":"x","worldBackups":"off","memories":{},"alerts":"no","week":[],"forYouResume":"no","forYouMods":1,"forYouServers":null,"forYouChannels":[],"forYouTip":{}}"#,
            r#"{"player":{"x":1},"videoLanguage":["ru"],"videoLanguages":[1,null,"<script>","xx"],"hidden":[1,null,{"a":1},"<script>"]}"#,
        ] {
            let json = format!(r#"{{"schemaVersion":1,"theme":"dark","feed":{junk}}}"#);
            let read: Settings = serde_json::from_str(&json).unwrap();
            assert_eq!(read.feed, FeedSettings::default(), "{junk}");
            assert_eq!(read.theme, Theme::Dark, "{junk}");
        }
        // Legacy videoLanguage migrates cleanly when videoLanguages is absent.
        let legacy: Settings =
            serde_json::from_str(r#"{"schemaVersion":1,"feed":{"videoLanguage":"ar"}}"#).unwrap();
        assert_eq!(legacy.feed.video_languages, vec!["ar"]);
        let legacy_ui: Settings =
            serde_json::from_str(r#"{"schemaVersion":1,"feed":{"videoLanguage":"ui"}}"#).unwrap();
        assert!(legacy_ui.feed.video_languages.is_empty());

        let read: Settings = serde_json::from_str(
            r#"{"schemaVersion":1,"feed":{"enabled":false,"startTab":"last","lastTab":"mine","snapshots":false,"videoLanguages":["ru","en","uk","ru","bogus","pt-BR"],
            "shorts":true,"machineTranslation":false,"player":"browser","liveNotifications":true,"modUpdates":false,"friends":false,"friendsSignIn":false,"worldBackups":false,"memories":false,"alerts":false,"week":false,
            "forYouResume":false,"forYouMods":false,"forYouServers":false,"forYouChannels":false,"forYouTip":false,
            "hidden":["videos","news","videos","bogus","streams"],"future":1}}"#,
        )
        .unwrap();
        assert_eq!(
            read.feed,
            FeedSettings {
                enabled: false,
                start_tab: FeedStartTab::Last,
                last_tab: FeedTab::Mine,
                snapshots: false,
                video_languages: vec![
                    "ru".to_owned(),
                    "en".to_owned(),
                    "uk".to_owned(),
                    "pt-BR".to_owned(),
                ],
                shorts: true,
                machine_translation: false,
                player: PlayerMode::Browser,
                hidden: vec![FeedBlock::News, FeedBlock::Videos, FeedBlock::Streams],
                live_notifications: true,
                mod_updates: false,
                friends: false,
                friends_sign_in: false,
                world_backups: false,
                memories: false,
                alerts: false,
                week: false,
                for_you_resume: false,
                for_you_mods: false,
                for_you_servers: false,
                for_you_channels: false,
                for_you_tip: false,
            }
        );
        let json = serde_json::to_value(&read).unwrap();
        assert_eq!(
            json["feed"]["videoLanguages"],
            serde_json::json!(["ru", "en", "uk", "pt-BR"])
        );
        assert_eq!(json["feed"]["startTab"], "last");
        assert_eq!(json["feed"]["lastTab"], "mine");
        assert_eq!(json["feed"]["liveNotifications"], true);
        assert_eq!(
            json["feed"]["hidden"],
            serde_json::json!(["news", "videos", "streams"])
        );
        let back: Settings = serde_json::from_value(json).unwrap();
        assert_eq!(back.feed, read.feed);
    }

    #[test]
    fn start_view_round_trips() {
        let settings = Settings {
            start_view: StartView::Last,
            last_view: StartView::Account,
            ..Settings::default()
        };
        let json = serde_json::to_value(&settings).unwrap();
        assert_eq!(json["startView"], "last");
        assert_eq!(json["lastView"], "account");
        let back: Settings = serde_json::from_value(json).unwrap();
        assert_eq!(back, settings);
        for view in StartView::ALL {
            assert_eq!(StartView::parse(view.as_str()), Some(view));
            assert_eq!(serde_json::to_value(view).unwrap(), view.as_str());
        }
        assert_eq!(StartView::parse_remembered("last"), None);
        assert_eq!(StartView::parse_remembered("skins"), Some(StartView::Skins));
    }

    #[test]
    fn language_tags_are_checked_for_form() {
        for good in [
            "en",
            "ru",
            "ar",
            "fil",
            "pt-BR",
            "zh-Hant",
            "zh-Hant-TW",
            "es-419",
        ] {
            assert!(Language::parse(good).is_some(), "{good}");
        }
        for bad in [
            "",
            "e",
            "EN",
            "en_US",
            "en-us",
            "pt-BR-x",
            "zh-hant",
            "en-BR-US",
            "../../etc",
            "en-",
            "-en",
            "abcd",
        ] {
            assert!(Language::parse(bad).is_none(), "{bad}");
        }
    }

    #[test]
    fn draft_instance_serializes_null_manifest_hash() {
        let instance = InstanceFile {
            schema_version: SCHEMA_VERSION,
            id: InstanceId::generate(),
            display_name: "Survival".into(),
            version_id: "1.21.1".into(),
            manifest_sha1: None,
            created_at: Utc::now(),
            last_played_at: None,
            played_seconds: 0,
            max_heap_mib: 4096,
            memory_auto: false,
            resolution: Resolution::default(),
            health: InstallationHealth::NotInstalled,
            last_result: None,
            java: None,
            loader: None,
            jar_mods: Vec::new(),
            liteloader: None,
            notes: String::new(),
            java_provider: None,
            custom_java: None,
            java_major: None,
            smooth: None,
            smooth_declined: false,
            gamepad: None,
            rtx: None,
            frames: None,
            guard: false,
            guarded: None,
            skins_eased: None,
            graphics: Default::default(),
            compat: Default::default(),
            sandbox: Default::default(),
            jvm_arguments: String::new(),
            profile: None,
            game_arguments: String::new(),
            fullscreen: false,
            launcher_skins: true,
            own_game_settings: false,
            world_room: None,
            server_build: None,
            icon: None,
            group: String::new(),
            labels: Vec::new(),
            shared: None,
            open_console: false,
            phone_resolution: Default::default(),
            frames_resolution: None,
            zink: false,
            phone_renderer: Default::default(),
            retina_off: false,
        };
        let json = serde_json::to_value(&instance).unwrap();
        assert!(json["manifestSha1"].is_null());
        assert_eq!(json["health"], "not_installed");
        // On is the default and is not written; a file from before the
        // switch existed reads as on.
        assert!(json.get("launcherSkins").is_none());
        assert!(json.get("phoneRenderer").is_none());
        let back: InstanceFile = serde_json::from_value(json.clone()).unwrap();
        assert_eq!(back, instance);
        // Legacy `zink: true` without `phoneRenderer` resolves to Zink.
        let mut legacy = json.clone();
        legacy["zink"] = serde_json::Value::Bool(true);
        let legacy: InstanceFile = serde_json::from_value(legacy).unwrap();
        assert_eq!(
            legacy.effective_phone_renderer(),
            crate::launch::phone::PhoneRendererChoice::Zink
        );
        let off = InstanceFile {
            launcher_skins: false,
            own_game_settings: false,
            ..instance
        };
        let json = serde_json::to_value(&off).unwrap();
        assert_eq!(json["launcherSkins"], false);
        let back: InstanceFile = serde_json::from_value(json).unwrap();
        assert!(!back.launcher_skins);
    }

    #[test]
    fn account_document_has_no_secret_fields() {
        let accounts = AccountsFile {
            accounts: vec![AccountRecord {
                profile_id: "id".into(),
                profile_name: "Player".into(),
                vault_key: "key".into(),
            }],
            notoken_profiles: vec![NoTokenRecord {
                id: "p".into(),
                name: "Alex".into(),
            }],
            default_profile: Some(ProfileRef::NoToken { id: "p".into() }),
            ..AccountsFile::default()
        };
        // "notoken" names the profiles that have no token.
        let text = serde_json::to_string(&accounts)
            .unwrap()
            .to_lowercase()
            .replace("notoken", "");
        for forbidden in ["token", "secret", "password", "verifier", "code\""] {
            assert!(!text.contains(forbidden), "{forbidden}");
        }
    }

    #[test]
    fn the_single_account_of_the_earlier_format_is_migrated() {
        let record = AccountRecord {
            profile_id: "id".into(),
            profile_name: "Player".into(),
            vault_key: "key".into(),
        };
        let old: AccountsFile = serde_json::from_value(serde_json::json!({
            "schemaVersion": 1,
            "active": {"profileId": "id", "profileName": "Player", "vaultKey": "key"},
            "signOutPending": false
        }))
        .unwrap();
        let new = old.migrated();
        assert_eq!(new.accounts, std::slice::from_ref(&record));
        assert_eq!(
            new.default_profile,
            Some(ProfileRef::Microsoft { id: "id".into() })
        );
        let text = serde_json::to_value(&new).unwrap();
        assert!(text.get("active").is_none() && text.get("signOutPending").is_none());

        let pending = AccountsFile {
            active: Some(record.clone()),
            sign_out_pending: true,
            ..AccountsFile::default()
        }
        .migrated();
        assert!(pending.accounts.is_empty());
        assert_eq!(pending.pending_sign_outs, [record]);

        let mut file = new;
        file.remove(&ProfileRef::Microsoft { id: "id".into() });
        assert!(file.accounts.is_empty() && file.default_profile.is_none());
    }
}
