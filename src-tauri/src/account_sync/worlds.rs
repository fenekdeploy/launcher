//! Worlds in the player's own cloud: each world goes as the files of a
//! backup, each kept once in the launcher's app folder under its
//! SHA-256, and a list of the world's files that is itself such a file. The
//! sync service keeps only which list is the world's latest; the cloud keeps
//! the bytes. Nothing from the cloud is used before its hash, size and path
//! are checked.

use std::collections::BTreeSet;
use std::future::Future;
use std::path::{Path, PathBuf};
use std::pin::Pin;
use std::time::{Duration, Instant};

use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};

use crate::backup::store::{FileEntry, Snapshot, Store, safe_relative};

/// Files one world holds at most.
pub const MAX_FILES: usize = 50_000;
/// The largest file of a world.
pub const MAX_FILE: u64 = 2 * 1024 * 1024 * 1024;
/// The largest world.
pub const MAX_WORLD: u64 = 16 * 1024 * 1024 * 1024;
/// The largest list of a world's files.
pub const MAX_LIST: u64 = 16 * 1024 * 1024;

/// How long a device that sends a world waits for another's cleaning to end. A mark
/// still there after it was left by a launcher that closed, and is taken away.
const CLEANING_WAIT: Duration = Duration::from_secs(if cfg!(test) { 1 } else { 120 });
/// Between two looks at whether the mark is gone.
const CLEANING_LOOK: Duration = Duration::from_millis(if cfg!(test) { 50 } else { 5_000 });
/// How long a cleaning goes by what it last read of the cloud: well under
/// [`CLEANING_WAIT`], so it never removes a file past its mark.
const NAMES_FRESH: Duration = Duration::from_secs(if cfg!(test) { 0 } else { 30 });

type Boxed<'a, T> = Pin<Box<dyn Future<Output = T> + Send + 'a>>;

/// Why a cloud call did not work, in the few words the screen has.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum CloudProblem {
    /// The cloud's sign-in ended: connect it again.
    SignedOut,
    /// The cloud has no room left.
    Full,
    /// No network, or the cloud asked to come back later.
    Later,
    /// What came is not what was asked for: it is left out.
    Junk,
    /// The launcher's folder does not hold what was asked for.
    Missing,
}

/// The launcher's app folder in a cloud, as names and bytes.
pub trait Blobs: Send + Sync {
    /// The names the folder holds.
    fn names(&self) -> Boxed<'_, Result<BTreeSet<String>, CloudProblem>>;
    /// Puts `file` under `name`.
    fn put<'a>(&'a self, name: &'a str, file: &'a Path) -> Boxed<'a, Result<(), CloudProblem>>;
    /// Writes `name` into `into`, refusing more than `most` bytes.
    fn get<'a>(
        &'a self,
        name: &'a str,
        into: &'a Path,
        most: u64,
    ) -> Boxed<'a, Result<(), CloudProblem>>;
    /// Removes `name`; one that is not there is fine.
    fn remove<'a>(&'a self, name: &'a str) -> Boxed<'a, Result<(), CloudProblem>>;
    /// The bytes of files that went or came so far, counted piece by piece
    /// while each goes, so a big file shows it moves.
    fn streamed(&self) -> u64 {
        0
    }
}

/// A file's name in the cloud.
pub fn object_name(sha256: &str) -> String {
    format!("o-{sha256}")
}

/// A world's file list's name in the cloud.
pub fn list_name(sha256: &str) -> String {
    format!("w-{sha256}")
}

/// The name of a mark that stands in the cloud while a device cleans it, new each time.
fn mark_name() -> String {
    let half = || uuid::Uuid::new_v4().simple().to_string();
    format!("c-{}{}", half(), half())
}

fn is_mark(name: &str) -> bool {
    name.strip_prefix("c-").is_some_and(hex64)
}

/// A name the launcher makes in the cloud: [`object_name`], [`list_name`] or a
/// cleaning's mark.
pub fn is_cloud_name(name: &str) -> bool {
    name.strip_prefix("o-")
        .or_else(|| name.strip_prefix("w-"))
        .or_else(|| name.strip_prefix("c-"))
        .is_some_and(hex64)
}

/// The files of one world, as the cloud keeps them.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct WorldList {
    pub schema: u32,
    pub files: Vec<ListedFile>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct ListedFile {
    pub path: String,
    pub size: u64,
    pub sha256: String,
}

fn hex64(s: &str) -> bool {
    s.len() == 64
        && s.bytes()
            .all(|b| b.is_ascii_digit() || (b'a'..=b'f').contains(&b))
}

/// Whether every system the launcher runs on can hold a file of this path: with
/// a `:` or a `\\` in a name, a world made on one would never come to another.
fn fits_everywhere(path: &str) -> bool {
    !path.contains([':', '\\'])
}

impl WorldList {
    /// Whether a file's name keeps the world from going to other systems.
    pub fn odd_names(&self) -> bool {
        !self.files.iter().all(|f| fits_everywhere(&f.path))
    }

    pub fn of(snapshot: &Snapshot) -> Self {
        Self {
            schema: 1,
            files: snapshot
                .files
                .iter()
                .map(|f| ListedFile {
                    path: f.path.clone(),
                    size: f.size,
                    sha256: f.sha256.clone(),
                })
                .collect(),
        }
    }

    /// Within the bounds, with paths that stay inside the world, each once.
    pub fn sound(&self) -> bool {
        let mut paths = BTreeSet::new();
        let mut total = 0u64;
        self.schema == 1
            && self.files.len() <= MAX_FILES
            && self.files.iter().all(|f| {
                total = total.saturating_add(f.size);
                hex64(&f.sha256)
                    && f.size <= MAX_FILE
                    && f.path.len() <= 1024
                    && safe_relative(&f.path).is_some()
                    && fits_everywhere(&f.path)
                    && paths.insert(f.path.to_lowercase())
            })
            && total <= MAX_WORLD
    }

    /// As a snapshot of `info`'s kind, to restore with the store.
    pub fn snapshot(&self, mut template: Snapshot) -> Snapshot {
        template.files = self
            .files
            .iter()
            .map(|f| FileEntry {
                path: f.path.clone(),
                size: f.size,
                sha256: f.sha256.clone(),
                modified_ms: 0,
            })
            .collect();
        template.info.file_count = template.files.len() as u64;
        template.info.total_bytes = template.files.iter().map(|f| f.size).sum();
        template
    }
}

fn sha_of(bytes: &[u8]) -> String {
    hex::encode(Sha256::digest(bytes))
}

/// What sending a world did.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Sent {
    /// The list's SHA-256: what the sync service keeps as the world's latest.
    pub list: String,
    /// Bytes that went to the cloud.
    pub bytes: u64,
}

/// Sends a world `list` whose files are in `store` (a snapshot's, or one
/// [`bring`] took from another cloud) to `blobs`: the files the cloud does not
/// hold yet, then its list. A cleaning on another device may have taken a file
/// this one counted on before the list named it, so the folder is read once
/// more after the list, when no cleaning runs ([`clean`]), and what is missing
/// goes again. `each` hears every
/// file's bytes once it went or was there.
pub async fn send_list(
    store: &Store,
    list: &WorldList,
    blobs: &dyn Blobs,
    each: &mut (dyn FnMut(u64) + Send),
) -> Result<Sent, CloudProblem> {
    if !list.sound() {
        return Err(CloudProblem::Junk);
    }
    let held = blobs.names().await?;
    let mut bytes = 0;
    let mut done = BTreeSet::new();
    for file in &list.files {
        let name = object_name(&file.sha256);
        if held.contains(&name) || !done.insert(name.clone()) {
            each(file.size);
            continue;
        }
        let path = store.object_file(&file.sha256).ok_or(CloudProblem::Junk)?;
        blobs.put(&name, &path).await?;
        bytes += file.size;
        each(file.size);
    }
    let json = serde_json::to_vec(list).map_err(|_| CloudProblem::Junk)?;
    let sha = sha_of(&json);
    if !held.contains(&list_name(&sha)) {
        bytes += put_list(store, &sha, &json, blobs).await?;
    }
    let held = names_once_cleaned(blobs).await?;
    let mut done = BTreeSet::new();
    for file in &list.files {
        let name = object_name(&file.sha256);
        if held.contains(&name) || !done.insert(name.clone()) {
            continue;
        }
        let path = store.object_file(&file.sha256).ok_or(CloudProblem::Junk)?;
        blobs.put(&name, &path).await?;
        bytes += file.size;
    }
    if !held.contains(&list_name(&sha)) {
        bytes += put_list(store, &sha, &json, blobs).await?;
    }
    Ok(Sent { list: sha, bytes })
}

/// The names in the cloud once no device cleans it.
async fn names_once_cleaned(blobs: &dyn Blobs) -> Result<BTreeSet<String>, CloudProblem> {
    let since = Instant::now();
    loop {
        let held = blobs.names().await?;
        let marks: Vec<&String> = held.iter().filter(|name| is_mark(name)).collect();
        if marks.is_empty() {
            return Ok(held);
        }
        if since.elapsed() >= CLEANING_WAIT {
            for mark in marks {
                blobs.remove(mark).await?;
            }
            return blobs.names().await;
        }
        tokio::time::sleep(CLEANING_LOOK).await;
    }
}

/// Puts the list `json`, whose SHA-256 is `sha`: its bytes.
async fn put_list(
    store: &Store,
    sha: &str,
    json: &[u8],
    blobs: &dyn Blobs,
) -> Result<u64, CloudProblem> {
    put_bytes(store, &list_name(sha), json, blobs).await?;
    Ok(json.len() as u64)
}

async fn put_bytes(
    store: &Store,
    name: &str,
    bytes: &[u8],
    blobs: &dyn Blobs,
) -> Result<(), CloudProblem> {
    let staging = store.staging().map_err(|_| CloudProblem::Later)?;
    let temp = staging.join(format!("{name}.json"));
    std::fs::write(&temp, bytes).map_err(|_| CloudProblem::Later)?;
    let put = blobs.put(name, &temp).await;
    let _ = std::fs::remove_file(&temp);
    put
}

/// The world's list `list_sha` in `blobs`, checked.
async fn read_list(
    store: &Store,
    list_sha: &str,
    blobs: &dyn Blobs,
) -> Result<WorldList, CloudProblem> {
    if !hex64(list_sha) {
        return Err(CloudProblem::Junk);
    }
    let staging = store.staging().map_err(|_| CloudProblem::Later)?;
    let temp = unique(&staging);
    let got = blobs.get(&list_name(list_sha), &temp, MAX_LIST).await;
    let bytes = got.and_then(|()| std::fs::read(&temp).map_err(|_| CloudProblem::Later));
    let _ = std::fs::remove_file(&temp);
    let bytes = bytes?;
    if bytes.len() as u64 > MAX_LIST || sha_of(&bytes) != list_sha {
        return Err(CloudProblem::Junk);
    }
    let list: WorldList = serde_json::from_slice(&bytes).map_err(|_| CloudProblem::Junk)?;
    if !list.sound() {
        return Err(CloudProblem::Junk);
    }
    Ok(list)
}

/// Brings the world whose list is `list_sha` from `blobs` into `store`: the
/// list, then every file the store does not hold, each checked. The caller
/// restores the returned list with the store. `each` hears every file's
/// bytes once it is here.
pub async fn bring(
    store: &Store,
    list_sha: &str,
    blobs: &dyn Blobs,
    each: &mut (dyn FnMut(u64) + Send),
) -> Result<WorldList, CloudProblem> {
    let staging = store.staging().map_err(|_| CloudProblem::Later)?;
    let list = read_list(store, list_sha, blobs).await?;
    for file in &list.files {
        if store.object_file(&file.sha256).is_some() {
            each(file.size);
            continue;
        }
        let temp = unique(&staging);
        blobs
            .get(&object_name(&file.sha256), &temp, file.size)
            .await?;
        if !store
            .take_object(&file.sha256, file.size, &temp)
            .map_err(|_| CloudProblem::Later)?
        {
            return Err(CloudProblem::Junk);
        }
        each(file.size);
    }
    Ok(list)
}

/// Removes the worlds' versions `old` from `blobs`: their lists, and the files
/// no other list there names. Every list that stays is read first, also those of
/// another launcher account that keeps its worlds in the same cloud. One that
/// cannot be read stops the cleaning before anything goes: which files it names
/// is unknown. A list that came since stops it: another device sends a world,
/// which may name the same files. A mark stands in the cloud from before the last
/// look for such lists until the end, and a device that has put its list waits for
/// it to go before it looks which files are missing: either this cleaning sees the
/// list, or that device sees what this cleaning took. The versions that are gone,
/// for the caller to forget; the others wait for the next cleaning.
pub async fn clean(
    store: &Store,
    old: &BTreeSet<String>,
    blobs: &dyn Blobs,
) -> Result<BTreeSet<String>, CloudProblem> {
    let held = blobs.names().await?;
    let mut going: Vec<(String, BTreeSet<String>)> = Vec::new();
    let mut gone: BTreeSet<String> = old
        .iter()
        .filter(|sha| !held.contains(&list_name(sha)))
        .cloned()
        .collect();
    let mut staying = BTreeSet::new();
    for sha in lists_in(&held) {
        let is_old = old.contains(sha);
        let files = match read_list(store, sha, blobs).await {
            Ok(list) => list
                .files
                .iter()
                .map(|f| object_name(&f.sha256))
                .collect::<BTreeSet<_>>(),
            // Another cleaning took it, or no device would take this old one.
            Err(CloudProblem::Missing) => BTreeSet::new(),
            Err(CloudProblem::Junk) if is_old => BTreeSet::new(),
            Err(CloudProblem::Junk) => return Ok(gone),
            Err(problem) => return Err(problem),
        };
        if is_old {
            going.push((sha.to_owned(), files));
        } else {
            staying.extend(files);
        }
    }
    if going.is_empty() {
        return Ok(gone);
    }
    let mark = mark_name();
    put_bytes(store, &mark, b"{}", blobs).await?;
    let removed = remove_versions(going, &staying, &held, &mark, blobs, &mut gone).await;
    // One that stayed is taken away by the device that waits for it.
    let _ = blobs.remove(&mark).await;
    removed.map(|()| gone)
}

/// Removes the versions `going` under `mark`, and adds each that went to `gone`. Stops
/// when a list that is not in `held` came, or when the mark is no longer there: a
/// device stopped waiting for it.
async fn remove_versions(
    going: Vec<(String, BTreeSet<String>)>,
    staying: &BTreeSet<String>,
    held: &BTreeSet<String>,
    mark: &str,
    blobs: &dyn Blobs,
    gone: &mut BTreeSet<String>,
) -> Result<(), CloudProblem> {
    let mut now = BTreeSet::new();
    let mut read: Option<Instant> = None;
    for (sha, files) in going {
        // The list last: stopped halfway, the next cleaning still knows its files.
        let list = list_name(&sha);
        for name in files.difference(staying).chain([&list]) {
            if read.is_none_or(|at| at.elapsed() >= NAMES_FRESH) {
                read = Some(Instant::now());
                now = blobs.names().await?;
                if !now.contains(mark) || lists_in(&now).any(|l| !held.contains(&list_name(l))) {
                    return Ok(());
                }
            }
            if now.contains(name) {
                blobs.remove(name).await?;
            }
        }
        gone.insert(sha);
    }
    Ok(())
}

/// The SHA-256 of every world list among `names`; a name the launcher never
/// makes is none.
fn lists_in(names: &BTreeSet<String>) -> impl Iterator<Item = &str> {
    names
        .iter()
        .filter_map(|name| name.strip_prefix("w-").filter(|sha| hex64(sha)))
}

fn unique(dir: &Path) -> PathBuf {
    dir.join(uuid::Uuid::new_v4().simple().to_string())
}

#[cfg(test)]
mod tests {
    use std::collections::BTreeMap;
    use std::sync::Mutex;

    use super::*;
    use crate::backup::store::{Origin, Reason, Scope};
    use crate::storage::paths::InstanceId;

    /// A cloud folder in memory that counts what was sent.
    #[derive(Default)]
    struct Folder {
        files: Mutex<BTreeMap<String, Vec<u8>>>,
        puts: Mutex<Vec<String>>,
        /// Another device's work, done right after the folder's names were
        /// read for the given time, counted down.
        meanwhile: Mutex<Option<(u32, Meanwhile)>>,
    }

    type Meanwhile = Box<dyn FnOnce(&mut BTreeMap<String, Vec<u8>>) + Send>;

    impl Blobs for Folder {
        fn names(&self) -> Boxed<'_, Result<BTreeSet<String>, CloudProblem>> {
            Box::pin(async move {
                let mut files = self.files.lock().unwrap();
                let names = files.keys().cloned().collect();
                let mut meanwhile = self.meanwhile.lock().unwrap();
                match meanwhile.take() {
                    Some((1, work)) => work(&mut files),
                    Some((left, work)) => *meanwhile = Some((left - 1, work)),
                    None => {}
                }
                Ok(names)
            })
        }
        fn put<'a>(&'a self, name: &'a str, file: &'a Path) -> Boxed<'a, Result<(), CloudProblem>> {
            Box::pin(async move {
                let bytes = std::fs::read(file).map_err(|_| CloudProblem::Later)?;
                self.files.lock().unwrap().insert(name.to_owned(), bytes);
                self.puts.lock().unwrap().push(name.to_owned());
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
                let bytes = self
                    .files
                    .lock()
                    .unwrap()
                    .get(name)
                    .cloned()
                    .ok_or(CloudProblem::Junk)?;
                if bytes.len() as u64 > most {
                    return Err(CloudProblem::Junk);
                }
                std::fs::write(into, bytes).map_err(|_| CloudProblem::Later)
            })
        }
        fn remove<'a>(&'a self, name: &'a str) -> Boxed<'a, Result<(), CloudProblem>> {
            Box::pin(async move {
                self.files.lock().unwrap().remove(name);
                Ok(())
            })
        }
    }

    fn snapshot_of(store: &Store, world: &Path) -> Snapshot {
        store
            .create(
                world,
                Origin {
                    instance_id: InstanceId::generate(),
                    instance_name: "S".to_owned(),
                    version_label: "1.21.1".to_owned(),
                    version_id: "1.21.1".to_owned(),
                    loader: None,
                    scope: Scope::World {
                        name: "Island".to_owned(),
                    },
                    reason: Reason::Manual,
                },
                None,
            )
            .unwrap()
            .0
    }

    fn world(dir: &Path) -> PathBuf {
        let world = dir.join("Island");
        std::fs::create_dir_all(world.join("region")).unwrap();
        std::fs::create_dir_all(world.join("advancements")).unwrap();
        std::fs::write(world.join("level.dat"), b"level").unwrap();
        std::fs::write(world.join("region/r.0.0.mca"), vec![7u8; 5000]).unwrap();
        std::fs::write(world.join("advancements/me.json"), b"{\"done\":true}").unwrap();
        world
    }

    #[tokio::test]
    async fn a_world_goes_to_the_cloud_and_comes_back_whole_with_its_advancements() {
        let here = tempfile::tempdir().unwrap();
        let there = tempfile::tempdir().unwrap();
        let folder = Folder::default();
        let store = Store::at(here.path().join("store"));
        let snapshot = snapshot_of(&store, &world(here.path()));
        let sent = send_list(&store, &WorldList::of(&snapshot), &folder, &mut |_| {})
            .await
            .unwrap();
        assert_eq!(folder.puts.lock().unwrap().len(), 4);

        // Sending it again sends nothing: every file is there.
        let again = send_list(&store, &WorldList::of(&snapshot), &folder, &mut |_| {})
            .await
            .unwrap();
        assert_eq!(
            again,
            Sent {
                list: sent.list.clone(),
                bytes: 0
            }
        );
        assert_eq!(folder.puts.lock().unwrap().len(), 4);

        let other = Store::at(there.path().join("store"));
        let list = bring(&other, &sent.list, &folder, &mut |_| {})
            .await
            .unwrap();
        let target = there.path().join("saves/Island");
        std::fs::create_dir_all(there.path().join("saves")).unwrap();
        other
            .restore_replacing(&list.snapshot(snapshot.clone()), &target)
            .unwrap();
        assert_eq!(std::fs::read(target.join("level.dat")).unwrap(), b"level");
        assert_eq!(
            std::fs::read(target.join("advancements/me.json")).unwrap(),
            b"{\"done\":true}"
        );
    }

    /// A name one system cannot hold is refused on every one of them, so the
    /// device that has the world is the one to say so.
    #[test]
    fn a_name_not_every_system_holds_keeps_the_world_here() {
        let list = |path: &str| WorldList {
            schema: 1,
            files: vec![ListedFile {
                path: path.to_owned(),
                size: 1,
                sha256: "a".repeat(64),
            }],
        };
        for path in ["data/a:b.dat", "data/a\\b.dat"] {
            assert!(list(path).odd_names(), "{path}");
            assert!(!list(path).sound(), "{path}");
        }
        assert!(list("data/a b.dat").sound());
    }

    #[tokio::test]
    async fn a_changed_file_in_the_cloud_is_refused() {
        let here = tempfile::tempdir().unwrap();
        let there = tempfile::tempdir().unwrap();
        let folder = Folder::default();
        let store = Store::at(here.path().join("store"));
        let snapshot = snapshot_of(&store, &world(here.path()));
        let sent = send_list(&store, &WorldList::of(&snapshot), &folder, &mut |_| {})
            .await
            .unwrap();
        let level = snapshot
            .files
            .iter()
            .find(|f| f.path == "level.dat")
            .unwrap()
            .sha256
            .clone();
        folder
            .files
            .lock()
            .unwrap()
            .insert(object_name(&level), b"LEVEL".to_vec());
        let other = Store::at(there.path().join("store"));
        assert_eq!(
            bring(&other, &sent.list, &folder, &mut |_| {}).await,
            Err(CloudProblem::Junk)
        );
        assert!(other.object_file(&level).is_none());
    }

    #[tokio::test]
    async fn a_forged_list_that_leaves_the_world_is_refused() {
        let there = tempfile::tempdir().unwrap();
        let folder = Folder::default();
        for path in [
            "../../mods/evil.jar",
            "/etc/passwd",
            "C:/x",
            "a/./b",
            "level.dat",
        ] {
            let mut files = vec![ListedFile {
                path: path.to_owned(),
                size: 1,
                sha256: "a".repeat(64),
            }];
            if path == "level.dat" {
                // The same file twice, by case.
                files.push(ListedFile {
                    path: "LEVEL.DAT".to_owned(),
                    size: 1,
                    sha256: "b".repeat(64),
                });
            }
            let json = serde_json::to_vec(&WorldList { schema: 1, files }).unwrap();
            let sha = sha_of(&json);
            folder.files.lock().unwrap().insert(list_name(&sha), json);
            let store = Store::at(there.path().join("store"));
            assert_eq!(
                bring(&store, &sha, &folder, &mut |_| {}).await,
                Err(CloudProblem::Junk),
                "{path}"
            );
        }
        // A list that is not the one asked for.
        let store = Store::at(there.path().join("store"));
        folder.files.lock().unwrap().insert(
            list_name(&"c".repeat(64)),
            b"{\"schema\":1,\"files\":[]}".to_vec(),
        );
        assert_eq!(
            bring(&store, &"c".repeat(64), &folder, &mut |_| {}).await,
            Err(CloudProblem::Junk)
        );
        assert_eq!(
            bring(&store, "../x", &folder, &mut |_| {}).await,
            Err(CloudProblem::Junk)
        );
    }

    /// A list of `files` (their bytes) put into the folder with them: its name.
    fn put_world(files: &mut BTreeMap<String, Vec<u8>>, world: &[&[u8]]) -> String {
        let list = WorldList {
            schema: 1,
            files: world
                .iter()
                .enumerate()
                .map(|(n, bytes)| ListedFile {
                    path: format!("f{n}"),
                    size: bytes.len() as u64,
                    sha256: sha_of(bytes),
                })
                .collect(),
        };
        for bytes in world {
            files.insert(object_name(&sha_of(bytes)), bytes.to_vec());
        }
        let json = serde_json::to_vec(&list).unwrap();
        let sha = sha_of(&json);
        files.insert(list_name(&sha), json);
        sha
    }

    #[tokio::test]
    async fn an_unreadable_list_that_stays_stops_the_cleaning() {
        let here = tempfile::tempdir().unwrap();
        let store = Store::at(here.path().join("store"));
        let folder = Folder::default();
        let old = put_world(&mut folder.files.lock().unwrap(), &[b"one", b"two"]);
        let odd = list_name(&"d".repeat(64));
        folder
            .files
            .lock()
            .unwrap()
            .insert(odd.clone(), b"half a li".to_vec());
        let before = folder.files.lock().unwrap().clone();
        let ripe = BTreeSet::from([old.clone(), "e".repeat(64)]);
        // Only the one that was no longer there is gone.
        assert_eq!(
            clean(&store, &ripe, &folder).await.unwrap(),
            BTreeSet::from(["e".repeat(64)])
        );
        assert_eq!(*folder.files.lock().unwrap(), before);
        // A name the launcher never makes says nothing of a world.
        let mut files = before;
        files.insert("w-notes.txt".to_owned(), files[&odd].clone());
        files.remove(&odd);
        *folder.files.lock().unwrap() = files;
        assert_eq!(
            clean(&store, &ripe, &folder).await.unwrap(),
            BTreeSet::from([old, "e".repeat(64)])
        );
        let left: Vec<String> = folder.files.lock().unwrap().keys().cloned().collect();
        assert_eq!(left, ["w-notes.txt"]);
    }

    #[tokio::test]
    async fn a_world_sent_meanwhile_stops_the_cleaning() {
        let here = tempfile::tempdir().unwrap();
        let store = Store::at(here.path().join("store"));
        let folder = Folder::default();
        let old = put_world(&mut folder.files.lock().unwrap(), &[b"one", b"two"]);
        // Right after the cleaning read the names, another device's world,
        // which has a file of the old version, is there too.
        *folder.meanwhile.lock().unwrap() = Some((
            1,
            Box::new(|files| {
                put_world(files, &[b"two", b"three"]);
            }),
        ));
        let ripe = BTreeSet::from([old.clone()]);
        assert!(clean(&store, &ripe, &folder).await.unwrap().is_empty());
        assert_eq!(folder.files.lock().unwrap().len(), 5);
        // The next cleaning knows of it, and leaves its file.
        assert_eq!(clean(&store, &ripe, &folder).await.unwrap(), ripe);
        let files = folder.files.lock().unwrap();
        assert_eq!(files.len(), 3);
        assert!(files.contains_key(&object_name(&sha_of(b"two"))));
    }

    #[tokio::test]
    async fn a_file_cleaned_away_while_a_world_goes_is_sent_again() {
        let here = tempfile::tempdir().unwrap();
        let there = tempfile::tempdir().unwrap();
        let folder = Folder::default();
        let store = Store::at(here.path().join("store"));
        let snapshot = snapshot_of(&store, &world(here.path()));
        let list = WorldList::of(&snapshot);
        let sent = send_list(&store, &list, &folder, &mut |_| {})
            .await
            .unwrap();
        // It goes again; another device cleans all of it away right after this
        // one read what is there.
        *folder.meanwhile.lock().unwrap() = Some((1, Box::new(BTreeMap::clear)));
        let again = send_list(&store, &list, &folder, &mut |_| {})
            .await
            .unwrap();
        assert_eq!(again.list, sent.list);
        assert_eq!(again.bytes, sent.bytes);
        let other = Store::at(there.path().join("store"));
        assert_eq!(
            bring(&other, &sent.list, &folder, &mut |_| {}).await,
            Ok(list)
        );
    }

    #[tokio::test]
    async fn a_world_sent_in_the_middle_of_a_version_stops_the_cleaning() {
        let here = tempfile::tempdir().unwrap();
        let store = Store::at(here.path().join("store"));
        let folder = Folder::default();
        let old = put_world(&mut folder.files.lock().unwrap(), &[b"one", b"two"]);
        // After the first file went, before the second.
        *folder.meanwhile.lock().unwrap() = Some((
            2,
            Box::new(|files| {
                put_world(files, &[b"one", b"two", b"three"]);
            }),
        ));
        let ripe = BTreeSet::from([old.clone()]);
        assert!(clean(&store, &ripe, &folder).await.unwrap().is_empty());
        let files = folder.files.lock().unwrap();
        assert!(files.contains_key(&list_name(&old)));
        assert!(!files.keys().any(|name| is_mark(name)), "the mark went");
    }

    #[tokio::test]
    async fn a_cleaning_stops_when_its_mark_is_taken_away() {
        let here = tempfile::tempdir().unwrap();
        let store = Store::at(here.path().join("store"));
        let folder = Folder::default();
        let old = put_world(&mut folder.files.lock().unwrap(), &[b"one", b"two"]);
        *folder.meanwhile.lock().unwrap() =
            Some((2, Box::new(|files| files.retain(|name, _| !is_mark(name)))));
        let ripe = BTreeSet::from([old.clone()]);
        assert!(clean(&store, &ripe, &folder).await.unwrap().is_empty());
        let files = folder.files.lock().unwrap();
        assert!(files.contains_key(&list_name(&old)));
    }

    #[tokio::test]
    async fn a_sent_world_waits_for_a_cleaning_and_puts_back_what_it_took() {
        let here = tempfile::tempdir().unwrap();
        let there = tempfile::tempdir().unwrap();
        let folder = Folder::default();
        let store = Store::at(here.path().join("store"));
        let list = WorldList::of(&snapshot_of(&store, &world(here.path())));
        let sent = send_list(&store, &list, &folder, &mut |_| {})
            .await
            .unwrap();
        let mark = mark_name();
        folder
            .files
            .lock()
            .unwrap()
            .insert(mark.clone(), Vec::new());
        // The cleaning takes a file after this device looked, and ends.
        let taken = object_name(&list.files[0].sha256);
        *folder.meanwhile.lock().unwrap() = Some((
            2,
            Box::new(move |files| {
                files.remove(&taken);
                files.remove(&mark);
            }),
        ));
        send_list(&store, &list, &folder, &mut |_| {})
            .await
            .unwrap();
        let other = Store::at(there.path().join("store"));
        assert_eq!(
            bring(&other, &sent.list, &folder, &mut |_| {}).await,
            Ok(list)
        );
    }

    #[tokio::test]
    async fn a_mark_a_closed_launcher_left_is_taken_away() {
        let here = tempfile::tempdir().unwrap();
        let folder = Folder::default();
        let store = Store::at(here.path().join("store"));
        let list = WorldList::of(&snapshot_of(&store, &world(here.path())));
        folder.files.lock().unwrap().insert(mark_name(), Vec::new());
        send_list(&store, &list, &folder, &mut |_| {})
            .await
            .unwrap();
        assert!(!folder.files.lock().unwrap().keys().any(|n| is_mark(n)));
    }
}
