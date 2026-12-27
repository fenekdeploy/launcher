//! Which saves hold blocks of a mod: asked before a mod is turned off
//! or removed, because the game drops the blocks of a missing mod the first
//! time it saves the world.
//!
//! A mod's IDs come from its jar (`fabric.mod.json`, `quilt.mod.json`,
//! `mods.toml`, `neoforge.mods.toml`, `mcmod.info`); a block named `create:…`
//! belongs to mod `create`. Worlds since 1.13 name their blocks in a palette
//! per chunk section, read here through the bounded region and NBT readers of
//! [`super::map`]. Older worlds number their blocks, and only Forge's list of
//! mods in `level.dat` tells.
//!
//! Everything read comes from files a game, a mod or a download wrote: jars
//! and their metadata are bounded, a world is read through at most
//! [`MAX_REGIONS`] region files, newest first, and the whole look stops at a
//! deadline. What a region file holds is kept by its length and time, so the
//! next look at an unchanged world is quick. A look cut short says so; it
//! never claims a world is clear.

use std::collections::{BTreeSet, HashMap};
use std::fs;
use std::io::Read;
use std::path::{Path, PathBuf};
use std::sync::{Arc, LazyLock, Mutex};
use std::time::{Duration, Instant, SystemTime};

use serde_json::Value;

use super::map::{Region, level, nbt};
use crate::backup::store::valid_world_name;
use crate::mods::content::mod_id;

/// How long one look at an installation's worlds may take.
pub const BUDGET: Duration = Duration::from_secs(4);
/// The worlds of an installation looked at, at most.
const MAX_WORLDS: usize = 200;
/// The region files of a world read, at most (newest first).
const MAX_REGIONS: usize = 4096;
/// The folders of dimensions a world can have, at most.
const MAX_DIMENSIONS: usize = 64;
/// The namespaces kept for one region file, at most.
const MAX_NAMESPACES: usize = 512;
/// Region files remembered, at most; past it the memory starts again.
const MAX_REMEMBERED: usize = 50_000;
/// A metadata file in a jar, at most.
const MAX_META: u64 = 256 * 1024;
/// The entries of a jar, at most.
const MAX_ENTRIES: usize = 100_000;
/// The IDs taken from one jar, at most.
const MAX_IDS: usize = 16;
/// The first data version with block names in palettes (17w47a, 1.13).
const NAMED_BLOCKS: i32 = 1451;

/// The worlds holding blocks of the mods asked about.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Found {
    /// By folder name, sorted.
    pub worlds: Vec<String>,
    /// False when the deadline or a bound cut the look short.
    pub complete: bool,
}

/// The mod IDs the jar at `relative` in `game_dir` declares; empty for a file
/// that is not a mod jar. Opened once, through no link and never waiting on a
/// pipe the game left.
pub fn jar_ids(game_dir: &Path, relative: &Path) -> BTreeSet<String> {
    let mut ids = BTreeSet::new();
    let Ok(Some(file)) = crate::storage::plain::open(game_dir, relative) else {
        return ids;
    };
    let Ok(mut zip) = zip::ZipArchive::new(file) else {
        return ids;
    };
    if zip.len() > MAX_ENTRIES {
        return ids;
    }
    let mut text = |name: &str| -> Option<String> {
        let entry = zip.by_name(name).ok()?;
        if entry.size() > MAX_META {
            return None;
        }
        let mut out = String::new();
        entry.take(MAX_META).read_to_string(&mut out).ok()?;
        Some(out)
    };
    let mut found: Vec<String> = Vec::new();
    if let Some(json) = text("fabric.mod.json") {
        let value: Value = serde_json::from_str(&json).unwrap_or(Value::Null);
        found.extend(value["id"].as_str().map(str::to_owned));
        found.extend(strings(&value["provides"]));
    }
    if let Some(json) = text("quilt.mod.json") {
        let value: Value = serde_json::from_str(&json).unwrap_or(Value::Null);
        let loader = &value["quilt_loader"];
        found.extend(loader["id"].as_str().map(str::to_owned));
        found.extend(strings(&loader["provides"]));
    }
    for name in ["META-INF/neoforge.mods.toml", "META-INF/mods.toml"] {
        if let Some(toml) = text(name) {
            found.extend(toml_ids(&toml));
        }
    }
    if let Some(json) = text("mcmod.info") {
        let value: Value = serde_json::from_str(&json).unwrap_or(Value::Null);
        let list = value.as_array().or_else(|| value["modList"].as_array());
        for item in list.into_iter().flatten() {
            found.extend(item["modid"].as_str().map(str::to_owned));
        }
    }
    for id in found {
        if ids.len() >= MAX_IDS {
            break;
        }
        // The game's own and the loaders' never name a mod's blocks.
        if mod_id(&id) && !matches!(id.as_str(), "minecraft" | "java") {
            ids.insert(id);
        }
    }
    ids
}

/// The strings of a JSON list, or the `id` of its objects (Quilt's form).
fn strings(value: &Value) -> Vec<String> {
    value
        .as_array()
        .into_iter()
        .flatten()
        .filter_map(|v| v.as_str().or_else(|| v["id"].as_str()))
        .take(MAX_IDS)
        .map(str::to_owned)
        .collect()
}

/// The `modId`s of the `[[mods]]` tables of a `mods.toml`; the ones under
/// `[[dependencies…]]` name other mods.
fn toml_ids(toml: &str) -> Vec<String> {
    let mut in_mods = false;
    let mut ids = Vec::new();
    for line in toml.lines() {
        let line: String = line.chars().filter(|c| !c.is_whitespace()).collect();
        if line.starts_with('[') {
            in_mods = line == "[[mods]]";
        } else if in_mods && let Some(value) = line.strip_prefix("modId=") {
            let value = value.split('#').next().unwrap_or_default();
            let id = value
                .strip_prefix('"')
                .and_then(|v| v.strip_suffix('"'))
                .or_else(|| value.strip_prefix('\'').and_then(|v| v.strip_suffix('\'')));
            ids.extend(id.map(str::to_owned));
        }
        if ids.len() >= MAX_IDS {
            break;
        }
    }
    ids
}

/// The worlds in `saves` holding blocks of any of `ids`, looked at until
/// `deadline`.
pub fn worlds_holding(saves: &Path, ids: &BTreeSet<String>, deadline: Instant) -> Found {
    let mut found = Found {
        worlds: Vec::new(),
        complete: true,
    };
    if ids.is_empty() {
        return found;
    }
    // Not through a link the game left in place of `saves`.
    if let Some(game) = saves.parent()
        && !crate::sandbox::plain_way(game, Path::new("saves/x"))
    {
        found.complete = false;
        return found;
    }
    let Ok(entries) = fs::read_dir(saves) else {
        return found;
    };
    let mut names: Vec<String> = entries
        .filter_map(Result::ok)
        .filter(|e| e.file_type().is_ok_and(|t| t.is_dir()))
        .filter_map(|e| e.file_name().to_str().map(str::to_owned))
        .filter(|n| valid_world_name(n))
        .collect();
    names.sort();
    if names.len() > MAX_WORLDS {
        names.truncate(MAX_WORLDS);
        found.complete = false;
    }
    for name in names {
        match world_holds(&saves.join(&name), ids, deadline) {
            Some(true) => found.worlds.push(name),
            Some(false) => {}
            None => found.complete = false,
        }
    }
    found
}

/// Whether the save in `dir` holds blocks of any of `ids`: none when the
/// look was cut short before it found any.
fn world_holds(dir: &Path, ids: &BTreeSet<String>, deadline: Instant) -> Option<bool> {
    if legacy(dir) {
        return Some(forge_list(dir).is_some_and(|listed| listed.iter().any(|m| ids.contains(m))));
    }
    let (regions, all) = regions(dir);
    let mut complete = all;
    for path in regions {
        if Instant::now() >= deadline {
            return None;
        }
        match namespaces(dir, &path, deadline) {
            Some(held) if held.iter().any(|n| ids.contains(n)) => return Some(true),
            Some(_) => {}
            None => complete = false,
        }
    }
    complete.then_some(false)
}

/// A save written before 1.13: its blocks are numbers.
fn legacy(dir: &Path) -> bool {
    match super::map::data_version(dir) {
        Some(Some(v)) => v < NAMED_BLOCKS,
        Some(None) => true,
        None => false,
    }
}

/// The mods Forge lists in `level.dat` (`FML.ModList[].ModId`), 1.7 to 1.12.
fn forge_list(dir: &Path) -> Option<Vec<String>> {
    let bytes = level(dir)?;
    let root = nbt::parse(&bytes, &["FML"])?;
    let list = root.get("FML")?.get("ModList")?.list()?;
    Some(
        list.iter()
            .filter_map(|m| m.get("ModId").and_then(nbt::Tag::text))
            .filter(|id| mod_id(id))
            .map(str::to_owned)
            .collect(),
    )
}

/// The region files of a save, newest first, and whether they are all there
/// (no bound cut the list).
fn regions(dir: &Path) -> (Vec<PathBuf>, bool) {
    let mut folders = vec![
        dir.join("region"),
        dir.join("DIM-1").join("region"),
        dir.join("DIM1").join("region"),
    ];
    let mut all = true;
    // Since 1.16 a mod's dimensions live in `dimensions/<ns>/<name>/`.
    let mut dimensions = Vec::new();
    for space in folders_in(&dir.join("dimensions")) {
        for name in folders_in(&space) {
            dimensions.push(name.join("region"));
        }
    }
    // Before that, as `DIM<n>/`.
    for folder in folders_in(dir) {
        let name = folder.file_name().and_then(|n| n.to_str()).unwrap_or("");
        if let Some(n) = name.strip_prefix("DIM")
            && n != "-1"
            && n != "1"
            && n.parse::<i32>().is_ok()
        {
            dimensions.push(folder.join("region"));
        }
    }
    if dimensions.len() > MAX_DIMENSIONS {
        dimensions.truncate(MAX_DIMENSIONS);
        all = false;
    }
    folders.extend(dimensions);
    let mut files: Vec<(SystemTime, PathBuf)> = Vec::new();
    for folder in folders {
        if !is_dir(&folder) {
            continue;
        }
        let Ok(entries) = fs::read_dir(&folder) else {
            all = false;
            continue;
        };
        for entry in entries.filter_map(Result::ok) {
            let Some(name) = entry.file_name().to_str().map(str::to_owned) else {
                continue;
            };
            if !region_name(&name) {
                continue;
            }
            // A region that is a link or would not be looked at is not read: not known
            // to hold nothing.
            let Ok(meta) = fs::symlink_metadata(entry.path()) else {
                all = false;
                continue;
            };
            if meta.is_file() {
                let at = meta.modified().unwrap_or(SystemTime::UNIX_EPOCH);
                files.push((at, entry.path()));
            } else {
                all = false;
            }
            if files.len() > MAX_REGIONS * 2 {
                break;
            }
        }
    }
    files.sort_by(|a, b| b.0.cmp(&a.0).then_with(|| a.1.cmp(&b.1)));
    if files.len() > MAX_REGIONS {
        files.truncate(MAX_REGIONS);
        all = false;
    }
    (files.into_iter().map(|(_, p)| p).collect(), all)
}

/// The folders in `dir`, links left out, at most [`MAX_DIMENSIONS`] and a few.
fn folders_in(dir: &Path) -> Vec<PathBuf> {
    if !is_dir(dir) {
        return Vec::new();
    }
    let Ok(entries) = fs::read_dir(dir) else {
        return Vec::new();
    };
    let mut out: Vec<PathBuf> = entries
        .filter_map(Result::ok)
        .map(|e| e.path())
        .filter(|p| is_dir(p))
        .take(MAX_DIMENSIONS + 8)
        .collect();
    out.sort();
    out
}

fn is_dir(path: &Path) -> bool {
    fs::symlink_metadata(path).is_ok_and(|m| m.is_dir())
}

/// `r.<x>.<z>.mca`.
fn region_name(name: &str) -> bool {
    let Some(inner) = name.strip_prefix("r.").and_then(|n| n.strip_suffix(".mca")) else {
        return false;
    };
    let mut parts = inner.split('.');
    matches!(
        (parts.next(), parts.next(), parts.next()),
        (Some(x), Some(z), None) if x.parse::<i32>().is_ok() && z.parse::<i32>().is_ok()
    )
}

type Remembered = HashMap<PathBuf, (u64, SystemTime, Arc<BTreeSet<String>>)>;

static REMEMBERED: LazyLock<Mutex<Remembered>> = LazyLock::new(|| Mutex::new(HashMap::new()));

fn remembered() -> std::sync::MutexGuard<'static, Remembered> {
    REMEMBERED
        .lock()
        .unwrap_or_else(std::sync::PoisonError::into_inner)
}

/// The namespaces other than the game's of the blocks in a region file; none
/// when the deadline came first or the file could not be read.
fn namespaces(dir: &Path, path: &Path, deadline: Instant) -> Option<Arc<BTreeSet<String>>> {
    let meta = fs::symlink_metadata(path).ok()?;
    let at = meta.modified().unwrap_or(SystemTime::UNIX_EPOCH);
    if let Some((len, time, held)) = remembered().get(path)
        && *len == meta.len()
        && *time == at
    {
        return Some(Arc::clone(held));
    }
    let mut held = BTreeSet::new();
    let relative = path.strip_prefix(dir).ok()?;
    let opened = Region::at(dir, relative);
    // A file too short for a header holds no chunk; a longer one, or anything but a
    // plain file, that would not open is not known to hold none.
    if opened.is_none() && (meta.len() >= 8192 || !meta.is_file()) {
        return None;
    }
    if let Some(mut region) = opened {
        'chunks: for z in 0..32 {
            for x in 0..32 {
                if Instant::now() >= deadline {
                    return None;
                }
                if let Some(bytes) = region.chunk(x, z) {
                    chunk_namespaces(&bytes, &mut held);
                }
                if held.len() >= MAX_NAMESPACES {
                    break 'chunks;
                }
            }
        }
    }
    let held = Arc::new(held);
    let mut memory = remembered();
    if memory.len() >= MAX_REMEMBERED {
        memory.clear();
    }
    memory.insert(path.to_path_buf(), (meta.len(), at, Arc::clone(&held)));
    Some(held)
}

/// Adds the namespaces of the block names in a chunk's palettes: since 1.18
/// `sections[].block_states.palette[].Name`, from 1.13
/// `Level.Sections[].Palette[].Name`.
pub(super) fn chunk_namespaces(bytes: &[u8], into: &mut BTreeSet<String>) {
    let Some(root) = nbt::parse(bytes, &["DataVersion", "sections", "Level"]) else {
        return;
    };
    let version = root.get("DataVersion").and_then(nbt::Tag::int).unwrap_or(0);
    if version != 0 && version < NAMED_BLOCKS {
        return;
    }
    let palettes: Vec<&nbt::Tag> = if let Some(sections) = root.get("sections") {
        sections
            .list()
            .unwrap_or_default()
            .iter()
            .filter_map(|s| s.get("block_states")?.get("palette"))
            .collect()
    } else if let Some(sections) = root.get("Level").and_then(|l| l.get("Sections")) {
        sections
            .list()
            .unwrap_or_default()
            .iter()
            .filter_map(|s| s.get("Palette"))
            .collect()
    } else {
        return;
    };
    for palette in palettes {
        for block in palette.list().unwrap_or_default() {
            if into.len() >= MAX_NAMESPACES {
                return;
            }
            let Some(name) = block.get("Name").and_then(nbt::Tag::text) else {
                continue;
            };
            if let Some((space, _)) = name.split_once(':')
                && space != "minecraft"
                && mod_id(space)
                && !into.contains(space)
            {
                into.insert(space.to_owned());
            }
        }
    }
}

#[cfg(test)]
#[path = "blocks_tests.rs"]
mod tests;
