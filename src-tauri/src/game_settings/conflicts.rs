//! Key-binding conflicts of an installation: two actions or more on one key
//! with the same modifier, read from the installation's `options.txt`, where mods
//! write their keys at their first start. The launcher names each action and its
//! mod from the language files inside the mods' jars, lets the player change or
//! clear a key, and remembers pairs the player says do not get in each other's way
//! ("Not in the way").
//!
//! - Jars are only read, never run or unpacked: their `assets/*/lang/*.json` and
//!   `.lang` entries (at most 1 MB each), at most [`MAX_JARS`] jars and
//!   [`MAX_NAMES_PER_JAR`] names from each. Names are another's text: cut to 64
//!   characters, without control, direction or Minecraft formatting marks.
//! - Names are kept in `instances/<id>/key-names.json` by each jar's size and time,
//!   so a page does not read 300 jars every time.
//! - A key is written only through the shared game settings
//! ([`super::set_key`]): an action the core read itself, a key of a closed list.
//! - "Not in the way" lives in `instances/<id>/keys.json`, at most [`MAX_FINE`]
//!   entries; a damaged file reads as empty.
//!
//! Nothing of the keys, actions or mods is logged or sent.

use std::collections::{BTreeMap, BTreeSet, HashMap};
use std::fs;
use std::io::{self, Read};
use std::path::Path;

use serde::{Deserialize, Serialize};

use super::keys::CODES;
use super::options::{self, Form, Lines};
use crate::storage::paths::{DataRoot, InstanceId};

/// Jars read for names, at most.
pub const MAX_JARS: usize = 500;
/// A jar larger than this is not opened.
const MAX_JAR: u64 = 512 * 1024 * 1024;
/// A language file larger than this is not read.
pub const MAX_LANG: u64 = 1024 * 1024;
/// Names taken from one jar, at most.
pub const MAX_NAMES_PER_JAR: usize = 2000;
/// Shown names, in characters.
pub const MAX_NAME: usize = 64;
/// "Not in the way" entries kept, at most.
pub const MAX_FINE: usize = 200;
/// Bound actions read from one file, at most (the shared settings keep 2,048).
const MAX_BOUND: usize = 2048;
/// The largest names cache and `keys.json` read.
const MAX_CACHE_BYTES: u64 = 8 * 1024 * 1024;
const MAX_FINE_BYTES: u64 = 256 * 1024;

const NAMES_FILE: &str = "key-names.json";
const FINE_FILE: &str = "keys.json";

/// No key: what "Clear" writes.
pub const NO_KEY: &str = "key.keyboard.unknown";
/// Forge's modifiers, as `options.txt` writes them after the key.
pub const MODIFIERS: [&str; 3] = ["CONTROL", "SHIFT", "ALT"];

/// The game's own actions: named by the launcher's catalog, owner Minecraft.
const VANILLA: &[&str] = &[
    "key.attack",
    "key.use",
    "key.forward",
    "key.left",
    "key.back",
    "key.right",
    "key.jump",
    "key.sneak",
    "key.sprint",
    "key.drop",
    "key.inventory",
    "key.chat",
    "key.playerlist",
    "key.pickItem",
    "key.command",
    "key.socialInteractions",
    "key.screenshot",
    "key.togglePerspective",
    "key.smoothCamera",
    "key.fullscreen",
    "key.spectatorOutlines",
    "key.spectatorHotbar",
    "key.swapOffhand",
    "key.saveToolbarActivator",
    "key.loadToolbarActivator",
    "key.advancements",
    "key.quickActions",
    "key.toggleGui",
    "key.toggleSpectatorShaderEffects",
    "key.hotbar.1",
    "key.hotbar.2",
    "key.hotbar.3",
    "key.hotbar.4",
    "key.hotbar.5",
    "key.hotbar.6",
    "key.hotbar.7",
    "key.hotbar.8",
    "key.hotbar.9",
    "key.streamStartStop",
    "key.streamPauseUnpause",
    "key.streamCommercial",
    "key.streamToggleMic",
];

/// Whether an action is the game's own.
pub fn vanilla(id: &str) -> bool {
    VANILLA.contains(&id) || id.starts_with("key.debug.")
}

/// The keys the window may write: the game's key names and the mouse buttons.
pub fn writable_key(name: &str) -> bool {
    if name == NO_KEY {
        return true;
    }
    if let Some(button) = name.strip_prefix("key.mouse.") {
        return matches!(
            button,
            "left" | "right" | "middle" | "4" | "5" | "6" | "7" | "8"
        );
    }
    CODES.iter().any(|(_, n)| *n == name)
}

/// One action bound to a key in `options.txt`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Bound {
    /// The action, as the game names it: `key.jei.showRecipe`.
    pub id: String,
    /// The 1.13 key name: `key.keyboard.r`.
    pub key: String,
    /// Forge's modifier, when there is one.
    pub modifier: Option<String>,
}

/// The actions bound to a key, with the form the file is written in. Actions
/// without a key, and the game's debug keys (pressed with F3), are left out.
pub fn bound(text: &str, modifiers: bool) -> (Vec<Bound>, Form) {
    let lines = Lines::parse(text);
    let form = Form {
        data: lines.data_version(),
        modifiers,
    };
    let values = super::values_of(&lines, modifiers);
    let mut out = Vec::new();
    for (option, value) in values {
        let Some(id) = option.strip_prefix("key_") else {
            continue;
        };
        if id.starts_with("key.debug.") {
            continue;
        }
        let (key, modifier) = match value.split_once(':') {
            Some((key, modifier)) => (key.to_owned(), Some(modifier.to_owned())),
            None => (value.clone(), None),
        };
        if key == NO_KEY {
            continue;
        }
        out.push(Bound {
            id: id.to_owned(),
            key,
            modifier,
        });
        if out.len() >= MAX_BOUND {
            break;
        }
    }
    (out, form)
}

/// An action as the window shows it.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Action {
    pub id: String,
    /// Its name in the game's language, from its mod's files.
    pub name: Option<String>,
    /// The mod's name; none for the game's own and for an action not found.
    pub owner: Option<String>,
    /// The game's own action, which the window names.
    pub vanilla: bool,
}

/// Actions on one key with one modifier.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Conflict {
    pub key: String,
    pub modifier: Option<String>,
    pub actions: Vec<Action>,
}

/// What `key_conflicts` answers.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct View {
    /// The installation's game runs: nothing can be changed now.
    pub running: bool,
    /// Forge, NeoForge and Cleanroom keep a modifier with a key.
    pub modifiers: bool,
    /// The file is of a version whose keys cannot be written (1.13's snapshots).
    pub locked: bool,
    pub conflicts: Vec<Conflict>,
    /// Conflicts the player marked "Not in the way".
    pub fine: usize,
}

/// The game's actions that work only in the world, never on a screen: Forge gives them
/// its in-game context, and nothing a screen does with the same key gets in their way.
const IN_WORLD: &[&str] = &[
    "key.forward",
    "key.left",
    "key.back",
    "key.right",
    "key.jump",
    "key.sneak",
    "key.sprint",
    "key.attack",
    "key.chat",
    "key.playerlist",
    "key.command",
    "key.togglePerspective",
    "key.smoothCamera",
];

/// Actions that work only on a screen such as the inventory, by the start of their ID:
/// every key of Just Enough Items. More come signed (`shared/mod-knowledge.json`).
const ON_SCREEN: &[&str] = &["key.jei."];

/// Whether an action works only on a screen.
fn on_screen(id: &str, more: &[String]) -> bool {
    ON_SCREEN.iter().any(|p| id.starts_with(p)) || more.iter().any(|p| id.starts_with(p.as_str()))
}

/// Whether two actions on one key get in each other's way: not two of the game's own (it
/// makes those itself), and not one on a screen with one in the world only (Just Enough
/// Items' bookmark on A beside walking left).
fn clash(a: &str, b: &str, more: &[String]) -> bool {
    let apart = |x: &str, y: &str| on_screen(x, more) && IN_WORLD.contains(&y);
    !(vanilla(a) && vanilla(b)) && !apart(a, b) && !apart(b, a)
}

/// A conflict: its key, modifier and the sorted set of its actions.
type Group = ((String, Option<String>), Vec<String>);

/// The conflicts of a file's bound actions, sorted by key: the actions on one key where
/// two of them [`clash`].
pub fn groups(bound: &[Bound]) -> Vec<Group> {
    groups_with(bound, &crate::signed_data::mod_knowledge::screen_keys())
}

/// [`groups`] with `more` screen-only action ID starts.
pub fn groups_with(bound: &[Bound], more: &[String]) -> Vec<Group> {
    let mut by_key: BTreeMap<(String, Option<String>), BTreeSet<String>> = BTreeMap::new();
    for one in bound {
        by_key
            .entry((one.key.clone(), one.modifier.clone()))
            .or_default()
            .insert(one.id.clone());
    }
    by_key
        .into_iter()
        .filter(|(_, ids)| {
            ids.iter()
                .enumerate()
                .any(|(i, a)| ids.iter().skip(i + 1).any(|b| clash(a, b, more)))
        })
        .map(|(key, ids)| (key, ids.into_iter().collect()))
        .collect()
}

/// What `keys.json` holds.
#[derive(Debug, Clone, Default, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
struct FineFile {
    #[serde(default)]
    fine: Vec<FineEntry>,
}

/// A conflict the player marked "Not in the way": it stays out of the count until
/// another action comes onto that key.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct FineEntry {
    pub key: String,
    #[serde(default)]
    pub modifier: Option<String>,
    pub actions: Vec<String>,
    /// The modpack's own `options.txt` put these actions on one key: its author meant
    /// it (RLCraft's Shift for sneaking and climbing), so the player is not asked.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub pack: bool,
}

fn fine_well_formed(entry: &FineEntry) -> bool {
    options::plain_value(&entry.key)
        && entry
            .modifier
            .as_deref()
            .is_none_or(|m| MODIFIERS.contains(&m))
        && (2..=64).contains(&entry.actions.len())
        && entry
            .actions
            .iter()
            .all(|a| options::plain_key(a) && a.len() <= 124)
}

/// The installation's "Not in the way" entries; a damaged file reads as none.
pub fn read_fine(root: &DataRoot, id: InstanceId) -> Vec<FineEntry> {
    let path = root.instance_dir(id).join(FINE_FILE);
    let Ok(text) = read_bounded(&path, MAX_FINE_BYTES) else {
        return Vec::new();
    };
    let Ok(file) = serde_json::from_str::<FineFile>(&text) else {
        return Vec::new();
    };
    file.fine
        .into_iter()
        .filter(fine_well_formed)
        .take(MAX_FINE)
        .collect()
}

/// Adds a "Not in the way" entry; the oldest go past [`MAX_FINE`].
pub fn add_fine(root: &DataRoot, id: InstanceId, entry: FineEntry) -> io::Result<()> {
    if !fine_well_formed(&entry) {
        return Err(io::Error::new(
            io::ErrorKind::InvalidInput,
            "not a conflict",
        ));
    }
    let mut fine = read_fine(root, id);
    fine.retain(|e| !(e.key == entry.key && e.modifier == entry.modifier));
    fine.push(entry);
    write_fine(root, id, fine)
}

fn write_fine(root: &DataRoot, id: InstanceId, mut fine: Vec<FineEntry>) -> io::Result<()> {
    while fine.len() > MAX_FINE {
        fine.remove(0);
    }
    let text = serde_json::to_vec(&FineFile { fine }).map_err(io::Error::other)?;
    crate::storage::atomic::write(&root.instance_dir(id).join(FINE_FILE), &text)
}

/// Takes the conflicts of the `options.txt` a modpack just put in as its author's: they
/// replace what an earlier version of the pack brought, and the player's own marks stay.
/// Read after the pack's files are in, before the game first writes the file.
pub fn take_pack_keys(root: &DataRoot, id: InstanceId, modifiers: bool) -> io::Result<()> {
    let text = super::read_options(&root.game_dir(id))?.unwrap_or_default();
    let (bound, _) = bound(&text, modifiers);
    let mut fine: Vec<FineEntry> = read_fine(root, id)
        .into_iter()
        .filter(|e| !e.pack)
        .collect();
    for ((key, modifier), actions) in groups(&bound) {
        let entry = FineEntry {
            key,
            modifier,
            actions,
            pack: true,
        };
        if !fine_well_formed(&entry) {
            continue;
        }
        // The pack's own come first, so the player's newest marks are kept longest.
        fine.retain(|e| !(e.key == entry.key && e.modifier == entry.modifier));
        fine.insert(0, entry);
    }
    write_fine(root, id, fine)
}

fn fine_of<'a>(fine: &'a [FineEntry], group: &Group) -> Option<&'a FineEntry> {
    let ((key, modifier), ids) = group;
    fine.iter()
        .find(|e| &e.key == key && &e.modifier == modifier && &e.actions == ids)
}

/// A file read whole when it is a plain file of at most `max` bytes, in UTF-8.
fn read_bounded(path: &Path, max: u64) -> io::Result<String> {
    let meta = fs::symlink_metadata(path)?;
    if !meta.is_file() || meta.len() > max {
        return Err(io::Error::other("not a plain file"));
    }
    let mut text = String::new();
    fs::File::open(path)?.take(max).read_to_string(&mut text)?;
    Ok(text)
}

/// Another's text fit to show: no control, direction or formatting marks (`§`
/// and the letter after it), spaces joined, at most [`MAX_NAME`] characters.
pub fn clean_name(raw: &str) -> String {
    let mut out = String::new();
    let mut chars = raw.chars();
    while let Some(c) = chars.next() {
        if c == '§' {
            chars.next();
            continue;
        }
        if c.is_control()
            || matches!(c, '\u{200b}'..='\u{200f}' | '\u{202a}'..='\u{202e}' | '\u{2066}'..='\u{2069}' | '\u{feff}')
        {
            out.push(' ');
            continue;
        }
        out.push(c);
    }
    out.split_whitespace()
        .collect::<Vec<_>>()
        .join(" ")
        .chars()
        .take(MAX_NAME)
        .collect()
}

/// The names cache of an installation.
#[derive(Debug, Clone, Default, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
struct NamesCache {
    #[serde(default)]
    lang: String,
    /// Which actions were looked for: a hash of their sorted IDs.
    #[serde(default)]
    wanted: String,
    #[serde(default)]
    jars: BTreeMap<String, JarNames>,
}

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
struct JarNames {
    size: u64,
    modified: i64,
    #[serde(default)]
    title: String,
    #[serde(default)]
    names: BTreeMap<String, String>,
}

/// The language the game shows, from `options.txt` (`en_us` without it).
pub fn game_language(text: &str) -> String {
    let lang = Lines::parse(text)
        .get("lang")
        .map(|l| l.trim_matches('"').to_ascii_lowercase())
        .unwrap_or_default();
    if !lang.is_empty()
        && lang.len() <= 16
        && lang.bytes().all(|b| b.is_ascii_lowercase() || b == b'_')
    {
        lang
    } else {
        "en_us".to_owned()
    }
}

fn wanted_hash(wanted: &BTreeSet<String>) -> String {
    use sha2::Digest as _;
    let mut hasher = sha2::Sha256::new();
    for id in wanted {
        hasher.update(id.as_bytes());
        hasher.update([0]);
    }
    hex::encode(&hasher.finalize()[..16])
}

/// A language file's entry name: `assets/<ns>/lang/<file>` for `lang` or `en_us`,
/// with the rank it is taken at (the game's language first).
fn lang_rank(entry: &str, lang: &str) -> Option<u8> {
    let rest = entry.strip_prefix("assets/")?;
    let (namespace, rest) = rest.split_once('/')?;
    let file = rest.strip_prefix("lang/")?;
    if namespace.is_empty() || file.contains('/') {
        return None;
    }
    let file = file.to_ascii_lowercase();
    let (stem, ext) = file.rsplit_once('.')?;
    if !matches!(ext, "json" | "lang") {
        return None;
    }
    if stem == lang {
        Some(0)
    } else if stem == "en_us" {
        Some(1)
    } else {
        None
    }
}

/// The wanted names one language file holds: JSON (1.13 and later) or `key=value`
/// lines (before).
pub fn names_in(text: &str, json: bool, wanted: &BTreeSet<String>) -> BTreeMap<String, String> {
    let mut out = BTreeMap::new();
    let mut take = |key: &str, value: &str| {
        if out.len() < MAX_NAMES_PER_JAR && wanted.contains(key) && !out.contains_key(key) {
            let name = clean_name(value);
            if !name.is_empty() {
                out.insert(key.to_owned(), name);
            }
        }
    };
    if json {
        if let Ok(serde_json::Value::Object(map)) = serde_json::from_str::<serde_json::Value>(text)
        {
            for (key, value) in &map {
                if let Some(value) = value.as_str() {
                    take(key, value);
                }
            }
        }
    } else {
        for line in text.lines() {
            let line = line.trim_start_matches('\u{feff}');
            if line.starts_with('#') {
                continue;
            }
            if let Some((key, value)) = line.split_once('=') {
                take(key.trim(), value);
            }
        }
    }
    out
}

/// The wanted names a jar's language files hold, the game's language first, and
/// the mod's title. None for a file that is not a jar. `name` is a jar of the game's
/// `mods/`, which the game in the sandbox may swap at any time: it is opened
/// once, without following a link or waiting on a pipe, and both reads use that handle.
fn read_jar(game: &Path, name: &str, lang: &str, wanted: &BTreeSet<String>) -> Option<JarNames> {
    use std::io::Seek as _;
    let file = crate::storage::plain::open(game, &Path::new("mods").join(name))
        .ok()
        .flatten()?;
    if file.metadata().ok()?.len() > MAX_JAR {
        return None;
    }
    let mut zip = zip::ZipArchive::new(io::BufReader::new(file)).ok()?;
    let mut entries: Vec<(u8, String)> = zip
        .file_names()
        .filter_map(|name| {
            let name = name.ok()?;
            lang_rank(&name, lang).map(|rank| (rank, name.into_owned()))
        })
        .collect();
    entries.sort();
    entries.truncate(64);
    let mut names = BTreeMap::new();
    for (_, entry) in entries {
        let Ok(found) = zip.by_name(&entry) else {
            continue;
        };
        if found.size() > MAX_LANG {
            continue;
        }
        let mut bytes = Vec::new();
        if found.take(MAX_LANG).read_to_end(&mut bytes).is_err() {
            continue;
        }
        let text = String::from_utf8_lossy(&bytes);
        for (key, name) in names_in(&text, entry.ends_with(".json"), wanted) {
            if names.len() >= MAX_NAMES_PER_JAR {
                break;
            }
            names.entry(key).or_insert(name);
        }
    }
    let mut file = zip.into_inner().into_inner();
    let title = file
        .rewind()
        .ok()
        .and_then(|()| crate::mods::import::report::jar_title(io::BufReader::new(file)))
        .unwrap_or_else(|| clean_name(name.strip_suffix(".jar").unwrap_or(name)));
    Some(JarNames {
        size: 0,
        modified: 0,
        title,
        names,
    })
}

/// The installation's jars that load: right in `mods`, `.jar`, plain files, by
/// name, at most [`MAX_JARS`]; none when `mods/` is not the game folder's own (a link
/// or junction a game in the sandbox left).
fn jars(game: &Path) -> Vec<(String, u64, i64)> {
    if !crate::sandbox::plain_way(game, Path::new("mods/x")) {
        return Vec::new();
    }
    let Ok(dir) = fs::read_dir(game.join("mods")) else {
        return Vec::new();
    };
    let mut out: Vec<(String, u64, i64)> = dir
        .filter_map(Result::ok)
        .filter_map(|entry| {
            let name = entry.file_name().into_string().ok()?;
            if !name.to_ascii_lowercase().ends_with(".jar") || name.starts_with('.') {
                return None;
            }
            let meta = fs::symlink_metadata(entry.path()).ok()?;
            if !meta.is_file() || meta.len() > MAX_JAR {
                return None;
            }
            let modified = meta
                .modified()
                .ok()
                .and_then(|t| t.duration_since(std::time::UNIX_EPOCH).ok())
                .map_or(0, |d| i64::try_from(d.as_millis()).unwrap_or(i64::MAX));
            Some((name, meta.len(), modified))
        })
        .collect();
    out.sort();
    out.truncate(MAX_JARS);
    out
}

/// Names and owners of `wanted` actions from the installation's jars, through
/// its cache: `id → (name, mod)`.
pub fn names(
    root: &DataRoot,
    id: InstanceId,
    lang: &str,
    wanted: &BTreeSet<String>,
) -> HashMap<String, (String, String)> {
    let game = root.game_dir(id);
    let cache_path = root.instance_dir(id).join(NAMES_FILE);
    let hash = wanted_hash(wanted);
    let mut cache = read_bounded(&cache_path, MAX_CACHE_BYTES)
        .ok()
        .and_then(|text| serde_json::from_str::<NamesCache>(&text).ok())
        .filter(|c| c.lang == lang && c.wanted == hash)
        .unwrap_or_default();
    let mut fresh = NamesCache {
        lang: lang.to_owned(),
        wanted: hash,
        jars: BTreeMap::new(),
    };
    let mut changed = false;
    for (name, size, modified) in jars(&game) {
        let kept = cache
            .jars
            .remove(&name)
            .filter(|j| j.size == size && j.modified == modified);
        let jar = match kept {
            Some(jar) => jar,
            None => {
                changed = true;
                let mut read = read_jar(&game, &name, lang, wanted).unwrap_or_default();
                read.size = size;
                read.modified = modified;
                read
            }
        };
        fresh.jars.insert(name, jar);
    }
    // Read anew, or a jar gone since.
    if (changed || !cache.jars.is_empty())
        && let Ok(text) = serde_json::to_vec(&fresh)
    {
        let _ = crate::storage::atomic::write(&cache_path, &text);
    }
    let mut out = HashMap::new();
    for jar in fresh.jars.values() {
        for (key, name) in &jar.names {
            out.entry(key.clone())
                .or_insert_with(|| (name.clone(), jar.title.clone()));
        }
    }
    out
}

/// The installation's conflicts for the window, each action named.
pub fn view(root: &DataRoot, id: InstanceId, modifiers: bool, running: bool) -> io::Result<View> {
    let Some(text) = super::read_options(&root.game_dir(id))? else {
        return Ok(View {
            running,
            modifiers,
            locked: false,
            conflicts: Vec::new(),
            fine: 0,
        });
    };
    let (bound, form) = bound(&text, modifiers);
    let all = groups(&bound);
    let fine = read_fine(root, id);
    let (shown, fine_count): (Vec<Group>, usize) = {
        let mut shown = Vec::new();
        let mut count = 0;
        for group in all {
            match fine_of(&fine, &group) {
                // The pack's author meant it: not the player's mark, not counted.
                Some(entry) if entry.pack => {}
                Some(_) => count += 1,
                None => shown.push(group),
            }
        }
        (shown, count)
    };
    let wanted: BTreeSet<String> = bound
        .iter()
        .filter(|b| !vanilla(&b.id))
        .map(|b| b.id.clone())
        .collect();
    let named = if shown.is_empty() {
        HashMap::new()
    } else {
        names(root, id, &game_language(&text), &wanted)
    };
    let conflicts = shown
        .into_iter()
        .map(|((key, modifier), ids)| Conflict {
            key,
            modifier,
            actions: ids.into_iter().map(|id| action(&id, &named)).collect(),
        })
        .collect();
    Ok(View {
        running,
        modifiers,
        locked: options::encode("key_key.attack", "key.mouse.left", form).is_none(),
        conflicts,
        fine: fine_count,
    })
}

fn action(id: &str, named: &HashMap<String, (String, String)>) -> Action {
    let own = vanilla(id);
    let found = (!own).then(|| named.get(id)).flatten();
    Action {
        id: id.to_owned(),
        name: found.map(|(name, _)| name.clone()),
        owner: found
            .map(|(_, owner)| owner.clone())
            .filter(|o| !o.is_empty()),
        vanilla: own,
    }
}

/// The other actions on `key` with `modifier`, named, for "B is taken".
pub fn taken(
    root: &DataRoot,
    id: InstanceId,
    text: &str,
    modifiers: bool,
    action_id: &str,
    key: &str,
    modifier: Option<&str>,
) -> Vec<Action> {
    let (bound, _) = bound(text, modifiers);
    let wanted: BTreeSet<String> = bound
        .iter()
        .filter(|b| !vanilla(&b.id))
        .map(|b| b.id.clone())
        .collect();
    let others: Vec<String> = bound
        .iter()
        .filter(|b| b.id != action_id && b.key == key && b.modifier.as_deref() == modifier)
        .map(|b| b.id.clone())
        .collect();
    if others.is_empty() {
        return Vec::new();
    }
    let named = if others.iter().all(|o| vanilla(o)) {
        HashMap::new()
    } else {
        names(root, id, &game_language(text), &wanted)
    };
    others.iter().map(|o| action(o, &named)).collect()
}

#[cfg(test)]
#[path = "conflicts_tests.rs"]
mod tests;
