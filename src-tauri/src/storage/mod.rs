//! Data-root paths, atomic JSON documents, schema handling and locks
//!

pub mod atomic;
pub mod document;
pub mod lock;
pub mod models;
pub mod paths;
pub mod plain;
pub mod reconcile;

use std::fs;
use std::path::Path;

use serde::Serialize;

use crate::error::{ErrorCode, LauncherError, LauncherResult};
use document::Loaded;
use lock::{DataRootLock, LockError};
use models::{AccountsFile, InstanceFile, Settings};
use paths::{DataRoot, InstanceId};

/// A non-fatal storage finding shown to the user, such as a recovered or
/// preserved corrupt document. Paths are relative to DATA_ROOT.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct StorageIssue {
    pub code: ErrorCode,
    pub message: String,
    pub document: String,
    /// Source template of `message` when it carries values.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub template: Option<String>,
    #[serde(skip_serializing_if = "std::collections::BTreeMap::is_empty")]
    pub params: std::collections::BTreeMap<String, String>,
}

impl StorageIssue {
    /// A notice whose text carries values named `{name}` in `template`.
    pub fn templated(
        code: ErrorCode,
        template: &str,
        params: &[(&str, String)],
        document: String,
    ) -> Self {
        let params: std::collections::BTreeMap<String, String> = params
            .iter()
            .map(|(name, value)| ((*name).to_owned(), value.clone()))
            .collect();
        let mut message = template.to_owned();
        for (name, value) in &params {
            message = message.replace(&format!("{{{name}}}"), value);
        }
        Self {
            code,
            message,
            document,
            template: Some(template.to_owned()),
            params,
        }
    }
}

/// A loaded document plus whether this build may rewrite it and whether it
/// started from defaults because no file existed on disk yet.
#[derive(Debug)]
pub struct LoadedDocument<T> {
    pub value: T,
    pub writable: bool,
    pub is_new: bool,
    pub issue: Option<StorageIssue>,
}

/// Exclusive owner of DATA_ROOT for the lifetime of the supervisor.
#[derive(Debug)]
pub struct Store {
    root: DataRoot,
    /// `None` for a look that changes nothing ([`Store::observe`]).
    _lock: Option<DataRootLock>,
}

impl Store {
    /// Creates the base directories, takes the lifetime lock and removes stale
    /// temporary files. Fails closed when another process holds the lock.
    pub fn open(root: DataRoot) -> LauncherResult<Self> {
        for dir in [
            root.path().to_path_buf(),
            root.locks_dir(),
            root.instances_dir(),
        ] {
            fs::create_dir_all(&dir)
                .map_err(|e| LauncherError::from_io(&e, "Creating the launcher data folder"))?;
        }
        let lock = DataRootLock::acquire(&root.supervisor_lock()).map_err(|error| match error {
            LockError::Held => LauncherError::new(
                ErrorCode::DataRootLocked,
                "Another open launcher is already using the data folder. Close it or switch to its window.",
            ),
            LockError::Io(io) => LauncherError::from_io(&io, "Locking the launcher data folder"),
        })?;
        let store = Self {
            root,
            _lock: Some(lock),
        };
        store.remove_stale_temps();
        Ok(store)
    }

    /// The folder as it is, with no lock, no folder made and nothing cleaned up: another
    /// launcher may be using it.
    pub fn observe(root: DataRoot) -> Self {
        Self { root, _lock: None }
    }

    pub fn root(&self) -> &DataRoot {
        &self.root
    }

    fn remove_stale_temps(&self) {
        let _ = atomic::remove_stale_temps(self.root.path());
        if let Ok(entries) = fs::read_dir(self.root.instances_dir()) {
            for entry in entries.flatten() {
                let _ = atomic::remove_stale_temps(&entry.path());
            }
        }
    }

    fn relative(&self, path: &Path) -> String {
        path.strip_prefix(self.root.path())
            .unwrap_or(path)
            .to_string_lossy()
            .replace('\\', "/")
    }

    /// Loads settings with backup recovery. Never fails: unusable settings fall
    /// back to defaults with an issue, and a newer schema becomes read-only.
    pub fn load_settings(&self) -> LoadedDocument<Settings> {
        let path = self.root.settings();
        let document = self.relative(&path);
        match document::load::<Settings>(&path, Some(&self.root.settings_backup())) {
            Ok(Loaded::Valid(value)) => LoadedDocument {
                value,
                writable: true,
                is_new: false,
                issue: None,
            },
            Ok(Loaded::Missing) => LoadedDocument {
                value: Settings::default(),
                writable: true,
                is_new: true,
                issue: None,
            },
            Ok(Loaded::RecoveredFromBackup {
                mut value,
                preserved_as,
            }) => {
                // The damaged file may still say the statistics are off, while the older
                // copy says on: only the player turns them back on. Written at
                // once, since the next start reads the older copy again otherwise.
                if value.stats && stats_in(&preserved_as) == Some(false) {
                    value.stats = false;
                    let _ = self.save_settings(&value);
                }
                LoadedDocument {
                value,
                writable: true,
                is_new: false,
                issue: Some(StorageIssue::templated(
                    ErrorCode::StorageError,
                    "Settings were damaged and restored from the last good copy. The damaged \
                     file was kept as {file}.",
                    &[("file", self.relative(&preserved_as))],
                    document,
                )),
            }
            }
            Ok(Loaded::Corrupt { preserved_as }) => LoadedDocument {
                value: with_kept_stats(&[
                    preserved_as.as_deref(),
                    Some(&self.root.settings_backup()),
                ]),
                writable: true,
                is_new: false,
                issue: Some(StorageIssue::templated(
                    ErrorCode::StorageError,
                    "Settings were damaged and have been reset to defaults. The damaged file \
                     was kept as {file}.",
                    &[(
                        "file",
                        preserved_as
                            .as_deref()
                            .map(|p| self.relative(p))
                            .unwrap_or_else(|| "-".into()),
                    )],
                    document,
                )),
            },
            Ok(Loaded::UnsupportedSchema { found }) => LoadedDocument {
                value: with_kept_stats(&[Some(&path)]),
                writable: false,
                is_new: false,
                issue: Some(unsupported_issue(document, found)),
            },
            Err(error) => LoadedDocument {
                value: with_kept_stats(&[Some(&self.root.settings_backup())]),
                writable: false,
                is_new: false,
                issue: Some(StorageIssue {
                    template: None,
                    params: std::collections::BTreeMap::new(),
                    code: LauncherError::from_io(&error, "Reading settings").code,
                    message: "Couldn’t read your settings, so the defaults are being used. Changes won’t be saved until you restart the launcher."
                        .into(),
                    document,
                }),
            },
        }
    }

    pub fn save_settings(&self, settings: &Settings) -> LauncherResult<()> {
        document::save(
            &self.root.settings(),
            settings,
            Some(&self.root.settings_backup()),
        )
        .map_err(|e| LauncherError::from_io(&e, "Saving settings"))
    }

    /// Loads account display metadata. Unknown or damaged files are never
    /// rewritten here; account changes arrive in P04.
    pub fn load_accounts(&self) -> LoadedDocument<AccountsFile> {
        let path = self.root.accounts();
        let document = self.relative(&path);
        match document::load::<AccountsFile>(&path, None) {
            Ok(Loaded::Valid(value)) => LoadedDocument {
                value,
                writable: true,
                is_new: false,
                issue: None,
            },
            Ok(Loaded::Missing) => LoadedDocument {
                value: AccountsFile::default(),
                writable: true,
                is_new: true,
                issue: None,
            },
            Ok(Loaded::RecoveredFromBackup { value, .. }) => LoadedDocument {
                value,
                writable: true,
                is_new: false,
                issue: None,
            },
            Ok(Loaded::Corrupt { .. }) => LoadedDocument {
                value: AccountsFile::default(),
                writable: true,
                is_new: false,
                issue: Some(StorageIssue {
                    template: None,
                    params: std::collections::BTreeMap::new(),
                    code: ErrorCode::StorageError,
                    message:
                        "The saved account data was damaged, so it was set aside. Sign in again."
                            .into(),
                    document,
                }),
            },
            Ok(Loaded::UnsupportedSchema { found }) => LoadedDocument {
                value: AccountsFile::default(),
                writable: false,
                is_new: false,
                issue: Some(unsupported_issue(document, found)),
            },
            Err(error) => LoadedDocument {
                value: AccountsFile::default(),
                writable: false,
                is_new: false,
                issue: Some(StorageIssue {
                    template: None,
                    params: std::collections::BTreeMap::new(),
                    code: LauncherError::from_io(&error, "Reading accounts").code,
                    message: "Couldn’t read the saved account data.".into(),
                    document,
                }),
            },
        }
    }

    pub fn save_accounts(&self, accounts: &AccountsFile) -> LauncherResult<()> {
        document::save(&self.root.accounts(), accounts, None)
            .map_err(|e| LauncherError::from_io(&e, "Saving account details"))
    }

    /// Loads every instance directory whose name is a canonical UUID, reconciling
    /// each summary with its install lock. Corrections are written back.
    pub fn load_instances(&self) -> (Vec<InstanceFile>, Vec<StorageIssue>) {
        let mut instances = Vec::new();
        let mut issues = Vec::new();
        let Ok(entries) = fs::read_dir(self.root.instances_dir()) else {
            return (instances, issues);
        };
        for entry in entries.flatten() {
            let name = entry.file_name();
            // Deleted installations, and duplicates or installations taken from a
            // computer a stop or crash left unfinished.
            if name.to_str().is_some_and(|n| {
                n.starts_with(DELETED_PREFIX)
                    || n.starts_with(crate::duplicate::STAGING_PREFIX)
                    || n.starts_with(crate::transfer::app::STAGING_PREFIX)
            }) {
                let _ = fs::remove_dir_all(entry.path());
                continue;
            }
            let Some(id) = name.to_str().and_then(|n| n.parse::<InstanceId>().ok()) else {
                continue;
            };
            if !entry.file_type().is_ok_and(|t| t.is_dir()) {
                continue;
            }
            if fs::symlink_metadata(entry.path().join(DELETED_MARKER)).is_ok_and(|m| m.is_file()) {
                let _ = trash_folder(&self.root, &entry.path(), id);
                continue;
            }
            // A restore the launcher could not finish (its game folder or a world).
            crate::backup::store::tidy_restores(&entry.path());
            let game = self.root.game_dir(id);
            if crate::sandbox::plain_way(&game, Path::new("saves/x")) {
                crate::backup::store::tidy_restores(&game.join("saves"));
            }
            let path = self.root.instance_file(id);
            let document = self.relative(&path);
            let summary = match document::load::<InstanceFile>(&path, None) {
                Ok(Loaded::Valid(instance)) if instance.id == id => instance,
                Ok(Loaded::Valid(_)) => {
                    issues.push(StorageIssue {
                        template: None,
                        params: std::collections::BTreeMap::new(),
                        code: ErrorCode::StorageError,
                        message: "An installation record’s identifier doesn’t match its folder name, so it was skipped."
                            .into(),
                        document,
                    });
                    continue;
                }
                Ok(Loaded::Missing) => continue,
                Ok(Loaded::UnsupportedSchema { found }) => {
                    issues.push(unsupported_issue(document, found));
                    continue;
                }
                Ok(Loaded::Corrupt { .. } | Loaded::RecoveredFromBackup { .. }) => {
                    issues.push(StorageIssue {
                        template: None,
                        params: std::collections::BTreeMap::new(),
                        code: ErrorCode::StorageError,
                        message: "An installation record was damaged, so it was set aside. Its game folder and worlds weren’t touched."
                            .into(),
                        document,
                    });
                    continue;
                }
                Err(error) => {
                    issues.push(StorageIssue {
                        template: None,
                        params: std::collections::BTreeMap::new(),
                        code: LauncherError::from_io(&error, "Reading an installation").code,
                        message: "Couldn’t read an installation record.".into(),
                        document,
                    });
                    continue;
                }
            };
            let lock = match reconcile::read_lock(&self.root.install_lock(id)) {
                Ok(lock) => lock,
                // Not read this time (held by another program, a disk error): the
                // installation stays as its record says, and nothing is written.
                Err(error) => {
                    issues.push(StorageIssue {
                        template: None,
                        params: std::collections::BTreeMap::new(),
                        code: LauncherError::from_io(&error, "Reading the installation record")
                            .code,
                        message: "Couldn’t read an installation record.".into(),
                        document,
                    });
                    instances.push(summary);
                    continue;
                }
            };
            let reconciled = reconcile::reconcile(&summary, &lock);
            if reconciled.changed
                && let Err(error) = self.save_instance(&reconciled.instance)
            {
                issues.push(StorageIssue {
                    template: None,
                    params: std::collections::BTreeMap::new(),
                    code: error.code,
                    message: "An installation summary was corrected in memory but could not \
                              be saved."
                        .into(),
                    document,
                });
            }
            instances.push(reconciled.instance);
        }
        instances.sort_by(|a, b| a.created_at.cmp(&b.created_at).then(a.id.cmp(&b.id)));
        (instances, issues)
    }

    /// Creates the instance directories and writes its definition. A folder of the
    /// same installation that a delete left for the next start goes first: that start
    /// would otherwise take the new one with it.
    pub fn create_instance(&self, instance: &InstanceFile) -> LauncherResult<()> {
        let folder = self.root.instance_dir(instance.id);
        if fs::symlink_metadata(folder.join(DELETED_MARKER)).is_ok_and(|m| m.is_file()) {
            trash_folder(&self.root, &folder, instance.id).map_err(|e| {
                if atomic::is_busy(&e) {
                    LauncherError::new(
                        ErrorCode::InstanceBusy,
                        "An earlier delete of this installation hasn’t finished, and its files are still in use. Restart the launcher, then try again.",
                    )
                } else {
                    LauncherError::from_io(&e, "Creating the installation folder")
                }
            })?;
        }
        fs::create_dir_all(self.root.game_dir(instance.id))
            .map_err(|e| LauncherError::from_io(&e, "Creating the installation folder"))?;
        self.save_instance(instance)
    }

    /// Deletes an installation's folder: first moved aside in one rename, so
    /// an interrupted delete never leaves half an installation behind, then
    /// removed. What a failed removal leaves is cleared at the next start.
    ///
    /// On Windows a folder moves only once no program has anything inside it
    /// open (a game or installer that outlived its run, a scan). This runs under
    /// the state's lock, so it does not wait for that: its record alone is
    /// renamed to [`DELETED_MARKER`], in one rename too, the installation is
    /// gone at once and its files go at the next start.
    pub fn remove_instance(&self, id: InstanceId) -> LauncherResult<()> {
        let folder = self.root.instance_dir(id);
        match trash_folder(&self.root, &folder, id) {
            Ok(()) => Ok(()),
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok(()),
            Err(e) if atomic::is_busy(&e) => {
                eprintln!(
                    "storage: an installation's folder is held open; it goes at the next start"
                );
                atomic::rename(&self.root.instance_file(id), &folder.join(DELETED_MARKER))
                    .map_err(|e| LauncherError::from_io(&e, "Deleting the installation"))
            }
            Err(e) => Err(LauncherError::from_io(&e, "Deleting the installation")),
        }
    }

    /// Puts a duplicate built in `staged` (beside the installations) in place as
    /// `id`'s folder, in one rename.
    pub fn adopt_instance(&self, staged: &Path, id: InstanceId) -> LauncherResult<()> {
        let target = self.root.instance_dir(id);
        if fs::symlink_metadata(&target).is_ok() {
            return Err(LauncherError::internal(
                "An installation with this identifier already exists.",
            ));
        }
        atomic::rename_folder(staged, &target)
            .map_err(|e| LauncherError::from_io(&e, "Moving the duplicate into place"))
    }

    pub fn save_instance(&self, instance: &InstanceFile) -> LauncherResult<()> {
        document::save(&self.root.instance_file(instance.id), instance, None)
            .map_err(|e| LauncherError::from_io(&e, "Saving the installation"))
    }

    /// Writes an app-owned JSON cache document such as `compatibility.json`.
    pub fn write_cache<T: Serialize>(&self, path: &Path, value: &T) -> LauncherResult<()> {
        let mut bytes = serde_json::to_vec_pretty(value)
            .map_err(|_| LauncherError::internal("Couldn’t save a cache file."))?;
        bytes.push(b'\n');
        atomic::write(path, &bytes).map_err(|e| LauncherError::from_io(&e, "Writing a cache file"))
    }
}

/// Folders of deleted installations waiting to be removed.
const DELETED_PREFIX: &str = ".deleted-";

/// An installation's record renamed so when its folder could not be moved
/// ([`Store::remove_instance`]): the folder goes at the next start.
const DELETED_MARKER: &str = ".deleted-instance.json";

/// Moves an installation's folder aside, in one try (callers do not wait for a
/// held folder), and removes it.
fn trash_folder(root: &DataRoot, folder: &Path, id: InstanceId) -> std::io::Result<()> {
    let trash = root
        .instances_dir()
        .join(format!("{DELETED_PREFIX}{id}-{}", uuid::Uuid::new_v4()));
    fs::rename(folder, &trash)?;
    let _ = fs::remove_dir_all(&trash);
    Ok(())
}

fn unsupported_issue(document: String, found: u64) -> StorageIssue {
    StorageIssue::templated(
        ErrorCode::UnsupportedSchema,
        "This file was written by a newer launcher version (schema {schema}). It is kept \
         unchanged and is read-only here; update the launcher to use it.",
        &[("schema", found.to_string())],
        document,
    )
}

/// Defaults in place of settings this build cannot use, but with the statistics
/// choice of the first copy that still says it: only the player turns the
/// statistics back on.
fn with_kept_stats(copies: &[Option<&Path>]) -> Settings {
    let defaults = Settings::default();
    let stats = copies
        .iter()
        .flatten()
        .find_map(|path| stats_in(path))
        .unwrap_or(defaults.stats);
    Settings { stats, ..defaults }
}

/// The statistics choice a settings file still says, even when the rest of it
/// cannot be read.
fn stats_in(path: &Path) -> Option<bool> {
    if fs::metadata(path).ok()?.len() > document::MAX_DOCUMENT_BYTES {
        return None;
    }
    let bytes = fs::read(path).ok()?;
    if bytes.len() as u64 > document::MAX_DOCUMENT_BYTES {
        return None;
    }
    serde_json::from_slice::<serde_json::Value>(&bytes)
        .ok()?
        .get("stats")?
        .as_bool()
}

#[cfg(test)]
mod tests {
    use chrono::Utc;

    use super::*;
    use crate::storage::document::SCHEMA_VERSION;
    use crate::storage::models::{InstallationHealth, Resolution};

    fn open_temp() -> (tempfile::TempDir, Store) {
        let dir = tempfile::tempdir().unwrap();
        let root = DataRoot::new(dir.path().join("data root ü")).unwrap();
        let store = Store::open(root).unwrap();
        (dir, store)
    }

    fn instance(name: &str) -> InstanceFile {
        InstanceFile {
            schema_version: SCHEMA_VERSION,
            id: InstanceId::generate(),
            display_name: name.into(),
            version_id: "1.21.1".into(),
            manifest_sha1: None,
            created_at: Utc::now(),
            last_played_at: None,
            played_seconds: 0,
            max_heap_mib: 2048,
            memory_auto: false,
            resolution: Resolution::default(),
            health: InstallationHealth::NotInstalled,
            last_result: None,
            java: None,
            loader: None,
            jar_mods: Vec::new(),
            liteloader: None,
            notes: String::new(),
            java_provider: None,
            custom_java: None,
            java_major: None,
            smooth: None,
            smooth_declined: false,
            gamepad: None,
            rtx: None,
            frames: None,
            guard: false,
            guarded: None,
            skins_eased: None,
            graphics: Default::default(),
            compat: Default::default(),
            sandbox: Default::default(),
            jvm_arguments: String::new(),
            profile: None,
            game_arguments: String::new(),
            fullscreen: false,
            launcher_skins: true,
            own_game_settings: false,
            world_room: None,
            server_build: None,
            icon: None,
            group: String::new(),
            labels: Vec::new(),
            shared: None,
            open_console: false,
            phone_resolution: Default::default(),
            frames_resolution: None,
            zink: false,
            phone_renderer: Default::default(),
            retina_off: false,
        }
    }

    #[test]
    fn second_store_on_same_root_fails_closed() {
        let (_dir, store) = open_temp();
        let error = Store::open(store.root().clone()).unwrap_err();
        assert_eq!(error.code, ErrorCode::DataRootLocked);
    }

    #[test]
    fn instances_survive_reopen() {
        let dir = tempfile::tempdir().unwrap();
        let root = DataRoot::new(dir.path().to_path_buf()).unwrap();
        let created = instance("Survival");
        {
            let store = Store::open(root.clone()).unwrap();
            store.create_instance(&created).unwrap();
            let settings = Settings {
                selected_instance_id: Some(created.id),
                ..Settings::default()
            };
            store.save_settings(&settings).unwrap();
        }
        let store = Store::open(root).unwrap();
        let (instances, issues) = store.load_instances();
        assert!(issues.is_empty());
        assert_eq!(instances, vec![created.clone()]);
        assert_eq!(
            store.load_settings().value.selected_instance_id,
            Some(created.id)
        );
        assert!(store.root().game_dir(created.id).is_dir());
    }

    #[test]
    fn a_folder_marked_deleted_goes_at_the_next_start() {
        let dir = tempfile::tempdir().unwrap();
        let root = DataRoot::new(dir.path().to_path_buf()).unwrap();
        let kept = instance("Kept");
        let gone = instance("Gone");
        {
            let store = Store::open(root.clone()).unwrap();
            store.create_instance(&kept).unwrap();
            store.create_instance(&gone).unwrap();
            // What a delete leaves when the folder itself could not be moved.
            fs::rename(
                root.instance_file(gone.id),
                root.instance_dir(gone.id).join(DELETED_MARKER),
            )
            .unwrap();
        }
        let store = Store::open(root.clone()).unwrap();
        let (instances, issues) = store.load_instances();
        assert!(issues.is_empty());
        assert_eq!(instances, vec![kept.clone()]);
        assert!(!root.instance_dir(gone.id).exists());
        assert!(root.instance_dir(kept.id).is_dir());
    }

    #[test]
    fn foreign_directories_and_damaged_records_are_not_deleted() {
        let (_dir, store) = open_temp();
        let instances = store.root().instances_dir();
        fs::create_dir_all(instances.join("not-a-uuid")).unwrap();
        let damaged = instance("Damaged");
        store.create_instance(&damaged).unwrap();
        fs::write(store.root().instance_file(damaged.id), b"{oops").unwrap();
        fs::write(
            store.root().game_dir(damaged.id).join("options.txt"),
            b"keep",
        )
        .unwrap();

        let (loaded, issues) = store.load_instances();
        assert!(loaded.is_empty());
        assert_eq!(issues.len(), 1);
        assert!(instances.join("not-a-uuid").is_dir());
        assert_eq!(
            fs::read(store.root().game_dir(damaged.id).join("options.txt")).unwrap(),
            b"keep"
        );
    }

    #[test]
    fn newer_settings_schema_is_read_only() {
        let (_dir, store) = open_temp();
        fs::write(store.root().settings(), br#"{"schemaVersion":3}"#).unwrap();
        let loaded = store.load_settings();
        assert!(!loaded.writable);
        assert_eq!(loaded.issue.unwrap().code, ErrorCode::UnsupportedSchema);
        assert_eq!(
            fs::read(store.root().settings()).unwrap(),
            br#"{"schemaVersion":3}"#
        );
    }

    #[test]
    fn corrupt_settings_recover_from_backup_with_issue() {
        let (_dir, store) = open_temp();
        let mut settings = Settings {
            default_max_heap_mib: Some(3000),
            ..Settings::default()
        };
        store.save_settings(&settings).unwrap();
        settings.default_max_heap_mib = Some(5000);
        store.save_settings(&settings).unwrap();
        fs::write(store.root().settings(), b"\0\0\0").unwrap();

        let loaded = store.load_settings();
        assert_eq!(loaded.value.default_max_heap_mib, Some(3000));
        let issue = loaded.issue.unwrap();
        assert_eq!(issue.document, "settings.json");
        assert!(issue.message.contains("settings.json.corrupt-"));
    }

    #[test]
    fn a_damaged_file_that_says_statistics_off_beats_an_older_copy() {
        let (_dir, store) = open_temp();
        let on = Settings::default();
        assert!(on.stats);
        store.save_settings(&on).unwrap();
        let off = Settings {
            stats: false,
            ..Settings::default()
        };
        store.save_settings(&off).unwrap();
        let mut broken: serde_json::Value =
            serde_json::from_slice(&fs::read(store.root().settings()).unwrap()).unwrap();
        broken["theme"] = serde_json::json!(["not", "a", "theme"]);
        fs::write(
            store.root().settings(),
            serde_json::to_vec(&broken).unwrap(),
        )
        .unwrap();

        let loaded = store.load_settings();
        assert!(loaded.issue.is_some());
        assert!(!loaded.value.stats);
        // Written at once: the next start does not read the older copy's "on".
        assert!(!store.load_settings().value.stats);
    }

    #[test]
    fn settings_this_build_cannot_use_keep_statistics_off() {
        let (_dir, store) = open_temp();
        let settings = Settings {
            stats: false,
            ..Settings::default()
        };
        store.save_settings(&settings).unwrap();
        let mut newer: serde_json::Value =
            serde_json::from_slice(&fs::read(store.root().settings()).unwrap()).unwrap();
        newer["schemaVersion"] = serde_json::json!(SCHEMA_VERSION + 1);
        fs::write(store.root().settings(), serde_json::to_vec(&newer).unwrap()).unwrap();
        assert!(!store.load_settings().value.stats);

        // Both copies broken: the preserved one still says off.
        let (_dir, store) = open_temp();
        store.save_settings(&settings).unwrap();
        let mut broken: serde_json::Value =
            serde_json::from_slice(&fs::read(store.root().settings()).unwrap()).unwrap();
        broken["theme"] = serde_json::json!(["not", "a", "theme"]);
        let bytes = serde_json::to_vec(&broken).unwrap();
        fs::write(store.root().settings(), &bytes).unwrap();
        fs::write(store.root().settings_backup(), &bytes).unwrap();
        let loaded = store.load_settings();
        assert!(loaded.issue.is_some());
        assert!(!loaded.value.stats);
        assert_eq!(loaded.value.theme, Settings::default().theme);
    }

    #[test]
    fn stale_summary_is_reconciled_and_rewritten() {
        let (_dir, store) = open_temp();
        let mut stale = instance("Stale");
        stale.health = InstallationHealth::Ready;
        store.create_instance(&stale).unwrap();
        let (loaded, _) = store.load_instances();
        assert_eq!(loaded[0].health, InstallationHealth::NotInstalled);
        let on_disk: InstanceFile =
            serde_json::from_slice(&fs::read(store.root().instance_file(stale.id)).unwrap())
                .unwrap();
        assert_eq!(on_disk.health, InstallationHealth::NotInstalled);
    }

    #[cfg(unix)]
    #[test]
    fn an_install_record_not_read_this_time_changes_nothing() {
        let (_dir, store) = open_temp();
        let mut ready = instance("Ready");
        ready.health = InstallationHealth::Ready;
        store.create_instance(&ready).unwrap();
        // A read that fails (here a link to itself) is no damaged record.
        let lock = store.root().install_lock(ready.id);
        std::os::unix::fs::symlink(&lock, &lock).unwrap();
        let (loaded, issues) = store.load_instances();
        assert_eq!(loaded[0].health, InstallationHealth::Ready);
        assert_eq!(issues.len(), 1);
        let on_disk: InstanceFile =
            serde_json::from_slice(&fs::read(store.root().instance_file(ready.id)).unwrap())
                .unwrap();
        assert_eq!(on_disk.health, InstallationHealth::Ready);
    }

    #[test]
    fn interrupted_instance_write_leaves_readable_previous_version() {
        let (_dir, store) = open_temp();
        let mut record = instance("Before");
        store.create_instance(&record).unwrap();
        record.display_name = "After".into();
        let bytes = serde_json::to_vec(&record).unwrap();
        let prepared = atomic::prepare(&store.root().instance_file(record.id), &bytes).unwrap();
        std::mem::forget(prepared); // crash before commit

        let (loaded, issues) = store.load_instances();
        assert!(issues.is_empty());
        assert_eq!(loaded[0].display_name, "Before");
    }
}

/// Most files open at once that the launcher asks for: past macOS's own
/// default of 256, which a big installation's mod jars, read together for its
/// achievements and quests, run out of (other files then fail to open).
#[cfg(target_os = "macos")]
const OPEN_FILES: u64 = 10_240;
#[cfg(all(unix, not(target_os = "macos")))]
const OPEN_FILES: u64 = 65_536;

/// Raises the soft limit of open files up to [`OPEN_FILES`], never past the
/// hard limit; a refusal leaves the limit as it was.
#[cfg(unix)]
pub fn raise_open_files() {
    use rustix::process::{Resource, Rlimit, getrlimit, setrlimit};
    let now = getrlimit(Resource::Nofile);
    let want = now.maximum.map_or(OPEN_FILES, |hard| hard.min(OPEN_FILES));
    if now.current.is_some_and(|soft| soft < want) {
        let _ = setrlimit(
            Resource::Nofile,
            Rlimit {
                current: Some(want),
                maximum: now.maximum,
            },
        );
    }
}

#[cfg(all(test, unix))]
mod open_files_tests {
    #[test]
    fn the_open_files_limit_is_raised_within_the_hard_one() {
        use rustix::process::{Resource, getrlimit};
        super::raise_open_files();
        let now = getrlimit(Resource::Nofile);
        let want = now
            .maximum
            .map_or(super::OPEN_FILES, |hard| hard.min(super::OPEN_FILES));
        assert!(now.current.is_none_or(|soft| soft >= want), "{now:?}");
    }
}
