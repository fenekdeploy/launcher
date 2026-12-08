//! The game's and mods' advancements the player ever took, in any
//! version, installation and world: remembered once taken, with where and
//! when, and shown by the game's own tabs and one tab per mod. What they are
//! called and look like is read as the worlds' page reads it
//! ([`crate::advancements`]): from the games and mods on this computer, in the
//! launcher's language.

use std::collections::{BTreeMap, HashMap};
use std::path::PathBuf;
use std::sync::{Arc, Mutex, PoisonError};
use std::time::SystemTime;

use serde::Serialize;

use super::store::{Store, Taken};
use crate::advancements::{self, Inputs, Tab, sources::Origin};
use crate::storage::models::InstanceFile;
use crate::storage::paths::DataRoot;

/// Game versions looked at for the game's tabs, at most.
const MAX_VERSIONS: usize = 6;
/// Installations with mods looked at for the mods' tabs, at most.
const MAX_MODDED: usize = 20;
/// Icons of other items (the launcher's trophies) read, at most.
const MAX_ITEM_ICONS: usize = 64;

/// Remembers what the `players` took in an installation's worlds: those
/// written since `since`, or all of them. How many were taken since `since`.
pub fn record(
    root: &DataRoot,
    store: &mut Store,
    instance: &InstanceFile,
    players: &[uuid::Uuid],
    since: Option<i64>,
    now: i64,
) -> u16 {
    let done = advancements::done_in(root, instance.id, players, since);
    if done.is_empty() {
        return 0;
    }
    let names: HashMap<String, String> = crate::worlds::saves::list(&root.game_dir(instance.id))
        .0
        .into_iter()
        .map(|s| (s.folder, s.name))
        .collect();
    let mut fresh = 0usize;
    for d in &done {
        // The game's count is everyone's in the worlds it played, as before;
        // only the player's own are remembered.
        if since.is_some_and(|since| d.at.is_some_and(|at| at >= since)) {
            fresh += 1;
        }
        if !d.mine {
            continue;
        }
        let world = names.get(&d.world).unwrap_or(&d.world).clone();
        store.take(
            &d.id,
            Taken {
                // A time from the future or none: when the launcher saw it.
                at: d.at.filter(|at| *at <= now).unwrap_or(now),
                instance: instance.display_name.clone(),
                world,
            },
        );
    }
    u16::try_from(fresh).unwrap_or(u16::MAX)
}

/// The advancements of one side (the game's or the mods').
#[derive(Debug, Clone, Default, Serialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct Side {
    pub done: usize,
    pub total: usize,
    pub tabs: Vec<Tab>,
}

/// The collection as the screen shows it.
#[derive(Debug, Clone, Default, Serialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct Collection {
    pub game: Side,
    pub mods: Side,
    /// Item ID to its icon as a `data:image/png` URL.
    pub icons: BTreeMap<String, String>,
    /// For the items of `icons` that are plain blocks: their side and top as
    /// `data:image/png` URLs, for the small cube a trophy of one is.
    pub blocks: BTreeMap<String, [String; 2]>,
}

/// What the advancements are read from: each installation's inputs and when
/// it was last played, newest first.
fn inputs(root: &DataRoot, instances: &[InstanceFile], language: &str) -> Vec<Inputs> {
    let mut played: Vec<&InstanceFile> = instances.iter().collect();
    played.sort_by_key(|i| std::cmp::Reverse(i.last_played_at));
    // No world's datapacks: a save that is not there has none.
    let nowhere = root.path().join(".no-save");
    played
        .into_iter()
        .filter_map(|i| advancements::inputs_for(root, i.id, &nowhere, language))
        .map(|i| Inputs {
            datapacks: Vec::new(),
            ..i
        })
        .collect()
}

type Key = (Vec<(PathBuf, u64, Option<SystemTime>)>, String, usize);

static REMEMBERED: Mutex<Option<(Key, Arc<Collection>)>> = Mutex::new(None);

fn key_of(inputs: &[Inputs], language: &str, taken: usize) -> Key {
    let mut files: Vec<_> = inputs
        .iter()
        .flat_map(|i| std::iter::once(&i.game_jar).chain(&i.mod_jars))
        .map(|path| {
            let meta = std::fs::symlink_metadata(path).ok();
            (
                path.clone(),
                meta.as_ref().map_or(0, std::fs::Metadata::len),
                meta.and_then(|m| m.modified().ok()),
            )
        })
        .collect();
    files.sort();
    files.dedup();
    (files, language.to_owned(), taken)
}

/// The player's file as the game would write it for what was ever taken.
fn progress(store: &Store) -> Vec<u8> {
    let taken: serde_json::Map<String, serde_json::Value> = store
        .taken
        .keys()
        .map(|id| (id.clone(), serde_json::json!({ "done": true })))
        .collect();
    serde_json::to_vec(&taken).unwrap_or_default()
}

fn side(tabs: Vec<Tab>) -> Side {
    Side {
        done: tabs.iter().map(|t| t.done).sum(),
        total: tabs.iter().map(|t| t.total).sum(),
        tabs,
    }
}

/// Everything the player ever took, by tabs: the game's from the version on
/// this computer that shows the most, the mods' from every installation with
/// mods (each mod's tab once); with the icons of `items` too (the trophies of
/// the launcher's own achievements), from the game played last.
pub fn view(
    root: &DataRoot,
    store: &Store,
    instances: &[InstanceFile],
    language: &str,
    items: &[String],
) -> Arc<Collection> {
    let all = inputs(root, instances, language);
    let key = key_of(
        &all,
        &format!("{language}|{}", items.join(",")),
        store.taken.len(),
    );
    if let Some((kept, view)) = &*REMEMBERED.lock().unwrap_or_else(PoisonError::into_inner)
        && *kept == key
    {
        return Arc::clone(view);
    }
    let mut merged = merge(&all, store);
    if let Some(last) = all.first() {
        let wanted: Vec<String> = items
            .iter()
            .filter(|i| !merged.icons.contains_key(*i))
            .take(MAX_ITEM_ICONS)
            .cloned()
            .collect();
        merged
            .icons
            .extend(advancements::item_looks(last, &wanted).icons);
    }
    // A block's faces: the game's from the game played last, a mod's from
    // the first installation with mods that has it.
    let mut left: Vec<String> = merged.icons.keys().cloned().collect();
    for (n, inputs) in all.iter().take(MAX_VERSIONS).enumerate() {
        let game = |i: &String| i.starts_with("minecraft:");
        let wanted: Vec<String> = left
            .iter()
            .filter(|i| {
                if game(i) {
                    n == 0
                } else {
                    !inputs.mod_jars.is_empty()
                }
            })
            .cloned()
            .collect();
        if wanted.is_empty() {
            continue;
        }
        let found = advancements::block_faces(inputs, &wanted);
        left.retain(|i| !found.contains_key(i) && !(n == 0 && game(i)));
        merged.blocks.extend(found);
    }
    let view = Arc::new(merged);
    *REMEMBERED.lock().unwrap_or_else(PoisonError::into_inner) = Some((key, Arc::clone(&view)));
    view
}

/// The game's tabs from the inputs that show the most of them, and every mod's
/// tab once, marked with what the store holds.
pub fn merge(all: &[Inputs], store: &Store) -> Collection {
    let player = progress(store);
    let mut icons = BTreeMap::new();

    let mut versions: Vec<PathBuf> = Vec::new();
    let mut game: Option<Vec<Tab>> = None;
    for inputs in all {
        if versions.len() >= MAX_VERSIONS || versions.contains(&inputs.game_jar) {
            continue;
        }
        versions.push(inputs.game_jar.clone());
        let plain = Inputs {
            mod_jars: Vec::new(),
            ..inputs.clone()
        };
        let Some(world) = advancements::world(&plain, Some(&player)) else {
            continue;
        };
        let tabs: Vec<Tab> = world
            .tabs
            .into_iter()
            .filter(|t| t.origin == Origin::Game)
            .collect();
        let total: usize = tabs.iter().map(|t| t.total).sum();
        if game
            .as_ref()
            .is_none_or(|g| g.iter().map(|t| t.total).sum::<usize>() < total)
        {
            icons.extend(world.icons);
            game = Some(tabs);
        }
    }

    let mut mods: Vec<Tab> = Vec::new();
    for inputs in all
        .iter()
        .filter(|i| !i.mod_jars.is_empty())
        .take(MAX_MODDED)
    {
        let Some(world) = advancements::world(inputs, Some(&player)) else {
            continue;
        };
        for tab in world.tabs {
            if tab.origin == Origin::Mod && !mods.iter().any(|t| t.id == tab.id) {
                mods.push(tab);
            }
        }
        icons.extend(world.icons);
    }

    Collection {
        game: side(game.unwrap_or_default()),
        mods: side(mods),
        icons,
        blocks: BTreeMap::new(),
    }
}
