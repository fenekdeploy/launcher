//! Builds of HMCL and PCL, and of the PvP clients Lunar, Feather, LabyMod and
//! Badlion, read the way the other launchers' instances are: each is a
//! game folder and what its launcher's own files say it is.
//!
//! - HMCL and PCL keep the official layout: a `.minecraft` folder with
//!   `versions/<name>/<name>.json`. A build with version isolation keeps its
//!   mods, worlds and settings in its own `versions/<name>/`; one without it
//!   plays in the shared `.minecraft`. Their own flag says which (PCL's
//!   `PCL/Setup.ini`, HMCL's `hmclversion.cfg` or
//!   `.hmcl/config/instance-game-settings.json`); without one, a build with
//!   `mods/` or `saves/` of its own is isolated, as PCL decides it. The flag
//!   files change often, so they are a hint and never a condition.
//! - The phone launchers Zalith Launcher and Fold Craft Launcher keep the
//!   same layout in their own app folder: Zalith marks each build with
//!   `versions/<name>/ZalithLauncher/version.config` (`isolationType`), FCL with
//!   `versions/<name>/fclversion.cfg` (`isolateGameDir`), HMCL's file it was made
//!   from.
//! - The PvP clients keep worlds, servers, packs and settings in a game folder
//!   (the usual `.minecraft` unless the player chose another) and the player's
//!   own Fabric mods in their own folders: Lunar in
//!   `.lunarclient/profiles/<type>/<name>/mods/<loader>-<version>/`, Feather in
//!   `user-mods/<version>/`, LabyMod in its instance folders. The clients'
//!   built-in mods and LabyMod's addons are closed programs that work only
//!   inside them, and stay there.
//! - Accounts are never opened: HMCL's `accounts.json` and `private/`, PCL
//!   CE's `profiles.json`, Lunar's and Feather's sign-in files. Only the files
//!   named here are read, each bounded, without following links; a broken one
//!   is no hint rather than an error.
//! - Paths from these launchers' lists are taken only when whole, without
//!   control characters, and only to folders that hold builds.

use std::ffi::OsStr;
use std::fs;
use std::io::Read;
use std::path::{Path, PathBuf};
use std::time::SystemTime;

use serde_json::Value;

use super::others::{file_here, json, kind, known, text, version, version_file};
use super::{
    Entry, Known, MAX_CHILDREN, MAX_CONFIG, MAX_INSTANCES, Origin, clean_name, is_dir_here,
};
use crate::loader::{LoaderKind, valid_version};

/// A version file (with its libraries).
const MAX_VERSION_FILE: u64 = 4 * 1024 * 1024;
/// PCL's `Setup.ini`.
const MAX_INI: u64 = 64 * 1024;
/// Mods read from one of a client's mods folders.
const MAX_MODS: usize = 2000;
/// Folders taken from one launcher's list.
const MAX_LISTED: usize = 64;

/// A path a launcher's file names, when it is a whole one without control
/// characters.
fn whole_path(raw: &str) -> Option<PathBuf> {
    let raw = raw.trim();
    if raw.is_empty() || raw.len() > 4096 || raw.chars().any(char::is_control) {
        return None;
    }
    let path = PathBuf::from(raw);
    path.is_absolute().then_some(path)
}

/// A folder there, the folder itself not a link.
fn dir_there(path: &Path) -> bool {
    is_dir_here(path)
}

/// The usual game folder of a client whose own folder is `beside`: next to
/// it (`%APPDATA%`, `~/Library/Application Support`) or in the home folder.
pub(super) fn usual_game(beside: &Path) -> Option<PathBuf> {
    let mut places = Vec::new();
    if let Some(parent) = beside.parent() {
        places.push(parent.join(".minecraft"));
        places.push(parent.join("minecraft"));
    }
    for (var, sub) in [
        ("APPDATA", ".minecraft"),
        ("HOME", "Library/Application Support/minecraft"),
        ("HOME", ".minecraft"),
        ("USERPROFILE", "AppData/Roaming/.minecraft"),
    ] {
        if let Some(base) = std::env::var_os(var).filter(|v| !v.is_empty()) {
            places.push(PathBuf::from(base).join(sub));
        }
    }
    places.into_iter().find(|p| p.is_absolute() && dir_there(p))
}

// ----- HMCL and PCL -----

/// Who keeps a game folder's builds: `pcl` or `hmcl` by their marks, or
/// `minecraft` for builds in a game folder without the official launcher's
/// profiles (HMCL's "official" folder, or one whose launcher is gone).
/// `None` when the folder has no builds, or is the official launcher's or
/// TLauncher's (read as before).
pub(super) fn game_launcher(game: &Path) -> Option<&'static str> {
    let versions = game.join("versions");
    if !dir_there(&versions) || super::others::is_tlauncher(game) {
        return None;
    }
    let dirs = version_dirs(&versions);
    if dirs.is_empty() {
        return None;
    }
    if dirs.iter().any(|d| dir_there(&d.join("PCL"))) || dir_there(&game.join("PCL")) {
        return Some("pcl");
    }
    // The phone launchers.
    if dirs.iter().any(|d| file_here(&zalith_config(d))) {
        return Some("zalith");
    }
    if dirs.iter().any(|d| file_here(&d.join("fclversion.cfg"))) {
        return Some("fcl");
    }
    if dirs
        .iter()
        .any(|d| file_here(&d.join("hmclversion.cfg")) || dir_there(&d.join(".hmcl")))
        || dir_there(&game.join(".hmcl"))
    {
        return Some("hmcl");
    }
    if file_here(&game.join("launcher_profiles.json")) {
        return None;
    }
    Some("minecraft")
}

/// The build folders of a `versions` folder: those with a version file, by
/// name, links left out.
fn version_dirs(versions: &Path) -> Vec<PathBuf> {
    let Ok(read) = fs::read_dir(versions) else {
        return Vec::new();
    };
    let mut dirs: Vec<PathBuf> = read
        .flatten()
        .take(MAX_CHILDREN)
        .map(|e| e.path())
        .filter(|p| dir_there(p) && version_json(p).is_some())
        .collect();
    dirs.sort();
    dirs
}

/// A build folder's version file: `<name>/<name>.json`. For a name that is
/// not text (an old Windows code page read on another system) it is the
/// `.json` of the same name, found by listing the folder.
fn version_json(dir: &Path) -> Option<PathBuf> {
    let id = dir.file_name()?;
    if let Some(text) = id.to_str() {
        if !super::names::folder_id(text) {
            return None;
        }
        let file = dir.join(format!("{text}.json"));
        return file_here(&file).then_some(file);
    }
    fs::read_dir(dir)
        .ok()?
        .flatten()
        .take(MAX_CHILDREN)
        .map(|e| e.path())
        .find(|p| {
            p.extension() == Some(OsStr::new("json")) && p.file_stem() == Some(id) && file_here(p)
        })
}

/// Where a build of HMCL or PCL plays.
#[derive(Debug, Clone, PartialEq, Eq)]
enum Runs {
    /// In its own folder (version isolation).
    Own,
    /// In the shared game folder.
    Shared,
    /// In a folder the player chose.
    Custom(PathBuf),
}

/// The `key:value` lines of PCL's `Setup.ini`.
fn ini_value(path: &Path, key: &str) -> Option<String> {
    let meta = fs::symlink_metadata(path).ok()?;
    if !meta.is_file() || meta.len() > MAX_INI {
        return None;
    }
    let mut bytes = Vec::new();
    fs::File::open(path)
        .ok()?
        .take(MAX_INI)
        .read_to_end(&mut bytes)
        .ok()?;
    let text = String::from_utf8_lossy(&bytes);
    text.lines()
        .filter_map(|l| l.trim_start_matches('\u{feff}').split_once(':'))
        .find(|(k, _)| k.trim() == key)
        .map(|(_, v)| v.trim().to_owned())
}

/// What a build's own files say about where it plays.
fn flagged(dir: &Path) -> Option<Runs> {
    // PCL: `VersionArgumentIndieV2` (True/False), else the older
    // `VersionArgumentIndie` (1 on, 2 off; 0 and -1 leave it to the
    // launcher's default).
    let setup = dir.join("PCL").join("Setup.ini");
    match ini_value(&setup, "VersionArgumentIndieV2")
        .map(|v| v.to_ascii_lowercase())
        .as_deref()
    {
        Some("true") => return Some(Runs::Own),
        Some("false") => return Some(Runs::Shared),
        _ => {}
    }
    match ini_value(&setup, "VersionArgumentIndie").as_deref() {
        Some("1") => return Some(Runs::Own),
        Some("2") => return Some(Runs::Shared),
        _ => {}
    }
    // HMCL 3.16: the build's own settings, when they override the running
    // folder (empty means its own folder). Its modpacks always run there.
    if file_here(&dir.join("modpack.json")) || file_here(&dir.join("modpack.cfg")) {
        return Some(Runs::Own);
    }
    if let Some(settings) = json(
        &dir.join(".hmcl")
            .join("config")
            .join("instance-game-settings.json"),
        MAX_CONFIG,
    ) {
        let overridden = settings["overrideProperties"]
            .as_array()
            .is_some_and(|p| p.iter().any(|v| v == "runningDirectory"));
        if overridden {
            let chosen = text(&settings, "runningDirectory").trim();
            return Some(match whole_path(chosen) {
                Some(path) => Runs::Custom(path),
                None if chosen.is_empty() => Runs::Own,
                None => return None,
            });
        }
    }
    // Zalith Launcher: ENABLE or DISABLE; FOLLOW_GLOBAL follows its
    // setting, on unless the player turned it off, which the build's own
    // `mods/` or `saves/` tells.
    if let Some(cfg) = json(&zalith_config(dir), MAX_CONFIG) {
        match text(&cfg, "isolationType") {
            "ENABLE" => return Some(Runs::Own),
            "DISABLE" => return Some(Runs::Shared),
            _ => {}
        }
    }
    // Fold Craft Launcher: its own choice counts only when the build
    // does not follow the global one.
    if let Some(cfg) = json(&dir.join("fclversion.cfg"), MAX_CONFIG)
        && cfg["usesGlobal"] == Value::Bool(false)
    {
        match cfg["isolateGameDir"] {
            Value::Bool(true) => return Some(Runs::Own),
            Value::Bool(false) => return Some(Runs::Shared),
            _ => {}
        }
    }
    // The older HMCL: `gameDirType` by name or number.
    if let Some(cfg) = json(&dir.join("hmclversion.cfg"), MAX_CONFIG) {
        let kind = &cfg["gameDirType"];
        let kind = kind
            .as_str()
            .map(str::to_owned)
            .or_else(|| kind.as_u64().map(|n| n.to_string()));
        match kind.as_deref() {
            Some("VERSION_FOLDER" | "1") => return Some(Runs::Own),
            Some("ROOT_FOLDER" | "0") => return Some(Runs::Shared),
            Some("CUSTOM" | "2") => {
                if let Some(path) = whole_path(text(&cfg, "gameDir")) {
                    return Some(Runs::Custom(path));
                }
            }
            _ => {}
        }
    }
    None
}

/// Zalith Launcher's settings of a build.
fn zalith_config(dir: &Path) -> PathBuf {
    dir.join("ZalithLauncher").join("version.config")
}

/// Where a build plays: its flag, else its own folder when it has mods or
/// worlds of its own.
fn runs(dir: &Path) -> Runs {
    match flagged(dir) {
        Some(Runs::Custom(path)) if dir_there(&path) => Runs::Custom(path),
        Some(Runs::Custom(_)) | None => {
            if dir_there(&dir.join("mods")) || dir_there(&dir.join("saves")) {
                Runs::Own
            } else {
                Runs::Shared
            }
        }
        Some(runs) => runs,
    }
}

fn modified(path: &Path) -> SystemTime {
    fs::symlink_metadata(path)
        .and_then(|m| m.modified())
        .unwrap_or(SystemTime::UNIX_EPOCH)
}

/// Each build of a game folder of HMCL, PCL or a folder without the official
/// launcher: its game folder (its own, the shared one or one chosen) and
/// what its version file says. Builds with folders of their own come first,
/// then those that share one, the newest first; the second is how many more
/// there were than are kept.
pub(super) fn builds(game: &Path, format: &'static str) -> (Vec<(PathBuf, Known)>, usize) {
    let mut own = Vec::new();
    let mut shared = Vec::new();
    for dir in version_dirs(&game.join("versions")) {
        let Some(file) = version_json(&dir) else {
            continue;
        };
        let Some(value) = json(&file, MAX_VERSION_FILE) else {
            continue;
        };
        let id = dir.file_name().and_then(OsStr::to_str).unwrap_or_default();
        let (version, loader, hint) = version_file(&value, id);
        let name = clean_name(id);
        let made = known(format, name, &dir, version, loader, hint);
        match runs(&dir) {
            Runs::Own => own.push((dir, made)),
            Runs::Custom(path) => own.push((path, made)),
            Runs::Shared => shared.push((modified(&file), game.to_path_buf(), made)),
        }
    }
    shared.sort_by_key(|s| std::cmp::Reverse(s.0));
    own.extend(shared.into_iter().map(|(_, dir, made)| (dir, made)));
    let more = own.len().saturating_sub(MAX_INSTANCES);
    own.truncate(MAX_INSTANCES);
    (own, more)
}

/// The game folders HMCL lists (`user-game-directories.json` in its
/// `config`: `directories[].path`), and PCL CE (`LaunchFolders` in its
/// `config.v1.json`: `name>path|name>path|`). Only whole paths.
pub(super) fn listed_folders(file: &Path) -> Vec<PathBuf> {
    let Some(value) = json(file, MAX_CONFIG) else {
        return Vec::new();
    };
    let mut paths: Vec<PathBuf> = Vec::new();
    for entry in value["directories"]
        .as_array()
        .into_iter()
        .flatten()
        .take(MAX_LISTED)
    {
        let raw = entry["path"]
            .as_str()
            .or_else(|| entry["path"]["path"].as_str())
            .unwrap_or_default();
        paths.extend(whole_path(raw));
    }
    for part in text(&value, "LaunchFolders").split('|').take(MAX_LISTED) {
        let raw = part.split_once('>').map_or(part, |(_, path)| path);
        paths.extend(whole_path(raw));
    }
    paths.dedup();
    paths
}

// ----- PvP clients -----

/// A client's builds, the game folder each plays in and what it is.
pub(super) type Builds = Vec<(PathBuf, Known)>;

/// The player's own mods of a client's folders, as entries of `mods/`: the
/// `.jar` files (turned off ones too) directly in each, links left out, the
/// first of a name kept.
pub(super) fn mods_in(folders: &[PathBuf]) -> Vec<Entry> {
    let mut out: Vec<Entry> = Vec::new();
    for folder in folders {
        let Ok(read) = fs::read_dir(folder) else {
            continue;
        };
        for entry in read.flatten().take(MAX_MODS) {
            let Ok(meta) = fs::symlink_metadata(entry.path()) else {
                continue;
            };
            let Some(name) = entry.file_name().to_str().map(str::to_owned) else {
                continue;
            };
            let lower = name.to_ascii_lowercase();
            if !meta.is_file() || !(lower.ends_with(".jar") || lower.ends_with(".jar.disabled")) {
                continue;
            }
            let path = format!("mods/{name}");
            if out.iter().any(|e| e.name == path) || out.len() >= MAX_MODS {
                continue;
            }
            out.push(Entry {
                name: path,
                size: meta.len(),
                file: true,
                from: Origin::Path(entry.path()),
            });
        }
    }
    out
}

/// A PvP client's build of a game folder.
fn client_build(
    format: &'static str,
    name: String,
    game: Option<String>,
    loader: Option<LoaderKind>,
    mods: Vec<PathBuf>,
) -> Known {
    let mut made = known(format, name, Path::new(""), game, loader, None);
    made.mods_from = Some(mods.into_iter().filter(|m| dir_there(m)).collect());
    made
}

/// The loader of a client's own word for it (`fabric`, `vanilla-fabric`).
fn client_loader(word: &str) -> Option<LoaderKind> {
    let word = word.trim();
    kind(word.strip_prefix("vanilla-").unwrap_or(word))
}

/// The name of a client's build: `Lunar 1.21.4`.
fn client_name(client: &str, game: Option<&str>) -> String {
    match game {
        Some(game) => format!("{client} {game}"),
        None => client.to_owned(),
    }
}

/// Whether a folder is Lunar Client's own (`~/.lunarclient`).
fn is_lunar(root: &Path) -> bool {
    dir_there(&root.join("profiles"))
        && (root.file_name() == Some(OsStr::new(".lunarclient"))
            || dir_there(&root.join("settings"))
            || dir_there(&root.join("offline")))
}

/// Lunar Client: each profile (`profiles/<type>/<name>/profile.json`) plays in
/// its game folder (`overrides.gameDirectory`, else the usual one), with the
/// player's mods of its loader and version (`mods/<loader>-<version>/`;
/// modpacks keep theirs in `versions/<version>/mods/…`).
fn lunar(root: &Path) -> Builds {
    let usual = usual_game(root);
    let mut out = Vec::new();
    let Ok(types) = fs::read_dir(root.join("profiles")) else {
        return out;
    };
    let mut dirs: Vec<PathBuf> = types
        .flatten()
        .take(MAX_CHILDREN)
        .map(|e| e.path())
        .filter(|p| dir_there(p))
        .flat_map(|t| {
            fs::read_dir(&t)
                .into_iter()
                .flatten()
                .flatten()
                .take(MAX_CHILDREN)
                .map(|e| e.path())
                .filter(|p| dir_there(p))
                .collect::<Vec<_>>()
        })
        .take(MAX_CHILDREN)
        .collect();
    dirs.sort();
    for dir in dirs {
        let Some(profile) = json(&dir.join("profile.json"), MAX_CONFIG) else {
            continue;
        };
        let game = version(&profile["gameVersion"]);
        let loader = client_loader(text(&profile["lunar"], "module"));
        let kind = text(&profile, "type");
        let chosen =
            whole_path(text(&profile["overrides"], "gameDirectory")).filter(|p| dir_there(p));
        let Some(game_dir) = chosen.or_else(|| usual.clone()) else {
            continue;
        };
        let folder = match (loader, &game) {
            (Some(l), Some(g)) => Some(format!("{}-{g}", l.as_str())),
            _ => None,
        };
        let selected = match kind {
            "modrinth" => text(&profile["modrinth"]["selectedVersion"], "versionNumber").to_owned(),
            "curseforge" => profile["curseforge"]["selectedVersion"]["fileId"]
                .as_u64()
                .map(|n| n.to_string())
                .unwrap_or_default(),
            _ => String::new(),
        };
        let mods_root = if selected.is_empty() {
            Some(dir.join("mods"))
        } else {
            super::names::folder_id(&selected)
                .then(|| dir.join("versions").join(&selected).join("mods"))
        };
        let mods: Vec<PathBuf> = match (mods_root, folder) {
            (Some(root), Some(folder)) => vec![root.join(folder)],
            _ => Vec::new(),
        };
        let name = if matches!(kind, "lunar" | "vanilla") {
            client_name("Lunar", game.as_deref())
        } else {
            clean_name(text(&profile, "name"))
        };
        out.push((game_dir, client_build("lunar", name, game, loader, mods)));
    }
    if out.is_empty()
        && let Some(game_dir) = usual
    {
        out.push((
            game_dir,
            client_build("lunar", "Lunar Client".to_owned(), None, None, Vec::new()),
        ));
    }
    out
}

/// Whether a folder is Feather Client's own (`.feather`, `feather`).
fn is_feather(root: &Path) -> bool {
    let named = matches!(
        root.file_name().and_then(OsStr::to_str),
        Some(".feather" | "feather")
    );
    dir_there(&root.join("user-mods"))
        || (named && (file_here(&root.join("settings.json")) || dir_there(&root.join("mods"))))
}

/// Feather Client: its game folder (`mcPath` of its `settings.json`, else the
/// usual one) once for each version it keeps the player's mods for
/// (`user-mods/<version>/`), else once.
fn feather(root: &Path) -> Builds {
    let settings = json(&root.join("settings.json"), MAX_CONFIG).unwrap_or(Value::Null);
    let Some(game_dir) = whole_path(text(&settings, "mcPath"))
        .filter(|p| dir_there(p))
        .or_else(|| usual_game(root))
    else {
        return Vec::new();
    };
    let mut versions: Vec<PathBuf> = fs::read_dir(root.join("user-mods"))
        .into_iter()
        .flatten()
        .flatten()
        .take(MAX_CHILDREN)
        .map(|e| e.path())
        .filter(|p| dir_there(p))
        .collect();
    versions.sort();
    versions.reverse();
    let mut out: Builds = versions
        .into_iter()
        .filter_map(|dir| {
            let folder = dir.file_name()?.to_str()?;
            let game = super::first_version(folder).filter(|g| valid_version(g));
            game.is_some().then(|| {
                let name = client_name("Feather", game.as_deref());
                let made = client_build(
                    "feather",
                    name,
                    game,
                    Some(LoaderKind::Fabric),
                    vec![dir.clone()],
                );
                (game_dir.clone(), made)
            })
        })
        .collect();
    if out.is_empty() {
        out.push((
            game_dir,
            client_build(
                "feather",
                "Feather Client".to_owned(),
                None,
                None,
                Vec::new(),
            ),
        ));
    }
    out
}

/// Whether a folder is the Laby Launcher's own (`LabyMod`): its list of
/// instances.
fn is_labymod(root: &Path) -> bool {
    file_here(&root.join("instances.json"))
        && root
            .file_name()
            .and_then(OsStr::to_str)
            .is_some_and(|n| n.starts_with("LabyMod"))
}

/// LabyMod: each instance of `instances.json` plays in its game folder
/// (`gameDirectory`, else the usual one) with the player's mods of its own
/// folders, as LabyMod itself where the launcher has its build. LabyMod's
/// addons (`labymod-neo/addons`) stay: LabyMod installs them again from its store,
/// where each is checked against the pinned list.
fn labymod(root: &Path) -> Builds {
    let Some(list) = json(&root.join("instances.json"), MAX_CONFIG) else {
        return Vec::new();
    };
    let usual = usual_game(root);
    let mut out = Vec::new();
    for instance in list["instances"]
        .as_array()
        .into_iter()
        .flatten()
        .take(MAX_INSTANCES)
    {
        let uid = text(instance, "uid");
        if !super::names::folder_id(uid) || text(instance, "type") == "bedrock" {
            continue;
        }
        let pack = serde_json::json!({ "components": instance["components"] }).to_string();
        let (game, mut loader, hint) = super::prism_components(&pack);
        if loader.is_none() {
            loader = client_loader(text(instance, "labyModLoader"));
        }
        // LabyMod on the game alone comes over as LabyMod where a reviewed build is
        // for its game; on Fabric it stays Fabric, as LabyFabric never loads.
        if loader.is_none()
            && game
                .as_ref()
                .is_some_and(|g| crate::loader::labymod::game_versions().contains(g))
        {
            loader = Some(LoaderKind::LabyMod);
        }
        let chosen = whole_path(text(instance, "gameDirectory")).filter(|p| dir_there(p));
        let separate =
            instance["separateGameDirectory"].as_bool() == Some(true) && chosen.is_some();
        let Some(game_dir) = chosen.or_else(|| usual.clone()) else {
            continue;
        };
        let own = root.join("instances").join(uid);
        let mut mods = vec![
            own.join("mods"),
            game_dir
                .join("labymod-neo")
                .join("instances")
                .join(uid)
                .join("mods"),
        ];
        if let (Some(l), Some(g)) = (loader, &game) {
            mods.push(own.join("loader").join(l.as_str()).join(g).join("mods"));
        }
        if separate {
            mods.push(game_dir.join("mods"));
        }
        let name = clean_name(text(instance, "name"));
        let name = if name.is_empty() {
            client_name("LabyMod", game.as_deref())
        } else {
            name
        };
        let mut made = client_build("labymod", name, game, loader, mods);
        made.hint = loader.and(hint);
        out.push((game_dir, made));
    }
    out
}

/// Whether a folder is Badlion Client's own data folder.
fn is_badlion(root: &Path) -> bool {
    root.file_name() == Some(OsStr::new("Badlion Client"))
}

/// Badlion Client plays in the usual game folder, which it cannot change.
fn badlion(root: &Path) -> Builds {
    usual_game(root)
        .map(|game| {
            let made = client_build(
                "badlion",
                "Badlion Client".to_owned(),
                None,
                None,
                Vec::new(),
            );
            vec![(game, made)]
        })
        .unwrap_or_default()
}

/// The builds of a PvP client's own folder, when it is one; the second is
/// how many more there were than are kept.
pub(super) fn client(root: &Path) -> Option<(Builds, usize)> {
    if !fs::metadata(root).is_ok_and(|m| m.is_dir()) {
        return None;
    }
    let mut list = if is_lunar(root) {
        lunar(root)
    } else if is_labymod(root) {
        labymod(root)
    } else if is_feather(root) {
        feather(root)
    } else if is_badlion(root) {
        badlion(root)
    } else {
        return None;
    };
    let more = list.len().saturating_sub(MAX_INSTANCES);
    list.truncate(MAX_INSTANCES);
    Some((list, more))
}
