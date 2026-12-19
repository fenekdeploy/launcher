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
use std::path::Path;

use serde::{Deserialize, Serialize};

use super::content::{ContentLock, Target};
use super::pack::{PackEntry, PackLock};
use super::{Catalog, Found, line};
use crate::error::{LauncherError, LauncherResult};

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
    /// The player's own mods, which no version of the pack brought.
    pub yours: Vec<Yours>,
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

// ----- the player's own mods -----

/// Own mods listed, at most; more stay as they are.
pub const MAX_YOURS: usize = 100;
/// Own mods whose versions for another Minecraft are looked for, at most.
const MAX_YOURS_ASKED: usize = 40;
/// The largest jar read for its hash.
const MAX_JAR: u64 = 512 * 1024 * 1024;

/// One of the player's own mods, which the pack did not bring: the update
/// leaves it as it is unless the player picks otherwise.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Yours {
    /// As on disk now, relative to the game folder.
    pub path: String,
    pub title: String,
    pub icon: Option<String>,
    /// Why it should not stay as it is: `in_pack` (the new version brings the
    /// same mod, and two copies stop the game), `no_version` (no version for
    /// the new Minecraft), or `newer` (one for it, `to_number`, goes in).
    pub note: Option<&'static str>,
    /// The version for the new Minecraft, with `newer`.
    pub to: Option<String>,
    pub to_number: Option<String>,
    /// What the update window picks at first: `keep`, `off` or `remove`.
    pub pick: &'static str,
}

/// What the player picked for one of their own mods.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct YoursPick {
    /// As on disk, relative to the game folder: a jar in `mods/`.
    pub path: String,
    /// `keep`, `off` or `remove`.
    pub pick: String,
    /// With `keep`: the catalog's version for the new Minecraft that replaces it.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub to: Option<String>,
}

/// Refuses picks that are not jars of `mods/`, too many, or unknown words.
pub fn check_picks(picks: &[YoursPick]) -> LauncherResult<()> {
    let bad = || LauncherError::invalid_input("That value isn’t valid.");
    if picks.len() > MAX_YOURS {
        return Err(bad());
    }
    for pick in picks {
        if !own_jar_path(&pick.path)
            || !matches!(pick.pick.as_str(), "keep" | "off" | "remove")
            || pick
                .to
                .as_deref()
                .is_some_and(|to| pick.pick != "keep" || !super::our_id(to))
        {
            return Err(bad());
        }
    }
    Ok(())
}

/// A turned-on jar right in `mods/`, by a name with no way out of it.
fn own_jar_path(path: &str) -> bool {
    path.strip_prefix("mods/").is_some_and(|name| {
        !name.is_empty()
            && name.len() <= 255
            && name.to_ascii_lowercase().ends_with(".jar")
            && !name.contains(['/', '\\'])
            && name != ".."
            && !name.chars().any(char::is_control)
    })
}

/// The turned-on jars in `mods/` that neither the installed version of the
/// pack nor `after` brought, and are not the launcher's own: the player's,
/// with their hashes.
pub fn own_jars(game: &Path, pack: Option<&PackLock>, after: &[PackEntry]) -> Vec<PackEntry> {
    let brought: BTreeSet<&str> = pack
        .into_iter()
        .flat_map(|p| p.files.iter().chain(&p.overrides))
        .chain(after)
        .map(|e| e.path.as_str())
        .collect();
    let Ok(entries) = std::fs::read_dir(game.join("mods")) else {
        return Vec::new();
    };
    let mut names: Vec<String> = entries
        .filter_map(Result::ok)
        .filter(|e| e.file_type().is_ok_and(|t| t.is_file()))
        .filter_map(|e| e.file_name().into_string().ok())
        .map(|name| format!("mods/{name}"))
        .filter(|path| {
            own_jar_path(path)
                && !brought.contains(path.as_str())
                && !super::content::is_launcher_mod(path)
        })
        .collect();
    names.sort();
    names
        .into_iter()
        .take(MAX_YOURS)
        .filter_map(|path| {
            let sha256 = super::pack::sha256_in(game, &path, MAX_JAR)?;
            Some(PackEntry { path, sha256 })
        })
        .collect()
}

/// What the update does to the player's own mods: one the new version brings
/// too is taken out, and with another Minecraft one is updated for it or, with
/// no version for it, turned off. `target` is the installation after the
/// update, when its Minecraft or loader changes.
pub async fn yours<C: Catalog>(
    catalog: &C,
    own: &[PackEntry],
    after: &[PackEntry],
    lock: &ContentLock,
    target: Option<&Target>,
) -> LauncherResult<Vec<Yours>> {
    if own.is_empty() {
        return Ok(Vec::new());
    }
    let hashes: BTreeSet<String> = own
        .iter()
        .chain(after)
        .map(|e| e.sha256.to_ascii_lowercase())
        .filter(|h| h.len() == 64 && h.bytes().all(|b| b.is_ascii_hexdigit()))
        .collect();
    let hashes: Vec<String> = hashes.into_iter().collect();
    let mut found: BTreeMap<String, Found> = BTreeMap::new();
    for chunk in hashes.chunks(LOOKUP) {
        for f in catalog.lookup(chunk).await? {
            found.insert(f.hash.clone(), f);
        }
    }
    let brought: BTreeSet<&str> = after
        .iter()
        .filter_map(|e| found.get(&e.sha256.to_ascii_lowercase()))
        .map(|f| f.project_id.as_str())
        .collect();
    let mut list = Vec::new();
    let mut asked = 0;
    for entry in own.iter().take(MAX_YOURS) {
        let named = found.get(&entry.sha256.to_ascii_lowercase());
        let locked = lock.at(&entry.path);
        let project = named
            .map(|f| f.project_id.clone())
            .or_else(|| locked.map(|l| l.project_id.clone()));
        let version = named
            .map(|f| f.version_id.clone())
            .or_else(|| locked.map(|l| l.version_id.clone()));
        let title = named
            .and_then(|f| f.title.clone())
            .or_else(|| locked.map(|l| l.title.clone()))
            .filter(|t| !t.trim().is_empty())
            .unwrap_or_else(|| file_name(&entry.path).to_owned());
        let icon = named
            .and_then(|f| f.icon.clone())
            .or_else(|| locked.and_then(|l| l.icon.clone()))
            .filter(|i| i.starts_with("https://") && i.len() <= 2048);
        let mut yours = Yours {
            path: entry.path.clone(),
            title: line(&title, MAX_TITLE),
            icon,
            note: None,
            to: None,
            to_number: None,
            pick: "keep",
        };
        if project.as_deref().is_some_and(|p| brought.contains(p)) {
            yours.note = Some("in_pack");
            yours.pick = "remove";
        } else if let (Some(target), Some(project)) = (target, project.as_deref())
            && super::our_id(project)
            && asked < MAX_YOURS_ASKED
        {
            asked += 1;
            let fits = super::content::fitting(catalog, project, "mod", target).await?;
            match super::content::best(&fits) {
                None => {
                    yours.note = Some("no_version");
                    yours.pick = "off";
                }
                Some(best) if version.as_deref() != Some(best.id.as_str()) => {
                    yours.note = Some("newer");
                    yours.to = Some(best.id.clone());
                    yours.to_number = Some(line(&best.number, 64)).filter(|n| !n.is_empty());
                }
                Some(_) => {}
            }
        }
        list.push(yours);
    }
    list.sort_by_cached_key(|y| y.title.to_lowercase());
    Ok(list)
}
