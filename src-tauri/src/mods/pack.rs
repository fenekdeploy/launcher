//! Modrinth modpacks (`.mrpack`, stage 3) and CurseForge ones (a
//! `.zip` with `manifest.json`, stage 4): a pack becomes an installation of
//! its own, with its game version, loader and memory for its mods, and its
//! files from files-mods.lapi.sh. The catalog turns both into one list, so
//! everything here is the same for both.
//!
//! - The catalog reads the pack's index and keeps every file it lists; the
//!   launcher asks for that once, then looks every few seconds until it is
//!   ready ([`PackInfo`]). Everything in the answer is checked again here.
//! - Files go through the download executor, checked against their SHA-256.
//!   The archive is downloaded the same way, and its `overrides/` and then
//!   `client-overrides/` are unpacked by the same path rules ([`pack_path`]),
//!   bounded in count and size, links never followed or made.
//! - `content.lock.json` records the pack and the SHA-256 of every file it
//!   brought ([`PackLock`]). Applying a pack again (an update) changes only
//!   files that are still as the pack left them: a config or a mod the player
//!   changed stays, and a file the player turned off stays off.

use std::collections::{BTreeMap, HashMap, HashSet};
use std::fs;
use std::io::{Read, Write};
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::sync::atomic::{AtomicU64, Ordering};

use serde::{Deserialize, Serialize};
use serde_json::Value;

use super::content::{Installer, Progress, Sink, load_lock, save_lock};
use super::{line, our_file, our_id};
use crate::download::{CancelToken, Digest, DownloadRequest, Executor, ExecutorConfig};
use crate::error::{ErrorCode, LauncherError, LauncherResult};
use crate::loader::{LoaderChoice, LoaderKind};
use crate::storage::paths::{DataRoot, InstanceId, Sha256, is_within};

const MAX_FILES: usize = 5000;
/// The mod IDs of a pack read at most, as the catalog sends them.
pub const MAX_MOD_IDS: usize = 1000;
/// Entries of the archive looked at, and overrides unpacked.
const MAX_ENTRIES: usize = 200_000;
/// Overrides unpacked at most: a pack the catalog builds from Technic or
/// ATLauncher downloads carries up to 50,000 (Digital Reality about 28,500).
const MAX_OVERRIDES: usize = 50_000;
const MAX_OVERRIDE: u64 = 1024 * 1024 * 1024;
/// All the overrides together, as unpacked (a zip bomb stops here).
const MAX_OVERRIDES_TOTAL: u64 = 4 * 1024 * 1024 * 1024;
const MAX_PATH: usize = 400;
const MAX_DEPTH: usize = 16;
const DISABLED: &str = ".disabled";

/// The folders of the game folder a pack may put files into; the catalog has
/// the same list.
pub const ROOTS: &[&str] = &[
    "mods",
    "resourcepacks",
    "shaderpacks",
    "config",
    "defaultconfigs",
    "kubejs",
    "scripts",
    "saves",
    "datapacks",
    "global_packs",
    "openloader",
    "packmenu",
    "resources",
    "patchouli_books",
    "schematics",
    "journeymap",
    "local",
    "emotes",
    "customization",
];

/// Folders that older packs (Technic's and ATLauncher's) fill for one
/// mod each: Flan's content packs, Custom NPCs' skins, LiteLoader's settings,
/// HammerCore's, a loading screen's frames, Ruins' and Recurrent Complex's
/// structures, Better Dungeons' buildings, SmoothFont's fonts, RandomPatches'
/// window icon, Hats' models, MineColonies' blueprints, Resource Loader's
/// textures, Simple Discord RPC's settings, block palettes, Lux's light packs,
/// WorldShape's structures, Featured Servers' list (as `servers.dat` may), the
/// guide and scripts a pack copies on first start, resource packs a mod loads
/// by itself, world generation's schematics, Armourer's Workshop's skins, Gun
/// Customization's guns, BuildCraft's blueprints, ContentTweaker's scripts and
/// Mystcraft's baseline.
/// Data only: no jar goes there. The other side has the same list.
pub const MOD_DATA_ROOTS: &[&str] = &[
    "Flan",
    "flans",
    "customnpcs",
    "liteconfig",
    "asm",
    "animation",
    "structures",
    "Chocolate",
    "fontfiles",
    "icons",
    "hats",
    "structurize",
    "oresources",
    "simple-rpc",
    "palettes",
    "luxpacks",
    "worldshape",
    "FeaturedServers",
    "modpack",
    "mods-resourcepacks",
    "worldgen",
    "armourersWorkshop",
    "GunCus",
    "blueprints",
    "contentScripts",
    "mystcraft",
    // Modern CurseForge / Modrinth mod data folders (top-100 catalog audit):
    "tacz",
    "configureddefaults",
    "modernfix",
    "fancymenu_data",
    "fancymenu_setups",
    "fancymenu_instance_data",
    "craftpresence",
    "essential",
    "maps",
    "template",
    "paintings",
    "addonpacks",
    "addons",
    "bamopacks",
    "generated_datapacks",
    "global_data_packs",
    "global_resource_packs",
    "ftbteambases",
    "shrines-saves",
    "packcore",
    "Zoesteria",
    "quests_structures",
    "configs",
    "styles",
];

/// Folders of the game folder no pack fills, in lower case: what the game, the
/// loaders and the launcher write or run themselves, and leftovers of the
/// author's own game. The other side has the same list.
pub const CLOSED_FOLDERS: &[&str] = &[
    "bin",
    "lib",
    "libs",
    "libraries",
    "natives",
    "runtime",
    "versions",
    // The launcher's own: RTX and LabyMod.
    "remix-sdk",
    "rtx-remix",
    "textures",
    "labymod",
    "labymod-neo",
    // lwjgl3ify's libraries, put there by the launcher.
    "falsepattern",
    // Class files laid over other mods' classes.
    "bansoukou",
    // Minescript's settings name programs and commands to run.
    "minescript",
    // Leftovers.
    "logs",
    "crash-reports",
    "screenshots",
    "downloads",
    "backups",
    "simplebackups",
    "server-resource-packs",
    "licenses",
    "changelogs",
    "pcl",
];

/// Forge before 1.6 reads coremods from their own folder: jars, one level.
pub const COREMODS: &str = "coremods";

/// Files of the game folder itself a pack may bring.
pub const ROOT_FILES: &[&str] = &[
    "options.txt",
    "optionsof.txt",
    "optionsshaders.txt",
    "servers.dat",
    "paragliderSettings.nbt",
    "emi.json",
    "patchouli_data.json",
    "knownkeys.txt",
    "version_info.json",
];

/// More of them that only a catalog's or a file's pack brings ([`pack_path`]):
/// PerfectSpawn's settings, and the pictures and sounds a pack's menu shows from
/// the game folder itself.
const ROOT_DATA: &[&str] = &["PerfectSpawn.json", "perfectspawn.json"];
const ROOT_MEDIA: &[&str] = &["png", "jpg", "jpeg", "gif", "ogg"];

/// Memory dumps and recordings of the author's own Java: gigabytes no game reads.
const DUMPS: &[&str] = &["hprof", "jfr", "dmp", "mdmp"];

/// Programs a pack never brings, wherever they would go.
pub(crate) const PROGRAMS: &[&str] = &[
    "exe", "bat", "cmd", "com", "scr", "msi", "ps1", "psm1", "vbs", "vbe", "wsf", "lnk", "sh",
    "command", "dll", "so", "dylib", "jnilib", "reg", "hta", "cpl", "app",
];

pub(super) fn plain(part: &str) -> bool {
    let upper = part.to_ascii_uppercase();
    let stem = upper.split('.').next().unwrap_or_default();
    let reserved = matches!(stem, "CON" | "PRN" | "AUX" | "NUL")
        || ((stem.starts_with("COM") || stem.starts_with("LPT"))
            && stem.len() == 4
            && stem.as_bytes()[3].is_ascii_digit());
    !part.is_empty()
        && part.len() <= 255
        && part != "."
        && part != ".."
        && !part.ends_with([' ', '.'])
        && !part.starts_with(' ')
        && !part.contains(['\\', ':', '<', '>', '"', '|', '?', '*'])
        && !part.chars().any(char::is_control)
        // A Windows short name (`MINESC~1`) is another folder's alias.
        && !part
            .as_bytes()
            .windows(2)
            .any(|w| w[0] == b'~' && w[1].is_ascii_digit())
        && !reserved
}

/// Whether a folder without a name in our lists may hold a mod's data: any plain
/// ASCII name (other letters have more than one form that a file system takes for
/// the same) that is not in [`CLOSED_FOLDERS`], has no dot (hidden folders, `.staging`),
/// and is not a known folder in other letters (`Mods` is `mods` on Windows).
fn data_folder(root: &str) -> bool {
    let lower = root.to_ascii_lowercase();
    root.is_ascii()
        && !root.contains('.')
        && !CLOSED_FOLDERS.contains(&lower.as_str())
        && lower != COREMODS
        && !ROOTS
            .iter()
            .chain(MOD_DATA_ROOTS)
            .any(|known| known.eq_ignore_ascii_case(root))
}

/// The names of a path and its extension without any `.disabled`, in lower case:
/// `/` between plain names that are safe on every system. `None` for any other.
fn parts_of(path: &str) -> Option<(Vec<&str>, String)> {
    if path.is_empty() || path.len() > MAX_PATH || path.starts_with('/') {
        return None;
    }
    let parts: Vec<&str> = path.split('/').collect();
    if parts.len() > MAX_DEPTH || !parts.iter().all(|p| plain(p)) {
        return None;
    }
    let name = parts[parts.len() - 1].to_ascii_lowercase();
    let name = name.trim_end_matches(DISABLED);
    let extension = name.rsplit_once('.').map_or("", |(_, e)| e).to_owned();
    Some((parts, extension))
}

/// A path of the folders and files we know by name, relative to the game
/// folder: in a folder of [`ROOTS`] or [`MOD_DATA_ROOTS`] or one of
/// [`ROOT_FILES`], no program, and a `.jar` or LiteLoader's `.litemod` only in
/// `mods/`, but for the jars right in `coremods/`, which holds nothing else.
/// What players send each other (own packs, room packs, the move to a phone)
/// keeps to it; both sides check it, so a new name here is refused by the
/// launchers from before it.
pub fn known_path(path: &str) -> bool {
    let Some((parts, extension)) = parts_of(path) else {
        return false;
    };
    let extension = extension.as_str();
    let placed = match parts.as_slice() {
        [file] => ROOT_FILES.contains(file),
        [root, ..] => ROOTS.contains(root) || MOD_DATA_ROOTS.contains(root) || *root == COREMODS,
        [] => false,
    };
    placed
        && !PROGRAMS.contains(&extension)
        && (!matches!(extension, "jar" | "litemod")
            || parts[0] == "mods"
            || (parts[0] == COREMODS && extension == "jar"))
        && (parts[0] != COREMODS || (parts.len() == 2 && extension == "jar"))
}

/// A path a pack may write, relative to the game folder: a [`known_path`], or
/// data in any other folder a mod may read ([`data_folder`]) and beside it
/// ([`ROOT_DATA`], [`ROOT_MEDIA`]), where no code and no program goes. A pack
/// leaves a folder out only when it is one of [`CLOSED_FOLDERS`], so a mod we
/// never heard of still finds its files. Never a memory dump.
pub fn pack_path(path: &str) -> bool {
    let Some((parts, extension)) = parts_of(path) else {
        return false;
    };
    let extension = extension.as_str();
    let data = match parts.as_slice() {
        [file] => ROOT_DATA.contains(file) || ROOT_MEDIA.contains(&extension),
        [root, ..] => data_folder(root),
        [] => false,
    };
    // `libx.so.61` is a library whatever its number.
    let library = parts
        .last()
        .is_some_and(|name| name.to_ascii_lowercase().contains(".so."));
    !library
        && !DUMPS.contains(&extension)
        && (known_path(path)
            || (data
                && !PROGRAMS.contains(&extension)
                && !matches!(extension, "jar" | "litemod" | "class")))
}

/// A folder a pack may bring that no rule above names: a mod's own data
/// (kept out of the rule the catalog shares, which keeps it private).
pub(crate) fn mod_data_folder(root: &str) -> bool {
    data_folder(root)
}

fn bad_pack() -> LauncherError {
    LauncherError::new(
        ErrorCode::UnsupportedVersionMetadata,
        "This modpack can’t be installed because the launcher doesn’t accept its files.",
    )
}

fn not_ready() -> LauncherError {
    LauncherError::invalid_input("The catalog is still preparing this modpack. Try again soon.")
}

pub(super) fn disk(e: &std::io::Error) -> LauncherError {
    LauncherError::from_io(e, "Copying the modpack’s files")
}

fn sha256_text(text: &str) -> bool {
    text.len() == 64 && text.bytes().all(|b| matches!(b, b'0'..=b'9' | b'a'..=b'f'))
}

// ----- what the catalog says -----

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct PackLoader {
    pub kind: String,
    pub version: String,
}

/// A file a pack lists, at the catalog's address.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct PackFile {
    pub path: String,
    pub size: u64,
    pub sha256: Option<String>,
    pub url: Option<url::Url>,
    /// The pack's author marked it optional for the client (CurseForge
    /// `required: false`, a `.mrpack`'s `client: optional`): put in turned off
    /// unless the player ticks it.
    pub optional: bool,
    /// What the catalog knows it as: hints for the list "Pack mods", never
    /// a reason to put anything in.
    pub project_id: Option<String>,
    pub title: Option<String>,
    pub icon: Option<String>,
    /// Projects of the same pack this file needs, as the catalog knows its
    /// version's dependencies: a hint for the pick, at most
    /// `MAX_REQUIRES`.
    pub requires: Vec<String>,
    /// Its project is a library other mods need: folded in the pick.
    pub library: bool,
    /// A file a player shared as their own, not one of the catalog's.
    pub players: bool,
}

/// Projects one pack file may name as needed.
const MAX_REQUIRES: usize = 32;

/// The archive, for its overrides.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PackArchive {
    pub size: u64,
    pub sha256: String,
    pub url: url::Url,
}

/// Recorded self-fix for a catalog modpack version.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct PackCheckFix {
    /// Jar file name in `mods/` to install turned off (`.disabled`).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub disable: Option<String>,
    /// Minimum JVM heap memory in MiB required by this pack version.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub memory_mib: Option<u32>,
    /// Required Java major version.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub java_major: Option<u16>,
}

impl PackCheckFix {
    pub fn is_empty(&self) -> bool {
        self.disable.is_none() && self.memory_mib.is_none() && self.java_major.is_none()
    }

    fn from_catalog(value: &Value) -> Option<Self> {
        let obj = value.as_object()?;
        let disable = obj
            .get("disable")
            .and_then(Value::as_str)
            .filter(|jar| {
                (5..=160).contains(&jar.len())
                    && jar.to_ascii_lowercase().ends_with(".jar")
                    && !jar.contains('/')
                    && !jar.contains('\\')
                    && !jar.contains("..")
                    && jar.bytes().all(|b| b.is_ascii_graphic() || b == b' ')
                    && pack_path(&format!("mods/{jar}"))
            })
            .map(str::to_owned);
        let memory_mib = obj
            .get("memoryMib")
            .and_then(Value::as_u64)
            .and_then(|v| u32::try_from(v).ok())
            .filter(|m| (2048..=16_384).contains(m));
        let java_major = obj
            .get("javaMajor")
            .and_then(Value::as_u64)
            .and_then(|v| u16::try_from(v).ok())
            .filter(|j| matches!(j, 8 | 11 | 16 | 17 | 21 | 25));
        let fix = Self {
            disable,
            memory_mib,
            java_major,
        };
        (!fix.is_empty()).then_some(fix)
    }
}

/// Catalog launch verification state and optional self-fix for a pack version.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct PackCheckInfo {
    /// `queued`, `static_fail`, `works` or `fails`.
    pub state: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub fix: Option<PackCheckFix>,
}

impl PackCheckInfo {
    fn from_catalog(value: &Value) -> Option<Self> {
        let state = match value["state"].as_str()? {
            s @ ("queued" | "static_fail" | "works" | "fails") => s.to_owned(),
            _ => return None,
        };
        let fix = PackCheckFix::from_catalog(&value["fix"]);
        Some(Self { state, fix })
    }
}

/// A modpack version as the catalog has it.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct PackInfo {
    /// `none`, `working`, `ready` or `failed`.
    pub state: String,
    /// Why it failed: a short code.
    pub error: Option<String>,
    pub game: Option<String>,
    pub loader: Option<PackLoader>,
    /// Files the catalog keeps already, of all.
    pub kept: u64,
    pub total: u64,
    /// Files the catalog left out (not for the client, or a path a pack may
    /// not write).
    pub skipped: u64,
    pub mods: u32,
    /// The archive and every file.
    pub total_bytes: u64,
    /// On a metered connection, why the download asks first.
    pub approval: Option<crate::state::dto::ApprovalRequest>,
    /// Launch verification state and recorded self-fix from the catalog.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub check: Option<PackCheckInfo>,
    #[serde(skip)]
    pub files: Vec<PackFile>,
    #[serde(skip)]
    pub archive: Option<PackArchive>,
    /// The mod IDs it installs, sorted, once the catalog has read every jar
    /// (stage 5); None before, past `MAX_MOD_IDS` or when any is odd.
    #[serde(skip)]
    pub mod_ids: Option<Vec<String>>,
    /// The graphics its author set, read strictly.
    #[serde(skip)]
    pub graphics: crate::graphics::PackGraphics,
}

/// The mod IDs of the catalog's answer: sorted, each once; None when absent,
/// too many or any is not a mod ID, so nothing is compared with a guess.
fn mod_ids(value: &Value) -> Option<Vec<String>> {
    let list = value.as_array().filter(|l| l.len() <= MAX_MOD_IDS)?;
    let ids = list
        .iter()
        .map(|id| {
            id.as_str()
                .filter(|id| super::content::mod_id(id))
                .map(str::to_owned)
        })
        .collect::<Option<std::collections::BTreeSet<_>>>()?;
    Some(ids.into_iter().collect())
}

impl PackInfo {
    fn failed(code: &str) -> Self {
        Self {
            state: "failed".to_owned(),
            error: Some(code.to_owned()),
            game: None,
            loader: None,
            kept: 0,
            total: 0,
            skipped: 0,
            mods: 0,
            total_bytes: 0,
            approval: None,
            check: None,
            files: Vec::new(),
            archive: None,
            mod_ids: None,
            graphics: crate::graphics::PackGraphics::default(),
        }
    }

    /// Recorded self-fix from the catalog's launch check, if any.
    pub fn check_fix(&self) -> Option<&PackCheckFix> {
        self.check.as_ref()?.fix.as_ref()
    }

    /// Reads the catalog's answer. Anything that does not fit (a path, a
    /// hash, an address, a loader) makes the pack `failed` with `bad_pack`.
    pub fn from(value: &Value) -> Self {
        Self::read(value).unwrap_or_else(|| Self::failed("bad_pack"))
    }

    fn read(value: &Value) -> Option<Self> {
        let state = match value["state"].as_str()? {
            s @ ("none" | "working" | "ready" | "failed") => s.to_owned(),
            _ => return None,
        };
        let error = value["error"]
            .as_str()
            .filter(|e| {
                !e.is_empty()
                    && e.len() <= 40
                    && e.bytes().all(|b| b.is_ascii_alphanumeric() || b == b'_')
            })
            .map(str::to_owned);
        let game = match &value["game"] {
            Value::Null => None,
            g => Some(
                g.as_str()
                    .filter(|g| crate::loader::valid_version(g))?
                    .to_owned(),
            ),
        };
        let loader = match &value["loader"] {
            Value::Null => None,
            l => {
                let kind = match l["kind"].as_str()? {
                    k @ ("fabric" | "quilt" | "forge" | "neoforge") => k.to_owned(),
                    _ => return None,
                };
                let version = l["version"]
                    .as_str()
                    .filter(|v| crate::loader::valid_version(v))?
                    .to_owned();
                Some(PackLoader { kind, version })
            }
        };
        let list = value["files"].as_array()?;
        if list.len() > MAX_FILES {
            return None;
        }
        let mut files = Vec::with_capacity(list.len());
        let mut seen = HashSet::new();
        for f in list {
            let path = f["path"].as_str().filter(|p| pack_path(p))?.to_owned();
            if !seen.insert(path.to_lowercase()) {
                return None;
            }
            let sha256 = match &f["sha256"] {
                Value::Null => None,
                s => Some(s.as_str().filter(|s| sha256_text(s))?.to_owned()),
            };
            let url = match (&sha256, f["url"].as_str()) {
                (Some(sha), Some(url)) => Some(our_file(url, sha)?),
                (None, _) => None,
                // Held back by the catalog's malware check: the pack fails.
                (Some(_), None) if f["held"] == true => None,
                (Some(_), None) => return None,
            };
            files.push(PackFile {
                path,
                size: f["size"].as_u64().filter(|s| *s > 0)?,
                sha256,
                url,
                optional: f["optional"] == true,
                project_id: f["projectId"]
                    .as_str()
                    .filter(|i| super::our_id(i))
                    .map(str::to_owned),
                title: f["title"]
                    .as_str()
                    .map(|t| super::line(t, 256))
                    .filter(|t| !t.is_empty()),
                icon: f["iconThumb"].as_str().and_then(super::our_picture),
                requires: f["requires"]
                    .as_array()
                    .into_iter()
                    .flatten()
                    .take(MAX_REQUIRES)
                    .filter_map(|p| p.as_str().filter(|p| super::our_id(p)))
                    .map(str::to_owned)
                    .collect(),
                library: f["library"] == true,
                players: f["source"] == "own",
            });
        }
        // A hint names only what the pack itself brings, never itself.
        let in_pack: HashSet<String> = files.iter().filter_map(|f| f.project_id.clone()).collect();
        for f in &mut files {
            let own = f.project_id.clone();
            let mut seen = HashSet::new();
            f.requires.retain(|p| {
                in_pack.contains(p) && own.as_ref() != Some(p) && seen.insert(p.clone())
            });
        }
        let a = &value["archive"];
        let archive = match (a["sha256"].as_str(), a["url"].as_str()) {
            (Some(sha), Some(url)) if sha256_text(sha) => Some(PackArchive {
                size: a["size"].as_u64().filter(|s| *s > 0)?,
                sha256: sha.to_owned(),
                url: our_file(url, sha)?,
            }),
            (None, _) | (_, None) => None,
            _ => return None,
        };
        let ready = state == "ready";
        if ready && (game.is_none() || archive.is_none() || files.iter().any(|f| f.url.is_none())) {
            return None;
        }
        let mods = files
            .iter()
            .filter(|f| f.path.starts_with("mods/") && f.path.ends_with(".jar"))
            .count()
            // And the ones inside the archive, where the catalog counted them.
            + value["modsInside"]
                .as_u64()
                .map_or(0, |n| usize::try_from(n).unwrap_or(MAX_OVERRIDES).min(MAX_OVERRIDES));
        Some(Self {
            state,
            error,
            game,
            loader,
            kept: files.iter().filter(|f| f.url.is_some()).count() as u64,
            // A CurseForge pack's files are listed once found; counted before.
            total: (files.len() as u64)
                .max(value["total"].as_u64().unwrap_or(0).min(MAX_FILES as u64)),
            skipped: value["skipped"].as_u64().unwrap_or(0),
            mods: u32::try_from(mods).unwrap_or(u32::MAX),
            total_bytes: files
                .iter()
                .map(|f| f.size)
                .chain(archive.iter().map(|a| a.size))
                .fold(0u64, u64::saturating_add),
            approval: None,
            check: PackCheckInfo::from_catalog(&value["check"]),
            files,
            archive,
            mod_ids: mod_ids(&value["modIds"]),
            graphics: crate::graphics::PackGraphics::from_catalog(&value["graphics"]),
        })
    }

    pub fn ready(&self) -> bool {
        self.state == "ready" && self.archive.is_some()
    }

    /// The loader to install with the game: Forge names its versions with
    /// the game's (`1.20.1-47.2.0`), the others on their own.
    pub fn loader_choice(&self) -> LauncherResult<Option<LoaderChoice>> {
        let Some(loader) = &self.loader else {
            return Ok(None);
        };
        let game = self.game.as_deref().ok_or_else(bad_pack)?;
        let kind = match loader.kind.as_str() {
            "fabric" | "legacy-fabric" | "legacyfabric" => LoaderKind::Fabric.for_game(game),
            "quilt" => LoaderKind::Quilt,
            "forge" => LoaderKind::Forge,
            "neoforge" => LoaderKind::NeoForge,
            "cleanroom" => LoaderKind::Cleanroom,
            "lwjgl3ify" => LoaderKind::Lwjgl3ify,
            "ornithe" => LoaderKind::Ornithe,
            "ornithe-quilt" => LoaderKind::OrnitheQuilt,
            "babric" => LoaderKind::Babric,
            "modloader" => LoaderKind::ModLoader,
            _ => return Err(bad_pack()),
        };
        let needs_game_prefix = (kind == LoaderKind::Forge
            && !loader.version.starts_with(&format!("{game}-")))
            || (kind == LoaderKind::NeoForge
                && game == crate::loader::meta::NEOFORGE_LEGACY_GAME
                && loader.version.starts_with("47.1."));
        let version = if needs_game_prefix {
            format!("{game}-{}", loader.version)
        } else {
            loader.version.clone()
        };
        let choice = LoaderChoice { kind, version };
        choice.validate().map_err(|_| bad_pack())?;
        Ok(Some(choice))
    }
}

// ----- what the installation records -----

/// A file a pack brought, with the SHA-256 it had.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct PackEntry {
    pub path: String,
    pub sha256: String,
}

/// The modpack an installation was made from.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct PackLock {
    pub project_id: String,
    pub version_id: String,
    pub title: String,
    pub version_number: String,
    #[serde(default)]
    pub icon: Option<String>,
    #[serde(default)]
    pub files: Vec<PackEntry>,
    #[serde(default)]
    pub overrides: Vec<PackEntry>,
    pub installed_at: i64,
    /// The code the pack was shared by (`share::read_code`), when it came by
    /// one: its updates are found by the code.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub share: Option<String>,
    /// "Update without asking": a new version by the code goes in at Play
    /// without asking (stage 3); off unless the player turned it on.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub auto_update: bool,
    /// The version by the code the player chose "Play as it is" for: not asked
    /// about again at Play.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub declined: Option<String>,
    /// "Do not get updates" (stage 5): its updates by the code are
    /// neither looked for nor offered, and the code's owner no longer lists
    /// this installation.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub unfollowed: bool,
    /// When the catalog last heard that this installation has the code's
    /// pack (the owner's list "Installed by"), unix seconds.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub listed: Option<i64>,
}

/// Who the pack is, from the catalog.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PackMeta {
    pub project_id: String,
    pub version_id: String,
    pub title: String,
    pub version_number: String,
    pub icon: Option<String>,
    /// The code the pack came by, as `share::read_code` keeps it.
    pub share: Option<String>,
}

impl PackMeta {
    pub fn new(project: &super::Project, version: &super::Version) -> LauncherResult<Self> {
        if !our_id(&project.id) || project.id != version.project_id {
            return Err(bad_pack());
        }
        Ok(Self {
            project_id: project.id.clone(),
            version_id: version.id.clone(),
            title: line(&project.title, 256),
            version_number: line(&version.number, 128),
            icon: project.icon.clone(),
            share: None,
        })
    }
}

/// What applying a pack did.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct PackReport {
    /// Files put in place or already right.
    pub files: u64,
    /// The player's own changes, left as they are.
    pub kept_yours: u64,
    /// Left out by the catalog or here: not for the client, or a path a pack
    /// may not write.
    pub left_out: u64,
    /// Files of the previous version the pack no longer has, removed.
    pub removed: u64,
    /// Mods the player removed that the new version has again (another
    /// version of the same project, or the same file): not brought back
    /// (stage 4).
    pub removed_by_you: u64,
    /// Pinned files left as they were, and copies of pinned projects not
    /// brought.
    pub pinned: u64,
}

/// What the player chose about a pack's files before it goes in.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct PackPicks {
    /// Removed by the player from the previous version: not brought back.
    pub removed: HashSet<String>,
    /// Put in turned off.
    pub off: HashSet<String>,
    /// Files of the new version that are another copy of a pinned project.
    pub held: HashSet<String>,
    /// The pack takes the installation to another Minecraft or loader: the mods' pins
    /// hold nothing and go with it ([`super::content::unpin_mods`]).
    pub moves: bool,
    /// Only a pack that brings its mods by its list goes in: the archive is
    /// read before the listed files, and mods or programs inside it refuse
    /// the pack ([`is_unlisted`]).
    pub listed_only: bool,
}

// ----- applying -----

/// The file at a path or its turned-off form, if it is a plain file with no link on
/// the way.
/// Its path is returned relative to `game`, as `path` is.
fn present(game: &Path, path: &str) -> Option<(String, bool)> {
    if !crate::sandbox::plain_way(game, Path::new(path)) {
        return None;
    }
    if fs::symlink_metadata(game.join(path)).is_ok_and(|m| m.is_file()) {
        return Some((path.to_owned(), false));
    }
    let off = format!("{path}{DISABLED}");
    fs::symlink_metadata(game.join(&off))
        .is_ok_and(|m| m.is_file())
        .then_some((off, true))
}

/// Something at a path that is not a plain file: a folder or a link.
fn in_the_way(path: &Path) -> bool {
    fs::symlink_metadata(path).is_ok_and(|m| !m.is_file())
}

/// SHA-256 of the plain file at `game/relative`, which the game may have written: opened
/// once without following a link or waiting on a pipe, and `None` past `max` bytes
///
pub(crate) fn sha256_in(game: &Path, relative: impl AsRef<Path>, max: u64) -> Option<String> {
    use sha2::Digest as _;
    let file = crate::storage::plain::open(game, relative.as_ref()).ok()??;
    if file.metadata().ok()?.len() > max {
        return None;
    }
    let mut file = file.take(max + 1);
    let mut hasher = sha2::Sha256::new();
    let mut buffer = vec![0u8; 64 * 1024];
    let mut total = 0u64;
    loop {
        let read = file.read(&mut buffer).ok()?;
        if read == 0 {
            break;
        }
        total += read as u64;
        if total > max {
            return None;
        }
        hasher.update(&buffer[..read]);
    }
    Some(hex::encode(hasher.finalize()))
}

/// What happens to one listed file.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum Fate {
    /// Already as the pack has it.
    Have,
    /// Downloaded into place; turned off afterwards when it was off.
    Fetch { off: bool },
    /// The player changed it, or something else is there: left alone.
    Yours,
    /// The player removed it from the previous version: not brought back.
    Removed,
    /// Pinned by the player, or another copy of a pinned project: left alone
    ///
    Pinned,
}

pub(super) fn fate(game: &Path, file: &PackFile, before: Option<&String>) -> Fate {
    let Some(sha) = &file.sha256 else {
        return Fate::Yours;
    };
    // A link the game put on the way is never followed: what is there counts as the
    // player's.
    if in_the_way(&game.join(&file.path)) || !crate::sandbox::plain_way(game, Path::new(&file.path))
    {
        return Fate::Yours;
    }
    match present(game, &file.path) {
        None => Fate::Fetch { off: false },
        Some((there, off)) => match sha256_in(game, &there, MAX_OVERRIDE) {
            Some(now) if now == *sha => Fate::Have,
            Some(now) if before == Some(&now) => Fate::Fetch { off },
            _ => Fate::Yours,
        },
    }
}

/// The archive's overrides that go in, by path in lower case: the path as
/// written, the entry and its layer; and how many entries stay out.
type Chosen = (BTreeMap<String, (String, usize, u8)>, u64);

fn choose<R: Read + std::io::Seek>(zip: &mut zip::ZipArchive<R>) -> LauncherResult<Chosen> {
    if zip.len() > MAX_ENTRIES {
        return Err(bad_pack());
    }
    // By path, the later layer winning; the same name in another case is the
    // same file on Windows and macOS.
    let mut chosen: BTreeMap<String, (String, usize, u8)> = BTreeMap::new();
    let mut left_out = 0u64;
    for index in 0..zip.len() {
        let Some(Ok(name)) = zip.name_for_index(index) else {
            continue;
        };
        let (rest, layer) = if let Some(rest) = name.strip_prefix("overrides/") {
            (rest, 0)
        } else if let Some(rest) = name.strip_prefix("client-overrides/") {
            (rest, 1)
        } else {
            continue;
        };
        if rest.is_empty() || rest.ends_with('/') {
            continue;
        }
        let rest = rest.to_owned();
        let entry = zip.by_index_raw(index).map_err(|_| bad_pack())?;
        if entry.is_dir() {
            continue;
        }
        if entry.is_symlink() || !pack_path(&rest) {
            left_out += 1;
            continue;
        }
        let key = rest.to_lowercase();
        if chosen.get(&key).is_none_or(|(_, _, l)| *l <= layer) {
            chosen.insert(key, (rest, index, layer));
        }
    }
    if chosen.len() > MAX_OVERRIDES {
        return Err(bad_pack());
    }
    Ok((chosen, left_out))
}

/// Refuses an archive whose overrides hold mods or programs: its list alone
/// says what it brings, and that is what the player agreed to.
fn only_listed(archive: &Path) -> LauncherResult<()> {
    let file = fs::File::open(archive).map_err(|e| disk(&e))?;
    let mut zip = zip::ZipArchive::new(std::io::BufReader::new(file)).map_err(|_| bad_pack())?;
    let (chosen, _) = choose(&mut zip)?;
    if chosen
        .values()
        .all(|(path, _, _)| !path.starts_with("mods/") && !super::publish::code_name(path))
    {
        Ok(())
    } else {
        Err(unlisted())
    }
}

fn unlisted() -> LauncherError {
    LauncherError::invalid_input(
        "You can’t install this room’s pack because it has mods that aren’t on its list. Ask the owner to open the world with mods again.",
    )
}

/// Whether a pack was refused for mods outside its list
/// ([`PackPicks::listed_only`]): trying again ends the same way.
pub fn is_unlisted(error: &LauncherError) -> bool {
    error.message == unlisted().message
}

/// Unpacks the overrides into the game folder; the pack's entries.
struct Unpacked {
    entries: Vec<PackEntry>,
    placed: u64,
    yours: u64,
    left_out: u64,
}

fn unpack(
    archive: &Path,
    game: &Path,
    staging: &Path,
    ours: &HashMap<String, HashSet<String>>,
    done: &AtomicU64,
    total: &AtomicU64,
    cancel: &CancelToken,
) -> LauncherResult<Unpacked> {
    let file = fs::File::open(archive).map_err(|e| disk(&e))?;
    let mut zip = zip::ZipArchive::new(std::io::BufReader::new(file)).map_err(|_| bad_pack())?;
    let (chosen, left_out) = choose(&mut zip)?;
    total.store(chosen.len() as u64, Ordering::Relaxed);
    fs::create_dir_all(staging).map_err(|e| disk(&e))?;
    let part = staging.join("override.part");
    let mut unpacked = Unpacked {
        entries: Vec::new(),
        placed: 0,
        yours: 0,
        left_out,
    };
    let mut written = 0u64;
    for (path, index, _) in chosen.into_values() {
        if cancel.is_cancelled() {
            return Err(LauncherError::new(
                ErrorCode::OperationCancelled,
                "The download was cancelled.",
            ));
        }
        let target = path.split('/').fold(game.to_path_buf(), |p, s| p.join(s));
        // A link the game put on the way is never followed.
        if !is_within(game, &target) || !crate::sandbox::plain_way(game, Path::new(&path)) {
            unpacked.left_out += 1;
            continue;
        }
        let sha = {
            use sha2::Digest as _;
            let mut entry = zip.by_index(index).map_err(|_| bad_pack())?;
            if entry.size() > MAX_OVERRIDE {
                return Err(bad_pack());
            }
            let mut out = fs::File::create(&part).map_err(|e| disk(&e))?;
            let mut hasher = sha2::Sha256::new();
            let mut buffer = vec![0u8; 64 * 1024];
            let mut size = 0u64;
            let mut limited = entry.by_ref().take(MAX_OVERRIDE + 1);
            loop {
                let read = limited.read(&mut buffer).map_err(|_| bad_pack())?;
                if read == 0 {
                    break;
                }
                size += read as u64;
                written += read as u64;
                if size > MAX_OVERRIDE || written > MAX_OVERRIDES_TOTAL {
                    let _ = fs::remove_file(&part);
                    return Err(bad_pack());
                }
                hasher.update(&buffer[..read]);
                out.write_all(&buffer[..read]).map_err(|e| disk(&e))?;
            }
            out.sync_all().map_err(|e| disk(&e))?;
            hex::encode(hasher.finalize())
        };
        let place = if in_the_way(&target) {
            false
        } else {
            match fs::symlink_metadata(&target) {
                Err(_) => true,
                Ok(_) => match sha256_in(game, &path, MAX_OVERRIDE) {
                    Some(now) if now == sha => {
                        unpacked.placed += 1;
                        unpacked.entries.push(PackEntry { path, sha256: sha });
                        done.fetch_add(1, Ordering::Relaxed);
                        continue;
                    }
                    Some(now) => ours.get(&path).is_some_and(|hashes| hashes.contains(&now)),
                    None => false,
                },
            }
        };
        let parent_ok = target.parent().is_some_and(|parent| {
            fs::create_dir_all(parent).is_ok() && crate::sandbox::plain_way(game, Path::new(&path))
        });
        if place && parent_ok {
            fs::rename(&part, &target).map_err(|e| disk(&e))?;
            unpacked.placed += 1;
        } else {
            unpacked.yours += 1;
        }
        // Recorded as the pack has it, so a later update still sees the
        // player's change.
        unpacked.entries.push(PackEntry { path, sha256: sha });
        done.fetch_add(1, Ordering::Relaxed);
    }
    let _ = fs::remove_file(&part);
    Ok(unpacked)
}

/// What the pack's lock records as brought by its listed files: what this
/// version put in place. A file held back for a pin was not put in, so
/// the previous version's file still there under a held path stays recorded in
/// its place: once the pin goes, the next update removes it as dropped, and the
/// held file never counts as one the player removed.
fn brought_files(
    files: &[PackFile],
    fates: &[Fate],
    before: Option<&PackLock>,
    pinned: &HashSet<String>,
    held: &HashSet<String>,
) -> Vec<PackEntry> {
    let put: HashSet<&str> = files
        .iter()
        .zip(fates)
        .filter(|(_, fate)| !matches!(fate, Fate::Pinned))
        .map(|(f, _)| f.path.as_str())
        .collect();
    files
        .iter()
        .zip(fates)
        .filter(|(_, fate)| !matches!(fate, Fate::Pinned))
        .filter_map(|(f, _)| {
            Some(PackEntry {
                path: f.path.clone(),
                sha256: f.sha256.clone()?,
            })
        })
        .chain(
            before
                .iter()
                .flat_map(|b| b.files.iter())
                .filter(|e| {
                    (pinned.contains(&e.path) || held.contains(&e.path))
                        && !put.contains(e.path.as_str())
                })
                .cloned(),
        )
        .collect()
}

/// Removes what the previous version brought and this one does not, where
/// it is still as that version left it.
fn remove_dropped(game: &Path, before: &[PackEntry], now: &HashSet<String>) -> u64 {
    // Where a name's case does not tell files apart (Windows, macOS), a file the pack
    // now spells another way is the same file: it stays.
    let same_file = |path: &str| {
        now.contains(path)
            || (cfg!(any(windows, target_os = "macos"))
                && now.iter().any(|n| n.eq_ignore_ascii_case(path)))
    };
    let mut removed = 0;
    for entry in before.iter().filter(|e| !same_file(&e.path)) {
        if !pack_path(&entry.path) {
            continue;
        }
        if let Some((there, _)) = present(game, &entry.path)
            && sha256_in(game, &there, MAX_OVERRIDE).as_deref() == Some(entry.sha256.as_str())
            && fs::remove_file(game.join(&there)).is_ok()
        {
            removed += 1;
        }
    }
    removed
}

/// Takes the pack out of an installation (blocking): a room its host opened again without
/// mods. What the player changed, added or pinned stays.
pub fn take_out(root: &DataRoot, id: InstanceId) -> LauncherResult<()> {
    let mut lock = load_lock(root, id);
    let Some(pack) = lock.pack.take() else {
        return Ok(());
    };
    let game = root.game_dir(id);
    let pinned = super::content::pinned_now(&game, &lock)
        .into_iter()
        .collect();
    remove_dropped(&game, &pack.files, &pinned);
    remove_dropped(&game, &pack.overrides, &pinned);
    save_lock(root, id, &lock)
}

impl Installer {
    /// Puts a ready pack into an installation: its files, then its
    /// overrides, then the record. A new installation and an update alike.
    #[allow(clippy::too_many_arguments)]
    pub async fn apply_pack(
        &self,
        root: &DataRoot,
        id: InstanceId,
        info: &PackInfo,
        meta: PackMeta,
        picks: &PackPicks,
        cancel: &CancelToken,
        emit: &(dyn Fn(Progress) + Send + Sync),
    ) -> LauncherResult<PackReport> {
        let (report, _) = self
            .apply_pack_with_sink(root, id, info, meta, picks, cancel, None, emit)
            .await?;
        Ok(report)
    }

    /// Like [`Self::apply_pack`], but forwards file downloads through `sink`
    /// when provided (for [`crate::install::service::InstallService`], giving
    /// speed, current file names and metered-connection approval) and returns
    /// the [`crate::download::DownloadReport`] alongside [`PackReport`].
    #[allow(clippy::too_many_arguments)]
    pub async fn apply_pack_with_sink(
        &self,
        root: &DataRoot,
        id: InstanceId,
        info: &PackInfo,
        meta: PackMeta,
        picks: &PackPicks,
        cancel: &CancelToken,
        sink: Option<&dyn crate::download::ProgressSink>,
        emit: &(dyn Fn(Progress) + Send + Sync),
    ) -> LauncherResult<(PackReport, crate::download::DownloadReport)> {
        if !info.ready() {
            return Err(not_ready());
        }
        let archive = info.archive.clone().ok_or_else(not_ready)?;
        let game = root.game_dir(id);
        fs::create_dir_all(&game).map_err(|e| disk(&e))?;
        let mut lock = load_lock(root, id);
        if picks.moves {
            super::content::unpin_mods(&mut lock);
        }
        let before = lock.pack.clone();
        // Pinned files stay as they are, and so does what would bring
        // another copy of a pinned project.
        let pinned = {
            let (game, lock) = (game.clone(), lock.clone());
            tokio::task::spawn_blocking(move || super::content::pinned_now(&game, &lock))
                .await
                .map_err(|_| LauncherError::internal("A file check stopped unexpectedly."))?
        };
        let old_files: HashMap<String, String> = before
            .iter()
            .flat_map(|p| p.files.iter())
            .map(|e| (e.path.clone(), e.sha256.clone()))
            .collect();
        // An override may replace what the pack brought before, or a file
        // this version lists at the same path.
        let mut ours: HashMap<String, HashSet<String>> = HashMap::new();
        let brought = before
            .iter()
            .flat_map(|p| p.overrides.iter().chain(p.files.iter()))
            .map(|e| (e.path.clone(), e.sha256.clone()));
        let listed = info
            .files
            .iter()
            .filter_map(|f| Some((f.path.clone(), f.sha256.clone()?)));
        for (path, sha) in brought.chain(listed) {
            ours.entry(path).or_default().insert(sha);
        }

        // What each listed file needs. Include any mod disabled by the
        // catalog's recorded self-fix so fresh installs turn it off.
        let fix_disable_path = info
            .check_fix()
            .and_then(|f| f.disable.as_deref())
            .map(|jar| format!("mods/{jar}"));
        let mut effective_off = picks.off.clone();
        if let Some(path) = &fix_disable_path {
            effective_off.insert(path.clone());
        }
        let fates: Vec<Fate> = {
            let (game, files, removed, off, held) = (
                game.clone(),
                info.files.clone(),
                picks.removed.clone(),
                effective_off.clone(),
                picks
                    .held
                    .iter()
                    .chain(&pinned)
                    .cloned()
                    .collect::<HashSet<_>>(),
            );
            tokio::task::spawn_blocking(move || {
                files
                    .iter()
                    .map(|f| {
                        let absent = present(&game, &f.path).is_none();
                        if held.contains(&f.path) {
                            Fate::Pinned
                        } else if removed.contains(&f.path) && absent {
                            Fate::Removed
                        } else {
                            match fate(&game, f, old_files.get(&f.path)) {
                                // Not there yet and unticked: put in turned
                                // off.
                                Fate::Fetch { off: false } if absent && off.contains(&f.path) => {
                                    Fate::Fetch { off: true }
                                }
                                other => other,
                            }
                        }
                    })
                    .collect()
            })
            .await
            .map_err(|_| LauncherError::internal("A file check stopped unexpectedly."))?
        };
        let staging = root.instance_dir(id).join("pack");
        let archive_path = format!("instances/{id}/pack/archive.mrpack");
        let mut requests = vec![DownloadRequest {
            source: crate::net::SourcePolicy::ModsCatalog,
            url: archive.url.clone(),
            path: archive_path.clone(),
            size: archive.size,
            digest: Digest::Sha256(Sha256::parse(&archive.sha256)?),
            label: Some(meta.title.clone()),
        }];
        let executor = Executor::new(
            self.transport.clone(),
            root.clone(),
            ExecutorConfig::patient(),
        );
        let fallback_sink = Sink {
            instance: id.to_string(),
            emit,
        };
        let active_sink: &dyn crate::download::ProgressSink = sink.unwrap_or(&fallback_sink);
        if picks.listed_only {
            executor
                .run(uuid::Uuid::new_v4(), requests.clone(), cancel, active_sink)
                .await?;
            let path = staging.join("archive.mrpack");
            let checked = tokio::task::spawn_blocking(move || only_listed(&path))
                .await
                .map_err(|_| LauncherError::internal("A file check stopped unexpectedly."))?;
            if let Err(refused) = checked {
                let _ = fs::remove_dir_all(&staging);
                return Err(refused);
            }
        }
        for (file, fate) in info.files.iter().zip(&fates) {
            if let (Fate::Fetch { .. }, Some(sha), Some(url)) = (fate, &file.sha256, &file.url) {
                requests.push(DownloadRequest {
                    source: crate::net::SourcePolicy::ModsCatalog,
                    url: url.clone(),
                    path: format!("instances/{id}/game/{}", file.path),
                    size: file.size,
                    digest: Digest::Sha256(Sha256::parse(sha)?),
                    label: file.path.rsplit('/').next().map(str::to_owned),
                });
            }
        }
        // What another installation has already is linked from the store.
        let requests = {
            let root = root.clone();
            tokio::task::spawn_blocking(move || super::depot::take(&root, requests))
                .await
                .map_err(|_| LauncherError::internal("A file check stopped unexpectedly."))?
        };
        let downloads = executor
            .run(uuid::Uuid::new_v4(), requests.clone(), cancel, active_sink)
            .await?;
        {
            let root = root.clone();
            let _ = tokio::task::spawn_blocking(move || super::depot::keep(&root, &requests)).await;
        }

        let mut report = PackReport {
            left_out: info.skipped,
            ..PackReport::default()
        };
        let had_before: HashSet<&str> = before
            .iter()
            .flat_map(|p| p.files.iter())
            .map(|e| e.path.as_str())
            .collect();
        for (file, fate) in info.files.iter().zip(&fates) {
            match fate {
                Fate::Have => {
                    report.files += 1;
                    // An install or update that stopped and goes on: what it put
                    // in before (no file of the previous version) is turned off as
                    // unticked, or as the player had the mod, too.
                    let on = game.join(&file.path);
                    let put_by_this = !had_before.contains(file.path.as_str());
                    if put_by_this && effective_off.contains(&file.path) && !in_the_way(&on) {
                        let off = game.join(format!("{}{DISABLED}", file.path));
                        if !off.exists() {
                            let _ = fs::rename(&on, &off);
                        }
                    }
                }
                Fate::Fetch { off } => {
                    report.files += 1;
                    if *off {
                        // The player had turned the old one off, or did not
                        // tick it.
                        let on = game.join(&file.path);
                        let off = game.join(format!("{}{DISABLED}", file.path));
                        let _ = fs::remove_file(&off);
                        let _ = fs::rename(&on, &off);
                    }
                }
                Fate::Yours => report.kept_yours += 1,
                Fate::Removed => report.removed_by_you += 1,
                Fate::Pinned => report.pinned += 1,
            }
        }

        // The overrides, with a count the interface sees.
        let done = Arc::new(AtomicU64::new(0));
        let total = Arc::new(AtomicU64::new(0));
        let unpacking = {
            let (archive, game, staging) = (
                root.instance_dir(id).join("pack").join("archive.mrpack"),
                game.clone(),
                staging.clone(),
            );
            let (done, total, cancel) = (Arc::clone(&done), Arc::clone(&total), cancel.clone());
            tokio::task::spawn_blocking(move || {
                unpack(&archive, &game, &staging, &ours, &done, &total, &cancel)
            })
        };
        tokio::pin!(unpacking);
        let mut ticker = tokio::time::interval(std::time::Duration::from_millis(250));
        let unpacked = loop {
            tokio::select! {
                result = &mut unpacking => break result,
                _ = ticker.tick() => emit(Progress {
                    instance_id: id.to_string(),
                    phase: "unpacking",
                    files: done.load(Ordering::Relaxed),
                    total_files: total.load(Ordering::Relaxed),
                    bytes: 0,
                    total_bytes: 0,
                }),
            }
        };
        let _ = fs::remove_dir_all(&staging);
        let unpacked =
            unpacked.map_err(|_| LauncherError::internal("Unpacking stopped unexpectedly."))??;
        report.files += unpacked.placed;
        report.kept_yours += unpacked.yours;
        report.left_out += unpacked.left_out;

        // If the catalog's recorded self-fix disables a mod that came from the
        // archive's overrides, turn it off on a fresh install.
        if before.is_none()
            && let Some(path) = &fix_disable_path
            && crate::sandbox::plain_way(&game, Path::new(path))
        {
            let on = game.join(path);
            let off = game.join(format!("{path}{DISABLED}"));
            if fs::symlink_metadata(&on).is_ok_and(|m| m.is_file()) && !off.exists() {
                let _ = fs::rename(&on, &off);
            }
        }

        // What the previous version brought and this one no longer has.
        let now: HashSet<String> = info
            .files
            .iter()
            .map(|f| f.path.clone())
            .chain(unpacked.entries.iter().map(|e| e.path.clone()))
            .collect();
        // A pinned file stays even when the pack drops it.
        let now: HashSet<String> = now.into_iter().chain(pinned.iter().cloned()).collect();
        if let Some(before) = &before {
            report.removed += remove_dropped(&game, &before.files, &now);
            report.removed += remove_dropped(&game, &before.overrides, &now);
        }

        // A pack that came by a code keeps it when updated another way, and
        // the player's choice about its updates.
        let same = before.as_ref().filter(|b| b.project_id == meta.project_id);
        let share = meta.share.or_else(|| same.and_then(|b| b.share.clone()));
        let auto_update = same.is_some_and(|b| b.auto_update);
        let unfollowed = same.is_some_and(|b| b.unfollowed);
        let listed = same.and_then(|b| b.listed);
        let mut lock = load_lock(root, id);
        if picks.moves {
            super::content::unpin_mods(&mut lock);
        }
        lock.pack = Some(PackLock {
            project_id: meta.project_id,
            version_id: meta.version_id,
            title: meta.title,
            version_number: meta.version_number,
            icon: meta.icon,
            files: brought_files(&info.files, &fates, before.as_ref(), &pinned, &picks.held),
            overrides: unpacked.entries,
            installed_at: chrono::Utc::now().timestamp(),
            share,
            auto_update,
            declined: None,
            unfollowed,
            listed,
        });
        lock.schema_version = crate::storage::document::SCHEMA_VERSION;
        save_lock(root, id, &lock)?;
        // Keys the pack's own `options.txt` puts together are its author's,
        // when that file is the one in place now.
        let pack_options = lock.pack.as_ref().and_then(|p| {
            p.overrides
                .iter()
                .find(|e| e.path == "options.txt")
                .map(|e| e.sha256.clone())
        });
        if let Some(sha) = pack_options
            && sha256_in(
                &game,
                "options.txt",
                crate::game_settings::MAX_OPTIONS_BYTES,
            )
            .as_ref()
                == Some(&sha)
        {
            let modifiers = crate::game_settings::keeps_modifiers(
                info.loader_choice().ok().flatten().map(|c| c.kind),
            );
            let _ = crate::game_settings::conflicts::take_pack_keys(root, id, modifiers);
        }
        emit(Progress {
            instance_id: id.to_string(),
            phase: "done",
            files: report.files,
            total_files: report.files,
            bytes: 0,
            total_bytes: 0,
        });
        Ok((report, downloads))
    }
}

// ----- what the interface sees of an installation's pack -----

/// The modpack an installation was made from, for its content view.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct PackSummary {
    pub project_id: String,
    pub version_id: String,
    pub title: String,
    pub version_number: String,
    pub icon: Option<String>,
    /// The code the pack came by, as the player sees it (`K7QM-3XRP`).
    pub share: Option<String>,
    /// "Update without asking" (stage 3).
    pub auto_update: bool,
    /// "Do not get updates" (stage 5).
    pub unfollowed: bool,
}

impl PackSummary {
    pub fn of(lock: &PackLock) -> Self {
        Self {
            project_id: lock.project_id.clone(),
            version_id: lock.version_id.clone(),
            title: lock.title.clone(),
            version_number: lock.version_number.clone(),
            icon: lock.icon.clone(),
            share: lock
                .share
                .as_deref()
                .and_then(super::share::read_code)
                .map(|code| super::share::shown(&code)),
            auto_update: lock.auto_update,
            unfollowed: lock.unfollowed,
        }
    }
}

// ----- newer versions -----

/// What the pack an installation was made from has newer.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(tag = "state", rename_all = "camelCase")]
pub enum Newest {
    /// A newer version to update to.
    Newer { version: Box<super::Version> },
    /// The installation has the newest version.
    Latest,
    /// The code the pack came by leads nowhere now: the installation works
    /// as it did, with no more updates.
    Revoked,
    /// Not on the catalog's pages, and the installation keeps no code: a
    /// pack installed by a code before installations kept it, or one the
    /// catalog no longer has.
    NeedsCode,
}

/// Whether a version's file is a pack archive.
fn pack_archive(name: &str) -> bool {
    let name = name.to_ascii_lowercase();
    name.ends_with(".mrpack") || name.ends_with(".zip")
}

/// The newest version of an installation's pack: by the code it came by,
/// else among the catalog's versions for its Minecraft version.
pub async fn newest<C: super::Catalog>(
    catalog: &C,
    pack: &PackLock,
    game: &str,
) -> LauncherResult<Newest> {
    if let Some(code) = pack.share.as_deref().and_then(super::share::read_code) {
        let Some(lead) = catalog.lead(&code).await? else {
            return Ok(Newest::Revoked);
        };
        // The code leads to another pack now: not this installation's.
        if lead.project != pack.project_id {
            return Ok(Newest::Revoked);
        }
        if lead.version == pack.version_id {
            return Ok(Newest::Latest);
        }
        let version = catalog.version(&lead.version).await?;
        if version.id != lead.version || version.project_id != pack.project_id {
            return Err(super::server());
        }
        return Ok(Newest::Newer {
            version: Box::new(version),
        });
    }
    let versions = match catalog.versions(&pack.project_id, Some(game), None).await {
        Ok(versions) => versions,
        Err(e) if e.message == super::not_found().message => return Ok(Newest::NeedsCode),
        Err(e) => return Err(e),
    };
    let current_pos = versions.iter().position(|v| v.id == pack.version_id);
    // A release is not updated to a beta or an alpha. A version the catalog no longer has
    // counts as a release, unless the pack has none.
    let is_release = |v: &super::Version| v.channel == "release";
    let on_release = current_pos.map_or_else(
        || versions.iter().any(is_release),
        |cur| is_release(&versions[cur]),
    );
    let is_ready = |v: &super::Version| {
        (!on_release || is_release(v))
            && v.files.iter().any(|f| pack_archive(&f.name))
            && !v.files.iter().any(|f| f.held)
    };
    let any_failed = versions
        .iter()
        .any(|v| v.pack_check.as_deref() == Some("fails"));
    let chosen_pos = versions
        .iter()
        .position(|v| is_ready(v) && v.pack_check.as_deref() == Some("works"))
        .or_else(|| {
            (!any_failed)
                .then(|| versions.iter().position(is_ready))
                .flatten()
        });
    Ok(match chosen_pos {
        // Versions are newest first; never offer the current version or an older one.
        Some(pos) if current_pos.is_none_or(|cur| pos < cur) => versions
            .into_iter()
            .nth(pos)
            .map_or(Newest::Latest, |version| Newest::Newer {
                version: Box::new(version),
            }),
        _ => Newest::Latest,
    })
}

/// Writes down the code an installation's pack came by; only for the pack
/// it was checked against.
pub fn keep_code(
    root: &DataRoot,
    id: InstanceId,
    project: &str,
    code: &str,
) -> LauncherResult<PackSummary> {
    let other = || LauncherError::invalid_input("This installation was made from another pack.");
    let code = super::share::read_code(code).ok_or_else(other)?;
    let mut lock = load_lock(root, id);
    let pack = lock
        .pack
        .as_mut()
        .filter(|p| p.project_id == project)
        .ok_or_else(other)?;
    pack.share = Some(code);
    let summary = PackSummary::of(pack);
    save_lock(root, id, &lock)?;
    Ok(summary)
}

/// Hashes looked up in one request (the catalog's `lookup`).
const LOOKUP: usize = 200;

/// Files of a new version the player removed from the previous one
/// (stage 4): a file of the previous version that is gone from the folder,
/// on or off, takes out the same path and, as the catalog names them, every
/// file of the same project. Without the catalog only the same path.
pub async fn removed_by_player<C: super::Catalog>(
    catalog: &C,
    game: &Path,
    before: &PackLock,
    info: &PackInfo,
) -> HashSet<String> {
    let gone: Vec<&PackEntry> = before
        .files
        .iter()
        .filter(|e| present(game, &e.path).is_none() && !in_the_way(&game.join(&e.path)))
        .collect();
    if gone.is_empty() {
        return HashSet::new();
    }
    let gone_paths: HashSet<&str> = gone.iter().map(|e| e.path.as_str()).collect();
    let mut removed: HashSet<String> = info
        .files
        .iter()
        .filter(|f| gone_paths.contains(f.path.as_str()))
        .map(|f| f.path.clone())
        .collect();
    let hashes = gone
        .iter()
        .map(|e| e.sha256.as_str())
        .chain(info.files.iter().filter_map(|f| f.sha256.as_deref()));
    let Some(project_of) = projects_of(catalog, hashes).await else {
        return removed;
    };
    let sha = |h: &str| Some(h.to_ascii_lowercase()).filter(|h| sha256_text(h));
    let projects: HashSet<&String> = gone
        .iter()
        .filter_map(|e| project_of.get(&sha(&e.sha256)?))
        .collect();
    for file in &info.files {
        if let Some(project) = file
            .sha256
            .as_deref()
            .and_then(sha)
            .and_then(|h| project_of.get(&h))
            && projects.contains(project)
        {
            removed.insert(file.path.clone());
        }
    }
    removed
}

/// Folders whose files the player may untick before an install:
/// configs, scripts and the rest go in as the pack has them.
const PICKABLE: &[&str] = &["mods/", "resourcepacks/", "shaderpacks/"];

/// Whether the player may leave a pack file out.
pub fn pickable(path: &str) -> bool {
    PICKABLE.iter().any(|folder| path.starts_with(folder))
}

/// The files the player unticked, as the interface sends them: each one a
/// file of this pack version the player may leave out, at most `MAX_FILES`.
/// Anything else turns the whole request down, so nothing is half-applied.
pub fn unticked(info: &PackInfo, paths: &[String]) -> LauncherResult<HashSet<String>> {
    let bad = || LauncherError::invalid_input("This list of mods doesn’t match the modpack.");
    if paths.len() > MAX_FILES {
        return Err(bad());
    }
    let listed: HashSet<&str> = info
        .files
        .iter()
        .map(|f| f.path.as_str())
        .filter(|p| pickable(p))
        .collect();
    paths
        .iter()
        .map(|p| {
            (pack_path(p) && listed.contains(p.as_str()))
                .then(|| p.clone())
                .ok_or_else(bad)
        })
        .collect()
}

/// The catalog's projects of these SHA-256 hashes; None when it could not
/// be asked.
async fn projects_of<C: super::Catalog>(
    catalog: &C,
    hashes: impl Iterator<Item = &str>,
) -> Option<HashMap<String, String>> {
    let hashes: Vec<String> = hashes
        .map(str::to_ascii_lowercase)
        .filter(|h| sha256_text(h))
        .collect::<std::collections::BTreeSet<_>>()
        .into_iter()
        .collect();
    let mut project_of = HashMap::new();
    for chunk in hashes.chunks(LOOKUP) {
        for f in catalog.lookup(chunk).await.ok()? {
            project_of.insert(f.hash, f.project_id);
        }
    }
    Some(project_of)
}

/// The files of a pack version to put in turned off.
///
/// A new installation: the ones the player unticked, or, without a choice,
/// the ones the pack's author marked optional.
///
/// An update: only files the folder does not have yet. Another version of a
/// project the player has turned off stays off, of one the player has on
/// stays on (the catalog names projects by hash). A project new to the pack
/// is off when the player unticked it, or, without a choice, when it is
/// optional. Without the catalog nothing is turned off but what the player
/// unticked, so a mod the player plays with is never switched off by a guess.
pub async fn turned_off<C: super::Catalog>(
    catalog: &C,
    game: &Path,
    before: Option<&PackLock>,
    info: &PackInfo,
    chosen: Option<&HashSet<String>>,
) -> HashSet<String> {
    let wanted_off =
        |f: &PackFile| chosen.map_or(f.optional, |c| c.contains(&f.path)) && pickable(&f.path);
    let Some(before) = before else {
        return info
            .files
            .iter()
            .filter(|f| wanted_off(f))
            .map(|f| f.path.clone())
            .collect();
    };
    let had: HashSet<&str> = before.files.iter().map(|e| e.path.as_str()).collect();
    let new: Vec<&PackFile> = info
        .files
        .iter()
        .filter(|f| pickable(&f.path) && !had.contains(f.path.as_str()))
        .filter(|f| present(game, &f.path).is_none())
        .collect();
    if new.is_empty() {
        return HashSet::new();
    }
    // How the player has each project of the previous version: on wins.
    let kept: Vec<(&PackEntry, bool)> = before
        .files
        .iter()
        .filter_map(|e| present(game, &e.path).map(|(_, off)| (e, off)))
        .collect();
    let hashes = kept
        .iter()
        .map(|(e, _)| e.sha256.as_str())
        .chain(new.iter().filter_map(|f| f.sha256.as_deref()));
    let Some(project_of) = projects_of(catalog, hashes).await else {
        return new
            .iter()
            .filter(|f| chosen.is_some_and(|c| c.contains(&f.path)))
            .map(|f| f.path.clone())
            .collect();
    };
    let mut on_before: HashMap<&str, bool> = HashMap::new();
    for (entry, off) in &kept {
        if let Some(project) = project_of.get(&entry.sha256.to_ascii_lowercase()) {
            let on = on_before.entry(project.as_str()).or_insert(false);
            *on |= !off;
        }
    }
    new.iter()
        .filter(|f| {
            let project = f
                .sha256
                .as_deref()
                .and_then(|h| project_of.get(&h.to_ascii_lowercase()))
                .or(f.project_id.as_ref());
            match project.and_then(|p| on_before.get(p.as_str())) {
                Some(on) => !on,
                None => wanted_off(f),
            }
        })
        .map(|f| f.path.clone())
        .collect()
}

/// Files of a pack version that would bring another copy of a project the
/// player pinned under another file name: they stay out. Without the
/// catalog nothing is held but the pinned paths themselves.
pub async fn held_by_pins<C: super::Catalog>(
    catalog: &C,
    game: &Path,
    lock: &super::content::ContentLock,
    info: &PackInfo,
) -> HashSet<String> {
    pins_against(catalog, game, lock, info).await.0
}

/// The pinned files that keep an installation from becoming this pack
/// version: another version at the same path, or another copy of the same
/// project, by their paths as on.
pub async fn pins_in_the_way<C: super::Catalog>(
    catalog: &C,
    game: &Path,
    lock: &super::content::ContentLock,
    info: &PackInfo,
) -> Vec<String> {
    let mut paths: Vec<String> = pins_against(catalog, game, lock, info)
        .await
        .1
        .into_iter()
        .collect();
    paths.sort();
    paths
}

/// What the pins hold of a pack version: its files that are another copy of
/// a pinned project, and the pins that differ from what it brings.
async fn pins_against<C: super::Catalog>(
    catalog: &C,
    game: &Path,
    lock: &super::content::ContentLock,
    info: &PackInfo,
) -> (HashSet<String>, HashSet<String>) {
    let pinned = super::content::pinned_now(game, lock);
    let pins: Vec<&super::content::Pin> = lock
        .pinned
        .iter()
        .filter(|p| pinned.contains(&p.path))
        .collect();
    if pins.is_empty() {
        return (HashSet::new(), HashSet::new());
    }
    // The same path with other bytes.
    let mut differ: HashSet<String> = pins
        .iter()
        .filter(|p| {
            info.files.iter().any(|f| {
                f.path == p.path
                    && f.sha256.as_deref().map(str::to_ascii_lowercase) != Some(p.sha256.clone())
            })
        })
        .map(|p| p.path.clone())
        .collect();
    let hashes = pins
        .iter()
        .map(|p| p.sha256.as_str())
        .chain(info.files.iter().filter_map(|f| f.sha256.as_deref()));
    let Some(project_of) = projects_of(catalog, hashes).await else {
        return (HashSet::new(), differ);
    };
    let pin_of: HashMap<&String, &String> = pins
        .iter()
        .filter_map(|p| Some((project_of.get(&p.sha256)?, &p.path)))
        .collect();
    let mut held = HashSet::new();
    for f in info.files.iter().filter(|f| !pinned.contains(&f.path)) {
        let project = f
            .sha256
            .as_deref()
            .and_then(|h| project_of.get(&h.to_ascii_lowercase()))
            .or(f.project_id.as_ref());
        if let Some(pin) = project.and_then(|p| pin_of.get(p)) {
            held.insert(f.path.clone());
            differ.insert((*pin).clone());
        }
    }
    (held, differ)
}

/// One file of a pack the player may untick, for the list "Pack mods".
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct PackItem {
    pub path: String,
    /// `mod`, `resourcepack` or `shader`.
    pub kind: &'static str,
    /// The file's name, for a file the catalog does not know.
    pub name: String,
    pub title: Option<String>,
    pub icon: Option<String>,
    pub project_id: Option<String>,
    pub optional: bool,
    /// Projects of the pack it needs.
    pub requires: Vec<String>,
    /// A library other mods need: folded in the pick.
    pub library: bool,
    pub size: u64,
}

/// The files of a pack version the player may untick, in the pack's order.
pub fn items(info: &PackInfo) -> Vec<PackItem> {
    info.files
        .iter()
        .filter_map(|f| {
            let kind = match f.path.split('/').next()? {
                "mods" => "mod",
                "resourcepacks" => "resourcepack",
                "shaderpacks" => "shader",
                _ => return None,
            };
            Some(PackItem {
                path: f.path.clone(),
                kind,
                name: line(f.path.rsplit('/').next().unwrap_or_default(), 256),
                title: f.title.clone(),
                icon: f.icon.clone(),
                project_id: f.project_id.clone(),
                optional: f.optional,
                requires: f.requires.clone(),
                library: f.library,
                size: f.size,
            })
        })
        .collect()
}

/// A new version by the code, to ask about at Play (stage 3).
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct PackDue {
    pub version: Box<super::Version>,
    /// The code as the player sees it (`K7QM-3XRP`).
    pub code: String,
    /// "Update without asking": it goes in without asking.
    pub auto: bool,
}

/// The version by the code to ask about at Play: none for a pack that came
/// another way, with no newer version, or one the player chose to play
/// without (unless its updates go in without asking).
pub async fn due<C: super::Catalog>(
    catalog: &C,
    pack: &PackLock,
    game: &str,
) -> LauncherResult<Option<PackDue>> {
    if pack
        .share
        .as_deref()
        .and_then(super::share::read_code)
        .is_none()
    {
        return Ok(None);
    }
    Ok(due_of(pack, newest(catalog, pack, game).await?))
}

/// The version to ask about at Play, from what `newest` found; none for a
/// pack the player gets no updates of.
pub fn due_of(pack: &PackLock, found: Newest) -> Option<PackDue> {
    if pack.unfollowed {
        return None;
    }
    let code = pack.share.as_deref().and_then(super::share::read_code)?;
    let Newest::Newer { version } = found else {
        return None;
    };
    if !pack.auto_update && pack.declined.as_deref() == Some(version.id.as_str()) {
        return None;
    }
    Some(PackDue {
        version,
        code: super::share::shown(&code),
        auto: pack.auto_update,
    })
}

/// The player's answer at Play: `declined` is the version they played
/// without, `auto` whether updates go in without asking from then on, and
/// `unfollowed` ("Do not get updates") whether they want them at all.
pub fn answer(
    root: &DataRoot,
    id: InstanceId,
    declined: Option<&str>,
    auto: bool,
    unfollowed: Option<bool>,
) -> LauncherResult<PackSummary> {
    if declined.is_some_and(|v| !our_id(v)) {
        return Err(LauncherError::invalid_input(
            "This version is not in the catalog.",
        ));
    }
    let mut lock = load_lock(root, id);
    let pack = lock
        .pack
        .as_mut()
        .filter(|p| p.share.is_some())
        .ok_or_else(|| {
            LauncherError::invalid_input("This installation’s modpack wasn’t added with a code.")
        })?;
    pack.auto_update = auto;
    if let Some(version) = declined {
        pack.declined = Some(version.to_owned());
    }
    if let Some(unfollowed) = unfollowed {
        pack.unfollowed = unfollowed;
        // Said again to the catalog at once when followed again.
        pack.listed = None;
    }
    let summary = PackSummary::of(pack);
    save_lock(root, id, &lock)?;
    Ok(summary)
}

// ----- exporting -----

/// Folders an export takes, besides worlds when asked.
const EXPORT_FOLDERS: &[&str] = &[
    "mods",
    "resourcepacks",
    "shaderpacks",
    "config",
    "defaultconfigs",
    "configureddefaults",
    "kubejs",
    "scripts",
    "datapacks",
    "global_packs",
    "global_data_packs",
    "global_resource_packs",
    "generated_datapacks",
    "openloader",
    "packmenu",
    "resources",
    "patchouli_books",
    "schematics",
    "customization",
    "tacz",
    "addonpacks",
    "addons",
    "bamopacks",
    "maps",
    "template",
    "ftbteambases",
    "fancymenu_data",
    "fancymenu_instance_data",
    "paintings",
    "quests_structures",
    "shrines-saves",
    "packcore",
    "configs",
    "styles",
];
/// The game's own settings, when asked (never `servers.dat`: the player's
/// server list stays private).
const EXPORT_OPTIONS: &[&str] = &["options.txt", "optionsof.txt", "optionsshaders.txt"];
/// Folders whose files Modrinth may host, named in the index instead of
/// copied.
pub(super) const LINKABLE: &[&str] = &["mods", "resourcepacks", "shaderpacks"];
const MAX_EXPORT_FILES: usize = 20_000;
const MAX_EXPORT_BYTES: u64 = 4 * 1024 * 1024 * 1024;
const MAX_LOOKED_UP: usize = 1000;

/// An address on Modrinth's CDN, the only kind an export names.
pub fn modrinth_download(raw: &str) -> bool {
    raw.len() <= 2048
        && !raw.chars().any(|c| c.is_control() || c.is_whitespace())
        && url::Url::parse(raw).is_ok_and(|u| {
            u.scheme() == "https"
                && u.host_str() == Some("cdn.modrinth.com")
                && u.port().is_none()
                && u.username().is_empty()
                && u.password().is_none()
        })
}

/// What goes into an export besides mods, packs, shaders and configs.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct ExportChoice {
    pub worlds: bool,
    pub options: bool,
    /// With `worlds`, only these worlds (folder names in `saves/`); none
    /// named means every world.
    #[serde(default)]
    pub saves: Vec<String>,
}

impl ExportChoice {
    /// The folders under the game folder its worlds come from: `saves`, or
    /// each named world that is a plain folder name.
    fn world_roots(&self) -> Vec<String> {
        if !self.worlds {
            return Vec::new();
        }
        if self.saves.is_empty() {
            return vec!["saves".to_owned()];
        }
        let mut seen = std::collections::HashSet::new();
        self.saves
            .iter()
            .take(MAX_SAVES)
            .filter(|name| seen.insert(name.as_str()))
            .filter(|name| {
                !name.is_empty()
                    && name.len() <= 255
                    && !name.starts_with('.')
                    && !name.contains(['/', '\\', '\0'])
                    && !name.chars().any(char::is_control)
            })
            .map(|name| format!("saves/{name}"))
            .collect()
    }
}

/// Worlds named in one choice at most.
const MAX_SAVES: usize = 200;

/// What an export holds.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ExportReport {
    /// Files named by their address on Modrinth.
    pub linked: u64,
    /// Files copied into the archive.
    pub bundled: u64,
    pub bytes: u64,
}

/// Who the export says it is.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ExportInfo {
    pub name: String,
    pub version_number: String,
    pub game: String,
    pub loader: Option<LoaderChoice>,
    /// What the pack sets for 26.2+; other launchers skip the keys.
    pub graphics: crate::graphics::PackGraphics,
}

pub(crate) struct Gathered {
    pub(crate) path: String,
    pub(crate) full: PathBuf,
    pub(crate) size: u64,
    /// SHA-1, SHA-512 and SHA-256 of a file that may be on Modrinth.
    pub(crate) hashes: Option<(String, String, String)>,
}

impl Gathered {
    /// The file as it is now, read through no link the game swapped in since it was
    /// gathered, and no more of it than was gathered.
    pub(crate) fn open(&self) -> std::io::Result<std::io::Take<fs::File>> {
        crate::storage::plain::open_found(&self.full, &self.path)?
            .map(|file| file.take(self.size))
            .ok_or_else(|| std::io::Error::from(std::io::ErrorKind::NotFound))
    }

    /// [`hashes_of`] the file as it is now, read through no link: an error when it is no
    /// longer the size it was gathered at.
    pub(crate) fn hashes_now(&self) -> std::io::Result<(String, String, String)> {
        let file = crate::storage::plain::open_found(&self.full, &self.path)?
            .ok_or_else(|| std::io::Error::from(std::io::ErrorKind::NotFound))?;
        if file.metadata()?.len() != self.size {
            return Err(std::io::Error::other("changed since it was gathered"));
        }
        let (hashes, read) = hashes_counted(file.take(self.size + 1))?;
        if read == self.size {
            Ok(hashes)
        } else {
            Err(std::io::Error::other("changed since it was gathered"))
        }
    }
}

fn too_large() -> LauncherError {
    LauncherError::invalid_input("This installation is too large to export as a modpack.")
}

/// SHA-1, SHA-512 and SHA-256 of a file the launcher wrote or was handed; a file a
/// game may have written is hashed with [`Gathered::hashes_now`].
pub(crate) fn hashes_of(path: &Path) -> std::io::Result<(String, String, String)> {
    hashes_counted(fs::File::open(path)?).map(|(hashes, _)| hashes)
}

/// The hashes of all `file` gives, and how many bytes that was.
fn hashes_counted(mut file: impl Read) -> std::io::Result<((String, String, String), u64)> {
    use sha1::Digest as _;
    let mut total = 0u64;
    let (mut one, mut five, mut two) =
        (sha1::Sha1::new(), sha2::Sha512::new(), sha2::Sha256::new());
    let mut buffer = vec![0u8; 64 * 1024];
    loop {
        let read = file.read(&mut buffer)?;
        if read == 0 {
            break;
        }
        total += read as u64;
        one.update(&buffer[..read]);
        five.update(&buffer[..read]);
        two.update(&buffer[..read]);
    }
    Ok((
        (
            hex::encode(one.finalize()),
            hex::encode(five.finalize()),
            hex::encode(two.finalize()),
        ),
        total,
    ))
}

/// Words in a file's name that mark what a mod keeps for this player alone: a
/// sign-in, a key, a session.
const PRIVATE_WORDS: &[&str] = &[
    "token",
    "credential",
    "secret",
    "password",
    "passwd",
    "session",
];

/// A file no export or published pack takes, whatever folder holds it: hidden
/// files and folders (`.git`, `.env`), logs, and names that say they hold a
/// sign-in. Exports, own packs and room packs go to other people, and the player
/// sees only how many files they hold.
/// Mods, resource packs and shaders are what they are named, so the rule leaves
/// them alone (a mod may be called `SessionLib.jar`).
pub(crate) fn private_file(path: &str) -> bool {
    if LINKABLE.contains(&path.split('/').next().unwrap_or_default()) {
        return false;
    }
    let lower = path.to_ascii_lowercase();
    let name = lower.rsplit('/').next().unwrap_or_default();
    lower.split('/').any(|part| part.starts_with('.'))
        || name.split('.').skip(1).any(|e| e == "log")
        || name.ends_with(".log.gz")
        || PRIVATE_WORDS.iter().any(|w| name.contains(w))
}

/// A file a loader or another launcher keeps inside `mods/` for itself: under
/// a hidden folder (Prism's `.index`, Connector's `.connector`) or Forge
/// 1.12.2's `memory_repo`. No pack carries it; the loader makes it again.
pub(crate) fn loader_cache(path: &str) -> bool {
    let mut parts = path.split('/');
    if parts.next() != Some("mods") {
        return false;
    }
    let folders: Vec<&str> = parts.collect();
    folders
        .split_last()
        .map(|(_, folders)| folders)
        .unwrap_or_default()
        .iter()
        .any(|f| f.starts_with('.') || f.eq_ignore_ascii_case("memory_repo"))
}

/// The files an export takes: plain files by the pack path rules, turned-off
/// ones, private ones ([`private_file`]) and links left out, bounded in count and
/// size.
pub(crate) fn gather(game: &Path, choice: ExportChoice) -> LauncherResult<Vec<Gathered>> {
    gather_only(game, choice, &|_| true)
}

/// [`gather`] of the files whose path `wanted` takes: the others are neither read nor
/// count toward the bounds.
pub(crate) fn gather_only(
    game: &Path,
    choice: ExportChoice,
    wanted: &dyn Fn(&str) -> bool,
) -> LauncherResult<Vec<Gathered>> {
    let mut out = Vec::new();
    let mut total = 0u64;
    let mut add = |path: String, full: PathBuf, size: u64| -> LauncherResult<()> {
        if path.ends_with(DISABLED)
            || !known_path(&path)
            || !wanted(&path)
            || private_file(&path)
            || loader_cache(&path)
        {
            return Ok(());
        }
        total = total.saturating_add(size);
        if out.len() >= MAX_EXPORT_FILES || total > MAX_EXPORT_BYTES {
            return Err(too_large());
        }
        let linkable = LINKABLE.contains(&path.split('/').next().unwrap_or_default());
        let mut found = Gathered {
            path,
            full,
            size,
            hashes: None,
        };
        if linkable {
            found.hashes = Some(found.hashes_now().map_err(|e| disk(&e))?);
        }
        out.push(found);
        Ok(())
    };
    let mut roots: Vec<String> = EXPORT_FOLDERS.iter().map(|f| (*f).to_owned()).collect();
    roots.extend(choice.world_roots());
    for root in roots {
        // A root that is itself a link or junction leads out of the game
        // folder: left out like the links below it.
        let plain_dir = |p: &Path| fs::symlink_metadata(p).is_ok_and(|m| m.is_dir());
        if !plain_dir(&game.join(&root)) || (root.contains('/') && !plain_dir(&game.join("saves")))
        {
            continue;
        }
        let depth = root.matches('/').count() + 1;
        let mut stack = vec![(root.clone(), game.join(&root), depth)];
        while let Some((relative, dir, depth)) = stack.pop() {
            let Ok(entries) = fs::read_dir(&dir) else {
                continue;
            };
            let mut entries: Vec<_> = entries.flatten().collect();
            entries.sort_by_key(fs::DirEntry::file_name);
            for entry in entries {
                let Some(name) = entry.file_name().to_str().map(str::to_owned) else {
                    continue;
                };
                let Ok(meta) = fs::symlink_metadata(entry.path()) else {
                    continue;
                };
                let path = format!("{relative}/{name}");
                if meta.is_dir() && depth < MAX_DEPTH {
                    stack.push((path, entry.path(), depth + 1));
                } else if meta.is_file() {
                    add(path, entry.path(), meta.len())?;
                }
            }
        }
    }
    if choice.options {
        for name in EXPORT_OPTIONS {
            let full = game.join(name);
            if let Ok(meta) = fs::symlink_metadata(&full)
                && meta.is_file()
            {
                add((*name).to_owned(), full, meta.len())?;
            }
        }
    }
    Ok(out)
}

/// The loader as a `.mrpack` names it in `dependencies`: Forge without the
/// game version in front.
pub(crate) fn loader_dependency(game: &str, loader: &LoaderChoice) -> (&'static str, String) {
    match loader.kind {
        // Legacy Fabric runs Fabric's own loader; the game version tells
        // the two apart.
        LoaderKind::Fabric | LoaderKind::LegacyFabric => ("fabric-loader", loader.version.clone()),
        LoaderKind::Quilt => ("quilt-loader", loader.version.clone()),
        // Not in the format: Ornithe's mods need its mappings, which no
        // `fabric-loader` entry says.
        LoaderKind::Ornithe => ("ornithe", loader.version.clone()),
        LoaderKind::OrnitheQuilt => ("ornithe-quilt", loader.version.clone()),
        LoaderKind::Babric => ("babric", loader.version.clone()),
        LoaderKind::Forge => (
            "forge",
            loader
                .version
                .strip_prefix(&format!("{game}-"))
                .unwrap_or(&loader.version)
                .to_owned(),
        ),
        LoaderKind::NeoForge => (
            "neoforge",
            if game == crate::loader::meta::NEOFORGE_LEGACY_GAME {
                loader
                    .version
                    .strip_prefix(&format!("{game}-"))
                    .unwrap_or(&loader.version)
                    .to_owned()
            } else {
                loader.version.clone()
            },
        ),
        // Not in the format; other launchers skip what they do not know.
        LoaderKind::OptiFine => ("optifine", loader.version.clone()),
        LoaderKind::LiteLoader => ("liteloader", loader.version.clone()),
        LoaderKind::ModLoader => ("modloader", loader.version.clone()),
        LoaderKind::Cleanroom => ("cleanroom", loader.version.clone()),
        LoaderKind::Lwjgl3ify => ("lwjgl3ify", loader.version.clone()),
        LoaderKind::LabyMod => ("labymod", loader.version.clone()),
    }
}

fn index_json(info: &ExportInfo, linked: &[(&Gathered, String)]) -> Value {
    let mut dependencies = serde_json::Map::new();
    dependencies.insert("minecraft".to_owned(), info.game.clone().into());
    if let Some(loader) = &info.loader {
        let (name, version) = loader_dependency(&info.game, loader);
        dependencies.insert(name.to_owned(), version.into());
    }
    let files: Vec<Value> = linked
        .iter()
        .filter_map(|(file, url)| {
            let (sha1, sha512, _) = file.hashes.as_ref()?;
            Some(serde_json::json!({
                "path": file.path,
                "hashes": { "sha1": sha1, "sha512": sha512 },
                "downloads": [url],
                "fileSize": file.size,
            }))
        })
        .collect();
    let mut index = serde_json::json!({
        "formatVersion": 1,
        "game": "minecraft",
        "versionId": info.version_number,
        "name": info.name,
        "files": files,
        "dependencies": dependencies,
    });
    info.graphics.write(&mut index);
    index
}

/// Writes an archive: its own files (the index first), then the bundled
/// ones under `overrides/`, into `<to>.part` renamed at the end.
fn write_archive(
    to: &Path,
    own: &[(&str, Vec<u8>)],
    bundled: &[&Gathered],
    cancel: &CancelToken,
) -> LauncherResult<()> {
    let write = |e: std::io::Error| LauncherError::from_io(&e, "Writing the modpack");
    let zipped = |_| LauncherError::internal("Couldn’t save the modpack.");
    let mut part = to.as_os_str().to_owned();
    part.push(".part");
    let part = PathBuf::from(part);
    let result = (|| {
        let file = fs::File::create(&part).map_err(write)?;
        let mut zip = zip::ZipWriter::new(std::io::BufWriter::new(file));
        let options = zip::write::SimpleFileOptions::default()
            .compression_method(zip::CompressionMethod::Deflated);
        for (name, bytes) in own {
            zip.start_file(*name, options).map_err(zipped)?;
            zip.write_all(bytes).map_err(write)?;
        }
        for file in bundled {
            if cancel.is_cancelled() {
                return Err(LauncherError::new(
                    ErrorCode::OperationCancelled,
                    "The export was cancelled.",
                ));
            }
            let options = options.large_file(file.size >= u64::from(u32::MAX) / 2);
            zip.start_file(format!("overrides/{}", file.path), options)
                .map_err(zipped)?;
            let mut source = file.open().map_err(write)?;
            std::io::copy(&mut source, &mut zip).map_err(write)?;
        }
        let mut out = zip.finish().map_err(zipped)?;
        out.flush().map_err(write)?;
        out.get_ref().sync_all().map_err(write)?;
        Ok(())
    })();
    match result {
        Ok(()) => fs::rename(&part, to).map_err(write),
        Err(e) => {
            let _ = fs::remove_file(&part);
            Err(e)
        }
    }
}

/// The name of the index in an archive.
pub const INDEX: &str = "modrinth.index.json";

/// Saves an installation as a `.mrpack`: files the catalog knows from
/// Modrinth are named by their address there, everything else is copied
/// into the overrides. Without the catalog, everything is copied.
pub async fn export<C: super::Catalog>(
    catalog: &C,
    game: &Path,
    info: ExportInfo,
    choice: ExportChoice,
    to: PathBuf,
    cancel: &CancelToken,
) -> LauncherResult<ExportReport> {
    let gathered = {
        let game = game.to_path_buf();
        tokio::task::spawn_blocking(move || gather(&game, choice))
            .await
            .map_err(|_| LauncherError::internal("A file check stopped unexpectedly."))??
    };
    // Which files the catalog has from Modrinth: its versions with the same
    // SHA-256, then their file with an address on Modrinth's CDN.
    let shas: Vec<String> = gathered
        .iter()
        .filter_map(|g| g.hashes.as_ref().map(|h| h.2.clone()))
        .collect();
    let mut versions: Vec<String> = Vec::new();
    for chunk in shas.chunks(200) {
        let Ok(found) = catalog.lookup(chunk).await else {
            versions.clear();
            break;
        };
        for f in found {
            if !versions.contains(&f.version_id) && versions.len() < MAX_LOOKED_UP {
                versions.push(f.version_id);
            }
        }
    }
    let mut origins: HashMap<String, String> = HashMap::new();
    for id in &versions {
        if cancel.is_cancelled() {
            break;
        }
        if let Ok(version) = catalog.version(id).await {
            for file in version.files {
                if let (Some(sha), Some(origin)) = (file.sha256, file.origin) {
                    origins.insert(sha, origin);
                }
            }
        }
    }
    let mut linked: Vec<(&Gathered, String)> = Vec::new();
    let mut bundled: Vec<&Gathered> = Vec::new();
    for g in &gathered {
        match g.hashes.as_ref().and_then(|h| origins.get(&h.2)) {
            Some(url) => linked.push((g, url.clone())),
            None => bundled.push(g),
        }
    }
    let report = ExportReport {
        linked: linked.len() as u64,
        bundled: bundled.len() as u64,
        bytes: bundled.iter().map(|g| g.size).sum(),
    };
    let index = index_json(&info, &linked);
    let bundled: Vec<Gathered> = bundled
        .into_iter()
        .map(|g| Gathered {
            path: g.path.clone(),
            full: g.full.clone(),
            size: g.size,
            hashes: None,
        })
        .collect();
    let cancel = cancel.clone();
    tokio::task::spawn_blocking(move || {
        let refs: Vec<&Gathered> = bundled.iter().collect();
        write_archive(
            &to,
            &[(INDEX, index.to_string().into_bytes())],
            &refs,
            &cancel,
        )
    })
    .await
    .map_err(|_| LauncherError::internal("Couldn’t save the modpack."))??;
    Ok(report)
}

/// The archive an export writes.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum ExportFormat {
    /// Modrinth's `.mrpack`, which Prism and most launchers open.
    #[default]
    Mrpack,
    /// A zip the CurseForge app imports: `manifest.json`, `overrides/` and
    /// `modlist.html`.
    Curseforge,
}

/// The manifest's name in a CurseForge archive.
pub const CURSEFORGE_MANIFEST: &str = "manifest.json";

/// The loader as the CurseForge app names it, `forge-47.2.0`; `None` for the
/// loaders it does not install.
pub fn curseforge_loader(game: &str, loader: &LoaderChoice) -> Option<String> {
    let (name, version) = match loader.kind {
        LoaderKind::Forge | LoaderKind::NeoForge | LoaderKind::Fabric | LoaderKind::Quilt => {
            loader_dependency(game, loader)
        }
        _ => return None,
    };
    let name = match name {
        "fabric-loader" => "fabric",
        "quilt-loader" => "quilt",
        other => other,
    };
    (!version.is_empty()
        && version.len() <= 64
        && version
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || matches!(b, b'.' | b'-' | b'+' | b'_')))
    .then(|| format!("{name}-{version}"))
}

fn manifest_json(
    info: &ExportInfo,
    loader: &str,
    linked: &[(&Gathered, crate::mods::CurseforgeFile, String)],
) -> Value {
    let files: Vec<Value> = linked
        .iter()
        .map(|(_, cf, _)| {
            serde_json::json!({ "projectID": cf.project, "fileID": cf.file, "required": true })
        })
        .collect();
    serde_json::json!({
        "minecraft": {
            "version": info.game,
            "modLoaders": [{ "id": loader, "primary": true }],
        },
        "manifestType": "minecraftModpack",
        "manifestVersion": 1,
        "name": info.name,
        "version": info.version_number,
        // Empty: neither the Minecraft nick nor the system's name goes to a
        // friend unasked.
        "author": "",
        "files": files,
        "overrides": "overrides",
    })
}

/// Text fit for HTML: the five characters that mean something there escaped.
fn html_text(text: &str) -> String {
    let mut out = String::with_capacity(text.len());
    for c in text.chars() {
        match c {
            '&' => out.push_str("&amp;"),
            '<' => out.push_str("&lt;"),
            '>' => out.push_str("&gt;"),
            '"' => out.push_str("&quot;"),
            '\'' => out.push_str("&#39;"),
            c if c.is_control() => out.push(' '),
            c => out.push(c),
        }
    }
    out
}

/// The list the CurseForge app shows beside a pack: each linked file's name
/// with a link to its project on CurseForge, by number only.
fn modlist_html(linked: &[(&Gathered, crate::mods::CurseforgeFile, String)]) -> String {
    let mut out = String::from("<ul>\n");
    for (_, cf, name) in linked {
        out.push_str(&format!(
            "<li><a href=\"https://www.curseforge.com/projects/{}\">{}</a></li>\n",
            cf.project,
            html_text(name)
        ));
    }
    out.push_str("</ul>\n");
    out
}

/// Saves an installation as a CurseForge app zip: files the catalog
/// knows on CurseForge are named by their numbers in `manifest.json`,
/// everything else is copied into the overrides by the `.mrpack` rules.
pub async fn export_curseforge<C: super::Catalog>(
    catalog: &C,
    game: &Path,
    info: ExportInfo,
    choice: ExportChoice,
    to: PathBuf,
    cancel: &CancelToken,
) -> LauncherResult<ExportReport> {
    let loader = info
        .loader
        .as_ref()
        .and_then(|l| curseforge_loader(&info.game, l))
        .ok_or_else(|| {
            LauncherError::invalid_input(
                "The CurseForge app can’t open installations with this loader.",
            )
        })?;
    let gathered = {
        let game = game.to_path_buf();
        tokio::task::spawn_blocking(move || gather(&game, choice))
            .await
            .map_err(|_| LauncherError::internal("A file check stopped unexpectedly."))??
    };
    let shas: Vec<String> = gathered
        .iter()
        .filter_map(|g| g.hashes.as_ref().map(|h| h.2.clone()))
        .collect();
    let mut known: HashMap<String, (crate::mods::CurseforgeFile, Option<String>)> = HashMap::new();
    for chunk in shas.chunks(200) {
        if cancel.is_cancelled() {
            break;
        }
        // Without the catalog, everything is copied.
        let Ok(found) = catalog.lookup(chunk).await else {
            known.clear();
            break;
        };
        for f in found {
            if let Some(cf) = f.curseforge {
                known.insert(f.hash, (cf, f.title));
            }
        }
    }
    let mut linked: Vec<(&Gathered, crate::mods::CurseforgeFile, String)> = Vec::new();
    let mut bundled: Vec<&Gathered> = Vec::new();
    let mut projects: HashSet<u64> = HashSet::new();
    for g in &gathered {
        let found = g.hashes.as_ref().and_then(|h| known.get(&h.2));
        match found {
            // One file a project in the manifest; a second one is copied.
            Some((cf, title)) if projects.insert(cf.project) => {
                let name = title
                    .clone()
                    .unwrap_or_else(|| g.path.rsplit('/').next().unwrap_or_default().to_owned());
                linked.push((g, *cf, name));
            }
            _ => bundled.push(g),
        }
    }
    let report = ExportReport {
        linked: linked.len() as u64,
        bundled: bundled.len() as u64,
        bytes: bundled.iter().map(|g| g.size).sum(),
    };
    let manifest = serde_json::to_vec_pretty(&manifest_json(&info, &loader, &linked))
        .map_err(|_| LauncherError::internal("Couldn’t save the modpack."))?;
    let modlist = modlist_html(&linked).into_bytes();
    let bundled: Vec<Gathered> = bundled
        .into_iter()
        .map(|g| Gathered {
            path: g.path.clone(),
            full: g.full.clone(),
            size: g.size,
            hashes: None,
        })
        .collect();
    let cancel = cancel.clone();
    tokio::task::spawn_blocking(move || {
        let refs: Vec<&Gathered> = bundled.iter().collect();
        write_archive(
            &to,
            &[(CURSEFORGE_MANIFEST, manifest), ("modlist.html", modlist)],
            &refs,
            &cancel,
        )
    })
    .await
    .map_err(|_| LauncherError::internal("Couldn’t save the modpack."))??;
    Ok(report)
}
