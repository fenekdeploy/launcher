//! What a new version of a pack changes, for the player to see before it
//! goes in (stage 3): the friend's "The modpack was updated" and the owner's
//! "Update for friends" show the same list.
//!
//! Two lists of files (path and SHA-256) are compared by the catalog's
//! projects: a project only in the new one is added, only in the old one
//! removed, in both with other files updated. The catalog names each file by
//! its hash (`lookup`); a file it does not name is named by its file name.
//! Nothing but the hashes is sent.

use std::collections::{BTreeMap, BTreeSet};

use serde::Serialize;

use super::pack::PackEntry;
use super::{Catalog, Found, line};
use crate::error::LauncherResult;

/// Entries in each list, at most.
pub const MAX_LISTED: usize = 300;
/// Hashes looked up in one request (the catalog's `lookup`).
const LOOKUP: usize = 200;
const MAX_TITLE: usize = 120;

/// One project the new version adds, updates or removes.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Change {
    pub title: String,
    pub icon: Option<String>,
    /// The version it had, when the catalog names it.
    pub from: Option<String>,
    /// The version it gets, when the catalog names it.
    pub to: Option<String>,
    /// An added one's files the player may untick before the update.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub paths: Vec<String>,
    /// An added one the pack marks optional: unticked at first.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub optional: bool,
}

/// A value the version changes, as `from → to`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct Moved {
    pub from: String,
    pub to: String,
}

/// What a new version of a pack changes.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Changes {
    /// Another Minecraft version: worlds open in the new one.
    pub game: Option<Moved>,
    /// Another mod loader (`fabric 0.16.9`).
    pub loader: Option<Moved>,
    pub added: Vec<Change>,
    pub updated: Vec<Change>,
    pub removed: Vec<Change>,
    /// Counted in full, whatever the lists show.
    pub added_count: u32,
    pub updated_count: u32,
    pub removed_count: u32,
}

impl Changes {
    /// Whether the version changes nothing the player would see.
    pub fn none(&self) -> bool {
        self.game.is_none()
            && self.loader.is_none()
            && self.added_count == 0
            && self.updated_count == 0
            && self.removed_count == 0
    }
}

/// A key for a file: its project in the catalog, else its path.
#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord)]
enum Key {
    Project(String),
    Path(String),
}

struct Side<'a> {
    /// Hashes by key.
    files: BTreeMap<Key, BTreeSet<&'a str>>,
    /// What the catalog says of each key.
    named: BTreeMap<Key, &'a Found>,
    /// Paths by key.
    paths: BTreeMap<Key, Vec<&'a str>>,
}

fn side<'a>(entries: &'a [PackEntry], found: &'a BTreeMap<String, Found>) -> Side<'a> {
    let mut files: BTreeMap<Key, BTreeSet<&str>> = BTreeMap::new();
    let mut named = BTreeMap::new();
    let mut paths: BTreeMap<Key, Vec<&str>> = BTreeMap::new();
    for entry in entries {
        let key = match found.get(&entry.sha256) {
            Some(f) => {
                let key = Key::Project(f.project_id.clone());
                named.entry(key.clone()).or_insert(f);
                key
            }
            None => Key::Path(entry.path.clone()),
        };
        paths
            .entry(key.clone())
            .or_default()
            .push(entry.path.as_str());
        files.entry(key).or_default().insert(entry.sha256.as_str());
    }
    Side {
        files,
        named,
        paths,
    }
}

fn file_name(path: &str) -> &str {
    path.rsplit('/').next().unwrap_or(path)
}

fn change(key: &Key, before: Option<&Found>, after: Option<&Found>) -> Change {
    let found = after.or(before);
    let title = match (found.and_then(|f| f.title.as_deref()), key) {
        (Some(title), _) => title.to_owned(),
        (None, Key::Path(path)) => file_name(path).to_owned(),
        (None, Key::Project(_)) => String::new(),
    };
    let number = |f: Option<&Found>| {
        f.and_then(|f| f.version_number.as_deref())
            .map(|n| line(n, 64))
            .filter(|n| !n.is_empty())
    };
    Change {
        title: line(&title, MAX_TITLE),
        icon: found
            .and_then(|f| f.icon.clone())
            .filter(|i| i.starts_with("https://") && i.len() <= 2048),
        from: number(before),
        to: number(after),
        paths: Vec::new(),
        optional: false,
    }
}

/// What going from `before` to `after` changes; `game` and `loader` are the
/// values before and after, when the caller knows them.
pub async fn between<C: Catalog>(
    catalog: &C,
    before: &[PackEntry],
    after: &[PackEntry],
    game: (Option<&str>, Option<&str>),
    loader: (Option<String>, Option<String>),
) -> LauncherResult<Changes> {
    let hashes: BTreeSet<String> = before
        .iter()
        .chain(after)
        .map(|e| e.sha256.to_ascii_lowercase())
        .filter(|h| h.len() == 64 && h.bytes().all(|b| b.is_ascii_hexdigit()))
        .collect();
    let hashes: Vec<String> = hashes.into_iter().collect();
    let mut found = BTreeMap::new();
    for chunk in hashes.chunks(LOOKUP) {
        for f in catalog.lookup(chunk).await? {
            found.insert(f.hash.clone(), f);
        }
    }
    let lower = |list: &[PackEntry]| -> Vec<PackEntry> {
        list.iter()
            .map(|e| PackEntry {
                path: e.path.clone(),
                sha256: e.sha256.to_ascii_lowercase(),
            })
            .collect()
    };
    let (before, after) = (lower(before), lower(after));
    let (old, new) = (side(&before, &found), side(&after, &found));
    let mut changes = Changes::default();
    for (key, files) in &new.files {
        match old.files.get(key) {
            None => {
                changes.added_count += 1;
                if changes.added.len() < MAX_LISTED {
                    let mut added = change(key, None, new.named.get(key).copied());
                    added.paths = new
                        .paths
                        .get(key)
                        .into_iter()
                        .flatten()
                        .filter(|p| super::pack::pickable(p))
                        .map(|p| (*p).to_owned())
                        .collect();
                    changes.added.push(added);
                }
            }
            Some(was) if was != files => {
                changes.updated_count += 1;
                if changes.updated.len() < MAX_LISTED {
                    changes.updated.push(change(
                        key,
                        old.named.get(key).copied(),
                        new.named.get(key).copied(),
                    ));
                }
            }
            Some(_) => {}
        }
    }
    for key in old.files.keys().filter(|k| !new.files.contains_key(*k)) {
        changes.removed_count += 1;
        if changes.removed.len() < MAX_LISTED {
            changes
                .removed
                .push(change(key, old.named.get(key).copied(), None));
        }
    }
    for list in [
        &mut changes.added,
        &mut changes.updated,
        &mut changes.removed,
    ] {
        list.sort_by_cached_key(|c| c.title.to_lowercase());
    }
    if let (Some(from), Some(to)) = game
        && from != to
    {
        changes.game = Some(Moved {
            from: line(from, 64),
            to: line(to, 64),
        });
    }
    if let (Some(from), Some(to)) = loader
        && from != to
    {
        changes.loader = Some(Moved {
            from: line(&from, 64),
            to: line(&to, 64),
        });
    }
    Ok(changes)
}
