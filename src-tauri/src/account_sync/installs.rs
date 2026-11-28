//! Installations between devices: a recipe, never the files.
//!
//! A recipe names the game version, the mod loader and the catalog's versions
//! the player added (mods, resource packs, shaders). Another device makes the
//! installation from it and downloads every file from the catalog, checked as
//! any catalog download. Files the player put in by hand, configs, worlds and
//! anything that starts code (Java arguments, own jars, scripts) are never in a
//! recipe. The recipe's key is the ID of the installation it was first made
//! from, so every device updates the same one.

use std::collections::BTreeMap;
use std::path::Path;

use serde::{Deserialize, Serialize};

use serde_json::Value;

use super::{Change, Kind, Mirror, key_ok, value_ok};
use crate::loader::{LoaderChoice, valid_version};

/// Catalog versions one recipe holds at most.
pub const MAX_ITEMS: usize = 1000;
/// Installations one account carries at most; more stay on their device.
pub const MAX_INSTALLS: usize = 200;
/// The installation's name, in characters.
pub const MAX_NAME: usize = 64;
const LINKS_FILE: &str = "installs.json";

/// A catalog version in a recipe.
#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct Item {
    pub project: String,
    pub version: String,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct Recipe {
    pub name: String,
    /// The game version.
    pub version: String,
    pub loader: Option<LoaderChoice>,
    pub items: Vec<Item>,
}

/// A catalog ID: what Modrinth and CurseForge give, and nothing a path or a
/// command could hold.
fn id_ok(id: &str) -> bool {
    (1..=64).contains(&id.len())
        && id
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || b == b'-' || b == b'_' || b == b'.')
        && !id.starts_with('.')
}

impl Recipe {
    /// Within the bounds, or junk.
    pub fn sound(&self) -> bool {
        super::clean_name(&self.name).as_deref() == Some(self.name.as_str())
            && self.name.chars().count() <= MAX_NAME
            && valid_version(&self.version)
            && self
                .loader
                .as_ref()
                .is_none_or(|l| valid_version(&l.version))
            && self.items.len() <= MAX_ITEMS
            && self
                .items
                .iter()
                .all(|i| id_ok(&i.project) && id_ok(&i.version))
    }

    /// From a value of the service, when it is a sound recipe.
    pub fn from_value(value: &serde_json::Value) -> Option<Self> {
        serde_json::from_value::<Self>(value.clone())
            .ok()
            .filter(Self::sound)
    }

    /// The catalog versions in `self` whose project `other` does not have.
    pub fn added_to<'a>(&'a self, other: &Self) -> Vec<&'a Item> {
        self.items
            .iter()
            .filter(|i| !other.items.iter().any(|o| o.project == i.project))
            .collect()
    }
}

/// Which installation here each recipe is: the recipe's key (the first
/// installation's ID) to this device's installation ID. An installation made
/// here is its own key. Kept in `sync/installs.json` with each recipe as the
/// last round found it here. Lost, the recipes made here before are made
/// once more.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct Links {
    #[serde(default)]
    pub keys: BTreeMap<String, String>,
    /// By key: the recipe of the installation here at the end of the last
    /// round, to tell what the player changed here since.
    #[serde(default)]
    pub last: BTreeMap<String, Recipe>,
    /// By installation here: the device whose recipe made it, for the
    /// "Came from" note.
    #[serde(default)]
    pub from: BTreeMap<String, String>,
}

impl Links {
    pub fn load(dir: &Path) -> Self {
        crate::icons::read_small(&dir.join(LINKS_FILE), 1024 * 1024)
            .and_then(|b| serde_json::from_slice::<Self>(&b).ok())
            .unwrap_or_default()
    }

    pub fn save(&self, dir: &Path) -> std::io::Result<()> {
        std::fs::create_dir_all(dir)?;
        let bytes = serde_json::to_vec(self).unwrap_or_default();
        crate::storage::atomic::write_private(&dir.join(LINKS_FILE), &bytes)
    }

    /// Forgets which installations here came from which recipe.
    pub fn forget(dir: &Path) {
        let _ = std::fs::remove_file(dir.join(LINKS_FILE));
    }

    /// The key a local installation goes by.
    pub fn key_of(&self, local: &str) -> String {
        self.keys
            .iter()
            .find(|(_, l)| l.as_str() == local)
            .map_or_else(|| local.to_owned(), |(k, _)| k.clone())
    }

    /// The local installation of a key.
    pub fn local_of(&self, key: &str) -> Option<&str> {
        self.keys.get(key).map(String::as_str)
    }
}

/// The recipes among the mirror's items, by key; junk is left out.
pub fn in_mirror(mirror: &Mirror) -> BTreeMap<String, Recipe> {
    let prefix = format!("{}/", Kind::Install.name());
    mirror
        .items
        .iter()
        .filter_map(|(key, value)| {
            let key = key.strip_prefix(&prefix)?;
            Some((key.to_owned(), Recipe::from_value(value)?))
        })
        .collect()
}

/// What a round does with installations.
#[derive(Debug, Default, PartialEq)]
pub struct Plan {
    /// Sent: recipes changed here, and `None` for installations removed here.
    pub changes: Vec<Change>,
    /// Made here: recipes of other devices with no installation here, by key.
    pub make: Vec<(String, Recipe)>,
    /// Catalog versions another device added, by the installation here.
    pub add: Vec<(String, Vec<Item>)>,
}

/// `account` with what the player changed here since `last`: the fields
/// changed here, the items added or changed here, without the items removed
/// here. An item another device added stays.
fn merged(account: &Recipe, last: &Recipe, here: &Recipe) -> Recipe {
    let pick = |a: &String, l: &String, h: &String| if h == l { a.clone() } else { h.clone() };
    let mut items: BTreeMap<&str, &str> = account
        .items
        .iter()
        .map(|i| (i.project.as_str(), i.version.as_str()))
        .collect();
    for gone in last
        .items
        .iter()
        .filter(|l| !here.items.iter().any(|h| h.project == l.project))
    {
        items.remove(gone.project.as_str());
    }
    for item in here.items.iter().filter(|h| !last.items.contains(h)) {
        items.insert(&item.project, &item.version);
    }
    Recipe {
        name: pick(&account.name, &last.name, &here.name),
        version: pick(&account.version, &last.version, &here.version),
        loader: if here.loader == last.loader {
            account.loader.clone()
        } else {
            here.loader.clone()
        },
        items: items
            .into_iter()
            .take(MAX_ITEMS)
            .map(|(p, v)| Item {
                project: p.to_owned(),
                version: v.to_owned(),
            })
            .collect(),
    }
}

/// The round for installations. `here` holds this device's installations'
/// recipes by local ID, `before` the account's recipes at the last round and
/// `after` the account's now.
///
/// - Changed here since the last round: the change goes to the account,
///   merged with what other devices added.
/// - Removed here: the recipe is removed from the account. Nothing removed
///   elsewhere removes an installation here.
/// - New elsewhere, with no installation here: it is made here.
/// - Removed elsewhere: the installation here stays, and is sent again only
///   when the player changes it here.
/// - Catalog versions another device added: added here. A version changed
///   elsewhere, or a game version or loader, is left as it is here.
pub fn plan(
    links: &Links,
    here: &BTreeMap<String, Recipe>,
    before: &BTreeMap<String, Recipe>,
    after: &BTreeMap<String, Recipe>,
) -> Plan {
    let mut plan = Plan::default();
    let here_by_key: BTreeMap<String, (&str, &Recipe)> = here
        .iter()
        .filter(|(local, recipe)| key_ok(local) && recipe.sound())
        .map(|(local, recipe)| (links.key_of(local), (local.as_str(), recipe)))
        .filter(|(key, _)| key_ok(key))
        .collect();

    for (key, (_, recipe)) in &here_by_key {
        let account = after.get(key);
        let last = links.last.get(key);
        let wanted = match (account, last) {
            (_, Some(last)) if last == *recipe => continue,
            (Some(account), Some(last)) => merged(account, last, recipe),
            _ => (*recipe).clone(),
        };
        if account == Some(&wanted) || (account.is_none() && after.len() >= MAX_INSTALLS) {
            continue;
        }
        if let Ok(value) = serde_json::to_value(&wanted)
            && value_ok(Kind::Install, key, &value)
        {
            plan.changes.push(Change {
                kind: Kind::Install,
                key: key.clone(),
                value: Some(value),
            });
        }
    }

    for key in links.last.keys() {
        let local = links.local_of(key).unwrap_or(key);
        if !here.contains_key(local) && after.contains_key(key) && key_ok(key) {
            plan.changes.push(Change {
                kind: Kind::Install,
                key: key.clone(),
                value: None,
            });
        }
    }

    for (key, recipe) in after {
        if let Some((local, mine)) = here_by_key.get(key) {
            let known = before.get(key);
            let new: Vec<Item> = recipe
                .added_to(mine)
                .into_iter()
                .filter(|i| known.is_none_or(|k| !k.items.contains(i)))
                .filter(|i| {
                    links
                        .last
                        .get(key)
                        .is_none_or(|l| !l.items.iter().any(|o| o.project == i.project))
                })
                .cloned()
                .collect();
            if !new.is_empty() {
                plan.add.push(((*local).to_owned(), new));
            }
        } else if !links.last.contains_key(key) && links.local_of(key).is_none() {
            plan.make.push((key.clone(), recipe.clone()));
        }
    }
    plan
}

/// A recipe as an item value.
pub fn value_of(recipe: &Recipe) -> Option<Value> {
    serde_json::to_value(recipe).ok()
}

/// The recipes here by key, as [`Links::last`] keeps them.
pub fn by_key(links: &Links, here: &BTreeMap<String, Recipe>) -> BTreeMap<String, Recipe> {
    here.iter()
        .filter(|(local, recipe)| key_ok(local) && recipe.sound())
        .map(|(local, recipe)| (links.key_of(local), recipe.clone()))
        .filter(|(key, _)| key_ok(key))
        .collect()
}
