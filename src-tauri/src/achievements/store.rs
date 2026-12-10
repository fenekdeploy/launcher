//! What the achievements keep on this computer, in one file of the data
//! root (`achievements.json`): when each was earned, the largest value each fact
//! reached (facts only grow here, so deleting an installation takes nothing
//! back), the statistics words the book counts, the game's and mods'
//! advancements ever taken with where and when, and until when the player has
//! seen them, and what the Fenek account keeps of them.
//!
//! The file is bounded and checked on read; a broken one starts over empty.

use std::collections::{BTreeMap, BTreeSet};
use std::path::PathBuf;
use std::sync::Mutex;

use serde::{Deserialize, Serialize};

use crate::storage::paths::DataRoot;

/// The largest file read.
const MAX_BYTES: u64 = 8 * 1024 * 1024;
/// Advancements remembered, at most.
pub const MAX_TAKEN: usize = 20_000;
/// Facts, earned achievements, counted words and seen names kept, at most each.
pub const MAX_ENTRIES: usize = 1_000;
/// Account keys remembered as already sent or seen from the service, at most.
pub const MAX_SENT: usize = MAX_TAKEN + 4 * MAX_ENTRIES;
/// The longest name kept of a world or an installation.
pub const MAX_NAME: usize = 100;

/// One read-change-write at a time.
static WRITING: Mutex<()> = Mutex::new(());

/// One advancement of the game or a mod, taken in some world.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Taken {
    /// Unix seconds.
    pub at: i64,
    /// The installation's name then.
    pub instance: String,
    /// The world's name.
    pub world: String,
}

#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct Store {
    /// Achievement id to when it was earned (Unix seconds).
    pub earned: BTreeMap<String, i64>,
    /// Fact to the largest value it reached.
    pub facts: BTreeMap<String, u64>,
    /// Names a fact counts once each: `versions`, `loaders`.
    pub seen: BTreeMap<String, BTreeSet<String>>,
    /// `area:word` to times noted.
    pub events: BTreeMap<String, u64>,
    /// Advancement id to where and when it was first taken.
    pub taken: BTreeMap<String, Taken>,
    /// A game's or mod's tab (its root advancement) to when every advancement
    /// of it was first taken (Unix seconds): it opens the tab's cosmetic.
    pub tabs: BTreeMap<String, i64>,
    /// The worlds already on this computer were looked through once.
    pub scanned: bool,
    /// Everything earned or taken up to this time was seen (Unix seconds).
    pub seen_until: i64,
    /// The Fenek account these were last exchanged with ([`super::account`]).
    pub account: String,
    /// The account's revision read up to.
    pub rev: i64,
    /// What the account is known to keep: key to the number compared.
    pub sent: BTreeMap<String, i64>,
    /// Achievement id to when the team gave it by hand, as the account says.
    pub granted: BTreeMap<String, i64>,
}

fn file(root: &DataRoot) -> PathBuf {
    root.path().join("achievements.json")
}

fn short(text: &str) -> String {
    text.chars().take(MAX_NAME).collect()
}

impl Store {
    /// Raises a fact to `value` when that is more; the value kept.
    pub fn raise(&mut self, fact: &str, value: u64) -> u64 {
        if !self.facts.contains_key(fact) && self.facts.len() >= MAX_ENTRIES {
            return 0;
        }
        let kept = self.facts.entry(fact.to_owned()).or_default();
        *kept = (*kept).max(value);
        *kept
    }

    /// Adds names to a set the facts count; how many it holds.
    pub fn see(&mut self, set: &str, names: impl IntoIterator<Item = String>) -> u64 {
        let kept = self.seen.entry(set.to_owned()).or_default();
        for name in names {
            if kept.len() >= MAX_ENTRIES {
                break;
            }
            kept.insert(short(&name));
        }
        kept.len() as u64
    }

    /// Remembers an advancement the first time it is taken.
    pub fn take(&mut self, id: &str, taken: Taken) -> bool {
        if self.taken.contains_key(id) || self.taken.len() >= MAX_TAKEN || id.len() > 200 {
            return false;
        }
        self.taken.insert(
            id.to_owned(),
            Taken {
                instance: short(&taken.instance),
                world: short(&taken.world),
                ..taken
            },
        );
        true
    }

    /// A whole tab taken at `at`; whether that is news.
    pub fn whole_tab(&mut self, root: &str, at: i64) -> bool {
        if root.len() > 200 || (!self.tabs.contains_key(root) && self.tabs.len() >= MAX_ENTRIES) {
            return false;
        }
        match self.tabs.get(root) {
            Some(here) if *here <= at => false,
            _ => {
                self.tabs.insert(root.to_owned(), at);
                true
            }
        }
    }

    /// One more of an event word.
    pub fn heard(&mut self, key: &str) {
        if self.events.contains_key(key) || self.events.len() < MAX_ENTRIES {
            let n = self.events.entry(key.to_owned()).or_default();
            *n = n.saturating_add(1);
        }
    }

    /// When an achievement was earned or given, if it was.
    pub fn held(&self, id: &str) -> Option<i64> {
        self.earned
            .get(id)
            .or_else(|| self.granted.get(id))
            .copied()
    }

    /// Earned, given or taken after the player last looked.
    pub fn unseen(&self) -> usize {
        self.earned
            .values()
            .chain(self.granted.values())
            .filter(|at| **at > self.seen_until)
            .count()
            + self
                .taken
                .values()
                .filter(|t| t.at > self.seen_until)
                .count()
    }

    fn sound(&self) -> bool {
        self.earned.len() <= MAX_ENTRIES
            && self.granted.len() <= MAX_ENTRIES
            && self.facts.len() <= MAX_ENTRIES
            && self.events.len() <= MAX_ENTRIES
            && self.seen.len() <= MAX_ENTRIES
            && self.seen.values().all(|s| s.len() <= MAX_ENTRIES)
            && self.tabs.len() <= MAX_ENTRIES
            && self.taken.len() <= MAX_TAKEN
            && self.sent.len() <= MAX_SENT
            && self.account.len() <= 64
    }
}

/// The kept store; an empty one when there is none or it breaks a rule.
pub fn read(root: &DataRoot) -> Store {
    crate::feed::read_small(&file(root), MAX_BYTES)
        .and_then(|bytes| serde_json::from_slice::<Store>(&bytes).ok())
        .filter(Store::sound)
        .unwrap_or_default()
}

/// Changes the kept store under one lock and writes it when `change` says so;
/// what `change` gave back.
pub fn change<T>(root: &DataRoot, change: impl FnOnce(&mut Store) -> (bool, T)) -> T {
    let _lock = WRITING
        .lock()
        .unwrap_or_else(std::sync::PoisonError::into_inner);
    let mut store = read(root);
    let (write, out) = change(&mut store);
    if write && let Ok(bytes) = serde_json::to_vec(&store) {
        let _ = crate::storage::atomic::write(&file(root), &bytes);
    }
    out
}
