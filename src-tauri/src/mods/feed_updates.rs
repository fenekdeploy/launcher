//! Updates of the player's own installations, as cards of the feed.
//!
//! One card per installation with newer versions of its mods, resource packs
//! and shaders, or of the modpack it was made from. They are found in the
//! background after the feed shows, never holding it up:
//!
//! - only installations played in the last 30 days;
//! - one installation at most every 6 hours, 10 per round, 2 at a time;
//! - what was found is kept in `feed-updates.json`, so the next start shows
//!   the cards at once; a new mod, another game version or loader makes the
//!   installation's last check stale (its fingerprint changes);
//! - offline, or when the catalog fails, nothing is found and nothing is said.
//!
//! The same file keeps what the player hid: the versions offered when they
//! chose "Hide until newer ones come", and the installations they chose
//! "Don't show for this installation" for. What a pack brought is updated
//! with the pack, so its files are not offered one by one.

use std::collections::{BTreeMap, BTreeSet, HashSet};
use std::fs;
use std::sync::Mutex;
use std::sync::atomic::{AtomicBool, Ordering};

use chrono::{DateTime, Utc};
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};

use super::Catalog;
use super::content::{self, Identified, LockedItem, UpdateOffer, rollback};
use crate::error::LauncherResult;
use crate::state::AppState;
use crate::storage::document::SCHEMA_VERSION;
use crate::storage::models::InstanceFile;
use crate::storage::paths::{DataRoot, InstanceId};
use crate::sync::lock;

/// Sent with the cards when a round of checks is over.
pub const EVENT: &str = "feed://mod-updates";
const FILE: &str = "feed-updates.json";
const RECENT_DAYS: i64 = 30;
const EVERY_SECS: i64 = 6 * 3600;
const PER_ROUND: usize = 10;
const AT_ONCE: usize = 2;
/// Offers kept per installation (as many as one check makes).
const MAX_UPDATES: usize = 300;
const MAX_HIDDEN: usize = 600;
const MAX_MUTED: usize = 1000;
const MAX_CHECKED: usize = 200;
const MAX_TEXT: usize = 200;
/// Names of a content folder that go into the fingerprint.
const MAX_NAMES: usize = 5000;
const MAX_FILE_BYTES: u64 = 8 * 1024 * 1024;
/// Codes are asked again at most this often: an owner's update
/// reaches a friend's feed this soon, whatever the 6 hours of the rest.
const CODES_EVERY_SECS: i64 = 15 * 60;

/// A newer version of one file of an installation.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ModUpdate {
    /// The file now, relative to the game folder.
    pub path: String,
    pub project_id: String,
    pub title: String,
    pub icon: Option<String>,
    pub from_number: String,
    pub to_version_id: String,
    pub to_number: String,
}

/// A newer version of the modpack an installation was made from.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct PackUpdate {
    pub project_id: String,
    pub title: String,
    pub icon: Option<String>,
    pub from_number: String,
    pub to_version_id: String,
    pub to_number: String,
    /// The code the pack came by, as the player sees it: its
    /// versions are numbered by when they were shared, so none is shown.
    #[serde(default)]
    pub code: Option<String>,
}

/// Where share codes lead now, by their kept form (`share::read_code`);
/// `None` for a code that leads nowhere.
pub type Leads = std::collections::HashMap<String, Option<super::share::Share>>;

/// One installation's card.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct UpdatesCard {
    pub instance_id: InstanceId,
    /// When these offers were first found (or the files kept), in seconds.
    pub found_at: i64,
    pub updates: Vec<ModUpdate>,
    pub pack: Option<PackUpdate>,
    /// The files before an update are kept since then (seconds): "Undo".
    pub kept_at: Option<i64>,
}

/// What hiding a card hides.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum HideScope {
    /// The versions it offers now; newer ones show it again.
    Versions,
    /// Every card of the installation.
    Instance,
}

#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
struct Checked {
    at: i64,
    fingerprint: String,
    found_at: i64,
    #[serde(default)]
    updates: Vec<ModUpdate>,
    #[serde(default)]
    pack: Option<PackUpdate>,
}

#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
struct Store {
    schema_version: u64,
    /// By installation ID.
    #[serde(default)]
    checked: BTreeMap<String, Checked>,
    /// Version IDs no longer shown, by installation ID.
    #[serde(default)]
    hidden: BTreeMap<String, BTreeSet<String>>,
    /// Installations without these cards.
    #[serde(default)]
    muted: BTreeSet<String>,
}

/// One round at a time; the store is read and written by one at a time.
static CHECKING: AtomicBool = AtomicBool::new(false);
/// When codes were last asked, in seconds.
static CODES_ASKED: std::sync::atomic::AtomicI64 = std::sync::atomic::AtomicI64::new(0);
static STORE: Mutex<()> = Mutex::new(());

fn now() -> i64 {
    Utc::now().timestamp()
}

fn clip(text: &str) -> String {
    // Control and direction characters go; the interface isolates the rest.
    let clean: String = text
        .chars()
        .filter(|c| {
            !c.is_control()
                && !matches!(c, '\u{200e}' | '\u{200f}' | '\u{061c}' | '\u{202a}'..='\u{202e}' | '\u{2066}'..='\u{2069}')
        })
        .collect();
    clean.chars().take(MAX_TEXT).collect()
}

fn load(root: &DataRoot) -> Store {
    use crate::storage::document::{Loaded, load_limited};
    let path = root.path().join(FILE);
    let mut store = match load_limited::<Store>(&path, None, MAX_FILE_BYTES) {
        Ok(Loaded::Valid(store) | Loaded::RecoveredFromBackup { value: store, .. }) => store,
        _ => Store::default(),
    };
    store.schema_version = SCHEMA_VERSION;
    // Bounded, whatever the file says.
    while store.checked.len() > MAX_CHECKED {
        store.checked.pop_first();
    }
    for checked in store.checked.values_mut() {
        checked.updates.truncate(MAX_UPDATES);
    }
    while store.hidden.len() > MAX_CHECKED {
        store.hidden.pop_first();
    }
    for hidden in store.hidden.values_mut() {
        while hidden.len() > MAX_HIDDEN {
            hidden.pop_first();
        }
    }
    while store.muted.len() > MAX_MUTED {
        store.muted.pop_first();
    }
    store
}

fn save(root: &DataRoot, store: &Store) {
    let _ = crate::storage::document::save(&root.path().join(FILE), store, None);
}

/// Played within the last 30 days.
fn recent(instance: &InstanceFile, at: DateTime<Utc>) -> bool {
    instance
        .last_played_at
        .is_some_and(|played| at - played <= chrono::Duration::days(RECENT_DAYS))
}

/// What the check of an installation depends on: its game version and
/// loader, its content lock and the names in its content folders.
pub fn fingerprint(root: &DataRoot, instance: &InstanceFile) -> String {
    let mut hash = Sha256::new();
    hash.update(instance.version_id.as_bytes());
    if let Some(loader) = &instance.loader {
        hash.update(b"\0");
        hash.update(loader.kind.as_str().as_bytes());
        hash.update(b"\0");
        hash.update(loader.version.as_bytes());
    }
    let lock = root.instance_dir(instance.id).join("content.lock.json");
    if let Ok(meta) = fs::metadata(&lock) {
        hash.update(b"\0lock\0");
        hash.update(meta.len().to_le_bytes());
        if let Ok(modified) = meta.modified()
            && let Ok(since) = modified.duration_since(std::time::UNIX_EPOCH)
        {
            hash.update(since.as_nanos().to_le_bytes());
        }
    }
    let game = root.game_dir(instance.id);
    for folder in ["mods", "resourcepacks", "shaderpacks"] {
        hash.update(b"\0folder\0");
        hash.update(folder.as_bytes());
        let mut names: Vec<String> = fs::read_dir(game.join(folder))
            .map(|entries| {
                entries
                    .filter_map(Result::ok)
                    .filter_map(|e| e.file_name().to_str().map(str::to_owned))
                    .take(MAX_NAMES)
                    .collect()
            })
            .unwrap_or_default();
        names.sort();
        for name in names {
            hash.update(b"\0");
            hash.update(name.as_bytes());
        }
    }
    hex::encode(hash.finalize())
}

/// What a check shows, without what the player hid.
fn shown(
    checked: &Checked,
    hidden: Option<&BTreeSet<String>>,
) -> (Vec<ModUpdate>, Option<PackUpdate>) {
    let hides = |id: &str| hidden.is_some_and(|h| h.contains(id));
    (
        checked
            .updates
            .iter()
            .filter(|u| !hides(&u.to_version_id))
            .cloned()
            .collect(),
        checked.pack.clone().filter(|p| !hides(&p.to_version_id)),
    )
}

/// A new check's record: it keeps when its offers were first found while
/// they stay the same.
fn merged(
    before: Option<&Checked>,
    at: i64,
    fingerprint: String,
    updates: Vec<ModUpdate>,
    pack: Option<PackUpdate>,
) -> Checked {
    let offered = |updates: &[ModUpdate], pack: &Option<PackUpdate>| -> BTreeSet<String> {
        updates
            .iter()
            .map(|u| u.to_version_id.clone())
            .chain(pack.iter().map(|p| p.to_version_id.clone()))
            .collect()
    };
    let found_at = match before {
        Some(b) if offered(&b.updates, &b.pack) == offered(&updates, &pack) => b.found_at,
        _ => at,
    };
    Checked {
        at,
        fingerprint,
        found_at,
        updates,
        pack,
    }
}

/// The cards of the player's installations, newest first. Reads files.
pub fn cards(state: &AppState) -> Vec<UpdatesCard> {
    if !state.settings().feed.mod_updates {
        return Vec::new();
    }
    let Some(root) = state.data_root() else {
        return Vec::new();
    };
    let store = {
        let _guard = lock(&STORE);
        load(&root)
    };
    let at = Utc::now();
    let mut cards = Vec::new();
    for id in state.instance_ids() {
        let key = id.to_string();
        if store.muted.contains(&key) {
            continue;
        }
        let Some(instance) = state.instance(id) else {
            continue;
        };
        let kept_at = rollback::kept(&root, id);
        let (updates, pack, found_at) = match store.checked.get(&key) {
            Some(checked)
                if recent(&instance, at)
                    && checked.fingerprint == fingerprint(&root, &instance) =>
            {
                let (updates, pack) = shown(checked, store.hidden.get(&key));
                (updates, pack, checked.found_at)
            }
            _ => (Vec::new(), None, 0),
        };
        if updates.is_empty() && pack.is_none() && kept_at.is_none() {
            continue;
        }
        cards.push(UpdatesCard {
            instance_id: id,
            found_at: found_at.max(kept_at.unwrap_or(0)),
            updates,
            pack,
            kept_at,
        });
    }
    cards.sort_by_key(|c| std::cmp::Reverse(c.found_at));
    cards
}

/// The installations to check now, the last played first.
fn due(state: &AppState, root: &DataRoot) -> Vec<(InstanceFile, String)> {
    let store = {
        let _guard = lock(&STORE);
        load(root)
    };
    let at = Utc::now();
    let mut due: Vec<(InstanceFile, String)> = state
        .instance_ids()
        .into_iter()
        .filter_map(|id| state.instance(id))
        .filter(|i| recent(i, at) && !store.muted.contains(&i.id.to_string()))
        .filter_map(|instance| {
            let print = fingerprint(root, &instance);
            let stale = store
                .checked
                .get(&instance.id.to_string())
                .is_none_or(|c| c.fingerprint != print || at.timestamp() - c.at >= EVERY_SECS);
            stale.then_some((instance, print))
        })
        .collect();
    due.sort_by_key(|d| std::cmp::Reverse(d.0.last_played_at));
    due.truncate(PER_ROUND);
    due
}

fn title_of(
    path: &str,
    lock: &[&LockedItem],
    identified: &[Identified],
) -> (String, Option<String>, String) {
    let on = path.strip_suffix(".disabled").unwrap_or(path);
    if let Some(item) = lock.iter().find(|i| i.path == on) {
        return (
            item.title.clone(),
            item.icon.clone(),
            item.version_number.clone(),
        );
    }
    if let Some(found) = identified.iter().find(|i| i.path == path) {
        return (
            found
                .title
                .clone()
                .unwrap_or_else(|| file_name(path).to_owned()),
            found.icon.clone(),
            found.version_number.clone().unwrap_or_default(),
        );
    }
    (file_name(path).to_owned(), None, String::new())
}

fn file_name(path: &str) -> &str {
    path.rsplit('/').next().unwrap_or(path)
}

/// The offers of one installation, as the card shows them, and a newer
/// version of its modpack.
pub async fn check<C: Catalog>(
    catalog: &C,
    root: &DataRoot,
    instance: &InstanceFile,
    identified: &[Identified],
    leads: &Leads,
) -> LauncherResult<(Vec<ModUpdate>, Option<PackUpdate>)> {
    let mut lock_file = content::load_lock(root, instance.id);
    content::follow_joins(catalog, &mut lock_file).await;
    let target = content::Target::of(instance);
    let offers: Vec<UpdateOffer> = content::updates(
        catalog,
        &target,
        &lock_file,
        identified,
        &root.game_dir(instance.id),
    )
    .await?;
    // What the pack brought is updated with the pack.
    let packed: HashSet<&str> = lock_file
        .pack
        .iter()
        .flat_map(|p| p.files.iter().chain(&p.overrides).map(|e| e.path.as_str()))
        .collect();
    let items: Vec<&LockedItem> = lock_file.items.iter().collect();
    let updates = offers
        .into_iter()
        .filter(|o| !packed.contains(o.path.strip_suffix(".disabled").unwrap_or(&o.path)))
        .take(MAX_UPDATES)
        .map(|o| {
            let (title, icon, from) = title_of(&o.path, &items, identified);
            ModUpdate {
                path: o.path,
                project_id: o.project_id,
                title: clip(&title),
                icon: icon.map(|i| clip(&i)).filter(|i| i.starts_with("https://")),
                from_number: clip(&from),
                to_version_id: o.to_version_id,
                to_number: clip(&o.to_number),
            }
        })
        .collect();
    // A pack the catalog cannot answer for (offline, or a pack shared by a
    // code it does not know) takes no card, and its mods still do.
    let pack = match &lock_file.pack {
        Some(installed) => pack_offer(catalog, installed, &target.game, leads).await,
        None => None,
    };
    Ok((updates, pack))
}

/// A newer version of an installation's pack, for its card: where its code
/// leads now (from `leads` when asked already), else the newest among the
/// catalog's versions. `None` when there is none or nobody could tell.
async fn pack_offer<C: Catalog>(
    catalog: &C,
    installed: &super::pack::PackLock,
    game: &str,
    leads: &Leads,
) -> Option<PackUpdate> {
    let icon = installed
        .icon
        .as_deref()
        .map(clip)
        .filter(|i| i.starts_with("https://"));
    if let Some(code) = installed.share.as_deref().and_then(super::share::read_code) {
        // "Do not get updates" (stage 5): neither asked for nor offered.
        if installed.unfollowed {
            return None;
        }
        let lead = match leads.get(&code) {
            Some(lead) => lead.clone(),
            None => catalog.lead(&code).await.ok()?,
        }?;
        return (lead.project == installed.project_id && lead.version != installed.version_id)
            .then(|| PackUpdate {
                project_id: installed.project_id.clone(),
                title: clip(&installed.title),
                icon,
                from_number: String::new(),
                to_version_id: lead.version,
                to_number: String::new(),
                code: Some(super::share::shown(&code)),
            });
    }
    match super::pack::newest(catalog, installed, game).await {
        Ok(super::pack::Newest::Newer { version }) => Some(PackUpdate {
            project_id: installed.project_id.clone(),
            title: clip(&installed.title),
            icon,
            from_number: clip(&installed.version_number),
            to_version_id: version.id.clone(),
            to_number: clip(&version.number),
            code: None,
        }),
        _ => None,
    }
}

/// The installations to check whose packs came by a code, with the code,
/// when codes are due to be asked again; each round marks them asked.
fn coded(state: &AppState, root: &DataRoot) -> Vec<(InstanceId, super::pack::PackLock)> {
    let at = Utc::now();
    let asked = CODES_ASKED.load(Ordering::SeqCst);
    if at.timestamp() - asked < CODES_EVERY_SECS {
        return Vec::new();
    }
    let muted = {
        let _guard = lock(&STORE);
        load(root).muted
    };
    let found: Vec<_> = state
        .instance_ids()
        .into_iter()
        .filter_map(|id| state.instance(id))
        .filter(|i| recent(i, at) && !muted.contains(&i.id.to_string()))
        .filter_map(|i| {
            let pack = content::load_lock(root, i.id).pack?;
            // "Do not get updates" (stage 5): not looked for.
            if pack.unfollowed {
                return None;
            }
            pack.share
                .as_deref()
                .and_then(super::share::read_code)
                .map(|_| (i.id, pack))
        })
        .take(MAX_CHECKED)
        .collect();
    CODES_ASKED.store(at.timestamp(), Ordering::SeqCst);
    found
}

/// Writes down the packs found by their codes for installations checked
/// before: the rest of their check stays, and so does when it was made.
fn record_packs(root: &DataRoot, packs: Vec<(InstanceId, Option<PackUpdate>)>) {
    if packs.is_empty() {
        return;
    }
    let _guard = lock(&STORE);
    let mut store = load(root);
    for (id, pack) in packs {
        if let Some(before) = store.checked.get(&id.to_string()).cloned() {
            let mut checked = merged(
                Some(&before),
                now(),
                before.fingerprint.clone(),
                before.updates.clone(),
                pack,
            );
            // The rest is checked on its own schedule.
            checked.at = before.at;
            store.checked.insert(id.to_string(), checked);
        }
    }
    save(root, &store);
}

/// Writes down a round's checks; installations that are gone are forgotten.
fn record(
    state: &AppState,
    root: &DataRoot,
    results: Vec<(InstanceId, String, Vec<ModUpdate>, Option<PackUpdate>)>,
) {
    let _guard = lock(&STORE);
    let mut store = load(root);
    let at = now();
    for (id, print, updates, pack) in results {
        let key = id.to_string();
        let checked = merged(store.checked.get(&key), at, print, updates, pack);
        store.checked.insert(key, checked);
    }
    let alive: HashSet<String> = state
        .instance_ids()
        .iter()
        .map(ToString::to_string)
        .collect();
    store.checked.retain(|id, _| alive.contains(id));
    store.hidden.retain(|id, _| alive.contains(id));
    store.muted.retain(|id| alive.contains(id));
    save(root, &store);
}

/// Hides an installation's card: the versions it offers now, or all of it.
pub fn hide(state: &AppState, id: InstanceId, scope: HideScope) -> LauncherResult<()> {
    let root = state.data_root().ok_or_else(|| {
        crate::error::LauncherError::internal("The launcher’s data folder isn’t available.")
    })?;
    let _guard = lock(&STORE);
    let mut store = load(&root);
    let key = id.to_string();
    match scope {
        HideScope::Instance => {
            store.muted.insert(key);
        }
        HideScope::Versions => {
            let offered: Vec<String> = store
                .checked
                .get(&key)
                .map(|c| {
                    c.updates
                        .iter()
                        .map(|u| u.to_version_id.clone())
                        .chain(c.pack.iter().map(|p| p.to_version_id.clone()))
                        .collect()
                })
                .unwrap_or_default();
            store.hidden.entry(key).or_default().extend(offered);
        }
    }
    save(&root, &store);
    Ok(())
}

/// A friend updated the pack of `code` (stage 6): when an installation
/// here has it and gets its updates, its codes are asked again at once, and
/// its name comes back for the notification.
pub fn code_updated<R: tauri::Runtime>(app: &tauri::AppHandle<R>, code: &str) -> Option<String> {
    use tauri::Manager;
    let state = app.state::<AppState>();
    let root = state.data_root()?;
    let id = state.instance_ids().into_iter().find(|&id| {
        content::load_lock(&root, id).pack.is_some_and(|p| {
            !p.unfollowed
                && p.share
                    .as_deref()
                    .and_then(super::share::read_code)
                    .as_deref()
                    == Some(code)
        })
    })?;
    CODES_ASKED.store(0, Ordering::SeqCst);
    refresh(app);
    content::instance_of(&state, id)
        .ok()
        .map(|(_, instance)| instance.display_name)
}

/// Starts a round of checks in the background, unless one runs, the feed's
/// cards are off or the launcher is offline. Its end sends [`EVENT`].
pub fn refresh<R: tauri::Runtime>(app: &tauri::AppHandle<R>) {
    use tauri::{Emitter, Manager};
    let state = app.state::<AppState>();
    if !state.settings().feed.mod_updates || super::online(&state).is_err() {
        return;
    }
    if CHECKING.swap(true, Ordering::SeqCst) {
        return;
    }
    let app = app.clone();
    tauri::async_runtime::spawn(async move {
        struct Done;
        impl Drop for Done {
            fn drop(&mut self) {
                CHECKING.store(false, Ordering::SeqCst);
            }
        }
        let _done = Done;
        let Some(root) = app.state::<AppState>().data_root() else {
            return;
        };
        let (due, coded) = {
            let (app, root) = (app.clone(), root.clone());
            tauri::async_runtime::spawn_blocking(move || {
                let state = app.state::<AppState>();
                (due(&state, &root), coded(&state, &root))
            })
            .await
            .unwrap_or_default()
        };
        if due.is_empty() && coded.is_empty() {
            return;
        }
        let mods = std::sync::Arc::clone(&app.state::<std::sync::Arc<super::Mods>>());
        // Every code at once; failing, each due pack asks its own.
        let codes: Vec<String> = coded.iter().filter_map(|(_, p)| p.share.clone()).collect();
        let leads = if codes.is_empty() {
            Leads::new()
        } else {
            mods.client.leads(&codes).await.unwrap_or_default()
        };
        // Once a day, each still leading somewhere says again that it has its
        // pack, so its owner's list "Installed by" keeps it (stage 5).
        let now = Utc::now().timestamp();
        for (id, pack) in &coded {
            let leads_on = pack
                .share
                .as_deref()
                .and_then(super::share::read_code)
                .is_some_and(|c| matches!(leads.get(&c), Some(Some(_))));
            if leads_on
                && pack
                    .listed
                    .is_none_or(|at| now - at >= super::share::LISTED_EVERY_SECS)
            {
                super::share::say_listed(&app, *id);
            }
        }
        let checking: HashSet<InstanceId> = due.iter().map(|(i, _)| i.id).collect();
        let results = round(&mods, &root, due, &leads).await;
        // The others' packs from the codes alone: no request more.
        let mut packs = Vec::new();
        for (id, installed) in coded.iter().filter(|(id, _)| !checking.contains(id)) {
            let known = installed
                .share
                .as_deref()
                .and_then(super::share::read_code)
                .is_some_and(|c| leads.contains_key(&c));
            if known {
                packs.push((*id, pack_offer(&mods.client, installed, "", &leads).await));
            }
        }
        {
            let (app, root) = (app.clone(), root.clone());
            let _ = tauri::async_runtime::spawn_blocking(move || {
                record(&app.state::<AppState>(), &root, results);
                record_packs(&root, packs);
            })
            .await;
        }
        let cards = {
            let app = app.clone();
            tauri::async_runtime::spawn_blocking(move || cards(&app.state::<AppState>()))
                .await
                .unwrap_or_default()
        };
        let _ = app.emit(EVENT, cards);
    });
}

/// Checks the installations, two at a time; one that fails is left out.
async fn round(
    mods: &std::sync::Arc<super::Mods>,
    root: &DataRoot,
    due: Vec<(InstanceFile, String)>,
    leads: &Leads,
) -> Vec<(InstanceId, String, Vec<ModUpdate>, Option<PackUpdate>)> {
    use futures_util::stream::{self, StreamExt};
    stream::iter(due)
        .map(|(instance, print)| {
            let mods = std::sync::Arc::clone(mods);
            let root = root.clone();
            async move {
                let files = {
                    let (mods, root, id) =
                        (std::sync::Arc::clone(&mods), root.clone(), instance.id);
                    tauri::async_runtime::spawn_blocking(move || {
                        mods.content.unknown_files(&root, id)
                    })
                    .await
                    .ok()?
                };
                let identified = content::identify(&mods.client, &files).await.ok()?;
                let (updates, pack) = check(&mods.client, &root, &instance, &identified, leads)
                    .await
                    .ok()?;
                Some((instance.id, print, updates, pack))
            }
        })
        .buffer_unordered(AT_ONCE)
        .filter_map(|found| async move { found })
        .collect()
        .await
}

/// The store's path, for tests.
#[cfg(test)]
fn file(root: &DataRoot) -> std::path::PathBuf {
    root.path().join(FILE)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn update(id: &str) -> ModUpdate {
        ModUpdate {
            path: format!("mods/{id}.jar"),
            project_id: format!("p{id}"),
            title: id.to_owned(),
            icon: None,
            from_number: "1".to_owned(),
            to_version_id: id.to_owned(),
            to_number: "2".to_owned(),
        }
    }

    #[test]
    fn a_pack_found_by_its_code_keeps_the_rest_of_the_check() {
        let dir = tempfile::tempdir().unwrap();
        let root = DataRoot::new(dir.path().to_path_buf()).unwrap();
        let id = InstanceId::generate();
        let other = InstanceId::generate();
        let mut store = Store {
            schema_version: SCHEMA_VERSION,
            ..Store::default()
        };
        store.checked.insert(
            id.to_string(),
            merged(None, 100, "f".into(), vec![update("a")], None),
        );
        save(&root, &store);
        record_packs(
            &root,
            vec![(id, Some(pack("v2"))), (other, Some(pack("v3")))],
        );
        let store = load(&root);
        let checked = &store.checked[&id.to_string()];
        assert_eq!(checked.at, 100);
        assert_eq!(checked.fingerprint, "f");
        assert_eq!(checked.updates, vec![update("a")]);
        assert_eq!(checked.pack, Some(pack("v2")));
        assert!(checked.found_at > 100);
        // One never checked waits for its own check.
        assert!(!store.checked.contains_key(&other.to_string()));
        // Taken back, the card's pack goes.
        record_packs(&root, vec![(id, None)]);
        assert_eq!(load(&root).checked[&id.to_string()].pack, None);
    }

    fn pack(id: &str) -> PackUpdate {
        PackUpdate {
            project_id: "pack".to_owned(),
            title: "Pack".to_owned(),
            icon: None,
            from_number: "1".to_owned(),
            to_version_id: id.to_owned(),
            to_number: "2".to_owned(),
            code: None,
        }
    }

    #[test]
    fn found_at_stays_while_the_offers_stay_the_same() {
        let first = merged(None, 100, "f".into(), vec![update("a"), update("b")], None);
        assert_eq!(first.found_at, 100);
        let same = merged(
            Some(&first),
            200,
            "f".into(),
            vec![update("b"), update("a")],
            None,
        );
        assert_eq!(same.found_at, 100);
        assert_eq!(same.at, 200);
        let newer = merged(
            Some(&same),
            300,
            "f".into(),
            vec![update("a"), update("c")],
            None,
        );
        assert_eq!(newer.found_at, 300);
        let with_pack = merged(
            Some(&newer),
            400,
            "f".into(),
            vec![update("a"), update("c")],
            Some(pack("p2")),
        );
        assert_eq!(with_pack.found_at, 400);
    }

    #[test]
    fn hidden_versions_are_left_out_and_newer_ones_show() {
        let checked = merged(
            None,
            1,
            "f".into(),
            vec![update("a"), update("b")],
            Some(pack("p2")),
        );
        let hidden: BTreeSet<String> = ["a".to_owned(), "p2".to_owned()].into();
        let (updates, pack_shown) = shown(&checked, Some(&hidden));
        assert_eq!(updates, vec![update("b")]);
        assert_eq!(pack_shown, None);
        let (all, pack_all) = shown(&checked, None);
        assert_eq!(all.len(), 2);
        assert!(pack_all.is_some());
    }

    #[test]
    fn a_damaged_or_huge_store_reads_as_bounded() {
        let temp = tempfile::tempdir().unwrap();
        let root = DataRoot::new(temp.path().to_path_buf()).unwrap();
        fs::write(file(&root), "{not json").unwrap();
        assert_eq!(load(&root).checked.len(), 0);
        let mut store = Store {
            schema_version: SCHEMA_VERSION,
            ..Store::default()
        };
        for n in 0..(MAX_CHECKED + 5) {
            store.checked.insert(
                format!("{n:05}"),
                Checked {
                    updates: (0..if n % 50 == 0 { MAX_UPDATES + 3 } else { 2 })
                        .map(|u| update(&u.to_string()))
                        .collect(),
                    ..Checked::default()
                },
            );
        }
        store.muted = (0..MAX_MUTED + 5).map(|n| n.to_string()).collect();
        save(&root, &store);
        let read = load(&root);
        assert_eq!(read.checked.len(), MAX_CHECKED);
        assert!(
            read.checked
                .values()
                .all(|c| c.updates.len() <= MAX_UPDATES)
        );
        assert!(
            read.checked
                .values()
                .any(|c| c.updates.len() == MAX_UPDATES)
        );
        assert_eq!(read.muted.len(), MAX_MUTED);
    }

    #[test]
    fn titles_are_cleaned_and_bounded() {
        assert_eq!(clip("Iris\u{202e}\u{0007}\u{2066} Shaders"), "Iris Shaders");
        assert_eq!(clip(&"x".repeat(500)).len(), MAX_TEXT);
    }
}
