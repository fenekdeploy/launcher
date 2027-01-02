//! Achievements: the launcher's own, earned by playing and using it,
//! and every advancement of the game and its mods the player ever took, in
//! any version and world, remembered once taken.
//!
//! - [`book`]: what can be earned and by what rule (signed kind `achievements`).
//! - [`facts`]: the facts the rules read, from what the launcher keeps.
//! - [`collection`]: the game's and mods' advancements taken, by tabs.
//! - [`store`]: the one file all of it is kept in.
//! - [`account`]: the same kept with the Fenek account, for every device.
//!
//! Two calls come from outside: [`after_game`] when a game ends (it also
//! gives the play history its count of advancements taken) and [`heard`] for
//! each statistics word, counted here even with the statistics off since
//! nothing leaves this computer. Only [`account`] reads the network, with the
//! player's Fenek account.

pub mod account;
pub mod book;
pub mod collection;
pub mod facts;
pub mod store;

#[cfg(test)]
mod tests;

use std::collections::{BTreeMap, BTreeSet, HashMap};
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex, OnceLock, PoisonError};
use std::time::SystemTime;

use serde::Serialize;

use crate::state::AppState;
use crate::storage::models::InstanceFile;
use crate::storage::paths::{DataRoot, InstanceId};
use store::Taken;

/// The event the interface hears when something may have been earned.
pub const CHANGED: &str = "achievements://changed";

/// Mod jars of an installation read for their ids, at most.
const MAX_JARS: usize = 1_000;

/// Where the store is, for the statistics words that come without the app's
/// state, and how the interface is told.
static ROOT: Mutex<Option<DataRoot>> = Mutex::new(None);
static NOTIFY: OnceLock<Box<dyn Fn() + Send + Sync>> = OnceLock::new();

/// Made once at start (`lib.rs`).
pub fn start(root: Option<DataRoot>, notify: Box<dyn Fn() + Send + Sync>) {
    *ROOT.lock().unwrap_or_else(PoisonError::into_inner) = root;
    let _ = NOTIFY.set(notify);
}

fn notify() {
    if let Some(notify) = NOTIFY.get() {
        notify();
    }
}

/// A statistics word noted (`stats::note`): one more for an event rule that
/// counts it, and the interface told.
pub fn heard(area: &str, word: &str) {
    let Some(root) = ROOT.lock().unwrap_or_else(PoisonError::into_inner).clone() else {
        return;
    };
    if !book::current().heard(area, word) {
        return;
    }
    store::change(&root, |s| {
        s.heard(&format!("{area}:{word}"));
        (true, ())
    });
    notify();
}

/// A game of an installation ended (`launch::service`): the advancements its
/// player took are remembered; how many were taken in this game.
pub fn after_game(state: &AppState, root: &DataRoot, instance: InstanceId, since: i64) -> u16 {
    let Some(file) = state.instance(instance) else {
        return 0;
    };
    let players = players(state);
    let now = chrono::Utc::now().timestamp();
    store::change(root, |s| {
        let before = s.taken.len();
        let fresh = collection::record(root, s, &file, &players, Some(since), now);
        (s.taken.len() != before, fresh)
    })
}

fn players(state: &AppState) -> Vec<uuid::Uuid> {
    crate::worlds::quests::known_players(state)
        .into_iter()
        .map(|(uuid, _)| uuid)
        .collect()
}

/// What a check found.
#[derive(Debug, Clone, Serialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct Check {
    /// Achievements earned by this check, in the book's order.
    pub fresh: Vec<Fresh>,
    /// Earned or taken since the player last looked.
    pub unseen: usize,
    /// The launcher's achievements earned, of all.
    pub earned: usize,
    pub total: usize,
    /// The game's and the mods' advancements ever taken.
    pub game: usize,
    pub mods: usize,
    /// The last earned, newest first: their ids and icons.
    pub latest: Vec<(String, String)>,
    /// Every achievement's icon by id, for the badges friends show by the nick.
    pub icons: BTreeMap<String, String>,
    /// What the signed book brings for achievements newer than this launcher.
    pub sent: BTreeMap<String, Sent>,
}

/// An achievement just earned, as its toast shows it.
#[derive(Debug, Clone, Serialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct Fresh {
    pub id: String,
    pub icon: String,
    /// What its rule needed: its text names it.
    pub need: u64,
    /// For a simple one, the game's item its trophy shows.
    pub trophy: Option<String>,
}

/// An achievement newer than this launcher, as the signed book brings it: its words in
/// the asked language and whether it has its drawings.
#[derive(Debug, Clone, Serialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct Sent {
    pub name: String,
    /// How it is earned: a message with `{count}`.
    pub how: String,
    pub picture: bool,
    pub moving: bool,
}

/// What the book brings for its achievements, in `language`.
fn sent(book: &book::Book, language: &str) -> BTreeMap<String, Sent> {
    book.items()
        .filter_map(|i| {
            let (name, how) = i.words_in(language)?;
            Some((
                i.id.clone(),
                Sent {
                    name: name.clone(),
                    how: how.clone(),
                    picture: i.picture.is_some(),
                    moving: i.moving.is_some(),
                },
            ))
        })
        .collect()
}

/// An achievement's drawing the signed book brought (WebP), the moving one when asked
/// and there is one.
pub fn picture(id: &str, moving: bool) -> Option<Vec<u8>> {
    let book = book::current();
    let item = book.items().find(|i| i.id == id)?;
    if moving {
        item.moving.clone().or_else(|| item.picture.clone())
    } else {
        item.picture.clone()
    }
}

/// Badges the profile's strip shows.
const LATEST: usize = 5;

type JarKey = (PathBuf, u64, Option<SystemTime>);
static JAR_IDS: Mutex<Option<HashMap<JarKey, BTreeSet<String>>>> = Mutex::new(None);

/// The mod ids of an installation's mod jars that are on, each jar read once
/// while it stays the same.
fn mod_ids(game_dir: &Path) -> BTreeSet<String> {
    let mut ids = BTreeSet::new();
    if !crate::sandbox::plain_way(game_dir, Path::new("mods/x")) {
        return ids;
    }
    let Ok(entries) = std::fs::read_dir(game_dir.join("mods")) else {
        return ids;
    };
    let mut cache = JAR_IDS.lock().unwrap_or_else(PoisonError::into_inner);
    let cache = cache.get_or_insert_with(HashMap::new);
    for entry in entries.flatten().take(MAX_JARS) {
        let name = entry.file_name();
        let Some(name) = name.to_str().filter(|n| n.ends_with(".jar")) else {
            continue;
        };
        let Some(meta) = entry.metadata().ok().filter(std::fs::Metadata::is_file) else {
            continue;
        };
        let key = (entry.path(), meta.len(), meta.modified().ok());
        let found = cache.entry(key).or_insert_with(|| {
            crate::worlds::blocks::jar_ids(game_dir, &Path::new("mods").join(name))
        });
        ids.extend(found.iter().cloned());
    }
    if cache.len() > 20 * MAX_JARS {
        cache.clear();
    }
    ids
}

fn known(
    state: &AppState,
    root: &DataRoot,
    book: &book::Book,
    friends: Option<u64>,
    now: i64,
) -> facts::Known {
    let wanted = facts::wanted_mods(book);
    let instances: Vec<InstanceFile> = state
        .instance_ids()
        .into_iter()
        .filter_map(|id| state.instance(id))
        .collect();
    let played = instances
        .iter()
        .filter(|i| i.played_seconds > 0)
        .map(|i| facts::Played {
            id: i.id.to_string(),
            version: i.version_id.clone(),
            loader: i.loader.as_ref().map(|l| l.kind.as_str().to_owned()),
            seconds: i.played_seconds,
            mods: if wanted.is_empty() || i.loader.is_none() {
                BTreeSet::new()
            } else {
                mod_ids(&root.game_dir(i.id))
                    .intersection(&wanted)
                    .cloned()
                    .collect()
            },
        })
        .collect();
    facts::Known {
        played,
        games: crate::play_history::read(root, now)
            .iter()
            .filter(|e| !e.unplayed)
            .map(|e| e.started_at)
            .collect(),
        most_mods: instances
            .iter()
            .map(|i| u64::from(state.mod_count(i.id)))
            .max()
            .unwrap_or(0),
        account: state.accounts_file().launcher_account.is_some(),
        friends,
        offset: *chrono::Local::now().offset(),
    }
}

/// The achievements the service gave for invited friends that were not shown yet: news
/// here once, unless another device of the account showed them already.
fn news(book: &book::Book, s: &mut store::Store) -> Vec<Fresh> {
    let mut fresh = Vec::new();
    for item in book.items() {
        if !matches!(item.rule, book::Rule::Invites(_))
            || s.granted.get(&item.id).is_none_or(|at| *at <= s.seen_until)
            || s.told.len() >= store::MAX_ENTRIES
            || !s.told.insert(item.id.clone())
        {
            continue;
        }
        fresh.push(Fresh {
            id: item.id.clone(),
            icon: item.icon.clone(),
            need: item.rule.need().1,
            trophy: item.trophy.clone(),
        });
    }
    fresh
}

/// Works out what is earned now and remembers it; on the first check, the
/// advancements already in the worlds on this computer are remembered too.
/// `friends`: how many are in the friends list, when it is known.
pub fn check(state: &AppState, friends: Option<u64>, language: &str, now: i64) -> Option<Check> {
    let root = state.data_root()?;
    *ROOT.lock().unwrap_or_else(PoisonError::into_inner) = Some(root.clone());
    let book = book::current();
    let known = known(state, &root, &book, friends, now);
    let scan = !store::read(&root).scanned;
    let players = if scan { players(state) } else { Vec::new() };
    let instances: Vec<InstanceFile> = if scan {
        state
            .instance_ids()
            .into_iter()
            .filter_map(|id| state.instance(id))
            .collect()
    } else {
        Vec::new()
    };
    Some(store::change(&root, |s| {
        let before = s.clone();
        if scan {
            for instance in &instances {
                collection::record(&root, s, instance, &players, None, now);
            }
            // What was there before the launcher looked is not news.
            s.seen_until = s
                .seen_until
                .max(s.taken.values().map(|t| t.at).max().unwrap_or(0));
            s.scanned = true;
        }
        let values = facts::values(&book, &known, s);
        let mut fresh = Vec::new();
        for item in book.items().filter(|i| !i.rule.given()) {
            let (fact, need) = item.rule.need();
            let value = values.get(&fact).copied().unwrap_or(0);
            if value < need {
                continue;
            }
            // Reached with a value the account brought: it goes with the account.
            // The sets of names are this computer's alone.
            let own = matches!(fact.as_str(), "versions" | "loaders")
                || s.own_fact(&fact).unwrap_or(value) >= need;
            let key = format!("earned/{}", item.id);
            if s.earned.contains_key(&item.id) {
                if own {
                    s.own(&key, serde_json::json!(now), now, true);
                }
                continue;
            }
            if s.earned.len() >= store::MAX_ENTRIES
                || (!own && !s.mark_pulled(&key, serde_json::Value::Null))
            {
                continue;
            }
            s.earned.insert(item.id.clone(), now);
            fresh.push(Fresh {
                id: item.id.clone(),
                icon: item.icon.clone(),
                need,
                trophy: item.trophy.clone(),
            });
        }
        fresh.extend(news(&book, s));
        let mut latest: Vec<(i64, &book::Item)> = book
            .items()
            .filter_map(|i| Some((s.held(&i.id)?, i)))
            .collect();
        latest.sort_by_key(|(at, _)| std::cmp::Reverse(*at));
        let game = s
            .taken
            .keys()
            .filter(|id| id.starts_with("minecraft:"))
            .count();
        let check = Check {
            fresh,
            unseen: s.unseen(),
            earned: latest.len(),
            total: book
                .items()
                .filter(|i| i.rule != book::Rule::Hand || s.granted.contains_key(&i.id))
                .count(),
            game,
            mods: s.taken.len() - game,
            latest: latest
                .iter()
                .take(LATEST)
                .map(|(_, i)| (i.id.clone(), i.icon.clone()))
                .collect(),
            icons: book
                .items()
                .map(|i| (i.id.clone(), i.icon.clone()))
                .collect(),
            sent: sent(&book, language),
        };
        (*s != before, check)
    }))
}

/// One of the launcher's achievements as the screen shows it.
#[derive(Debug, Clone, Serialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct ItemView {
    pub id: String,
    /// A chat emote's id.
    pub icon: String,
    /// When it was earned (Unix seconds).
    pub earned_at: Option<i64>,
    /// What its rule needs (hours, games, friends): its text names it.
    pub need: u64,
    /// How far along it is, and what it needs, for one that needs more than one.
    pub progress: Option<(u64, u64)>,
    /// For a simple one, the game's item its trophy shows.
    pub trophy: Option<String>,
}

#[derive(Debug, Clone, Serialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct GroupView {
    pub id: String,
    pub items: Vec<ItemView>,
}

/// The achievements screen.
#[derive(Debug, Clone, Serialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct View {
    pub groups: Vec<GroupView>,
    pub collection: Arc<collection::Collection>,
    /// Where and when each advancement shown as taken was first taken.
    pub places: BTreeMap<String, Taken>,
    /// Earned or taken after this time is new to the player (Unix seconds).
    pub seen_until: i64,
    /// What the signed book brings for achievements newer than this launcher.
    pub sent: BTreeMap<String, Sent>,
}

/// Everything on the achievements screen, in `language` (BCP 47).
#[allow(dead_code)]
pub fn view(state: &AppState, language: &str) -> Option<View> {
    view_with_tabs_changed(state, language).map(|(view, _)| view)
}

/// Everything on the achievements screen, plus whether newly completed tabs were
/// recorded and should be pushed to the account immediately so their cosmetics
/// can be worn right away.
pub fn view_with_tabs_changed(state: &AppState, language: &str) -> Option<(View, bool)> {
    let root = state.data_root()?;
    let store = store::read(&root);
    let book = book::current();
    // One given by hand shows only to those who have it; a group with
    // nothing to show is left out.
    let groups = book
        .groups
        .iter()
        .map(|g| GroupView {
            id: g.id.clone(),
            items: g
                .items
                .iter()
                .filter(|i| i.rule != book::Rule::Hand || store.granted.contains_key(&i.id))
                .map(|i| {
                    let (fact, need) = i.rule.need();
                    let earned_at = store.held(&i.id);
                    ItemView {
                        id: i.id.clone(),
                        icon: i.icon.clone(),
                        earned_at,
                        need,
                        progress: (earned_at.is_none() && need > 1).then(|| {
                            let value = facts_value(&store, &fact);
                            (value.min(need), need)
                        }),
                        trophy: i.trophy.clone(),
                    }
                })
                .collect(),
        })
        .filter(|g| !g.items.is_empty())
        .collect();
    let instances: Vec<InstanceFile> = state
        .instance_ids()
        .into_iter()
        .filter_map(|id| state.instance(id))
        .collect();
    let trophies: Vec<String> = book.items().filter_map(|i| i.trophy.clone()).collect();
    let collection = collection::view(&root, &store, &instances, language, &trophies);
    let tabs_changed = whole_tabs(&root, &store, &collection);
    let places = collection
        .game
        .tabs
        .iter()
        .chain(&collection.mods.tabs)
        .flat_map(|t| &t.items)
        .filter_map(|i| Some((i.id.clone(), store.taken.get(&i.id)?.clone())))
        .collect();
    Some((
        View {
            groups,
            collection,
            places,
            seen_until: store.seen_until,
            sent: sent(&book, language),
        },
        tabs_changed,
    ))
}

/// Remembers the tabs whose every advancement is taken, from when the last of
/// them was: a whole tab opens its cosmetic, and the account learns it.
/// Returns `true` when at least one tab entry was added or improved.
fn whole_tabs(root: &DataRoot, store: &store::Store, collection: &collection::Collection) -> bool {
    let whole: Vec<(String, i64)> = collection
        .game
        .tabs
        .iter()
        .chain(&collection.mods.tabs)
        .filter(|t| t.total > 0 && t.done == t.total)
        .filter_map(|t| {
            let at = t
                .items
                .iter()
                .filter_map(|i| store.taken.get(&i.id).map(|taken| taken.at))
                .max()?;
            (store.tabs.get(&t.id) != Some(&at)).then(|| (t.id.clone(), at))
        })
        .collect();
    if whole.is_empty() {
        return false;
    }
    store::change(root, |s| {
        let mut changed = false;
        for (id, at) in &whole {
            changed |= s.whole_tab(id, *at);
        }
        (changed, changed)
    })
}

/// A fact as last worked out: kept in `facts`, or a set's size.
fn facts_value(store: &store::Store, fact: &str) -> u64 {
    match fact {
        "versions" | "loaders" => store.seen.get(fact).map_or(0, |s| s.len() as u64),
        _ => store.facts.get(fact).copied().unwrap_or(0),
    }
}

/// The player opened the achievements: everything up to `now` is seen.
pub fn seen(state: &AppState, now: i64) {
    if let Some(root) = state.data_root() {
        store::change(&root, |s| {
            let changed = s.look(now);
            (changed, ())
        });
    }
}
