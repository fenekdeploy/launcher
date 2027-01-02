//! What the launcher counts about its own use (stage 2): runs of the
//! game by version and loader, how they ended and how long they lasted,
//! installs done or failed and at which step, files by source (the origin,
//! our mirror, an edge's cache or the public mirror), the error codes the player saw by section, and a newcomer's
//! first steps. Stage 3 adds `events`: the launcher's updates, the tabs
//! opened, catalog installs by source, modpacks, what a check of the mods
//! found, runs with mods or without, worlds with friends and voice calls.
//! Stage 4 adds the catalog of servers, skins, themes, the feed and speed
//! (the launcher's start, an install's download, the free space), each as
//! ranges.
//! Every key is a fixed word, a version ID or `other`; every number is
//! capped for the day. Nothing names the player, the computer, an
//! installation, a server or a file.
//!
//! Counts wait in memory and join `stats/state.json` at each sending pass
//! (every 10 minutes and at exit), only while the statistics are on; they go
//! as batches of their own, never with the ad counts.

use std::collections::{BTreeMap, BTreeSet};

use chrono::{Datelike, NaiveDate, Weekday};
use serde::{Deserialize, Serialize};

use crate::error::ErrorCode;

/// The service's words (`services/stats/src/model.rs`).
pub const LOADERS: [&str; 15] = [
    "vanilla",
    "fabric",
    "quilt",
    "legacyfabric",
    "forge",
    "neoforge",
    "optifine",
    "liteloader",
    "cleanroom",
    "lwjgl3ify",
    "ornithe",
    "ornithequilt",
    "babric",
    "modloader",
    "labymod",
];
pub const LENGTHS: [&str; 6] = ["0-1", "1-10", "10-30", "30-60", "60-180", "180+"];
pub const INSTALL_STEPS: [&str; 8] = [
    "resolve", "pack", "backup", "files", "java", "loader", "finish", "other",
];
pub const STEPS: [&str; 5] = ["welcome", "account", "install", "launch", "played"];
const ENDINGS: [&str; 4] = ["exit", "crash", "stopped", "failed"];
const INSTALLS: [&str; 2] = ["install", "repair"];
/// Where a file came from: its origin, our mirror, our mirror's
/// copy in an edge's cache, or the public mirror of game files.
pub const SOURCES: [&str; 4] = ["origin", "mirror", "cache", "public"];
pub const SECTIONS: [&str; 6] = ["launch", "install", "account", "mods", "worlds", "other"];
/// Stage 3 (`events`, keyed `<area>:<word>`).
/// `asked_install`: a phone handed the APK to Android's installer (stage 8).
pub const UPDATES: [&str; 9] = [
    "found",
    "downloaded",
    "installed",
    "rolled_back",
    "failed_check",
    "failed_download",
    "failed_install",
    "bad_signature",
    "asked_install",
];
pub const TABS: [&str; 15] = [
    "feed",
    "home",
    "mods",
    "worlds",
    "servers",
    "skins",
    "account",
    "settings",
    "backups",
    "screenshots",
    "themes",
    "diagnostics",
    "reviews",
    "about",
    "earn",
];
pub const CATALOG_KINDS: [&str; 6] = [
    "mod",
    "resourcepack",
    "shader",
    "datapack",
    "world",
    "other",
];
pub const MOD_SOURCES: [&str; 6] = [
    "modrinth",
    "curseforge",
    "packwiz",
    "own",
    "external",
    "other",
];
pub const PACKS: [&str; 7] = [
    "installed",
    "updated",
    "failed",
    // A pack by its code: a new version found at Play, put in by
    // the code, played without, or the code taken back.
    "code_offered",
    "code_updated",
    "code_as_is",
    "code_revoked",
];
pub const CHECKS: [&str; 9] = [
    "missing",
    "wrong",
    "breaks",
    "twice",
    "other_loader",
    "incompatible",
    "name_taken",
    "held",
    "unavailable",
];
pub const GAMES: [&str; 2] = ["modded", "plain"];
/// Worlds with friends: rooms `created`, `hosted`, `joined`, visits that went
/// `direct`, `gave_up`; a single-player world opened to friends and a
/// guest who came into one, counted on its host's launcher.
pub const WORLDS: [&str; 9] = [
    "created",
    "hosted",
    "joined",
    "direct",
    "gave_up",
    "solo_opened",
    "solo_guest",
    "reconnected",
    "fell_back_relay",
];
/// End-of-visit tunnel comfort summary for guest visits >= 30s.
pub const WORLD_QUALITY: [&str; 6] = [
    "relay_smooth",
    "relay_ok",
    "relay_laggy",
    "direct_smooth",
    "direct_ok",
    "direct_laggy",
];
/// Median gameplay RTT buckets (ms) for a guest world visit.
pub const WORLD_RTT: [&str; 5] = ["<50", "50-100", "100-150", "150-250", "250+"];
/// RTT jitter (p95 - p50, ms) buckets for a relayed guest visit.
pub const WORLD_JITTER: [&str; 4] = ["<15", "15-40", "40-100", "100+"];
/// QUIC packet loss (%) buckets for a relayed guest visit.
pub const WORLD_LOSS: [&str; 4] = ["<0.5", "0.5-2", "2-5", "5+"];
/// Why a laggy guest visit was so: what went on at most of its round trips' spikes (the
/// guest's `computer` was busy, the game was `joining`, the world's data kept the line
/// `busy`, or it was `quiet`), a `far` way without spikes, `lost` packets or connections.
pub const WORLD_LAGS: [&str; 6] = ["computer", "joining", "busy", "quiet", "far", "lost"];
/// Whether `word` can be the city of a relay ([`crate::worlds::relays::city_code`]): the
/// service knows which cities we have, so a new one needs no new launcher.
pub fn relay_city_fine(word: &str) -> bool {
    word.len() == 3 && word.bytes().all(|b| b.is_ascii_lowercase())
}
/// What kept a computer from opening or joining a world (`APP_BUSY`): its `own_world` open
/// from the game, a room it is `preparing`, `hosting` or a `guest` in, files of a world
/// `changing`, the same `world_open` already, a taken `port`, or `other` work.
pub const WORLD_BUSY: [&str; 8] = [
    "own_world",
    "preparing",
    "hosting",
    "guest",
    "changing",
    "world_open",
    "port",
    "other",
];
pub const WORLD_REFUSALS: [&str; 9] = [
    "bad_frame",
    "ticket_invalid",
    "not_member",
    "already_connected",
    "connection_closing",
    "wrong_session",
    "room_full",
    "host_busy",
    "unavailable",
];
pub const VOICE: [&str; 8] = [
    "started",
    "connected",
    "direct",
    "left",
    "ended",
    "switched",
    "signed_out",
    "device",
];
pub const VOICE_PROBLEMS: [&str; 15] = [
    "signed_out",
    "email_not_confirmed",
    "network",
    "not_friends",
    "muted",
    "full",
    "too_many",
    "invalid",
    "server",
    "no_microphone",
    "no_speakers",
    "microphone_denied",
    "device_busy",
    "device_gone",
    "device_failed",
];
/// Stage 4: the catalog of servers. What was used that day, each
/// once; what was done with its servers; the catalog's categories looked at.
pub const SERVERS_USED: [&str; 4] = ["listed", "searched", "filtered", "sorted"];
pub const SERVERS: [&str; 5] = ["opened", "played", "joined", "voted", "added"];
pub const SERVER_CATEGORIES: [&str; 13] = [
    "all",
    "minigames",
    "survival",
    "pvp",
    "skyblock",
    "bedwars",
    "rpg",
    "lifesteal",
    "anarchy",
    "prison",
    "creative",
    "modded",
    "economy",
];
/// Why a server of the catalog turned the game away (as for the ads).
pub const SERVER_REFUSALS: [&str; 6] = ["version", "full", "whitelist", "ban", "noanswer", "other"];
/// Skins and capes ("Wardrobe").
pub const SKINS: [&str; 12] = [
    "skin_uploaded",
    "cape_uploaded",
    "animated",
    "kept",
    "wore",
    "removed",
    "by_nick",
    "picture",
    "mc_wore",
    "mc_returned",
    "mc_cape",
    "mc_failed",
];
/// A world kept open for friends ("World on duty"). The host's
/// launcher: switched `on` or `off`, `woken` by a friend, `slept` when empty,
/// `restarted` after a crash or closed when restarts `gave_up`, a `backup`
/// in a long session. A friend's launcher: `wake_asked`, `wake_cancelled`,
/// `wake_failed`. Any hosted world: its server `hung` and was
/// restarted; a friend's game `rejoined` by itself after a restart. Never the
/// world, its room or who woke it.
pub const DUTY: [&str; 12] = [
    "on",
    "off",
    "woken",
    "slept",
    "restarted",
    "gave_up",
    "backup",
    "wake_asked",
    "wake_cancelled",
    "wake_failed",
    "hung",
    "rejoined",
];
/// A day the host's launcher kept a world on duty.
pub const DUTY_DAYS: [&str; 1] = ["standing"];
/// Seconds from a friend's "Join" to the woken world's server being ready.
pub const WAKE_TIMES: [&str; 5] = ["0-15", "15-30", "30-60", "60-120", "120+"];
/// A screenshot given on ("Screenshot to a friend"): copied to the clipboard or sent
/// to a friend, from the launcher's gallery or from the game's chat.
pub const SCREENSHOTS: [&str; 4] = ["copied_gallery", "copied_game", "sent_gallery", "sent_game"];
/// "Gamepad": the switch turned `on` (from the card, or `on_asked` from
/// the question at Play), Fabric added with it, a controller mod the installation
/// had already, turned `off`, and games started with it on.
pub const GAMEPAD: [&str; 6] = ["on", "on_asked", "fabric_added", "had_mod", "off", "played"];
/// The theme chosen: a ready one by name, or one of the player's
/// own; `own_created` when the player made one.
pub const THEMES: [&str; 10] = [
    "verstak",
    "almaz",
    "ametist",
    "pustynya",
    "nezer",
    "end",
    "glubiny",
    "tundra",
    "own",
    "own_created",
];
/// What the feed opened: a video, a stream, a Java patch note, a news
/// article, a link; where a video played; channels and streamers added.
pub const FEED: [&str; 9] = [
    "video",
    "stream",
    "java_note",
    "news",
    "link",
    "window",
    "browser",
    "channel_added",
    "streamer_added",
];
/// Seconds from the launcher's start to its first screen.
pub const START_TIMES: [&str; 6] = ["0-1", "1-2", "2-5", "5-10", "10-30", "30+"];
/// Megabytes a second an install downloaded at.
pub const DOWNLOAD_SPEEDS: [&str; 5] = ["0-1", "1-5", "5-20", "20-50", "50+"];
/// Gigabytes free where the launcher keeps its data.
pub const FREE_SPACE: [&str; 6] = ["0-5", "5-20", "20-50", "50-100", "100-500", "500+"];
/// A phone's graphics chip by family (stage 10): its launches and its crashes.
pub const PHONE_GPUS: [&str; 15] = crate::launch::phone::GPU_FAMILIES;
/// What a phone's game starts and crashes are counted under: the chip's family, or in its
/// place a Chromebook by its processor or an Android emulator on a computer.
pub const PHONE_RUNS: [&str; 18] = [
    "adreno-old",
    "adreno-5xx",
    "adreno-6xx",
    "adreno-7xx",
    "adreno-8xx",
    "mali-old",
    "mali-midgard",
    "mali-bifrost",
    "mali-valhall",
    "mali-5th",
    "powervr",
    "xclipse",
    "maleoon",
    "other",
    "unknown",
    "chromebook-arm",
    "chromebook-x86",
    "emulator-x86",
];
/// Anonymous Android per-GPU mod crash kinds (Layer 4): fixed allowlist shared with the stats service.
pub const PHONE_MOD_CRASH_KINDS: [&str; 7] =
    ["glibc", "native", "gl", "mixin", "oom", "early", "other"];
/// A phone's game resolution: "auto" or the player's own, and the percent.
pub const PHONE_RESOLUTIONS: [&str; 13] = crate::phone_resolution::WORDS;
/// A phone's screen rate: the player's choice, the highest rate a game had, and
/// whether heat or the battery saver held the screen at 60 Hz.
pub const PHONE_PACES: [&str; 10] = crate::phone_pace::WORDS;
/// Seconds from a phone's game start to its title screen.
pub const PHONE_TITLE_TIMES: [&str; 6] = ["0-20", "20-40", "40-60", "60-120", "120-300", "300+"];
/// Crash reports: a report opened to read, sent, and a launcher
/// failure the player chose not to send.
pub const REPORTS: [&str; 5] = [
    "opened_game",
    "opened_launcher",
    "sent_game",
    "sent_launcher",
    "declined",
];
/// Installations by mood: the mood one was made with, by the
/// catalog's key (`other` for a key not on this list), never the blocks.
pub const MOODS: [&str; 7] = [
    "comfy",
    "adventure",
    "magic",
    "tech",
    "building",
    "harder",
    "other",
];
/// How many blocks an installation by mood was made with.
pub const MOOD_BLOCKS: [&str; 6] = ["1", "2", "3", "4", "5", "6"];
/// Steps of an installation by mood: made with "Surprise me", its set put in,
/// a new block added or declined on its page, its set updated.
pub const MOOD_STEPS: [&str; 5] = [
    "surprise",
    "installed",
    "addon_added",
    "addon_declined",
    "updated",
];
/// Why an install refused its version's metadata (`UNSUPPORTED_VERSION_METADATA`): a rule
/// it can't read, a format it doesn't know, a download host it doesn't trust, a broken
/// download address, a file over its limit, a version Mojang no longer lists, a catalog
/// it couldn't read, or something else.
pub const METADATA_REASONS: [&str; 8] = [
    "rule",
    "format",
    "untrusted_host",
    "bad_url",
    "too_large",
    "unlisted",
    "catalog",
    "other",
];
/// Why the Java an install put in failed its check (`RUNTIME_MISMATCH`): it would not
/// start (`spawn`), its output could not be read (`pipe`), it ran too long (`timeout`),
/// its end could not be awaited (`wait`), it ended with an error (`exit`), it said
/// something else than its settings (`output`), it is another major version (`version`)
/// or made for another processor (`arch`), its files differ from the recorded ones
/// (`receipt`), or something else.
pub const JAVA_CHECKS: [&str; 10] = [
    "spawn", "pipe", "timeout", "wait", "exit", "output", "version", "arch", "receipt", "other",
];
/// Why the game did not start (`GAME_SPAWN_FAILED`): Java itself (`java`), the player's
/// command before the launch (`command`), or on a phone the game's screen: refused
/// (`screen`), waited too long for the launcher to be in front again (`away`), its
/// process never came (`none`), came and stayed silent (`silent`) or hides its name
/// (`unknown`); or something else.
pub const LAUNCH_FAILS: [&str; 8] = [
    "java", "command", "screen", "away", "none", "silent", "unknown", "other",
];
/// How a loader installer's step that the launcher can do itself went: done by the
/// launcher; it could not, and the installer's own tool ran (`failed`); the tool's version
/// was not compared yet, so it ran (`new`); or a later step failed and all ran again with
/// the installer's tools (`again`).
pub const LOADER_STEPS: [&str; 4] = ["done", "failed", "new", "again"];
/// What refused an install (`PERMISSION_DENIED`): antivirus software, the system keeping
/// Java from starting (`java_start`), or a file at one of the install's steps.
pub const INSTALL_DENIALS: [&str; 10] = [
    "antivirus",
    "java_start",
    "resolve",
    "pack",
    "backup",
    "files",
    "java",
    "loader",
    "finish",
    "other",
];
/// Why an update did not go in: the package could not write a program (`write`) or put it in
/// place (`place`), did not start (`start`), a moved copy was not updated (`copy`), it was cut
/// short or left no word (`cut`), the system refused the right (`denied`), no room (`disk`), a
/// bad signature (`signature`), a phone's refusals (`blocked`, `conflict`), or `other`.
pub const UPDATE_FAILS: [&str; 12] = [
    "write",
    "place",
    "start",
    "copy",
    "hung",
    "cut",
    "denied",
    "disk",
    "signature",
    "blocked",
    "conflict",
    "other",
];
/// How a mod loader's installer failed (`LOADER_INSTALL_FAILED`): a step ended with an
/// error (`step`), said nothing for too long (`stalled`), could not start on a phone
/// (`phone`), or something else.
pub const LOADER_FAILS: [&str; 4] = ["step", "stalled", "phone", "other"];
/// Where a Play the launcher refused because a game was already running came from: a
/// plain Play, a server to join, a world to open, or a server ad (`GAME_ALREADY_RUNNING`).
pub const LAUNCH_BUSY: [&str; 4] = ["plain", "server", "world", "ad"];
/// What kind of game version such an install was: a release, a test build (a
/// snapshot, a pre-release or a release candidate) or an old beta or alpha.
pub const VERSION_KINDS: [&str; 3] = ["release", "snapshot", "old"];
/// The end of "Find the culprit": a culprit found, none (the crash
/// is not the mods' or did not come again), or stopped early.
pub const CRASH_SEARCHES: [&str; 3] = ["found", "none", "stopped"];
/// How a broken download went on: continued from where it stopped,
/// continued from a piece kept from an earlier try, or the source sent the
/// whole file again instead of the rest.
pub const RESUMES: [&str; 3] = ["continued", "kept", "whole"];
/// «Faster» pressed while downloads were quieter for the game.
pub const QUIET: [&str; 1] = ["faster"];
/// A world's advancements: shown in its details, or moved from
/// another nick of the launcher.
pub const ADVANCEMENTS: [&str; 2] = ["shown", "moved"];
/// The worlds of an installation: opened at once by "Play", details shown,
/// copied, renamed, icon changed, saved as a zip or added from one, deleted with a
/// backup or without, brought back, a data pack turned off or on; and its rules
/// changed in its details: difficulty, lock, cheats, the player's mode,
/// hardcore made normal, put back.
pub const SAVES: [&str; 19] = [
    "played",
    "details",
    "copied",
    "renamed",
    "icon",
    "zip_saved",
    "zip_added",
    "deleted",
    "deleted_no_copy",
    "brought_back",
    "pack_off",
    "pack_on",
    "difficulty",
    "lock",
    "cheats",
    "mode",
    "not_hardcore",
    "rules_back",
    "game_rule",
];
/// A room's FTB Quests: the host's launcher sent the book or members'
/// progress to worlds.lapi.sh, or a member's launcher showed the copy kept there.
pub const ROOM_QUESTS: [&str; 3] = ["book", "progress", "shown"];
/// Minecraft's own friends: the tab opened, a request sent or accepted on it,
/// "Play together" pressed. Never a name, a profile id or a status.
pub const MC_FRIENDS: [&str; 4] = ["opened", "requested", "accepted", "play_together"];
/// A player's own invite link: its card shown with the link, the link copied,
/// a phone's share sheet, the QR code, or the messenger pressed; and in the launcher of
/// who came by one, the question shown, "Add as a friend" done or turned down. Never the
/// code, a nick or a message.
pub const INVITES: [&str; 18] = [
    "shown",
    "copied",
    "sheet",
    "qr",
    "whatsapp",
    "telegram",
    "messenger",
    "line",
    "kakaotalk",
    "zalo",
    "vk",
    "wechat",
    "viber",
    "qq",
    "discord",
    "asked",
    "added",
    "declined",
];
/// The way to our servers: a measurement moved it to an edge or back
/// to Cloudflare, Cloudflare did not bring the probe, no way did, the way in
/// use kept failing, the player picked Cloudflare, an edge or the launcher's
/// own choice in Settings.
pub const ROUTES: [&str; 8] = [
    "to_edge",
    "to_cloudflare",
    "cloudflare_failed",
    "nothing_answered",
    "failing",
    "picked_cloudflare",
    "picked_edge",
    "picked_auto",
];
/// The way a launcher used on a day, once each: Cloudflare or an edge.
pub const ROUTE_DAYS: [&str; 2] = ["cloudflare", "edge"];
/// Compatibility mode: turned on or off by the player, turned on by the check
/// before the first game or after a crash for want of OpenGL, a game started with the fast driver (Direct3D 12 or Zink) or
/// with LLVMpipe, Mesa that could not be had, the game's window opened with either, the
/// fast driver given up for LLVMpipe, and LLVMpipe failing too.
pub const COMPATS: [&str; 11] = [
    "on",
    "off",
    "on_check",
    "on_crash",
    "fast",
    "software",
    "missing",
    "opened_fast",
    "opened_software",
    "retry",
    "failed",
];
/// Favourites in the catalog: a project saved to a folder, a folder made, a
/// folder's code made, a friend's folder followed, a folder's fitting versions put in,
/// a new installation or a pack made from a folder, a version waited for, a folder
/// made from a Modrinth collection, a folder's order changed by dragging.
pub const FAVS: [&str; 10] = [
    "saved",
    "folder",
    "shared",
    "followed",
    "installed",
    "new_installation",
    "pack",
    "waited",
    "collection",
    "reordered",
];
/// The certificates Java trusts: a game started with the launcher's file,
/// one whose file holds roots of the system that Mozilla's list lacks (an antivirus
/// or a filter that looks into HTTPS), the file not written, and a game whose log
/// still said `PKIX path building failed`, by the computer's system.
pub const TRUSTS: [&str; 7] = [
    "store",
    "system_roots",
    "failed",
    "pkix_windows",
    "pkix_macos",
    "pkix_linux",
    "pkix_other",
];
/// The mod sandbox: a game closed in, by the computer's system; one closed in
/// with no network; one the player started without it; one the system could not close
/// in, by system; a crash because the sandbox kept the game from a file; and the
/// sandbox turned off for an installation.
pub const SANDBOXES: [&str; 11] = [
    "closed_windows",
    "closed_macos",
    "closed_linux",
    "offline",
    "off",
    "unavailable_windows",
    "unavailable_macos",
    "unavailable_linux",
    "denied",
    "turned_off",
    "files_only_linux",
];

/// The launcher's data folder: found in a cloud (which one), on a network drive
/// or read-only, once a run; "Keep", a move to a safe folder, a move that failed, and the
/// old copy freed. Never the folder's path or name. "Not enough space": the
/// window opened, what the player did there (clear, move to another disk, empty the
/// Recycle Bin, the system's own cleaning) and the install that went on by itself.
pub const DATA_PLACE: [&str; 19] = [
    "cloud_onedrive",
    "cloud_dropbox",
    "cloud_icloud",
    "cloud_google",
    "cloud_yandex",
    "cloud_box",
    "cloud_other",
    "network",
    "read_only",
    "kept",
    "moved",
    "move_failed",
    "freed",
    "space_opened",
    "space_cleared",
    "space_moved",
    "space_bin",
    "space_system",
    "space_continued",
];

/// The nick in Minecraft: the window opened, a nick made or changed, one of the
/// free suggestions used, and why a make or change failed. Never the nick.
pub const NICK: [&str; 10] = [
    "opened",
    "created",
    "changed",
    "suggested",
    "taken",
    "not_allowed",
    "too_soon",
    "refused",
    "rate_limited",
    "failed",
];
/// The parental control: turned on (the first PIN) and off, a daily limit or
/// bedtime turned on, the safe chat turned off, more time given, a forgotten PIN reset
/// with the recovery code, play closed for the day by the limit or by bedtime, and a
/// game the launcher ended when play closed. Never the PIN, the rules' times or the
/// minutes played.
pub const PARENTAL: [&str; 10] = [
    "on",
    "off",
    "limit",
    "bedtime",
    "chat_off",
    "more_time",
    "recovered",
    "closed_limit",
    "closed_bedtime",
    "game_ended",
];
/// Installations or worlds with friends exported as a server pack: saved as a zip
/// or to a folder, its loader, a world with friends as the source, the start check
/// passed, failed or not run (no EULA), and a pack made again without a mod.
pub const SERVER_PACKS: [&str; 12] = [
    "zip",
    "folder",
    "vanilla",
    "fabric",
    "quilt",
    "forge",
    "neoforge",
    "world",
    "started",
    "failed",
    "unchecked",
    "again",
];
/// Installations moved to a phone by a QR code: given on the computer, taken
/// on the phone, stopped or failed while taking, and the phone not reaching the
/// computer, the path taken, and at home: an update, a world that waited, a world
/// given back (stage 7).
pub const TRANSFERS: [&str; 10] = [
    "given",
    "taken",
    "stopped",
    "failed",
    "no_network",
    "direct",
    "relay",
    "updated",
    "home_world",
    "world_back",
];
/// Key-binding conflicts: an installation's page showed its conflicts, a key
/// changed or cleared there, a conflict marked "Not in the way".
pub const KEYS: [&str; 4] = ["shown", "changed", "cleared", "fine"];
/// Duplicated installations: made in the dialog, with worlds, with
/// screenshots, stopped, made for "First on a duplicate", a whole-installation backup
/// restored as a new installation.
pub const DUPLICATES: [&str; 6] = [
    "made",
    "worlds",
    "screenshots",
    "stopped",
    "first_update",
    "backup_new",
];
/// Starting installations from outside and the gamepad mode: a shortcut made on
/// the desktop or in a menu, a game started from a shortcut or a Steam tile, an
/// installation or the launcher added to Steam or removed, the gamepad mode turned on,
/// a start on SteamOS, the big screen and the launcher's own keyboard opened.
pub const DECK: [&str; 11] = [
    "shortcut_desktop",
    "shortcut_menu",
    "start_shortcut",
    "start_steam",
    "steam_added",
    "steam_removed",
    "steam_launcher",
    "pad_mode",
    "steamos",
    "big_screen",
    "pad_keyboard",
];
/// "What changed since the last good game" after a crash: the block shown with
/// changes or with nothing changed, a crash in a world with its mod named, and each
/// button pressed.
pub const CRASH_CHANGES: [&str; 10] = [
    "changed",
    "same",
    "world_mod",
    "put_back",
    "turn_off",
    "turn_on",
    "memory",
    "java",
    "update_mod",
    "restore_world",
];
/// The "Links" dialog of an installed mod: opened, a step along the chain, the
/// list behind "and N more" opened, and its buttons: turn on, add.
pub const LINKS: [&str; 5] = ["open", "step", "more", "turn_on", "add"];
/// The phone's touch controls a game played with (stage 5): the scheme and which
/// ready layout, `preset_own` once the player changed it; `fps_shown` while the FPS
/// counter over the game is on. Once a day each.
pub const TOUCH: [&str; 12] = [
    "scheme_pad",
    "scheme_joystick",
    "scheme_crosshair",
    "preset_usual",
    "preset_bedrock",
    "preset_fight",
    "preset_build",
    "preset_large",
    "preset_minimal",
    "preset_left",
    "preset_own",
    "fps_shown",
];
/// An install's speed counts only past this many bytes downloaded.
pub const SPEED_FROM_BYTES: u64 = 20 * 1024 * 1024;

/// Fenek AI assistant interactions inside the launcher.
pub const FENEK: [&str; 13] = [
    "opened",
    "from_crash",
    "asked",
    "show",
    "project",
    "help",
    "action",
    "act_done",
    "act_undo",
    "suggest",
    "helped_yes",
    "helped_no",
    "report",
];
/// Fenek action-card kinds executed by the player (`shared/fenek-actions.json`).
pub const FENEK_ACTS: [&str; 39] = [
    "language",
    "theme",
    "smooth_play",
    "install",
    "memory",
    "gamepad",
    "compat_mode",
    "java",
    "disable_mod",
    "enable_mod",
    "repair",
    "open_folder",
    "new_installation",
    "graphics",
    "update_mods",
    "copy_installation",
    "chat_sound",
    "notifications",
    "launcher_gamepad",
    "crash_window",
    "fullscreen",
    "console",
    "own_game_settings",
    "start_with_system",
    "discord_status",
    "metered",
    "window_size",
    "rename_installation",
    "during_game",
    "launcher_update",
    "backup_installation",
    "invite_friends",
    "pack_code",
    "bring_in",
    "diagnostics",
    "wear_cosmetic",
    "backup_world",
    "wear_cape",
    "other",
];
/// The areas whose keys are words, with what one launcher counts of each
/// word in a day at most: a tab opened or a check's finding counts once.
pub const EVENT_AREAS: [(&str, &[&str], u32); 88] = [
    ("update", &UPDATES, 10),
    ("tab", &TABS, 1),
    ("pack", &PACKS, 20),
    ("check", &CHECKS, 1),
    ("game", &GAMES, MAX_RUNS),
    ("world", &WORLDS, 50),
    ("refusal", &WORLD_REFUSALS, 50),
    ("voice", &VOICE, 50),
    ("voice_length", &LENGTHS, 50),
    ("voice_problem", &VOICE_PROBLEMS, 50),
    ("servers_used", &SERVERS_USED, 1),
    ("servers", &SERVERS, 50),
    ("server_category", &SERVER_CATEGORIES, 1),
    ("server_refusal", &SERVER_REFUSALS, 50),
    ("server_length", &LENGTHS, 50),
    ("skin", &SKINS, 20),
    ("screenshot", &SCREENSHOTS, 50),
    ("duty", &DUTY, 50),
    ("duty_day", &DUTY_DAYS, 1),
    ("duty_wake", &WAKE_TIMES, 50),
    ("gamepad", &GAMEPAD, 20),
    ("theme", &THEMES, 10),
    ("feed", &FEED, 50),
    ("start", &START_TIMES, 20),
    ("download", &DOWNLOAD_SPEEDS, 50),
    ("space", &FREE_SPACE, 1),
    ("phone_gpu", &PHONE_RUNS, MAX_RUNS),
    ("phone_title", &PHONE_TITLE_TIMES, MAX_RUNS),
    ("phone_crash", &PHONE_RUNS, 50),
    ("phone_resolution", &PHONE_RESOLUTIONS, MAX_RUNS),
    ("phone_pace", &PHONE_PACES, MAX_RUNS),
    ("report", &REPORTS, 20),
    ("mood", &MOODS, 20),
    ("mood_blocks", &MOOD_BLOCKS, 20),
    ("mood_step", &MOOD_STEPS, 20),
    ("crash_search", &CRASH_SEARCHES, 20),
    // An install that failed at the loader's step, by its loader.
    ("install_loader", &LOADERS, 100),
    // An install that refused its version's metadata: why, the version's kind, its loader.
    ("metadata_reason", &METADATA_REASONS, 100),
    ("metadata_version", &VERSION_KINDS, 100),
    ("metadata_loader", &LOADERS, 100),
    // An install whose Java failed its check: why, and on which system.
    ("java_check", &JAVA_CHECKS, 100),
    ("java_check_os", &OSES, 100),
    // A Play that ended with no game: why, and on which system.
    ("launch_fail", &LAUNCH_FAILS, 100),
    ("launch_fail_os", &OSES, 100),
    // An install the system or an antivirus refused: where, and on which system.
    ("install_denied", &INSTALL_DENIALS, 100),
    ("install_denied_os", &OSES, 100),
    // A mod loader's installer that failed: how, and on which system.
    ("update_fail", &UPDATE_FAILS, 20),
    ("update_fail_os", &OSES, 20),
    ("loader_fail", &LOADER_FAILS, 100),
    ("loader_fail_os", &OSES, 100),
    // The launcher's own way through a loader installer's step, and where it did not go.
    ("loader_step", &LOADER_STEPS, 100),
    ("loader_step_os", &OSES, 100),
    // A Play refused because a game was already running: from where, and the system.
    ("launch_busy", &LAUNCH_BUSY, 100),
    ("launch_busy_os", &OSES, 100),
    ("touch", &TOUCH, 1),
    ("resume", &RESUMES, 50),
    ("quiet", &QUIET, 20),
    ("advancements", &ADVANCEMENTS, 20),
    ("save", &SAVES, 50),
    ("compat", &COMPATS, 20),
    ("favs", &FAVS, 50),
    ("room_quests", &ROOM_QUESTS, 20),
    ("mc_friends", &MC_FRIENDS, 20),
    ("invite", &INVITES, 20),
    ("duplicate", &DUPLICATES, 50),
    ("keys", &KEYS, 20),
    ("crash_changes", &CRASH_CHANGES, 20),
    ("deck", &DECK, 20),
    ("links", &LINKS, 20),
    ("transfer", &TRANSFERS, 20),
    ("server_pack", &SERVER_PACKS, 20),
    ("trust", &TRUSTS, 100),
    ("sandbox", &SANDBOXES, 100),
    ("parental", &PARENTAL, 20),
    ("data_place", &DATA_PLACE, 20),
    ("nick", &NICK, 20),
    ("route", &ROUTES, 30),
    ("route_day", &ROUTE_DAYS, 1),
    ("world_quality", &WORLD_QUALITY, 50),
    ("world_relay_rtt", &WORLD_RTT, 50),
    ("world_direct_rtt", &WORLD_RTT, 50),
    ("world_relay_jitter", &WORLD_JITTER, 50),
    ("world_relay_loss", &WORLD_LOSS, 50),
    ("world_relay_lag", &WORLD_LAGS, 50),
    ("world_direct_lag", &WORLD_LAGS, 50),
    ("world_busy", &WORLD_BUSY, 50),
    ("fenek", &FENEK, 50),
    ("fenek_act", &FENEK_ACTS, 50),
];
pub const MAX_CATALOG: u32 = 100;
/// Crashes (moved here): sources, and what one launcher counts in a
/// day at most.
pub const CRASH_SOURCES: [&str; 2] = ["game", "launcher"];
pub const OSES: [&str; 5] = ["windows", "macos", "linux", "android", "other"];

/// This system, as a word of [`OSES`].
pub fn this_os() -> &'static str {
    OSES.iter()
        .find(|os| **os == std::env::consts::OS)
        .copied()
        .unwrap_or("other")
}
pub const MAX_CRASHES: u32 = 50;
pub const MAX_CRASH_KEYS: usize = 20;
pub const MAX_SIGNATURE: usize = 300;
pub const MAX_UPDATE_PATHS: usize = 3;
pub const MAX_EVENT_KEYS: usize = 200;
/// What one launcher counts in a day at most (the service's limits of a
/// batch).
pub const MAX_RUNS: u32 = 100;
/// Visits through one city's relays of one launcher in a day.
pub const MAX_RELAY_CITY: u32 = 50;
/// `phone_vulkan` counts of one launcher in a day, as the privacy notice says.
pub const MAX_PHONE_VULKAN: u32 = 20;
/// Distinct `phone_mod_crash` keys counted per launcher-day (Layer 4).
pub const MAX_PHONE_MOD_CRASH: usize = 20;
/// Distinct `pack_game` keys of one launcher in a day.
pub const MAX_PACK_GAME: usize = 40;
pub const MAX_RUN_KEYS: usize = 30;
pub const MAX_MINUTES: u32 = 24 * 60;
pub const MAX_INSTALLS: u32 = 100;
pub const MAX_ERRORS: u32 = 200;
pub const MAX_ERROR_KEYS: usize = 60;
pub const MAX_FILES: u32 = 500_000;
/// Weeks after its install week a launcher counts its first steps.
pub const NEWCOMER_WEEKS: i64 = 4;
/// Ten minutes in the game count as having played.
pub const PLAYED_MINUTES: u32 = 10;

fn zero(n: &u32) -> bool {
    *n == 0
}

/// Runs of one version and loader.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct RunCounts {
    #[serde(default, skip_serializing_if = "zero")]
    pub started: u32,
    #[serde(default, skip_serializing_if = "zero")]
    pub crashed: u32,
    #[serde(default, skip_serializing_if = "zero")]
    pub minutes: u32,
}

/// One day's usage, in the service's words.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Usage {
    /// By `<version>/<loader>`: `1.21.4/fabric`.
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    pub runs: BTreeMap<String, RunCounts>,
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    pub ended: BTreeMap<String, u32>,
    /// Minutes a run lasted, as ranges.
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    pub length: BTreeMap<String, u32>,
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    pub installed: BTreeMap<String, u32>,
    /// By the step an install stopped at.
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    pub failed: BTreeMap<String, u32>,
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    pub files: BTreeMap<String, u32>,
    /// By `<section>/<CODE>`: `install/NETWORK_ERROR`.
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    pub errors: BTreeMap<String, u32>,
    /// Stage 3, by `<area>:<word>`: `tab:mods`, `catalog:mod/modrinth`,
    /// `update_path:0.1.0>0.1.1`.
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    pub events: BTreeMap<String, u32>,
    /// Crashes of the game and failures of the launcher, by
    /// `<source>|<kind>|<loader>|<os>|<launcher version>|<signature>`.
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    pub crashes: BTreeMap<String, u32>,
    /// Projects the player installed from the catalog, by the catalog's own
    /// ID, each at most once a day: how many players took a mod, for its
    /// page on the site. Never the installation or anything of the player's.
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    pub projects: BTreeMap<String, u32>,
    /// Keys of `crashes` already counted in an earlier batch of the same day, so a mod
    /// the crash names counts once a day, not once a batch.
    #[serde(default, skip_serializing_if = "BTreeSet::is_empty")]
    pub crashed_before: BTreeSet<String>,
}

/// Where a downloaded file came from, as [`SOURCES`] names it.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum FileSource {
    Origin,
    Mirror,
    /// Our mirror's copy in the cache of the edge in use.
    Cache,
    /// The public mirror of game files (BMCLAPI).
    Public,
}

impl FileSource {
    pub fn word(self) -> &'static str {
        match self {
            Self::Origin => "origin",
            Self::Mirror => "mirror",
            Self::Cache => "cache",
            Self::Public => "public",
        }
    }
}

/// How a run of the game ended.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Ending {
    Exit,
    /// The game exited with an error.
    Crash,
    /// The player pressed Stop.
    Stopped,
    /// Waiting for the game failed.
    Failed,
}

impl Ending {
    fn word(self) -> &'static str {
        match self {
            Self::Exit => "exit",
            Self::Crash => "crash",
            Self::Stopped => "stopped",
            Self::Failed => "failed",
        }
    }
}

/// Where an error showed.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Section {
    Launch,
    Install,
    Account,
    /// Installs from the catalog and modpacks.
    Mods,
    /// Worlds with friends.
    Worlds,
}

impl Section {
    fn word(self) -> &'static str {
        match self {
            Self::Launch => "launch",
            Self::Install => "install",
            Self::Account => "account",
            Self::Mods => "mods",
            Self::Worlds => "worlds",
        }
    }
}

/// An area of `events` whose keys are words (`EVENT_AREAS`).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Area {
    Update,
    Tab,
    Pack,
    Check,
    Game,
    World,
    Refusal,
    Voice,
    VoiceLength,
    VoiceProblem,
    ServersUsed,
    Servers,
    ServerCategory,
    ServerRefusal,
    ServerLength,
    Skin,
    Screenshot,
    Duty,
    DutyDay,
    DutyWake,
    Gamepad,
    Theme,
    Feed,
    Start,
    Download,
    Space,
    PhoneGpu,
    PhoneTitle,
    PhoneCrash,
    /// Anonymous Android per-GPU mod crash telemetry (Layer 4): `<gpu>/<kind>/<mod_id>`.
    PhoneModCrash,
    /// A shader a phone's driver refused: `phone_shaders::key`.
    PhoneShader,
    PhoneResolution,
    /// How a phone's game ran: `phone_fps::key`.
    PhoneFps,
    /// How a computer's game ran: `pc_fps::key`.
    PcFps,
    /// Which driver version a computer's game ran or crashed on: `pc_driver::words`.
    PcDriver,
    /// A game crash by the game's version and loader, its cause and the system:
    /// `crash_game_word`, so an alert on a version's crashes can name the cause.
    CrashGame,
    /// How a catalog's modpack went: `pack_game_word`.
    PackGame,
    /// How a phone's 26.2+ game drew: `phone_vulkan::count::key`.
    PhoneVulkan,
    PhonePace,
    Report,
    Mood,
    MoodBlocks,
    MoodStep,
    CrashSearch,
    /// An install that failed at the loader's step, by its loader (`LOADERS`).
    InstallLoader,
    /// Why an install refused its version's metadata (`METADATA_REASONS`).
    MetadataReason,
    /// That version's kind (`VERSION_KINDS`).
    MetadataVersion,
    /// That installation's loader (`LOADERS`).
    MetadataLoader,
    /// Why an install's Java failed its check (`JAVA_CHECKS`).
    JavaCheck,
    /// The system it failed on (`OSES`).
    JavaCheckOs,
    /// Why a Play ended with no game (`LAUNCH_FAILS`).
    LaunchFail,
    /// The system it failed on (`OSES`).
    LaunchFailOs,
    /// How the launcher's own step of a loader's installer went (`LOADER_STEPS`).
    LoaderStep,
    /// The system it did not go on.
    LoaderStepOs,
    /// What refused an install (`INSTALL_DENIALS`).
    InstallDenied,
    /// The system it was refused on (`OSES`).
    InstallDeniedOs,
    /// Why an update did not go in (`UPDATE_FAILS`).
    UpdateFail,
    /// The system it did not go in on.
    UpdateFailOs,
    /// How a mod loader's installer failed (`LOADER_FAILS`).
    LoaderFail,
    /// The system it failed on (`OSES`).
    LoaderFailOs,
    /// Where a Play refused while a game ran came from (`LAUNCH_BUSY`).
    LaunchBusy,
    /// The system it was refused on (`OSES`).
    LaunchBusyOs,
    Touch,
    Resume,
    Quiet,
    Advancements,
    Save,
    Compat,
    Route,
    RouteDay,
    Favs,
    RoomQuests,
    McFriends,
    Invite,
    Duplicate,
    Keys,
    CrashChanges,
    Deck,
    Links,
    Transfer,
    ServerPack,
    Trust,
    Sandbox,
    Parental,
    /// The data folder's place: `data_place::stats_word`, kept, moved, freed.
    DataPlace,
    Nick,
    WorldQuality,
    WorldRelayRtt,
    WorldDirectRtt,
    WorldRelayJitter,
    WorldRelayLoss,
    WorldRelayLag,
    WorldDirectLag,
    WorldBusy,
    WorldRelayCity,
    WorldRelayCityLaggy,
    Fenek,
    FenekAct,
}

impl Area {
    pub fn name(self) -> &'static str {
        match self {
            Self::Update => "update",
            Self::Tab => "tab",
            Self::Pack => "pack",
            Self::Check => "check",
            Self::Game => "game",
            Self::World => "world",
            Self::Refusal => "refusal",
            Self::Voice => "voice",
            Self::VoiceLength => "voice_length",
            Self::VoiceProblem => "voice_problem",
            Self::ServersUsed => "servers_used",
            Self::Servers => "servers",
            Self::ServerCategory => "server_category",
            Self::ServerRefusal => "server_refusal",
            Self::ServerLength => "server_length",
            Self::Skin => "skin",
            Self::Screenshot => "screenshot",
            Self::Duty => "duty",
            Self::DutyDay => "duty_day",
            Self::DutyWake => "duty_wake",
            Self::Gamepad => "gamepad",
            Self::Theme => "theme",
            Self::Feed => "feed",
            Self::Start => "start",
            Self::Download => "download",
            Self::Space => "space",
            Self::PhoneGpu => "phone_gpu",
            Self::PhoneTitle => "phone_title",
            Self::PhoneCrash => "phone_crash",
            Self::PhoneModCrash => "phone_mod_crash",
            Self::PhoneShader => "phone_shader",
            Self::PhoneResolution => "phone_resolution",
            Self::PhoneFps => "phone_fps",
            Self::PcFps => "pc_fps",
            Self::PcDriver => "pc_driver",
            Self::CrashGame => "crash_game",
            Self::PackGame => "pack_game",
            Self::PhoneVulkan => "phone_vulkan",
            Self::PhonePace => "phone_pace",
            Self::Report => "report",
            Self::Mood => "mood",
            Self::MoodBlocks => "mood_blocks",
            Self::MoodStep => "mood_step",
            Self::CrashSearch => "crash_search",
            Self::InstallLoader => "install_loader",
            Self::MetadataReason => "metadata_reason",
            Self::MetadataVersion => "metadata_version",
            Self::MetadataLoader => "metadata_loader",
            Self::JavaCheck => "java_check",
            Self::JavaCheckOs => "java_check_os",
            Self::LaunchFail => "launch_fail",
            Self::LaunchFailOs => "launch_fail_os",
            Self::InstallDenied => "install_denied",
            Self::InstallDeniedOs => "install_denied_os",
            Self::LoaderStep => "loader_step",
            Self::LoaderStepOs => "loader_step_os",
            Self::UpdateFail => "update_fail",
            Self::UpdateFailOs => "update_fail_os",
            Self::LoaderFail => "loader_fail",
            Self::LoaderFailOs => "loader_fail_os",
            Self::LaunchBusy => "launch_busy",
            Self::LaunchBusyOs => "launch_busy_os",
            Self::Touch => "touch",
            Self::Resume => "resume",
            Self::Quiet => "quiet",
            Self::Advancements => "advancements",
            Self::Save => "save",
            Self::Compat => "compat",
            Self::Route => "route",
            Self::RouteDay => "route_day",
            Self::Favs => "favs",
            Self::RoomQuests => "room_quests",
            Self::McFriends => "mc_friends",
            Self::Invite => "invite",
            Self::Duplicate => "duplicate",
            Self::Keys => "keys",
            Self::CrashChanges => "crash_changes",
            Self::Deck => "deck",
            Self::Links => "links",
            Self::Transfer => "transfer",
            Self::ServerPack => "server_pack",
            Self::Trust => "trust",
            Self::Sandbox => "sandbox",
            Self::Parental => "parental",
            Self::DataPlace => "data_place",
            Self::Nick => "nick",
            Self::WorldQuality => "world_quality",
            Self::WorldRelayRtt => "world_relay_rtt",
            Self::WorldDirectRtt => "world_direct_rtt",
            Self::WorldRelayJitter => "world_relay_jitter",
            Self::WorldRelayLoss => "world_relay_loss",
            Self::WorldRelayLag => "world_relay_lag",
            Self::WorldDirectLag => "world_direct_lag",
            Self::WorldBusy => "world_busy",
            Self::WorldRelayCity => "world_relay_city",
            Self::WorldRelayCityLaggy => "world_relay_city_laggy",
            Self::Fenek => "fenek",
            Self::FenekAct => "fenek_act",
        }
    }
}

/// Whether `text` is a valid lowercase mod ID (`sodium`, `create`), matching `services/stats/src/mods.rs`.
pub fn mod_id_fine(text: &str) -> bool {
    (2..=64).contains(&text.len())
        && text.as_bytes()[0].is_ascii_lowercase()
        && text
            .bytes()
            .all(|b| b.is_ascii_lowercase() || b.is_ascii_digit() || matches!(b, b'_' | b'-'))
        && !matches!(text, "minecraft" | "java")
}

/// Whether `word` is a valid `phone_mod_crash` key: `<gpu>/<kind>/<mod_id>`.
pub fn phone_mod_crash_fine(word: &str) -> bool {
    let mut parts = word.split('/');
    let (Some(gpu), Some(kind), Some(mod_id), None) =
        (parts.next(), parts.next(), parts.next(), parts.next())
    else {
        return false;
    };
    PHONE_GPUS.contains(&gpu) && PHONE_MOD_CRASH_KINDS.contains(&kind) && mod_id_fine(mod_id)
}

/// One `crash_game` key of one launcher in a day.
pub const MAX_CRASH_GAME: u32 = 20;

/// `1.21.1/fabric/out_of_memory/android`: a game crash by the game's version and
/// loader as `run_key` words them, its cause and this system; `None` for a cause
/// outside the words.
pub fn crash_game_word(version: &str, loader: Option<&str>, kind: &str) -> Option<String> {
    if !kind_word(kind) {
        return None;
    }
    let os = OSES
        .iter()
        .find(|o| **o == std::env::consts::OS)
        .unwrap_or(&"other");
    Some(format!("{}/{kind}/{os}", run_key(version, loader)))
}

/// Whether `word` is one `crash_game_word` makes.
fn crash_game_fine(word: &str) -> bool {
    let mut parts = word.split('/');
    let (Some(version), Some(loader), Some(kind), Some(os), None) = (
        parts.next(),
        parts.next(),
        parts.next(),
        parts.next(),
        parts.next(),
    ) else {
        return false;
    };
    (version == "other" || crate::feed::ads::version_id(version))
        && (loader == "other" || LOADERS.contains(&loader))
        && kind_word(kind)
        && OSES.contains(&os)
}

/// How far a catalog's modpack came: the game started, its window showed the
/// game, or it crashed with a cause.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum PackGame<'a> {
    Run,
    Menu,
    Crash(&'a str),
}

/// `run/<version>/windows`, `crash/<version>/android/out_of_memory`: a modpack by its
/// version's ID in the catalog, the same for every player who has it, and this system;
/// `None` for an ID that is not the catalog's or a cause outside the words.
pub fn pack_game_word(version_id: &str, step: PackGame<'_>) -> Option<String> {
    let version = project_key(version_id)?;
    let os = OSES
        .iter()
        .find(|o| **o == std::env::consts::OS)
        .unwrap_or(&"other");
    match step {
        PackGame::Run => Some(format!("run/{version}/{os}")),
        PackGame::Menu => Some(format!("menu/{version}/{os}")),
        PackGame::Crash(kind) => kind_word(kind).then(|| format!("crash/{version}/{os}/{kind}")),
    }
}

/// Whether `word` is one `pack_game_word` makes.
fn pack_game_fine(word: &str) -> bool {
    let mut parts = word.split('/');
    let (Some(step), Some(version), Some(os), kind, None) = (
        parts.next(),
        parts.next(),
        parts.next(),
        parts.next(),
        parts.next(),
    ) else {
        return false;
    };
    fine_project(version)
        && OSES.contains(&os)
        && match kind {
            Some(kind) => step == "crash" && kind_word(kind),
            None => matches!(step, "run" | "menu"),
        }
}

/// What one launcher counts of an `events` key in a day, or `None` for a
/// key that is not one of the service's.
pub fn event_cap(key: &str) -> Option<u32> {
    let (area, word) = key.split_once(':')?;
    // An update found is a flag of the day: the launcher looks every few
    // hours.
    if key == "update:found" {
        return Some(1);
    }
    if let Some(&(_, words, cap)) = EVENT_AREAS.iter().find(|(a, ..)| *a == area) {
        return words.contains(&word).then_some(cap);
    }
    match area {
        "catalog" => {
            let (kind, source) = word.split_once('/')?;
            (CATALOG_KINDS.contains(&kind) && MOD_SOURCES.contains(&source)).then_some(MAX_CATALOG)
        }
        // How a phone's game ran: nine words, each of its own list.
        "phone_fps" => crate::phone_fps::fine(word).then_some(MAX_RUNS),
        // How a computer's game ran: nine words, each of its own list.
        "pc_fps" => crate::pc_fps::fine(word).then_some(MAX_RUNS),
        // Which driver version a computer's game ran or crashed on.
        "pc_driver" => crate::pc_driver::fine(word).then_some(crate::pc_driver::MAX_A_DAY),
        // A game crash by the game's version, its cause and the system.
        "crash_game" => crash_game_fine(word).then_some(MAX_CRASH_GAME),
        // A catalog's modpack, once a launcher-day per key: ten tries of one player are
        // not ten players.
        "pack_game" => pack_game_fine(word).then_some(1),
        // How a phone's 26.2+ game drew: eight plain words, 20 a day.
        "phone_vulkan" => crate::phone_vulkan::count::fine(word).then_some(MAX_PHONE_VULKAN),
        // Android per-GPU mod crash (Layer 4): counted at most once per launcher-day per key.
        "phone_mod_crash" => phone_mod_crash_fine(word).then_some(1),
        // The city of a guest's relay, and the visits that lagged there.
        "world_relay_city" | "world_relay_city_laggy" => {
            (word == "other" || relay_city_fine(word)).then_some(MAX_RELAY_CITY)
        }
        // A shader a phone's driver refused: once a launcher-day per key.
        "phone_shader" => crate::phone_shaders::fine(word).then_some(1),
        "update_path" => {
            let (from, to) = word.split_once('>')?;
            (crate::feed::ads::version_id(from) && crate::feed::ads::version_id(to)).then_some(1)
        }
        _ => None,
    }
}

/// The range of `START_TIMES` a start of `millis` falls in.
pub fn start_range(millis: u128) -> &'static str {
    match millis {
        0..1_000 => "0-1",
        1_000..2_000 => "1-2",
        2_000..5_000 => "2-5",
        5_000..10_000 => "5-10",
        10_000..30_000 => "10-30",
        _ => "30+",
    }
}

/// The range of `PHONE_TITLE_TIMES` a phone's game reached its title screen in.
pub fn phone_title_range(seconds: u64) -> &'static str {
    match seconds {
        0..20 => "0-20",
        20..40 => "20-40",
        40..60 => "40-60",
        60..120 => "60-120",
        120..300 => "120-300",
        _ => "300+",
    }
}

/// The range of `DOWNLOAD_SPEEDS` for `bytes` in `millis`; `None` below
/// `SPEED_FROM_BYTES` or without time, where a speed says nothing.
pub fn speed_range(bytes: u64, millis: u128) -> Option<&'static str> {
    if bytes < SPEED_FROM_BYTES || millis == 0 {
        return None;
    }
    let per_second = u128::from(bytes) * 1000 / millis;
    const MB: u128 = 1024 * 1024;
    Some(match per_second {
        n if n < MB => "0-1",
        n if n < 5 * MB => "1-5",
        n if n < 20 * MB => "5-20",
        n if n < 50 * MB => "20-50",
        _ => "50+",
    })
}

/// The range of `FREE_SPACE` for `bytes` free.
pub fn space_range(bytes: u64) -> &'static str {
    const GB: u64 = 1024 * 1024 * 1024;
    match bytes / GB {
        0..5 => "0-5",
        5..20 => "5-20",
        20..50 => "20-50",
        50..100 => "50-100",
        100..500 => "100-500",
        _ => "500+",
    }
}

/// The word of `MOODS` a mood's key is counted as: itself when listed,
/// `other` for any other (the catalog's owner may add moods).
pub fn mood_word(key: &str) -> &'static str {
    MOODS
        .iter()
        .find(|m| **m == key)
        .copied()
        .unwrap_or("other")
}

/// The word of `MOOD_BLOCKS` for an installation made with `blocks` blocks;
/// None outside one to six.
pub fn mood_blocks_word(blocks: usize) -> Option<&'static str> {
    blocks
        .checked_sub(1)
        .and_then(|n| MOOD_BLOCKS.get(n))
        .copied()
}

/// Whether `events` has room for `key`: a key it has, or a new one within
/// the limits of the map and of the update paths.
fn event_room(events: &BTreeMap<String, u32>, key: &str) -> bool {
    if events.contains_key(key) {
        return true;
    }
    let full = |area: &str, max: usize| {
        key.starts_with(area) && events.keys().filter(|k| k.starts_with(area)).count() >= max
    };
    events.len() < MAX_EVENT_KEYS
        && !full("update_path:", MAX_UPDATE_PATHS)
        && !full("phone_mod_crash:", MAX_PHONE_MOD_CRASH)
        && !full("phone_shader:", crate::phone_shaders::MAX_A_DAY)
        && !full("pack_game:", MAX_PACK_GAME)
}

/// Adds `n` to an `events` key within its cap: what was added. `phone_vulkan`'s
/// cap is the day's for all its keys together, as the privacy notice says.
fn bump_event(events: &mut BTreeMap<String, u32>, key: &str, n: u32) -> u32 {
    let n = if key.starts_with("phone_vulkan:") {
        let counted: u32 = events
            .iter()
            .filter(|(k, _)| k.starts_with("phone_vulkan:"))
            .map(|(_, n)| *n)
            .fold(0, u32::saturating_add);
        n.min(MAX_PHONE_VULKAN.saturating_sub(counted))
    } else {
        n
    };
    match event_cap(key) {
        Some(cap) if n > 0 && event_room(events, key) => bump(events, key, n, cap, usize::MAX),
        _ => 0,
    }
}

/// A host's refusal as the service names it: `room_full`.
pub fn refusal_word(refusal: crate::tunnel::frame::Refusal) -> String {
    serde_json::to_value(refusal)
        .ok()
        .and_then(|v| v.as_str().map(str::to_lowercase))
        .unwrap_or_default()
}

/// Something the launcher counts about itself.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Note<'a> {
    /// The game started: its version and loader (`None` for vanilla).
    Started {
        version: &'a str,
        loader: Option<&'a str>,
    },
    Ended {
        version: &'a str,
        loader: Option<&'a str>,
        ending: Ending,
        minutes: u32,
    },
    /// An install (`repair` false) or a repair finished.
    Installed {
        repair: bool,
    },
    /// An install or repair failed at one of `INSTALL_STEPS`.
    InstallFailed {
        step: &'static str,
    },
    /// A file came from one of [`SOURCES`].
    File {
        source: FileSource,
    },
    Error {
        section: Section,
        code: ErrorCode,
    },
    /// One of an area's words (stage 3); other words are not counted.
    Event {
        area: Area,
        word: &'a str,
    },
    /// A version installed from the catalog: its kind and where the catalog
    /// took it from.
    Catalog {
        kind: &'a str,
        source: Option<&'a str>,
    },
    /// The launcher started a version it updated to.
    UpdatePath {
        from: &'a str,
        to: &'a str,
    },
    /// A project the player installed from the catalog (not an update, not
    /// a dependency): its catalog ID.
    Project {
        id: &'a str,
    },
    /// A game crash the launcher explained, or a failure of the launcher
    /// itself: its cause and signature, never a file.
    Crash {
        source: &'a str,
        kind: &'a str,
        loader: Option<&'a str>,
        version: &'a str,
        signature: &'a str,
    },
}

/// Projects installed in a day at most.
pub const MAX_PROJECT_KEYS: usize = 100;

/// A catalog project's ID as it goes: the catalog's own UUID, lowercase.
pub fn project_key(id: &str) -> Option<String> {
    crate::mods::our_id(id).then(|| id.to_ascii_lowercase())
}

/// Whether a key from the file is one `project_key` makes.
fn fine_project(key: &str) -> bool {
    project_key(key).as_deref() == Some(key)
}

/// A cause's word as the analyser and the journal name it: `out_of_memory`.
fn kind_word(kind: &str) -> bool {
    (1..=40).contains(&kind.len())
        && kind
            .bytes()
            .all(|b| b.is_ascii_lowercase() || b.is_ascii_digit() || matches!(b, b'_' | b'-'))
}

/// Whether a path of the computer starts in the word: at its start, or behind a quote, a
/// bracket or another sign (`'/home/…`, `Error("~/…`, `at=/…`). A place in our code
/// (`src/state/mod.rs`) has a letter or a digit before each `/`.
fn path_word(word: &str) -> bool {
    let mut before = None;
    for c in word.chars() {
        if matches!(c, '/' | '~') && !before.is_some_and(char::is_alphanumeric) {
            return true;
        }
        before = Some(c);
    }
    false
}

/// A signature as it may go: no control characters and no `|`, and cut
/// where a path of the computer starts (`/home/…`, `C:\…`, `~/…`), since
/// paths hold the player's and worlds' names; a place in the launcher's own
/// code (`src/state/mod.rs:42`) stays.
pub fn crash_signature(signature: &str) -> String {
    let words: Vec<&str> = signature.split(char::is_whitespace).collect();
    let cut = words
        .iter()
        .position(|w| w.contains('\\') || w.contains('@') || path_word(w))
        .unwrap_or(words.len());
    let mut kept = words[..cut].join(" ");
    if cut < words.len() {
        kept.push_str(" <path>");
    }
    let mut out: String = kept
        .chars()
        .filter(|c| !c.is_control() && *c != '|')
        .collect();
    out.truncate(
        (0..=out.len().min(MAX_SIGNATURE))
            .rev()
            .find(|i| out.is_char_boundary(*i))
            .unwrap_or(0),
    );
    out
}

/// Whether a signature is one `crash_signature` leaves as it is.
fn fine_signature(signature: &str) -> bool {
    crash_signature(signature) == signature
}

/// The key of a crash, or `None` for one outside the words.
pub fn crash_key(
    source: &str,
    kind: &str,
    loader: Option<&str>,
    version: &str,
    signature: &str,
) -> Option<String> {
    if !CRASH_SOURCES.contains(&source) || !kind_word(kind) {
        return None;
    }
    let loader = loader.unwrap_or("vanilla");
    let loader = LOADERS.iter().find(|l| **l == loader).unwrap_or(&"other");
    let loader = if source == "launcher" { "none" } else { loader };
    let os = OSES
        .iter()
        .find(|o| **o == std::env::consts::OS)
        .unwrap_or(&"other");
    let version = if crate::feed::ads::version_id(version) {
        version
    } else {
        "other"
    };
    let signature = crash_signature(signature);
    Some(format!(
        "{source}|{kind}|{loader}|{os}|{version}|{signature}"
    ))
}

/// The mod a game crash's key names, and for a clash the pair, as the service reads
/// them from the signature (`kind:modId=a,…,dependencyId=b`): `kind/a` and `a+b`,
/// the pair in order.
fn crash_mods_of_key(key: &str) -> (Option<String>, Option<String>) {
    let parts: Vec<&str> = key.splitn(6, '|').collect();
    let ["game", kind, _, _, _, signature] = parts[..] else {
        return (None, None);
    };
    let Some(fields) = signature
        .strip_prefix(kind)
        .and_then(|s| s.strip_prefix(':'))
    else {
        return (None, None);
    };
    let find = |name: &str| {
        fields
            .split(',')
            .find_map(|p| p.strip_prefix(name))
            .filter(|id| crash_mod_id(id))
    };
    let Some(one) = find("modId=") else {
        return (None, None);
    };
    let clash = (kind == "incompatible_mods")
        .then(|| find("dependencyId="))
        .flatten()
        .filter(|other| *other != one)
        .map(|other| {
            if one < other {
                format!("{one}+{other}")
            } else {
                format!("{other}+{one}")
            }
        });
    (Some(format!("{kind}/{one}")), clash)
}

/// A mod's ID as the service takes it from a crash.
fn crash_mod_id(text: &str) -> bool {
    (2..=64).contains(&text.len())
        && text.as_bytes()[0].is_ascii_lowercase()
        && text
            .bytes()
            .all(|b| b.is_ascii_lowercase() || b.is_ascii_digit() || matches!(b, b'_' | b'-'))
        && !matches!(text, "minecraft" | "java")
}

/// Whether a key from the file is one `crash_key` makes.
fn fine_crash(key: &str) -> bool {
    let parts: Vec<&str> = key.splitn(6, '|').collect();
    let [source, kind, loader, os, version, signature] = parts[..] else {
        return false;
    };
    CRASH_SOURCES.contains(&source)
        && kind_word(kind)
        && (loader == "none" || loader == "other" || LOADERS.contains(&loader))
        && OSES.contains(&os)
        && (version == "other" || crate::feed::ads::version_id(version))
        && fine_signature(signature)
}

/// `1.21.4/fabric`: a version ID and a loader, each `other` when unknown.
pub fn run_key(version: &str, loader: Option<&str>) -> String {
    let version = if crate::feed::ads::version_id(version) {
        version
    } else {
        "other"
    };
    let loader = loader.unwrap_or("vanilla");
    let loader = LOADERS.iter().find(|l| **l == loader).unwrap_or(&"other");
    format!("{version}/{loader}")
}

/// The range a run's minutes fall in.
pub fn length(minutes: u32) -> &'static str {
    match minutes {
        0 => "0-1",
        1..10 => "1-10",
        10..30 => "10-30",
        30..60 => "30-60",
        60..180 => "60-180",
        _ => "180+",
    }
}

/// An error code as the service names it: `NETWORK_ERROR`.
pub fn code_name(code: ErrorCode) -> String {
    serde_json::to_value(code)
        .ok()
        .and_then(|v| v.as_str().map(str::to_owned))
        .unwrap_or_else(|| "other".to_owned())
}

/// Adds `n` to `key` of `map` up to `cap`, a new key only while the map has
/// fewer than `keys`: what was added.
fn bump(map: &mut BTreeMap<String, u32>, key: &str, n: u32, cap: u32, keys: usize) -> u32 {
    if !map.contains_key(key) && map.len() >= keys {
        return 0;
    }
    let total = map.entry(key.to_owned()).or_default();
    let add = n.min(cap.saturating_sub(*total));
    *total += add;
    add
}

impl Usage {
    pub fn is_empty(&self) -> bool {
        *self == Self::default()
    }

    /// Counts `note`, within the day's limits.
    pub fn note(&mut self, note: &Note) {
        match *note {
            Note::Started { version, loader } => {
                let key = run_key(version, loader);
                if self.runs.contains_key(&key) || self.runs.len() < MAX_RUN_KEYS {
                    let run = self.runs.entry(key).or_default();
                    run.started = (run.started + 1).min(MAX_RUNS);
                }
            }
            Note::Ended {
                version,
                loader,
                ending,
                minutes,
            } => {
                // A run that began yesterday ends today.
                let key = run_key(version, loader);
                if self.runs.contains_key(&key) || self.runs.len() < MAX_RUN_KEYS {
                    let run = self.runs.entry(key).or_default();
                    if ending == Ending::Crash {
                        run.crashed = (run.crashed + 1).min(MAX_RUNS);
                    }
                    run.minutes = run.minutes.saturating_add(minutes).min(MAX_MINUTES);
                }
                bump(&mut self.ended, ending.word(), 1, MAX_RUNS, ENDINGS.len());
                bump(
                    &mut self.length,
                    length(minutes),
                    1,
                    MAX_RUNS,
                    LENGTHS.len(),
                );
            }
            Note::Installed { repair } => {
                let kind = if repair { "repair" } else { "install" };
                bump(&mut self.installed, kind, 1, MAX_INSTALLS, INSTALLS.len());
            }
            Note::InstallFailed { step } => {
                let step = INSTALL_STEPS
                    .iter()
                    .find(|s| **s == step)
                    .unwrap_or(&"other");
                bump(&mut self.failed, step, 1, MAX_INSTALLS, INSTALL_STEPS.len());
            }
            Note::File { source } => {
                bump(&mut self.files, source.word(), 1, MAX_FILES, SOURCES.len());
            }
            Note::Error { section, code } => {
                let key = format!("{}/{}", section.word(), code_name(code));
                bump(&mut self.errors, &key, 1, MAX_ERRORS, MAX_ERROR_KEYS);
            }
            Note::Event { area, word } => {
                bump_event(&mut self.events, &format!("{}:{word}", area.name()), 1);
            }
            Note::Catalog { kind, source } => {
                let kind = CATALOG_KINDS
                    .iter()
                    .find(|k| **k == kind)
                    .unwrap_or(&"other");
                let source = source
                    .and_then(|s| MOD_SOURCES.iter().find(|w| **w == s))
                    .unwrap_or(&"other");
                bump_event(&mut self.events, &format!("catalog:{kind}/{source}"), 1);
            }
            Note::UpdatePath { from, to } => {
                bump_event(&mut self.events, &format!("update_path:{from}>{to}"), 1);
            }
            Note::Crash {
                source,
                kind,
                loader,
                version,
                signature,
            } => {
                if let Some(key) = crash_key(source, kind, loader, version, signature) {
                    bump(&mut self.crashes, &key, 1, MAX_CRASHES, MAX_CRASH_KEYS);
                }
            }
            Note::Project { id } => {
                if let Some(key) = project_key(id) {
                    bump(&mut self.projects, &key, 1, 1, MAX_PROJECT_KEYS);
                }
            }
        }
    }

    /// Adds `more` within the day's limits, given this is the day so far:
    /// what was added.
    pub fn take(&mut self, more: &Self) -> Self {
        let mut added = Self::default();
        let crashed_today: BTreeSet<String> = self.crashes.keys().cloned().collect();
        for (key, run) in &more.runs {
            if !self.runs.contains_key(key) && self.runs.len() >= MAX_RUN_KEYS {
                continue;
            }
            let total = self.runs.entry(key.clone()).or_default();
            let add = RunCounts {
                started: run.started.min(MAX_RUNS.saturating_sub(total.started)),
                crashed: run.crashed.min(MAX_RUNS.saturating_sub(total.crashed)),
                minutes: run.minutes.min(MAX_MINUTES.saturating_sub(total.minutes)),
            };
            total.started += add.started;
            total.crashed += add.crashed;
            total.minutes += add.minutes;
            if add != RunCounts::default() {
                added.runs.insert(key.clone(), add);
            }
        }
        for (mine, theirs, out, cap, keys) in [
            (
                &mut self.ended,
                &more.ended,
                &mut added.ended,
                MAX_RUNS,
                ENDINGS.len(),
            ),
            (
                &mut self.length,
                &more.length,
                &mut added.length,
                MAX_RUNS,
                LENGTHS.len(),
            ),
            (
                &mut self.installed,
                &more.installed,
                &mut added.installed,
                MAX_INSTALLS,
                INSTALLS.len(),
            ),
            (
                &mut self.failed,
                &more.failed,
                &mut added.failed,
                MAX_INSTALLS,
                INSTALL_STEPS.len(),
            ),
            (
                &mut self.files,
                &more.files,
                &mut added.files,
                MAX_FILES,
                SOURCES.len(),
            ),
            (
                &mut self.errors,
                &more.errors,
                &mut added.errors,
                MAX_ERRORS,
                MAX_ERROR_KEYS,
            ),
            (
                &mut self.crashes,
                &more.crashes,
                &mut added.crashes,
                MAX_CRASHES,
                MAX_CRASH_KEYS,
            ),
            (
                &mut self.projects,
                &more.projects,
                &mut added.projects,
                1,
                MAX_PROJECT_KEYS,
            ),
        ] {
            for (key, n) in theirs {
                let add = bump(mine, key, *n, cap, keys);
                if add > 0 {
                    *out.entry(key.clone()).or_default() += add;
                }
            }
        }
        for (key, n) in &more.events {
            let add = bump_event(&mut self.events, key, *n);
            if add > 0 {
                *added.events.entry(key.clone()).or_default() += add;
            }
        }
        self.drop_zeros();
        // The service counts a mod (and a pair of mods) a crash names once a day: a
        // crash under another key that names only mods already counted today is no
        // first either (another loader or version of the same crash).
        let mods_today: BTreeSet<String> = crashed_today
            .iter()
            .flat_map(|key| {
                let (crash, clash) = crash_mods_of_key(key);
                crash.into_iter().chain(clash)
            })
            .collect();
        added.crashed_before = added
            .crashes
            .keys()
            .filter(|key| {
                crashed_today.contains(*key) || {
                    let (crash, clash) = crash_mods_of_key(key);
                    crash.is_some_and(|c| mods_today.contains(&c))
                        && clash.is_none_or(|c| mods_today.contains(&c))
                }
            })
            .cloned()
            .collect();
        added
    }

    /// Adds `more` as it is (already within the limits).
    pub fn add(&mut self, more: &Self) {
        // A crash already waiting in this batch is its first of the day.
        for key in &more.crashed_before {
            if !self.crashes.contains_key(key) {
                self.crashed_before.insert(key.clone());
            }
        }
        for (key, run) in &more.runs {
            let total = self.runs.entry(key.clone()).or_default();
            total.started = total.started.saturating_add(run.started);
            total.crashed = total.crashed.saturating_add(run.crashed);
            total.minutes = total.minutes.saturating_add(run.minutes);
        }
        for (mine, theirs) in [
            (&mut self.ended, &more.ended),
            (&mut self.length, &more.length),
            (&mut self.installed, &more.installed),
            (&mut self.failed, &more.failed),
            (&mut self.files, &more.files),
            (&mut self.errors, &more.errors),
            (&mut self.events, &more.events),
            (&mut self.crashes, &more.crashes),
            (&mut self.projects, &more.projects),
        ] {
            for (key, n) in theirs {
                let total = mine.entry(key.clone()).or_default();
                *total = total.saturating_add(*n);
            }
        }
    }

    fn drop_zeros(&mut self) {
        self.runs.retain(|_, r| *r != RunCounts::default());
        for map in [
            &mut self.ended,
            &mut self.length,
            &mut self.installed,
            &mut self.failed,
            &mut self.files,
            &mut self.errors,
            &mut self.events,
            &mut self.crashes,
            &mut self.projects,
        ] {
            map.retain(|_, n| *n > 0);
        }
        let crashes = &self.crashes;
        self.crashed_before.retain(|key| crashes.contains_key(key));
    }

    /// Whatever the file says, within the words and the limits.
    pub fn bound(&mut self) {
        let fine_run = |key: &str| {
            key.rsplit_once('/').is_some_and(|(version, loader)| {
                (version == "other" || crate::feed::ads::version_id(version))
                    && (loader == "other" || LOADERS.contains(&loader))
            })
        };
        self.runs.retain(|key, _| fine_run(key));
        while self.runs.len() > MAX_RUN_KEYS {
            self.runs.pop_last();
        }
        for run in self.runs.values_mut() {
            run.started = run.started.min(MAX_RUNS);
            run.crashed = run.crashed.min(MAX_RUNS);
            run.minutes = run.minutes.min(MAX_MINUTES);
        }
        let fine_error = |key: &str| {
            key.split_once('/').is_some_and(|(section, code)| {
                SECTIONS.contains(&section)
                    && (1..=40).contains(&code.len())
                    && code.bytes().all(|b| b.is_ascii_uppercase() || b == b'_')
            })
        };
        for (map, words, cap) in [
            (&mut self.ended, &ENDINGS[..], MAX_RUNS),
            (&mut self.length, &LENGTHS[..], MAX_RUNS),
            (&mut self.installed, &INSTALLS[..], MAX_INSTALLS),
            (&mut self.failed, &INSTALL_STEPS[..], MAX_INSTALLS),
            (&mut self.files, &SOURCES[..], MAX_FILES),
        ] {
            map.retain(|key, _| words.contains(&key.as_str()));
            for n in map.values_mut() {
                *n = (*n).min(cap);
            }
        }
        self.errors.retain(|key, _| fine_error(key));
        while self.errors.len() > MAX_ERROR_KEYS {
            self.errors.pop_last();
        }
        for n in self.errors.values_mut() {
            *n = (*n).min(MAX_ERRORS);
        }
        // The events again key by key, so the limits of the map hold.
        let events = std::mem::take(&mut self.events);
        for (key, n) in &events {
            bump_event(&mut self.events, key, *n);
        }
        self.crashes.retain(|key, _| fine_crash(key));
        while self.crashes.len() > MAX_CRASH_KEYS {
            self.crashes.pop_last();
        }
        for n in self.crashes.values_mut() {
            *n = (*n).min(MAX_CRASHES);
        }
        self.projects.retain(|key, _| fine_project(key));
        while self.projects.len() > MAX_PROJECT_KEYS {
            self.projects.pop_last();
        }
        for n in self.projects.values_mut() {
            *n = (*n).min(1);
        }
        self.drop_zeros();
    }
}

/// Whether a launcher of the install week `cohort` (`2026-W43`) is still a
/// newcomer on `day`: its install week and the four after it.
pub fn newcomer(cohort: Option<&str>, day: NaiveDate) -> bool {
    let Some((year, week)) = cohort.and_then(|c| c.split_once("-W")) else {
        return false;
    };
    let (Ok(year), Ok(week)) = (year.parse::<i32>(), week.parse::<u32>()) else {
        return false;
    };
    NaiveDate::from_isoywd_opt(year, week, Weekday::Mon).is_some_and(|monday| {
        let days = (day - monday).num_days();
        (0..7 * (NEWCOMER_WEEKS + 1)).contains(&days) && monday.year() >= 2025
    })
}
