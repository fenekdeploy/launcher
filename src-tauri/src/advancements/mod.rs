//! A world's advancements in the launcher: how many the player has
//! taken, which ones are next, and all of them by the game's tabs and one tab
//! per mod or datapack.
//!
//! What the game shows is described in its jar (`data/minecraft/advancement/`,
//! `advancements/` before 1.21, `assets/minecraft/advancements/` in 1.12), in
//! the jars of the mods and in the world's datapacks; titles are language keys
//! whose words are in the jar (`en_us`), in the game's assets the launcher
//! already has (other languages) and in each mod's `assets/<mod>/lang/`. What
//! the player took is in `saves/<world>/advancements/<uuid>.json`. Nothing is
//! asked of the network.
//!
//! The descriptions of a set of jars and datapacks are kept in memory for the
//! next look (by their paths, sizes and times); the player's file is read
//! every time. Secret advancements stay secret until taken: their title,
//! description and icon never leave the core.

pub mod chat;
pub mod icons;
pub mod nick;
pub mod parts;
pub mod sources;
pub mod text;

#[cfg(test)]
pub(crate) mod tests;

use std::collections::{BTreeMap, HashMap, HashSet};
use std::fs;
use std::io::Read;
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex, PoisonError};
use std::time::SystemTime;

use serde::Serialize;
use serde_json::Value;

use sources::{Definition, Described, Frame, Origin, Source};

/// The largest player file read (a long-played world's is under 100 KiB).
const MAX_PROGRESS: u64 = 4 * 1024 * 1024;
/// Advancements read from a player file, at most.
const MAX_PROGRESS_ENTRIES: usize = 20_000;
/// Mod jars looked at, at most.
const MAX_MODS: usize = 1_000;
/// Datapacks of a world looked at, at most.
const MAX_DATAPACKS: usize = 200;
/// Icons drawn, at most.
const MAX_ICONS: usize = 2_000;
/// Descriptions remembered (sets of jars and a language). The tests run at once and
/// share the memory: with four, one test's description could be pushed out by the
/// others between two of its own calls.
const REMEMBERED: usize = if cfg!(test) { 256 } else { 4 };
/// The largest asset index read.
const MAX_ASSET_INDEX: u64 = 32 * 1024 * 1024;
/// How many advancements "What's next" names.
pub const NEXT: usize = 3;

/// The game's own tabs, in its order.
const GAME_TABS: [&str; 5] = [
    "minecraft:story/root",
    "minecraft:nether/root",
    "minecraft:end/root",
    "minecraft:adventure/root",
    "minecraft:husbandry/root",
];

/// What the advancements of a world are read from.
#[derive(Debug, Clone)]
pub struct Inputs {
    pub game_jar: PathBuf,
    /// The game's asset index and the folder of its objects, for languages
    /// other than `en_us`.
    pub assets: Option<(PathBuf, PathBuf)>,
    pub mod_jars: Vec<PathBuf>,
    pub datapacks: Vec<PathBuf>,
    /// The launcher's language (BCP 47).
    pub language: String,
}

/// One advancement as the page shows it.
#[derive(Debug, Clone, Serialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct Item {
    pub id: String,
    /// None while it is secret.
    pub title: Option<String>,
    pub description: Option<String>,
    /// Its item's ID; the world's `icons` may have no picture of it.
    pub icon: Option<String>,
    pub frame: Frame,
    pub done: bool,
    /// Taken parts of one with many (`12 of 50`), when it has more than one.
    pub parts: Option<(usize, usize)>,
    /// The parts not taken yet of one with many, while it is not done and
    /// not secret.
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub left: Vec<Part>,
}

/// One part of an advancement with many: what it names, and its picture.
#[derive(Debug, Clone, Serialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct Part {
    pub name: String,
    /// An ID of the world's `icons`.
    pub icon: Option<String>,
}

/// A tab of the game's advancement screen.
#[derive(Debug, Clone, Serialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct Tab {
    pub id: String,
    pub title: String,
    pub icon: Option<String>,
    pub origin: Origin,
    pub done: usize,
    pub total: usize,
    pub items: Vec<Item>,
}

/// A world's advancements.
#[derive(Debug, Clone, Serialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct WorldAdvancements {
    pub done: usize,
    pub total: usize,
    pub tabs: Vec<Tab>,
    /// Up to [`NEXT`] advancements to take next, by ID.
    pub next: Vec<String>,
    /// Item ID to its icon as a `data:image/png` URL.
    pub icons: BTreeMap<String, String>,
    /// The player has a file in this world.
    pub played: bool,
    /// The nick (known to this launcher) whose advancements the world holds
    /// while the player has none there: the page offers to move them.
    pub other: Option<String>,
    /// The name the installation plays under, when this launcher knows it.
    pub player_name: Option<String>,
}

/// One advancement of the described set, in the game's order.
#[derive(Debug, Clone)]
struct Shown {
    id: String,
    parent: Option<String>,
    tab: usize,
    title: String,
    description: String,
    icon: Option<String>,
    frame: Frame,
    hidden: bool,
    requirements: Vec<Vec<String>>,
    /// Each group's part, for one with many; none where no language file
    /// names it.
    parts: Vec<Option<Part>>,
}

/// What a set of jars and datapacks describe, in one language.
#[derive(Debug)]
struct Catalog {
    shown: Vec<Shown>,
    /// Each tab's root (an index of `shown`) and origin.
    tabs: Vec<(usize, Origin)>,
    icons: BTreeMap<String, String>,
}

type Key = (Vec<(PathBuf, u64, Option<SystemTime>)>, String);

static REMEMBER: Mutex<Vec<(Key, Arc<Catalog>)>> = Mutex::new(Vec::new());

fn key_of(inputs: &Inputs) -> Key {
    let stamp = |path: &PathBuf| {
        let meta = fs::symlink_metadata(path).ok();
        (
            path.clone(),
            meta.as_ref().map_or(0, fs::Metadata::len),
            meta.and_then(|m| m.modified().ok()),
        )
    };
    let mut files: Vec<_> = std::iter::once(&inputs.game_jar)
        .chain(&inputs.mod_jars)
        .chain(&inputs.datapacks)
        .map(stamp)
        .collect();
    // A datapack folder changes inside; its `data` folder's time tells more.
    files.extend(
        inputs
            .datapacks
            .iter()
            .map(|p| p.join("data"))
            .filter(|p| p.is_dir())
            .map(|p| stamp(&p)),
    );
    (files, inputs.language.clone())
}

fn catalog(inputs: &Inputs) -> Option<Arc<Catalog>> {
    let key = key_of(inputs);
    {
        let remembered = REMEMBER.lock().unwrap_or_else(PoisonError::into_inner);
        if let Some((_, found)) = remembered.iter().find(|(k, _)| *k == key) {
            return Some(found.clone());
        }
    }
    let built = Arc::new(build(inputs)?);
    let mut remembered = REMEMBER.lock().unwrap_or_else(PoisonError::into_inner);
    remembered.retain(|(k, _)| *k != key);
    remembered.push((key, built.clone()));
    while remembered.len() > REMEMBERED {
        remembered.remove(0);
    }
    Some(built)
}

/// Reads the game's asset index for the languages it has and a language file.
fn asset_language(
    assets: &(PathBuf, PathBuf),
    language: &str,
    wanted: &HashSet<&str>,
    words: &mut HashMap<String, String>,
) {
    let (index, objects) = assets;
    let Some(bytes) = read_bounded(index, MAX_ASSET_INDEX) else {
        return;
    };
    let Ok(value) = serde_json::from_slice::<Value>(&bytes) else {
        return;
    };
    let Some(map) = value.get("objects").and_then(Value::as_object) else {
        return;
    };
    let known: Vec<String> = map
        .keys()
        .filter_map(|k| k.strip_prefix("minecraft/lang/"))
        .filter_map(|k| k.strip_suffix(".json").or_else(|| k.strip_suffix(".lang")))
        .map(str::to_owned)
        .collect();
    let Some(code) = text::game_language(language, &known) else {
        return;
    };
    if code == "en_us" {
        return;
    }
    for (ext, json) in [("json", true), ("lang", false)] {
        let Some(hash) = map
            .get(&format!("minecraft/lang/{code}.{ext}"))
            .and_then(|o| o.get("hash"))
            .and_then(Value::as_str)
            .filter(|h| h.len() == 40 && h.bytes().all(|b| b.is_ascii_hexdigit()))
        else {
            continue;
        };
        let path = objects.join(&hash[..2]).join(hash);
        if let Some(bytes) = read_bounded(&path, sources::MAX_LANGUAGE) {
            text::read_language(&bytes, json, wanted, words, true);
        }
    }
}

/// The game's name of the launcher's language, from the asset index.
fn language_code(inputs: &Inputs) -> String {
    let known: Vec<String> = inputs
        .assets
        .as_ref()
        .and_then(|(index, _)| read_bounded(index, MAX_ASSET_INDEX))
        .and_then(|b| serde_json::from_slice::<Value>(&b).ok())
        .and_then(|v| {
            v.get("objects").and_then(Value::as_object).map(|m| {
                m.keys()
                    .filter_map(|k| k.strip_prefix("minecraft/lang/"))
                    .filter_map(|k| k.split('.').next())
                    .map(str::to_owned)
                    .collect()
            })
        })
        .unwrap_or_default();
    text::game_language(&inputs.language, &known).unwrap_or_else(|| "en_us".to_owned())
}

fn build(inputs: &Inputs) -> Option<Catalog> {
    let mut game = Source::open(&inputs.game_jar)?;
    let mut described = Described::default();
    described.take(&mut game, Origin::Game);
    let mut mods: Vec<Source> = inputs
        .mod_jars
        .iter()
        .take(MAX_MODS)
        .filter_map(|p| Source::open(p))
        .collect();
    for source in &mut mods {
        described.take(source, Origin::Mod);
    }
    for path in inputs.datapacks.iter().take(MAX_DATAPACKS) {
        if let Some(mut source) = Source::open(path) {
            described.take(&mut source, Origin::Datapack);
        }
    }
    if described.definitions.is_empty() {
        return None;
    }
    let code = language_code(inputs);
    let keys = described.keys();
    let mut words: HashMap<String, String> = HashMap::new();
    if let Some(assets) = &inputs.assets {
        asset_language(assets, &inputs.language, &keys, &mut words);
    }
    sources::jar_words(
        &mut game,
        &["minecraft".to_owned()],
        "en_us",
        &keys,
        &mut words,
    );
    for source in &mut mods {
        let namespaces = sources::namespaces(source);
        sources::jar_words(source, &namespaces, &code, &keys, &mut words);
    }
    let (shown, tabs) = order(&described.definitions, &described.silent, &words);
    let icons = draw_icons(&shown, &mut game, &mut mods);
    Some(Catalog { shown, tabs, icons })
}

/// The advancements in the game's order: tab by tab, each tree from its root,
/// children by ID. One whose parent no source has starts a tab of its own;
/// one under an advancement without `display` is not shown, as in the game.
fn order(
    definitions: &BTreeMap<String, Definition>,
    silent: &HashSet<String>,
    words: &HashMap<String, String>,
) -> (Vec<Shown>, Vec<(usize, Origin)>) {
    let mut children: HashMap<&str, Vec<&Definition>> = HashMap::new();
    let mut roots: Vec<&Definition> = Vec::new();
    for d in definitions.values() {
        match d
            .parent
            .as_deref()
            .filter(|p| definitions.contains_key(*p) && *p != d.id)
        {
            Some(parent) => children.entry(parent).or_default().push(d),
            None if d.parent.as_ref().is_some_and(|p| silent.contains(p)) => {}
            None => roots.push(d),
        }
    }
    let rank = |d: &Definition| -> (usize, Origin, String) {
        let game = GAME_TABS
            .iter()
            .position(|t| *t == d.id)
            .unwrap_or(GAME_TABS.len());
        (game, d.origin, d.title.resolve(words).to_lowercase())
    };
    roots.sort_by_cached_key(|d| rank(d));
    let mut shown = Vec::new();
    let mut tabs = Vec::new();
    let mut seen: HashSet<&str> = HashSet::new();
    for root in roots {
        let tab = tabs.len();
        tabs.push((shown.len(), root.origin));
        let mut stack = vec![root];
        while let Some(d) = stack.pop() {
            if !seen.insert(&d.id) {
                continue;
            }
            // A tab's root has no parent shown.
            let is_root = std::ptr::eq(d, root);
            shown.push(Shown {
                id: d.id.clone(),
                parent: d.parent.clone().filter(|_| !is_root),
                tab,
                // A key no file has reads as the advancement's name, not as
                // `advancements.mod.x.title`.
                title: if d.title.missing(words) {
                    text::from_id(&d.id)
                } else {
                    d.title.resolve(words)
                },
                description: if d.description.missing(words) {
                    String::new()
                } else {
                    d.description.resolve(words)
                },
                icon: d.icon.clone(),
                frame: d.frame,
                hidden: d.hidden,
                requirements: d.requirements.clone(),
                parts: part_names(d, words),
            });
            if let Some(list) = children.get(d.id.as_str()) {
                // Reversed onto the stack, so the first by ID comes first.
                stack.extend(list.iter().rev());
            }
        }
    }
    (shown, tabs)
}

/// The names of an advancement's parts: what each group's criterion is
/// about, in the language files' words. A part they do not name is none: a
/// criterion's own name (`has_sherd`) is not for players, and a list half in
/// `en_us` reads worse than the count alone.
fn part_names(d: &Definition, words: &HashMap<String, String>) -> Vec<Option<Part>> {
    d.subjects
        .iter()
        .map(|subject| {
            let s = subject.as_ref()?;
            let name = s
                .keys
                .iter()
                .find_map(|k| words.get(k))
                .map(|w| text::clean(w))
                .filter(|w| !w.is_empty())?;
            Some(Part {
                name,
                icon: s.item().map(str::to_owned),
            })
        })
        .collect()
}

/// Icons of the shown items: the item's texture from the jar of its
/// namespace (the game's for `minecraft:`), first frame only.
fn draw_icons(shown: &[Shown], game: &mut Source, mods: &mut [Source]) -> BTreeMap<String, String> {
    let items = shown.iter().flat_map(|s| {
        s.icon
            .as_deref()
            .into_iter()
            .chain(s.parts.iter().flatten().filter_map(|p| p.icon.as_deref()))
    });
    draw_items(items, game, mods)
}

/// Icons of `items`, as the game draws them in a slot; at most
/// [`MAX_ICONS`].
fn draw_items<'a>(
    items: impl Iterator<Item = &'a str>,
    game: &mut Source,
    mods: &mut [Source],
) -> BTreeMap<String, String> {
    each_item(items, game, mods, self::icons::draw)
}

/// What `make` gives for each of `items` (at most [`MAX_ICONS`]), reading a
/// mod's files from its own jar and the game's from the game's; a datapack
/// has no textures.
fn each_item<'a, T>(
    items: impl Iterator<Item = &'a str>,
    game: &mut Source,
    mods: &mut [Source],
    make: impl Fn(&str, &mut self::icons::Read<'_>) -> Option<T>,
) -> BTreeMap<String, T> {
    // The namespaces each mod jar has assets of, read once.
    let spaces: Vec<HashSet<String>> = mods
        .iter()
        .map(|m| {
            m.names_under(&["assets/"])
                .iter()
                .filter_map(|n| n.split('/').nth(1).map(str::to_owned))
                .collect()
        })
        .collect();
    let mut read = |namespace: &str, name: &str, most: u64| -> Option<Vec<u8>> {
        if namespace == "minecraft" {
            return game.read(name, most);
        }
        mods.iter_mut()
            .zip(&spaces)
            .filter(|(_, has)| has.contains(namespace))
            .find_map(|(m, _)| m.read(name, most))
    };
    let mut made = BTreeMap::new();
    let mut tried: HashSet<&str> = HashSet::new();
    for item in items {
        if made.len() >= MAX_ICONS || !tried.insert(item) {
            continue;
        }
        if let Some(one) = make(item, &mut read) {
            made.insert(item.to_owned(), one);
        }
    }
    made
}

/// The side and top faces of each plain block of `items` (`namespace:path`
/// ids) in the inputs' game and mod jars, for the small cube a trophy of it
/// is; other items are left out.
pub fn block_faces(inputs: &Inputs, items: &[String]) -> BTreeMap<String, [String; 2]> {
    let Some(mut game) = Source::open(&inputs.game_jar) else {
        return BTreeMap::new();
    };
    let mut mods: Vec<Source> = inputs
        .mod_jars
        .iter()
        .take(MAX_MODS)
        .filter_map(|p| Source::open(p))
        .collect();
    each_item(
        items.iter().map(String::as_str),
        &mut game,
        &mut mods,
        self::icons::faces,
    )
}

/// Items as an installation shows them, for another reader of its files
/// (FTB Quests): each item's name in the inputs' language (`en_us`
/// where a mod has none), and its icon.
#[derive(Debug, Clone, Default)]
pub struct ItemLooks {
    pub names: HashMap<String, String>,
    pub icons: BTreeMap<String, String>,
}

/// The names and icons of `items` (`namespace:path` ids) from the inputs'
/// game and mod jars.
pub fn item_looks(inputs: &Inputs, items: &[String]) -> ItemLooks {
    let Some(mut game) = Source::open(&inputs.game_jar) else {
        return ItemLooks::default();
    };
    let mut mods: Vec<Source> = inputs
        .mod_jars
        .iter()
        .take(MAX_MODS)
        .filter_map(|p| Source::open(p))
        .collect();
    let keys_of = |item: &str| -> Vec<String> {
        item.split_once(':')
            .map(|(ns, path)| {
                let path = path.replace('/', ".");
                vec![format!("item.{ns}.{path}"), format!("block.{ns}.{path}")]
            })
            .unwrap_or_default()
    };
    let all: Vec<String> = items.iter().flat_map(|i| keys_of(i)).collect();
    let wanted: HashSet<&str> = all.iter().map(String::as_str).collect();
    let mut words: HashMap<String, String> = HashMap::new();
    if let Some(assets) = &inputs.assets {
        asset_language(assets, &inputs.language, &wanted, &mut words);
    }
    sources::jar_words(
        &mut game,
        &["minecraft".to_owned()],
        "en_us",
        &wanted,
        &mut words,
    );
    let code = language_code(inputs);
    for source in &mut mods {
        let namespaces = sources::namespaces(source);
        sources::jar_words(source, &namespaces, &code, &wanted, &mut words);
    }
    let names = items
        .iter()
        .filter_map(|item| {
            let name = keys_of(item).iter().find_map(|k| words.get(k))?;
            Some((item.clone(), text::clean(name)))
        })
        .collect();
    let icons = draw_items(items.iter().map(String::as_str), &mut game, &mut mods);
    ItemLooks { names, icons }
}

/// Files of the installation's assets by name (`assets/<namespace>/…`), at
/// most `most` bytes each: from the folders in `first` (a pack's KubeJS
/// assets), else the jar of the namespace's mod, else the game's jar.
pub fn asset_files(
    inputs: &Inputs,
    first: &[PathBuf],
    names: &[String],
    most: u64,
) -> HashMap<String, Vec<u8>> {
    let mut found = HashMap::new();
    let mut folders: Vec<Source> = first
        .iter()
        .filter(|p| fs::symlink_metadata(p).is_ok_and(|m| m.is_dir()))
        .filter_map(|p| Source::open(p))
        .collect();
    let mut game = Source::open(&inputs.game_jar);
    let mut mods: Vec<Source> = inputs
        .mod_jars
        .iter()
        .take(MAX_MODS)
        .filter_map(|p| Source::open(p))
        .collect();
    let spaces: Vec<HashSet<String>> = mods
        .iter()
        .map(|m| {
            m.names_under(&["assets/"])
                .iter()
                .filter_map(|n| n.split('/').nth(1).map(str::to_owned))
                .collect()
        })
        .collect();
    for name in names {
        let Some(namespace) = name
            .strip_prefix("assets/")
            .and_then(|n| n.split('/').next())
        else {
            continue;
        };
        let bytes = folders
            .iter_mut()
            .find_map(|f| f.read(name, most))
            .or_else(|| {
                mods.iter_mut()
                    .zip(&spaces)
                    .filter(|(_, has)| has.contains(namespace))
                    .find_map(|(m, _)| m.read(name, most))
            })
            .or_else(|| game.as_mut()?.read(name, most));
        if let Some(bytes) = bytes {
            found.insert(name.clone(), bytes);
        }
    }
    found
}

/// The game's name (`xx_xx`) of the inputs' language.
pub fn game_language_code(inputs: &Inputs) -> String {
    language_code(inputs)
}

fn read_bounded(path: &Path, most: u64) -> Option<Vec<u8>> {
    let meta = fs::symlink_metadata(path).ok()?;
    if !meta.is_file() || meta.len() > most {
        return None;
    }
    let mut bytes = Vec::new();
    fs::File::open(path)
        .ok()?
        .take(most + 1)
        .read_to_end(&mut bytes)
        .ok()?;
    (bytes.len() as u64 <= most).then_some(bytes)
}

/// What a player took: each advancement's taken criteria and whether it is
/// done, as the game wrote it.
#[derive(Debug, Default)]
pub struct Progress {
    /// Each advancement's done mark, taken criteria and when the last of
    /// them was taken (Unix seconds).
    taken: HashMap<String, (bool, HashSet<String>, Option<i64>)>,
}

/// When the game says a criterion was taken: `2026-11-14 10:00:00 +0300`.
fn taken_at(value: &Value) -> Option<i64> {
    let text = value.as_str().filter(|t| t.len() <= 40)?;
    chrono::DateTime::parse_from_str(text, "%Y-%m-%d %H:%M:%S %z")
        .ok()
        .map(|d| d.timestamp())
}

impl Progress {
    /// Reads `advancements/<uuid>.json`; junk gives nothing taken.
    pub fn parse(bytes: &[u8]) -> Progress {
        let mut taken = HashMap::new();
        if let Ok(Value::Object(map)) = serde_json::from_slice::<Value>(bytes) {
            for (id, entry) in map.iter().take(MAX_PROGRESS_ENTRIES) {
                let Some(id) = sources::resource_id(id) else {
                    continue;
                };
                let done = entry.get("done").and_then(Value::as_bool).unwrap_or(false);
                let found = entry.get("criteria").and_then(Value::as_object);
                let criteria = found
                    .map(|c| c.keys().take(1000).cloned().collect())
                    .unwrap_or_default();
                let latest = found.and_then(|c| c.values().take(1000).filter_map(taken_at).max());
                taken.insert(id, (done, criteria, latest));
            }
        }
        Progress { taken }
    }

    fn done(&self, id: &str) -> bool {
        self.taken.get(id).is_some_and(|(done, _, _)| *done)
    }

    /// Requirement groups with a taken criterion, of all.
    fn parts(&self, id: &str, requirements: &[Vec<String>]) -> (usize, usize) {
        let criteria = self.taken.get(id).map(|(_, c, _)| c);
        let taken = requirements
            .iter()
            .filter(|g| criteria.is_some_and(|c| g.iter().any(|x| c.contains(x))))
            .count();
        (taken, requirements.len())
    }

    /// The indexes of the requirement groups with no taken criterion.
    fn left<'a>(
        &'a self,
        id: &str,
        requirements: &'a [Vec<String>],
    ) -> impl Iterator<Item = usize> + 'a {
        let criteria = self.taken.get(id).map(|(_, c, _)| c);
        requirements
            .iter()
            .enumerate()
            .filter(move |(_, g)| !criteria.is_some_and(|c| g.iter().any(|x| c.contains(x))))
            .map(|(i, _)| i)
    }

    /// The advancements done, each with when its last criterion was taken.
    fn done_at(&self) -> impl Iterator<Item = (&str, Option<i64>)> {
        self.taken
            .iter()
            .filter(|(_, (done, _, _))| *done)
            .map(|(id, (_, _, at))| (id.as_str(), *at))
    }
}

/// Player files of a world read in one look, at most.
const MAX_PLAYERS_SINCE: usize = 16;

/// One advancement a player has, as a world's player file says.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Done {
    /// The world's folder in `saves`.
    pub world: String,
    pub id: String,
    /// When its last criterion was taken (Unix seconds), when the file says.
    pub at: Option<i64>,
    /// Taken by one of the `players` asked about, not by someone else in the world.
    pub mine: bool,
}

/// The advancements the `players` (by UUID) have in the worlds of an
/// installation: only those shown in the game (recipes and advancements
/// without `display` are left out). With `since` (Unix seconds), every player
/// file written since then is read, the others' too (`mine` tells them apart):
/// the worlds a game just played.
/// The world's own datapacks are not looked at, so their advancements are
/// left out too.
pub fn done_in(
    root: &crate::storage::paths::DataRoot,
    instance: crate::storage::paths::InstanceId,
    players: &[uuid::Uuid],
    since: Option<i64>,
) -> Vec<Done> {
    let game_dir = root.game_dir(instance);
    let started = since.map(|since| {
        SystemTime::UNIX_EPOCH + std::time::Duration::from_secs(since.max(0).unsigned_abs())
    });
    let names: HashSet<String> = players
        .iter()
        .map(|uuid| format!("{}.json", uuid.hyphenated()))
        .collect();
    let mut out = Vec::new();
    for world in crate::backup::worlds(&game_dir).iter().take(MAX_DATAPACKS) {
        let Ok(save) = crate::worlds::saves::world_dir(&game_dir, world) else {
            continue;
        };
        // Each file is opened through no link, its time read from the
        // handle: a pipe or a link the game left there is never waited on.
        let mut candidates: Vec<(std::path::PathBuf, bool)> = PLAYER_DIRS
            .iter()
            .filter(|dir| crate::sandbox::plain_way(&save, &Path::new(dir).join("x")))
            .flat_map(|dir| {
                entries(&save.join(dir), &[".json"], false, 1000)
                    .into_iter()
                    .filter_map(|p| {
                        let name = p.file_name()?.to_str()?.to_owned();
                        let mine = names.contains(&name);
                        (mine || since.is_some()).then(|| (Path::new(dir).join(&name), mine))
                    })
            })
            .collect();
        // The player's own first, when the world had many.
        candidates.sort_by_key(|(_, mine)| !mine);
        let files: Vec<(fs::File, bool)> = candidates
            .into_iter()
            .filter_map(|(relative, mine)| {
                Some((crate::worlds::saves::open_in(&save, &relative).ok()??, mine))
            })
            .filter(|(file, _)| {
                started.is_none_or(|started| {
                    file.metadata()
                        .and_then(|m| m.modified())
                        .is_ok_and(|at| at >= started)
                })
            })
            .take(MAX_PLAYERS_SINCE)
            .collect();
        if files.is_empty() {
            continue;
        }
        let Some(catalog) = inputs_for(root, instance, &save, "en")
            .map(|inputs| Inputs {
                datapacks: Vec::new(),
                ..inputs
            })
            .and_then(|i| catalog(&i))
        else {
            continue;
        };
        let shown: HashSet<&str> = catalog.shown.iter().map(|s| s.id.as_str()).collect();
        for (file, mine) in files {
            if let Some(bytes) = read_progress(file) {
                let progress = Progress::parse(&bytes);
                out.extend(progress.done_at().filter(|(id, _)| shown.contains(id)).map(
                    |(id, at)| Done {
                        world: world.clone(),
                        id: id.to_owned(),
                        at,
                        mine,
                    },
                ));
            }
        }
    }
    out
}

/// Where a save keeps its players' advancements: `players/advancements` since
/// 26.1, `advancements` before. The newer first; a save the game has not moved
/// yet has only the older.
const PLAYER_DIRS: [&str; 2] = ["players/advancements", "advancements"];

/// The player file of `uuid` (hyphenated) in a save; none when it is not
/// there or not a plain file. Opened from above the save through no link
/// the game may run meanwhile and leave a pipe or a link there.
pub fn player_file(save: &Path, uuid: &uuid::Uuid) -> Option<Vec<u8>> {
    let name = format!("{}.json", uuid.hyphenated());
    PLAYER_DIRS.iter().find_map(|dir| {
        let file = crate::worlds::saves::open_in(save, &Path::new(dir).join(&name)).ok()??;
        read_progress(file)
    })
}

/// A player file opened through no link, whole when it is no longer than
/// [`MAX_PROGRESS`].
fn read_progress(file: fs::File) -> Option<Vec<u8>> {
    if file.metadata().ok()?.len() > MAX_PROGRESS {
        return None;
    }
    let bytes = crate::storage::plain::read_start(file, MAX_PROGRESS + 1).ok()?;
    (bytes.len() as u64 <= MAX_PROGRESS).then_some(bytes)
}

/// A world's advancements for a player. None when the game describes none
/// (before 1.12, or the jar cannot be read).
pub fn world(inputs: &Inputs, player: Option<&[u8]>) -> Option<WorldAdvancements> {
    let catalog = catalog(inputs)?;
    let progress = player.map(Progress::parse).unwrap_or_default();
    Some(view(&catalog, &progress, player.is_some()))
}

fn view(catalog: &Catalog, progress: &Progress, played: bool) -> WorldAdvancements {
    // Secret: hidden and not taken, or under a secret one and not taken.
    let mut secret: HashMap<&str, bool> = HashMap::new();
    let mut tabs: Vec<Tab> = catalog
        .tabs
        .iter()
        .map(|(root, origin)| {
            let r = &catalog.shown[*root];
            Tab {
                id: r.id.clone(),
                title: r.title.clone(),
                icon: r.icon.clone().filter(|i| catalog.icons.contains_key(i)),
                origin: *origin,
                done: 0,
                total: 0,
                items: Vec::new(),
            }
        })
        .collect();
    let mut candidates: Vec<(usize, Frame, usize, String)> = Vec::new();
    for (index, s) in catalog.shown.iter().enumerate() {
        let done = progress.done(&s.id);
        let parent_secret = s
            .parent
            .as_deref()
            .is_some_and(|p| secret.get(p).copied().unwrap_or(false));
        let hidden = !done && (s.hidden || parent_secret);
        secret.insert(&s.id, hidden);
        let parent_done = s.parent.as_deref().is_none_or(|p| progress.done(p));
        if !done && !hidden && parent_done {
            candidates.push((s.tab, s.frame, index, s.id.clone()));
        }
        let (taken, all) = progress.parts(&s.id, &s.requirements);
        let tab = &mut tabs[s.tab];
        tab.total += 1;
        tab.done += usize::from(done);
        tab.items.push(Item {
            id: s.id.clone(),
            title: (!hidden).then(|| s.title.clone()),
            description: (!hidden).then(|| s.description.clone()),
            // Kept without a drawn icon too (a chest, a bed: drawn by the game's
            // code, not a texture): the trophy of its item still has a shape.
            icon: s.icon.clone().filter(|_| !hidden),
            frame: s.frame,
            done,
            parts: (all > 1 && !hidden).then_some((taken.min(all), all)),
            left: if done || hidden || all <= 1 {
                Vec::new()
            } else {
                // Every part left named, or the count alone.
                progress
                    .left(&s.id, &s.requirements)
                    .map(|i| s.parts.get(i).cloned().flatten())
                    .map(|p| {
                        p.map(|p| Part {
                            icon: p.icon.filter(|i| catalog.icons.contains_key(i)),
                            ..p
                        })
                    })
                    .collect::<Option<Vec<_>>>()
                    .unwrap_or_default()
            },
        });
    }
    candidates.sort();
    let next = candidates
        .into_iter()
        .take(NEXT)
        .map(|(_, _, _, id)| id)
        .collect();
    // Only the icons the page can show.
    let used: HashSet<&str> = tabs
        .iter()
        .flat_map(|t| {
            t.icon
                .iter()
                .chain(t.items.iter().filter_map(|i| i.icon.as_ref()))
                .chain(
                    t.items
                        .iter()
                        .flat_map(|i| i.left.iter().filter_map(|p| p.icon.as_ref())),
                )
        })
        .map(String::as_str)
        .collect();
    let icons = catalog
        .icons
        .iter()
        .filter(|(k, _)| used.contains(k.as_str()))
        .map(|(k, v)| (k.clone(), v.clone()))
        .collect();
    WorldAdvancements {
        done: tabs.iter().map(|t| t.done).sum(),
        total: tabs.iter().map(|t| t.total).sum(),
        tabs,
        next,
        icons,
        played,
        other: None,
        player_name: None,
    }
}

/// The plain files (or, with `folders`, folders) of `dir` whose names end
/// in one of `endings`, by name, at most `most`. Links are left out.
fn entries(dir: &Path, endings: &[&str], folders: bool, most: usize) -> Vec<PathBuf> {
    let mut out: Vec<PathBuf> = fs::read_dir(dir)
        .into_iter()
        .flatten()
        .flatten()
        .take(MAX_MODS * 10)
        .filter(|e| {
            let name = e.file_name();
            let name = name.to_string_lossy();
            match e.file_type() {
                Ok(kind) if kind.is_file() => endings.iter().any(|end| name.ends_with(end)),
                Ok(kind) if kind.is_dir() => folders && !name.starts_with('.'),
                _ => false,
            }
        })
        .map(|e| e.path())
        .collect();
    out.sort();
    out.truncate(most);
    out
}

/// What the advancements of `save` in an installation are read from: its
/// game's jar and asset index (from its install lock), the mod jars that
/// are on, and the world's datapacks. None while it is not installed.
pub fn inputs_for(
    root: &crate::storage::paths::DataRoot,
    instance: crate::storage::paths::InstanceId,
    save: &Path,
    language: &str,
) -> Option<Inputs> {
    use crate::storage::models::ArtifactRole;
    use crate::storage::reconcile::{self, LockState};
    let LockState::Complete(lock) = reconcile::read_lock(&root.install_lock(instance)).ok()? else {
        return None;
    };
    let client = lock
        .artifacts
        .iter()
        .find(|a| a.role == ArtifactRole::Client)?;
    // Paths in the lock are relative to the data root and never climb out of it.
    if client
        .path
        .split('/')
        .any(|part| part == ".." || part.is_empty())
    {
        return None;
    }
    let game_dir = root.game_dir(instance);
    Some(Inputs {
        game_jar: root.path().join(&client.path),
        assets: Some((
            root.asset_index_source(&lock.asset_index.sha1),
            root.assets_root().join("objects"),
        )),
        // Not through a link the game left for its `mods` or `datapacks`.
        mod_jars: if crate::sandbox::plain_way(&game_dir, Path::new("mods/x")) {
            entries(&game_dir.join("mods"), &[".jar"], false, MAX_MODS)
        } else {
            Vec::new()
        },
        datapacks: if crate::sandbox::plain_way(save, Path::new("datapacks/x")) {
            entries(
                &save.join("datapacks"),
                &[".zip", ".jar"],
                true,
                MAX_DATAPACKS,
            )
        } else {
            Vec::new()
        },
        language: language.to_owned(),
    })
}

/// Installations looked through for a game version's jar, at most.
const MAX_INSTANCES: usize = 500;

/// What describes a world of `minecraft` played outside an installation (a
/// world with friends): the game jar and assets of any complete installation
/// of that version (of any version without one), with the mods and datapacks
/// given. None when no installation fits.
pub fn version_inputs(
    root: &crate::storage::paths::DataRoot,
    minecraft: Option<&str>,
    mods: Option<&Path>,
    datapacks: Option<&Path>,
    language: &str,
) -> Option<Inputs> {
    use crate::storage::models::ArtifactRole;
    use crate::storage::reconcile::{self, LockState};
    let found = fs::read_dir(root.instances_dir())
        .ok()?
        .filter_map(Result::ok)
        .take(MAX_INSTANCES)
        .filter_map(|e| e.file_name().to_str()?.parse().ok())
        .find_map(|id| {
            let LockState::Complete(lock) = reconcile::read_lock(&root.install_lock(id)).ok()?
            else {
                return None;
            };
            minecraft
                .is_none_or(|v| lock.version_id == v)
                .then_some(lock)
        })?;
    let client = found
        .artifacts
        .iter()
        .find(|a| a.role == ArtifactRole::Client)?;
    if client
        .path
        .split('/')
        .any(|part| part == ".." || part.is_empty())
    {
        return None;
    }
    Some(Inputs {
        game_jar: root.path().join(&client.path),
        assets: Some((
            root.asset_index_source(&found.asset_index.sha1),
            root.assets_root().join("objects"),
        )),
        mod_jars: mods.map_or_else(Vec::new, |dir| entries(dir, &[".jar"], false, MAX_MODS)),
        datapacks: datapacks.map_or_else(Vec::new, |dir| {
            entries(dir, &[".zip", ".jar"], true, MAX_DATAPACKS)
        }),
        language: language.to_owned(),
    })
}

/// The game's own words for `keys` in the inputs' language, `en_us` where
/// that has none.
pub fn words(inputs: &Inputs, keys: &[&str]) -> HashMap<String, String> {
    let wanted: HashSet<&str> = keys.iter().copied().collect();
    let mut words = HashMap::new();
    if let Some(assets) = &inputs.assets {
        asset_language(assets, &inputs.language, &wanted, &mut words);
    }
    if let Some(mut game) = Source::open(&inputs.game_jar) {
        let code = language_code(inputs);
        sources::jar_words(
            &mut game,
            &["minecraft".to_owned()],
            &code,
            &wanted,
            &mut words,
        );
    }
    words
}

/// Each described advancement's title by its id, in the inputs' language.
pub fn titles(inputs: &Inputs) -> Option<BTreeMap<String, String>> {
    let catalog = catalog(inputs)?;
    Some(
        catalog
            .shown
            .iter()
            .map(|s| (s.id.clone(), s.title.clone()))
            .collect(),
    )
}

/// A launcher language as the page sends it: a BCP 47 tag of plain parts.
pub fn valid_language(tag: &str) -> bool {
    !tag.is_empty()
        && tag.len() <= 35
        && tag
            .split('-')
            .all(|p| (1..=8).contains(&p.len()) && p.bytes().all(|b| b.is_ascii_alphanumeric()))
}
