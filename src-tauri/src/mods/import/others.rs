//! Instances of TLauncher, ATLauncher, GDLauncher, the CurseForge app and the
//! Modrinth app, read the way the official launcher's profiles are: each is
//! a game folder and what its launcher's own file says it is (the name, the
//! game version, the loader and its version). Only the game folder's
//! content is brought in, by the same rules as any other ([`super::pack_path`]):
//! never a launcher's own programs, jars, accounts or settings. The game and
//! the loader are installed by the launcher itself, checked by their hashes.
//!
//! - TLauncher keeps a build with a folder of its own in `versions/<id>/`
//!   of its game folder, next to `<id>.json`; the version and loader come
//!   from that file (its `inheritsFrom` and libraries). Its skin mod
//!   (`tl_skin_cape…`) stays behind with its authlib and its accounts.
//! - ATLauncher: `instances/<name>/instance.json`.
//! - GDLauncher: `instances/<name>/config.json` (the first one) or
//!   `instance.json` with the game in `instance/` (GDLauncher Carbon).
//! - The CurseForge app: `Instances/<name>/minecraftinstance.json`.
//! - The Modrinth app keeps its profiles in a SQLite database, which is not
//!   read: `profiles/<name>/` is taken as a game folder and the version and
//!   loader are guessed from its mods, or read from the older app's
//!   `profile.json`.
//!
//! Every file is bounded, links are never followed, and junk is an instance
//! that is not listed, never an error of the whole folder.

use std::fs;
use std::io::Read;
use std::path::{Path, PathBuf};

use serde_json::Value;

use super::{Known, MAX_CHILDREN, MAX_CONFIG, MAX_INSTANCES, clean_name, is_dir_here};
use crate::loader::{LoaderKind, valid_version};

/// The CurseForge app's instance file lists every mod with its description.
const MAX_CURSEFORGE: u64 = 16 * 1024 * 1024;
/// A version file of TLauncher (its libraries) or the official launcher.
const MAX_VERSION_FILE: u64 = 4 * 1024 * 1024;
/// Libraries of a version file looked at.
const MAX_LIBRARIES: usize = 2000;

/// An instance of another launcher: its game folder and what it says it is.
#[derive(Debug, Clone)]
pub(super) struct Instance {
    pub dir: PathBuf,
    pub known: Known,
}

/// What kind of folder holds the instances looked at.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Holder {
    Any,
    /// The Modrinth app's `profiles`.
    Modrinth,
    /// A `versions` folder of TLauncher (`true`) or the official launcher.
    Versions(bool),
}

/// A JSON file of at most `max` bytes, never through a link.
pub(super) fn json(path: &Path, max: u64) -> Option<Value> {
    let meta = fs::symlink_metadata(path).ok()?;
    if !meta.is_file() || meta.len() > max {
        return None;
    }
    let mut text = String::new();
    fs::File::open(path)
        .ok()?
        .take(max)
        .read_to_string(&mut text)
        .ok()?;
    serde_json::from_str(&text).ok()
}

pub(super) fn file_here(path: &Path) -> bool {
    fs::symlink_metadata(path).is_ok_and(|m| m.is_file())
}

pub(super) fn text<'a>(value: &'a Value, key: &str) -> &'a str {
    value.get(key).and_then(Value::as_str).unwrap_or_default()
}

/// A version as a launcher's file names it, when it is one.
pub(super) fn version(value: &Value) -> Option<String> {
    value
        .as_str()
        .map(str::trim)
        .filter(|v| valid_version(v))
        .map(str::to_owned)
}

/// A loader by the name a launcher's file gives it.
pub(super) fn kind(name: &str) -> Option<LoaderKind> {
    match name
        .trim()
        .to_ascii_lowercase()
        .replace(['-', '_', ' '], "")
        .as_str()
    {
        "fabric" => Some(LoaderKind::Fabric),
        "legacyfabric" => Some(LoaderKind::LegacyFabric),
        "quilt" => Some(LoaderKind::Quilt),
        "forge" => Some(LoaderKind::Forge),
        "neoforge" => Some(LoaderKind::NeoForge),
        "cleanroom" => Some(LoaderKind::Cleanroom),
        "lwjgl3ify" => Some(LoaderKind::Lwjgl3ify),
        "ornithe" => Some(LoaderKind::Ornithe),
        "ornithequilt" => Some(LoaderKind::OrnitheQuilt),
        "babric" => Some(LoaderKind::Babric),
        "modloader" => Some(LoaderKind::ModLoader),
        _ => None,
    }
}

/// The folder's own name, for an instance its file does not name.
pub(super) fn folder_name(dir: &Path) -> String {
    dir.file_name()
        .and_then(|n| n.to_str())
        .map(clean_name)
        .unwrap_or_default()
}

/// A name for a build that has none: its loader and game version.
pub(super) fn built_name(game: Option<&str>, loader: Option<LoaderKind>) -> String {
    let loader = loader.map(|l| match l {
        LoaderKind::Fabric => "Fabric",
        LoaderKind::LegacyFabric => "Legacy Fabric",
        LoaderKind::Quilt => "Quilt",
        LoaderKind::Forge => "Forge",
        LoaderKind::NeoForge => "NeoForge",
        LoaderKind::Cleanroom => "Cleanroom",
        LoaderKind::Ornithe => "Ornithe",
        LoaderKind::OrnitheQuilt => "Ornithe Quilt",
        LoaderKind::Babric => "Babric",
        LoaderKind::ModLoader => "ModLoader",
        _ => "",
    });
    let parts: Vec<&str> = [loader.unwrap_or_default(), game.unwrap_or_default()]
        .into_iter()
        .filter(|p| !p.is_empty())
        .collect();
    if parts.is_empty() {
        "Minecraft".to_owned()
    } else {
        parts.join(" ")
    }
}

/// Whether a folder holds game content: mods, worlds, packs or settings.
pub(super) fn has_content(dir: &Path) -> bool {
    super::super::pack::ROOTS
        .iter()
        .any(|root| is_dir_here(&dir.join(root)))
}

pub(super) fn known(
    format: &'static str,
    name: String,
    fallback: &Path,
    game: Option<String>,
    loader: Option<LoaderKind>,
    hint: Option<String>,
) -> Known {
    let name = if name.is_empty() {
        folder_name(fallback)
    } else {
        name
    };
    // A folder name that is not text (an old Windows code page read
    // elsewhere) keeps the build under its version and loader.
    let name = if name.is_empty() {
        built_name(game.as_deref(), loader)
    } else {
        name
    };
    Known {
        format,
        guess: game.is_none(),
        name,
        preset: None,
        game,
        loader,
        hint: loader.and(hint),
        curseforge: Vec::new(),
        mods_from: None,
    }
}

/// The CurseForge app's `minecraftinstance.json`.
fn curseforge(dir: &Path) -> Option<Instance> {
    let value = json(&dir.join("minecraftinstance.json"), MAX_CURSEFORGE)?;
    let base = &value["baseModLoader"];
    // Its name says the loader and its version: `forge-47.2.0`,
    // `fabric-0.16.9-1.21.1`, `neoforge-21.1.77`.
    let named = text(base, "name");
    let mut parts = named.splitn(3, '-');
    let named_kind = parts.next().and_then(kind);
    let named_version = parts.next().filter(|v| valid_version(v)).map(str::to_owned);
    let loader = match base["type"].as_u64() {
        Some(1) => Some(LoaderKind::Forge),
        Some(4) => Some(LoaderKind::Fabric),
        Some(5) => Some(LoaderKind::Quilt),
        Some(6) => Some(LoaderKind::NeoForge),
        _ => named_kind,
    };
    let game = version(&value["gameVersion"]).or_else(|| version(&base["minecraftVersion"]));
    let hint = version(&base["forgeVersion"]).or(named_version);
    let mut known = known(
        "curseforge",
        clean_name(text(&value, "name")),
        dir,
        game,
        loader,
        hint,
    );
    known.curseforge = addons(&value);
    Some(Instance {
        dir: dir.to_path_buf(),
        known,
    })
}

/// The CurseForge project of each mod the CurseForge app's file lists
/// (`installedAddons`: `addonID` and `installedFile.fileName`), for the
/// catalog to look for. Only a plain file name and a number are
/// taken; the rest of the file (descriptions, addresses) is not read.
fn addons(value: &Value) -> Vec<(String, u64)> {
    value["installedAddons"]
        .as_array()
        .into_iter()
        .flatten()
        .filter_map(|addon| {
            let number = addon["addonID"]
                .as_u64()
                .filter(|n| (1..=100_000_000).contains(n))?;
            let name = addon["installedFile"]["fileName"].as_str()?;
            let plain = (1..=255).contains(&name.len())
                && !name.starts_with('.')
                && !name.contains(['/', '\\'])
                && !name.chars().any(char::is_control);
            plain.then(|| (name.to_owned(), number))
        })
        .take(super::report::MAX_NUMBERS)
        .collect()
}

/// ATLauncher's `instance.json`, or GDLauncher Carbon's.
fn instance_json(dir: &Path) -> Option<Instance> {
    let value = json(&dir.join("instance.json"), MAX_CONFIG)?;
    if let Some(launcher) = value.get("launcher").filter(|l| l.is_object()) {
        let loader = &launcher["loaderVersion"];
        let game = version(&value["id"])
            .or_else(|| version(&value["minecraftVersion"]))
            .or_else(|| version(&launcher["minecraftVersion"]));
        return Some(Instance {
            dir: dir.to_path_buf(),
            known: known(
                "atlauncher",
                clean_name(text(launcher, "name")),
                dir,
                game,
                kind(text(loader, "type")),
                version(&loader["version"]),
            ),
        });
    }
    let standard = &value["game_configuration"]["version"]["Standard"];
    if !standard.is_object() {
        return None;
    }
    let modloader = &standard["modloaders"][0];
    let loader = kind(text(modloader, "type_")).or_else(|| kind(text(modloader, "type")));
    // Carbon keeps the game in `instance/`.
    let game_dir = dir.join("instance");
    let game_dir = if is_dir_here(&game_dir) {
        game_dir
    } else {
        dir.to_path_buf()
    };
    Some(Instance {
        dir: game_dir,
        known: known(
            "gdlauncher",
            clean_name(text(&value, "name")),
            dir,
            version(&standard["release"]),
            loader,
            version(&modloader["version"]),
        ),
    })
}

/// The first GDLauncher's `config.json`.
fn gdlauncher(dir: &Path) -> Option<Instance> {
    let value = json(&dir.join("config.json"), MAX_CONFIG)?;
    let loader = value
        .get("loader")
        .filter(|l| l["mcVersion"].is_string() && l["loaderType"].is_string())?;
    Some(Instance {
        dir: dir.to_path_buf(),
        known: known(
            "gdlauncher",
            clean_name(text(&value, "name")),
            dir,
            version(&loader["mcVersion"]),
            kind(text(loader, "loaderType")),
            version(&loader["loaderVersion"]),
        ),
    })
}

/// A profile of the Modrinth app: the older app's `profile.json`, else the
/// folder with its version guessed from the mods.
fn modrinth(dir: &Path, holder: Holder) -> Option<Instance> {
    if let Some(value) = json(&dir.join("profile.json"), MAX_CONFIG) {
        let meta = &value["metadata"];
        if meta.is_object() {
            return Some(Instance {
                dir: dir.to_path_buf(),
                known: known(
                    "modrinth",
                    clean_name(text(meta, "name")),
                    dir,
                    version(&meta["game_version"]),
                    kind(text(meta, "loader")),
                    version(&meta["loader_version"]["id"]),
                ),
            });
        }
    }
    (holder == Holder::Modrinth && has_content(dir)).then(|| Instance {
        dir: dir.to_path_buf(),
        known: known("modrinth", String::new(), dir, None, None, None),
    })
}

/// What a version file says: the game, the loader and its version, from its
/// id, `inheritsFrom` and libraries.
pub(in crate::mods) fn version_file(
    value: &Value,
    id: &str,
) -> (Option<String>, Option<LoaderKind>, Option<String>) {
    let own_id = value["id"]
        .as_str()
        .filter(|v| valid_version(v))
        .unwrap_or(id);
    let inherits = value["inheritsFrom"].as_str();
    let (game, mut loader, mut hint) = super::profile_version(own_id, inherits);
    // A build's own name (`Pack`) is no game version: those start with a digit.
    let mut game = game.filter(|g| g.starts_with(|c: char| c.is_ascii_digit()));
    let mut found: Option<(LoaderKind, String)> = None;
    for library in value["libraries"]
        .as_array()
        .into_iter()
        .flatten()
        .take(MAX_LIBRARIES)
    {
        let mut parts = text(library, "name").split(':');
        let (Some(group), Some(artifact), Some(v)) = (parts.next(), parts.next(), parts.next())
        else {
            continue;
        };
        let kind = match (group, artifact) {
            ("org.quiltmc", "quilt-loader") => LoaderKind::Quilt,
            ("net.fabricmc", "fabric-loader") => LoaderKind::Fabric,
            ("net.neoforged", "neoforge" | "forge") => LoaderKind::NeoForge,
            ("net.minecraftforge", "forge" | "fmlloader") => LoaderKind::Forge,
            // Cleanroom's whole profile inherits from nothing.
            ("com.cleanroommc", "cleanroom") => LoaderKind::Cleanroom,
            // So does lwjgl3ify's, which also names Forge 1.7.10.
            ("com.github.GTNewHorizons", "lwjgl3ify") => LoaderKind::Lwjgl3ify,
            _ => continue,
        };
        if !valid_version(v) {
            continue;
        }
        // Quilt runs Fabric's mods; a version with both is Quilt's, and one with
        // Forge and lwjgl3ify is lwjgl3ify's.
        if found
            .as_ref()
            .is_none_or(|(k, _)| !matches!(k, LoaderKind::Quilt | LoaderKind::Lwjgl3ify))
        {
            found = Some((kind, v.to_owned()));
        }
    }
    if let Some((kind, v)) = found {
        // Forge's `1.20.1-47.2.0` and legacy NeoForge's `1.20.1-47.1.106` name the game;
        // modern NeoForge (`21.1.77`, `26.1.2.122`) encodes it in the version prefix.
        if game.is_none() && kind == LoaderKind::Forge {
            game = v
                .split_once('-')
                .map(|(g, _)| g)
                .filter(|g| valid_version(g))
                .map(str::to_owned);
        }
        if game.is_none() && kind == LoaderKind::NeoForge {
            game = crate::loader::meta::neoforge_game(&v).or_else(|| {
                (v.starts_with("47.1.")
                    || v.starts_with(&format!("{}-", crate::loader::meta::NEOFORGE_LEGACY_GAME)))
                .then(|| crate::loader::meta::NEOFORGE_LEGACY_GAME.to_owned())
            });
        }
        if kind == LoaderKind::Cleanroom {
            game = Some(crate::loader::meta::CLEANROOM_GAME.to_owned());
        }
        if kind == LoaderKind::Lwjgl3ify {
            game = Some(crate::loader::lwjgl3ify::GAME.to_owned());
        }
        loader = Some(kind);
        hint = Some(v);
    }
    let game = game.or_else(|| inherits.and_then(|i| valid_version(i).then(|| i.to_owned())));
    (game, loader, hint)
}

/// A build with a folder of its own in a `versions` folder: `<id>/<id>.json`
/// and game content beside it.
fn version_dir(dir: &Path, tlauncher: bool) -> Option<Instance> {
    let id = dir.file_name()?.to_str()?;
    if !super::plain_id(id) || !has_content(dir) {
        return None;
    }
    let value = json(&dir.join(format!("{id}.json")), MAX_VERSION_FILE)?;
    let (game, loader, hint) = version_file(&value, id);
    Some(Instance {
        dir: dir.to_path_buf(),
        known: known(
            if tlauncher { "tlauncher" } else { "minecraft" },
            clean_name(id),
            dir,
            game,
            loader,
            hint,
        ),
    })
}

/// One instance folder, of whichever launcher wrote it.
fn instance(dir: &Path, holder: Holder) -> Option<Instance> {
    if !is_dir_here(dir) {
        return None;
    }
    if let Holder::Versions(tlauncher) = holder {
        return version_dir(dir, tlauncher);
    }
    curseforge(dir)
        .or_else(|| instance_json(dir))
        .or_else(|| gdlauncher(dir))
        .or_else(|| modrinth(dir, holder))
}

/// Whether a game folder is TLauncher's.
pub(super) fn is_tlauncher(game: &Path) -> bool {
    file_here(&game.join("TlauncherProfiles.json"))
}

/// What kind of folder holds instances.
fn holder(folder: &Path) -> Holder {
    let name = folder
        .file_name()
        .and_then(|n| n.to_str())
        .unwrap_or_default();
    let parent = folder.parent().unwrap_or(folder);
    let parent_name = parent
        .file_name()
        .and_then(|n| n.to_str())
        .unwrap_or_default();
    match name {
        "profiles"
            if file_here(&parent.join("app.db"))
                || matches!(parent_name, "ModrinthApp" | "com.modrinth.theseus") =>
        {
            Holder::Modrinth
        }
        "versions" if is_tlauncher(parent) => Holder::Versions(true),
        "versions" if file_here(&parent.join("launcher_profiles.json")) => Holder::Versions(false),
        _ => Holder::Any,
    }
}

/// The instances of another launcher in a folder: the folder itself when it
/// is one, else those of its instances folder (or of the folder). `None`
/// when there are none; the second is how many more there were than are kept.
pub(super) fn instances(path: &Path) -> Option<(Vec<Instance>, usize)> {
    // The folder picked may be a link: the player chose it.
    if !fs::metadata(path).is_ok_and(|m| m.is_dir()) {
        return None;
    }
    let parent = path.parent().map_or(Holder::Any, holder);
    if let Some(one) = instance(path, parent) {
        return Some((vec![one], 0));
    }
    let folder = ["instances", "Instances", "profiles", "versions"]
        .iter()
        .map(|n| path.join(n))
        .find(|p| is_dir_here(p) && holder(p) != Holder::Versions(false))
        .unwrap_or_else(|| path.to_path_buf());
    let kind = holder(&folder);
    let mut found = children(&folder, kind);
    // TLauncher's own game folder is a build too, when it has mods.
    if kind == Holder::Versions(true) && is_dir_here(&path.join("mods")) {
        found.insert(
            0,
            Instance {
                dir: path.to_path_buf(),
                known: known("tlauncher", "TLauncher".to_owned(), path, None, None, None),
            },
        );
    }
    let more = found.len().saturating_sub(MAX_INSTANCES);
    found.truncate(MAX_INSTANCES);
    (!found.is_empty()).then_some((found, more))
}

/// The instances of one folder, by folder name, links left out.
fn children(folder: &Path, kind: Holder) -> Vec<Instance> {
    let Ok(read) = fs::read_dir(folder) else {
        return Vec::new();
    };
    let mut dirs: Vec<PathBuf> = read
        .flatten()
        .take(MAX_CHILDREN)
        .map(|e| e.path())
        // A game folder's own content folders are never instances.
        .filter(|p| {
            kind != Holder::Any
                || !p
                    .file_name()
                    .and_then(|n| n.to_str())
                    .is_some_and(|n| super::super::pack::ROOTS.contains(&n))
        })
        .filter(|p| is_dir_here(p))
        .collect();
    dirs.sort();
    dirs.iter().filter_map(|d| instance(d, kind)).collect()
}

/// The builds with folders of their own in the official launcher's (or
/// TLauncher's) `versions` folder.
pub(super) fn versions_of(game: &Path) -> Vec<Instance> {
    let folder = game.join("versions");
    if !is_dir_here(&folder) {
        return Vec::new();
    }
    children(&folder, Holder::Versions(is_tlauncher(game)))
}

/// TLauncher's game folder as its settings name it (`minecraft.gamedir=`).
pub(super) fn tlauncher_game(settings: &Path) -> Option<PathBuf> {
    let mut text = String::new();
    fs::File::open(settings.join("tlauncher-2.0.properties"))
        .and_then(|f| f.take(MAX_CONFIG).read_to_string(&mut text))
        .ok()
        .and_then(|_| {
            text.lines()
                .filter_map(|l| l.trim().strip_prefix("minecraft.gamedir="))
                // Java's properties escape `:` and `\`.
                .map(|v| v.trim().replace("\\:", ":").replace("\\\\", "\\"))
                .find(|v| !v.is_empty() && !v.chars().any(char::is_control))
        })
        .map(PathBuf::from)
        // Only a whole path: a relative one would be read against ours.
        .filter(|p| p.is_absolute())
}
