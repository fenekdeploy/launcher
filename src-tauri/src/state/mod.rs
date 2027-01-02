//! Authoritative application state
//! doc 06 "Bootstrap and ownership").
//!
//! The webview is a disposable view of this state. Every mutation is validated
//! here, persisted before it becomes visible, increments the monotonic revision and
//! emits exactly one event per revision.

pub mod activity;
pub mod dto;
pub mod ledger;
pub mod phone_java;
pub mod shared;

use std::collections::{BTreeMap, VecDeque};
use std::sync::{Mutex, MutexGuard, PoisonError};
use std::time::Instant;

use chrono::Utc;
use serde::Serialize;
use serde::de::DeserializeOwned;
use uuid::Uuid;

use crate::auth::client_id;
use crate::catalog::compatibility;
use crate::console::{self, Console, Said};
use crate::error::{ErrorCode, LauncherError, LauncherResult};
use crate::storage::document::SCHEMA_VERSION;
use crate::storage::models::{
    AccountsFile, InstallationHealth, InstanceFile, InstanceIcon, LastResult, NoTokenRecord,
    OperationKind, Outcome, ProfileRef, Settings, SharedSettings, StartView,
};
use crate::storage::paths::{DataRoot, InstanceId};
use crate::storage::{StorageIssue, Store};
use crate::validation::{self, MemoryPolicy, RESOLUTION_BOUNDS};
use activity::ActivityRegistry;
use dto::*;
use ledger::{Lookup, RequestLedger};

/// Receives backend events; the Tauri implementation forwards them to webviews.
pub trait EventSink: Send + Sync {
    fn emit(&self, event: &BackendEvent);
}

/// A sink that drops events, for contexts without a webview.
pub struct NoopSink;

impl EventSink for NoopSink {
    fn emit(&self, _event: &BackendEvent) {}
}

enum Availability {
    Ready(Box<Store>),
    Unavailable(LauncherError),
}

struct Inner {
    revision: u64,
    availability: Availability,
    ledger: RequestLedger,
    data: Data,
}

impl Inner {
    /// Before the storage is read.
    fn empty(data_root_path: Option<String>) -> Self {
        Self {
            revision: 0,
            availability: Availability::Unavailable(LauncherError::new(
                ErrorCode::StorageUnavailable,
                "Storage isn’t set up.",
            )),
            ledger: RequestLedger::default(),
            data: Data {
                data_root_path,
                settings: Settings::default(),
                settings_writable: false,
                settings_is_new: false,
                accounts: AccountsFile::default(),
                instances: BTreeMap::new(),
                issues: Vec::new(),
                current_run: None,
                last_run: None,
                auth: AuthStatus::signed_out(),
                queue: Vec::new(),
                preparing_packs: Vec::new(),
                content_jobs: Vec::new(),
                network: dto::NetworkStatus::Unknown,
                update: crate::update::UpdateView::default(),
                launcher_account: crate::launcher_account::Status::default(),
                operation_progress: None,
                recent_operations: VecDeque::new(),
            },
        }
    }
}

/// State that mutations change; kept apart from the store so both can be borrowed.
struct Data {
    data_root_path: Option<String>,
    settings: Settings,
    settings_writable: bool,
    settings_is_new: bool,
    accounts: AccountsFile,
    instances: BTreeMap<InstanceId, InstanceFile>,
    issues: Vec<StorageIssue>,
    current_run: Option<RunSummary>,
    last_run: Option<RunSummary>,
    auth: AuthStatus,
    queue: Vec<QueuedOperation>,
    preparing_packs: Vec<dto::PreparingPackView>,
    content_jobs: Vec<dto::ContentJobView>,
    network: dto::NetworkStatus,
    update: crate::update::UpdateView,
    launcher_account: crate::launcher_account::Status,
    operation_progress: Option<OperationProgress>,
    recent_operations: VecDeque<OperationResult>,
}

/// Recent terminal operation outcomes kept for recreated webviews.
const RECENT_OPERATIONS: usize = 10;

pub struct AppState {
    epoch: String,
    app_version: String,
    memory: Result<MemoryPolicy, LauncherError>,
    inner: Mutex<Inner>,
    activity: ActivityRegistry,
    sink: Box<dyn EventSink>,
    console: Console,
    /// What the launcher did, step by step, for the console window.
    steps: crate::steps::Steps,
    /// The current game for the console window, kept in step with `current_run`
    /// Taken only on its own or inside `inner`, never the other way round.
    game: Mutex<Option<GameMark>>,
    /// The memory left to games beside the world this computer has open; each goes
    /// once what keeps it drops it.
    room_heaps: Mutex<Vec<std::sync::Weak<RoomHeap>>>,
}

/// While it is kept, the game of `room`'s installation, or any game without a room, gets
/// at most `mib` of memory.
pub struct RoomHeap {
    room: Option<String>,
    mib: u32,
}

impl AppState {
    /// Opens storage at `root`. Never fails: an unusable data directory leaves the
    /// state unavailable with an explanatory error in the snapshot.
    pub fn initialize(
        root: LauncherResult<DataRoot>,
        app_version: impl Into<String>,
        memory: Result<MemoryPolicy, LauncherError>,
        sink: Box<dyn EventSink>,
    ) -> Self {
        let data_root_path = root
            .as_ref()
            .ok()
            .map(|r| r.path().to_string_lossy().into_owned());
        let mut inner = Inner::empty(data_root_path);
        match root.and_then(Store::open) {
            Ok(store) => {
                let settings = store.load_settings();
                let accounts = store.load_accounts();
                let (instances, mut issues) = store.load_instances();
                issues.extend(settings.issue);
                issues.extend(accounts.issue);
                if let Err(error) = store.write_cache(
                    &store.root().compatibility(),
                    &compatibility::policy_document(),
                ) {
                    issues.push(StorageIssue {
                        template: None,
                        params: std::collections::BTreeMap::new(),
                        code: error.code,
                        message: "Couldn’t save a copy of the compatibility list.".into(),
                        document: "compatibility.json".into(),
                    });
                }
                // No job can be running yet: unfinished ones were interrupted.
                if let Err(error) = crate::runtime::reconcile_runtimes(store.root()) {
                    issues.push(StorageIssue {
                        template: None,
                        params: std::collections::BTreeMap::new(),
                        code: error.code,
                        message: "Couldn’t remove the leftovers of an interrupted Java install."
                            .into(),
                        document: "runtimes".into(),
                    });
                }
                let interrupted = match crate::download::receipt::reconcile_jobs(store.root()) {
                    Ok(interrupted) => interrupted,
                    Err(error) => {
                        issues.push(StorageIssue {
                            template: None,
                            params: std::collections::BTreeMap::new(),
                            code: error.code,
                            message: "Couldn’t clear the records of unfinished downloads.".into(),
                            document: "jobs".into(),
                        });
                        Vec::new()
                    }
                };
                // Store files no installation names any more (mods::depot).
                crate::mods::depot::sweep_later(store.root().clone());
                let data = &mut inner.data;
                data.settings = settings.value;
                data.settings_writable = settings.writable;
                data.settings_is_new = settings.is_new;
                data.accounts = accounts.value.clone().migrated();
                if data.accounts != accounts.value && accounts.writable {
                    // Best effort: the earlier format is read again next time.
                    let _ = store.save_accounts(&data.accounts);
                }
                // The auth service restores and re-verifies the saved accounts.
                data.auth.accounts = data
                    .accounts
                    .accounts
                    .iter()
                    .map(|a| MicrosoftAccount {
                        profile_id: a.profile_id.clone(),
                        profile_name: a.profile_name.clone(),
                        state: AccountState::Refreshing,
                        error: None,
                        family: None,
                    })
                    .collect();
                data.auth.pending_sign_outs = pending_view(&data.accounts);
                data.instances = instances.into_iter().map(|i| (i.id, i)).collect();
                // Memory, window and fullscreen that follow the shared settings.
                for instance in data.instances.values_mut() {
                    if shared::settle_at_load(instance, &data.settings, memory.as_ref().ok()) {
                        // Best effort: settled again from the same values next time.
                        let _ = store.save_instance(instance);
                    }
                }
                for receipt in interrupted {
                    record_interrupted(data, &store, &receipt, &mut issues);
                }
                data.issues = issues;
                // A selection that no longer exists is dropped in memory only.
                if let Some(selected) = data.settings.selected_instance_id
                    && !data.instances.contains_key(&selected)
                {
                    data.settings.selected_instance_id = None;
                }
                inner.availability = Availability::Ready(Box::new(store));
            }
            Err(error) => inner.availability = Availability::Unavailable(error),
        }
        let state = Self::with(inner, app_version.into(), memory, sink);
        state.log_startup();
        state
    }

    fn with(
        inner: Inner,
        app_version: String,
        memory: Result<MemoryPolicy, LauncherError>,
        sink: Box<dyn EventSink>,
    ) -> Self {
        Self {
            epoch: Uuid::new_v4().to_string(),
            app_version,
            memory,
            inner: Mutex::new(inner),
            activity: ActivityRegistry::new(),
            sink,
            console: Console::default(),
            steps: crate::steps::Steps::default(),
            game: Mutex::new(None),
            room_heaps: Mutex::default(),
        }
    }

    /// The data folder as it is, for a run without a window that only reads
    /// (`uninstall_report`): nothing is locked, settled or written, since another launcher
    /// may have the folder open. An error when the accounts are there but cannot be read:
    /// their names are what a report hides.
    pub fn observe(
        root: DataRoot,
        app_version: impl Into<String>,
        memory: Result<MemoryPolicy, LauncherError>,
    ) -> LauncherResult<Self> {
        use crate::storage::document::peek;
        let mut inner = Inner::empty(Some(root.path().to_string_lossy().into_owned()));
        let data = &mut inner.data;
        data.settings =
            peek::<Settings>(&root.settings(), Some(&root.settings_backup())).unwrap_or_default();
        data.accounts = match peek::<AccountsFile>(&root.accounts(), None) {
            Some(accounts) => accounts.migrated(),
            None if std::fs::symlink_metadata(root.accounts()).is_err() => AccountsFile::default(),
            None => return Err(LauncherError::storage_unavailable()),
        };
        data.instances = std::fs::read_dir(root.instances_dir())
            .into_iter()
            .flatten()
            .flatten()
            .filter_map(|e| e.file_name().to_str()?.parse::<InstanceId>().ok())
            .filter_map(|id| {
                let instance = peek::<InstanceFile>(&root.instance_file(id), None)?;
                (instance.id == id).then_some((id, instance))
            })
            .collect();
        inner.availability = Availability::Ready(Box::new(Store::observe(root)));
        Ok(Self::with(
            inner,
            app_version.into(),
            memory,
            Box::new(NoopSink),
        ))
    }

    /// The console journal.
    pub fn console(&self) -> &Console {
        &self.console
    }

    /// The console's steps.
    pub fn steps(&self) -> &crate::steps::Steps {
        &self.steps
    }

    /// The console journal after `after`, with the game that runs now. Never
    /// waits on `inner`, which store writes hold, and takes one lock at a time.
    pub fn read_console(&self, after: u64) -> ConsolePage {
        let mark = *self.game.lock().unwrap_or_else(PoisonError::into_inner);
        ConsolePage {
            page: self.console.read(after),
            run: mark.map(|mark| mark.at(Instant::now())),
        }
    }

    fn mark_game(&self, next: impl FnOnce(Option<GameMark>) -> Option<GameMark>) {
        let mut game = self.game.lock().unwrap_or_else(PoisonError::into_inner);
        *game = next(*game);
    }

    fn log_startup(&self) {
        let inner = self.lock();
        let data = &inner.data;
        self.console.info(format!(
            "Launcher {} started on {} {}",
            self.app_version,
            std::env::consts::OS,
            std::env::consts::ARCH
        ));
        match &inner.availability {
            Availability::Ready(_) => self.console.info(format!(
                "Data directory {}; {} installation(s); Java from {}",
                data.data_root_path.as_deref().unwrap_or("?"),
                data.instances.len(),
                data.settings.java_provider.as_str()
            )),
            Availability::Unavailable(error) => self
                .console
                .error(format!("Data directory unavailable: {}", error.message)),
        }
        if let Ok(memory) = &self.memory {
            self.console.info(format!(
                "Memory {} MiB; game heap {}–{} MiB, recommended {} MiB",
                memory.physical_mib,
                memory.min_heap_mib,
                memory.max_heap_mib,
                memory.recommended_heap_mib
            ));
        }
        for issue in &data.issues {
            self.console.warn(format!(
                "Storage notice ({}): {}",
                issue.document, issue.message
            ));
        }
    }

    /// `"Name" (Minecraft 1.21.1)` for journal lines.
    fn instance_label(&self, id: Option<InstanceId>) -> String {
        let inner = self.lock();
        id.and_then(|id| inner.data.instances.get(&id)).map_or_else(
            || "the launcher".to_owned(),
            |i| format!("\"{}\" (Minecraft {})", i.display_name, i.version_id),
        )
    }

    fn lock(&self) -> MutexGuard<'_, Inner> {
        self.inner.lock().unwrap_or_else(PoisonError::into_inner)
    }

    pub fn session_epoch(&self) -> &str {
        &self.epoch
    }

    pub fn activity(&self) -> &ActivityRegistry {
        &self.activity
    }

    /// The DATA_ROOT if storage is available.
    pub fn data_root(&self) -> Option<DataRoot> {
        match &self.lock().availability {
            Availability::Ready(store) => Some(store.root().clone()),
            Availability::Unavailable(_) => None,
        }
    }

    /// The DATA_ROOT, or the "Can’t access the launcher data." error.
    pub fn require_data_root(&self) -> LauncherResult<DataRoot> {
        self.data_root()
            .ok_or_else(LauncherError::storage_unavailable)
    }

    pub fn snapshot(&self) -> AppSnapshot {
        let inner = self.lock();
        let busy = |id: InstanceId| self.activity.ensure_instance_idle(id).is_err();
        let data = &inner.data;
        let mut instances: Vec<InstanceSummary> = data
            .instances
            .values()
            .map(|i| InstanceSummary::new(i, busy(i.id)))
            .collect();
        instances.sort_by(|a, b| a.created_at.cmp(&b.created_at).then(a.id.cmp(&b.id)));
        let (status, error) = match &inner.availability {
            Availability::Ready(_) => (DataRootStatus::Ready, None),
            Availability::Unavailable(error) => (DataRootStatus::Unavailable, Some(error.clone())),
        };
        AppSnapshot {
            api_schema_version: API_SCHEMA_VERSION,
            session_epoch: self.epoch.clone(),
            revision: inner.revision,
            app_version: self.app_version.clone(),
            data_root: DataRootInfo {
                status,
                path: data.data_root_path.clone(),
                error,
            },
            settings: SettingsView::new(&data.settings, data.settings_writable),
            account: account_summary(data),
            microsoft_client_id: client_id::build_time_status(),
            instances,
            active_operation: self.activity.current(),
            queue: data.queue.clone(),
            preparing_packs: data.preparing_packs.clone(),
            content_jobs: data.content_jobs.clone(),
            network: data.network,
            mirrored_hosts: crate::mirror::shared().mirrored(),
            public_mirror: crate::public_mirror::shared().in_use(),
            discord_community: crate::signed_data::discord_config::community(),
            quiet: crate::download::quiet::shared().view(),
            route: crate::routes::view(),
            update: data.update.clone(),
            current_run: data.current_run.clone(),
            last_run: data.last_run.clone(),
            parental: crate::parental::shared().view(game_start(data.current_run.as_ref())),
            lifecycle_harness_available: cfg!(debug_assertions),
            supported_versions: compatibility::SUPPORTED_VERSIONS,
            memory: MemoryLimits {
                policy: self.memory.as_ref().ok().copied(),
                error: self.memory.as_ref().err().cloned(),
                resolution: RESOLUTION_BOUNDS,
                phone_resolution_auto: crate::phone_resolution::auto_here(self.physical_mib()),
            },
            storage_issues: data.issues.clone(),
            operation_progress: data.operation_progress.clone(),
            recent_operations: data.recent_operations.iter().cloned().collect(),
        }
    }

    /// Runs a mutation with request-ID idempotency. The closure persists its
    /// changes and returns the result plus the events it produced; the revision
    /// is advanced once per event.
    fn mutate<P, R>(
        &self,
        command: &str,
        request: MutationRequest<P>,
        apply: impl FnOnce(&mut Data, &Store, P, &mut Vec<Change>) -> LauncherResult<R>,
    ) -> LauncherResult<R>
    where
        P: Serialize,
        R: Serialize + DeserializeOwned,
    {
        ledger::validate_request_id(&request.request_id)?;
        let fingerprint = format!(
            "{command}:{}",
            serde_json::to_string(&request.payload)
                .map_err(|_| LauncherError::invalid_input("The request data isn’t valid."))?
        );
        let mut guard = self.lock();
        let inner = &mut *guard;
        match inner.ledger.lookup(&request.request_id, &fingerprint)? {
            Lookup::Replay(Ok(value)) => {
                return serde_json::from_value(value)
                    .map_err(|_| LauncherError::internal("Couldn’t read a saved result."));
            }
            Lookup::Replay(Err(error)) => return Err(error),
            Lookup::New => {}
        }
        let store = match &inner.availability {
            Availability::Ready(store) => store,
            Availability::Unavailable(error) => {
                return Err(error.clone());
            }
        };
        let mut changes = Vec::new();
        let result = apply(&mut inner.data, store, request.payload, &mut changes);
        let recorded = match &result {
            Ok(value) => serde_json::to_value(value)
                .map_err(|_| LauncherError::internal("Couldn’t save the result.")),
            Err(error) => Err(error.clone()),
        };
        inner
            .ledger
            .record(request.request_id, fingerprint, recorded);
        for change in changes {
            inner.revision += 1;
            let event = self.event_for(inner.revision, &inner.data, change);
            self.sink.emit(&event);
        }
        result
    }

    /// Applies a change the backend makes on its own behalf (no request
    /// ledger), saving through the store and emitting its events.
    fn change<R>(
        &self,
        apply: impl FnOnce(&mut Data, &Store, &mut Vec<Change>) -> LauncherResult<R>,
    ) -> LauncherResult<R> {
        let mut guard = self.lock();
        let inner = &mut *guard;
        let store = match &inner.availability {
            Availability::Ready(store) => store,
            Availability::Unavailable(error) => {
                return Err(error.clone());
            }
        };
        let mut changes = Vec::new();
        let result = apply(&mut inner.data, store, &mut changes);
        for change in changes {
            inner.revision += 1;
            let event = self.event_for(inner.revision, &inner.data, change);
            self.sink.emit(&event);
        }
        result
    }

    fn event_for(&self, revision: u64, data: &Data, change: Change) -> BackendEvent {
        let session_epoch = self.epoch.clone();
        let timestamp = Utc::now();
        match change {
            Change::Instance(id) => {
                let busy = self.activity.ensure_instance_idle(id).is_err();
                let instance = data
                    .instances
                    .get(&id)
                    .map(|i| InstanceSummary::new(i, busy))
                    .expect("changed instance exists");
                BackendEvent::InstanceChanged(Box::new(EventEnvelope {
                    session_epoch,
                    revision,
                    timestamp,
                    body: InstanceChanged { instance },
                }))
            }
            Change::InstanceRemoved(instance_id) => {
                BackendEvent::InstanceRemoved(Box::new(EventEnvelope {
                    session_epoch,
                    revision,
                    timestamp,
                    body: InstanceRemoved { instance_id },
                }))
            }
            Change::Runs => BackendEvent::GameStateChanged(Box::new(EventEnvelope {
                session_epoch,
                revision,
                timestamp,
                body: GameStateChanged {
                    current_run: data.current_run.clone(),
                    last_run: data.last_run.clone(),
                    active_operation: self.activity.current(),
                    busy_instances: self.activity.busy_instances(),
                    queue: data.queue.clone(),
                    preparing_packs: data.preparing_packs.clone(),
                    content_jobs: data.content_jobs.clone(),
                    network: data.network,
                    mirrored_hosts: crate::mirror::shared().mirrored(),
                    public_mirror: crate::public_mirror::shared().in_use(),
                    quiet: crate::download::quiet::shared().view(),
                    route: crate::routes::view(),
                    update: data.update.clone(),
                    parental: crate::parental::shared().view(game_start(data.current_run.as_ref())),
                },
            })),
            Change::Account => BackendEvent::AccountStateChanged(Box::new(EventEnvelope {
                session_epoch,
                revision,
                timestamp,
                body: AccountStateChanged {
                    account: account_summary(data),
                },
            })),
            Change::OperationFinished(result) => {
                BackendEvent::OperationFinished(Box::new(EventEnvelope {
                    session_epoch,
                    revision,
                    timestamp,
                    body: OperationFinished {
                        result: *result,
                        active_operation: self.activity.current(),
                        busy_instances: self.activity.busy_instances(),
                    },
                }))
            }
            Change::Settings => BackendEvent::SettingsChanged(Box::new(EventEnvelope {
                session_epoch,
                revision,
                timestamp,
                body: SettingsChanged {
                    settings: SettingsView::new(&data.settings, data.settings_writable),
                },
            })),
        }
    }

    /// Applies a backend-initiated change (not a user request) and emits its event.
    fn publish(&self, apply: impl FnOnce(&mut Data) -> bool, change: Change) {
        let mut guard = self.lock();
        let inner = &mut *guard;
        if apply(&mut inner.data) {
            inner.revision += 1;
            let event = self.event_for(inner.revision, &inner.data, change);
            self.sink.emit(&event);
        }
    }

    /// Records the start of a supervised run.
    pub fn begin_run(&self, run: RunSummary) {
        let text = format!(
            "Run {} of {}: {}",
            short(&run.run_id),
            self.instance_label(run.instance_id),
            console::name(&run.state)
        );
        match run.instance_id.and_then(|id| self.instance(id)) {
            Some(instance) if run.kind == RunKind::Game && run.probe.is_none() => {
                self.console.say(
                    console::Level::Info,
                    text,
                    Said::Starting {
                        mods: self.enabled_mod_count(instance.id),
                        heap_mib: self.heap_for_launch(&instance),
                        name: instance.display_name,
                    },
                );
            }
            _ => self.console.info(text),
        }
        self.publish(
            |data| {
                self.mark_game(|_| GameMark::begin(&run, Instant::now(), Utc::now()));
                quiet_downloads(Some(&run));
                self.steps.run(
                    &run,
                    run.instance_id.and_then(|id| data.instances.get(&id)),
                    self.console.game_errors(),
                );
                data.current_run = Some(run);
                true
            },
            Change::Runs,
        );
    }

    /// Updates the current run if it is still `run_id`.
    pub fn update_run(&self, run_id: &str, update: impl FnOnce(&mut RunSummary)) {
        let console = &self.console;
        self.publish(
            |data| match data.current_run.as_mut() {
                Some(run) if run.run_id == run_id => {
                    let before = run.state;
                    update(run);
                    self.mark_game(|before| GameMark::update(before, run, Instant::now()));
                    quiet_downloads(Some(run));
                    self.steps.run(run, None, console.game_errors());
                    if run.state != before {
                        console.info(format!(
                            "Run {}: {}",
                            short(run_id),
                            console::name(&run.state)
                        ));
                    }
                    true
                }
                _ => false,
            },
            Change::Runs,
        );
    }

    /// Moves the current run to `last_run` with its final state.
    pub fn finish_run(&self, run_id: &str, finish: impl FnOnce(&mut RunSummary)) {
        self.publish(
            |data| match data.current_run.take() {
                Some(mut run) if run.run_id == run_id => {
                    finish(&mut run);
                    self.mark_game(|_| None);
                    quiet_downloads(None);
                    log_run_end(&self.console, &run);
                    self.steps.run_ended(&run, self.console.game_errors());
                    data.last_run = Some(run);
                    true
                }
                other => {
                    data.current_run = other;
                    false
                }
            },
            Change::Runs,
        );
    }

    /// The game that ended before the launcher was closed, so its crash window opens again
    /// (`uninstall_help`). A launcher still open since that game takes the cause with the
    /// fix asked for; nothing while it knows a newer game.
    pub fn recall_run(&self, run: RunSummary) {
        self.publish(
            |data| {
                if data.current_run.is_some() {
                    return false;
                }
                match &mut data.last_run {
                    None => data.last_run = Some(run),
                    Some(last) if last.run_id == run.run_id => last.diagnosis = run.diagnosis,
                    Some(_) => return false,
                }
                true
            },
            Change::Runs,
        );
    }

    /// Installs and repairs waiting their turn.
    pub fn queue(&self) -> Vec<QueuedOperation> {
        self.lock().data.queue.clone()
    }

    /// Replaces the queue and announces it with the run state.
    pub fn set_queue(&self, queue: Vec<QueuedOperation>) {
        self.publish(
            |data| {
                if data.queue == queue {
                    false
                } else {
                    data.queue = queue;
                    true
                }
            },
            Change::Runs,
        );
    }

    /// Modpacks currently waiting for the catalog server to prepare their files.
    pub fn preparing_packs(&self) -> Vec<dto::PreparingPackView> {
        self.lock().data.preparing_packs.clone()
    }

    /// Inserts or updates a background preparing-pack entry and announces it.
    pub fn upsert_preparing_pack(&self, view: dto::PreparingPackView) {
        self.steps.preparing(&view, Utc::now());
        self.publish(
            |data| {
                if let Some(slot) = data.preparing_packs.iter_mut().find(|p| p.id == view.id) {
                    if *slot == view {
                        return false;
                    }
                    *slot = view;
                } else {
                    data.preparing_packs.push(view);
                }
                true
            },
            Change::Runs,
        );
    }

    /// Removes a background preparing-pack entry by ID and announces it.
    pub fn remove_preparing_pack(&self, id: &str) -> bool {
        self.steps.not_prepared(id, Utc::now());
        let mut removed = false;
        self.publish(
            |data| {
                let before = data.preparing_packs.len();
                data.preparing_packs.retain(|p| p.id != id);
                removed = data.preparing_packs.len() != before;
                removed
            },
            Change::Runs,
        );
        removed
    }

    /// Inserts or updates a job of the content queue and announces it.
    /// Only the last [`FINISHED_JOBS_KEPT`] finished jobs stay.
    pub fn upsert_content_job(&self, view: dto::ContentJobView) {
        self.publish(
            |data| {
                if let Some(slot) = data.content_jobs.iter_mut().find(|j| j.id == view.id) {
                    if *slot == view {
                        return false;
                    }
                    *slot = view;
                } else {
                    data.content_jobs.push(view);
                }
                let over = |j: &dto::ContentJobView| j.state == "done" || j.state == "failed";
                let finished = data.content_jobs.iter().filter(|j| over(j)).count();
                let mut drop = finished.saturating_sub(FINISHED_JOBS_KEPT);
                data.content_jobs.retain(|j| {
                    if drop > 0 && over(j) {
                        drop -= 1;
                        false
                    } else {
                        true
                    }
                });
                true
            },
            Change::Runs,
        );
    }

    /// A job of the content queue by id.
    pub fn content_job(&self, id: &str) -> Option<dto::ContentJobView> {
        self.lock()
            .data
            .content_jobs
            .iter()
            .find(|j| j.id == id)
            .cloned()
    }

    /// Removes a job of the content queue by id and announces it.
    pub fn remove_content_job(&self, id: &str) -> bool {
        let mut removed = false;
        self.publish(
            |data| {
                let before = data.content_jobs.len();
                data.content_jobs.retain(|j| j.id != id);
                removed = data.content_jobs.len() != before;
                removed
            },
            Change::Runs,
        );
        removed
    }

    /// Whether the internet can be reached, as last checked.
    pub fn network(&self) -> dto::NetworkStatus {
        self.lock().data.network
    }

    /// Whether the launcher knows it has no internet. A request needs no look here
    /// ([`crate::connectivity::send`]): this is for work better not begun at all.
    pub fn offline(&self) -> bool {
        self.network() == dto::NetworkStatus::Offline
    }

    /// Records the network status and announces a change with the run state.
    pub fn set_network(&self, status: dto::NetworkStatus) {
        self.publish(
            |data| {
                if data.network == status {
                    false
                } else {
                    data.network = status;
                    true
                }
            },
            Change::Runs,
        );
    }

    /// The launcher update's state, announced with the run state.
    pub fn update(&self) -> crate::update::UpdateView {
        self.lock().data.update.clone()
    }

    pub fn set_update(&self, view: crate::update::UpdateView) {
        self.publish(
            |data| {
                if data.update == view {
                    false
                } else {
                    data.update = view;
                    true
                }
            },
            Change::Runs,
        );
    }

    /// Changes settings the launcher keeps for itself (not from the interface).
    pub fn edit_settings(&self, edit: impl FnOnce(&mut Settings)) -> LauncherResult<()> {
        let mut guard = self.lock();
        let inner = &mut *guard;
        let mut settings = inner.data.settings.clone();
        edit(&mut settings);
        if settings == inner.data.settings {
            return Ok(());
        }
        if let Availability::Ready(store) = &inner.availability
            && inner.data.settings_writable
        {
            store.save_settings(&settings)?;
        }
        inner.data.settings = settings;
        Ok(())
    }

    /// [`Self::edit_settings`] for this run only, when the settings could not be saved:
    /// the change holds in memory until the launcher ends (the installer's choices,
    /// kept on disk to be applied again at the next start).
    pub fn edit_settings_unsaved(&self, edit: impl FnOnce(&mut Settings)) {
        edit(&mut self.lock().data.settings);
    }

    /// Re-announces run state, for example after the activity permit was released.
    pub fn announce_runs(&self) {
        self.publish(|_| true, Change::Runs);
    }

    /// Accounts and profiles as the interface shows them.
    pub fn account(&self) -> AccountSummary {
        account_summary(&self.lock().data)
    }

    /// What the auth service last reported.
    pub fn auth_status(&self) -> AuthStatus {
        self.lock().data.auth.clone()
    }

    /// Replaces the auth service's report and announces it.
    pub fn set_auth_status(&self, status: AuthStatus) {
        let console = &self.console;
        self.publish(
            |data| {
                if data.auth == status {
                    return false;
                }
                for account in &status.accounts {
                    let before = data
                        .auth
                        .accounts
                        .iter()
                        .find(|a| a.profile_id == account.profile_id)
                        .map(|a| a.state);
                    if before != Some(account.state) {
                        let text = format!(
                            "Account {}: {}",
                            account.profile_name,
                            console::name(&account.state)
                        );
                        match &account.error {
                            Some(error) => console.warn(format!("{text} — {}", error.message)),
                            None => console.info(text),
                        }
                    }
                }
                if status.login_error != data.auth.login_error
                    && let Some(error) = &status.login_error
                {
                    // A network failure names the service and how it failed, in the
                    // fixed words of `auth::http` (a report then says which step).
                    let how = ["service", "transport"]
                        .iter()
                        .filter_map(|k| error.safe_details.as_ref()?.get(*k))
                        .map(ToString::to_string)
                        .collect::<Vec<_>>();
                    if how.is_empty() {
                        console.warn(format!("Sign-in: {}", error.message));
                    } else {
                        console.warn(format!("Sign-in: {} ({})", error.message, how.join(", ")));
                    }
                }
                data.auth = status;
                true
            },
            Change::Account,
        );
    }

    /// True while a launcher-account sign-in (including Discord/Google/Passkey
    /// browser handoff) is waiting to finish.
    pub fn launcher_account_signing_in(&self) -> bool {
        self.lock().data.launcher_account.signing_in
    }

    /// Changes what the launcher account shows and announces it.
    pub fn set_launcher_account_status(
        &self,
        edit: impl FnOnce(&mut crate::launcher_account::Status),
    ) {
        let mut signing_changed = false;
        self.publish(
            |data| {
                let before = data.launcher_account.clone();
                edit(&mut data.launcher_account);
                signing_changed = data.launcher_account.signing_in != before.signing_in;
                data.launcher_account != before
            },
            Change::Account,
        );
        if signing_changed {
            crate::tray::nudge_stay();
        }
    }

    /// Whether no-token launches may play offline in the full game now.
    pub fn full_game_allowed(&self) -> bool {
        full_game_allowed(&self.lock().data)
    }

    /// The nick of the launcher account if `id` is the one signed in.
    pub fn launcher_account_nick(&self, id: &str) -> Option<String> {
        self.lock()
            .data
            .accounts
            .launcher_account
            .as_ref()
            .filter(|a| a.id == id)
            .map(|a| a.nick.clone())
    }

    /// The persisted account metadata (`accounts.json`).
    pub fn accounts_file(&self) -> AccountsFile {
        self.lock().data.accounts.clone()
    }

    /// Changes and persists account metadata in one step, so the auth service
    /// and profile commands never overwrite each other. Contains no secrets.
    pub fn update_accounts_file(
        &self,
        change: Box<dyn FnOnce(&mut AccountsFile) + Send + '_>,
    ) -> LauncherResult<()> {
        let result = {
            let mut guard = self.lock();
            let inner = &mut *guard;
            let Availability::Ready(store) = &inner.availability else {
                return Err(LauncherError::storage_unavailable());
            };
            let mut accounts = inner.data.accounts.clone();
            change(&mut accounts);
            if accounts == inner.data.accounts {
                return Ok(());
            }
            store.save_accounts(&accounts).map(|()| {
                inner.data.accounts = accounts;
            })
        };
        if result.is_ok() {
            self.publish(|_| true, Change::Account);
        }
        result
    }

    pub fn current_run(&self) -> Option<RunSummary> {
        self.lock().data.current_run.clone()
    }

    /// The run that ended last.
    pub fn last_run(&self) -> Option<RunSummary> {
        self.lock().data.last_run.clone()
    }

    /// A game of an installation with "Smooth play" runs: the launcher's own
    /// background work (update checks and downloads, statistics, reports, the
    /// feed's live check) waits until it ends.
    pub fn quiet(&self) -> bool {
        let inner = self.lock();
        inner.data.current_run.as_ref().is_some_and(|run| {
            run.kind == RunKind::Game
                && run.ended_at.is_none()
                && run
                    .instance_id
                    .and_then(|id| inner.data.instances.get(&id))
                    .is_some_and(|i| i.smooth.is_some())
        })
    }

    /// Waits while [`Self::quiet`], looking again every few seconds.
    pub async fn wait_until_loud(&self) {
        while self.quiet() {
            tokio::time::sleep(std::time::Duration::from_secs(10)).await;
        }
    }

    pub fn during_game_mode(&self) -> crate::storage::models::DuringGameMode {
        self.lock().data.settings.during_game_mode
    }

    /// Runtime provider for new installations.
    pub fn java_provider(&self) -> crate::storage::paths::JavaProvider {
        self.lock().data.settings.java_provider
    }

    /// The current settings.
    pub fn settings(&self) -> Settings {
        self.lock().data.settings.clone()
    }

    /// True when no `settings.json` existed on disk at startup (clean first launch).
    pub fn settings_is_new(&self) -> bool {
        self.lock().data.settings_is_new
    }

    /// Preselects the interface language on a clean first start in memory (before
    /// `settings.json` has been written or welcome completed). Any later explicit
    /// choice (such as Windows `install-choices.json` or the player's own change)
    /// overrides it, and saving any setting persists it.
    pub fn apply_initial_language(&self, language: crate::storage::models::Language) {
        let mut inner = self.lock();
        if inner.data.settings_is_new && !inner.data.settings.onboarding.welcome_done {
            inner.data.settings.language = language;
        }
    }

    pub fn app_version(&self) -> &str {
        &self.app_version
    }

    /// The computer's memory, when it could be read.
    pub fn physical_mib(&self) -> Option<u64> {
        self.memory.as_ref().ok().map(|m| m.physical_mib)
    }

    /// The memory a pack of so many mods gets here by itself.
    pub fn pack_memory(&self, mods: u32) -> Option<crate::validation::MemoryRecommendation> {
        let memory = self.memory.as_ref().ok()?;
        Some(memory.recommend(crate::validation::Workload::Modded { mods }))
    }

    /// The most memory a game may get on this computer, in MiB.
    pub fn heap_limit_mib(&self) -> Option<u32> {
        self.memory.as_ref().ok().map(|m| m.max_heap_mib)
    }

    /// Turns an installation's "Launcher skins" on or off: the Fenek Skins
    /// row of its Installed tab is this switch, not a file of its own.
    pub fn set_launcher_skins(&self, instance_id: InstanceId, on: bool) -> LauncherResult<()> {
        let request = MutationRequest {
            request_id: Uuid::new_v4().to_string(),
            payload: SetLauncherSkins { instance_id, on },
        };
        let activity = self.activity.clone();
        let result = self.mutate(
            "set_launcher_skins",
            request,
            |data, store, payload, changes| {
                let id = payload.instance_id;
                let current = data
                    .instances
                    .get(&id)
                    .ok_or_else(LauncherError::instance_not_found)?;
                activity.ensure_instance_idle(id)?;
                let eased = payload.on && current.skins_eased.is_some();
                if current.launcher_skins != payload.on || eased {
                    let mut updated = current.clone();
                    updated.turn_launcher_skins(payload.on);
                    store.save_instance(&updated)?;
                    data.instances.insert(id, updated);
                    changes.push(Change::Instance(id));
                }
                Ok(())
            },
        );
        match &result {
            Ok(()) => self.console.info(format!(
                "Launcher skins of an installation: {}",
                if on { "on" } else { "off" }
            )),
            Err(e) => self.console.warn(format!(
                "Changing launcher skins of an installation failed: {}",
                e.message
            )),
        }
        result
    }

    /// Keeps what "Smooth play" changed in an installation, or clears it
    /// The files and settings are changed by the caller first. Cleared, it was
    /// the player's switch: it never turns itself on there again.
    pub fn set_smooth(
        &self,
        instance_id: InstanceId,
        record: Option<crate::smooth::SmoothRecord>,
    ) -> LauncherResult<InstanceSummary> {
        let on = record.is_some();
        let request = MutationRequest {
            request_id: Uuid::new_v4().to_string(),
            payload: SetSmooth {
                instance_id,
                record,
            },
        };
        let result = self.mutate("set_smooth", request, |data, store, payload, changes| {
            let id = payload.instance_id;
            let current = data
                .instances
                .get(&id)
                .ok_or_else(LauncherError::instance_not_found)?;
            let mut updated = current.clone();
            if payload.record.is_none() {
                updated.smooth_declined = true;
            }
            updated.smooth = payload.record;
            if updated != *current {
                store.save_instance(&updated)?;
                data.instances.insert(id, updated);
                changes.push(Change::Instance(id));
            }
            Ok(InstanceSummary::new(&data.instances[&id], false))
        });
        match &result {
            Ok(i) => self.console.info(format!(
                "Smooth play of \"{}\": {}",
                i.display_name,
                if on { "on" } else { "off" }
            )),
            Err(e) => self.console.warn(format!(
                "Changing smooth play of an installation failed: {}",
                e.message
            )),
        }
        result
    }

    /// Keeps RTX Remix's record on an installation, or clears it; with a
    /// record, its own memory.
    pub fn set_rtx(
        &self,
        instance_id: InstanceId,
        record: Option<crate::rtx::Record>,
        heap_mib: Option<u32>,
    ) -> LauncherResult<InstanceSummary> {
        let request = MutationRequest {
            request_id: Uuid::new_v4().to_string(),
            payload: SetRtx {
                instance_id,
                record,
                heap_mib,
            },
        };
        self.mutate("set_rtx", request, |data, store, payload, changes| {
            let id = payload.instance_id;
            let current = data
                .instances
                .get(&id)
                .ok_or_else(LauncherError::instance_not_found)?;
            let mut updated = current.clone();
            updated.rtx = payload.record;
            if let Some(heap) = payload.heap_mib {
                shared::own_memory(&mut updated, heap);
            }
            if updated != *current {
                store.save_instance(&updated)?;
                data.instances.insert(id, updated);
                changes.push(Change::Instance(id));
            }
            Ok(InstanceSummary::new(&data.instances[&id], false))
        })
    }

    /// Keeps what "Gamepad" added to an installation, or clears it, with
    /// the mod loader it put in or takes out; a changed loader leaves the
    /// installation to be installed again. The files are changed by the caller
    /// first.
    pub fn set_gamepad(
        &self,
        instance_id: InstanceId,
        record: Option<crate::gamepad::GamepadRecord>,
        loader: Option<Option<crate::loader::LoaderChoice>>,
    ) -> LauncherResult<InstanceSummary> {
        let on = record.is_some();
        let request = MutationRequest {
            request_id: Uuid::new_v4().to_string(),
            payload: SetGamepad {
                instance_id,
                record,
                loader,
            },
        };
        let activity = self.activity.clone();
        let result = self.mutate("set_gamepad", request, |data, store, payload, changes| {
            let id = payload.instance_id;
            let current = data
                .instances
                .get(&id)
                .ok_or_else(LauncherError::instance_not_found)?;
            let mut updated = current.clone();
            updated.gamepad = payload.record;
            if let Some(loader) = payload.loader
                && loader != current.loader
            {
                if let Some(choice) = &loader {
                    choice.validate()?;
                }
                activity.ensure_instance_idle(id)?;
                updated.loader = loader;
                updated.health = InstallationHealth::NotInstalled;
            }
            if updated != *current {
                store.save_instance(&updated)?;
                data.instances.insert(id, updated);
                changes.push(Change::Instance(id));
            }
            Ok(InstanceSummary::new(&data.instances[&id], false))
        });
        match &result {
            Ok(i) => self.console.info(format!(
                "Gamepad of \"{}\": {}",
                i.display_name,
                if on { "on" } else { "off" }
            )),
            Err(e) => self.console.warn(format!(
                "Changing the gamepad of an installation failed: {}",
                e.message
            )),
        }
        result
    }

    /// The crash report install ID, made and saved on first use.
    pub fn install_id(&self) -> LauncherResult<String> {
        if let Some(id) = self.settings().install_id {
            return Ok(id);
        }
        let view = self.set_app_settings_inner(MutationRequest {
            request_id: uuid::Uuid::new_v4().to_string(),
            payload: SettingsPatch {
                new_install_id: Some(true),
                ..SettingsPatch::default()
            },
        })?;
        view.install_id
            .ok_or_else(|| LauncherError::internal("Couldn’t save the install ID."))
    }

    pub fn instance(&self, id: InstanceId) -> Option<InstanceFile> {
        self.lock().data.instances.get(&id).cloned()
    }

    /// The installation, or the "The installation no longer exists." error.
    pub fn require_instance(&self, id: InstanceId) -> LauncherResult<InstanceFile> {
        self.instance(id)
            .ok_or_else(LauncherError::instance_not_found)
    }

    pub fn instance_ids(&self) -> Vec<InstanceId> {
        self.lock().data.instances.keys().copied().collect()
    }

    /// Applies a backend-initiated change to an instance, persists it and
    /// announces it. Used by install/repair and launch bookkeeping.
    pub fn update_instance(
        &self,
        id: InstanceId,
        update: impl FnOnce(&mut InstanceFile),
    ) -> LauncherResult<InstanceSummary> {
        let mut guard = self.lock();
        let inner = &mut *guard;
        let Availability::Ready(store) = &inner.availability else {
            return Err(LauncherError::storage_unavailable());
        };
        let current = inner
            .data
            .instances
            .get(&id)
            .ok_or_else(LauncherError::instance_not_found)?;
        let mut updated = current.clone();
        update(&mut updated);
        if updated != *current {
            store.save_instance(&updated)?;
            inner.data.instances.insert(id, updated);
            inner.revision += 1;
            let event = self.event_for(inner.revision, &inner.data, Change::Instance(id));
            self.sink.emit(&event);
        }
        let busy = self.activity.ensure_instance_idle(id).is_err();
        Ok(InstanceSummary::new(&inner.data.instances[&id], busy))
    }

    /// [`Self::update_instance`] for a change that can be refused: nothing is saved
    /// when `update` fails.
    pub fn try_update_instance<T>(
        &self,
        id: InstanceId,
        update: impl FnOnce(&mut InstanceFile) -> LauncherResult<T>,
    ) -> LauncherResult<(T, InstanceFile)> {
        let mut guard = self.lock();
        let inner = &mut *guard;
        let Availability::Ready(store) = &inner.availability else {
            return Err(LauncherError::storage_unavailable());
        };
        let current = inner
            .data
            .instances
            .get(&id)
            .ok_or_else(LauncherError::instance_not_found)?;
        let mut updated = current.clone();
        let value = update(&mut updated)?;
        if updated != *current {
            store.save_instance(&updated)?;
            inner.data.instances.insert(id, updated.clone());
            inner.revision += 1;
            let event = self.event_for(inner.revision, &inner.data, Change::Instance(id));
            self.sink.emit(&event);
        }
        Ok((value, updated))
    }

    /// Publishes coalesced progress for a running operation. Progress does not
    /// advance the state revision; ignored once the operation has finished.
    pub fn publish_progress(&self, update: ProgressUpdate) {
        let mut guard = self.lock();
        let inner = &mut *guard;
        let data = &mut inner.data;
        if data
            .recent_operations
            .iter()
            .any(|r| r.operation_id == update.operation_id)
        {
            return;
        }
        let previous = data
            .operation_progress
            .as_ref()
            .filter(|p| p.operation_id == update.operation_id);
        let sequence = previous.map_or(1, |p| p.sequence + 1);
        if previous.is_none_or(|p| p.phase != update.phase) {
            let mut text = format!(
                "{} {}: {}",
                console::name(&update.kind),
                short(&update.operation_id),
                console::name(&update.phase)
            );
            if let Some(files) = update.total_files {
                text.push_str(&format!(" ({files} files"));
                if let Some(bytes) = update.total_download_bytes {
                    text.push_str(&format!(", {} to download", mib(bytes)));
                }
                text.push(')');
            }
            if matches!(update.kind, OperationKind::Install | OperationKind::Repair) {
                self.console.say(
                    console::Level::Info,
                    text,
                    Said::Phase {
                        kind: update.kind,
                        phase: update.phase,
                    },
                );
            } else {
                self.console.info(text);
            }
        }
        self.steps.progress(
            &update,
            update.instance_id.and_then(|id| data.instances.get(&id)),
            Utc::now(),
        );
        let progress = OperationProgress {
            session_epoch: self.epoch.clone(),
            operation_id: update.operation_id,
            instance_id: update.instance_id,
            kind: update.kind,
            sequence,
            revision: inner.revision,
            phase: update.phase,
            downloaded_bytes: update.downloaded_bytes,
            total_download_bytes: update.total_download_bytes,
            verified_files: update.verified_files,
            total_files: update.total_files,
            bytes_per_second: update.bytes_per_second,
            current_files: update.current_files,
            approval: update.approval,
            timestamp: Utc::now(),
        };
        data.operation_progress = Some(progress.clone());
        self.sink
            .emit(&BackendEvent::OperationProgress(Box::new(progress)));
    }

    /// Records the single terminal outcome of an operation and announces it.
    pub fn finish_operation(&self, result: OperationResult) {
        let text = format!(
            "{} {} of {}: {}; downloaded {} file(s) ({}), reused {}",
            console::name(&result.kind),
            short(&result.operation_id),
            self.instance_label(result.instance_id),
            console::name(&result.outcome),
            result.downloaded_files,
            mib(result.network_bytes),
            result.reused_files
        );
        let installed = matches!(result.kind, OperationKind::Install | OperationKind::Repair);
        let instance = result
            .instance_id
            .filter(|_| installed)
            .and_then(|id| self.instance(id));
        let say = |level, text: String| match &instance {
            Some(instance) => self.console.say(
                level,
                text,
                Said::Finished {
                    kind: result.kind,
                    outcome: result.outcome,
                    name: instance.display_name.clone(),
                    files: result.downloaded_files + result.reused_files,
                    bytes: result.network_bytes,
                },
            ),
            None if level == console::Level::Error => self.console.error(text),
            None => self.console.info(text),
        };
        match &result.error {
            Some(error) if result.outcome == Outcome::Failed => {
                // A network failure's cause in fixed words (`net::transport_cause`).
                let detail = |key| error.safe_details.as_ref().and_then(|d| d.get(key));
                let cause = match (detail("cause"), detail("chain")) {
                    (Some(c), Some(chain)) if c.to_string() == "other" => {
                        format!(", other: {chain}")
                    }
                    (Some(c), _) => format!(", {c}"),
                    // Which file it failed on, where the error names one.
                    _ => detail("file").map_or_else(String::new, |f| format!(", file {f}")),
                };
                say(
                    console::Level::Error,
                    format!(
                        "{text} — {} ({}{cause}, diagnostic {})",
                        error.message,
                        console::name(&error.code),
                        error.diagnostic_id
                    ),
                );
            }
            _ => say(console::Level::Info, text),
        }
        self.publish(
            |data| {
                if data
                    .recent_operations
                    .iter()
                    .any(|r| r.operation_id == result.operation_id)
                {
                    return false;
                }
                if data
                    .operation_progress
                    .as_ref()
                    .is_some_and(|p| p.operation_id == result.operation_id)
                {
                    data.operation_progress = None;
                }
                self.steps.finished(
                    &result,
                    result.instance_id.and_then(|id| data.instances.get(&id)),
                );
                data.recent_operations.push_front(result.clone());
                data.recent_operations.truncate(RECENT_OPERATIONS);
                true
            },
            Change::OperationFinished(Box::new(result.clone())),
        );
    }

    /// A recorded terminal outcome, if the operation finished recently.
    pub fn operation_result(&self, operation_id: &str) -> Option<OperationResult> {
        self.lock()
            .data
            .recent_operations
            .iter()
            .find(|r| r.operation_id == operation_id)
            .cloned()
    }

    pub fn create_instance(
        &self,
        request: MutationRequest<CreateInstancePayload>,
    ) -> LauncherResult<InstanceSummary> {
        self.create_instance_with(request, 0)
    }

    /// Creates an installation that will hold `mods` mods (a modpack's), so
    /// its memory is recommended for them.
    pub fn create_instance_with(
        &self,
        request: MutationRequest<CreateInstancePayload>,
        mods: u32,
    ) -> LauncherResult<InstanceSummary> {
        let result = self.create_instance_inner(request, mods);
        match &result {
            Ok(i) => self.console.say(
                console::Level::Info,
                format!(
                    "Created installation \"{}\" (Minecraft {}{})",
                    i.display_name,
                    i.version_id,
                    i.loader
                        .as_ref()
                        .map(|l| format!(", {} {}", l.kind.name(), l.version))
                        .unwrap_or_default()
                ),
                Said::Created {
                    name: i.display_name.clone(),
                },
            ),
            Err(e) => self
                .console
                .warn(format!("Creating an installation failed: {}", e.message)),
        }
        result
    }

    fn create_instance_inner(
        &self,
        request: MutationRequest<CreateInstancePayload>,
        mods: u32,
    ) -> LauncherResult<InstanceSummary> {
        let memory = self.memory.clone();
        self.mutate(
            "create_instance",
            request,
            |data, store, payload, changes| {
                let display_name = validation::validate_display_name(&payload.display_name)?;
                // Any version ID that is safe as a name; installing checks it
                // against Mojang's catalog.
                let version = crate::storage::paths::SafeName::parse(payload.version_id.trim())
                    .map_err(|_| {
                        LauncherError::invalid_input("This is not a valid Minecraft version.")
                            .with_detail("versionId", payload.version_id.clone())
                    })?;
                if let Some(loader) = &payload.loader {
                    loader.validate()?;
                }
                let liteloader = if payload.liteloader {
                    Some(liteloader_with_forge(
                        version.as_str(),
                        payload.loader.as_ref(),
                    )?)
                } else {
                    None
                };
                let mut instance = new_instance(
                    data,
                    &memory?,
                    InstanceId::generate(),
                    display_name,
                    version.as_str().to_owned(),
                    payload.loader.clone(),
                    mods,
                );
                instance.liteloader = liteloader;
                store.create_instance(&instance)?;
                let id = instance.id;
                data.instances.insert(id, instance);
                changes.push(Change::Instance(id));

                if data.settings.selected_instance_id.is_none() && data.settings_writable {
                    let mut settings = data.settings.clone();
                    settings.selected_instance_id = Some(id);
                    // The instance exists even if selecting it cannot be saved.
                    if store.save_settings(&settings).is_ok() {
                        data.settings = settings;
                        changes.push(Change::Settings);
                    }
                }
                Ok(InstanceSummary::new(&data.instances[&id], false))
            },
        )
    }

    /// Adds a duplicate built in `staged`: its folder goes in place in one
    /// rename, and it is selected when `select`. The caller holds the activity permit.
    pub fn add_duplicate(
        &self,
        instance: InstanceFile,
        staged: &std::path::Path,
        select: bool,
    ) -> LauncherResult<InstanceSummary> {
        self.change(|data, store, changes| {
            let id = instance.id;
            if data.instances.contains_key(&id) {
                return Err(LauncherError::internal(
                    "An installation with this identifier already exists.",
                ));
            }
            store.adopt_instance(staged, id)?;
            data.instances.insert(id, instance);
            changes.push(Change::Instance(id));
            if select && data.settings_writable {
                let mut settings = data.settings.clone();
                settings.selected_instance_id = Some(id);
                // The duplicate exists even if selecting it cannot be saved.
                if store.save_settings(&settings).is_ok() {
                    data.settings = settings;
                    changes.push(Change::Settings);
                }
            }
            Ok(InstanceSummary::new(&data.instances[&id], false))
        })
    }

    /// Makes an installation from one taken from a computer: its
    /// files are in `staged` (`game/`, icon, content lock), its record is
    /// new and goes in with them in one rename. Not selected: the phone's
    /// "Play" selects it.
    pub fn add_taken(
        &self,
        name: &str,
        version_id: &str,
        loader: Option<crate::loader::LoaderChoice>,
        mods: u32,
        staged: &std::path::Path,
    ) -> LauncherResult<InstanceSummary> {
        let display_name = validation::validate_display_name(name)?;
        let version = crate::storage::paths::SafeName::parse(version_id.trim())
            .map_err(|_| LauncherError::invalid_input("This is not a valid Minecraft version."))?;
        if let Some(loader) = &loader {
            loader.validate()?;
        }
        let memory = self.memory.clone()?;
        self.change(|data, store, changes| {
            let instance = new_instance(
                data,
                &memory,
                InstanceId::generate(),
                display_name,
                version.as_str().to_owned(),
                loader,
                mods,
            );
            let id = instance.id;
            crate::storage::document::save(&staged.join("instance.json"), &instance, None)
                .map_err(|e| LauncherError::from_io(&e, "Saving the installation"))?;
            store.adopt_instance(staged, id)?;
            data.instances.insert(id, instance);
            changes.push(Change::Instance(id));
            Ok(InstanceSummary::new(&data.instances[&id], false))
        })
    }

    /// Deletes an installation's record and folder. The caller holds
    /// the activity permit for it, so nothing runs there. Its queued installs
    /// and repairs are dropped, and another installation is selected.
    pub fn remove_instance(&self, id: InstanceId) -> LauncherResult<()> {
        let result = self.change(|data, store, changes| {
            let name = data
                .instances
                .get(&id)
                .ok_or_else(LauncherError::instance_not_found)?
                .display_name
                .clone();
            store.remove_instance(id)?;
            data.instances.remove(&id);
            changes.push(Change::InstanceRemoved(id));
            let before = data.queue.len();
            data.queue.retain(|q| q.instance_id != id);
            if data.queue.len() != before {
                changes.push(Change::Runs);
            }
            if data.settings.selected_instance_id == Some(id) {
                let mut settings = data.settings.clone();
                settings.selected_instance_id = data
                    .instances
                    .values()
                    .min_by_key(|i| i.created_at)
                    .map(|i| i.id);
                // Without a saved selection the next start simply picks none.
                if !data.settings_writable || store.save_settings(&settings).is_ok() {
                    data.settings = settings;
                    changes.push(Change::Settings);
                }
            }
            Ok(name)
        });
        match &result {
            Ok(name) => self
                .console
                .info(format!("Deleted installation \"{name}\"")),
            Err(e) => self
                .console
                .warn(format!("Deleting an installation failed: {}", e.message)),
        }
        result.map(|_| ())
    }

    /// The room instance of a world with friends: the one made for
    /// `room` before, or a new installation of `version` with `loader` (not
    /// installed yet), with memory for `mods`. Joining twice reuses it;
    /// other installations are never used for a room. When the room plays another
    /// loader than before (its host updated it, or opened the world with or without
    /// mods), the room's installation takes that loader and needs an install.
    pub fn room_instance(
        &self,
        room: &str,
        name: &str,
        version: &str,
        loader: Option<crate::loader::LoaderChoice>,
        mods: u32,
    ) -> LauncherResult<InstanceFile> {
        let room_id = uuid::Uuid::parse_str(room)
            .ok()
            .filter(|u| u.hyphenated().to_string() == room)
            .ok_or_else(|| LauncherError::invalid_input("This is not a room."))?;
        let room = room_id.hyphenated().to_string();
        let memory = self.memory.clone();
        let activity = self.activity.clone();
        self.change(|data, store, changes| {
            if let Some(found) = data
                .instances
                .values()
                .find(|i| i.world_room.as_deref() == Some(room.as_str()))
            {
                // Fabric that "Gamepad" put into a room without mods
                // stays while the room plays the same Minecraft: the controller
                // mod needs it.
                let gamepad_fabric = loader.is_none()
                    && found.version_id == version
                    && found.gamepad.as_ref().is_some_and(|g| g.loader_added)
                    && found
                        .loader
                        .as_ref()
                        .is_some_and(|l| l.kind == crate::loader::LoaderKind::Fabric);
                if !gamepad_fabric && (found.version_id != version || found.loader != loader) {
                    let id = found.id;
                    activity.ensure_instance_idle(id)?;
                    if let Some(loader) = &loader {
                        loader.validate()?;
                    }
                    let version =
                        crate::storage::paths::SafeName::parse(version).map_err(|_| {
                            LauncherError::invalid_input("This is not a valid Minecraft version.")
                        })?;
                    let mut updated = found.clone();
                    if updated.version_id != version.as_str() {
                        updated.version_id = version.as_str().to_owned();
                        updated.manifest_sha1 = None;
                    }
                    updated.loader = loader;
                    updated.liteloader = None;
                    updated.health = InstallationHealth::NotInstalled;
                    store.save_instance(&updated)?;
                    data.instances.insert(id, updated.clone());
                    changes.push(Change::Instance(id));
                    return Ok(updated);
                }
                return Ok(found.clone());
            }
            let display_name = validation::validate_display_name(name)
                .or_else(|_| validation::validate_display_name("World with friends"))?;
            let version = crate::storage::paths::SafeName::parse(version).map_err(|_| {
                LauncherError::invalid_input("This is not a valid Minecraft version.")
            })?;
            let id = InstanceId::generate();
            let mut instance = new_instance(
                data,
                &memory?,
                id,
                display_name,
                version.as_str().to_owned(),
                loader,
                mods,
            );
            instance.world_room = Some(room.clone());
            store.create_instance(&instance)?;
            data.instances.insert(id, instance.clone());
            changes.push(Change::Instance(id));
            Ok(instance)
        })
    }

    /// The installation that plays a catalog server's build: the one
    /// linked to it, else a new one for `version` and `loader`.
    pub fn server_instance(
        &self,
        link: &crate::storage::models::ServerBuildLink,
        name: &str,
        version: &str,
        loader: crate::loader::LoaderChoice,
        mods: u32,
    ) -> LauncherResult<InstanceFile> {
        let memory = self.memory.clone();
        self.change(|data, store, changes| {
            if let Some(found) = data.instances.values().find(|i| {
                i.server_build
                    .as_ref()
                    .is_some_and(|l| l.server == link.server && l.build == link.build)
            }) {
                return Ok(found.clone());
            }
            let display_name = validation::validate_display_name(name)
                .or_else(|_| validation::validate_display_name("Server build"))?;
            let version = crate::storage::paths::SafeName::parse(version).map_err(|_| {
                LauncherError::invalid_input("This is not a valid Minecraft version.")
            })?;
            let id = InstanceId::generate();
            let mut instance = new_instance(
                data,
                &memory?,
                id,
                display_name,
                version.as_str().to_owned(),
                Some(loader),
                mods,
            );
            instance.server_build = Some(crate::storage::models::ServerBuildLink {
                server: link.server.clone(),
                build: link.build,
                agreed: None,
            });
            store.create_instance(&instance)?;
            data.instances.insert(id, instance.clone());
            changes.push(Change::Instance(id));
            Ok(instance)
        })
    }

    /// Sets what an installation of a server's build was agreed to, or with
    /// `None` lets it go: it stays as an ordinary installation.
    pub fn set_server_build(
        &self,
        id: InstanceId,
        link: Option<crate::storage::models::ServerBuildLink>,
    ) -> LauncherResult<()> {
        self.change(|data, store, changes| {
            let current = data
                .instances
                .get(&id)
                .ok_or_else(LauncherError::instance_not_found)?;
            if current.server_build != link {
                let mut updated = current.clone();
                updated.server_build = link;
                store.save_instance(&updated)?;
                data.instances.insert(id, updated);
                changes.push(Change::Instance(id));
            }
            Ok(())
        })
    }

    /// Brings back a deleted installation from a backup of it: the
    /// same id, name, game version and loader, with default settings. Its game
    /// folder is then restored from the backup and the game files installed.
    pub fn recreate_instance(
        &self,
        id: InstanceId,
        display_name: &str,
        version_id: &str,
        loader: Option<crate::loader::LoaderChoice>,
    ) -> LauncherResult<InstanceFile> {
        let memory = self.memory.clone();
        self.change(|data, store, changes| {
            if data.instances.contains_key(&id) {
                return Err(LauncherError::invalid_input(
                    "This installation already exists.",
                ));
            }
            let display_name = validation::validate_display_name(display_name)?;
            let version = crate::storage::paths::SafeName::parse(version_id).map_err(|_| {
                LauncherError::invalid_input("This is not a valid Minecraft version.")
            })?;
            if let Some(loader) = &loader {
                loader.validate()?;
            }
            let instance = new_instance(
                data,
                &memory?,
                id,
                display_name,
                version.as_str().to_owned(),
                loader,
                0,
            );
            store.create_instance(&instance)?;
            data.instances.insert(id, instance.clone());
            changes.push(Change::Instance(id));
            Ok(instance)
        })
    }

    /// After the shared game files were deleted: installed versions
    /// must be repaired before they start again.
    pub fn game_files_removed(&self) {
        let _ = self.change(|data, store, changes| {
            for instance in data.instances.values_mut() {
                if matches!(
                    instance.health,
                    InstallationHealth::Ready | InstallationHealth::NeedsVerification
                ) {
                    let mut updated = instance.clone();
                    updated.health = InstallationHealth::RepairRequired;
                    if store.save_instance(&updated).is_ok() {
                        *instance = updated;
                        changes.push(Change::Instance(instance.id));
                    }
                }
            }
            Ok(())
        });
    }

    /// Sets an installation's health directly, as an install or repair would.
    #[cfg(test)]
    pub(crate) fn update_instance_health_for_test(
        &self,
        id: InstanceId,
        health: InstallationHealth,
    ) -> LauncherResult<()> {
        self.change(|data, store, changes| {
            let mut updated = data
                .instances
                .get(&id)
                .ok_or_else(LauncherError::instance_not_found)?
                .clone();
            updated.health = health;
            store.save_instance(&updated)?;
            data.instances.insert(id, updated);
            changes.push(Change::Instance(id));
            Ok(())
        })
    }

    /// Mod files in an installation's `mods` folder, enabled or not.
    pub fn mod_count(&self, id: InstanceId) -> u32 {
        self.data_root()
            .map_or(0, |root| mod_count(&root.game_dir(id).join("mods")))
    }

    /// The mods an installation starts with: enabled `.jar` files in its `mods` folder.
    pub fn enabled_mod_count(&self, id: InstanceId) -> u32 {
        self.data_root().map_or(0, |root| {
            files_in(&root.game_dir(id).join("mods"), |name| {
                name.ends_with(".jar")
            })
        })
    }

    /// The memory recommended for an installation, counting the mods in its
    /// game folder.
    pub fn recommend_memory_for(
        &self,
        id: InstanceId,
    ) -> LauncherResult<validation::MemoryRecommendation> {
        let memory = self.memory.clone()?;
        let instance = self.require_instance(id)?;
        let mods = self
            .data_root()
            .map_or(0, |root| mod_count(&root.game_dir(id).join("mods")));
        Ok(memory.recommend(validation::Workload::of(
            &instance.version_id,
            instance.loader.is_some(),
            mods,
        )))
    }

    /// The memory a launch gives the game: chosen now from this computer and
    /// the mods in the game folder when the installation asks for that
    /// else its own setting. No more than its share beside the server of
    /// its world, while that is open here ([`Self::limit_room_heap`]).
    pub fn heap_for_launch(&self, instance: &InstanceFile) -> u32 {
        let mib = if instance.memory_auto
            && let Ok(recommended) = self.recommend_memory_for(instance.id)
        {
            recommended.mib
        } else {
            instance.max_heap_mib
        };
        self.room_heaps
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .iter()
            .filter_map(std::sync::Weak::upgrade)
            .filter(|limit| limit.room.is_none() || limit.room == instance.world_room)
            .fold(mib, |mib, limit| mib.min(limit.mib))
    }

    /// Gives the game of `room`'s installation, or any game without a room, at most `mib`
    /// of memory while the answer is kept.
    pub fn limit_room_heap(&self, room: Option<&str>, mib: u32) -> std::sync::Arc<RoomHeap> {
        let limit = std::sync::Arc::new(RoomHeap {
            room: room.map(str::to_owned),
            mib,
        });
        let mut limits = self
            .room_heaps
            .lock()
            .unwrap_or_else(PoisonError::into_inner);
        limits.retain(|old| old.strong_count() > 0);
        limits.push(std::sync::Arc::downgrade(&limit));
        limit
    }

    /// The memory recommended for a new installation of `version_id`.
    pub fn recommend_memory(
        &self,
        version_id: &str,
        modded: bool,
        mods: u32,
    ) -> LauncherResult<validation::MemoryRecommendation> {
        let memory = self.memory.clone()?;
        Ok(memory.recommend(validation::Workload::of(version_id, modded, mods)))
    }

    /// Puts the launcher settings back to their defaults. The language,
    /// the selected installation and the statistics choice stay: a reset never
    /// turns the statistics back on.
    pub fn reset_settings(&self) -> LauncherResult<()> {
        let memory = self.memory.clone();
        self.change(|data, store, changes| {
            if !data.settings_writable {
                return Err(LauncherError::new(
                    ErrorCode::UnsupportedSchema,
                    "These settings were saved by a newer version of the launcher, so they weren’t changed.",
                ));
            }
            let settings = Settings {
                language: data.settings.language.clone(),
                selected_instance_id: data.settings.selected_instance_id,
                stats: data.settings.stats,
                stats_notice_seen: data.settings.stats_notice_seen,
                stats_notice_read: data.settings.stats_notice_read,
                // Not a setting: the welcome and the hints are not shown again.
                onboarding: data.settings.onboarding.clone(),
                // The player's own labels and folded groups, not settings.
                instance_labels: data.settings.instance_labels.clone(),
                collapsed_groups: data.settings.collapsed_groups.clone(),
                // Not settings either: what the launcher noted for itself.
                update_seed: data.settings.update_seed,
                last_version: data.settings.last_version.clone(),
                worlds_watch: data.settings.worlds_watch.clone(),
                creator_code: data.settings.creator_code.clone(),
                link_code: data.settings.link_code.clone(),
                creator_install_told: data.settings.creator_install_told,
                creator_play_told: data.settings.creator_play_told,
                ..Settings::default()
            };
            store.save_settings(&settings)?;
            data.settings = settings;
            changes.push(Change::Settings);
            follow_shared(data, store, memory.as_ref().ok(), changes);
            Ok(())
        })?;
        // The downloads follow the settings shown at once, as after a change.
        let settings = self.settings();
        crate::mirror::shared().set_mode(settings.download_source);
        crate::public_mirror::shared().set_enabled(settings.public_mirrors);
        crate::update::use_route_pick(&settings.server_route);
        Ok(())
    }

    pub fn update_instance_settings(
        &self,
        request: MutationRequest<UpdateInstanceSettingsPayload>,
    ) -> LauncherResult<InstanceSummary> {
        let id = request.payload.instance_id;
        let compat_before = self.instance(id).map(|i| i.compat.on);
        let sandbox_before = self.instance(id).map(|i| i.sandbox.on);
        let result = self.update_instance_settings_inner(request);
        // The sandbox turned off, counted once it changed.
        if sandbox_before == Some(true) && self.instance(id).is_some_and(|i| !i.sandbox.on) {
            crate::stats::sandbox(self, crate::stats::SandboxStep::TurnedOff);
        }
        // The player's own switch of compatibility mode, counted once it changed.
        if let (Some(before), Some(after)) = (compat_before, self.instance(id).map(|i| i.compat.on))
            && before != after
        {
            crate::stats::compat(
                self,
                if after {
                    crate::stats::CompatStep::On
                } else {
                    crate::stats::CompatStep::Off
                },
            );
        }
        match &result {
            Ok(i) => self.console.info(format!(
                "Settings of \"{}\": {}, {}×{}",
                i.display_name,
                if i.memory_auto {
                    "memory chosen before each launch".to_owned()
                } else {
                    format!("{} MiB", i.max_heap_mib)
                },
                i.resolution.width,
                i.resolution.height
            )),
            Err(e) => self.console.warn(format!(
                "Changing installation settings failed: {}",
                e.message
            )),
        }
        result
    }

    fn update_instance_settings_inner(
        &self,
        request: MutationRequest<UpdateInstanceSettingsPayload>,
    ) -> LauncherResult<InstanceSummary> {
        let memory = self.memory.clone();
        let activity = self.activity.clone();
        self.mutate(
            "update_instance_settings",
            request,
            |data, store, payload, changes| {
                let id = payload.instance_id;
                let current = data
                    .instances
                    .get(&id)
                    .ok_or_else(LauncherError::instance_not_found)?;
                // The amount it already has stays, as the settings page treats it: an
                // installation from another computer may hold more than this one allows.
                let memory = memory?;
                let max_heap_mib = if payload.max_heap_mib == current.max_heap_mib {
                    current.max_heap_mib
                } else {
                    memory.validate_heap(payload.max_heap_mib)?
                };
                let resolution = validation::validate_resolution(payload.resolution)?;
                let mut updated = current.clone();
                updated.max_heap_mib = max_heap_mib;
                updated.resolution = resolution;
                if let Some(auto) = payload.memory_auto {
                    updated.memory_auto = auto;
                }
                if let Some(fullscreen) = payload.fullscreen {
                    updated.fullscreen = fullscreen;
                }
                if let Some(open) = payload.open_console {
                    updated.open_console = open;
                }
                if let Some(resolution) = payload.phone_resolution {
                    updated.phone_resolution = resolution;
                }
                if let Some(own) = payload.own_game_settings {
                    updated.own_game_settings = own;
                }
                if let Some(skins) = payload.launcher_skins {
                    updated.turn_launcher_skins(skins);
                }
                if let Some(on) = payload.liteloader {
                    updated.liteloader = if on {
                        Some(liteloader_with_forge(
                            &current.version_id,
                            current.loader.as_ref(),
                        )?)
                    } else {
                        None
                    };
                }
                if let Some(choice) = payload.graphics {
                    updated.graphics.chosen_by_hand(choice);
                }
                // Only on a computer that can take it; the player's own switch.
                if let Some(on) = payload.compat.filter(|_| crate::compat::OFFERED)
                    && on != updated.compat.on
                {
                    updated.compat = if on {
                        crate::compat::Record::turned_on()
                    } else {
                        crate::compat::Record::turned_off()
                    };
                }
                // Only the player's own switches, on a computer.
                if crate::sandbox::OFFERED {
                    if let Some(on) = payload.sandbox {
                        updated.sandbox.on = on;
                    }
                    if let Some(offline) = payload.offline {
                        updated.sandbox.offline = offline;
                    }
                }
                // Only on a phone (stage 8 + built-in OpenGL renderer selector):
                // `phone_renderer` is canonical and keeps legacy `zink` synchronized.
                if crate::smooth::PHONE {
                    if let Some(choice) = payload.phone_renderer {
                        updated.set_phone_renderer(choice);
                    } else if let Some(on) = payload.zink {
                        if on {
                            updated.set_phone_renderer(
                                crate::launch::phone::PhoneRendererChoice::Zink,
                            );
                        } else if updated.effective_phone_renderer()
                            == crate::launch::phone::PhoneRendererChoice::Zink
                        {
                            updated.set_phone_renderer(
                                crate::launch::phone::PhoneRendererChoice::Auto,
                            );
                        } else {
                            updated.zink = false;
                        }
                    }
                }
                // Only on a Mac; the player's choice wins over Smooth play's.
                if let Some(on) = payload.retina.filter(|_| crate::retina::offered()) {
                    crate::retina::choose(&mut updated, on);
                }
                if let Some(arguments) = &payload.game_arguments {
                    crate::launch::arguments::parse_game_arguments(arguments)?;
                    updated.game_arguments = arguments.trim().to_owned();
                }
                // A value equal to the shared one is shared again, any other own.
                shared::settle(&mut updated, &data.settings, Some(&memory));
                // The launcher's mod alone may be turned on or off while the game
                // runs: it acts from the next start. Anything else waits.
                let mut others = updated.clone();
                others.launcher_skins = current.launcher_skins;
                others.skins_eased = current.skins_eased.clone();
                if others != *current {
                    activity.ensure_instance_idle(id)?;
                }
                if updated != *current {
                    store.save_instance(&updated)?;
                    data.instances.insert(id, updated);
                    changes.push(Change::Instance(id));
                }
                Ok(InstanceSummary::new(&data.instances[&id], false))
            },
        )
    }

    /// A percent the player set in the game's "Controls" window on a phone
    /// (stage 6), after the game: the installation's own, unless it is the one the game
    /// started at; one equal to the shared value stays shared.
    pub fn keep_phone_resolution_from_game(&self, id: InstanceId, chosen: u8) {
        use crate::phone_resolution::{PhoneResolution, for_launch, valid_percent};
        if !valid_percent(u64::from(chosen)) {
            return;
        }
        let shared_value = self.settings().default_phone_resolution;
        let physical_mib = self.physical_mib();
        let _ = self.update_instance(id, |i| {
            if for_launch(i.phone_resolution, physical_mib) == chosen {
                return;
            }
            i.phone_resolution = PhoneResolution::Percent(chosen);
            if let Some(shared) = i.shared.as_mut() {
                shared.phone_resolution = i.phone_resolution == shared_value;
            }
        });
    }

    /// "Make shared": every installation with its own value of `setting`
    /// takes the shared one. A busy installation (installing or playing) is left
    /// as it is and counted.
    pub fn make_instances_shared(
        &self,
        request: MutationRequest<MakeSharedPayload>,
    ) -> LauncherResult<MakeSharedResult> {
        let memory = self.memory.clone();
        let activity = self.activity.clone();
        let result = self.mutate(
            "make_instances_shared",
            request,
            |data, store, payload, changes| {
                let mut out = MakeSharedResult {
                    changed: 0,
                    busy: 0,
                };
                let ids: Vec<InstanceId> = data
                    .instances
                    .values()
                    .filter(|i| shared::is_own(i, payload.setting))
                    .map(|i| i.id)
                    .collect();
                for id in ids {
                    if activity.ensure_instance_idle(id).is_err() {
                        out.busy += 1;
                        continue;
                    }
                    let mut updated = data.instances[&id].clone();
                    if shared::make_shared(
                        &mut updated,
                        payload.setting,
                        &data.settings,
                        memory.as_ref().ok(),
                    ) {
                        store.save_instance(&updated)?;
                        data.instances.insert(id, updated);
                        changes.push(Change::Instance(id));
                        out.changed += 1;
                    }
                }
                Ok(out)
            },
        );
        match &result {
            Ok(r) => self.console.info(format!(
                "Shared settings: {} installation(s) follow them again, {} busy",
                r.changed, r.busy
            )),
            Err(e) => self
                .console
                .warn(format!("Making a setting shared failed: {}", e.message)),
        }
        result
    }

    /// Saves the notes of an installation. Allowed while it is busy: notes do
    /// not affect installing or playing.
    /// "Stop the broken thing" (variant C): the installation's guard on or off, or
    /// what it stopped put away. Turning it off puts that away too.
    pub fn set_instance_guard(
        &self,
        request: MutationRequest<SetInstanceGuardPayload>,
    ) -> LauncherResult<InstanceSummary> {
        let busy = self.activity.clone();
        self.mutate(
            "set_instance_guard",
            request,
            |data, store, payload, changes| {
                let id = payload.instance_id;
                let current = data
                    .instances
                    .get(&id)
                    .ok_or_else(LauncherError::instance_not_found)?;
                let mut updated = current.clone();
                if let Some(on) = payload.on {
                    updated.guard = on;
                }
                if payload.seen || !updated.guard {
                    updated.guarded = None;
                }
                if updated != *current {
                    store.save_instance(&updated)?;
                    data.instances.insert(id, updated);
                    changes.push(Change::Instance(id));
                }
                let busy = busy.ensure_instance_idle(id).is_err();
                Ok(InstanceSummary::new(&data.instances[&id], busy))
            },
        )
    }

    pub fn set_instance_notes(
        &self,
        request: MutationRequest<SetInstanceNotesPayload>,
    ) -> LauncherResult<InstanceSummary> {
        let busy = self.activity.clone();
        let result = self.mutate(
            "set_instance_notes",
            request,
            |data, store, payload, changes| {
                let id = payload.instance_id;
                let current = data
                    .instances
                    .get(&id)
                    .ok_or_else(LauncherError::instance_not_found)?;
                let notes = validation::validate_notes(&payload.notes)?;
                if notes != current.notes {
                    let mut updated = current.clone();
                    updated.notes = notes;
                    store.save_instance(&updated)?;
                    data.instances.insert(id, updated);
                    changes.push(Change::Instance(id));
                }
                let busy = busy.ensure_instance_idle(id).is_err();
                Ok(InstanceSummary::new(&data.instances[&id], busy))
            },
        );
        if let Err(e) = &result {
            self.console
                .warn(format!("Saving installation notes failed: {}", e.message));
        }
        result
    }

    /// Sets the picture an installation shows. Allowed while it is
    /// busy: the picture does not affect installing or playing.
    pub fn set_instance_icon(
        &self,
        request: MutationRequest<SetInstanceIconPayload>,
    ) -> LauncherResult<InstanceSummary> {
        let busy = self.activity.clone();
        let result = self.mutate(
            "set_instance_icon",
            request,
            |data, store, payload, changes| {
                let id = payload.instance_id;
                let current = data
                    .instances
                    .get(&id)
                    .ok_or_else(LauncherError::instance_not_found)?;
                let root = store.root();
                let icon = match payload.icon {
                    IconChoice::Auto => None,
                    IconChoice::Art { key, ground } => Some(InstanceIcon::Art {
                        key: crate::icons::validate_key(&key)?,
                        ground: crate::icons::validate_ground(&ground)?,
                    }),
                    IconChoice::Picture { png } => {
                        let (png, sha256) = crate::icons::clean_picture(&png)?;
                        crate::icons::save_picture(root, id, &png)?;
                        Some(InstanceIcon::Picture { sha256 })
                    }
                };
                if !matches!(icon, Some(InstanceIcon::Picture { .. })) {
                    crate::icons::remove_picture(root, id);
                }
                if icon != current.icon {
                    let mut updated = current.clone();
                    updated.icon = icon;
                    store.save_instance(&updated)?;
                    data.instances.insert(id, updated);
                }
                // A new picture of the same hash is still a change for the page.
                changes.push(Change::Instance(id));
                let busy = busy.ensure_instance_idle(id).is_err();
                Ok(InstanceSummary::new(&data.instances[&id], busy))
            },
        );
        if let Err(e) = &result {
            self.console.warn(format!(
                "Saving the installation's picture failed: {}",
                e.message
            ));
        }
        result
    }

    /// Puts an installation in a group and gives it labels. Allowed
    /// while it is busy: neither affects installing or playing. A group
    /// spelled as another installation's in another case joins that one.
    pub fn set_instance_shelf(
        &self,
        request: MutationRequest<SetInstanceShelfPayload>,
    ) -> LauncherResult<InstanceSummary> {
        let busy = self.activity.clone();
        let result = self.mutate(
            "set_instance_shelf",
            request,
            |data, store, payload, changes| {
                let id = payload.instance_id;
                let current = data
                    .instances
                    .get(&id)
                    .ok_or_else(LauncherError::instance_not_found)?;
                let group = crate::shelf::validate_group(&payload.group)?;
                let group = crate::shelf::spelled(
                    group,
                    data.instances
                        .values()
                        .filter(|i| i.id != id)
                        .map(|i| i.group.as_str()),
                );
                let labels = crate::shelf::validate_instance_labels(
                    &data.settings.instance_labels,
                    &payload.labels,
                )?;
                if group != current.group || labels != current.labels {
                    let mut updated = current.clone();
                    updated.group = group;
                    updated.labels = labels;
                    store.save_instance(&updated)?;
                    data.instances.insert(id, updated);
                    changes.push(Change::Instance(id));
                }
                let busy = busy.ensure_instance_idle(id).is_err();
                Ok(InstanceSummary::new(&data.instances[&id], busy))
            },
        );
        if let Err(e) = &result {
            // The message is the core's own words; the names stay out.
            self.console.warn(format!(
                "Saving the installation's group and labels failed: {}",
                e.message
            ));
        }
        result
    }

    /// Replaces the player's labels. A label left out is taken off
    /// every installation that carried it.
    pub fn set_instance_labels(
        &self,
        request: MutationRequest<SetInstanceLabelsPayload>,
    ) -> LauncherResult<SettingsView> {
        let result = self.mutate(
            "set_instance_labels",
            request,
            |data, store, payload, changes| {
                if !data.settings_writable {
                    return Err(LauncherError::new(
                        ErrorCode::UnsupportedSchema,
                        "Settings are read-only because they were written by a newer launcher \
                     version or could not be read.",
                    ));
                }
                let labels =
                    crate::shelf::validate_labels(&data.settings.instance_labels, payload.labels)?;
                let ids: Vec<&str> = labels.iter().map(|l| l.id.as_str()).collect();
                let carried: Vec<InstanceId> = data
                    .instances
                    .values()
                    .filter(|i| i.labels.iter().any(|l| !ids.contains(&l.as_str())))
                    .map(|i| i.id)
                    .collect();
                for id in carried {
                    let mut updated = data.instances[&id].clone();
                    updated.labels.retain(|l| ids.contains(&l.as_str()));
                    store.save_instance(&updated)?;
                    data.instances.insert(id, updated);
                    changes.push(Change::Instance(id));
                }
                if labels != data.settings.instance_labels {
                    let mut settings = data.settings.clone();
                    settings.instance_labels = labels;
                    store.save_settings(&settings)?;
                    data.settings = settings;
                    changes.push(Change::Settings);
                }
                Ok(SettingsView::new(&data.settings, data.settings_writable))
            },
        );
        if let Err(e) = &result {
            self.console
                .warn(format!("Saving the labels failed: {}", e.message));
        }
        result
    }

    /// Folds or opens a group in the list of installations.
    pub fn set_group_collapsed(
        &self,
        request: MutationRequest<SetGroupCollapsedPayload>,
    ) -> LauncherResult<SettingsView> {
        self.mutate(
            "set_group_collapsed",
            request,
            |data, store, payload, changes| {
                let mut collapsed = crate::shelf::toggle_collapsed(
                    &data.settings.collapsed_groups,
                    &payload.group,
                    payload.collapsed,
                )?;
                // Groups no installation is in any more are forgotten.
                collapsed.retain(|g| {
                    g.is_empty()
                        || data
                            .instances
                            .values()
                            .any(|i| crate::shelf::same(&i.group, g))
                });
                if collapsed != data.settings.collapsed_groups {
                    let mut settings = data.settings.clone();
                    settings.collapsed_groups = collapsed;
                    // Read-only settings still fold for this run.
                    if data.settings_writable {
                        store.save_settings(&settings)?;
                    }
                    data.settings = settings;
                    changes.push(Change::Settings);
                }
                Ok(SettingsView::new(&data.settings, data.settings_writable))
            },
        )
    }

    /// Puts an installation made by an import in the group its launcher had
    /// it in, when it has none yet.
    pub fn place_imported(&self, id: InstanceId, group: &str) {
        let group = crate::shelf::lenient_group(group);
        if group.is_empty() {
            return;
        }
        let saved = self.change(|data, store, changes| {
            let current = data
                .instances
                .get(&id)
                .ok_or_else(LauncherError::instance_not_found)?;
            if !current.group.is_empty() {
                return Ok(());
            }
            let mut updated = current.clone();
            updated.group = crate::shelf::spelled(
                group,
                data.instances
                    .values()
                    .filter(|i| i.id != id)
                    .map(|i| i.group.as_str()),
            );
            store.save_instance(&updated)?;
            data.instances.insert(id, updated);
            changes.push(Change::Instance(id));
            Ok(())
        });
        if let Err(e) = saved {
            self.console.warn(format!(
                "Putting the imported installation in its group failed: {}",
                e.message
            ));
        }
    }

    /// What the page needs beside the snapshot to draw installations'
    /// pictures: a modpack's catalog icon and an installation's own picture.
    /// Files are read outside the lock.
    pub fn instance_icon_extras(&self) -> Vec<InstanceIconExtras> {
        let Some(root) = self.data_root() else {
            return Vec::new();
        };
        let wanted: Vec<(InstanceId, bool)> = {
            let guard = self.lock();
            guard
                .data
                .instances
                .values()
                .map(|i| (i.id, matches!(i.icon, Some(InstanceIcon::Picture { .. }))))
                .collect()
        };
        wanted
            .into_iter()
            .filter_map(|(id, own)| {
                let (pack, pack_project) = crate::icons::pack(&root, id);
                let picture = own.then(|| crate::icons::picture(&root, id)).flatten();
                (pack.is_some() || pack_project.is_some() || picture.is_some()).then_some(
                    InstanceIconExtras {
                        instance_id: id,
                        pack,
                        pack_project,
                        picture,
                    },
                )
            })
            .collect()
    }

    /// Renames an installation. Allowed while it is busy: the name does not
    /// affect installing or playing.
    pub fn rename_instance(
        &self,
        request: MutationRequest<RenameInstancePayload>,
    ) -> LauncherResult<InstanceSummary> {
        let busy = self.activity.clone();
        self.mutate(
            "rename_instance",
            request,
            |data, store, payload, changes| {
                let id = payload.instance_id;
                let current = data
                    .instances
                    .get(&id)
                    .ok_or_else(LauncherError::instance_not_found)?;
                let name = validation::validate_display_name(&payload.display_name)?;
                if name != current.display_name {
                    let mut updated = current.clone();
                    updated.display_name = name;
                    store.save_instance(&updated)?;
                    data.instances.insert(id, updated);
                    changes.push(Change::Instance(id));
                }
                let busy = busy.ensure_instance_idle(id).is_err();
                Ok(InstanceSummary::new(&data.instances[&id], busy))
            },
        )
    }

    /// The Java version an installed version was built for and the computer's
    /// architecture, from its install lock.
    pub fn required_java(
        &self,
        id: InstanceId,
    ) -> LauncherResult<(u16, crate::storage::paths::TargetArch)> {
        self.require_instance(id)?;
        let root = self.require_data_root()?;
        match crate::storage::reconcile::read_lock(&root.install_lock(id)) {
            Ok(crate::storage::reconcile::LockState::Complete(lock)) => {
                Ok((lock.java_major, lock.arch))
            }
            _ => Err(LauncherError::invalid_input(
                "Install this version first, then choose your own Java.",
            )),
        }
    }

    /// Switches an installation to another version of its mod loader.
    /// The installation then needs an install, which resolves the new loader;
    /// game files, mods and worlds stay.
    pub fn set_instance_loader(
        &self,
        request: MutationRequest<SetInstanceLoaderPayload>,
    ) -> LauncherResult<InstanceSummary> {
        let activity = self.activity.clone();
        let mut previous = None;
        let result = self.mutate(
            "set_instance_loader",
            request,
            |data, store, payload, changes| {
                let id = payload.instance_id;
                let current = data
                    .instances
                    .get(&id)
                    .ok_or_else(LauncherError::instance_not_found)?;
                let Some(loader) = &current.loader else {
                    return Err(LauncherError::invalid_input(
                        "This installation has no mod loader.",
                    ));
                };
                let kind = payload.kind.unwrap_or(loader.kind);
                if kind != loader.kind {
                    loader_switch(&current.version_id, loader.kind, kind)?;
                }
                let choice = crate::loader::LoaderChoice {
                    kind,
                    version: payload.version.clone(),
                };
                choice.validate()?;
                if choice != *loader {
                    activity.ensure_instance_idle(id)?;
                    previous = Some(format!("{} {}", loader.kind.name(), loader.version));
                    let mut updated = current.clone();
                    // LiteLoader goes next to Forge only.
                    if kind != crate::loader::LoaderKind::Forge {
                        updated.liteloader = None;
                    }
                    updated.loader = Some(choice);
                    updated.health = InstallationHealth::NotInstalled;
                    store.save_instance(&updated)?;
                    data.instances.insert(id, updated);
                    changes.push(Change::Instance(id));
                }
                Ok(InstanceSummary::new(&data.instances[&id], false))
            },
        );
        if let (Ok(i), Some(previous)) = (&result, previous)
            && let Some(loader) = &i.loader
        {
            self.console.info(format!(
                "Mod loader of \"{}\": {previous} -> {} {}; install to apply",
                i.display_name,
                loader.kind.name(),
                loader.version
            ));
        }
        result
    }

    /// Saves which Java an installation runs and its extra JVM options.
    /// `check` is the probe of a custom Java, made by the caller outside the lock.
    pub fn set_instance_java(
        &self,
        request: MutationRequest<SetInstanceJavaPayload>,
        check: Option<crate::runtime::custom::JavaCheck>,
    ) -> LauncherResult<InstanceSummary> {
        let activity = self.activity.clone();
        let result = self.mutate(
            "set_instance_java",
            request,
            |data, store, payload, changes| {
                let id = payload.instance_id;
                let current = data.instances.get(&id).ok_or_else(LauncherError::instance_not_found)?;
                activity.ensure_instance_idle(id)?;
                crate::runtime::custom::parse_jvm_arguments(&payload.jvm_arguments)?;
                // Under the parental control the player's own JVM options and
                // Java are the parent's: they could start the game without its limits.
                let new_java = match &payload.java {
                    JavaChoice::Custom { path } => {
                        current.custom_java.as_ref().map(|c| &c.path) != Some(path)
                    }
                    JavaChoice::Managed { .. } => false,
                };
                let changes_own =
                    current.jvm_arguments != payload.jvm_arguments.trim() || new_java;
                if changes_own && !crate::parental::shared().unlocked() {
                    return Err(LauncherError::invalid_input("You need the parent's PIN to change this."));
                }
                let mut updated = current.clone();
                updated.jvm_arguments = payload.jvm_arguments.trim().to_owned();
                match &payload.java {
                    JavaChoice::Managed { provider } => {
                        let installed = current.java.as_ref().map(|j| j.provider);
                        // A phone's Javas have no source to choose.
                        let phone = current.java.as_ref().is_some_and(|j| j.phone);
                        updated.custom_java = None;
                        updated.java_provider =
                            (!phone && installed != Some(*provider)).then_some(*provider);
                    }
                    JavaChoice::Custom { path } => {
                        let check = check
                            .as_ref()
                            .filter(|c| c.path == *path)
                            .ok_or_else(|| LauncherError::internal("There’s no Java check result."))?;
                        if !check.issues.is_empty() && !payload.accept_issues {
                            return Err(LauncherError::new(
                                ErrorCode::RuntimeMismatch,
                                "This Java might not run this game. Confirm your choice to use it anyway.",
                            ));
                        }
                        updated.custom_java = Some(crate::storage::models::CustomJava {
                            path: path.clone(),
                            java_version: check.java_version.clone(),
                            major: check.major,
                            accepted: check.issues.clone(),
                        });
                    }
                }
                if updated != *current {
                    store.save_instance(&updated)?;
                    data.instances.insert(id, updated);
                    changes.push(Change::Instance(id));
                }
                Ok(InstanceSummary::new(&data.instances[&id], false))
            },
        );
        if let Ok(i) = &result {
            crate::parental::shared().saved_java(
                &i.id.to_string(),
                &i.jvm_arguments,
                i.custom_java.as_ref().map(|c| c.path.as_path()),
            );
        }
        match &result {
            Ok(i) => self.console.info(format!(
                "Java of \"{}\": {}{}",
                i.display_name,
                match (&i.custom_java, i.java_provider) {
                    (Some(custom), _) =>
                        format!("{} (Java {})", custom.path.display(), custom.java_version),
                    (None, Some(provider)) =>
                        format!("{} after the next repair", provider.as_str()),
                    (None, None) => "the private runtime".to_owned(),
                },
                if i.jvm_arguments.is_empty() {
                    String::new()
                } else {
                    format!("; JVM options: {}", i.jvm_arguments)
                }
            )),
            Err(e) => self.console.warn(format!(
                "Changing the Java of an installation failed: {}",
                e.message
            )),
        }
        result
    }

    /// Runs an installation on the launcher's own Java again: of `major` when
    /// its mods need a newer one than the version asks for, else the
    /// version's own. The next repair puts that Java in (the crash fix).
    pub fn use_launcher_java(
        &self,
        request: MutationRequest<crate::state::dto::UseLauncherJavaPayload>,
    ) -> LauncherResult<InstanceSummary> {
        let declared = match request.payload.major {
            Some(_) => Some(self.required_java(request.payload.instance_id)?.0),
            None => None,
        };
        let activity = self.activity.clone();
        let result = self.mutate(
            "use_launcher_java",
            request,
            |data, store, payload, changes| {
                let id = payload.instance_id;
                let current = data
                    .instances
                    .get(&id)
                    .ok_or_else(LauncherError::instance_not_found)?;
                activity.ensure_instance_idle(id)?;
                let major = match (payload.major, declared) {
                    // Not newer than the version's own: the version's own.
                    (Some(major), Some(declared))
                        if major > crate::install::plan::runtime_major(declared) =>
                    {
                        // A phone has its own four: "Java on the phone".
                        let majors: &[u16] = if cfg!(target_os = "android") {
                            &crate::runtime::app::MAJORS
                        } else {
                            &crate::runtime::MOD_JAVA_MAJORS
                        };
                        if !majors.contains(&major) {
                            return Err(LauncherError::invalid_input(
                                "The launcher doesn’t have this Java.",
                            ));
                        }
                        Some(major)
                    }
                    _ => None,
                };
                let mut updated = current.clone();
                updated.custom_java = None;
                updated.java_major = major;
                if updated != *current {
                    store.save_instance(&updated)?;
                    data.instances.insert(id, updated);
                    changes.push(Change::Instance(id));
                }
                Ok(InstanceSummary::new(&data.instances[&id], false))
            },
        );
        match &result {
            Ok(i) => self.console.info(format!(
                "Java of \"{}\": the launcher's own{} after the next repair",
                i.display_name,
                i.java_major
                    .map(|m| format!(" Java {m}"))
                    .unwrap_or_default()
            )),
            Err(e) => self.console.warn(format!(
                "Changing the Java of an installation failed: {}",
                e.message
            )),
        }
        result
    }

    /// Adds a named no-token profile for the demo; the first one becomes
    /// the default when no default is set.
    pub fn add_notoken_profile(
        &self,
        request: MutationRequest<AddNoTokenProfilePayload>,
    ) -> LauncherResult<NoTokenProfileView> {
        let result = self.mutate(
            "add_notoken_profile",
            request,
            |data, store, payload, changes| {
                let profile = crate::launch::notoken::NoTokenProfile::new(payload.name.trim())?;
                if data
                    .accounts
                    .notoken_profiles
                    .iter()
                    .any(|p| p.name.eq_ignore_ascii_case(profile.name()))
                {
                    return Err(LauncherError::invalid_input(
                        "A profile with this name already exists.",
                    ));
                }
                let mut accounts = data.accounts.clone();
                let id = Uuid::new_v4().to_string();
                accounts.notoken_profiles.push(NoTokenRecord {
                    id: id.clone(),
                    name: profile.name().to_owned(),
                });
                accounts
                    .default_profile
                    .get_or_insert(ProfileRef::NoToken { id: id.clone() });
                store.save_accounts(&accounts)?;
                data.accounts = accounts;
                changes.push(Change::Account);
                Ok(NoTokenProfileView {
                    id,
                    name: profile.name().to_owned(),
                })
            },
        );
        match &result {
            Ok(p) => self
                .console
                .info(format!("No-token profile added: {}", p.name)),
            Err(e) => self
                .console
                .warn(format!("Adding a no-token profile failed: {}", e.message)),
        }
        result
    }

    /// Removes a no-token profile; installations that named it use the default.
    pub fn remove_notoken_profile(
        &self,
        request: MutationRequest<ProfileIdPayload>,
    ) -> LauncherResult<()> {
        let result = self.mutate(
            "remove_notoken_profile",
            request,
            |data, store, payload, changes| {
                let profile = ProfileRef::NoToken {
                    id: payload.profile_id,
                };
                if !data.accounts.contains(&profile) {
                    return Err(profile_not_found());
                }
                let mut accounts = data.accounts.clone();
                accounts.remove(&profile);
                store.save_accounts(&accounts)?;
                data.accounts = accounts;
                changes.push(Change::Account);
                Ok(())
            },
        );
        self.log_profile_change("Removing a no-token profile", &result);
        result
    }

    /// Chooses who plays installations that name no profile; `None` leaves it to
    /// the built-in player (offline by default, owner 2026-11-09).
    pub fn set_default_profile(
        &self,
        request: MutationRequest<SetDefaultProfilePayload>,
    ) -> LauncherResult<()> {
        let result = self.mutate(
            "set_default_profile",
            request,
            |data, store, payload, changes| {
                if let Some(profile) = &payload.profile
                    && !known_profile(data, profile)
                {
                    return Err(profile_not_found());
                }
                if data.accounts.default_profile != payload.profile {
                    let mut accounts = data.accounts.clone();
                    accounts.default_profile = payload.profile;
                    store.save_accounts(&accounts)?;
                    data.accounts = accounts;
                    changes.push(Change::Account);
                }
                Ok(())
            },
        );
        self.log_profile_change("Choosing the default profile", &result);
        result
    }

    /// Chooses who plays one installation; `None` uses the default profile.
    /// Allowed while the installation is busy: it applies to the next launch.
    pub fn set_instance_profile(
        &self,
        request: MutationRequest<SetInstanceProfilePayload>,
    ) -> LauncherResult<InstanceSummary> {
        let busy = self.activity.clone();
        let result = self.mutate(
            "set_instance_profile",
            request,
            |data, store, payload, changes| {
                let id = payload.instance_id;
                let current = data
                    .instances
                    .get(&id)
                    .ok_or_else(LauncherError::instance_not_found)?;
                if let Some(profile) = &payload.profile
                    && !known_profile(data, profile)
                {
                    return Err(profile_not_found());
                }
                if current.profile != payload.profile {
                    let mut updated = current.clone();
                    updated.profile = payload.profile;
                    store.save_instance(&updated)?;
                    data.instances.insert(id, updated);
                    changes.push(Change::Instance(id));
                }
                let busy = busy.ensure_instance_idle(id).is_err();
                Ok(InstanceSummary::new(&data.instances[&id], busy))
            },
        );
        if let Err(e) = &result {
            self.console
                .warn(format!("Choosing who plays failed: {}", e.message));
        }
        result
    }

    /// Who plays `instance`: its own profile if it still exists, else the
    /// default, else nobody (the built-in player, offline by default).
    pub fn profile_for(&self, instance: InstanceId) -> Option<ProfileRef> {
        let inner = self.lock();
        let data = &inner.data;
        data.instances
            .get(&instance)
            .and_then(|i| i.profile.clone())
            .filter(|p| known_profile(data, p))
            .or_else(|| {
                data.accounts
                    .default_profile
                    .clone()
                    .filter(|p| known_profile(data, p))
            })
    }

    /// The name of a no-token profile.
    pub fn notoken_name(&self, id: &str) -> Option<String> {
        self.lock()
            .data
            .accounts
            .notoken_profiles
            .iter()
            .find(|p| p.id == id)
            .map(|p| p.name.clone())
    }

    fn log_profile_change(&self, what: &str, result: &LauncherResult<()>) {
        if let Err(e) = result {
            self.console.warn(format!("{what} failed: {}", e.message));
        }
    }

    pub fn set_app_settings(
        &self,
        request: MutationRequest<SettingsPatch>,
    ) -> LauncherResult<SettingsView> {
        // Selecting an installation or opening a screen is not worth a journal line.
        let mut patch = serde_json::to_value(&request.payload).unwrap_or_default();
        if let Some(fields) = patch.as_object_mut() {
            fields.remove("selectedInstanceId");
            fields.remove("lastView");
        }
        let route_before = self.settings().server_route;
        let result = self.set_app_settings_inner(request);
        // Outside the state lock: a mode change announces the run state.
        if let Ok(view) = &result {
            crate::mirror::shared().set_mode(view.download_source);
            crate::public_mirror::shared().set_enabled(view.public_mirrors);
            crate::update::use_route_pick(&view.server_route);
            if view.server_route != route_before {
                crate::update::route_picked(self, &view.server_route);
            }
        }
        let changed = patch.as_object().is_some_and(|f| !f.is_empty());
        match &result {
            Ok(_) if changed => self.console.info(format!("Settings: {patch}")),
            Ok(_) => {}
            Err(e) => self
                .console
                .warn(format!("Changing settings failed: {}", e.message)),
        }
        result
    }

    fn set_app_settings_inner(
        &self,
        request: MutationRequest<SettingsPatch>,
    ) -> LauncherResult<SettingsView> {
        let memory = self.memory.clone();
        self.mutate(
            "set_app_settings",
            request,
            |data, store, patch, changes| {
                if !data.settings_writable {
                    return Err(LauncherError::new(
                        ErrorCode::UnsupportedSchema,
                        "Settings are read-only because they were written by a newer launcher \
                     version or could not be read.",
                    ));
                }
                let mut settings = data.settings.clone();
                if let Some(theme) = patch.theme {
                    settings.theme = theme;
                }
                if let Some(mode) = patch.during_game_mode {
                    settings.during_game_mode = mode;
                }
                if let Some(id) = patch.selected_instance_id {
                    if !data.instances.contains_key(&id) {
                        return Err(LauncherError::instance_not_found());
                    }
                    settings.selected_instance_id = Some(id);
                }
                // 0 goes back to the recommendation for each installation.
                match patch.default_max_heap_mib {
                    Some(0) => settings.default_max_heap_mib = None,
                    Some(mib) => {
                        settings.default_max_heap_mib = Some(memory.clone()?.validate_heap(mib)?);
                    }
                    None => {}
                }
                if let Some(resolution) = patch.default_resolution {
                    settings.default_resolution = validation::validate_resolution(resolution)?;
                }
                if let Some(fullscreen) = patch.default_fullscreen {
                    settings.default_fullscreen = fullscreen;
                }
                if let Some(open) = patch.default_open_console {
                    settings.default_open_console = open;
                }
                if let Some(on) = patch.default_compat.filter(|_| crate::compat::OFFERED) {
                    settings.default_compat = on;
                }
                if let Some(resolution) = patch.default_phone_resolution {
                    settings.default_phone_resolution = resolution;
                }
                if let Some(on) = patch.backup_after_play {
                    settings.backup_after_play = on;
                }
                if let Some(keep) = patch.backup_keep {
                    settings.backup_keep = crate::backup::validate_keep(keep)?;
                }
                if let Some(on) = patch.metered {
                    settings.metered = on;
                }
                if let Some(mib) = patch.metered_warn_mib {
                    settings.metered_warn_mib = crate::traffic::validate_warn(mib)?;
                }
                if let Some(mib) = patch.monthly_limit_mib {
                    settings.monthly_limit_mib = crate::traffic::validate_limit(mib)?;
                }
                if let Some(on) = patch.stats {
                    settings.stats = on;
                }
                if let Some(seen) = patch.stats_notice_seen {
                    settings.stats_notice_seen = seen;
                    settings.stats_notice_read = if seen { crate::stats::STATS_NOTICE } else { 0 };
                }
                if let Some(on) = patch.chat_sound {
                    settings.chat_sound = on;
                }
                if let Some(on) = patch.discord_presence {
                    settings.discord_presence = on;
                }
                if let Some(on) = patch.discord_build_name {
                    settings.discord_build_name = on;
                }
                if let Some(on) = patch.discord_server {
                    settings.discord_server = on;
                }
                if let Some(on) = patch.discord_advancement {
                    settings.discord_advancement = on;
                }
                if let Some(on) = patch.skip_accessibility_screen {
                    settings.skip_accessibility_screen = on;
                }
                if let Some(choice) = &patch.game_settings {
                    settings.game_settings.apply(choice);
                }
                if let Some(on) = patch.chat_notifications {
                    settings.chat_notifications = on;
                }
                if let Some(on) = patch.friends_share_server {
                    settings.friends_share_server = on;
                }
                if let Some(on) = patch.wake_notifications {
                    settings.wake_notifications = on;
                }
                if let Some(on) = patch.launcher_account_offline {
                    settings.launcher_account_offline = on;
                }
                if let Some(on) = patch.notoken_offline {
                    settings.notoken_offline = on;
                }
                if let Some(on) = patch.worlds_relay_only {
                    settings.worlds_relay_only = on;
                }
                if let Some(source) = patch.download_source {
                    settings.download_source = source;
                }
                if let Some(on) = patch.public_mirrors {
                    settings.public_mirrors = on;
                }
                if let Some(route) = patch.server_route {
                    let pick = crate::routes::Pick::parse(&route).ok_or_else(|| {
                        LauncherError::invalid_input(
                            "This is not a valid route to the launcher's servers.",
                        )
                    })?;
                    settings.server_route = pick.name().to_owned();
                }
                if let Some(mode) = patch.update_mode {
                    settings.update_mode = mode;
                }
                if let Some(channel) = patch.update_channel {
                    settings.update_channel = channel;
                }
                if patch.new_install_id == Some(true) {
                    settings.install_id = Some(uuid::Uuid::new_v4().to_string());
                }
                if let Some(provider) = patch.java_provider {
                    settings.java_provider = provider;
                }
                if let Some(close) = patch.close_window {
                    settings.close_window = crate::storage::models::CloseWindow::parse(&close)
                        .ok_or_else(|| {
                            LauncherError::invalid_input("You can’t do this by closing the window.")
                        })?;
                }
                if let Some(ask) = patch.ask_when_hosting {
                    settings.ask_when_hosting = ask;
                }
                if let Some(on) = patch.start_with_system {
                    settings.start_with_system = on;
                }
                if let Some(view) = patch.start_view {
                    settings.start_view = StartView::parse(&view).ok_or_else(|| {
                        LauncherError::invalid_input(
                            "This screen can’t open when the launcher starts.",
                        )
                    })?;
                }
                if let Some(view) = patch.last_view {
                    settings.last_view = StartView::parse_remembered(&view).ok_or_else(|| {
                        LauncherError::invalid_input(
                            "This screen can’t be saved as the last one opened.",
                        )
                    })?;
                }
                if let Some(feed) = patch.feed {
                    apply_feed_patch(&mut settings.feed, feed)?;
                }
                if let Some(appearance) = patch.appearance {
                    crate::appearance::apply_patch(&mut settings.appearance, appearance)?;
                }
                if let Some(onboarding) = patch.onboarding {
                    apply_onboarding_patch(&mut settings.onboarding, onboarding);
                }
                if let Some(voice) = patch.voice {
                    apply_voice_patch(&mut settings.voice, voice)?;
                }
                if let Some(tag) = patch.language {
                    settings.language =
                        crate::storage::models::Language::parse(&tag).ok_or_else(|| {
                            LauncherError::invalid_input("This is not a valid language code.")
                        })?;
                }
                let channel_changed = patch
                    .update_channel
                    .filter(|c| *c != data.settings.update_channel);
                if settings != data.settings {
                    store.save_settings(&settings)?;
                    data.settings = settings;
                    changes.push(Change::Settings);
                    follow_shared(data, store, memory.as_ref().ok(), changes);
                    if let (Some(channel), Some(key)) =
                        (channel_changed, crate::update::public_key())
                    {
                        crate::skins_mod::list::load_kept(store.root(), key, channel);
                    }
                }
                Ok(SettingsView::new(&data.settings, data.settings_writable))
            },
        )
    }
}

/// Applies a change of the first start. Steps and hints only add up.
fn apply_onboarding_patch(
    onboarding: &mut crate::storage::models::Onboarding,
    patch: dto::OnboardingPatch,
) {
    use crate::storage::models::Onboarding;
    if let Some(done) = patch.welcome_done {
        onboarding.welcome_done = done;
    }
    if let Some(shown) = patch.checklist {
        onboarding.checklist = shown;
    }
    if let Some(task) = patch.done {
        onboarding.done = Onboarding::set_of(onboarding.done.iter().copied().chain([task]));
    }
    if let Some(screen) = patch.hint_seen {
        onboarding.hints_seen =
            Onboarding::set_of(onboarding.hints_seen.iter().copied().chain([screen]));
    }
}

/// Applies a change of the feed's settings, checked first.
fn apply_feed_patch(
    feed: &mut crate::storage::models::FeedSettings,
    patch: dto::FeedSettingsPatch,
) -> LauncherResult<()> {
    use crate::storage::models::{FeedBlock, FeedSettings, MAX_VIDEO_LANGUAGES};
    if let Some(hidden) = &patch.hidden {
        let set = FeedSettings::hidden_set(hidden.iter().copied());
        if hidden.len() > FeedBlock::ALL.len() || set.len() != hidden.len() {
            return Err(LauncherError::invalid_input(
                "Each part of the feed can only be hidden once.",
            ));
        }
    }
    if let Some(languages) = &patch.video_languages {
        let cleaned = FeedSettings::video_languages_set(languages.iter().map(String::as_str));
        if languages.len() > MAX_VIDEO_LANGUAGES || cleaned.len() != languages.len() {
            return Err(LauncherError::invalid_input(
                "Video languages must be up to 8 unique known language tags.",
            ));
        }
    }
    if let Some(on) = patch.enabled {
        feed.enabled = on;
    }
    if let Some(start_tab) = patch.start_tab {
        feed.start_tab = start_tab;
    }
    if let Some(last_tab) = patch.last_tab {
        feed.last_tab = last_tab;
    }
    if let Some(on) = patch.snapshots {
        feed.snapshots = on;
    }
    if let Some(languages) = patch.video_languages {
        feed.video_languages =
            FeedSettings::video_languages_set(languages.iter().map(String::as_str));
    }
    if let Some(on) = patch.shorts {
        feed.shorts = on;
    }
    if let Some(on) = patch.machine_translation {
        feed.machine_translation = on;
    }
    if let Some(player) = patch.player {
        feed.player = player;
    }
    if let Some(hidden) = patch.hidden {
        feed.hidden = FeedSettings::hidden_set(hidden);
    }
    if let Some(on) = patch.live_notifications {
        feed.live_notifications = on;
    }
    if let Some(on) = patch.mod_updates {
        feed.mod_updates = on;
    }
    if let Some(on) = patch.friends {
        feed.friends = on;
    }
    if let Some(on) = patch.friends_sign_in {
        feed.friends_sign_in = on;
    }
    if let Some(on) = patch.world_backups {
        feed.world_backups = on;
    }
    if let Some(on) = patch.memories {
        feed.memories = on;
    }
    if let Some(on) = patch.alerts {
        feed.alerts = on;
    }
    if let Some(on) = patch.week {
        feed.week = on;
    }
    if let Some(on) = patch.for_you_resume {
        feed.for_you_resume = on;
    }
    if let Some(on) = patch.for_you_mods {
        feed.for_you_mods = on;
    }
    if let Some(on) = patch.for_you_servers {
        feed.for_you_servers = on;
    }
    if let Some(on) = patch.for_you_channels {
        feed.for_you_channels = on;
    }
    if let Some(on) = patch.for_you_tip {
        feed.for_you_tip = on;
    }
    Ok(())
}

fn apply_voice_patch(
    voice: &mut crate::storage::models::VoiceSettings,
    patch: dto::VoiceSettingsPatch,
) -> LauncherResult<()> {
    use crate::storage::models::VoiceSettings;
    let device = |id: Option<String>| -> LauncherResult<Option<Option<String>>> {
        match id {
            None => Ok(None),
            Some(id) if id.is_empty() => Ok(Some(None)),
            Some(id)
                if id.len() <= VoiceSettings::MAX_DEVICE && !id.chars().any(char::is_control) =>
            {
                Ok(Some(Some(id)))
            }
            Some(_) => Err(LauncherError::invalid_input("This is not a sound device.")),
        }
    };
    let key = |value: Option<String>| -> LauncherResult<Option<Option<String>>> {
        match value {
            None => Ok(None),
            Some(name) if name.is_empty() => Ok(Some(None)),
            Some(name) if crate::voice::key::PushKey::parse(&name).is_some() => {
                Ok(Some(Some(name)))
            }
            Some(_) => Err(LauncherError::invalid_input(
                "This key can’t be read on this system.",
            )),
        }
    };
    let input = device(patch.input)?;
    let output = device(patch.output)?;
    let push_key = key(patch.push_key)?;
    let mute_key = key(patch.mute_key)?;
    let deafen_key = key(patch.deafen_key)?;
    if patch
        .threshold_db
        .is_some_and(|db| !VoiceSettings::THRESHOLD_DB.contains(&db))
        || [patch.input_volume, patch.output_volume]
            .into_iter()
            .flatten()
            .any(|v| !VoiceSettings::VOLUME.contains(&v))
    {
        return Err(LauncherError::invalid_input("This value is out of range."));
    }
    if let Some(input) = input {
        voice.input = input;
    }
    if let Some(output) = output {
        voice.output = output;
    }
    if let Some(activation) = patch.activation {
        voice.activation = activation;
    }
    if let Some(db) = patch.threshold_db {
        voice.threshold_db = db;
    }
    if let Some(on) = patch.noise_suppression {
        voice.noise_suppression = on;
    }
    if let Some(on) = patch.auto_gain {
        voice.auto_gain = on;
    }
    if let Some(volume) = patch.input_volume {
        voice.input_volume = volume;
    }
    if let Some(volume) = patch.output_volume {
        voice.output_volume = volume;
    }
    if let Some(on) = patch.relay_only {
        voice.relay_only = on;
    }
    if let Some(key) = push_key {
        voice.push_key = key;
    }
    if let Some(key) = mute_key {
        voice.mute_key = key;
    }
    if let Some(key) = deafen_key {
        voice.deafen_key = key;
    }
    Ok(())
}

/// Finished jobs of the content queue "Downloads" still lists.
const FINISHED_JOBS_KEPT: usize = 5;

enum Change {
    Instance(InstanceId),
    InstanceRemoved(InstanceId),
    Settings,
    Runs,
    Account,
    OperationFinished(Box<OperationResult>),
}

/// Progress fields reported by an operation; the state adds epoch, sequence,
/// revision and time.
#[derive(Debug, Clone)]
pub struct ProgressUpdate {
    pub operation_id: String,
    pub instance_id: Option<InstanceId>,
    pub kind: OperationKind,
    pub phase: InstallState,
    pub downloaded_bytes: u64,
    pub total_download_bytes: Option<u64>,
    pub verified_files: u64,
    pub total_files: Option<u64>,
    pub bytes_per_second: Option<u64>,
    pub current_files: Vec<String>,
    pub approval: Option<dto::ApprovalRequest>,
}

/// Turns a job interrupted by a crash into a visible, recoverable result.
fn record_interrupted(
    data: &mut Data,
    store: &Store,
    receipt: &crate::download::receipt::JobReceipt,
    issues: &mut Vec<StorageIssue>,
) {
    let finished_at = receipt.finished_at.unwrap_or_else(Utc::now);
    if let Some(id) = receipt.instance_id
        && let Some(instance) = data.instances.get(&id)
    {
        let mut updated = instance.clone();
        updated.last_result = Some(LastResult {
            kind: receipt.kind,
            outcome: Outcome::Interrupted,
            finished_at,
            error_code: Some(ErrorCode::OperationInterrupted),
            exit_code: None,
            advancements: None,
        });
        // An interrupted repair proves nothing about the files.
        if receipt.kind == OperationKind::Repair && updated.health == InstallationHealth::Ready {
            updated.health = InstallationHealth::NeedsVerification;
        }
        if store.save_instance(&updated).is_err() {
            issues.push(StorageIssue {
                template: None,
                params: std::collections::BTreeMap::new(),
                code: ErrorCode::StorageError,
                message: "Couldn’t save details of an interrupted operation.".into(),
                document: format!("instances/{id}/instance.json"),
            });
        }
        data.instances.insert(id, updated);
    }
    data.recent_operations.push_back(OperationResult {
        operation_id: receipt.job_id.to_string(),
        instance_id: receipt.instance_id,
        kind: receipt.kind,
        outcome: Outcome::Interrupted,
        error: Some(LauncherError::new(
            ErrorCode::OperationInterrupted,
            "The launcher stopped before this finished. Files it already checked were kept, so start it again to continue.",
        )),
        finished_at,
        downloaded_files: 0,
        network_bytes: 0,
        reused_files: 0,
        pack: None,
    });
    data.recent_operations.truncate(RECENT_OPERATIONS);
}

/// The first block of an operation or run ID, enough to tell them apart.
pub(crate) fn short(id: &str) -> &str {
    id.split('-').next().unwrap_or(id)
}

pub(crate) fn mib(bytes: u64) -> String {
    format!("{:.1} MiB", bytes as f64 / (1024.0 * 1024.0))
}

/// Downloads go quieter while a game runs, not while its launch prepares.
fn quiet_downloads(run: Option<&RunSummary>) {
    let game = run.filter(|run| run.kind == RunKind::Game && run.ended_at.is_none());
    let playing = game.is_some_and(|run| {
        matches!(
            run.state,
            RunState::Spawning | RunState::Running | RunState::Stopping
        )
    });
    let preflight = game.is_some_and(|run| run.state == RunState::Preflight);
    // Unit tests run many app states in one process; their downloads never yield.
    if !cfg!(test) {
        crate::download::quiet::shared().set_game(playing, preflight);
    }
}

fn log_run_end(console: &Console, run: &RunSummary) {
    let mut text = format!("Run {}: {}", short(&run.run_id), console::name(&run.state));
    if let Some(code) = run.exit_code {
        text.push_str(&format!(", exit code {code}"));
    }
    if let Some(ms) = run.duration_ms {
        text.push_str(&format!(", ran {:.1} s", ms as f64 / 1000.0));
    }
    if run.logging_degraded {
        text.push_str("; the output log could not be written");
    }
    let (level, text) = match &run.error {
        Some(error) => (console::Level::Error, format!("{text} — {}", error.message)),
        None => (console::Level::Info, text),
    };
    if run.kind == RunKind::Game && run.probe.is_none() {
        let ended = Said::Ended {
            state: run.state,
            ms: run.duration_ms,
        };
        console.say(level, text, ended);
    } else if level == console::Level::Error {
        console.error(text);
    } else {
        console.info(text);
    }
}

fn profile_not_found() -> LauncherError {
    LauncherError::invalid_input("This account or profile doesn’t exist anymore.")
}

/// A saved no-token profile, or a Microsoft account the auth service knows
/// (saved, or kept in memory only).
fn known_profile(data: &Data, profile: &ProfileRef) -> bool {
    match profile {
        ProfileRef::Microsoft { id } => data.auth.accounts.iter().any(|a| a.profile_id == *id),
        ProfileRef::NoToken { .. } | ProfileRef::Launcher { .. } => data.accounts.contains(profile),
    }
}

fn pending_view(accounts: &AccountsFile) -> Vec<PendingSignOut> {
    accounts
        .pending_sign_outs
        .iter()
        .map(|a| PendingSignOut {
            profile_id: a.profile_id.clone(),
            profile_name: a.profile_name.clone(),
        })
        .collect()
}

/// Offline in the full game needs a Microsoft account with play access signed
/// in here: whoever owns the game may play it offline.
///
/// Off for now, by the owner's decision: Microsoft has not approved the
/// launcher's application yet, so nobody can sign in, and test builds must
/// still reach the full game. These builds are not published. Turn it back on
/// before any public release.
pub const OFFLINE_NEEDS_OWNER: bool = false;

/// Whoever owns the game may play it offline (an account is kept only after
/// its access check passed); without the check, anyone may.
fn full_game_allowed(data: &Data) -> bool {
    offline_allowed(OFFLINE_NEEDS_OWNER, !data.accounts.accounts.is_empty())
}

fn offline_allowed(needs_owner: bool, owner_signed_in: bool) -> bool {
    !needs_owner || owner_signed_in
}

fn account_summary(data: &Data) -> AccountSummary {
    AccountSummary {
        auth: data.auth.clone(),
        notoken_profiles: data
            .accounts
            .notoken_profiles
            .iter()
            .map(|p| NoTokenProfileView {
                id: p.id.clone(),
                name: p.name.clone(),
            })
            .collect(),
        default_profile: data
            .accounts
            .default_profile
            .clone()
            .filter(|p| known_profile(data, p)),
        launcher_account: crate::launcher_account::LauncherAccountView::new(
            data.accounts.launcher_account.as_ref(),
            &data.launcher_account,
        ),
        full_game_allowed: full_game_allowed(data),
    }
}

/// Mod files in a `mods` folder: `.jar` files, enabled or not.
fn mod_count(dir: &std::path::Path) -> u32 {
    files_in(dir, |name| {
        name.ends_with(".jar") || name.ends_with(".jar.disabled")
    })
}

/// Files in `dir` whose lowercase name passes `keep`.
fn files_in(dir: &std::path::Path, keep: impl Fn(&str) -> bool) -> u32 {
    std::fs::read_dir(dir).map_or(0, |entries| {
        let count = entries
            .filter_map(Result::ok)
            .filter(|e| keep(&e.file_name().to_string_lossy().to_lowercase()))
            .count();
        u32::try_from(count).unwrap_or(u32::MAX)
    })
}

/// Brings the installations' shared memory, window and fullscreen to the shared
/// settings just saved. A running game keeps what it started with. A file
/// that could not be written is settled again at the next start.
fn follow_shared(
    data: &mut Data,
    store: &Store,
    memory: Option<&MemoryPolicy>,
    changes: &mut Vec<Change>,
) {
    for (id, instance) in &mut data.instances {
        if shared::follow(instance, &data.settings, memory) {
            let _ = store.save_instance(instance);
            changes.push(Change::Instance(*id));
        }
    }
}

/// Which loaders an installation may trade for another: Forge and Cleanroom on
/// 1.12.2, the same Forge mods on either, and Forge and Forge with
/// lwjgl3ify on 1.7.10, the same Forge on Java 25.
fn loader_switch(
    game: &str,
    from: crate::loader::LoaderKind,
    to: crate::loader::LoaderKind,
) -> LauncherResult<()> {
    use crate::loader::LoaderKind::{Cleanroom, Forge, Lwjgl3ify};
    let allowed = match (from, to) {
        (Forge, Cleanroom) | (Cleanroom, Forge) => game == crate::loader::meta::CLEANROOM_GAME,
        (Forge, Lwjgl3ify) | (Lwjgl3ify, Forge) => game == crate::loader::lwjgl3ify::GAME,
        _ => false,
    };
    if allowed {
        Ok(())
    } else {
        Err(LauncherError::invalid_input(
            "Only two pairs can replace each other: Forge and Cleanroom on Minecraft 1.12.2, and Forge with or without lwjgl3ify on Minecraft 1.7.10.",
        ))
    }
}

/// The LiteLoader build that runs next to Forge on this game.
fn liteloader_with_forge(
    game: &str,
    loader: Option<&crate::loader::LoaderChoice>,
) -> LauncherResult<String> {
    if loader.map(|l| l.kind) != Some(crate::loader::LoaderKind::Forge) {
        return Err(LauncherError::invalid_input(
            "LiteLoader can only be added with Forge.",
        ));
    }
    crate::loader::liteloader::with_forge(game)
        .map(|build| build.version.clone())
        .ok_or_else(|| {
            LauncherError::invalid_input(
                "LiteLoader works with Forge on Minecraft 1.7.10 through 1.12.2.",
            )
        })
}

/// A new installation record with the current defaults, not installed yet.
fn new_instance(
    data: &Data,
    memory: &MemoryPolicy,
    id: InstanceId,
    display_name: String,
    version_id: String,
    loader: Option<crate::loader::LoaderChoice>,
    mods: u32,
) -> InstanceFile {
    // A fixed default wins; otherwise what this kind of installation needs.
    let workload = validation::Workload::of(&version_id, loader.is_some(), mods);
    let max_heap_mib = data
        .settings
        .default_max_heap_mib
        .map_or(memory.recommend(workload).mib, |mib| {
            mib.clamp(memory.min_heap_mib, memory.max_heap_mib)
        });
    InstanceFile {
        schema_version: SCHEMA_VERSION,
        id,
        display_name,
        version_id,
        manifest_sha1: None,
        created_at: Utc::now(),
        last_played_at: None,
        played_seconds: 0,
        max_heap_mib,
        memory_auto: data.settings.default_max_heap_mib.is_none(),
        resolution: validation::validate_resolution(data.settings.default_resolution)
            .unwrap_or_default(),
        health: InstallationHealth::NotInstalled,
        last_result: None,
        java: None,
        loader,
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
        // The shared compatibility mode, never on where it cannot run.
        compat: if data.settings.default_compat && crate::compat::OFFERED {
            crate::compat::Record::shared_on()
        } else {
            Default::default()
        },
        sandbox: Default::default(),
        jvm_arguments: String::new(),
        profile: None,
        game_arguments: String::new(),
        fullscreen: data.settings.default_fullscreen,
        open_console: data.settings.default_open_console,
        // The shared resolution on a phone.
        phone_resolution: data.settings.default_phone_resolution,
        frames_resolution: None,
        zink: false,
        phone_renderer: Default::default(),
        retina_off: false,
        launcher_skins: true,
        own_game_settings: false,
        world_room: None,
        server_build: None,
        icon: None,
        group: String::new(),
        labels: Vec::new(),
        shared: Some(SharedSettings::ALL),
    }
}

/// When the game open now started (Unix seconds), for parental control's count.
/// A crash search's run counts as any game.
pub fn game_start(run: Option<&RunSummary>) -> Option<i64> {
    run.filter(|r| {
        r.ended_at.is_none()
            && r.instance_id.is_some()
            && r.kind == crate::state::dto::RunKind::Game
    })
    .map(|r| r.started_at.timestamp())
}

#[cfg(test)]
pub(crate) mod tests;
