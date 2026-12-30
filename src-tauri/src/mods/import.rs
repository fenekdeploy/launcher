//! Installations from other launchers and from folders (stage 5): a
//! Prism Launcher or MultiMC instance (exported as a zip, or its folder), or
//! a folder or zip that holds a game folder with `mods/`, or just `.jar`
//! files. It becomes a new installation of ours with the files copied in.
//!
//! - The player picks the file or folder in the native dialog; the core keeps
//!   what was picked, so the window never names a path, and copies only into
//!   the installation made for it.
//! - Only what [`pack_path`] accepts is copied (content folders, options,
//!   no programs, a `.jar` only in `mods/`); links are never followed or
//!   made, and counts, depth and sizes are bounded (a zip bomb stops there).
//! - The game version and loader come from Prism's `mmc-pack.json`; for a
//!   plain folder they are guessed from the mods' own metadata
//!   (`fabric.mod.json`, `quilt.mod.json`, `META-INF/mods.toml`,
//!   `META-INF/neoforge.mods.toml`, `mcmod.info`), and the player can change
//!   them before the installation is made.
//! - The catalog knows the copied mods by their hash afterwards, as it does
//!   any file of the player's.
//! - A launcher's folder or its `instances` folder holds many instances:
//!   each is read on its own and the player picks which to bring in. The
//!   official launcher's folder (`.minecraft`) holds profiles: each is its
//!   game folder with the version and loader its version id names. The
//!   usual places of all three are looked in ([`places`]).
//! - TLauncher, ATLauncher, GDLauncher, the CurseForge app and the Modrinth
//!   app are read by their own files the same way (`others`), and their
//!   usual places looked in too.

use std::collections::{HashMap, HashSet};
use std::fs;
use std::io::{Read, Seek, Write};
use std::path::{Path, PathBuf};

use serde::Serialize;
use serde_json::Value;

use super::content::Progress;
use super::pack::pack_path;
use crate::download::CancelToken;
use crate::error::{ErrorCode, LauncherError, LauncherResult};
use crate::loader::LoaderKind;
use crate::storage::paths::{InstanceId, is_within};

mod clients;
pub mod mrpack;
pub mod names;
mod others;
pub mod phone;
pub mod report;

use names::clean_name;
#[cfg(test)]
pub(super) use others::version_file;

/// Entries of a zip or folder looked at.
const MAX_ENTRIES: usize = 200_000;
/// Files copied.
const MAX_FILES: usize = 50_000;
/// Everything copied, in all (worlds can be large).
const MAX_TOTAL: u64 = 32 * 1024 * 1024 * 1024;
/// Folders looked into below the game folder.
const MAX_DEPTH: usize = 16;
/// Mods read for the game version and loader.
const MAX_JARS: usize = 400;
/// A mod inside a zip read whole for that.
const MAX_JAR: u64 = 64 * 1024 * 1024;
/// A metadata file inside a mod.
const MAX_META: u64 = 1024 * 1024;
/// Prism's own files.
const MAX_CONFIG: u64 = 1024 * 1024;
/// Instances read from one launcher folder.
const MAX_INSTANCES: usize = 64;
/// Entries of a launcher folder looked at for instances.
const MAX_CHILDREN: usize = 4096;
/// The official launcher's profiles (its custom icons are kept in it).
const MAX_PROFILES_FILE: u64 = 16 * 1024 * 1024;

fn unreadable() -> LauncherError {
    LauncherError::invalid_input(
        "There’s nothing to bring in here. Choose another launcher’s folder, a mods folder or a zip with a world.",
    )
}

fn too_large() -> LauncherError {
    LauncherError::invalid_input(
        "There are too many files to bring in here. Choose the installation itself or its mods folder.",
    )
}

fn disk(e: &std::io::Error) -> LauncherError {
    LauncherError::from_io(e, "Moving the installation")
}

fn cancelled() -> LauncherError {
    LauncherError::new(ErrorCode::OperationCancelled, "The download was cancelled.")
}

/// What was found, for the window.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Found {
    /// Which of the pick's instances this is.
    pub key: u32,
    /// `prism` (Prism Launcher or MultiMC), `minecraft` (a profile of the
    /// official launcher, or a build of a game folder without it),
    /// `tlauncher`, `atlauncher`, `gdlauncher`, `curseforge`, `modrinth`,
    /// `hmcl`, `pcl`, `lunar`, `feather`, `labymod`, `badlion`, `zalith`,
    /// `fcl` or `folder`.
    pub format: &'static str,
    /// A name for the installation: the instance's or profile's, or the
    /// folder's. Empty for the official launcher's own profiles (`preset`).
    pub name: String,
    /// `release` or `snapshot`: the official launcher's profile of the
    /// latest one, which has no name of its own.
    pub preset: Option<&'static str>,
    /// Its game folder is another profile's too.
    pub shared: bool,
    /// The Minecraft version, when known or guessed.
    pub game: Option<String>,
    pub loader: Option<LoaderKind>,
    /// True when the version and loader were guessed from the mods.
    pub guessed: bool,
    pub files: u64,
    pub bytes: u64,
    pub mods: u32,
    /// Jar mods its launcher laid over the game's jar.
    pub jar_mods: u32,
    /// Files that are not game content (logs, programs, the launcher's own).
    pub left_out: u64,
    /// The same by kind.
    pub left: report::LeftOut,
}

/// Where a file comes from.
#[derive(Debug, Clone, PartialEq, Eq)]
enum Origin {
    Zip(usize),
    Path(PathBuf),
}

/// A jar mod of a Prism or MultiMC instance (`jarMods`): kept in the
/// installation's own list, not in its game folder.
#[derive(Debug, Clone, PartialEq, Eq)]
struct JarModItem {
    from: Origin,
    /// Its name in the other launcher's list.
    name: String,
    size: u64,
}

#[derive(Debug, Clone, PartialEq, Eq)]
struct Item {
    from: Origin,
    /// Its path in the game folder.
    to: String,
    size: u64,
}

/// A source picked and read: kept by the core until an installation is made
/// from it.
#[derive(Debug, Clone)]
pub struct Picked {
    path: PathBuf,
    zip: bool,
    items: Vec<Item>,
    /// Files listed in a local `.mrpack`'s `modrinth.index.json`, resolved through
    /// the catalog when the installation is applied.
    pub(super) mrpack_files: Vec<mrpack::MrpackFile>,
    /// Prism's and MultiMC's jar mods in their order.
    jar_mods: Vec<JarModItem>,
    pub found: Found,
    /// The loader's version as the source names it (Prism's components).
    pub loader_hint: Option<String>,
    /// The installation made for it; only that one is filled.
    pub instance: Option<InstanceId>,
    /// What the official launcher's profile (or another launcher's file)
    /// says, for a game folder read as one of its profiles.
    profile: Option<Known>,
    /// Its mods, resource packs and shaders read for the report.
    pub scanned: Option<Vec<report::Scanned>>,
    /// Files turned off as they are copied: the catalog holds them back as
    /// harmful.
    pub off: Vec<String>,
    /// The group its launcher had it in (Prism's `instgroups.json`).
    pub group: Option<String>,
}

impl Picked {
    /// The source picked: a check that ends after the player picked another
    /// one writes its answer to none.
    pub fn source(&self) -> &Path {
        &self.path
    }
}

impl Picked {
    /// The folder or zip it was read from.
    pub fn path(&self) -> &Path {
        &self.path
    }

    /// Files named in a local `.mrpack`'s index, empty for other formats.
    pub(crate) fn mrpack_files(&self) -> &[mrpack::MrpackFile] {
        &self.mrpack_files
    }
}

/// What a profile of the official launcher, or another launcher's instance
/// file, says it is.
#[derive(Debug, Clone, PartialEq, Eq)]
struct Known {
    /// `minecraft`, or the other launcher's (`Found::format`).
    format: &'static str,
    /// Its file does not say the game version: it is guessed from the mods.
    guess: bool,
    name: String,
    preset: Option<&'static str>,
    game: Option<String>,
    loader: Option<LoaderKind>,
    hint: Option<String>,
    /// The CurseForge project of each mod, by file name, as the CurseForge
    /// app's file names them.
    curseforge: Vec<(String, u64)>,
    /// A PvP client's build: its own folders of the player's mods,
    /// whose `.jar` files go into `mods/` in place of the game folder's own
    /// `mods/` (which another launcher's game used). The client's built-in
    /// mods stay with it.
    mods_from: Option<Vec<PathBuf>>,
}

/// An entry of the source: its path with `/`, size, and whether it is a file.
struct Entry {
    name: String,
    size: u64,
    file: bool,
    from: Origin,
}

/// Every entry of a zip, links left out.
fn zip_entries<R: Read + Seek>(zip: &mut zip::ZipArchive<R>) -> LauncherResult<Vec<Entry>> {
    if zip.len() > MAX_ENTRIES {
        return Err(too_large());
    }
    let mut out = Vec::with_capacity(zip.len());
    for index in 0..zip.len() {
        let entry = zip.by_index_raw(index).map_err(|_| unreadable())?;
        if entry.is_symlink() {
            continue;
        }
        let name = entry.name().map_err(|_| unreadable())?.replace('\\', "/");
        let file = !entry.is_dir();
        out.push(Entry {
            name: name.trim_end_matches('/').to_owned(),
            size: entry.size(),
            file,
            from: Origin::Zip(index),
        });
    }
    Ok(out)
}

/// The entries of a folder that could matter: its top two levels, and below
/// a game folder only the folders content goes in; of a known game folder
/// (`game`) only its own files and its content folders. Links are never
/// followed.
fn folder_entries(base: &Path, game: bool) -> LauncherResult<Vec<Entry>> {
    let mut out = Vec::new();
    let mut stack: Vec<(PathBuf, String, usize)> = vec![(base.to_path_buf(), String::new(), 0)];
    while let Some((dir, rel, depth)) = stack.pop() {
        let Ok(read) = fs::read_dir(&dir) else {
            continue;
        };
        for entry in read.flatten() {
            if out.len() >= MAX_ENTRIES {
                return Err(too_large());
            }
            let Ok(meta) = fs::symlink_metadata(entry.path()) else {
                continue;
            };
            if meta.file_type().is_symlink() {
                continue;
            }
            let Some(name) = entry.file_name().to_str().map(str::to_owned) else {
                continue;
            };
            let path = if rel.is_empty() {
                name.clone()
            } else {
                format!("{rel}/{name}")
            };
            if meta.is_dir() {
                // Deeper only where content can be: the first levels, and
                // the content folders of a game folder at any of them.
                let parts: Vec<&str> = path.split('/').collect();
                let root = |p: &&str| {
                    super::pack::ROOTS.contains(p)
                        || super::pack::MOD_DATA_ROOTS.contains(p)
                        || *p == super::pack::COREMODS
                        || *p == "screenshots"
                };
                let content = parts.iter().any(root);
                // A game folder's own folder of a mod's data comes too (way points,
                // weapon packs); the game's and launchers' own large ones never do.
                let data = |p: &&str| super::pack::mod_data_folder(p) && !never_brought(p);
                let deeper = if game {
                    parts.first().is_some_and(|p| root(p) || data(p)) && depth < MAX_DEPTH
                } else {
                    depth < 3 || (content && depth < MAX_DEPTH + 3)
                };
                if deeper {
                    stack.push((entry.path(), path.clone(), depth + 1));
                }
            }
            out.push(Entry {
                name: path,
                size: meta.len(),
                file: meta.is_file(),
                from: Origin::Path(entry.path()),
            });
        }
    }
    out.sort_by(|a, b| a.name.cmp(&b.name));
    Ok(out)
}

/// How the source holds the game's files.
#[derive(Debug, Clone, PartialEq, Eq)]
enum Layout {
    /// A Modrinth `.mrpack` archive: `modrinth.index.json` plus `overrides/` and
    /// `client-overrides/` under `root` (`""` or `x/`).
    Mrpack { root: String },
    /// A Prism or MultiMC instance: its folder (`""` or `x/`), and its game
    /// folder within.
    Prism { instance: String, game: String },
    /// A game folder (`""` or `x/`).
    Game(String),
    /// `.jar` files in a folder (`""` or `x/`): they go into `mods/`.
    Mods(String),
}

/// Most folders at the top of a source looked at for its layout.
const MAX_TOPS: usize = 256;

fn layout(entries: &[Entry]) -> Option<Layout> {
    // Each lookup is one into a set: a source of many thousand folders is not
    // walked whole for each of them.
    let names: HashSet<&str> = entries.iter().map(|e| e.name.as_str()).collect();
    // Every folder an entry is under, to three parts deep (`x/.minecraft/mods/`),
    // the deepest a layout asks about.
    let folders: HashSet<&str> = entries
        .iter()
        .flat_map(|e| {
            e.name
                .match_indices('/')
                .take(3)
                .map(|(at, _)| &e.name[..=at])
        })
        .collect();
    let has = |path: &str| names.contains(path);
    let has_under = |prefix: &str| folders.contains(prefix);
    // Folders at the top, the shallowest first.
    let mut tops: Vec<String> = vec![String::new()];
    // Zips need not list their folders: they are the first part of a path.
    let mut firsts: Vec<String> = entries
        .iter()
        .filter_map(|e| e.name.split_once('/').map(|(first, _)| first.to_owned()))
        .chain(
            entries
                .iter()
                .filter(|e| !e.file && !e.name.contains('/'))
                .map(|e| e.name.clone()),
        )
        .filter(|f| f != "__MACOSX")
        .collect();
    firsts.sort();
    firsts.dedup();
    firsts.truncate(MAX_TOPS);
    tops.extend(firsts.into_iter().map(|f| format!("{f}/")));
    for top in &tops {
        if has(&format!("{top}modrinth.index.json")) {
            return Some(Layout::Mrpack { root: top.clone() });
        }
    }
    for top in &tops {
        if has(&format!("{top}instance.cfg")) || has(&format!("{top}mmc-pack.json")) {
            let game = [".minecraft/", "minecraft/"]
                .iter()
                .map(|g| format!("{top}{g}"))
                .find(|g| has_under(g))
                .unwrap_or_else(|| format!("{top}.minecraft/"));
            return Some(Layout::Prism {
                instance: top.clone(),
                game,
            });
        }
    }
    let mut games: Vec<String> = Vec::new();
    for top in &tops {
        games.push(top.clone());
        games.push(format!("{top}.minecraft/"));
        games.push(format!("{top}minecraft/"));
    }
    if let Some(game) = games.iter().find(|g| has_under(&format!("{g}mods/"))) {
        return Some(Layout::Game(game.clone()));
    }
    let jars = |prefix: &str| {
        entries.iter().any(|e| {
            e.file
                && e.name
                    .strip_prefix(prefix)
                    .is_some_and(|rest| !rest.contains('/') && rest.ends_with(".jar"))
        })
    };
    if let Some(top) = tops.iter().find(|t| jars(t)) {
        return Some(Layout::Mods(top.clone()));
    }
    // A game folder without mods: a PvP client's or the plain game's
    // worlds, packs and settings.
    games
        .into_iter()
        .find(|g| has_under(&format!("{g}saves/")) || has(&format!("{g}options.txt")))
        .map(Layout::Game)
}

/// Where an entry goes in the game folder, if it is game content.
fn destination(layout: &Layout, name: &str) -> Option<String> {
    let allow_screenshots = !matches!(layout, Layout::Mrpack { .. });
    let to = match layout {
        Layout::Mrpack { root } => name
            .strip_prefix(&format!("{root}client-overrides/"))
            .or_else(|| name.strip_prefix(&format!("{root}overrides/")))?
            .to_owned(),
        Layout::Prism { game, .. } | Layout::Game(game) => {
            name.strip_prefix(game.as_str())?.to_owned()
        }
        Layout::Mods(prefix) => {
            let rest = name.strip_prefix(prefix.as_str())?;
            let lower = rest.to_ascii_lowercase();
            if rest.contains('/') || !(lower.ends_with(".jar") || lower.ends_with(".jar.disabled"))
            {
                return None;
            }
            format!("mods/{rest}")
        }
    };
    let first = to.split('/').next().unwrap_or_default();
    ((pack_path(&to) && !launchers_own(&to) && !(to.contains('/') && never_brought(first)))
        || (allow_screenshots && screenshot(&to)))
    .then_some(to)
}

/// Folders of the game and of other launchers that never come along: shared game files,
/// caches, a web view's data and the profile's keys, which only weigh and say nothing
/// of the build.
const NEVER_BROUGHT: &[&str] = &[
    "assets",
    "webcache",
    "webcache2",
    "meta",
    "cache",
    "caches",
    "profilekeys",
    "debug",
    "quickplay",
];

fn never_brought(folder: &str) -> bool {
    NEVER_BROUGHT.contains(&folder.to_ascii_lowercase().as_str())
}

/// The largest screenshot brought in.
const MAX_SCREENSHOT: u64 = 64 * 1024 * 1024;

/// A screenshot of the game folder: a PNG directly in `screenshots/`.
/// They come along only when bringing in an installation, never in a
/// modpack or a shared build.
fn screenshot(to: &str) -> bool {
    to.strip_prefix("screenshots/").is_some_and(|name| {
        !name.contains('/')
            && super::pack::plain(name)
            && name.to_ascii_lowercase().ends_with(".png")
    })
}

/// A launcher's own mod that never comes along: TLauncher's skins and capes
/// (`tl_skin_cape_forge_1.12.2-1.4.jar`), which talks to its servers; the
/// list is `shared/import-cases.json`.
fn launchers_own(to: &str) -> bool {
    to.strip_prefix("mods/").is_some_and(report::left_behind)
}

/// Whether an entry belongs to what is brought in at all (to count what is
/// left out of it).
fn inside(layout: &Layout, name: &str) -> bool {
    match layout {
        Layout::Mrpack { root } => {
            name.starts_with(&format!("{root}overrides/"))
                || name.starts_with(&format!("{root}client-overrides/"))
        }
        Layout::Prism { game, .. } | Layout::Game(game) => name.starts_with(game.as_str()),
        Layout::Mods(prefix) => name
            .strip_prefix(prefix.as_str())
            .is_some_and(|rest| !rest.contains('/')),
    }
}

/// The `name=` of a Prism `instance.cfg`.
fn instance_name(cfg: &str) -> Option<String> {
    cfg.lines()
        .filter_map(|l| l.trim().strip_prefix("name="))
        .map(clean_name)
        .find(|n| !n.is_empty())
}

/// The game version, loader and its version of a Prism `mmc-pack.json`.
pub(super) fn prism_components(text: &str) -> (Option<String>, Option<LoaderKind>, Option<String>) {
    let value: Value = serde_json::from_str(text).unwrap_or(Value::Null);
    let mut game = None;
    let mut loader = None;
    for component in value["components"].as_array().into_iter().flatten() {
        let uid = component["uid"].as_str().unwrap_or_default();
        let version = component["version"]
            .as_str()
            .filter(|v| crate::loader::valid_version(v))
            .map(str::to_owned);
        let kind = match uid {
            "net.minecraft" => {
                game = version.filter(|v| crate::loader::valid_version(v));
                continue;
            }
            "net.fabricmc.fabric-loader" => LoaderKind::Fabric,
            "org.quiltmc.quilt-loader" => LoaderKind::Quilt,
            // Cleanroom's Prism pack names itself Forge, with its own
            // version (`0.7.14-alpha`) and LWJGL 3.
            "net.minecraftforge"
                if version
                    .as_deref()
                    .is_some_and(crate::loader::meta::cleanroom_supported) =>
            {
                LoaderKind::Cleanroom
            }
            "net.minecraftforge" => LoaderKind::Forge,
            "net.neoforged" => LoaderKind::NeoForge,
            // GT New Horizons' pack for a current Java: Forge 1.7.10 with
            // lwjgl3ify's patches, which start it.
            "me.eigenraven.lwjgl3ify.forgepatches" => LoaderKind::Lwjgl3ify,
            _ => continue,
        };
        // Quilt runs Fabric's mods; an instance with both is Quilt's, and Forge
        // with lwjgl3ify's patches is lwjgl3ify's.
        if loader
            .as_ref()
            .is_none_or(|(k, _)| !matches!(k, LoaderKind::Quilt | LoaderKind::Lwjgl3ify))
        {
            loader = Some((kind, version));
        }
    }
    match loader {
        Some((kind, hint)) => (game, Some(kind), hint),
        None => (game, None, None),
    }
}

/// The jar mods a Prism or MultiMC instance lists, in their order: each
/// `org.multimc.jarmod.<id>` component's file in its `jarmods/` folder, named as its
/// patch names it (`MMC-filename`, `MMC-displayname`). A name that is not a plain
/// file name, a missing file, or a file over the jar mod bound is left out.
fn prism_jar_mods(
    pack: &str,
    instance: &str,
    entries: &[Entry],
    patch: &mut dyn FnMut(&str) -> Option<String>,
) -> Vec<JarModItem> {
    let value: Value = serde_json::from_str(pack).unwrap_or(Value::Null);
    let plain = |name: &str| {
        !name.is_empty()
            && name.len() <= 128
            && !name.starts_with('.')
            && name
                .bytes()
                .all(|b| b.is_ascii_alphanumeric() || matches!(b, b'-' | b'_' | b'.'))
    };
    let mut out: Vec<JarModItem> = Vec::new();
    for component in value["components"].as_array().into_iter().flatten() {
        if out.len() >= crate::jar_mods::MAX_OWN {
            break;
        }
        let uid = component["uid"].as_str().unwrap_or_default();
        let Some(id) = uid
            .strip_prefix("org.multimc.jarmod.")
            .filter(|id| id.len() <= 64 && plain(id))
        else {
            continue;
        };
        let described: Value = patch(&format!("{instance}patches/{uid}.json"))
            .and_then(|t| serde_json::from_str(&t).ok())
            .unwrap_or(Value::Null);
        let first = &described["jarMods"][0];
        let file = first["MMC-filename"]
            .as_str()
            .filter(|f| plain(f))
            .map_or_else(|| format!("{id}.jar"), str::to_owned);
        let name = first["MMC-displayname"]
            .as_str()
            .or_else(|| component["cachedName"].as_str())
            .unwrap_or(&file)
            .to_owned();
        let path = format!("{instance}jarmods/{file}");
        let Some(entry) = entries
            .iter()
            .find(|e| e.file && e.name == path && e.size <= crate::jar_mods::MAX_FILE_BYTES)
        else {
            continue;
        };
        out.push(JarModItem {
            from: entry.from.clone(),
            name: crate::jar_mods::clean_name(&name),
            size: entry.size,
        });
    }
    out
}

/// The first game version in a dependency range: `1.20.1` of `>=1.20.1`,
/// `[1.20.1,1.21)` or `~1.20.1`; `26.1` of `26.1.x`.
pub(super) fn first_version(range: &str) -> Option<String> {
    let bytes = range.as_bytes();
    let mut i = 0;
    while i < bytes.len() {
        if bytes[i].is_ascii_digit() && (i == 0 || !bytes[i - 1].is_ascii_alphanumeric()) {
            let start = i;
            let mut parts = 0;
            let mut end = i;
            loop {
                let digits = bytes[end..]
                    .iter()
                    .take_while(|b| b.is_ascii_digit())
                    .count();
                if digits == 0 {
                    break;
                }
                end += digits;
                parts += 1;
                if bytes.get(end) == Some(&b'.')
                    && bytes.get(end + 1).is_some_and(u8::is_ascii_digit)
                {
                    end += 1;
                } else {
                    break;
                }
            }
            let text = &range[start..end];
            let major: u32 = text.split('.').next()?.parse().ok()?;
            if parts >= 2 && (major == 1 || (20..100).contains(&major)) {
                return Some(text.to_owned());
            }
            i = end.max(i + 1);
        } else {
            i += 1;
        }
    }
    None
}

/// What a mod says it runs on.
fn read_mod<R: Read + Seek>(jar: R) -> Option<(LoaderKind, Option<String>)> {
    let mut zip = zip::ZipArchive::new(jar).ok()?;
    let mut text = |name: &str| -> Option<String> {
        let entry = zip.by_name(name).ok()?;
        if entry.size() > MAX_META {
            return None;
        }
        let mut out = String::new();
        entry.take(MAX_META).read_to_string(&mut out).ok()?;
        Some(out)
    };
    if let Some(json) = text("quilt.mod.json") {
        let value: Value = serde_json::from_str(&json).unwrap_or(Value::Null);
        let game = value["quilt_loader"]["depends"]
            .as_array()
            .into_iter()
            .flatten()
            .find(|d| d["id"] == "minecraft")
            .and_then(|d| first_version(&d["versions"].to_string()));
        return Some((LoaderKind::Quilt, game));
    }
    if let Some(json) = text("fabric.mod.json") {
        let value: Value = serde_json::from_str(&json).unwrap_or(Value::Null);
        let game = first_version(&value["depends"]["minecraft"].to_string());
        return Some((LoaderKind::Fabric, game));
    }
    if let Some(toml) = text("META-INF/neoforge.mods.toml") {
        return Some((LoaderKind::NeoForge, toml_game(&toml)));
    }
    if let Some(toml) = text("META-INF/mods.toml") {
        let neo = toml.lines().any(|l| {
            let l: String = l.chars().filter(|c| !c.is_whitespace()).collect();
            l == "modId=\"neoforge\""
        });
        let kind = if neo {
            LoaderKind::NeoForge
        } else {
            LoaderKind::Forge
        };
        return Some((kind, toml_game(&toml)));
    }
    if let Some(json) = text("mcmod.info") {
        let value: Value = serde_json::from_str(&json).unwrap_or(Value::Null);
        let list = value
            .as_array()
            .or_else(|| value["modList"].as_array())
            .cloned()
            .unwrap_or_default();
        let game = list
            .iter()
            .find_map(|m| m["mcversion"].as_str().and_then(first_version));
        return Some((LoaderKind::Forge, game));
    }
    None
}

/// The `versionRange` of the `minecraft` dependency of a `mods.toml`.
pub(super) fn toml_game(toml: &str) -> Option<String> {
    let mut in_minecraft = false;
    for line in toml.lines() {
        let line: String = line.chars().filter(|c| !c.is_whitespace()).collect();
        if line.starts_with('[') {
            in_minecraft = false;
        } else if line == "modId=\"minecraft\"" || line == "modId='minecraft'" {
            in_minecraft = true;
        } else if in_minecraft && let Some(range) = line.strip_prefix("versionRange=") {
            return first_version(range);
        }
    }
    None
}

/// The game version and loader most of the mods name.
fn guess(votes: &[(LoaderKind, Option<String>)]) -> (Option<String>, Option<LoaderKind>) {
    let mut kinds: HashMap<LoaderKind, usize> = HashMap::new();
    let mut games: HashMap<&str, usize> = HashMap::new();
    for (kind, game) in votes {
        *kinds.entry(*kind).or_default() += 1;
        if let Some(game) = game {
            *games.entry(game.as_str()).or_default() += 1;
        }
    }
    // Quilt runs Fabric's mods: one Quilt mod makes it Quilt.
    let kind = if kinds.contains_key(&LoaderKind::Quilt) {
        Some(LoaderKind::Quilt)
    } else {
        kinds
            .into_iter()
            .max_by_key(|(k, n)| (*n, k.as_str()))
            .map(|(k, _)| k)
    };
    let game = games
        .into_iter()
        .max_by(|(a, x), (b, y)| x.cmp(y).then_with(|| b.cmp(a)))
        .map(|(g, _)| g.to_owned());
    (game, kind)
}

/// Reads a picked file (a zip) or folder.
pub fn read(path: &Path) -> LauncherResult<Picked> {
    let meta = fs::metadata(path).map_err(|e| disk(&e))?;
    let zip = meta.is_file();
    let mut archive = if zip {
        let file = fs::File::open(path).map_err(|e| disk(&e))?;
        Some(zip::ZipArchive::new(std::io::BufReader::new(file)).map_err(|_| unreadable())?)
    } else {
        None
    };
    let entries = match archive.as_mut() {
        Some(archive) => zip_entries(archive)?,
        None => folder_entries(path, false)?,
    };
    let layout = layout(&entries).ok_or_else(unreadable)?;
    picked_from(path, zip, archive, &entries, &layout, None)
}

/// A game folder read as the official launcher's profile says it is.
fn read_profile(dir: &Path, known: Known) -> LauncherResult<Picked> {
    if !fs::metadata(dir).is_ok_and(|m| m.is_dir()) {
        return Err(unreadable());
    }
    let mut entries = folder_entries(dir, true)?;
    if let Some(folders) = &known.mods_from {
        entries.retain(|e| e.name != "mods" && !e.name.starts_with("mods/"));
        entries.extend(clients::mods_in(folders));
        entries.sort_by(|a, b| a.name.cmp(&b.name));
    }
    picked_from(
        dir,
        false,
        None,
        &entries,
        &Layout::Game(String::new()),
        Some(known),
    )
}

/// What a source holds once its layout is known.
fn picked_from(
    path: &Path,
    zip: bool,
    mut archive: Option<zip::ZipArchive<std::io::BufReader<fs::File>>>,
    entries: &[Entry],
    layout: &Layout,
    profile: Option<Known>,
) -> LauncherResult<Picked> {
    let mut items: Vec<Item> = Vec::new();
    let mut mrpack_index_by_to: HashMap<String, (usize, bool)> = HashMap::new();
    let mut left_out = 0u64;
    let mut left = report::LeftOut::default();
    let mut bytes = 0u64;
    for entry in entries.iter().filter(|e| e.file) {
        if !inside(layout, &entry.name) {
            continue;
        }
        match destination(layout, &entry.name)
            .filter(|to| !(screenshot(to) && entry.size > MAX_SCREENSHOT))
        {
            Some(to) => {
                if let Layout::Mrpack { root } = layout {
                    let is_client = entry.name.starts_with(&format!("{root}client-overrides/"));
                    if let Some(&(pos, prev_client)) = mrpack_index_by_to.get(&to) {
                        if is_client && !prev_client {
                            bytes = bytes
                                .saturating_sub(items[pos].size)
                                .saturating_add(entry.size);
                            items[pos] = Item {
                                from: entry.from.clone(),
                                to: to.clone(),
                                size: entry.size,
                            };
                            mrpack_index_by_to.insert(to, (pos, true));
                        }
                        if bytes > MAX_TOTAL {
                            return Err(too_large());
                        }
                        continue;
                    }
                    mrpack_index_by_to.insert(to.clone(), (items.len(), is_client));
                }
                bytes = bytes.saturating_add(entry.size);
                items.push(Item {
                    from: entry.from.clone(),
                    to,
                    size: entry.size,
                });
                if items.len() > MAX_FILES || bytes > MAX_TOTAL {
                    return Err(too_large());
                }
            }
            None => {
                left_out += 1;
                left.add(&entry.name);
            }
        }
    }

    // Small text metadata files inside the archive or folder (Prism's configs, `.mrpack` index).
    let mut read_text = |name: &str, max_bytes: u64| -> Option<String> {
        let entry = entries.iter().find(|e| e.file && e.name == name)?;
        if entry.size > max_bytes {
            return None;
        }
        let mut out = String::new();
        match (&entry.from, archive.as_mut()) {
            (Origin::Zip(index), Some(archive)) => {
                let file = archive.by_index(*index).ok()?;
                file.take(max_bytes).read_to_string(&mut out).ok()?;
            }
            (Origin::Path(p), _) => {
                fs::File::open(p)
                    .ok()?
                    .take(max_bytes)
                    .read_to_string(&mut out)
                    .ok()?;
            }
            _ => return None,
        }
        Some(out)
    };
    let mut jar_mods = Vec::new();
    let mut mrpack_files = Vec::new();
    let fallback_name = path
        .file_stem()
        .and_then(|s| s.to_str())
        .map(clean_name)
        .filter(|n| !n.is_empty())
        .unwrap_or_else(|| "Imported".to_owned());
    let (format, name, game, loader, loader_hint) = match layout {
        Layout::Mrpack { root } => {
            let text = read_text(&format!("{root}modrinth.index.json"), mrpack::MAX_INDEX)
                .ok_or_else(unreadable)?;
            let parsed = mrpack::parse(&text)?;
            left_out = left_out.saturating_add(parsed.left_out);
            left.skins += parsed.left.skins;
            left.launcher += parsed.left.launcher;
            left.programs += parsed.left.programs;
            left.logs += parsed.left.logs;
            left.other += parsed.left.other;
            left.client += parsed.left.client;
            for file in parsed.files {
                if mrpack_index_by_to.contains_key(&file.path) {
                    continue;
                }
                bytes = bytes.saturating_add(file.size);
                mrpack_files.push(file);
                if items.len() + mrpack_files.len() > MAX_FILES || bytes > MAX_TOTAL {
                    return Err(too_large());
                }
            }
            (
                "mrpack",
                parsed.name.unwrap_or(fallback_name),
                parsed.game,
                parsed.loader,
                parsed.loader_hint,
            )
        }
        Layout::Prism { instance, .. } => {
            let mut config = |name: &str| read_text(name, MAX_CONFIG);
            let name = config(&format!("{instance}instance.cfg"))
                .and_then(|c| instance_name(&c))
                .or_else(|| {
                    let folder = instance.trim_end_matches('/');
                    (!folder.is_empty()).then(|| clean_name(folder))
                })
                .unwrap_or(fallback_name);
            let pack = config(&format!("{instance}mmc-pack.json"));
            let (game, loader, hint) = pack.as_deref().map(prism_components).unwrap_or_default();
            if let Some(pack) = &pack {
                jar_mods = prism_jar_mods(pack, instance, entries, &mut config);
            }
            ("prism", name, game, loader, hint)
        }
        Layout::Game(top) | Layout::Mods(top) => {
            let folder = top.split('/').next().unwrap_or_default();
            let name = if folder.is_empty() || folder.starts_with('.') || folder == "minecraft" {
                fallback_name
            } else {
                clean_name(folder)
            };
            ("folder", name, None, None, None)
        }
    };
    if items.is_empty() && mrpack_files.is_empty() {
        return Err(unreadable());
    }
    let (format, name, mut game, mut loader, loader_hint) = match &profile {
        Some(known) => (
            known.format,
            known.name.clone(),
            known.game.clone(),
            known.loader,
            known.hint.clone(),
        ),
        None => (format, name, game, loader, loader_hint),
    };

    let jars: Vec<&Item> = items
        .iter()
        .filter(|i| i.to.starts_with("mods/") && i.to.to_ascii_lowercase().ends_with(".jar"))
        .collect();
    let mrpack_mods = mrpack_files
        .iter()
        .filter(|f| f.path.starts_with("mods/") && f.path.to_ascii_lowercase().ends_with(".jar"))
        .count();
    let mods = u32::try_from(jars.len().saturating_add(mrpack_mods)).unwrap_or(u32::MAX);
    let mut guessed = false;
    // A profile says what it is: its mods are not asked, unless its file
    // does not say the game version.
    let ask_loader = format == "folder" || profile.as_ref().is_some_and(|k| k.guess);
    let ask = match &profile {
        None => game.is_none() || (loader.is_none() && ask_loader),
        Some(known) => known.guess,
    };
    if ask {
        let mut votes = Vec::new();
        for item in jars.iter().take(MAX_JARS) {
            let vote = match (&item.from, archive.as_mut()) {
                (Origin::Zip(index), Some(archive)) if item.size <= MAX_JAR => {
                    let mut bytes = Vec::new();
                    archive
                        .by_index(*index)
                        .ok()
                        .and_then(|f| f.take(MAX_JAR).read_to_end(&mut bytes).ok())
                        .and_then(|_| read_mod(std::io::Cursor::new(bytes)))
                }
                (Origin::Path(p), _) => fs::File::open(p)
                    .ok()
                    .and_then(|f| read_mod(std::io::BufReader::new(f))),
                _ => None,
            };
            votes.extend(vote);
        }
        let (by_mods_game, by_mods_loader) = guess(&votes);
        if game.is_none() {
            game = by_mods_game.filter(|g| crate::loader::valid_version(g));
            guessed = true;
        }
        if loader.is_none() && ask_loader {
            loader = by_mods_loader;
            guessed = true;
        }
    }

    // A PvP client's built-in mods stay with it.
    if matches!(format, "lunar" | "feather" | "labymod" | "badlion") {
        left.client = 1;
    }
    // Fabric on a release before 1.14 is Legacy Fabric.
    let loader = match (loader, game.as_deref()) {
        (Some(kind), Some(game)) => Some(kind.for_game(game)),
        (loader, _) => loader,
    };
    Ok(Picked {
        path: path.to_path_buf(),
        zip,
        found: Found {
            key: 0,
            format,
            name,
            preset: profile.as_ref().and_then(|k| k.preset),
            shared: false,
            game,
            loader,
            guessed,
            files: (items.len() + mrpack_files.len()) as u64,
            bytes,
            mods,
            jar_mods: u32::try_from(jar_mods.len()).unwrap_or(u32::MAX),
            left_out,
            left,
        },
        items,
        mrpack_files,
        jar_mods,
        loader_hint,
        instance: None,
        profile,
        scanned: None,
        off: Vec::new(),
        group: None,
    })
}

/// What one pick or drop holds: the instances read, and how many could not
/// be read or were more than are kept.
#[derive(Debug, Clone)]
pub struct Batch {
    pub picked: Vec<Picked>,
    pub skipped: u32,
}

/// What a pick holds, for the window.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct BatchView {
    pub found: Vec<Found>,
    pub skipped: u32,
    /// The phone's free space, for a move from another phone launcher:
    /// the window ticks the builds that fit.
    pub free_bytes: Option<u64>,
    /// The file was no installation but a world, a mod or a pack: nothing is found here,
    /// and the "Open file" sheet has it (`Opened::hand_over`).
    pub handed: bool,
}

impl BatchView {
    /// The answer for a file the "Open file" sheet took.
    pub fn handed_over() -> Self {
        Self {
            found: Vec::new(),
            skipped: 0,
            free_bytes: None,
            handed: true,
        }
    }
}

impl Batch {
    pub fn view(&self) -> BatchView {
        BatchView {
            found: self.picked.iter().map(|p| p.found.clone()).collect(),
            skipped: self.skipped,
            free_bytes: None,
            handed: false,
        }
    }
}

fn is_dir_here(path: &Path) -> bool {
    fs::symlink_metadata(path).is_ok_and(|m| m.is_dir())
}

/// A Prism Launcher or MultiMC instance folder.
fn is_instance(dir: &Path) -> bool {
    ["instance.cfg", "mmc-pack.json"]
        .iter()
        .any(|n| fs::symlink_metadata(dir.join(n)).is_ok_and(|m| m.is_file()))
}

/// The instances of a launcher's folder or of its `instances` folder: each
/// folder in it that is an instance, by folder name, links left out. Empty
/// when `path` is an instance itself or holds none; the second is how many
/// more there were than are kept.
pub fn instances_in(path: &Path) -> (Vec<PathBuf>, usize) {
    // The folder picked may be a link: the player chose it.
    if !fs::metadata(path).is_ok_and(|m| m.is_dir()) || is_instance(path) {
        return (Vec::new(), 0);
    }
    let inner = path.join("instances");
    let folder = if is_dir_here(&inner) && !is_instance(&inner) {
        inner
    } else {
        path.to_path_buf()
    };
    let Ok(read) = fs::read_dir(&folder) else {
        return (Vec::new(), 0);
    };
    let mut found: Vec<PathBuf> = read
        .flatten()
        .take(MAX_CHILDREN)
        .map(|e| e.path())
        .filter(|p| is_dir_here(p) && is_instance(p))
        .collect();
    found.sort();
    let more = found.len().saturating_sub(MAX_INSTANCES);
    found.truncate(MAX_INSTANCES);
    (found, more)
}

/// Reads a picked file or folder: one source, or each instance of a
/// launcher's folder.
pub fn read_all(path: &Path) -> LauncherResult<Batch> {
    // A PvP client's own folder.
    if let Some((list, more)) = clients::client(path) {
        if list.is_empty() {
            return Err(unreadable());
        }
        return read_known(list, more);
    }
    // HMCL's and PCL's game folders, and builds without the official
    // launcher's profiles; their `versions` folder picked is theirs.
    let game = match path.file_name().and_then(|n| n.to_str()) {
        Some("versions") => path.parent().unwrap_or(path),
        _ => path,
    };
    if let Some(format) = clients::game_launcher(game) {
        let (list, more) = clients::builds(game, format);
        if !list.is_empty() {
            return read_known(list, more);
        }
    }
    if is_official(path) {
        return read_profiles(path);
    }
    let (dirs, more) = instances_in(path);
    if dirs.is_empty() {
        if let Some((list, more)) = others::instances(path) {
            return read_known(list.into_iter().map(|i| (i.dir, i.known)).collect(), more);
        }
        return Ok(Batch {
            picked: vec![read(path)?],
            skipped: 0,
        });
    }
    let many = dirs.len() > 1;
    let groups = prism_groups_near(path, &dirs);
    let mut picked = Vec::new();
    let mut skipped = u32::try_from(more).unwrap_or(u32::MAX);
    for dir in &dirs {
        match read(dir) {
            Ok(mut one) => {
                one.found.key = u32::try_from(picked.len()).unwrap_or(u32::MAX);
                let folder = dir.file_name().and_then(|n| n.to_str());
                one.group = groups
                    .iter()
                    .find(|(f, _)| Some(f.as_str()) == folder)
                    .map(|(_, g)| g.clone());
                // Many instances' file lists are not kept meanwhile: each is
                // listed again when it is copied (`listed`).
                if many {
                    one.items = Vec::new();
                }
                picked.push(one);
            }
            Err(_) => skipped = skipped.saturating_add(1),
        }
    }
    if picked.is_empty() {
        return Err(unreadable());
    }
    Ok(Batch { picked, skipped })
}

/// The groups of Prism Launcher's or MultiMC's `instgroups.json` for the
/// instances found. Prism keeps it in its data folder (the parent of
/// `instances`), older versions in `instances` itself. A file that is too
/// large or broken is no groups.
fn prism_groups_near(path: &Path, dirs: &[PathBuf]) -> Vec<(String, String)> {
    let Some(folder) = dirs.first().and_then(|d| d.parent()) else {
        return Vec::new();
    };
    let mut places = vec![path.join("instgroups.json")];
    if let Some(base) = folder.parent() {
        places.push(base.join("instgroups.json"));
    }
    places.push(folder.join("instgroups.json"));
    for place in places {
        // A link is not followed: only a plain file the launcher wrote.
        let Ok(meta) = fs::symlink_metadata(&place) else {
            continue;
        };
        if !meta.is_file() || meta.len() > crate::shelf::MAX_PRISM_GROUPS_BYTES {
            continue;
        }
        let mut text = String::new();
        if fs::File::open(&place)
            .and_then(|f| {
                f.take(crate::shelf::MAX_PRISM_GROUPS_BYTES)
                    .read_to_string(&mut text)
            })
            .is_err()
        {
            continue;
        }
        let groups = crate::shelf::prism_groups(&text);
        if !groups.is_empty() {
            return groups;
        }
    }
    Vec::new()
}

/// The picked source with its files listed: read again when they were let go.
pub fn listed(picked: Picked) -> LauncherResult<Picked> {
    if !picked.items.is_empty() || !picked.mrpack_files.is_empty() {
        return Ok(picked);
    }
    let again = match &picked.profile {
        Some(known) => read_profile(&picked.path, known.clone())?,
        None => read(&picked.path)?,
    };
    Ok(Picked {
        items: again.items,
        mrpack_files: again.mrpack_files,
        jar_mods: again.jar_mods,
        zip: again.zip,
        found: Found {
            key: picked.found.key,
            shared: picked.found.shared,
            ..again.found
        },
        ..picked
    })
}

/// The picked source listed again from its folder: a phone launcher's build after
/// the second pass brought in its worlds, screenshots and packs.
pub fn listed_again(mut picked: Picked) -> LauncherResult<Picked> {
    picked.items = Vec::new();
    picked.mrpack_files = Vec::new();
    picked.jar_mods = Vec::new();
    listed(picked)
}

/// The official launcher's folder: it keeps its profiles there.
fn is_official(path: &Path) -> bool {
    fs::symlink_metadata(path.join("launcher_profiles.json")).is_ok_and(|m| m.is_file())
}

/// A version folder's name: one part of a path, in any script.
fn plain_id(id: &str) -> bool {
    names::folder_id(id)
}

/// The game version, loader and its version a version id of the official
/// launcher names: `fabric-loader-0.16.9-1.21.1`, `quilt-loader-0.26.4-1.20.1`,
/// `1.20.1-forge-47.2.0`, `1.12.2-forge1.12.2-14.23.5.2860`, `neoforge-21.1.77`,
/// `1.20.1-OptiFine_HD_U_I6` (the game alone), `1.21.1`. `inherits` is the
/// `inheritsFrom` of its version file, which says the game where the id does
/// not.
pub(super) fn profile_version(
    id: &str,
    inherits: Option<&str>,
) -> (Option<String>, Option<LoaderKind>, Option<String>) {
    let valid = |g: &str| crate::loader::valid_version(g).then(|| g.to_owned());
    // `<loader>-<game>`, where the game may hold `-` too (`26.4-snapshot-4`,
    // `1.21-pre1`): the game `inheritsFrom` names ends the id; else a loader of
    // digits and dots ends at the first `-` before a game starting with a digit,
    // and any other (`0.26.4-beta.1`) at the last.
    let tail = |rest: &str, kind| {
        if let Some(game) = inherits.filter(|g| crate::loader::valid_version(g))
            && let Some(loader) = rest
                .strip_suffix(game)
                .and_then(|r| r.strip_suffix('-'))
                .filter(|l| !l.is_empty())
        {
            return (Some(game.to_owned()), Some(kind), Some(loader.to_owned()));
        }
        let split = rest
            .split_once('-')
            .filter(|(loader, game)| {
                loader.bytes().all(|b| b.is_ascii_digit() || b == b'.')
                    && game.starts_with(|c: char| c.is_ascii_digit())
            })
            .or_else(|| rest.rsplit_once('-'));
        match split {
            Some((loader, game)) => (valid(game), Some(kind), Some(loader.to_owned())),
            None => (inherits.and_then(valid), Some(kind), None),
        }
    };
    if let Some(rest) = id.strip_prefix("fabric-loader-") {
        return tail(rest, LoaderKind::Fabric);
    }
    if let Some(rest) = id.strip_prefix("quilt-loader-") {
        return tail(rest, LoaderKind::Quilt);
    }
    if let Some(version) = id.strip_prefix("neoforge-") {
        // 21.1.77 is for 1.21.1, 26.1.2.122 is for 26.1.2, and 47.1.x is for 1.20.1.
        let game = inherits
            .and_then(valid)
            .or_else(|| crate::loader::meta::neoforge_game(version))
            .or_else(|| {
                (version.starts_with("47.1.")
                    || version
                        .starts_with(&format!("{}-", crate::loader::meta::NEOFORGE_LEGACY_GAME)))
                .then(|| crate::loader::meta::NEOFORGE_LEGACY_GAME.to_owned())
            });
        return (game, Some(LoaderKind::NeoForge), Some(version.to_owned()));
    }
    if let Some((game, rest)) = id.split_once("-forge") {
        let rest = rest.strip_prefix('-').unwrap_or(rest);
        let rest = rest
            .strip_prefix(game)
            .and_then(|r| r.strip_prefix('-'))
            .unwrap_or(rest);
        let hint = (!rest.is_empty()).then(|| rest.to_owned());
        return (
            valid(game).or_else(|| inherits.and_then(valid)),
            Some(LoaderKind::Forge),
            hint,
        );
    }
    if let Some((game, _)) = id.split_once("-OptiFine") {
        return (valid(game), None, None);
    }
    (inherits.and_then(valid).or_else(|| valid(id)), None, None)
}

/// A profile of the official launcher, as read from its list.
struct Profile {
    known: Known,
    dir: PathBuf,
    last_used: String,
}

/// The `inheritsFrom` of a version's file in the official launcher's folder.
fn inherits_from(base: &Path, id: &str) -> Option<String> {
    if !plain_id(id) {
        return None;
    }
    let mut text = String::new();
    fs::File::open(base.join("versions").join(id).join(format!("{id}.json")))
        .ok()?
        .take(MAX_CONFIG)
        .read_to_string(&mut text)
        .ok()?;
    let value: Value = serde_json::from_str(&text).ok()?;
    value["inheritsFrom"].as_str().map(str::to_owned)
}

/// The profiles of the official launcher's folder whose game folder is
/// there, the last used first; the second is how many more there were than
/// are kept.
fn profiles(base: &Path) -> (Vec<Profile>, usize) {
    let mut text = String::new();
    let read = fs::File::open(base.join("launcher_profiles.json"))
        .and_then(|f| f.take(MAX_PROFILES_FILE).read_to_string(&mut text));
    let Some(list) = read
        .ok()
        .and_then(|_| serde_json::from_str::<Value>(&text).ok())
        .and_then(|v| v.get("profiles").and_then(Value::as_object).cloned())
    else {
        return (Vec::new(), 0);
    };
    let mut out = Vec::new();
    for profile in list.values().take(MAX_CHILDREN) {
        let text = |key: &str| profile.get(key).and_then(Value::as_str).unwrap_or_default();
        let preset = match text("type") {
            "latest-release" => Some("release"),
            "latest-snapshot" => Some("snapshot"),
            _ => None,
        };
        let name = clean_name(text("name"));
        let id = text("lastVersionId");
        let (game, loader, hint) = if preset.is_some() || id.starts_with("latest-") {
            (None, None, None)
        } else {
            profile_version(id, inherits_from(base, id).as_deref())
        };
        let dir = match text("gameDir").trim() {
            "" => base.to_path_buf(),
            dir if dir.chars().any(char::is_control) => continue,
            dir => pojav_dir(base, dir).unwrap_or_else(|| base.join(dir)),
        };
        if !fs::metadata(&dir).is_ok_and(|m| m.is_dir()) {
            continue;
        }
        // A profile the player never named gets one, as builds of other launchers
        // do: without it the row could never be brought over.
        let name = if name.is_empty() && preset.is_none() {
            match clean_name(id) {
                built if game.is_none() && !built.is_empty() => built,
                _ => others::built_name(game.as_deref(), loader),
            }
        } else {
            name
        };
        out.push(Profile {
            known: Known {
                format: "minecraft",
                guess: false,
                preset: preset.filter(|_| name.is_empty()),
                name,
                game,
                loader,
                hint,
                curseforge: Vec::new(),
                mods_from: None,
            },
            dir,
            last_used: text("lastUsed").chars().take(40).collect(),
        });
    }
    out.sort_by(|a, b| {
        b.last_used
            .cmp(&a.last_used)
            .then(a.known.name.cmp(&b.known.name))
    });
    let more = out.len().saturating_sub(MAX_INSTANCES);
    out.truncate(MAX_INSTANCES);
    (out, more)
}

/// PojavLauncher and Amethyst name a modpack's game folder
/// `./custom_instances/<name>` from their own folder, the parent of
/// `.minecraft`, where the official launcher would read it from `.minecraft`.
fn pojav_dir(base: &Path, dir: &str) -> Option<PathBuf> {
    let rest = dir.strip_prefix("./").unwrap_or(dir);
    let name = rest
        .strip_prefix("custom_instances/")?
        .trim_end_matches('/');
    if !names::folder_id(name) || base.file_name()? != ".minecraft" {
        return None;
    }
    let path = base.parent()?.join("custom_instances").join(name);
    is_dir_here(&path).then_some(path)
}

fn real(dir: &Path) -> PathBuf {
    fs::canonicalize(dir).unwrap_or_else(|_| dir.to_path_buf())
}

/// Each profile of the official launcher's folder, and the builds with
/// folders of their own in its `versions` that no profile names (as
/// TLauncher keeps them).
fn read_profiles(base: &Path) -> LauncherResult<Batch> {
    let (list, more) = official_list(base);
    read_known(list, more)
}

/// The game folders of the official launcher's folder, as [`read_profiles`]
/// reads them; the second is how many more there were than are kept.
fn official_list(base: &Path) -> (Vec<(PathBuf, Known)>, usize) {
    let (list, more) = profiles(base);
    let mut list: Vec<(PathBuf, Known)> = list.into_iter().map(|p| (p.dir, p.known)).collect();
    let named: Vec<PathBuf> = list.iter().map(|(d, _)| real(d)).collect();
    list.extend(
        others::versions_of(base)
            .into_iter()
            .filter(|v| !named.contains(&real(&v.dir)))
            .map(|v| (v.dir, v.known)),
    );
    let more = more + list.len().saturating_sub(MAX_INSTANCES);
    list.truncate(MAX_INSTANCES);
    (list, more)
}

/// Each game folder of a list, read as what its launcher says it is.
fn read_known(list: Vec<(PathBuf, Known)>, more: usize) -> LauncherResult<Batch> {
    let many = list.len() > 1;
    let dirs: Vec<PathBuf> = list.iter().map(|(d, _)| real(d)).collect();
    let mut picked = Vec::new();
    let mut skipped = u32::try_from(more).unwrap_or(u32::MAX);
    for ((game, known), dir) in list.into_iter().zip(&dirs) {
        match read_profile(&game, known) {
            Ok(mut one) => {
                one.found.key = u32::try_from(picked.len()).unwrap_or(u32::MAX);
                one.found.shared = dirs.iter().filter(|d| *d == dir).count() > 1;
                if many {
                    one.items = Vec::new();
                }
                picked.push(one);
            }
            Err(_) => skipped = skipped.saturating_add(1),
        }
    }
    if picked.is_empty() {
        return Err(unreadable());
    }
    Ok(Batch { picked, skipped })
}

/// A usual place of a launcher's instances that holds some.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Place {
    /// `minecraft` (the official launcher, or builds in a game folder
    /// without it), `prism`, `multimc`, `tlauncher`, `atlauncher`,
    /// `gdlauncher`, `curseforge`, `modrinth`, `hmcl`, `pcl`, `lunar`,
    /// `feather`, `labymod` or `badlion`.
    pub launcher: &'static str,
    pub path: PathBuf,
    pub count: u32,
}

/// The instance folder a launcher's config names (`InstanceDir=`, absolute
/// or within its data folder), else `instances` there.
fn instance_dir(base: &Path, config: &str) -> PathBuf {
    let mut text = String::new();
    let named = fs::File::open(base.join(config))
        .and_then(|f| f.take(MAX_CONFIG).read_to_string(&mut text))
        .ok()
        .and_then(|_| {
            text.lines()
                .filter_map(|l| l.trim().strip_prefix("InstanceDir="))
                .map(|v| v.trim().trim_matches('"').to_owned())
                .find(|v| !v.is_empty() && !v.chars().any(char::is_control))
        });
    match named {
        Some(dir) => base.join(dir),
        None => base.join("instances"),
    }
}

/// How a usual place is looked in.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Look {
    /// The official launcher's folder.
    Official,
    /// Prism Launcher's or MultiMC's data folder, by its config.
    Prism(&'static str),
    /// Another launcher's instances folder.
    Others,
    /// A game folder of HMCL or PCL, or one a list of theirs names.
    Game,
    /// A PvP client's own folder.
    Client,
}

/// Where the official launcher keeps its profiles, Prism Launcher and
/// MultiMC their instances, and TLauncher, ATLauncher, GDLauncher, the
/// CurseForge app and the Modrinth app theirs on this computer, those that
/// hold any. `data` is the user's data folder (`AppData/Roaming`,
/// `~/.local/share`, `~/Library/Application Support`).
pub fn places(data: Option<&Path>, home: Option<&Path>) -> Vec<Place> {
    let mut bases: Vec<(&'static str, PathBuf, Look)> = Vec::new();
    // The official launcher's (and TLauncher's) game folders.
    let mut games: Vec<PathBuf> = Vec::new();
    if let Some(data) = data {
        games.push(data.join(".minecraft"));
        games.push(data.join("minecraft"));
    }
    if let Some(home) = home {
        games.push(home.join(".minecraft"));
    }
    for game in &games {
        bases.push(("minecraft", game.clone(), Look::Official));
    }
    if let Some(data) = data {
        bases.push((
            "prism",
            data.join("PrismLauncher"),
            Look::Prism("prismlauncher.cfg"),
        ));
        bases.push(("multimc", data.join("multimc"), Look::Prism("multimc.cfg")));
        bases.push(("multimc", data.join("MultiMC"), Look::Prism("multimc.cfg")));
    }
    if let Some(home) = home {
        bases.push((
            "prism",
            home.join(".var/app/org.prismlauncher.PrismLauncher/data/PrismLauncher"),
            Look::Prism("prismlauncher.cfg"),
        ));
    }
    // TLauncher: the game folder its settings name (the usual ones are
    // above, and named TLauncher's when they are).
    for game in [data, home]
        .into_iter()
        .flatten()
        .filter_map(|d| others::tlauncher_game(&d.join(".tlauncher")))
    {
        bases.push(("tlauncher", game, Look::Official));
    }
    if let Some(data) = data {
        for (launcher, folder) in [
            ("atlauncher", "ATLauncher/instances"),
            ("atlauncher", "atlauncher/instances"),
            ("gdlauncher", "gdlauncher_next/instances"),
            ("gdlauncher", "gdlauncher_carbon/data/instances"),
            ("modrinth", "ModrinthApp/profiles"),
            ("modrinth", "com.modrinth.theseus/profiles"),
        ] {
            bases.push((launcher, data.join(folder), Look::Others));
        }
    }
    if let Some(home) = home {
        for (launcher, folder) in [
            (
                "atlauncher",
                ".var/app/com.atlauncher.ATLauncher/data/instances",
            ),
            ("gdlauncher", ".config/gdlauncher_next/instances"),
            ("curseforge", "curseforge/minecraft/Instances"),
            ("curseforge", "Documents/curseforge/minecraft/Instances"),
            (
                "modrinth",
                ".var/app/com.modrinth.ModrinthApp/data/ModrinthApp/profiles",
            ),
        ] {
            bases.push((launcher, home.join(folder), Look::Others));
        }
    }
    // HMCL and PCL: the game folders their lists name.
    let mut lists: Vec<PathBuf> = Vec::new();
    if let Some(data) = data {
        lists.push(data.join(".hmcl/config/user-game-directories.json"));
        lists.push(data.join("hmcl/config/user-game-directories.json"));
        lists.push(data.join("PCLCE/config.v1.json"));
    }
    if let Some(home) = home {
        lists.push(home.join(".hmcl/config/user-game-directories.json"));
    }
    for list in &lists {
        for game in clients::listed_folders(list) {
            let inner = game.join(".minecraft");
            let game = if is_dir_here(&inner) { inner } else { game };
            bases.push(("game", game, Look::Game));
        }
    }
    // The PvP clients' own folders.
    if let Some(home) = home {
        bases.push(("lunar", home.join(".lunarclient"), Look::Client));
        bases.push(("feather", home.join(".feather"), Look::Client));
        bases.push(("labymod", home.join(".config/LabyMod"), Look::Client));
        bases.push(("badlion", home.join(".config/Badlion Client"), Look::Client));
    }
    if let Some(data) = data {
        bases.push(("feather", data.join(".feather"), Look::Client));
        bases.push(("feather", data.join("feather"), Look::Client));
        bases.push(("labymod", data.join("LabyMod"), Look::Client));
        bases.push(("badlion", data.join("Badlion Client"), Look::Client));
    }
    let mut seen: Vec<PathBuf> = Vec::new();
    let mut out = Vec::new();
    for (launcher, base, look) in bases {
        if !fs::metadata(&base).is_ok_and(|m| m.is_dir()) {
            continue;
        }
        let (launcher, folder, look) = match look {
            Look::Prism(config) => (launcher, instance_dir(&base, config), look),
            Look::Official | Look::Game if others::is_tlauncher(&base) => {
                ("tlauncher", base, Look::Official)
            }
            Look::Official | Look::Game => match clients::game_launcher(&base) {
                Some(format) => (format, base, Look::Game),
                None if is_official(&base) => ("minecraft", base, Look::Official),
                None => continue,
            },
            Look::Others | Look::Client => (launcher, base, look),
        };
        let Ok(real) = fs::canonicalize(&folder) else {
            continue;
        };
        if seen.contains(&real) {
            continue;
        }
        seen.push(real.clone());
        let count = match look {
            Look::Official if is_official(&real) => {
                let (list, more) = official_list(&real);
                list.len() + more
            }
            Look::Prism(_) => {
                let (list, more) = instances_in(&real);
                list.len() + more
            }
            Look::Official | Look::Others => {
                others::instances(&real).map_or(0, |(list, more)| list.len() + more)
            }
            Look::Game => clients::game_launcher(&real).map_or(0, |format| {
                let (list, more) = clients::builds(&real, format);
                list.len() + more
            }),
            Look::Client => clients::client(&real).map_or(0, |(list, more)| list.len() + more),
        };
        let count = u32::try_from(count).unwrap_or(u32::MAX);
        if count > 0 {
            out.push(Place {
                launcher,
                path: real,
                count,
            });
        }
    }
    out
}

/// The loader version to install: the one the source names when the list
/// has it (Forge's `47.2.0` is `1.20.1-47.2.0` there), else the recommended
/// one, else the newest stable one, else the newest.
pub fn pick_loader_version(
    list: &[crate::loader::meta::LoaderVersion],
    hint: Option<&str>,
) -> Option<String> {
    if let Some(hint) = hint {
        if let Some(found) = list
            .iter()
            .find(|v| v.id == hint || v.label == hint || v.id.ends_with(&format!("-{hint}")))
        {
            return Some(found.id.clone());
        }
        let prefix = format!("{hint}-");
        if let Some(found) = list
            .iter()
            .find(|v| v.id.starts_with(&prefix) || v.label.starts_with(&prefix))
        {
            return Some(found.id.clone());
        }
    }
    list.iter()
        .find(|v| v.recommended)
        .or_else(|| list.iter().find(|v| v.stable))
        .or_else(|| list.first())
        .map(|v| v.id.clone())
}

/// Keeps the picked jar mods in the installation's own folder, each
/// checked as one added from a file, and returns their records in order and how
/// many were left out (not an archive the launcher takes).
pub fn take_jar_mods(
    picked: &Picked,
    root: &crate::storage::paths::DataRoot,
    id: InstanceId,
    cancel: &CancelToken,
) -> LauncherResult<(Vec<crate::jar_mods::OwnJarMod>, u64)> {
    let mut kept = Vec::new();
    let mut left_out = 0u64;
    if picked.jar_mods.is_empty() {
        return Ok((kept, left_out));
    }
    let mut archive = if picked.zip {
        let file = fs::File::open(&picked.path).map_err(|e| disk(&e))?;
        Some(zip::ZipArchive::new(std::io::BufReader::new(file)).map_err(|_| unreadable())?)
    } else {
        None
    };
    let dir = root.instance_dir(id).join(crate::jar_mods::FOLDER);
    fs::create_dir_all(&dir).map_err(|e| disk(&e))?;
    for (n, item) in picked.jar_mods.iter().enumerate() {
        if cancel.is_cancelled() {
            return Err(cancelled());
        }
        let result = match (&item.from, archive.as_mut()) {
            (Origin::Path(path), _) => {
                // Not through a link that appeared since it was read.
                if fs::symlink_metadata(path).is_ok_and(|m| m.is_file()) {
                    crate::jar_mods::keep(root, id, path, &item.name)
                } else {
                    Err(unreadable())
                }
            }
            (Origin::Zip(index), Some(archive)) => {
                let temp = dir.join(format!(".unpacked-{n}"));
                let unpacked = (|| -> LauncherResult<()> {
                    let entry = archive.by_index(*index).map_err(|_| unreadable())?;
                    // A new file only: something left at that name, a link too, is
                    // removed first rather than written through.
                    let _ = fs::remove_file(&temp);
                    let mut out = fs::OpenOptions::new()
                        .write(true)
                        .create_new(true)
                        .open(&temp)
                        .map_err(|e| disk(&e))?;
                    let written = std::io::copy(
                        &mut entry.take(crate::jar_mods::MAX_FILE_BYTES + 1),
                        &mut out,
                    )
                    .map_err(|_| unreadable())?;
                    if written > crate::jar_mods::MAX_FILE_BYTES {
                        return Err(too_large());
                    }
                    Ok(())
                })();
                let result =
                    unpacked.and_then(|()| crate::jar_mods::keep(root, id, &temp, &item.name));
                let _ = fs::remove_file(&temp);
                result
            }
            _ => Err(unreadable()),
        };
        match result {
            Ok(own)
                if !kept
                    .iter()
                    .any(|k: &crate::jar_mods::OwnJarMod| k.sha1 == own.sha1) =>
            {
                kept.push(own);
            }
            Ok(_) => {}
            Err(e) if e.code == ErrorCode::DiskFull => return Err(e),
            Err(_) => left_out += 1,
        }
    }
    Ok((kept, left_out))
}

/// What bringing in copied.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Report {
    pub files: u64,
    /// Files already there (from an earlier try) that were kept.
    pub kept: u64,
    pub left_out: u64,
    /// Harmful files turned off as they were copied.
    pub turned_off: u64,
    /// Jar mods added to the installation's list.
    #[serde(default)]
    pub jar_mods: u64,
}

/// Copies the picked files into a game folder. A file already there with
/// the same size (an earlier try that stopped) is kept; each file is
/// written beside its place and renamed in.
pub fn copy(
    picked: &Picked,
    game: &Path,
    id: InstanceId,
    cancel: &CancelToken,
    emit: &(dyn Fn(Progress) + Send + Sync),
) -> LauncherResult<Report> {
    fs::create_dir_all(game).map_err(|e| disk(&e))?;
    let mut report = Report {
        files: 0,
        kept: 0,
        left_out: picked.found.left_out,
        turned_off: 0,
        jar_mods: 0,
    };
    if picked.items.is_empty() {
        return Ok(report);
    }
    let total = picked.items.len() as u64;
    let total_bytes: u64 = picked
        .items
        .iter()
        .fold(0u64, |acc, i| acc.saturating_add(i.size));
    let say = |files: u64, bytes: u64| {
        emit(Progress {
            instance_id: id.to_string(),
            phase: "unpacking",
            files,
            total_files: total,
            bytes,
            total_bytes,
        });
    };
    let mut archive = if picked.zip {
        let file = fs::File::open(&picked.path).map_err(|e| disk(&e))?;
        Some(zip::ZipArchive::new(std::io::BufReader::new(file)).map_err(|_| unreadable())?)
    } else {
        None
    };
    let mut copied = 0u64;
    let mut buffer = vec![0u8; 64 * 1024];
    for (n, item) in picked.items.iter().enumerate() {
        if cancel.is_cancelled() {
            return Err(cancelled());
        }
        if n % 50 == 0 {
            say(n as u64, copied);
        }
        // A harmful file goes in turned off.
        let to = if picked.off.contains(&item.to) {
            format!("{}.disabled", item.to)
        } else {
            item.to.clone()
        };
        let target: PathBuf = to.split('/').fold(game.to_path_buf(), |p, s| p.join(s));
        if !is_within(game, &target) {
            report.left_out += 1;
            continue;
        }
        if let Ok(meta) = fs::symlink_metadata(&target) {
            if meta.is_file() && meta.len() == item.size {
                report.kept += 1;
                copied += item.size;
                continue;
            }
            // Something else in the way: left as it is.
            report.left_out += 1;
            continue;
        }
        if let Some(parent) = target.parent() {
            fs::create_dir_all(parent).map_err(|e| disk(&e))?;
            // A link in the way is never written through.
            if fs::symlink_metadata(parent).is_ok_and(|m| m.file_type().is_symlink()) {
                report.left_out += 1;
                continue;
            }
        }
        // A short name of its own: one made from a long name (250 bytes and more)
        // would be longer than a name may be.
        let part = target.with_file_name(format!(".{}.part", uuid::Uuid::new_v4().simple()));
        let result = (|| -> LauncherResult<u64> {
            let mut out = fs::File::create(&part).map_err(|e| disk(&e))?;
            let mut reader: Box<dyn Read> = match (&item.from, archive.as_mut()) {
                (Origin::Zip(index), Some(archive)) => {
                    let mut entry = archive.by_index(*index).map_err(|_| unreadable())?;
                    // Read here: the entry borrows the archive.
                    let mut written = 0u64;
                    loop {
                        if cancel.is_cancelled() {
                            return Err(cancelled());
                        }
                        let read = entry.read(&mut buffer).map_err(|_| unreadable())?;
                        if read == 0 {
                            break;
                        }
                        written += read as u64;
                        if written > item.size.max(1) * 2 + 1024 || written > MAX_TOTAL {
                            return Err(too_large());
                        }
                        out.write_all(&buffer[..read]).map_err(|e| disk(&e))?;
                    }
                    out.sync_all().map_err(|e| disk(&e))?;
                    return Ok(written);
                }
                (Origin::Path(p), _) => {
                    // Not through a link that appeared since it was read.
                    let meta = fs::symlink_metadata(p).map_err(|e| disk(&e))?;
                    if !meta.is_file() {
                        return Err(unreadable());
                    }
                    Box::new(fs::File::open(p).map_err(|e| disk(&e))?)
                }
                _ => return Err(unreadable()),
            };
            let mut written = 0u64;
            loop {
                if cancel.is_cancelled() {
                    return Err(cancelled());
                }
                let read = reader.read(&mut buffer).map_err(|e| disk(&e))?;
                if read == 0 {
                    break;
                }
                written += read as u64;
                if written > MAX_TOTAL {
                    return Err(too_large());
                }
                out.write_all(&buffer[..read]).map_err(|e| disk(&e))?;
            }
            out.sync_all().map_err(|e| disk(&e))?;
            Ok(written)
        })();
        match result {
            Ok(written) => {
                fs::rename(&part, &target).map_err(|e| {
                    let _ = fs::remove_file(&part);
                    disk(&e)
                })?;
                copied += written;
                report.files += 1;
                if to != item.to {
                    report.turned_off += 1;
                }
            }
            Err(e) => {
                let _ = fs::remove_file(&part);
                return Err(e);
            }
        }
    }
    say(total, copied);
    Ok(report)
}

#[cfg(test)]
mod phone_tests;
#[cfg(test)]
mod tests;
