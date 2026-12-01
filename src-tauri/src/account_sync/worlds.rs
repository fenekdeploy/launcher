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

/// A name the launcher makes in the cloud: [`object_name`] or [`list_name`].
pub fn is_cloud_name(name: &str) -> bool {
    name.strip_prefix("o-")
        .or_else(|| name.strip_prefix("w-"))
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

impl WorldList {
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
/// hold yet, then its list. `each` hears every file's bytes once it went or
/// was there.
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
    let name = list_name(&sha);
    if !held.contains(&name) {
        let staging = store.staging().map_err(|_| CloudProblem::Later)?;
        let temp = staging.join(format!("{name}.json"));
        std::fs::write(&temp, &json).map_err(|_| CloudProblem::Later)?;
        let put = blobs.put(&name, &temp).await;
        let _ = std::fs::remove_file(&temp);
        put?;
        bytes += json.len() as u64;
    }
    Ok(Sent { list: sha, bytes })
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
    }

    impl Blobs for Folder {
        fn names(&self) -> Boxed<'_, Result<BTreeSet<String>, CloudProblem>> {
            Box::pin(async move { Ok(self.files.lock().unwrap().keys().cloned().collect()) })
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
}
