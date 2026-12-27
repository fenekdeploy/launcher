//! Worlds between the player's devices: after the round, each world
//! of an installation sync carries goes to the player's cloud when it changed
//! here, and comes from it when it changed on another device.
//!
//! - A `world` item names a world by a random key: the installation's recipe
//!   key, the world's folder, its file list in the cloud
//!   ([`super::worlds::send_list`]) and the device that sent it.
//! - Each device keeps, as a pin in the backup store, the world as it last
//!   sent or took it. Changed here is "differs from the pin"; changed
//!   elsewhere is "the item names another list than the one taken".
//! - Changed on both sides (played on two devices without a network), nothing
//!   is lost: the other device's version comes in beside it as a copy, and
//!   this one goes as the latest. The copy is a world of its own from then on.
//! - A world in a game that runs is left alone, and marked open on the sync
//!   service while it runs. Before another device's version replaces a world,
//!   the world goes to the backups.
//! - A version no world names any more leaves the cloud after a week
//!   ([`clean_cloud`]).
//! - A world removed here is removed from the account; one removed elsewhere
//!   stays here and goes again as a new world. A world the player keeps on
//!   this device only ([`Kept::never`]) is never sent.

use std::collections::{BTreeMap, BTreeSet};
use std::path::{Path, PathBuf};

use serde::{Deserialize, Serialize};
use serde_json::json;

use super::worlds::{self, Blobs, CloudProblem};
use super::{Change, Client, DeviceId, Kind, Mirror, Opened, Problem, device_id_ok, key_ok};
use crate::backup::store::{Origin, Reason, Scope, Snapshot, SnapshotInfo, Store};
use crate::storage::paths::InstanceId;

/// What this device keeps about the account's worlds, in `sync/`.
pub const KEPT_FILE: &str = "worlds.json";
/// The `cloud` item that says where the account's worlds are.
pub const CLOUD_KEY: &str = "worlds";

/// A `world` item's value.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct WorldValue {
    /// The recipe key of the installation it belongs to.
    pub install: String,
    /// Its folder in `saves` on the device that sent it.
    pub folder: String,
    /// The SHA-256 of its file list in the cloud.
    pub list: String,
    /// The bytes of its files.
    pub bytes: u64,
    /// The device that sent this version.
    pub device: String,
}

fn hex64(s: &str) -> bool {
    s.len() == 64
        && s.bytes()
            .all(|b| b.is_ascii_digit() || (b'a'..=b'f').contains(&b))
}

fn folder_ok(folder: &str) -> bool {
    crate::backup::store::valid_world_name(folder)
        && !folder.starts_with('.')
        && folder.len() <= 255
        && folder != crate::bisect::world::COPY
}

impl WorldValue {
    pub fn sound(&self) -> bool {
        key_ok(&self.install)
            && folder_ok(&self.folder)
            && hex64(&self.list)
            && self.bytes <= worlds::MAX_WORLD
            && device_id_ok(&self.device)
    }
}

/// A world here that has a key.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Link {
    pub install: String,
    pub folder: String,
    /// The list this device last sent or took.
    pub list: String,
}

#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct Kept {
    /// World keys to the worlds here.
    pub links: BTreeMap<String, Link>,
    /// Worlds kept on this device only, as `<install key>/<folder>`, and the
    /// keys of the account's worlds not taken here.
    pub never: BTreeSet<String>,
    /// Copies made when a world changed on two devices: `<install
    /// key>/<folder>` to the device the copy's version came from.
    pub copies: BTreeMap<String, String>,
    /// Worlds this device marked open on the service.
    pub open: BTreeSet<String>,
    /// What this device sent but the service has not taken yet: sent again
    /// first, and the account's value until then.
    pub pending: BTreeMap<String, Option<WorldValue>>,
    /// The version of the account each of `pending` was made from: another one
    /// there now came from another device meanwhile.
    pub based: BTreeMap<String, String>,
    /// Worlds to send again under their own keys: the account's data was erased,
    /// not the worlds removed.
    pub again: BTreeSet<String>,
    /// Lists in the cloud this device put another version in place of, and when.
    pub old: BTreeMap<String, i64>,
    /// When the cloud was last cleaned.
    pub cleaned: i64,
}

/// How long a version of a world no world names any more stays in the cloud, in
/// seconds: another device may still be taking it.
const OLD_KEPT: i64 = 7 * 86_400;
/// Between two cleanings of the cloud: each reads every list there.
const CLEAN_EVERY: i64 = 86_400;

/// Marks the worlds linked here that the account no longer has to go there again
/// as the same worlds, after a read of everything.
pub fn send_again(dir: &Path, mirror: &Mirror) {
    let mut kept = Kept::load(dir);
    let account = in_mirror(mirror);
    let gone: BTreeSet<String> = kept
        .links
        .keys()
        .filter(|key| !account.contains_key(*key))
        .cloned()
        .collect();
    if gone != kept.again {
        kept.again = gone;
        let _ = kept.save(dir);
    }
}

/// Removes from the cloud the versions of worlds this device replaced over a
/// week ago, at most once a day. Whether it looked.
pub async fn clean_cloud(
    dir: &Path,
    store: &Store,
    blobs: &dyn Blobs,
    now: i64,
) -> Result<bool, CloudProblem> {
    let mut kept = Kept::load(dir);
    // A clock set back does not stop it for good.
    if (0..CLEAN_EVERY).contains(&(now - kept.cleaned)) {
        return Ok(false);
    }
    let mut named: BTreeSet<String> = in_mirror(&Mirror::load(dir))
        .into_values()
        .map(|w| w.list)
        .collect();
    named.extend(kept.links.values().map(|l| l.list.clone()));
    named.extend(kept.pending.values().flatten().map(|w| w.list.clone()));
    // A world that is as it was before is no old version.
    kept.old.retain(|list, _| !named.contains(list));
    let ripe: BTreeSet<String> = kept
        .old
        .iter()
        .filter(|(_, since)| now - **since >= OLD_KEPT)
        .map(|(list, _)| list.clone())
        .collect();
    if ripe.is_empty() {
        return Ok(false);
    }
    let gone = worlds::clean(store, &ripe, blobs).await?;
    kept.old.retain(|list, _| !gone.contains(list));
    kept.cleaned = now;
    let _ = kept.save(dir);
    Ok(true)
}

impl Kept {
    pub fn load(dir: &Path) -> Self {
        crate::icons::read_small(&dir.join(KEPT_FILE), 4 * 1024 * 1024)
            .and_then(|bytes| serde_json::from_slice(&bytes).ok())
            .unwrap_or_default()
    }

    pub fn save(&self, dir: &Path) -> crate::error::LauncherResult<()> {
        let bytes = serde_json::to_vec(self).unwrap_or_default();
        std::fs::create_dir_all(dir)
            .and_then(|()| crate::storage::atomic::write_private(&dir.join(KEPT_FILE), &bytes))
            .map_err(|e| crate::error::LauncherError::from_io(&e, "Saving sync data"))
    }
}

/// Forgets the worlds' links of this device and the pins that kept their
/// files; the worlds themselves stay where they are.
pub fn forget(dir: &Path, store: Option<&Store>) {
    let kept = Kept::load(dir);
    if let Some(store) = store {
        for key in kept.links.keys().chain(kept.pending.keys()) {
            if super::world_key_ok(key) {
                store.unpin(&pin_of(key));
                store.unpin(&sending_pin_of(key));
            }
        }
    }
    let _ = std::fs::remove_file(dir.join(KEPT_FILE));
}

/// The installations and games of this device, as the worlds' round sees them.
pub trait Shelf: Send {
    /// The installations sync carries: recipe key to the installation and its
    /// game folder.
    fn installs(&self) -> BTreeMap<String, (InstanceId, PathBuf)>;
    /// The installation whose game runs now.
    fn playing(&self) -> Option<InstanceId>;
    /// Backs a world up before another version replaces it; false stops the
    /// replace.
    fn back_up(&mut self, instance: InstanceId, folder: &str) -> bool;
    /// Holds the installation while a world is written into it, so its game
    /// cannot start meanwhile; `None` when something else holds it now.
    fn hold(&self, instance: InstanceId) -> Option<Box<dyn Send>>;
    /// The account's access token as it is now: worlds may take longer to go
    /// than a token lives.
    fn token(&self) -> super::cloud::Boxed<'_, Result<String, Problem>>;
}

/// Why the worlds' round stopped.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Stop {
    Sync(Problem),
    Cloud(CloudProblem),
}

/// What the worlds' round did.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Report {
    pub sent: usize,
    pub taken: usize,
    pub copies: usize,
    /// Worlds left for the next round: a junk list, a disk that failed.
    pub skipped: usize,
    /// Why the first world left was left, a fixed word for the log.
    pub why: Option<&'static str>,
    /// Worlds reported open on another device when this device tried to mark them open.
    pub open_elsewhere: BTreeMap<String, String>,
    /// Worlds of other devices the cloud connected here does not hold.
    pub not_there: usize,
}

impl Report {
    fn skip(&mut self, why: &'static str) {
        self.skipped += 1;
        self.not_there += usize::from(why == NOT_THERE);
        self.why.get_or_insert(why);
    }
}

fn pin_of(key: &str) -> String {
    format!("sync-{key}")
}

fn sending_pin_of(key: &str) -> String {
    format!("sync-{key}-out")
}

/// The game's own lock is never sent: it is open while the game runs, and
/// Windows refuses to read it.
fn leave_out(path: &str) -> bool {
    path == "session.lock"
}

fn origin(instance: InstanceId, folder: &str) -> Origin {
    Origin {
        instance_id: instance,
        instance_name: String::new(),
        version_label: String::new(),
        version_id: String::new(),
        loader: None,
        scope: Scope::World {
            name: folder.to_owned(),
        },
        // A pin is never listed with the backups; this only fills the field.
        reason: Reason::BeforeSync,
    }
}

fn template(instance: InstanceId, folder: &str) -> Snapshot {
    Snapshot {
        schema_version: crate::storage::document::SCHEMA_VERSION,
        info: SnapshotInfo {
            id: uuid::Uuid::new_v4().to_string(),
            instance_id: instance,
            instance_name: String::new(),
            version_label: String::new(),
            version_id: None,
            loader: None,
            scope: Scope::World {
                name: folder.to_owned(),
            },
            reason: Reason::BeforeSync,
            created_at: chrono::Utc::now(),
            file_count: 0,
            total_bytes: 0,
            new_bytes: 0,
        },
        files: Vec::new(),
        jar_mods: Vec::new(),
        held: Vec::new(),
        wall: None,
    }
}

/// A new world key: 32 lowercase hex digits, which every key check takes.
fn new_key() -> Option<String> {
    let mut bytes = [0u8; 16];
    getrandom::fill(&mut bytes).ok()?;
    Some(hex::encode(bytes))
}

/// A world another device sent is not in the cloud connected here: that device
/// signed in to another account of it.
const NOT_THERE: &str = "not_in_this_cloud";

/// A world's problem: the cloud's stops the round, the rest skips the world.
enum Fail {
    Stop(CloudProblem),
    /// Left for the next round, with a fixed word for the log.
    Skip(&'static str),
}

fn fail(problem: CloudProblem) -> Fail {
    match problem {
        CloudProblem::Junk => Fail::Skip("cloud_answer"),
        CloudProblem::Missing => Fail::Skip(NOT_THERE),
        other => Fail::Stop(other),
    }
}

/// Hears a world's files as they go up (`true`) or come down: its name,
/// the bytes done and its bytes in all.
pub type Tell<'a> = &'a (dyn Fn(bool, &str, u64, u64) + Send + Sync);

struct Round<'a> {
    store: &'a Store,
    blobs: &'a dyn Blobs,
    me: &'a DeviceId,
    tell: Tell<'a>,
}

impl Round<'_> {
    /// Sends the world in `folder` as `key`: the value to push.
    async fn send(
        &self,
        key: &str,
        install: &str,
        instance: InstanceId,
        game: &Path,
        folder: &str,
    ) -> Result<WorldValue, Fail> {
        // A real world folder only.
        let dir = crate::worlds::saves::world_dir(game, folder)
            .map_err(|_| Fail::Skip("world_folder"))?;
        let previous = self.store.pinned(&pin_of(key));
        let (snapshot, _) = self
            .store
            .take_in(
                &dir,
                origin(instance, folder),
                previous.as_ref(),
                &leave_out,
            )
            .map_err(|_| Fail::Skip("world_read"))?;
        // Its files stay in the store while they go, and the world's pin
        // changes only once they all went.
        self.store
            .pin(&sending_pin_of(key), &snapshot)
            .map_err(|_| Fail::Skip("pin"))?;
        if !worlds::WorldList::of(&snapshot).sound() {
            self.store.unpin(&sending_pin_of(key));
            return Err(Fail::Skip(
                if worlds::WorldList::of(&snapshot).odd_names() {
                    "file_names"
                } else {
                    "world_bounds"
                },
            ));
        }
        let total = snapshot.info.total_bytes;
        let mut done = 0u64;
        (self.tell)(true, folder, 0, total);
        let mut each = |size: u64| {
            done = done.saturating_add(size);
            (self.tell)(true, folder, done, total);
        };
        let list = worlds::WorldList::of(&snapshot);
        let sent = worlds::send_list(self.store, &list, self.blobs, &mut each).await;
        let sent = match sent {
            Ok(sent) => sent,
            Err(problem) => {
                self.store.unpin(&sending_pin_of(key));
                return Err(fail(problem));
            }
        };
        let pinned = self.store.pin(&pin_of(key), &snapshot);
        self.store.unpin(&sending_pin_of(key));
        pinned.map_err(|_| Fail::Skip("pin"))?;
        Ok(WorldValue {
            install: install.to_owned(),
            folder: folder.to_owned(),
            list: sent.list,
            bytes: snapshot.info.total_bytes,
            device: self.me.as_str().to_owned(),
        })
    }

    /// Brings the list `value` names into `saves/<folder>`, in place of what
    /// is there when `replace`.
    #[allow(clippy::too_many_arguments)]
    async fn take(
        &self,
        shelf: &mut dyn Shelf,
        key: &str,
        value: &WorldValue,
        instance: InstanceId,
        game: &Path,
        folder: &str,
        replace: bool,
    ) -> Result<(), Fail> {
        let mut done = 0u64;
        (self.tell)(false, folder, 0, value.bytes);
        let mut each = |size: u64| {
            done = done.saturating_add(size);
            (self.tell)(false, folder, done, value.bytes);
        };
        let list = worlds::bring(self.store, &value.list, self.blobs, &mut each)
            .await
            .map_err(fail)?;
        // From here to the pin the game cannot start, and checked after the
        // download: a game in the sandbox may have left `saves` or the
        // world as a link to elsewhere, which nothing here writes through.
        let _held = shelf
            .hold(instance)
            .ok_or(Fail::Skip("installation_busy"))?;
        let way = Path::new("saves").join(folder).join("level.dat");
        if shelf.playing() == Some(instance) || !crate::sandbox::plain_way(game, &way) {
            return Err(Fail::Skip("not_plain"));
        }
        let target = game.join("saves").join(folder);
        let snapshot = list.snapshot(template(instance, folder));
        let restored = if replace {
            self.store.restore_replacing(&snapshot, &target)
        } else {
            std::fs::create_dir_all(game.join("saves"))
                .map_err(|e| crate::error::LauncherError::from_io(&e, "Restoring the backup"))
                .and_then(|()| self.store.restore_into(&snapshot, &target))
        };
        restored.map_err(|_| Fail::Skip("restore"))?;
        // What is here now, with its files' own times, is what the next round
        // tells changes from.
        let (now, _) = self
            .store
            .take_in(&target, origin(instance, folder), None, &leave_out)
            .map_err(|_| Fail::Skip("world_read"))?;
        self.store
            .pin(&pin_of(key), &now)
            .map_err(|_| Fail::Skip("pin"))
    }
}

fn world_change(key: &str, value: Option<&WorldValue>) -> Change {
    Change {
        kind: Kind::World,
        key: key.to_owned(),
        value: value.and_then(|v| serde_json::to_value(v).ok()),
    }
}

/// The account's worlds as the mirror has them.
pub fn in_mirror(mirror: &Mirror) -> BTreeMap<String, WorldValue> {
    mirror
        .items
        .iter()
        .filter_map(|(item, value)| {
            let key = item.strip_prefix("world/")?;
            if !super::world_key_ok(key) {
                return None;
            }
            let world: WorldValue = serde_json::from_value(value.clone()).ok()?;
            world.sound().then(|| (key.to_owned(), world))
        })
        .collect()
}

/// `<install key>/<folder>`: how [`Kept::never`] and [`Kept::copies`] name a
/// world here.
pub fn world_name(install: &str, folder: &str) -> String {
    format!("{install}/{folder}")
}

/// Keeps the world `folder` of the installation `install` on this device
/// only, or lets it go again. Kept here, its link goes and the account's
/// version stays where it is; let go, it takes that version's key again, so
/// it is sent as the same world and not as a second one.
pub fn keep_here(
    dir: &Path,
    store: &Store,
    mirror: &Mirror,
    install: &str,
    folder: &str,
    keep: bool,
) -> crate::error::LauncherResult<()> {
    if !key_ok(install) || !folder_ok(folder) {
        return Err(crate::error::LauncherError::internal(
            "Sync doesn’t know this world.",
        ));
    }
    let mut kept = Kept::load(dir);
    let name = world_name(install, folder);
    if keep {
        kept.never.insert(name);
        let keys: Vec<String> = kept
            .links
            .iter()
            .filter(|(_, l)| l.install == install && l.folder == folder)
            .map(|(k, _)| k.clone())
            .collect();
        for key in keys {
            kept.links.remove(&key);
            store.unpin(&pin_of(&key));
            store.unpin(&sending_pin_of(&key));
            kept.never.insert(key);
        }
    } else {
        kept.never.remove(&name);
        let account = in_mirror(mirror);
        let back = kept.never.iter().find(|key| {
            account
                .get(*key)
                .is_some_and(|w| w.install == install && w.folder == folder)
        });
        if let Some(key) = back.cloned() {
            kept.never.remove(&key);
            // No pin: the next round finds it changed here and sends it.
            kept.links.insert(
                key.clone(),
                Link {
                    install: install.to_owned(),
                    folder: folder.to_owned(),
                    list: account[&key].list.clone(),
                },
            );
        }
    }
    kept.save(dir)
}

/// Lets the account's world `key` come to this device with the next round.
pub fn bring_here(dir: &Path, key: &str) -> crate::error::LauncherResult<()> {
    if !super::world_key_ok(key) {
        return Err(crate::error::LauncherError::internal(
            "Sync doesn’t know this world.",
        ));
    }
    let mut kept = Kept::load(dir);
    kept.never.remove(key);
    kept.save(dir)
}

/// Moves the account's worlds from the cloud `from` to `to`: each world's
/// files come through the backup store and go again, checked as any world
/// that comes. `progress` hears the worlds done, the one that goes and the
/// bytes moved so far (half for each file here, half once sent), before each
/// world and after each file; the copies in `from` stay there.
pub async fn move_worlds(
    store: &Store,
    worlds: &BTreeMap<String, WorldValue>,
    from: &dyn Blobs,
    to: &dyn Blobs,
    progress: &mut (dyn FnMut(usize, &str, u64) + Send),
) -> Result<(), CloudProblem> {
    // Counted twice: once as a file comes, once as it goes.
    let mut halves: u64 = 0;
    for (done, world) in worlds.values().enumerate() {
        let name = world.folder.as_str();
        progress(done, name, halves / 2);
        let mut each = |size: u64| {
            halves = halves.saturating_add(size);
            progress(done, name, halves / 2);
        };
        let list = worlds::bring(store, &world.list, from, &mut each).await?;
        let sent = worlds::send_list(store, &list, to, &mut each).await?;
        // The same files make the same list: every device's link still holds.
        if sent.list != world.list {
            return Err(CloudProblem::Junk);
        }
    }
    Ok(())
}

/// Remembers the open marks alone when a round stops at them, so they are taken
/// back later; the rest of what it began is begun again.
fn note_open(dir: &Path, open: &BTreeSet<String>) {
    let mut kept = Kept::load(dir);
    if kept.open != *open {
        kept.open.clone_from(open);
        let _ = kept.save(dir);
    }
}

/// The worlds' round, after [`super::round::round`] read the account into
/// `dir`'s mirror. `cloud` names where the worlds are (`onedrive`).
#[allow(clippy::too_many_arguments)]
pub async fn round(
    client: &Client,
    token: &str,
    me: &DeviceId,
    dir: &Path,
    cloud: &str,
    store: &Store,
    blobs: &dyn Blobs,
    shelf: &mut dyn Shelf,
    tell: Tell<'_>,
) -> Result<Report, Stop> {
    let mut mirror = Mirror::load(dir);
    let mut kept = Kept::load(dir);
    let mut theirs = in_mirror(&mirror);
    let mut changes = Vec::new();
    let account_lists: BTreeMap<String, String> = theirs
        .iter()
        .map(|(key, world)| (key.clone(), world.list.clone()))
        .collect();
    let mut based = std::mem::take(&mut kept.based);
    for (key, value) in std::mem::take(&mut kept.pending) {
        let base = based.remove(&key);
        let account = account_lists.get(&key);
        match value {
            // It arrived; only the answer was lost.
            Some(world) if account == Some(&world.list) => {}
            Some(world) => match kept.links.get_mut(&key) {
                // Changed here since the version it was made from, and not sent
                // yet: this round sends it again, or keeps both when another
                // device sent its own meanwhile.
                Some(link) if account.is_some() => {
                    link.list = base.unwrap_or_default();
                    store.unpin(&pin_of(&key));
                }
                _ => {
                    changes.push(world_change(&key, Some(&world)));
                    theirs.insert(key, world);
                }
            },
            // Removed here, but changed on another device since: it comes back.
            None if account.is_some() && base.is_some() && account != base.as_ref() => {}
            None => {
                changes.push(world_change(&key, None));
                theirs.remove(&key);
            }
        }
    }
    let installs = shelf.installs();
    let mut report = Report::default();
    let here = Round {
        store,
        blobs,
        me,
        tell,
    };
    let mut stop = None;

    let where_value = json!({ "provider": cloud });
    if mirror.get(Kind::Cloud, CLOUD_KEY) != Some(&where_value) {
        changes.push(Change {
            kind: Kind::Cloud,
            key: CLOUD_KEY.to_owned(),
            value: Some(where_value),
        });
    }

    // Open marks: the worlds of the game that runs, renewed each round.
    let playing = shelf.playing();
    let open_now: BTreeSet<String> = kept
        .links
        .iter()
        .filter(|(_, l)| {
            installs.get(&l.install).map(|(id, _)| *id) == playing && playing.is_some()
        })
        .map(|(k, _)| k.clone())
        .collect();
    for key in &open_now {
        match client.open_world(token, me, key).await {
            Ok(Opened::Here) => {
                kept.open.insert(key.clone());
            }
            // Played elsewhere too: remember who holds it so the UI warns,
            // and the copy keeps both when they meet.
            Ok(Opened::Elsewhere(holder)) => {
                report.open_elsewhere.insert(
                    key.clone(),
                    super::clean_name(&holder.name).unwrap_or_default(),
                );
            }
            // The account marks only so many at once: the others go unmarked,
            // and the worlds of other installations still go.
            Err(Problem::Refused(code)) if code == "too_many_open" => break,
            Err(problem) => {
                note_open(dir, &kept.open);
                return Err(Stop::Sync(problem));
            }
        }
    }
    for key in kept.open.clone() {
        if !open_now.contains(&key) {
            if let Err(problem) = client.close_world(token, me, &key).await {
                note_open(dir, &kept.open);
                return Err(Stop::Sync(problem));
            }
            kept.open.remove(&key);
        }
    }

    kept.again.retain(|key| !theirs.contains_key(key));
    // The worlds here that have a key.
    for (key, link) in kept.links.clone() {
        if stop.is_some() {
            break;
        }
        let Some((instance, game)) = installs.get(&link.install) else {
            // The installation is not synced any more.
            kept.links.remove(&key);
            store.unpin(&pin_of(&key));
            continue;
        };
        if shelf.playing() == Some(*instance) {
            continue;
        }
        // A real world folder only: a link the game made is never followed.
        let Ok(dir_here) = crate::worlds::saves::world_dir(game, &link.folder) else {
            // Removed here: removed from the account.
            if theirs.remove(&key).is_some() {
                changes.push(world_change(&key, None));
            }
            kept.links.remove(&key);
            store.unpin(&pin_of(&key));
            continue;
        };
        // The account lost it with everything else: it goes again as itself.
        let lost = kept.again.contains(&key) && !theirs.contains_key(&key);
        let account = match theirs.get(&key).cloned() {
            Some(account) => account,
            None if lost => WorldValue {
                install: link.install.clone(),
                folder: link.folder.clone(),
                list: link.list.clone(),
                bytes: 0,
                device: me.as_str().to_owned(),
            },
            None => {
                // Removed elsewhere: it stays here and goes again as a new world.
                kept.links.remove(&key);
                store.unpin(&pin_of(&key));
                continue;
            }
        };
        let account = &account;
        let pinned = store.pinned(&pin_of(&key));
        let changed_here = lost
            || pinned
                .as_ref()
                .is_none_or(|p| !Store::unchanged_leaving_out(&dir_here, p, &leave_out));
        let changed_there = account.list != link.list;
        let result = match (changed_here, changed_there) {
            (false, false) => Ok(()),
            (true, false) => {
                match here
                    .send(&key, &link.install, *instance, game, &link.folder)
                    .await
                {
                    Ok(value) => {
                        changes.push(world_change(&key, Some(&value)));
                        if let Some(l) = kept.links.get_mut(&key) {
                            l.list = value.list;
                        }
                        kept.again.remove(&key);
                        report.sent += 1;
                        Ok(())
                    }
                    Err(f) => Err(f),
                }
            }
            (false, true) => {
                if !shelf.back_up(*instance, &link.folder) || shelf.playing() == Some(*instance) {
                    Err(Fail::Skip("backup"))
                } else {
                    match here
                        .take(
                            &mut *shelf,
                            &key,
                            account,
                            *instance,
                            game,
                            &link.folder,
                            true,
                        )
                        .await
                    {
                        Ok(()) => {
                            if let Some(l) = kept.links.get_mut(&key) {
                                l.list = account.list.clone();
                            }
                            report.taken += 1;
                            Ok(())
                        }
                        Err(f) => Err(f),
                    }
                }
            }
            (true, true) => {
                // Both changed: the other version comes in as a copy, and
                // this one goes as the latest.
                let saves = game.join("saves");
                let copy = crate::mods::world::free_name(&saves, &link.folder);
                let Some(copy_key) = new_key() else {
                    report.skip("random");
                    continue;
                };
                let taken = here
                    .take(
                        &mut *shelf,
                        &copy_key,
                        account,
                        *instance,
                        game,
                        &copy,
                        false,
                    )
                    .await;
                match taken {
                    Ok(()) => {
                        // The copy has its own key from now on, sent in full
                        // with its next change; its files are in the cloud.
                        kept.copies
                            .insert(format!("{}/{copy}", link.install), account.device.clone());
                        kept.links.insert(
                            copy_key.clone(),
                            Link {
                                install: link.install.clone(),
                                folder: copy.clone(),
                                list: account.list.clone(),
                            },
                        );
                        changes.push(world_change(
                            &copy_key,
                            Some(&WorldValue {
                                folder: copy,
                                ..account.clone()
                            }),
                        ));
                        report.copies += 1;
                        // The account's version is here now: should this one not
                        // go, the next round only sends it, with no more copies.
                        if let Some(l) = kept.links.get_mut(&key) {
                            l.list = account.list.clone();
                        }
                        match here
                            .send(&key, &link.install, *instance, game, &link.folder)
                            .await
                        {
                            Ok(value) => {
                                changes.push(world_change(&key, Some(&value)));
                                if let Some(l) = kept.links.get_mut(&key) {
                                    l.list = value.list;
                                }
                                report.sent += 1;
                                Ok(())
                            }
                            Err(f) => Err(f),
                        }
                    }
                    Err(f) => Err(f),
                }
            }
        };
        match result {
            Ok(()) => {}
            Err(Fail::Skip(why)) => report.skip(why),
            Err(Fail::Stop(problem)) => stop = Some(problem),
        }
    }

    // The account's worlds not here yet.
    let linked: BTreeSet<String> = kept.links.keys().cloned().collect();
    for (key, account) in &theirs {
        if stop.is_some() {
            break;
        }
        if linked.contains(key) || kept.never.contains(key) {
            continue;
        }
        let Some((instance, game)) = installs.get(&account.install) else {
            continue;
        };
        if shelf.playing() == Some(*instance) {
            continue;
        }
        let folder = crate::mods::world::free_name(&game.join("saves"), &account.folder);
        match here
            .take(&mut *shelf, key, account, *instance, game, &folder, false)
            .await
        {
            Ok(()) => {
                kept.links.insert(
                    key.clone(),
                    Link {
                        install: account.install.clone(),
                        folder,
                        list: account.list.clone(),
                    },
                );
                report.taken += 1;
            }
            Err(Fail::Skip(why)) => report.skip(why),
            Err(Fail::Stop(problem)) => stop = Some(problem),
        }
    }

    // The worlds here without a key yet.
    for (install, (instance, game)) in &installs {
        if stop.is_some() || shelf.playing() == Some(*instance) {
            continue;
        }
        let keyed: BTreeSet<String> = kept
            .links
            .values()
            .filter(|l| &l.install == install)
            .map(|l| l.folder.clone())
            .collect();
        for folder in crate::backup::worlds(game) {
            if stop.is_some() {
                break;
            }
            if keyed.contains(&folder)
                || !folder_ok(&folder)
                || kept.never.contains(&format!("{install}/{folder}"))
            {
                continue;
            }
            let Some(key) = new_key() else {
                report.skip("random");
                continue;
            };
            match here.send(&key, install, *instance, game, &folder).await {
                Ok(value) => {
                    changes.push(world_change(&key, Some(&value)));
                    kept.links.insert(
                        key,
                        Link {
                            install: install.clone(),
                            folder,
                            list: value.list,
                        },
                    );
                    report.sent += 1;
                }
                Err(Fail::Skip(why)) => report.skip(why),
                Err(Fail::Stop(problem)) => stop = Some(problem),
            }
        }
    }

    // Copies whose world is gone are forgotten.
    let folders: BTreeSet<String> = kept
        .links
        .values()
        .map(|l| format!("{}/{}", l.install, l.folder))
        .collect();
    kept.copies.retain(|world, _| folders.contains(world));

    // The worlds' items wait as pending until the service took them, so a
    // push that did not go never lets an older version look newer.
    for change in &changes {
        if change.kind == Kind::World {
            let value = change
                .value
                .as_ref()
                .and_then(|v| serde_json::from_value(v.clone()).ok());
            if let Some(base) = account_lists.get(&change.key) {
                kept.based.insert(change.key.clone(), base.clone());
            }
            kept.pending.insert(change.key.clone(), value);
        }
    }
    let _ = kept.save(dir);
    let pushed: Result<(), Problem> = if changes.is_empty() {
        Ok(())
    } else {
        let mut pushed_rev = None;
        let mut last_err = None;
        // What came meanwhile is only looked through for a conflict: the mirror
        // does not take it, so the next account round still finds it new here.
        let mut base = mirror.rev;
        for attempt in 0..3 {
            let fresh = match shelf.token().await {
                Ok(fresh) => fresh,
                Err(problem) => {
                    last_err = Some(problem);
                    break;
                }
            };
            match client.push(&fresh, me, &changes, Some(base)).await {
                Ok(rev) => {
                    pushed_rev = Some(rev);
                    break;
                }
                Err(Problem::Stale(_)) if attempt < 2 => {
                    // Another device pushed while the files went. When it touched
                    // none of these worlds they go with the new revision; else they
                    // stay in `kept.pending`, and the next round keeps both versions.
                    match client.pull(&fresh, me, base).await {
                        Ok(pulled) => {
                            let conflict = pulled.full
                                || pulled.items.iter().any(|item| {
                                    changes
                                        .iter()
                                        .any(|c| c.kind == item.kind && c.key == item.key)
                                });
                            if conflict {
                                last_err = Some(Problem::Later);
                                break;
                            }
                            base = pulled.rev;
                        }
                        Err(problem) => {
                            last_err = Some(problem);
                            break;
                        }
                    }
                }
                Err(Problem::Stale(_)) => {
                    last_err = Some(Problem::Later);
                    break;
                }
                Err(problem) => {
                    last_err = Some(problem);
                    break;
                }
            }
        }
        if let Some(rev) = pushed_rev {
            if base == mirror.rev && rev == base + 1 {
                mirror.rev = rev;
            }
            let now = chrono::Utc::now().timestamp();
            for change in changes {
                if change.kind == Kind::World
                    && let Some(list) = account_lists.get(&change.key)
                {
                    kept.old.insert(list.clone(), now);
                }
                super::round::mirror_put(&mut mirror, change);
            }
            let _ = mirror.save(dir);
            kept.pending.clear();
            kept.based.clear();
            let _ = kept.save(dir);
            Ok(())
        } else {
            Err(last_err.unwrap_or(Problem::Later))
        }
    };
    pushed.map_err(Stop::Sync)?;
    match stop {
        Some(problem) => Err(Stop::Cloud(problem)),
        None => Ok(report),
    }
}

#[cfg(test)]
mod tests {
    use std::collections::BTreeMap;
    use std::sync::{Arc, Mutex};

    use serde_json::Value;

    use super::*;
    use crate::account_sync::Transport;

    type Boxed<'a, T> = std::pin::Pin<Box<dyn std::future::Future<Output = T> + Send + 'a>>;

    /// The sync service in memory: items, revisions and open marks.
    #[derive(Default)]
    struct Account {
        items: Mutex<BTreeMap<String, Value>>,
        rev: Mutex<i64>,
        open: Mutex<BTreeMap<String, String>>,
        /// Pushes refused from now on.
        down: Mutex<bool>,
        /// An item another device writes just before the next push.
        meanwhile: Mutex<Option<(String, Value)>>,
        /// The most open marks it takes, when bound.
        marks: Mutex<Option<usize>>,
    }

    #[derive(Clone)]
    struct Service(Arc<Account>);

    impl Transport for Service {
        fn call<'a>(
            &'a self,
            method: &'a str,
            path: &'a str,
            body: Option<Vec<u8>>,
            _token: &'a str,
        ) -> Boxed<'a, Result<(u16, Vec<u8>), String>> {
            Box::pin(async move {
                let body: Value = body
                    .map(|b| serde_json::from_slice(&b).unwrap())
                    .unwrap_or(Value::Null);
                let answer =
                    |status: u16, value: Value| Ok((status, serde_json::to_vec(&value).unwrap()));
                if method == "GET" && path.starts_with("/v1/items?") {
                    let rev = *self.0.rev.lock().unwrap();
                    let items: Vec<Value> = self
                        .0
                        .items
                        .lock()
                        .unwrap()
                        .iter()
                        .filter_map(|(k, v)| {
                            let (kind, key) = k.split_once('/')?;
                            Some(json!({
                                "kind": kind,
                                "key": key,
                                "value": v,
                                "rev": rev.max(1),
                                "at": 1,
                                "device": "bbbbbbbbbbbbbbbbbbbbbb",
                            }))
                        })
                        .collect();
                    return answer(
                        200,
                        json!({ "rev": rev, "full": path.ends_with("since=0"), "more": false, "items": items }),
                    );
                }
                if method == "POST" && (path == "/v1/items" || path.starts_with("/v1/items?")) {
                    if *self.0.down.lock().unwrap() {
                        return answer(503, json!({ "error": "later" }));
                    }
                    let mut rev = self.0.rev.lock().unwrap();
                    if let Some((key, value)) = self.0.meanwhile.lock().unwrap().take() {
                        self.0.items.lock().unwrap().insert(key, value);
                        *rev += 1;
                    }
                    if let Some(expected) = path
                        .strip_prefix("/v1/items?baseRev=")
                        .and_then(|s| s.parse::<i64>().ok())
                        && expected != *rev
                    {
                        return answer(409, json!({ "error": "stale_rev", "rev": *rev }));
                    }
                    for change in body["changes"].as_array().unwrap() {
                        let key = format!(
                            "{}/{}",
                            change["kind"].as_str().unwrap(),
                            change["key"].as_str().unwrap()
                        );
                        match &change["value"] {
                            Value::Null => self.0.items.lock().unwrap().remove(&key),
                            value => self.0.items.lock().unwrap().insert(key, value.clone()),
                        };
                    }
                    *rev += 1;
                    return answer(200, json!({ "rev": *rev }));
                }
                if let Some(rest) = path.strip_prefix("/v1/worlds/") {
                    let (world, verb) = rest.split_once('/').unwrap();
                    let device = body["device"].as_str().unwrap().to_owned();
                    let mut open = self.0.open.lock().unwrap();
                    if verb == "open" {
                        if let Some(holder) = open.get(world).filter(|d| **d != device) {
                            return answer(
                                409,
                                json!({ "error": "open_elsewhere", "heldBy": { "device": holder, "name": "Phone", "kind": "phone", "since": 1 } }),
                            );
                        }
                        let most = self.0.marks.lock().unwrap().unwrap_or(usize::MAX);
                        if open.len() >= most && !open.contains_key(world) {
                            return answer(409, json!({ "error": "too_many_open" }));
                        }
                        open.insert(world.to_owned(), device);
                        return answer(200, json!({ "open": true }));
                    }
                    open.remove(world);
                    return answer(200, json!({ "ok": true }));
                }
                answer(404, json!({ "error": "not_found" }))
            })
        }
    }

    /// The player's cloud in memory.
    #[derive(Default)]
    struct Cloud(Mutex<BTreeMap<String, Vec<u8>>>, Mutex<bool>);

    impl Blobs for Cloud {
        fn names(&self) -> Boxed<'_, Result<BTreeSet<String>, CloudProblem>> {
            Box::pin(async move { Ok(self.0.lock().unwrap().keys().cloned().collect()) })
        }
        fn put<'a>(&'a self, name: &'a str, file: &'a Path) -> Boxed<'a, Result<(), CloudProblem>> {
            Box::pin(async move {
                if *self.1.lock().unwrap() {
                    return Err(CloudProblem::Full);
                }
                let bytes = std::fs::read(file).map_err(|_| CloudProblem::Later)?;
                self.0.lock().unwrap().insert(name.to_owned(), bytes);
                Ok(())
            })
        }
        fn get<'a>(
            &'a self,
            name: &'a str,
            into: &'a Path,
            most: u64,
        ) -> Boxed<'a, Result<(), CloudProblem>> {
            Box::pin(async move {
                let bytes = self.0.lock().unwrap().get(name).cloned();
                let bytes = bytes.ok_or(CloudProblem::Missing)?;
                if bytes.len() as u64 > most {
                    return Err(CloudProblem::Junk);
                }
                std::fs::write(into, bytes).map_err(|_| CloudProblem::Later)
            })
        }
        fn remove<'a>(&'a self, name: &'a str) -> Boxed<'a, Result<(), CloudProblem>> {
            Box::pin(async move {
                self.0.lock().unwrap().remove(name);
                Ok(())
            })
        }
    }

    /// One of the player's devices.
    struct Device {
        _dir: tempfile::TempDir,
        sync: PathBuf,
        game: PathBuf,
        instance: InstanceId,
        me: DeviceId,
        playing: bool,
        /// Something else (a game starting, a restore) holds the installation.
        held: bool,
        backups: Vec<String>,
    }

    const INSTALL: &str = "recipe-1";

    impl Device {
        fn new(id: char) -> Self {
            let dir = tempfile::tempdir().unwrap();
            let game = dir.path().join("game");
            std::fs::create_dir_all(game.join("saves")).unwrap();
            Self {
                sync: dir.path().join("sync"),
                game,
                instance: InstanceId::generate(),
                me: DeviceId(std::iter::repeat_n(id, 22).collect()),
                playing: false,
                held: false,
                backups: Vec::new(),
                _dir: dir,
            }
        }

        fn world(&self, folder: &str) -> PathBuf {
            self.game.join("saves").join(folder)
        }

        fn write(&self, folder: &str, file: &str, text: &str) {
            let world = self.world(folder);
            std::fs::create_dir_all(world.join("region")).unwrap();
            std::fs::write(world.join("level.dat"), format!("level of {folder}")).unwrap();
            std::fs::write(world.join(file), text).unwrap();
            // Another time than the file had, as a game's save gives it.
            let later = std::time::SystemTime::now() + std::time::Duration::from_secs(5);
            std::fs::File::options()
                .write(true)
                .open(world.join(file))
                .unwrap()
                .set_modified(later)
                .unwrap();
        }

        fn read(&self, folder: &str, file: &str) -> Option<String> {
            std::fs::read_to_string(self.world(folder).join(file)).ok()
        }

        fn folders(&self) -> Vec<String> {
            crate::backup::worlds(&self.game)
        }

        /// Reads the account into the mirror, as the round before does.
        fn pull(&self, account: &Account) {
            let mirror = Mirror {
                rev: *account.rev.lock().unwrap(),
                items: account.items.lock().unwrap().clone(),
            };
            mirror.save(&self.sync).unwrap();
        }

        async fn round(&mut self, account: &Arc<Account>, cloud: &Cloud) -> Result<Report, Stop> {
            self.pull(account);
            let client = Client::new(Box::new(Service(Arc::clone(account))));
            let (sync, me, store) = (
                self.sync.clone(),
                self.me.clone(),
                Store::new(&self.store_root()),
            );
            super::round(
                &client,
                "t",
                &me,
                &sync,
                "onedrive",
                &store,
                cloud,
                self,
                &|_, _, _, _| {},
            )
            .await
        }

        fn store_root(&self) -> PathBuf {
            self.sync.parent().unwrap().join("data")
        }
    }

    impl Shelf for Device {
        fn installs(&self) -> BTreeMap<String, (InstanceId, PathBuf)> {
            BTreeMap::from([(INSTALL.to_owned(), (self.instance, self.game.clone()))])
        }
        fn playing(&self) -> Option<InstanceId> {
            self.playing.then_some(self.instance)
        }
        fn back_up(&mut self, _instance: InstanceId, folder: &str) -> bool {
            self.backups.push(folder.to_owned());
            true
        }
        fn hold(&self, _instance: InstanceId) -> Option<Box<dyn Send>> {
            (!self.held).then(|| Box::new(()) as Box<dyn Send>)
        }
        fn token(&self) -> crate::account_sync::cloud::Boxed<'_, Result<String, Problem>> {
            Box::pin(async { Ok("t".to_owned()) })
        }
    }

    #[cfg(unix)]
    #[tokio::test]
    async fn a_world_is_never_written_through_a_linked_saves_folder() {
        let (account, cloud) = (Arc::new(Account::default()), Cloud::default());
        let (mut pc, mut phone) = (Device::new('P'), Device::new('Q'));
        pc.write("Island", "region/r.0.0.mca", "first");
        pc.round(&account, &cloud).await.unwrap();

        // The game, which may write anywhere in its folder, swapped its
        // `saves` for a link to a folder outside it.
        let outside = phone.sync.parent().unwrap().join("outside");
        std::fs::create_dir_all(&outside).unwrap();
        std::fs::remove_dir_all(phone.game.join("saves")).unwrap();
        std::os::unix::fs::symlink(&outside, phone.game.join("saves")).unwrap();

        let report = phone.round(&account, &cloud).await.unwrap();
        assert_eq!((report.taken, report.skipped), (0, 1));
        assert_eq!(std::fs::read_dir(&outside).unwrap().count(), 0);
    }

    #[tokio::test]
    async fn a_world_waits_while_its_installation_is_held() {
        let (account, cloud) = (Arc::new(Account::default()), Cloud::default());
        let (mut pc, mut phone) = (Device::new('P'), Device::new('Q'));
        pc.write("Island", "region/r.0.0.mca", "first");
        pc.round(&account, &cloud).await.unwrap();

        // A game is starting there: the world is not written under it.
        phone.held = true;
        let report = phone.round(&account, &cloud).await.unwrap();
        assert_eq!((report.taken, report.skipped), (0, 1));
        assert_eq!(report.why, Some("installation_busy"));
        assert_eq!(phone.read("Island", "level.dat"), None);

        phone.held = false;
        assert_eq!(phone.round(&account, &cloud).await.unwrap().taken, 1);
        assert_eq!(
            phone.read("Island", "region/r.0.0.mca").as_deref(),
            Some("first")
        );
    }

    fn mirror_of(account: &Account) -> Mirror {
        Mirror {
            rev: *account.rev.lock().unwrap(),
            items: account.items.lock().unwrap().clone(),
        }
    }

    fn worlds_in(account: &Account) -> usize {
        in_mirror(&mirror_of(account)).len()
    }

    #[tokio::test]
    async fn a_world_kept_here_stops_going_and_goes_again_as_the_same_world() {
        let (account, cloud) = (Arc::new(Account::default()), Cloud::default());
        let (mut pc, mut phone) = (Device::new('P'), Device::new('Q'));
        pc.write("Island", "region/r.0.0.mca", "first");
        pc.round(&account, &cloud).await.unwrap();
        assert_eq!(phone.round(&account, &cloud).await.unwrap().taken, 1);

        let store = Store::new(&pc.store_root());
        keep_here(
            &pc.sync,
            &store,
            &mirror_of(&account),
            INSTALL,
            "Island",
            true,
        )
        .unwrap();
        pc.write("Island", "region/r.0.0.mca", "only on the computer");
        assert_eq!(pc.round(&account, &cloud).await.unwrap().sent, 0);
        assert_eq!(phone.round(&account, &cloud).await.unwrap().taken, 0);
        assert_eq!(
            phone.read("Island", "region/r.0.0.mca").as_deref(),
            Some("first"),
            "the account's version stays as it was"
        );

        keep_here(
            &pc.sync,
            &store,
            &mirror_of(&account),
            INSTALL,
            "Island",
            false,
        )
        .unwrap();
        assert_eq!(pc.round(&account, &cloud).await.unwrap().sent, 1);
        assert_eq!(worlds_in(&account), 1, "the same world, not a second one");
        assert_eq!(phone.round(&account, &cloud).await.unwrap().taken, 1);
        assert_eq!(
            phone.read("Island", "region/r.0.0.mca").as_deref(),
            Some("only on the computer")
        );
        assert_eq!(phone.folders(), ["Island"]);
    }

    #[tokio::test]
    async fn a_world_not_taken_here_comes_once_brought() {
        let (account, cloud) = (Arc::new(Account::default()), Cloud::default());
        let (mut pc, mut phone) = (Device::new('P'), Device::new('Q'));
        pc.write("Island", "region/r.0.0.mca", "first");
        pc.round(&account, &cloud).await.unwrap();
        let key = in_mirror(&mirror_of(&account)).into_keys().next().unwrap();

        let mut kept = Kept::default();
        kept.never.insert(key.clone());
        kept.save(&phone.sync).unwrap();
        assert_eq!(phone.round(&account, &cloud).await.unwrap().taken, 0);

        assert!(bring_here(&phone.sync, "../../escape").is_err());
        bring_here(&phone.sync, &key).unwrap();
        assert_eq!(phone.round(&account, &cloud).await.unwrap().taken, 1);
        assert_eq!(
            phone.read("Island", "region/r.0.0.mca").as_deref(),
            Some("first")
        );
    }

    #[test]
    fn keep_here_refuses_names_that_are_not_a_world_s() {
        let pc = Device::new('P');
        let store = Store::new(&pc.store_root());
        let mirror = Mirror::default();
        for folder in ["", "..", "a/b", ".hidden"] {
            assert!(keep_here(&pc.sync, &store, &mirror, INSTALL, folder, true).is_err());
        }
        assert!(keep_here(&pc.sync, &store, &mirror, "../x", "Island", true).is_err());
    }

    #[tokio::test]
    async fn the_worlds_move_to_another_cloud_with_the_same_lists() {
        let account = Arc::new(Account::default());
        let (old, new) = (Cloud::default(), Cloud::default());
        let (mut pc, mut phone) = (Device::new('P'), Device::new('Q'));
        pc.write("Island", "region/r.0.0.mca", "first");
        pc.write("Castle", "region/r.0.0.mca", "second");
        assert_eq!(pc.round(&account, &old).await.unwrap().sent, 2);

        let store = Store::new(&pc.store_root());
        let worlds = in_mirror(&mirror_of(&account));
        let mut heard = Vec::new();
        let mut progress =
            |done: usize, name: &str, bytes: u64| heard.push((done, name.to_owned(), bytes));
        move_worlds(&store, &worlds, &old, &new, &mut progress)
            .await
            .unwrap();
        assert_eq!(
            heard[0],
            (0, worlds.values().next().unwrap().folder.clone(), 0)
        );
        assert!(heard.iter().any(|h| h.0 == 1), "the second world is named");
        assert!(
            heard.windows(2).all(|w| w[0].2 <= w[1].2),
            "the bytes only grow"
        );
        let total: u64 = worlds.values().map(|w| w.bytes).sum();
        let last = heard.last().unwrap().2;
        assert_eq!(last, total, "every byte counted once");
        assert_eq!(
            *new.0.lock().unwrap(),
            *old.0.lock().unwrap(),
            "every file and list, and the old cloud keeps its copies"
        );

        // Another device takes them from the new cloud alone.
        assert_eq!(phone.round(&account, &new).await.unwrap().taken, 2);
        assert_eq!(
            phone.read("Castle", "region/r.0.0.mca").as_deref(),
            Some("second")
        );
    }

    #[tokio::test]
    async fn a_move_stops_on_a_world_the_old_cloud_does_not_hold() {
        let account = Arc::new(Account::default());
        let (old, new) = (Cloud::default(), Cloud::default());
        let mut pc = Device::new('P');
        pc.write("Island", "region/r.0.0.mca", "first");
        pc.round(&account, &old).await.unwrap();
        old.0
            .lock()
            .unwrap()
            .retain(|name, _| !name.starts_with("w-"));
        let store = Store::new(&Device::new('Q').store_root());
        let worlds = in_mirror(&mirror_of(&account));
        let mut progress = |_: usize, _: &str, _: u64| {};
        assert!(
            move_worlds(&store, &worlds, &old, &new, &mut progress)
                .await
                .is_err()
        );
    }

    #[tokio::test]
    async fn a_world_goes_to_the_other_device_and_its_changes_come_back() {
        let (account, cloud) = (Arc::new(Account::default()), Cloud::default());
        let (mut pc, mut phone) = (Device::new('P'), Device::new('Q'));
        pc.write("Island", "region/r.0.0.mca", "first");

        let sent = pc.round(&account, &cloud).await.unwrap();
        assert_eq!(sent.sent, 1);
        assert_eq!(
            account.items.lock().unwrap()["cloud/worlds"],
            json!({ "provider": "onedrive" })
        );
        // Nothing changed: nothing goes again.
        assert_eq!(pc.round(&account, &cloud).await.unwrap(), Report::default());

        let taken = phone.round(&account, &cloud).await.unwrap();
        assert_eq!(taken.taken, 1);
        assert_eq!(
            phone.read("Island", "region/r.0.0.mca").as_deref(),
            Some("first")
        );
        assert_eq!(
            phone.round(&account, &cloud).await.unwrap(),
            Report::default()
        );

        phone.write("Island", "region/r.0.0.mca", "played on the phone");
        assert_eq!(phone.round(&account, &cloud).await.unwrap().sent, 1);
        let back = pc.round(&account, &cloud).await.unwrap();
        assert_eq!(back.taken, 1);
        assert_eq!(
            pc.read("Island", "region/r.0.0.mca").as_deref(),
            Some("played on the phone")
        );
        assert_eq!(
            pc.backups,
            ["Island"],
            "the world went to the backups first"
        );
        assert_eq!(pc.round(&account, &cloud).await.unwrap(), Report::default());
        assert_eq!(pc.folders(), ["Island"]);
    }

    #[tokio::test]
    async fn worlds_in_another_account_of_the_cloud_are_counted() {
        let (account, cloud) = (Arc::new(Account::default()), Cloud::default());
        let (mut pc, mut phone) = (Device::new('P'), Device::new('Q'));
        pc.write("Island", "region/r.0.0.mca", "first");
        assert_eq!(pc.round(&account, &cloud).await.unwrap().not_there, 0);

        // The phone is signed in to another account: its folder has no such world.
        let other = Cloud::default();
        let missed = phone.round(&account, &other).await.unwrap();
        assert_eq!((missed.taken, missed.not_there), (0, 1));

        // With the same account the world comes and nothing is said.
        let taken = phone.round(&account, &cloud).await.unwrap();
        assert_eq!((taken.taken, taken.not_there), (1, 0));
    }

    #[tokio::test]
    async fn a_world_changed_on_both_devices_keeps_both_versions() {
        let (account, cloud) = (Arc::new(Account::default()), Cloud::default());
        let (mut pc, mut phone) = (Device::new('P'), Device::new('Q'));
        pc.write("Island", "region/r.0.0.mca", "first");
        pc.round(&account, &cloud).await.unwrap();
        phone.round(&account, &cloud).await.unwrap();

        // Both played without a network; the phone's version reached the
        // account first.
        phone.write("Island", "region/r.0.0.mca", "phone");
        pc.write("Island", "region/r.0.0.mca", "pc");
        phone.round(&account, &cloud).await.unwrap();
        let met = pc.round(&account, &cloud).await.unwrap();
        assert_eq!((met.copies, met.sent), (1, 1));
        assert_eq!(pc.read("Island", "region/r.0.0.mca").as_deref(), Some("pc"));
        assert_eq!(
            pc.read("Island (2)", "region/r.0.0.mca").as_deref(),
            Some("phone")
        );
        let kept = Kept::load(&pc.sync);
        assert_eq!(
            kept.copies
                .get(&format!("{INSTALL}/Island (2)"))
                .map(String::as_str),
            Some(phone.me.as_str())
        );

        // The phone ends with the same two worlds.
        phone.round(&account, &cloud).await.unwrap();
        assert_eq!(
            phone.read("Island", "region/r.0.0.mca").as_deref(),
            Some("pc")
        );
        assert_eq!(
            phone.read("Island (2)", "region/r.0.0.mca").as_deref(),
            Some("phone")
        );
        assert_eq!(phone.folders(), ["Island", "Island (2)"]);
        assert_eq!(pc.round(&account, &cloud).await.unwrap(), Report::default());
        assert_eq!(
            phone.round(&account, &cloud).await.unwrap(),
            Report::default()
        );
    }

    #[tokio::test]
    async fn a_running_game_s_worlds_are_left_alone_and_marked_open() {
        let (account, cloud) = (Arc::new(Account::default()), Cloud::default());
        let (mut pc, mut phone) = (Device::new('P'), Device::new('Q'));
        pc.write("Island", "region/r.0.0.mca", "first");
        pc.round(&account, &cloud).await.unwrap();
        phone.round(&account, &cloud).await.unwrap();

        pc.playing = true;
        pc.write("Island", "region/r.0.0.mca", "being played");
        assert_eq!(pc.round(&account, &cloud).await.unwrap().sent, 0);
        assert_eq!(account.open.lock().unwrap().len(), 1);
        phone.write("Island", "region/r.0.0.mca", "phone");
        phone.round(&account, &cloud).await.unwrap();
        // The game still runs: the phone's version waits.
        assert_eq!(pc.round(&account, &cloud).await.unwrap().taken, 0);
        assert_eq!(
            pc.read("Island", "region/r.0.0.mca").as_deref(),
            Some("being played")
        );

        pc.playing = false;
        let after = pc.round(&account, &cloud).await.unwrap();
        assert!(
            account.open.lock().unwrap().is_empty(),
            "closed after the game"
        );
        assert_eq!((after.copies, after.sent), (1, 1));
    }

    #[tokio::test]
    async fn a_push_that_did_not_go_never_brings_an_older_version_back() {
        let (account, cloud) = (Arc::new(Account::default()), Cloud::default());
        let mut pc = Device::new('P');
        pc.write("Island", "region/r.0.0.mca", "first");
        pc.round(&account, &cloud).await.unwrap();
        pc.write("Island", "region/r.0.0.mca", "second");
        *account.down.lock().unwrap() = true;
        assert!(matches!(
            pc.round(&account, &cloud).await,
            Err(Stop::Sync(Problem::Later))
        ));
        *account.down.lock().unwrap() = false;
        let again = pc.round(&account, &cloud).await.unwrap();
        assert_eq!(again.taken, 0);
        assert_eq!(
            pc.read("Island", "region/r.0.0.mca").as_deref(),
            Some("second")
        );
        let mut phone = Device::new('Q');
        phone.round(&account, &cloud).await.unwrap();
        assert_eq!(
            phone.read("Island", "region/r.0.0.mca").as_deref(),
            Some("second")
        );
    }

    /// The own version cannot go for a while: one copy of the other device's is
    /// enough, however many rounds pass.
    #[tokio::test]
    async fn a_full_cloud_makes_no_more_copies_of_a_world_changed_on_both() {
        let (account, cloud) = (Arc::new(Account::default()), Cloud::default());
        let (mut pc, mut phone) = (Device::new('P'), Device::new('Q'));
        pc.write("Island", "region/r.0.0.mca", "first");
        pc.round(&account, &cloud).await.unwrap();
        phone.round(&account, &cloud).await.unwrap();
        phone.write("Island", "region/r.0.0.mca", "phone");
        pc.write("Island", "region/r.0.0.mca", "pc");
        phone.round(&account, &cloud).await.unwrap();
        *cloud.1.lock().unwrap() = true;
        for _ in 0..3 {
            assert_eq!(
                pc.round(&account, &cloud).await,
                Err(Stop::Cloud(CloudProblem::Full))
            );
            assert_eq!(pc.folders(), ["Island", "Island (2)"]);
        }
        *cloud.1.lock().unwrap() = false;
        let after = pc.round(&account, &cloud).await.unwrap();
        assert_eq!((after.sent, after.copies), (1, 0));
        assert_eq!(pc.read("Island", "region/r.0.0.mca").as_deref(), Some("pc"));
    }

    /// The push did not go, and another device sent its own version before the
    /// next round: both stay.
    #[tokio::test]
    async fn a_version_sent_elsewhere_while_a_push_waits_is_kept_too() {
        let (account, cloud) = (Arc::new(Account::default()), Cloud::default());
        let (mut pc, mut phone) = (Device::new('P'), Device::new('Q'));
        pc.write("Island", "region/r.0.0.mca", "first");
        pc.round(&account, &cloud).await.unwrap();
        phone.round(&account, &cloud).await.unwrap();
        pc.write("Island", "region/r.0.0.mca", "pc");
        *account.down.lock().unwrap() = true;
        assert!(pc.round(&account, &cloud).await.is_err());
        *account.down.lock().unwrap() = false;
        phone.write("Island", "region/r.0.0.mca", "phone");
        phone.round(&account, &cloud).await.unwrap();
        let met = pc.round(&account, &cloud).await.unwrap();
        assert_eq!((met.copies, met.sent, met.taken), (1, 1, 0));
        assert_eq!(pc.read("Island", "region/r.0.0.mca").as_deref(), Some("pc"));
        assert_eq!(
            pc.read("Island (2)", "region/r.0.0.mca").as_deref(),
            Some("phone")
        );
    }

    /// Another device's setting came between: the world still goes, and the
    /// setting stays new for the next account round.
    #[tokio::test]
    async fn a_worlds_push_leaves_what_came_meanwhile_to_the_account_round() {
        let (account, cloud) = (Arc::new(Account::default()), Cloud::default());
        let mut pc = Device::new('P');
        pc.write("Island", "region/r.0.0.mca", "first");
        *account.rev.lock().unwrap() = 1;
        *account.meanwhile.lock().unwrap() =
            Some(("setting/launcher/language".to_owned(), json!("ar")));
        assert_eq!(pc.round(&account, &cloud).await.unwrap().sent, 1);
        assert_eq!(worlds_in(&account), 1);
        let mirror = Mirror::load(&pc.sync);
        assert_eq!(mirror.rev, 1);
        assert!(!mirror.items.contains_key("setting/launcher/language"));
    }

    /// The account's data was erased: a world goes there again as itself, so two
    /// devices that both have it do not end with two.
    #[tokio::test]
    async fn after_an_erase_a_world_goes_again_under_its_key() {
        let (account, cloud) = (Arc::new(Account::default()), Cloud::default());
        let (mut pc, mut phone) = (Device::new('P'), Device::new('Q'));
        pc.write("Island", "region/r.0.0.mca", "first");
        pc.round(&account, &cloud).await.unwrap();
        phone.round(&account, &cloud).await.unwrap();
        let before = in_mirror(&mirror_of(&account));
        account.items.lock().unwrap().clear();
        for device in [&mut pc, &mut phone] {
            send_again(&device.sync, &mirror_of(&account));
            device.round(&account, &cloud).await.unwrap();
        }
        let after = in_mirror(&mirror_of(&account));
        assert_eq!(
            after.keys().collect::<Vec<_>>(),
            before.keys().collect::<Vec<_>>()
        );
        pc.round(&account, &cloud).await.unwrap();
        assert_eq!(pc.folders(), ["Island"]);
        assert_eq!(phone.folders(), ["Island"]);
    }

    /// The service marks 20 worlds at once: a game with more of them stops
    /// nothing else.
    #[tokio::test]
    async fn more_open_worlds_than_the_service_marks_stop_nothing() {
        let (account, cloud) = (Arc::new(Account::default()), Cloud::default());
        let mut pc = Device::new('P');
        for n in 0..3 {
            pc.write(&format!("Island {n}"), "region/r.0.0.mca", "first");
        }
        pc.round(&account, &cloud).await.unwrap();
        pc.playing = true;
        *account.marks.lock().unwrap() = Some(2);
        pc.round(&account, &cloud).await.unwrap();
        assert_eq!(account.open.lock().unwrap().len(), 2);
        assert_eq!(Kept::load(&pc.sync).open.len(), 2);
        pc.playing = false;
        pc.round(&account, &cloud).await.unwrap();
        assert!(account.open.lock().unwrap().is_empty());
    }

    /// Only the versions this device replaced leave the cloud, after a week, and
    /// no file another list there still names: a sibling's launcher account may
    /// keep its worlds in the same cloud.
    #[tokio::test]
    async fn replaced_versions_leave_the_cloud_after_a_week() {
        let (account, cloud) = (Arc::new(Account::default()), Cloud::default());
        let mut pc = Device::new('P');
        pc.write("Island", "region/r.0.0.mca", "first");
        pc.round(&account, &cloud).await.unwrap();
        let first = in_mirror(&mirror_of(&account))
            .into_values()
            .next()
            .unwrap();
        // Another account's world, with a file of its own.
        let (theirs, mut other) = (Arc::new(Account::default()), Device::new('Q'));
        other.write("Island", "region/r.0.0.mca", "sibling");
        other.round(&theirs, &cloud).await.unwrap();
        let held = |cloud: &Cloud| cloud.0.lock().unwrap().keys().cloned().collect::<Vec<_>>();

        pc.write("Island", "region/r.0.0.mca", "second");
        pc.round(&account, &cloud).await.unwrap();
        let all = held(&cloud);
        // Two lists here and one there, a region file each, one `level.dat`.
        assert_eq!(all.len(), 7);
        let store = Store::new(&pc.store_root());
        let now = chrono::Utc::now().timestamp();
        assert!(!clean_cloud(&pc.sync, &store, &cloud, now).await.unwrap());
        assert_eq!(held(&cloud), all);
        let later = now + 8 * 86_400;
        assert!(clean_cloud(&pc.sync, &store, &cloud, later).await.unwrap());
        let left = held(&cloud);
        assert_eq!(left.len(), 5);
        assert!(!left.contains(&worlds::list_name(&first.list)));
        assert!(Kept::load(&pc.sync).old.is_empty());
        // Every world still comes to a new device whole.
        for (account, text) in [(&account, "second"), (&theirs, "sibling")] {
            let mut fresh = Device::new('R');
            fresh.round(account, &cloud).await.unwrap();
            assert_eq!(
                fresh.read("Island", "region/r.0.0.mca").as_deref(),
                Some(text)
            );
            assert!(fresh.read("Island", "level.dat").is_some());
        }
    }

    #[tokio::test]
    async fn removed_here_leaves_the_account_and_kept_here_never_goes() {
        let (account, cloud) = (Arc::new(Account::default()), Cloud::default());
        let (mut pc, mut phone) = (Device::new('P'), Device::new('Q'));
        pc.write("Island", "region/r.0.0.mca", "first");
        pc.write("Secret", "region/r.0.0.mca", "mine");
        let mut kept = Kept::default();
        kept.never.insert(format!("{INSTALL}/Secret"));
        kept.save(&pc.sync).unwrap();
        assert_eq!(pc.round(&account, &cloud).await.unwrap().sent, 1);
        phone.round(&account, &cloud).await.unwrap();
        assert_eq!(phone.folders(), ["Island"]);

        std::fs::remove_dir_all(pc.world("Island")).unwrap();
        assert_eq!(pc.round(&account, &cloud).await.unwrap().taken, 0);
        assert_eq!(pc.folders(), ["Secret"], "it does not come back");
        assert!(
            in_mirror(&Mirror {
                rev: 0,
                items: account.items.lock().unwrap().clone()
            })
            .is_empty()
        );
        // The phone keeps its own and sends it again as a new world.
        assert_eq!(phone.round(&account, &cloud).await.unwrap().sent, 1);
        assert_eq!(phone.folders(), ["Island"]);
    }

    #[test]
    fn new_world_keys_pass_every_key_check() {
        for _ in 0..200 {
            let key = new_key().unwrap();
            assert!(
                super::super::world_key_ok(&key) && pin_of(&key).len() <= 64,
                "{key}"
            );
        }
    }

    #[test]
    fn a_world_item_from_the_account_is_checked() {
        let good = WorldValue {
            install: INSTALL.to_owned(),
            folder: "Island".to_owned(),
            list: "a".repeat(64),
            bytes: 10,
            device: "B".repeat(22),
        };
        assert!(good.sound());
        for bad in [
            WorldValue {
                folder: "../x".to_owned(),
                ..good.clone()
            },
            WorldValue {
                folder: ".hidden".to_owned(),
                ..good.clone()
            },
            WorldValue {
                folder: crate::bisect::world::COPY.to_owned(),
                ..good.clone()
            },
            WorldValue {
                list: "A".repeat(64),
                ..good.clone()
            },
            WorldValue {
                install: "a b".to_owned(),
                ..good.clone()
            },
            WorldValue {
                bytes: worlds::MAX_WORLD + 1,
                ..good.clone()
            },
            WorldValue {
                device: "x".to_owned(),
                ..good.clone()
            },
        ] {
            assert!(!bad.sound(), "{bad:?}");
        }
        let mirror = Mirror {
            rev: 1,
            items: BTreeMap::from([
                ("world/abc".to_owned(), serde_json::to_value(&good).unwrap()),
                ("world/a/b".to_owned(), serde_json::to_value(&good).unwrap()),
                ("world/junk".to_owned(), json!({ "install": 1 })),
            ]),
        };
        assert_eq!(in_mirror(&mirror).into_keys().collect::<Vec<_>>(), ["abc"]);
    }
}
