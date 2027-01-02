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
use serde_json::{Value, json};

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
    /// Of those given for invited friends, the ones whose reward was shown.
    pub told: BTreeSet<String>,
    /// What the account brought here over this computer's own: account key
    /// (`earned/<id>`, `taken/<id>`, `fact/<name>`, `seen`) to what this
    /// computer had itself (null: nothing). It goes back to that when the
    /// account leaves or another signs in, so one account's achievements from
    /// its other devices never reach the next one.
    pub pulled: BTreeMap<String, Value>,
    /// Each installation's most seconds played and the asked-for mods it had,
    /// by its id, kept after it is deleted: hours count on.
    pub played: BTreeMap<String, KeptPlay>,
}

/// What [`Store::played`] keeps of one installation.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct KeptPlay {
    pub seconds: u64,
    pub mods: BTreeSet<String>,
}

/// The number a kept value is compared by: a time or a fact's value.
fn rank_of(value: &Value) -> Option<i64> {
    value.as_i64().or_else(|| value["at"].as_i64())
}

fn file(root: &DataRoot) -> PathBuf {
    root.path().join("achievements.json")
}

fn short(text: &str) -> String {
    text.chars().take(MAX_NAME).collect()
}

impl Store {
    /// Keeps each installation's most seconds and the mods it had, by its id.
    pub fn keep_played(&mut self, played: &[super::facts::Played]) {
        for p in played {
            if !self.played.contains_key(&p.id) && self.played.len() >= MAX_ENTRIES {
                continue;
            }
            let kept = self.played.entry(short(&p.id)).or_default();
            kept.seconds = kept.seconds.max(p.seconds);
            for m in &p.mods {
                if kept.mods.len() < MAX_ENTRIES {
                    kept.mods.insert(short(m));
                }
            }
        }
    }

    /// Raises a fact to `value`, which this computer worked out, when that is
    /// more; the value kept.
    pub fn raise(&mut self, fact: &str, value: u64) -> u64 {
        if !self.facts.contains_key(fact) && self.facts.len() >= MAX_ENTRIES {
            return 0;
        }
        let kept = self.facts.entry(fact.to_owned()).or_default();
        let reached = value >= *kept;
        *kept = (*kept).max(value);
        let kept = *kept;
        let key = format!("fact/{fact}");
        if reached {
            self.pulled.remove(&key);
        } else {
            self.own(
                &key,
                json!(value),
                i64::try_from(value).unwrap_or(i64::MAX),
                false,
            );
        }
        kept
    }

    /// Marks `key` as brought by the account over `before`, what this computer
    /// had; false when no more marks fit, and then nothing is taken.
    pub fn mark_pulled(&mut self, key: &str, before: Value) -> bool {
        if self.pulled.contains_key(key) {
            return true;
        }
        if self.pulled.len() >= MAX_SENT {
            return false;
        }
        self.pulled.insert(key.to_owned(), before);
        true
    }

    /// This computer reached `value` itself for a key the account holds better:
    /// remembered as what it had, when that is better than what it had before.
    pub fn own(&mut self, key: &str, value: Value, rank: i64, earliest: bool) {
        if let Some(before) = self.pulled.get_mut(key) {
            let better =
                rank_of(before).is_none_or(|old| if earliest { rank < old } else { rank > old });
            if better {
                *before = value;
            }
        }
    }

    /// A fact's value as this computer worked it out, when the account
    /// brought a larger one.
    pub fn own_fact(&self, fact: &str) -> Option<u64> {
        self.pulled
            .get(&format!("fact/{fact}"))
            .map(|before| before.as_u64().unwrap_or(0))
    }

    /// The player looked at the achievements at `now`.
    pub fn look(&mut self, now: i64) -> bool {
        if now >= self.seen_until {
            self.pulled.remove("seen");
        }
        let changed = self.seen_until < now;
        self.seen_until = self.seen_until.max(now);
        changed
    }

    /// The Fenek account leaves this computer (signed out, or another signs
    /// in): what it brought goes back to this computer's own, the tabs are
    /// worked out again from what is left, and nothing is known as sent.
    pub fn forget_account(&mut self) {
        for (key, before) in std::mem::take(&mut self.pulled) {
            if key == "seen" {
                self.seen_until = before.as_i64().unwrap_or(0);
                continue;
            }
            let Some((kind, id)) = key.split_once('/') else {
                continue;
            };
            match kind {
                "earned" => match before.as_i64() {
                    Some(at) => {
                        self.earned.insert(id.to_owned(), at);
                    }
                    None => {
                        self.earned.remove(id);
                    }
                },
                "taken" => match serde_json::from_value::<Taken>(before) {
                    Ok(taken) => {
                        self.taken.insert(id.to_owned(), taken);
                    }
                    Err(_) => {
                        self.taken.remove(id);
                    }
                },
                "fact" => match before.as_u64() {
                    Some(n) => {
                        self.facts.insert(id.to_owned(), n);
                    }
                    None => {
                        self.facts.remove(id);
                    }
                },
                _ => {}
            }
        }
        self.tabs.clear();
        self.account.clear();
        self.rev = 0;
        self.sent.clear();
        self.granted.clear();
        self.told.clear();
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
        if self.taken.contains_key(id) {
            let rank = taken.at;
            let value = serde_json::to_value(Taken {
                instance: short(&taken.instance),
                world: short(&taken.world),
                at: taken.at,
            })
            .unwrap_or(Value::Null);
            self.own(&format!("taken/{id}"), value, rank, true);
            return false;
        }
        if self.taken.len() >= MAX_TAKEN || id.len() > 200 {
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
            && self.told.len() <= MAX_ENTRIES
            && self.facts.len() <= MAX_ENTRIES
            && self.events.len() <= MAX_ENTRIES
            && self.seen.len() <= MAX_ENTRIES
            && self.seen.values().all(|s| s.len() <= MAX_ENTRIES)
            && self.tabs.len() <= MAX_ENTRIES
            && self.taken.len() <= MAX_TAKEN
            && self.sent.len() <= MAX_SENT
            && self.pulled.len() <= MAX_SENT
            && self.account.len() <= 64
    }
}

/// The kept store; an empty one when there is none or it breaks a rule.
pub fn read(root: &DataRoot) -> Store {
    load(root).unwrap_or_default()
}

/// [`read`], with `None` for a store there but not read this time (no file handle free,
/// held by another program, a read error), which must not be written over.
fn load(root: &DataRoot) -> Option<Store> {
    let path = file(root);
    let meta = match std::fs::symlink_metadata(&path) {
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => return Some(Store::default()),
        Err(_) => return None,
        Ok(meta) => meta,
    };
    if !meta.is_file() || meta.len() > MAX_BYTES {
        return Some(Store::default());
    }
    let bytes = std::fs::read(&path).ok()?;
    Some(
        serde_json::from_slice::<Store>(&bytes)
            .ok()
            .filter(Store::sound)
            .unwrap_or_default(),
    )
}

/// Changes the kept store under one lock and writes it when `change` says so;
/// what `change` gave back.
pub fn change<T>(root: &DataRoot, change: impl FnOnce(&mut Store) -> (bool, T)) -> T {
    let _lock = WRITING
        .lock()
        .unwrap_or_else(std::sync::PoisonError::into_inner);
    // A store not read this time is not written over with an empty one: this change
    // waits for a later one.
    let loaded = load(root);
    let unread = loaded.is_none();
    let mut store = loaded.unwrap_or_default();
    let (write, out) = change(&mut store);
    if write
        && !unread
        && let Ok(bytes) = serde_json::to_vec(&store)
    {
        let _ = crate::storage::atomic::write(&file(root), &bytes);
    }
    out
}
