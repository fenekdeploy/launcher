//! Install and repair operations
//! doc 10 "Commit and recovery rules").
//!
//! One operation runs at a time under the global activity permit. A new install
//! resolves its plan once and freezes it in the job receipt; a retry after a
//! cancel, failure or crash reuses that plan and every file already verified.
//! Commit order is: artifacts and runtime tree → `install.lock.json` → instance
//! summary. Repair uses the locked artifact list and the pinned runtime package,
//! never fresh catalog data, and never touches the instance's game directory.

use std::collections::{BTreeSet, HashMap, VecDeque};
use std::future::Future;
use std::pin::Pin;
use std::sync::{Arc, Mutex, PoisonError};

use chrono::Utc;
use serde::Serialize;
use uuid::Uuid;

use super::lock::{self, FinalInstallPlan};
use super::plan::{self, GamePlan, LibraryLayout, RuntimeRequirement};
use super::rules::RuleContext;
use crate::catalog::source::MetadataService;
use crate::download::receipt::{self, JobReceipt};
use crate::download::transport::HttpTransport;
use crate::download::{
    CancelToken, DownloadPhase, DownloadProgress, DownloadReport, DownloadRequest, Executor,
    ExecutorConfig, ProgressSink,
};
use crate::error::{ErrorCode, LauncherError, LauncherResult};
use crate::loader::manifest::{self, Resolver};
use crate::loader::processors;
use crate::loader::{LoaderChoice, LoaderKind, meta};
use crate::net::{PublicClient, SourcePolicy};
use crate::runtime::adoptium::{Adoptium, RuntimePackage};
use crate::runtime::mojang::Mojang;
use crate::runtime::{InstalledRuntime, RuntimeInstaller};
use crate::state::dto::{InstallState, OperationResult};
use crate::state::{AppState, ProgressUpdate};
use crate::storage::document;
use crate::storage::models::{
    HashAlgorithm, InstallLock, InstallationHealth, InstalledJava, LastResult, LockedLoader,
    OperationKind, Outcome,
};
use crate::storage::paths::{InstanceId, JavaProvider, SafeName, Sha1};
use crate::storage::reconcile::{self, LockState};

pub type BoxFuture<'a, T> = Pin<Box<dyn Future<Output = T> + Send + 'a>>;

/// Where plans come from. Production uses Mojang metadata and Mojang or Adoptium
/// runtimes; tests use a local fixture server.
pub trait PlanSource: Send + Sync {
    /// Resolves a new installation: accepted descriptor and a pinned runtime from
    /// the preferred provider.
    fn resolve<'a>(
        &'a self,
        version_id: &'a str,
        loader: Option<&'a LoaderChoice>,
        java: JavaProvider,
    ) -> BoxFuture<'a, LauncherResult<(GamePlan, RuntimePackage)>>;

    /// Re-derives the plan of an installed version from its locked descriptor
    /// (and locked loader manifest), re-verifying (and if needed refetching by
    /// locked URL) the metadata sources.
    fn locked<'a>(&'a self, lock: &'a InstallLock) -> BoxFuture<'a, LauncherResult<GamePlan>>;

    /// Pins a runtime for `requirement` from the preferred provider, for an
    /// installed version whose Java the user switched.
    fn runtime<'a>(
        &'a self,
        requirement: &'a RuntimeRequirement,
        java: JavaProvider,
    ) -> BoxFuture<'a, LauncherResult<RuntimePackage>>;

    /// Resolves the dedicated server's manifest of a loader version, for a
    /// world with mods (W12).
    fn server_loader<'a>(
        &'a self,
        _choice: &'a LoaderChoice,
        _game: &'a str,
    ) -> BoxFuture<'a, LauncherResult<(manifest::LoaderManifest, Sha1)>> {
        Box::pin(async {
            Err(LauncherError::internal(
                "Servers with a mod loader aren’t available here.",
            ))
        })
    }
}

pub struct LiveSource {
    metadata: Arc<MetadataService<PublicClient>>,
    mojang: Mojang,
    adoptium: Adoptium,
    /// Mod loader hosts and Mojang's artifact hosts, for loader profiles.
    loaders: meta::CachedFetch<PublicClient>,
    artifacts: PublicClient,
    /// OptiFine's builds, kept by the mods catalog.
    optifine: crate::loader::optifine::CatalogReleases,
}

impl LiveSource {
    pub fn new(
        metadata: Arc<MetadataService<PublicClient>>,
        app_version: &str,
    ) -> LauncherResult<Self> {
        Ok(Self {
            metadata,
            mojang: Mojang::new(PublicClient::new(
                SourcePolicy::MojangMetadata,
                app_version,
            )?)?,
            adoptium: Adoptium::new(PublicClient::new(SourcePolicy::Adoptium, app_version)?)?,
            loaders: meta::CachedFetch::new(PublicClient::new(
                SourcePolicy::ModLoaders,
                app_version,
            )?),
            artifacts: PublicClient::new(SourcePolicy::MojangArtifacts, app_version)?,
            optifine: crate::loader::optifine::CatalogReleases {
                catalog: crate::mods::Client::new(app_version).map_err(|_| {
                    LauncherError::internal("Couldn’t connect to the mods catalog.")
                })?,
                files: PublicClient::new(SourcePolicy::ModsCatalog, app_version)?,
            },
        })
    }

    /// The game plan for a version, with a mod loader merged on top when chosen.
    pub async fn plan_game(
        &self,
        version_id: &str,
        loader: Option<&LoaderChoice>,
    ) -> LauncherResult<GamePlan> {
        let ctx = RuleContext::current()?;
        match loader {
            None => self.metadata.plan(version_id, &ctx).await,
            Some(choice) => {
                let (manifest, sha1) = self.loader_manifest(choice, version_id).await?;
                let base = self
                    .metadata
                    .plan_in(
                        version_id,
                        &plan::game_context(&ctx, &manifest),
                        LibraryLayout::Maven,
                    )
                    .await?;
                plan::apply_loader(base, &manifest, &sha1, &ctx)
            }
        }
    }

    /// What installing a loader's build on the game takes, its installer's steps included.
    pub async fn loader_manifest(
        &self,
        choice: &LoaderChoice,
        game: &str,
    ) -> LauncherResult<(manifest::LoaderManifest, Sha1)> {
        self.resolver().resolve(choice, game).await
    }

    pub fn metadata(&self) -> &MetadataService<PublicClient> {
        &self.metadata
    }

    /// Game versions a loader supports.
    pub async fn loader_game_versions(&self, kind: LoaderKind) -> LauncherResult<Vec<String>> {
        let games = match kind {
            LoaderKind::OptiFine => crate::loader::optifine::game_versions(&self.optifine).await,
            _ => meta::game_versions(&self.loaders, kind).await,
        }?;
        Ok(crate::loader::refused::offered_games(kind, games))
    }

    /// Versions of a loader for a game version, newest first.
    pub async fn loader_versions(
        &self,
        kind: LoaderKind,
        game: &str,
    ) -> LauncherResult<Vec<meta::LoaderVersion>> {
        let builds = match kind {
            LoaderKind::OptiFine => {
                crate::loader::optifine::loader_versions(&self.optifine, game).await
            }
            _ => meta::loader_versions(&self.loaders, kind, game).await,
        }?;
        Ok(crate::loader::refused::offered(kind, game, builds))
    }

    fn resolver(&self) -> Resolver<'_> {
        Resolver {
            loaders: self.loaders.inner(),
            mojang: &self.artifacts,
            optifine: Some(&self.optifine),
            root: self.metadata.root(),
        }
    }
}

impl PlanSource for LiveSource {
    fn resolve<'a>(
        &'a self,
        version_id: &'a str,
        loader: Option<&'a LoaderChoice>,
        java: JavaProvider,
    ) -> BoxFuture<'a, LauncherResult<(GamePlan, RuntimePackage)>> {
        Box::pin(async move {
            let game = self.plan_game(version_id, loader).await?;
            let runtime = self.runtime(&game.runtime, java).await?;
            Ok((game, runtime))
        })
    }

    fn runtime<'a>(
        &'a self,
        requirement: &'a RuntimeRequirement,
        java: JavaProvider,
    ) -> BoxFuture<'a, LauncherResult<RuntimePackage>> {
        Box::pin(async move {
            // A phone has one Java, inside the app.
            if cfg!(target_os = "android") {
                return crate::runtime::app::package(requirement);
            }
            // Temurin covers what Mojang does not publish for this computer (for
            // example Java 8 on Apple silicon); a failed request is an error.
            let mojang = match java {
                JavaProvider::Mojang => self.mojang.resolve(requirement).await?,
                JavaProvider::Temurin => None,
            };
            match mojang {
                Some(runtime) => Ok(runtime),
                None => self.adoptium.resolve(requirement).await,
            }
        })
    }

    fn server_loader<'a>(
        &'a self,
        choice: &'a LoaderChoice,
        game: &'a str,
    ) -> BoxFuture<'a, LauncherResult<(manifest::LoaderManifest, Sha1)>> {
        Box::pin(async move { self.resolver().resolve_server(choice, game).await })
    }

    fn locked<'a>(&'a self, lock: &'a InstallLock) -> BoxFuture<'a, LauncherResult<GamePlan>> {
        Box::pin(async move {
            let ctx = RuleContext::current()?;
            let layout = if lock.loader.is_some() {
                LibraryLayout::Maven
            } else {
                LibraryLayout::Shared
            };
            let plan_base = |ctx: RuleContext| async move {
                self.metadata
                    .plan_locked(
                        &lock.version_id,
                        &lock.descriptor.url,
                        &lock.descriptor.sha1,
                        &ctx,
                        layout,
                    )
                    .await
            };
            let Some(locked) = &lock.loader else {
                return plan_base(ctx).await;
            };
            // The stored manifest, or the same one resolved again.
            let manifest = match manifest::load(self.metadata.root(), &locked.manifest_sha1) {
                Some(manifest) => manifest,
                None => {
                    let (manifest, sha1) = self
                        .resolver()
                        .resolve(&locked.choice(), &lock.version_id)
                        .await?;
                    if sha1 != locked.manifest_sha1 {
                        return Err(LauncherError::new(
                            ErrorCode::RepairRequired,
                            "The mod loader's published files changed since this installation \
                             was made. Create a new installation for this loader version.",
                        ));
                    }
                    manifest
                }
            };
            let base = plan_base(plan::game_context(&ctx, &manifest)).await?;
            plan::apply_loader(base, &manifest, &locked.manifest_sha1, &ctx)
        })
    }
}

/// Reports a non-download phase transition (and optional file counter) during pre-install setup.
pub type PhaseCallback<'a> = dyn Fn(InstallState, Option<(u64, u64)>) + Send + Sync + 'a;

/// An installation being installed (not only played) or waiting in the queue.
fn busy_here(
    state: &AppState,
    queue: &[crate::state::dto::QueuedOperation],
    instance_id: InstanceId,
) -> LauncherResult<()> {
    let active_here = state
        .activity()
        .current()
        .is_some_and(|a| a.instance_id == Some(instance_id) && a.kind != OperationKind::Launch);
    if active_here || queue.iter().any(|q| q.instance_id == instance_id) {
        return Err(LauncherError::new(
            ErrorCode::InstanceBusy,
            "This installation is already being installed or waiting in the queue.",
        ));
    }
    Ok(())
}

/// An install or repair that ended because the internet went away is asked for again by
/// itself, first in line, and starts when the connection is back, as one asked
/// for offline does.
fn requeue_offline(state: &AppState, kind: OperationKind, instance_id: InstanceId) {
    let mut queue = state.queue();
    if !state.offline()
        || !matches!(kind, OperationKind::Install | OperationKind::Repair)
        || busy_here(state, &queue, instance_id).is_err()
        || state.require_instance(instance_id).is_err()
    {
        return;
    }
    queue.insert(
        0,
        crate::state::dto::QueuedOperation {
            queue_id: Uuid::new_v4().to_string(),
            instance_id,
            kind,
            queued_at: Utc::now(),
        },
    );
    state
        .console()
        .info("The internet went away: it goes on when the connection returns");
    state.set_queue(queue);
}

/// Progress and cancellation handles passed to [`StateAccess::prepare_instance`].
pub struct PrepareContext<'a> {
    pub root: &'a crate::storage::paths::DataRoot,
    pub instance_id: InstanceId,
    pub cancel: &'a CancelToken,
    pub sink: &'a dyn ProgressSink,
    pub phase: &'a PhaseCallback<'a>,
}

/// Summary returned by [`StateAccess::prepare_instance`] when a pending setup
/// (such as a modpack install or update) ran before the game installation step.
#[derive(Debug, Default)]
pub struct PreparedInstance {
    /// True when the instance already has the right Minecraft/loader lock and
    /// needs no further game install or repair.
    pub skip_game_install: bool,
    pub downloads: DownloadReport,
    pub pack: Option<crate::state::dto::PackOutcome>,
    /// Launch the installation once the operation finishes (e.g. "Update and play").
    pub launch_after: bool,
}

/// Access to the application state from background tasks.
pub trait StateAccess: Send + Sync + 'static {
    fn app_state(&self) -> &AppState;

    /// Runs any pending pre-install setup for an installation (modpack install
    /// or update, mood, import) before Minecraft and the loader are installed.
    fn prepare_instance<'a>(
        &'a self,
        _ctx: PrepareContext<'a>,
    ) -> BoxFuture<'a, LauncherResult<Option<PreparedInstance>>> {
        Box::pin(async { Ok(None) })
    }

    /// Looks whether the internet can be reached, after a request that got no answer.
    fn look_at_connection(&self) -> BoxFuture<'_, ()> {
        Box::pin(async {})
    }

    /// An install or repair recorded its result; the UI host may need to show it.
    fn operation_finished(&self) {}

    /// Starts the game after a background update/install that requested auto-launch.
    fn launch_after_install(&self, _instance_id: InstanceId) {}
}

impl StateAccess for Arc<AppState> {
    fn app_state(&self) -> &AppState {
        self
    }
}

#[derive(Debug, Clone, Serialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct OperationStarted {
    pub operation_id: String,
    /// The request waits in the queue; `operation_id` is its queue ID.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub queued: bool,
}

/// Answer to `cancel_operation`.
#[derive(Debug, Clone, Serialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct CancelAck {
    /// `cancel_requested` while running, otherwise the recorded outcome.
    pub state: String,
}

struct Active {
    operation_id: String,
    cancel: CancelToken,
    progress: Arc<Mutex<ProgressUpdate>>,
    gate: Arc<Gate>,
}

/// The user's answer to a download that waits on a metered connection.
#[derive(Default)]
struct Gate {
    answer: Mutex<Option<tokio::sync::oneshot::Sender<bool>>>,
    /// Allowed once: the rest of this operation downloads without asking again.
    granted: std::sync::atomic::AtomicBool,
}

/// Remembers accepted request IDs so a retried IPC call returns the same operation.
#[derive(Default)]
struct Requests {
    order: VecDeque<String>,
    seen: HashMap<String, (String, OperationStarted)>,
}

const REMEMBERED_REQUESTS: usize = 256;

pub struct InstallService {
    host: Arc<dyn StateAccess>,
    source: Arc<dyn PlanSource>,
    transport: HttpTransport,
    config: ExecutorConfig,
    active: Arc<Mutex<Option<Active>>>,
    requests: Mutex<Requests>,
    /// Held across every read-change-write of the queue and its request bookkeeping,
    /// so two requests at once can't both read the old queue and drop each other.
    queue_gate: Arc<Mutex<()>>,
}

fn lock_or<T>(mutex: &Mutex<T>) -> std::sync::MutexGuard<'_, T> {
    mutex.lock().unwrap_or_else(PoisonError::into_inner)
}

/// Empties the active slot only while it still holds `operation_id`: a newer operation
/// that took the slot keeps its cancel token, progress and metered-download gate.
fn clear_active(slot: &Mutex<Option<Active>>, operation_id: &str) {
    let mut active = lock_or(slot);
    if active
        .as_ref()
        .is_some_and(|entry| entry.operation_id == operation_id)
    {
        *active = None;
    }
}

impl InstallService {
    pub fn new(
        host: Arc<dyn StateAccess>,
        source: Arc<dyn PlanSource>,
        transport: HttpTransport,
        config: ExecutorConfig,
    ) -> Self {
        Self {
            host,
            source,
            transport,
            config,
            active: Arc::default(),
            requests: Mutex::default(),
            queue_gate: Arc::default(),
        }
    }

    /// Accepts an install or repair request and runs it in the background.
    pub fn start(
        &self,
        request_id: &str,
        kind: OperationKind,
        instance_id: InstanceId,
    ) -> LauncherResult<OperationStarted> {
        crate::state::ledger::validate_request_id(request_id)?;
        let fingerprint = format!("{kind:?}:{instance_id}");
        {
            let requests = lock_or(&self.requests);
            if let Some((seen, started)) = requests.seen.get(request_id) {
                return if *seen == fingerprint {
                    Ok(started.clone())
                } else {
                    Err(LauncherError::new(
                        ErrorCode::RequestIdConflict,
                        "This request ID was already used for another request.",
                    ))
                };
            }
        }
        let state = self.host.app_state();
        let instance = state.require_instance(instance_id)?;
        if instance.health == InstallationHealth::Unsupported {
            return Err(LauncherError::new(
                ErrorCode::UnsupportedSchema,
                "This installation was created by a newer launcher and is read-only here.",
            ));
        }
        let root = state.require_data_root()?;
        let job = Uuid::new_v4();
        let operation_id = job.to_string();
        let permit = state
            .activity()
            .try_acquire(kind, Some(instance_id), operation_id.clone())?;
        let cancel = CancelToken::new();
        let progress = Arc::new(Mutex::new(ProgressUpdate {
            operation_id: operation_id.clone(),
            instance_id: Some(instance_id),
            kind,
            phase: InstallState::Resolving,
            downloaded_bytes: 0,
            total_download_bytes: None,
            verified_files: 0,
            total_files: None,
            bytes_per_second: None,
            current_files: Vec::new(),
            approval: None,
        }));
        let gate = Arc::new(Gate::default());
        *lock_or(&self.active) = Some(Active {
            operation_id: operation_id.clone(),
            cancel: cancel.clone(),
            progress: Arc::clone(&progress),
            gate: Arc::clone(&gate),
        });
        state.announce_runs();
        state.publish_progress(lock_or(&progress).clone());

        let mut operation = Operation {
            host: Arc::clone(&self.host),
            source: Arc::clone(&self.source),
            executor: Executor::new(self.transport.clone(), root.clone(), self.config),
            runtime: RuntimeInstaller::new(root.clone(), self.transport.clone(), self.config),
            root,
            job,
            kind,
            instance_id,
            version_id: instance.version_id,
            loader: instance.loader,
            cancel,
            progress,
            gate,
        };
        let active = Arc::clone(&self.active);
        let own = operation_id.clone();
        let queue_gate = Arc::clone(&self.queue_gate);
        tokio::spawn(async move {
            let (outcome, report) = operation.run().await;
            // Clear this operation's entry before the permit goes: once it is
            // released the next operation may already sit in the slot, and its
            // entry must stay.
            clear_active(&active, &own);
            drop(permit);
            let launch_after = outcome.is_ok() && report.launch_after;
            let cut_off = matches!(&outcome, Err(e) if e.code == ErrorCode::NetworkError);
            operation.finish(outcome, report);
            if cut_off {
                // An install can fail before the launcher has noticed that the internet
                // is gone.
                if !operation.state().offline() {
                    operation.host.look_at_connection().await;
                }
                let _gate = lock_or(&queue_gate);
                requeue_offline(operation.state(), operation.kind, operation.instance_id);
            }
            if launch_after {
                operation.host.launch_after_install(operation.instance_id);
            }
        });

        let started = OperationStarted {
            operation_id,
            queued: false,
        };
        let mut requests = lock_or(&self.requests);
        requests.order.push_back(request_id.to_owned());
        requests
            .seen
            .insert(request_id.to_owned(), (fingerprint, started.clone()));
        while requests.order.len() > REMEMBERED_REQUESTS {
            if let Some(old) = requests.order.pop_front() {
                requests.seen.remove(&old);
            }
        }
        Ok(started)
    }

    /// Starts an install or repair now, or queues it behind the running
    /// operation or game; queued requests start in order as soon as nothing
    /// else runs ([`Self::start_queued`]).
    pub fn enqueue(
        &self,
        request_id: &str,
        kind: OperationKind,
        instance_id: InstanceId,
    ) -> LauncherResult<OperationStarted> {
        crate::state::ledger::validate_request_id(request_id)?;
        let state = self.host.app_state();
        let _gate = lock_or(&self.queue_gate);
        if let Some((_, started)) = lock_or(&self.requests).seen.get(request_id) {
            return Ok(started.clone());
        }
        let mut queue = state.queue();
        // Offline, a request waits in the queue for the connection.
        let offline = state.offline();
        if queue.is_empty() && state.activity().current().is_none() && !offline {
            return self.start(request_id, kind, instance_id);
        }
        let instance = state.require_instance(instance_id)?;
        busy_here(state, &queue, instance_id)?;
        let queued = crate::state::dto::QueuedOperation {
            queue_id: Uuid::new_v4().to_string(),
            instance_id,
            kind,
            queued_at: chrono::Utc::now(),
        };
        let started = OperationStarted {
            operation_id: queued.queue_id.clone(),
            queued: true,
        };
        queue.push(queued);
        state.console().info(format!(
            "{} of \"{}\" queued (position {}){}",
            crate::console::name(&kind),
            instance.display_name,
            queue.len(),
            if offline {
                "; it starts when the internet connection returns"
            } else {
                ""
            }
        ));
        state.set_queue(queue);
        let mut requests = lock_or(&self.requests);
        requests.order.push_back(request_id.to_owned());
        requests.seen.insert(
            request_id.to_owned(),
            (format!("queue:{instance_id}"), started.clone()),
        );
        while requests.order.len() > REMEMBERED_REQUESTS {
            if let Some(old) = requests.order.pop_front() {
                requests.seen.remove(&old);
            }
        }
        Ok(started)
    }

    /// Returns the operation already started or queued for `request_id` on
    /// `instance_id`, so a retry replays it instead of clashing with itself.
    pub fn seen_request(
        &self,
        request_id: &str,
        instance_id: InstanceId,
    ) -> Option<OperationStarted> {
        let suffix = format!(":{instance_id}");
        lock_or(&self.requests)
            .seen
            .get(request_id)
            .filter(|(fingerprint, _)| fingerprint.ends_with(&suffix))
            .map(|(_, started)| started.clone())
    }

    /// Refuses an installation that is already being installed or waits in the queue,
    /// before its pending setup is saved.
    pub fn ensure_not_queued(&self, instance_id: InstanceId) -> LauncherResult<()> {
        let state = self.host.app_state();
        let _gate = lock_or(&self.queue_gate);
        let queue = state.queue();
        busy_here(state, &queue, instance_id)
    }

    /// Removes a request from the queue. Returns false if it is not queued. A setup
    /// waiting for that install (a pack's) goes with it.
    pub fn dequeue(&self, queue_id: &str) -> bool {
        let state = self.host.app_state();
        let _gate = lock_or(&self.queue_gate);
        let mut queue = state.queue();
        let gone: Vec<InstanceId> = queue
            .iter()
            .filter(|q| q.queue_id == queue_id)
            .map(|q| q.instance_id)
            .collect();
        queue.retain(|q| q.queue_id != queue_id);
        let removed = !gone.is_empty();
        if removed {
            state.console().info("Removed from the download queue");
            state.set_queue(queue);
            for id in &gone {
                state.steps().left_queue(*id, Utc::now());
            }
            if let Ok(root) = state.require_data_root() {
                for id in gone {
                    crate::mods::pending::clear(&root, id);
                }
            }
        }
        removed
    }

    /// At the launcher's start: repairs by itself the installations a change of the
    /// phone's Java stopped (1.2.5 and 1.2.6 did not know the Java of before them), so
    /// the player finds "Play" and not "Repair". Only ones whose Java is on the phone:
    /// one the player removed stays removed until they ask.
    pub fn repair_replaced_javas(&self) {
        let state = self.host.app_state();
        let Some(root) = state.data_root() else {
            return;
        };
        for id in state.instance_ids() {
            let stopped = state.instance(id).is_some_and(|i| {
                matches!(
                    i.health,
                    InstallationHealth::NeedsVerification | InstallationHealth::RepairRequired
                )
            });
            if !stopped {
                continue;
            }
            let Ok(LockState::Complete(lock)) = reconcile::read_lock(&root.install_lock(id)) else {
                continue;
            };
            if !has_earlier_phone_java(&lock)
                || crate::runtime::app::kept_bytes(&root, lock.arch, lock.runtime.major).is_none()
            {
                continue;
            }
            let request = Uuid::new_v4().to_string();
            if let Err(error) = self.enqueue(&request, OperationKind::Repair, id) {
                state.console().warn(format!(
                    "A repair after a change of Java could not start: {}",
                    error.message
                ));
            }
        }
    }

    /// Starts the first queued request when nothing else runs. Called
    /// periodically; does nothing while any operation or game holds the permit.
    pub fn start_queued(&self) {
        let state = self.host.app_state();
        if state.offline() {
            return;
        }
        let _gate = lock_or(&self.queue_gate);
        while state.activity().current().is_none() {
            let mut queue = state.queue();
            if queue.is_empty() {
                return;
            }
            let next = queue.remove(0);
            state.set_queue(queue);
            match self.start(&Uuid::new_v4().to_string(), next.kind, next.instance_id) {
                Ok(_) => return,
                Err(error)
                    if matches!(
                        error.code,
                        ErrorCode::AppBusy
                            | ErrorCode::InstanceBusy
                            | ErrorCode::GameAlreadyRunning
                    ) =>
                {
                    // Something started in between: keep the request first in line.
                    let mut queue = state.queue();
                    queue.insert(0, next);
                    state.set_queue(queue);
                    return;
                }
                Err(error) => {
                    state.console().warn(format!(
                        "A queued {} could not start: {}",
                        crate::console::name(&next.kind),
                        error.message
                    ));
                    state
                        .steps()
                        .not_started(next.instance_id, &error, Utc::now());
                }
            }
        }
    }

    /// Allows or declines the download the running operation waits for.
    pub fn answer_download(&self, operation_id: &str, allow: bool) -> LauncherResult<()> {
        let sender = lock_or(&self.active)
            .as_ref()
            .filter(|active| active.operation_id == operation_id)
            .and_then(|active| lock_or(&active.gate.answer).take());
        match sender {
            Some(sender) => {
                let _ = sender.send(allow);
                Ok(())
            }
            None => Err(LauncherError::new(
                ErrorCode::OperationNotFound,
                "There’s no download waiting for an answer.",
            )),
        }
    }

    /// Requests cooperative cancellation, or reports the recorded outcome.
    pub fn cancel(&self, operation_id: &str) -> LauncherResult<CancelAck> {
        let state = self.host.app_state();
        if let Some(active) = lock_or(&self.active).as_ref()
            && active.operation_id == operation_id
        {
            active.cancel.cancel();
            let mut update = lock_or(&active.progress).clone();
            update.phase = InstallState::CancelRequested;
            state.publish_progress(update);
            return Ok(CancelAck {
                state: "cancel_requested".into(),
            });
        }
        if let Some(result) = state.operation_result(operation_id) {
            let outcome = serde_json::to_value(result.outcome)
                .ok()
                .and_then(|v| v.as_str().map(str::to_owned))
                .unwrap_or_default();
            return Ok(CancelAck { state: outcome });
        }
        Err(LauncherError::new(
            ErrorCode::OperationNotFound,
            "This operation is not running.",
        ))
    }
}

/// Forwards executor progress to the app state, tagged with the install phase,
/// and collects files found corrupt.
struct Forward<'a> {
    host: &'a dyn StateAccess,
    progress: &'a Mutex<ProgressUpdate>,
    cancel: &'a CancelToken,
    gate: &'a Gate,
    stage: InstallState,
    corrupt: Mutex<BTreeSet<String>>,
}

impl ProgressSink for Forward<'_> {
    fn progress(&self, p: &DownloadProgress) {
        let mut update = lock_or(self.progress);
        update.phase = if self.cancel.is_cancelled() {
            InstallState::CancelRequested
        } else if matches!(
            self.stage,
            InstallState::ExtractingRuntime | InstallState::DownloadingMods
        ) {
            self.stage
        } else {
            match p.phase {
                DownloadPhase::CheckingFiles => InstallState::CheckingFiles,
                DownloadPhase::Downloading => InstallState::Downloading,
            }
        };
        update.downloaded_bytes = p.downloaded_bytes;
        update.total_download_bytes = Some(p.total_download_bytes);
        update.verified_files = p.verified_files;
        update.total_files = Some(p.total_files);
        update.bytes_per_second = p.bytes_per_second;
        update.current_files.clone_from(&p.current_files);
        self.host.app_state().publish_progress(update.clone());
    }

    fn speed(&self, speed: &crate::download::Speed) {
        let (kind, operation) = {
            let update = lock_or(self.progress);
            (update.kind, update.operation_id.clone())
        };
        self.host.app_state().console().info(format!(
            "{} {}: {speed}",
            crate::console::name(&kind),
            crate::state::short(&operation)
        ));
    }

    fn corrupt(&self, path: &str) {
        lock_or(&self.corrupt).insert(path.to_owned());
    }

    fn files(&self) -> Option<Arc<crate::download::files::FileLog>> {
        let operation = lock_or(self.progress).operation_id.clone();
        self.host.app_state().steps().files(&operation)
    }

    /// On a metered connection, a download that reaches the warning size or
    /// would pass the monthly limit waits until the user allows or declines it.
    fn approve(&self, bytes: u64, files: u64) -> crate::download::Approval<'_> {
        Box::pin(async move {
            use std::sync::atomic::Ordering;
            if self.gate.granted.load(Ordering::Relaxed) {
                return true;
            }
            let state = self.host.app_state();
            let settings = state.settings();
            let month_bytes = state
                .data_root()
                .map_or(0, |root| crate::traffic::month_total(&root));
            let Some(reason) = crate::traffic::caution(
                settings.metered,
                settings.metered_warn_mib,
                settings.monthly_limit_mib,
                month_bytes,
                bytes,
            ) else {
                return true;
            };
            let (sender, receiver) = tokio::sync::oneshot::channel();
            *lock_or(&self.gate.answer) = Some(sender);
            {
                let mut update = lock_or(self.progress);
                update.phase = InstallState::AwaitingApproval;
                update.total_download_bytes = Some(bytes);
                update.approval = Some(crate::state::dto::ApprovalRequest {
                    bytes,
                    files,
                    reason,
                    month_bytes,
                    monthly_limit_mib: settings.monthly_limit_mib,
                });
                state.publish_progress(update.clone());
            }
            state.console().info(format!(
                "Metered connection: waiting for permission to download {} in {files} file(s)",
                crate::state::mib(bytes)
            ));
            let approved = tokio::select! {
                answer = receiver => answer.unwrap_or(false),
                () = self.cancel.cancelled() => false,
            };
            *lock_or(&self.gate.answer) = None;
            {
                let mut update = lock_or(self.progress);
                update.approval = None;
                update.phase = if approved {
                    InstallState::Downloading
                } else {
                    InstallState::CancelRequested
                };
                state.publish_progress(update.clone());
            }
            state.console().info(if approved {
                "Download allowed"
            } else {
                "Download declined"
            });
            self.gate.granted.store(approved, Ordering::Relaxed);
            approved
        })
    }
}

struct Operation {
    host: Arc<dyn StateAccess>,
    source: Arc<dyn PlanSource>,
    executor: Executor,
    runtime: RuntimeInstaller,
    root: crate::storage::paths::DataRoot,
    job: Uuid,
    kind: OperationKind,
    instance_id: InstanceId,
    version_id: String,
    loader: Option<LoaderChoice>,
    cancel: CancelToken,
    progress: Arc<Mutex<ProgressUpdate>>,
    gate: Arc<Gate>,
}

/// The Java a Forge-style installer step runs on: the game's own, or Temurin of
/// the same major when the game's Java is too old to produce the files the
/// installer declares ([`processors::java_too_old`], Mojang's 8u51 on Windows).
#[allow(clippy::too_many_arguments)]
pub async fn installer_java(
    source: &dyn PlanSource,
    runtimes: &RuntimeInstaller,
    requirement: &RuntimeRequirement,
    game: &InstalledRuntime,
    job: Uuid,
    cancel: &CancelToken,
    sink: &dyn ProgressSink,
    log: &(dyn Fn(String) + Sync),
) -> LauncherResult<std::path::PathBuf> {
    // A phone runs the installer's steps on the app's own Java, in a process of their own
    // (stage 13, `processors::follow_phone`).
    if crate::runtime::app::is_app_java(&game.java) {
        return Ok(game.java.clone());
    }
    let version = &game.receipt.probe.java_version;
    if !processors::java_too_old(version) {
        return Ok(game.java.clone());
    }
    let package = tokio::select! {
        package = source.runtime(requirement, JavaProvider::Temurin) => package?,
        () = cancel.cancelled() => return Err(cancelled()),
    };
    log(format!(
        "Java {version} writes the installer's files differently; running the installer on {} {} ({})",
        package.provider, package.key.major, package.release_name
    ));
    Ok(runtimes.ensure(&package, job, cancel, sink).await?.java)
}

/// Whether the APK's Java 25 may stand in on a phone for a Java it cannot download now:
/// everything but Mojang's launchwrapper, which runs on Java 8 only.
fn phone_stand_in(game: &GamePlan) -> bool {
    cfg!(target_os = "android")
        && !crate::launch::phone::needs_java8(&game.classpath, &game.main_class)
}

/// Whether a phone's installation is locked to another build of its Java than a new
/// installation gets now.
fn has_earlier_phone_java(lock: &InstallLock) -> bool {
    lock.runtime.provider == crate::runtime::app::PROVIDER
        && crate::runtime::app::package(&RuntimeRequirement {
            major: lock.runtime.major,
            os: lock.os,
            arch: lock.arch,
            component: None,
        })
        .is_ok_and(|now| now.key.archive_sha256 != lock.runtime.archive_sha256)
}

/// Whether a repair put in another build of a phone's Java than the locked one: the lists
/// no longer name that one (`runtime_from_lock`), or without the internet the APK's own
/// stood in. The new one is recorded, as after a switch; on a computer a repair always
/// brings the locked package back.
fn phone_java_replaced(
    locked: &crate::storage::models::LockedRuntime,
    installed: &RuntimePackage,
) -> bool {
    locked.provider == crate::runtime::app::PROVIDER
        && crate::runtime::app::is_app(installed)
        && installed.key.archive_sha256 != locked.archive_sha256
}

/// The runtime an installation needs: the version's own, or a newer major
/// chosen for its mods. Another major has no Mojang component of the
/// version's: the provider picks one of that major.
fn runtime_need(version: &RuntimeRequirement, chosen: Option<u16>) -> RuntimeRequirement {
    match chosen {
        Some(major) if major > version.major => RuntimeRequirement {
            major,
            component: None,
            ..version.clone()
        },
        _ => version.clone(),
    }
}

fn cancelled() -> LauncherError {
    LauncherError::new(ErrorCode::OperationCancelled, "Cancelled.")
}

fn request_from_locked(
    artifact: &crate::storage::models::LockedArtifact,
) -> LauncherResult<DownloadRequest> {
    if artifact.algorithm != HashAlgorithm::Sha1 {
        return Err(LauncherError::new(
            ErrorCode::RepairRequired,
            "The installation record lists an unsupported checksum.",
        ));
    }
    artifact_request(
        &artifact.url,
        &artifact.path,
        artifact.size,
        crate::download::Digest::Sha1(Sha1::parse(&artifact.digest)?),
        crate::download::label(artifact.role, artifact.provenance.as_deref()),
    )
}

/// A game or mod loader artifact download. The production transport enforces
/// the source allowlist on the URL and every redirect; the planner checked it
/// Why metadata was refused, as a word of `stats::usage::METADATA_REASONS`: the
/// error's own `metadata` word, else its `rule` (a rule it can't read) or `reason` (a
/// format it doesn't know) detail.
fn metadata_reason(error: &LauncherError) -> &'static str {
    let details = error.safe_details.as_ref();
    if let Some(crate::error::SafeValue::Text(word)) = details.and_then(|d| d.get("metadata")) {
        return crate::stats::usage::METADATA_REASONS
            .iter()
            .find(|w| **w == word.as_str())
            .copied()
            .unwrap_or("other");
    }
    match details {
        Some(d) if d.contains_key("rule") => "rule",
        Some(d) if d.contains_key("reason") => "format",
        _ => "other",
    }
}

/// Why the install's Java failed its check, as a word of `stats::usage::JAVA_CHECKS`:
/// the probe's `reason`, else whether the version or the processor differed, else the
/// rebuilt files that differ from the recorded ones.
fn java_check(error: &LauncherError) -> &'static str {
    use crate::error::SafeValue;
    let details = error.safe_details.as_ref();
    if let Some(SafeValue::Text(reason)) = details.and_then(|d| d.get("reason")) {
        return match reason.as_str() {
            "spawn" => "spawn",
            "pipe" => "pipe",
            "timeout" => "timeout",
            "wait" => "wait",
            "exit status" => "exit",
            "unrecognized output" => "output",
            _ => "other",
        };
    }
    match details {
        Some(d) if d.contains_key("expectedMajor") => {
            if d.get("expectedMajor") == d.get("reportedMajor") {
                "arch"
            } else {
                "version"
            }
        }
        None => "receipt",
        _ => "other",
    }
}

/// What refused the install at `step`, as a word of `stats::usage::INSTALL_DENIALS`.
fn install_denied(error: &LauncherError, step: &'static str) -> &'static str {
    use crate::error::SafeValue;
    let details = error.safe_details.as_ref();
    match details.and_then(|d| d.get("antivirus")) {
        Some(SafeValue::Text(word)) if word == "yes" => "antivirus",
        // Only a Java that was not allowed to start says it is not known.
        Some(_) => "java_start",
        None => step,
    }
}

/// How the mod loader's installer failed, as a word of `stats::usage::LOADER_FAILS`.
fn loader_fail(error: &LauncherError) -> &'static str {
    use crate::error::SafeValue;
    match error.safe_details.as_ref().and_then(|d| d.get("installer")) {
        Some(SafeValue::Text(word)) => crate::stats::usage::LOADER_FAILS
            .iter()
            .find(|known| *known == word)
            .copied()
            .unwrap_or("other"),
        _ => "other",
    }
}

/// A version's kind by its id, as a word of `stats::usage::VERSION_KINDS`: `release`
/// for `1.21.11` or `26.4`, `old` for a beta, an alpha or an earlier build, and
/// `snapshot` for every test build (`26.4.1-rc-2`, `1.21.11-pre-1`, `25w45a`).
fn version_kind(id: &str) -> &'static str {
    let release = !id.is_empty()
        && id.split('.').count() <= 3
        && id
            .split('.')
            .all(|part| !part.is_empty() && part.bytes().all(|b| b.is_ascii_digit()));
    let old = ["a", "b", "c", "inf-", "rd-"]
        .iter()
        .any(|prefix| id.starts_with(prefix))
        && id
            .bytes()
            .find(|b| !b.is_ascii_alphabetic() && *b != b'-')
            .is_some_and(|b| b.is_ascii_digit());
    if release {
        "release"
    } else if old {
        "old"
    } else {
        "snapshot"
    }
}

/// already.
fn artifact_request(
    url: &str,
    path: &str,
    size: u64,
    digest: crate::download::Digest,
    label: Option<String>,
) -> LauncherResult<DownloadRequest> {
    // Mojang's category unless a loader host is named; the transport refuses
    // anything off the category's allowlist.
    let source = SourcePolicy::for_artifact(url).map_or(SourcePolicy::MojangArtifacts, |(p, _)| p);
    Ok(DownloadRequest {
        source,
        url: url::Url::parse(url).map_err(|_| {
            LauncherError::new(
                ErrorCode::UnsupportedVersionMetadata,
                "The download address is invalid.",
            )
            .with_detail("metadata", "bad_url")
        })?,
        path: path.to_owned(),
        size,
        digest,
        label,
    })
}

/// What a finished run produced, for bookkeeping.
#[derive(Default)]
struct RunReport {
    downloads: DownloadReport,
    corrupt: BTreeSet<String>,
    /// Descriptor hash of the committed (or verified) lock.
    committed: Option<Sha1>,
    java: Option<InstalledJava>,
    /// Mojang's `lwjgl-vulkan` is on the classpath: a computer's OpenGL or Vulkan choice
    /// a phone's own.
    graphics: bool,
    /// Summary of a modpack step when one ran before the game install.
    pack: Option<crate::state::dto::PackOutcome>,
    /// True when the operation reached the game install/repair phase.
    game_touched: bool,
    /// Auto-launch the installation after a successful update ("Update and play").
    launch_after: bool,
}

impl Operation {
    fn state(&self) -> &AppState {
        self.host.app_state()
    }

    fn phase(&self, phase: InstallState) {
        let mut update = lock_or(&self.progress);
        update.phase = if self.cancel.is_cancelled() {
            InstallState::CancelRequested
        } else {
            phase
        };
        self.state().publish_progress(update.clone());
    }

    fn phase_files(&self, phase: InstallState, counts: Option<(u64, u64)>) {
        let mut update = lock_or(&self.progress);
        update.phase = if self.cancel.is_cancelled() {
            InstallState::CancelRequested
        } else {
            phase
        };
        if let Some((done, total)) = counts {
            update.verified_files = done;
            update.total_files = Some(total);
            update.downloaded_bytes = 0;
            update.total_download_bytes = None;
            update.bytes_per_second = None;
            update.current_files.clear();
        }
        self.state().publish_progress(update.clone());
    }

    fn sink(&self, stage: InstallState) -> Forward<'_> {
        Forward {
            host: self.host.as_ref(),
            progress: &self.progress,
            cancel: &self.cancel,
            gate: &self.gate,
            stage,
            corrupt: Mutex::default(),
        }
    }

    fn check_cancel(&self) -> LauncherResult<()> {
        if self.cancel.is_cancelled() {
            Err(cancelled())
        } else {
            Ok(())
        }
    }

    async fn run(&mut self) -> (LauncherResult<()>, RunReport) {
        let mut report = RunReport::default();
        let result = self.run_inner(&mut report).await;
        (result, report)
    }

    async fn run_inner(&mut self, report: &mut RunReport) -> LauncherResult<()> {
        if self.kind == OperationKind::Install {
            let sink = self.sink(InstallState::DownloadingMods);
            let report_phase = |phase: InstallState, counts: Option<(u64, u64)>| {
                self.phase_files(phase, counts);
            };
            let prepared = self
                .host
                .prepare_instance(PrepareContext {
                    root: &self.root,
                    instance_id: self.instance_id,
                    cancel: &self.cancel,
                    sink: &sink,
                    phase: &report_phase,
                })
                .await?;
            if let Some(prepared) = prepared {
                report.downloads.downloaded_files += prepared.downloads.downloaded_files;
                report.downloads.network_bytes += prepared.downloads.network_bytes;
                report.downloads.committed_bytes += prepared.downloads.committed_bytes;
                report.downloads.reused_files += prepared.downloads.reused_files;
                report.pack = prepared.pack;
                report.launch_after = prepared.launch_after;
                if let Some(updated) = self.state().instance(self.instance_id) {
                    self.version_id = updated.version_id;
                    self.loader = updated.loader;
                }
                if prepared.skip_game_install {
                    return Ok(());
                }
            }
            self.check_cancel()?;
        }
        report.game_touched = true;
        self.move_on_from_unpinned_labymod();
        let lock_state = reconcile::read_lock(&self.root.install_lock(self.instance_id))
            .map_err(|e| LauncherError::from_io(&e, "Reading the installation record"))?;
        match lock_state {
            LockState::Complete(lock)
                if lock.instance_id == self.instance_id
                    && lock.version_id == self.version_id
                    && lock.loader.as_ref().map(LockedLoader::choice) == self.loader =>
            {
                self.repair(*lock, report).await
            }
            LockState::UnsupportedSchema => Err(LauncherError::new(
                ErrorCode::UnsupportedSchema,
                "This installation record was written by a newer launcher.",
            )),
            // Missing, incomplete or unreadable: install from the (frozen) plan.
            _ => self.install(report).await,
        }
    }

    /// An installation on a LabyMod build the list no longer pins moves to the newest
    /// pinned build for its game, as LabyMod updates itself: the
    /// installation record of the old build no longer matches, so the loader installs
    /// anew instead of every start failing on files the list does not name.
    fn move_on_from_unpinned_labymod(&mut self) {
        let Some(choice) = self.loader.as_ref() else {
            return;
        };
        if choice.kind != crate::loader::LoaderKind::LabyMod {
            return;
        }
        let Ok(build) = crate::loader::labymod::build(&self.version_id, &choice.version) else {
            return;
        };
        if build.version == choice.version {
            return;
        }
        let newer = crate::loader::LoaderChoice {
            kind: choice.kind,
            version: build.version.clone(),
        };
        if self
            .state()
            .update_instance(self.instance_id, |i| i.loader = Some(newer.clone()))
            .is_ok()
        {
            self.state().console().info(format!(
                "LabyMod {} is no longer offered; the installation moves to LabyMod {}",
                choice.version, build.version
            ));
            self.loader = Some(newer);
        }
    }

    /// Whether a frozen plan's Java is still the one this installation would choose:
    /// the same provider when one is chosen for it, the same major as the game and the
    /// chosen Java ask for.
    fn java_still_chosen(&self, plan: &FinalInstallPlan) -> bool {
        let instance = self.state().instance(self.instance_id);
        let provider = instance.as_ref().and_then(|i| i.java_provider);
        let major = instance.as_ref().and_then(|i| i.java_major);
        provider.is_none_or(|p| p == plan.runtime.key.provider)
            && crate::install::plan::runtime_major(runtime_need(&plan.game.runtime, major).major)
                == plan.runtime.key.major
    }

    async fn install(&self, report: &mut RunReport) -> LauncherResult<()> {
        self.phase(InstallState::Resolving);
        let plan = match receipt::resumable_plan(&self.root, self.instance_id)? {
            Some(plan)
                if plan.game.version_id == self.version_id
                    && plan.game.loader.as_ref().map(|l| LoaderChoice {
                        kind: l.kind,
                        version: l.version.clone(),
                    }) == self.loader
                    && self.java_still_chosen(&plan) =>
            {
                plan
            }
            _ => {
                // A provider chosen for this installation, else the default.
                let java = self
                    .state()
                    .instance(self.instance_id)
                    .and_then(|i| i.java_provider)
                    .unwrap_or_else(|| self.state().java_provider());
                let (game, mut runtime) = tokio::select! {
                    resolved = self.source.resolve(&self.version_id, self.loader.as_ref(), java) => resolved?,
                    () = self.cancel.cancelled() => return Err(cancelled()),
                };
                // A newer Java chosen for mods built for it.
                let need = runtime_need(
                    &game.runtime,
                    self.state()
                        .instance(self.instance_id)
                        .and_then(|i| i.java_major),
                );
                if need.major != runtime.key.major {
                    runtime = tokio::select! {
                        runtime = self.source.runtime(&need, java) => runtime?,
                        () = self.cancel.cancelled() => return Err(cancelled()),
                    };
                }
                let console = self.state().console();
                console.info(format!(
                    "Minecraft {}: {} libraries, {} asset objects; Java {} from {} ({}, {})",
                    game.version_id,
                    game.libraries.len(),
                    game.assets.len(),
                    runtime.key.major,
                    runtime.provider,
                    runtime.release_name,
                    runtime.archive_name
                ));
                if let Some(loader) = &game.loader {
                    console.info(format!(
                        "{} {} on Minecraft {}: {} files from the loader",
                        loader.kind.name(),
                        loader.version,
                        game.version_id,
                        game.loader_files.len() + loader.provided.len()
                    ));
                }
                if java == JavaProvider::Mojang && runtime.key.provider != JavaProvider::Mojang {
                    console.warn(format!(
                        "Mojang publishes no Java {} for this computer; using Temurin",
                        need.major
                    ));
                }
                FinalInstallPlan {
                    instance_id: self.instance_id,
                    game,
                    runtime,
                }
            }
        };
        self.state()
            .steps()
            .java(&self.job.to_string(), plan.runtime.key.major);
        crate::runtime::rosetta::ensure_available(plan.runtime.key.os, plan.runtime.key.arch)?;
        if crate::runtime::rosetta::needed(plan.runtime.key.os, plan.runtime.key.arch) {
            self.state()
                .console()
                .info("Using Intel (x86_64) Java through Rosetta 2 for this Minecraft version");
        }
        let mut job = JobReceipt::start(
            &self.root,
            self.job,
            self.kind,
            Some(self.instance_id),
            Some(plan.clone()),
        )?;
        let result = self.install_plan(&plan, report).await;
        let _ = job.finish(
            &self.root,
            &result
                .as_ref()
                .map(|()| report.downloads.clone())
                .map_err(Clone::clone),
        );
        result
    }

    async fn install_plan(
        &self,
        plan: &FinalInstallPlan,
        report: &mut RunReport,
    ) -> LauncherResult<()> {
        let requests = plan
            .game
            .artifacts()
            .map(|a| {
                artifact_request(
                    &a.url,
                    &a.path,
                    a.size,
                    crate::download::Digest::Sha1(a.sha1.clone()),
                    crate::download::label(a.role, a.provenance.as_deref()),
                )
            })
            .collect::<LauncherResult<Vec<_>>>()?;
        let installed = self
            .files_and_runtime(requests, &plan.runtime, report, phone_stand_in(&plan.game))
            .await?;
        let generated = self
            .prepare_loader(&plan.game, &installed, crate::loader::binpatch::on())
            .await?;
        self.phase(InstallState::Finalizing);
        lock::project_asset_index(
            &self.root,
            &plan.game.asset_index.id,
            &plan.game.asset_index.artifact.sha1,
        )?;
        self.check_cancel()?;
        // Commit point: from here on the result is success.
        let mut lock = lock::build_lock(plan, installed.locked());
        if let Some(loader) = &mut lock.loader {
            loader.generated = generated;
        }
        document::save(&self.root.install_lock(self.instance_id), &lock, None)
            .map_err(|e| LauncherError::from_io(&e, "Saving the installation record"))?;
        if let Some(locked) = &lock.loader
            && self.loader.as_ref().map(|l| &l.version) != Some(&locked.version)
        {
            let concrete = locked.choice();
            let _ = self
                .state()
                .update_instance(self.instance_id, |i| i.loader = Some(concrete));
        }
        report.committed = Some(lock.descriptor.sha1);
        report.java = InstalledJava::from_lock(&lock.runtime);
        report.graphics = crate::graphics::has_vulkan(&lock.classpath, &lock.artifacts);
        Ok(())
    }

    async fn repair(&self, lock: InstallLock, report: &mut RunReport) -> LauncherResult<()> {
        // Until every check passes, the old lock proves nothing.
        self.state().update_instance(self.instance_id, |i| {
            i.health = InstallationHealth::NeedsVerification;
        })?;
        let mut job = JobReceipt::start(
            &self.root,
            self.job,
            self.kind,
            Some(self.instance_id),
            None,
        )?;
        let result = self.repair_locked(&lock, report).await;
        let _ = job.finish(
            &self.root,
            &result
                .as_ref()
                .map(|()| report.downloads.clone())
                .map_err(Clone::clone),
        );
        result
    }

    async fn repair_locked(
        &self,
        lock: &InstallLock,
        report: &mut RunReport,
    ) -> LauncherResult<()> {
        self.phase(InstallState::Resolving);
        // Original metadata bytes, by locked hash; the plan must match the lock.
        let game = tokio::select! {
            game = self.source.locked(lock) => game?,
            () = self.cancel.cancelled() => return Err(cancelled()),
        };
        let locked_runtime = lock::runtime_from_lock(lock)?;
        self.state()
            .steps()
            .java(&self.job.to_string(), lock.runtime.major);
        let derived = lock::build_lock(
            &FinalInstallPlan {
                instance_id: self.instance_id,
                game: game.clone(),
                runtime: locked_runtime.clone(),
            },
            lock.runtime.clone(),
        );
        if derived.artifacts != lock.artifacts || derived.classpath != lock.classpath {
            return Err(LauncherError::new(
                ErrorCode::RepairRequired,
                "The installation record does not match its version metadata. Create a new \
                 installation for this version.",
            ));
        }
        let requests = lock
            .artifacts
            .iter()
            .map(request_from_locked)
            .collect::<LauncherResult<Vec<_>>>()?;
        // The user chose another provider for the private runtime, or
        // another Java major for mods built for it: pin a new runtime;
        // everything else stays as locked.
        let instance = self.state().instance(self.instance_id);
        let chosen = instance.as_ref().and_then(|i| i.java_major);
        let need = runtime_need(&game.runtime, chosen);
        let provider = instance
            .as_ref()
            .and_then(|i| i.java_provider)
            .filter(|p| p.as_str() != lock.runtime.provider);
        // Another major: the chosen one, or back from a chosen one to the
        // version's own. A runtime the provider publishes a little older
        // than the version asks (Mojang's Java 16 for 1.17) stays.
        let other_major = match chosen {
            Some(_) => need.major != lock.runtime.major,
            None => lock.runtime.major > game.runtime.major,
        };
        let switch = match provider {
            Some(java) => Some(java),
            None if other_major => JavaProvider::parse(&lock.runtime.provider)
                .or_else(|| Some(self.state().java_provider())),
            None => None,
        };
        let runtime = match switch {
            None => locked_runtime,
            Some(java) => {
                let runtime = tokio::select! {
                    runtime = self.source.runtime(&need, java) => runtime?,
                    () = self.cancel.cancelled() => return Err(cancelled()),
                };
                let console = self.state().console();
                console.info(format!(
                    "Switching Java to {} {} ({})",
                    runtime.provider, runtime.key.major, runtime.release_name
                ));
                if java == JavaProvider::Mojang && runtime.key.provider != JavaProvider::Mojang {
                    console.warn(format!(
                        "Mojang publishes no Java {} for this computer; using Temurin",
                        game.runtime.major
                    ));
                }
                runtime
            }
        };
        crate::runtime::rosetta::ensure_available(runtime.key.os, runtime.key.arch)?;
        if crate::runtime::rosetta::needed(runtime.key.os, runtime.key.arch) {
            self.state()
                .console()
                .info("Using Intel (x86_64) Java through Rosetta 2 for this Minecraft version");
        }
        let installed = self
            .files_and_runtime(requests, &runtime, report, phone_stand_in(&game))
            .await?;
        let changed =
            switch.is_some() || phone_java_replaced(&lock.runtime, &installed.receipt.package);
        if !changed && installed.receipt.tree_receipt_sha256 != lock.runtime.tree_receipt_sha256 {
            return Err(LauncherError::new(
                ErrorCode::RuntimeMismatch,
                "The rebuilt Java doesn’t match the recorded one.",
            ));
        }
        let mut renewed_lock: Option<InstallLock> = None;
        if let Some(locked) = &lock.loader
            && !self.generated_there(&locked.generated).await?
        {
            // Rebuilt by the same installer from the same inputs.
            let own_step = crate::loader::binpatch::on();
            let mut rebuilt = self.prepare_loader(&game, &installed, own_step).await?;
            let mut same = self.generated_there(&locked.generated).await?;
            if !same && own_step && matches!(locked.kind, LoaderKind::Forge | LoaderKind::NeoForge)
            {
                // Recorded from the installer's own tool, which wrote other bytes on
                // this device: that tool makes them again.
                match self.prepare_loader(&game, &installed, false).await {
                    Ok(again) => {
                        rebuilt = again;
                        same = self.generated_there(&locked.generated).await?;
                    }
                    // The tool did not manage (a phone short of memory): the files the
                    // launcher itself just built are whole, and are the record below.
                    Err(e) => {
                        self.check_cancel()?;
                        if rebuilt.is_empty() || !self.generated_there(&rebuilt).await? {
                            return Err(e);
                        }
                    }
                }
            }
            if !same
                && matches!(
                    locked.kind,
                    LoaderKind::OptiFine | LoaderKind::Forge | LoaderKind::NeoForge
                )
                && !rebuilt.is_empty()
                && self.generated_there(&rebuilt).await?
            {
                // OptiFine's patcher writes other bytes each time it runs (another
                // installation with the same OptiFine runs it too): the files it just
                // built from the same pinned inputs are the record now (the owner's yes,
                // 2026-12-24), not a reason to make a new installation. The same holds
                // for Forge and NeoForge when the way their game is built was changed
                // (`binpatch`) and Java on this device packs it differently.
                let mut renewed = lock.clone();
                if let Some(loader) = &mut renewed.loader {
                    loader.generated = rebuilt;
                }
                document::save(&self.root.install_lock(self.instance_id), &renewed, None)
                    .map_err(|e| LauncherError::from_io(&e, "Saving the installation record"))?;
                renewed_lock = Some(renewed);
                self.state().console().info(format!(
                    "{} was built again; the installation keeps the new build",
                    locked.kind.name()
                ));
            } else if !same {
                return Err(LauncherError::new(
                    ErrorCode::RepairRequired,
                    "The rebuilt mod loader files differ from the recorded ones. Create a \
                         new installation for this loader version.",
                ));
            }
        }
        self.phase(InstallState::Finalizing);
        let index_id = SafeName::parse(&lock.asset_index.id)?;
        lock::project_asset_index(&self.root, &index_id, &lock.asset_index.sha1)?;
        if changed {
            self.check_cancel()?;
            // Commit point of the switch: the lock records the new runtime.
            let mut switched = renewed_lock.unwrap_or_else(|| lock.clone());
            switched.runtime = installed.locked();
            switched.validated_at = Utc::now();
            document::save(&self.root.install_lock(self.instance_id), &switched, None)
                .map_err(|e| LauncherError::from_io(&e, "Saving the installation record"))?;
            report.java = InstalledJava::from_lock(&switched.runtime);
        } else {
            report.java = InstalledJava::from_lock(&lock.runtime);
        }
        report.graphics = crate::graphics::has_vulkan(&lock.classpath, &lock.artifacts);
        report.committed = Some(lock.descriptor.sha1.clone());
        Ok(())
    }

    /// `verify_generated` off the thread that answers the launcher: it reads whole files.
    async fn generated_there(
        &self,
        generated: &[crate::storage::models::LockedArtifact],
    ) -> LauncherResult<bool> {
        let (root, generated) = (self.root.clone(), generated.to_vec());
        tokio::task::spawn_blocking(move || processors::verify_generated(&root, &generated))
            .await
            .map_err(|_| LauncherError::internal("A file check stopped unexpectedly."))
    }

    /// Runs a Forge, NeoForge or OptiFine installer step after the downloads, or
    /// builds the game jar with its jar mods, and
    /// returns the files it produced. Nothing to do for other plans.
    async fn prepare_loader(
        &self,
        game: &GamePlan,
        installed: &InstalledRuntime,
        own_step: bool,
    ) -> LauncherResult<Vec<crate::storage::models::LockedArtifact>> {
        let Some(loader) = &game.loader else {
            return Ok(Vec::new());
        };
        // Jar mods (Forge before 1.6): the game's jar and theirs make a new jar;
        // no installer runs.
        if let Some(jar) = &game.jar_mods {
            self.phase(InstallState::PreparingLoader);
            let (root, jar) = (self.root.clone(), jar.clone());
            let built = tokio::task::spawn_blocking(move || {
                crate::loader::jarmods::build_planned(&root, &jar)
            })
            .await
            .map_err(|_| {
                LauncherError::internal("Building the game jar stopped unexpectedly.")
            })??;
            self.state().console().info(format!(
                "{} {} laid over the game jar",
                loader.kind.name(),
                loader.version
            ));
            self.check_cancel()?;
            return Ok(vec![built]);
        }
        if !loader.kind.uses_installer() {
            return Ok(Vec::new());
        }
        self.phase(InstallState::PreparingLoader);
        let manifest = manifest::load(&self.root, &loader.manifest_sha1).ok_or_else(|| {
            LauncherError::new(
                ErrorCode::RepairRequired,
                "The mod loader data is missing. Repair the installation.",
            )
        })?;
        let console = self.state().console();
        console.info(format!(
            "Running the {} {} installer",
            loader.kind.name(),
            loader.version
        ));
        let java = installer_java(
            self.source.as_ref(),
            &self.runtime,
            &game.runtime,
            installed,
            self.job,
            &self.cancel,
            &self.sink(InstallState::PreparingLoader),
            &|line| console.info(line),
        )
        .await?;
        let (root, game, cancel) = (self.root.clone(), game.clone(), self.cancel.clone());
        let work_dir = self.root.download_staging(self.job).join("loader");
        let host = Arc::clone(&self.host);
        let result = tokio::task::spawn_blocking(move || {
            let log = move |line: String| host.app_state().console().info(line);
            processors::prepare(&processors::Inputs {
                root: &root,
                manifest: &manifest,
                plan: &game,
                java: &java,
                work_dir,
                cancel: &cancel,
                log: &log,
                quiet_limit: processors::QUIET_LIMIT,
                own_step,
            })
        })
        .await
        .map_err(|_| LauncherError::internal("The mod loader installer stopped unexpectedly."))?;
        match &result {
            Ok(files) => console.info(format!(
                "{} installer finished: {} files verified",
                loader.kind.name(),
                files.len()
            )),
            Err(error) => console.warn(format!(
                "{} installer failed: {}",
                loader.kind.name(),
                error.message
            )),
        }
        self.check_cancel()?;
        result
    }

    /// Verifies or downloads game files, then installs or verifies the runtime.
    async fn files_and_runtime(
        &self,
        requests: Vec<DownloadRequest>,
        runtime: &RuntimePackage,
        report: &mut RunReport,
        stand_in: bool,
    ) -> LauncherResult<InstalledRuntime> {
        self.phase(InstallState::CheckingFiles);
        let sink = self.sink(InstallState::CheckingFiles);
        let began = std::time::Instant::now();
        let result = self
            .executor
            .run(self.job, requests, &self.cancel, &sink)
            .await;
        // How fast the files came, as a range (stage 4); only a run
        // that downloaded enough to say.
        if let Ok(done) = &result
            && let Some(range) =
                crate::stats::usage::speed_range(done.network_bytes, began.elapsed().as_millis())
        {
            crate::stats::event(self.state(), crate::stats::Area::Download, range);
        }
        report
            .corrupt
            .extend(lock_or(&sink.corrupt).iter().cloned());
        let done = result?;
        report.downloads.unique_files += done.unique_files;
        report.downloads.reused_files += done.reused_files;
        report.downloads.downloaded_files += done.downloaded_files;
        report.downloads.committed_bytes += done.committed_bytes;
        report.downloads.network_bytes += done.network_bytes;
        report.downloads.attempts += done.attempts;
        report.downloads.retries += done.retries;
        report.downloads.corrupt_paths.extend(done.corrupt_paths);
        self.check_cancel()?;
        // NVIDIA's RTX Remix: the pinned jar of the installation's release into
        // the launcher's own files, then NVIDIA's pack and world the player kept.
        let rtx = self
            .state()
            .instance(self.instance_id)
            .and_then(|i| i.rtx)
            .and_then(|record| Some((crate::rtx::release_for(&record)?, record)));
        if let Some((release, record)) = rtx {
            crate::rtx::ensure_jar(&self.root, &self.executor, release, &self.cancel, &sink)
                .await?;
            self.check_cancel()?;
            let game_dir = self.root.game_dir(self.instance_id);
            crate::rtx::ensure_extras(
                &self.root,
                &self.executor,
                release,
                &record,
                &game_dir,
                &self.cancel,
                &sink,
            )
            .await?;
            self.check_cancel()?;
        }

        self.phase(InstallState::ExtractingRuntime);
        let sink = self.sink(InstallState::ExtractingRuntime);
        let installed = match self
            .runtime
            .ensure(runtime, self.job, &self.cancel, &sink)
            .await
        {
            // A phone without the internet for a Java it has not downloaded yet:
            // the game goes on the APK's Java 25, as every version did before, unless it
            // starts through launchwrapper, which needs Java 8. The next repair with the
            // internet takes the version's own Java.
            Err(error)
                if stand_in
                    && matches!(
                        error.code,
                        ErrorCode::NetworkError
                            | ErrorCode::ServiceUnavailable
                            | ErrorCode::RateLimited
                    )
                    && crate::runtime::app::is_app(runtime)
                    && !crate::runtime::app::is_builtin(runtime) =>
            {
                self.state().console().warn(format!(
                    "Java {} for the phone could not be downloaded; using Java {} for now",
                    runtime.key.major,
                    crate::runtime::app::MAJOR
                ));
                self.runtime
                    .ensure(&crate::runtime::app::fixed(), self.job, &self.cancel, &sink)
                    .await?
            }
            other => other?,
        };
        if installed.left_out > 0 {
            self.state().console().warn(format!(
                "Windows refused {} of Java's files; Windows has its own copies, so Java goes on with those",
                installed.left_out
            ));
        }
        if let Some(archive) = &installed.archive_download {
            report.downloads.downloaded_files += archive.downloaded_files;
            report.downloads.network_bytes += archive.network_bytes;
            report.downloads.committed_bytes += archive.committed_bytes;
        }
        self.check_cancel()?;
        Ok(installed)
    }

    /// Records the one terminal outcome on the instance and in the app state.
    fn finish(&self, outcome: LauncherResult<()>, report: RunReport) {
        let state = self.state();
        let (result_outcome, error) = match &outcome {
            Ok(()) => (Outcome::Succeeded, None),
            Err(e) if e.code == ErrorCode::OperationCancelled => {
                (Outcome::Cancelled, Some(e.clone()))
            }
            Err(e) => (Outcome::Failed, Some(e.clone())),
        };
        let finished_at = Utc::now();
        let error_code = error.as_ref().map(|e| e.code);
        self.count(state, &outcome);
        let committed = report.committed.is_some();
        let found_corrupt = !report.corrupt.is_empty();
        let kind = self.kind;
        let installed_before =
            report.game_touched && !committed && self.root.install_lock(self.instance_id).exists();
        let descriptor = report.committed.clone();
        let java = report.java.clone();
        let graphics = report.graphics;
        let _ = state.update_instance(self.instance_id, |instance| {
            if let Some(sha1) = descriptor {
                instance.health = InstallationHealth::Ready;
                instance.manifest_sha1 = Some(sha1);
                instance.java = java;
                // A computer's choice, or a phone's own.
                instance.graphics.offered = graphics && !crate::smooth::PHONE;
                instance.graphics.phone = graphics && crate::smooth::PHONE;
                // The lock now records the runtime the user chose.
                instance.java_provider = None;
            } else if installed_before {
                instance.health = if found_corrupt {
                    InstallationHealth::RepairRequired
                } else {
                    InstallationHealth::NeedsVerification
                };
            }
            instance.last_result = Some(LastResult {
                kind,
                outcome: result_outcome,
                finished_at,
                error_code,
                exit_code: None,
                advancements: None,
            });
        });
        // Shared content found corrupt and not replaced invalidates every other
        // installation that uses it (doc 10 rule 4).
        if !committed && found_corrupt {
            self.invalidate_users_of(&report.corrupt);
        }
        state.finish_operation(OperationResult {
            operation_id: self.job.to_string(),
            instance_id: Some(self.instance_id),
            kind,
            outcome: result_outcome,
            error,
            finished_at,
            downloaded_files: report.downloads.downloaded_files,
            network_bytes: report.downloads.network_bytes,
            reused_files: report.downloads.reused_files,
            pack: report.pack,
        });
        self.host.operation_finished();
    }

    /// An install or repair done, or where it failed and with which code, for
    /// the anonymous statistics. Cancelling is the player's own.
    fn count(&self, state: &AppState, outcome: &LauncherResult<()>) {
        use crate::stats::{Note, Section};
        let repair = self.kind == OperationKind::Repair;
        match outcome {
            Ok(()) => crate::stats::note(state, &Note::Installed { repair }),
            Err(e) if e.code == ErrorCode::OperationCancelled => {}
            Err(e) => {
                let step = match lock_or(&self.progress).phase {
                    InstallState::Resolving => "resolve",
                    InstallState::PreparingPack
                    | InstallState::DownloadingMods
                    | InstallState::UnpackingPack => "pack",
                    InstallState::BackingUp => "backup",
                    InstallState::CheckingFiles | InstallState::Downloading => "files",
                    InstallState::ExtractingRuntime => "java",
                    InstallState::PreparingLoader => "loader",
                    InstallState::Finalizing => "finish",
                    InstallState::CancelRequested | InstallState::AwaitingApproval => "other",
                };
                crate::stats::note(state, &Note::InstallFailed { step });
                // Which loader's install failed there, so a loader's own outage shows.
                if step == "loader"
                    && let Some(kind) = state
                        .instance(self.instance_id)
                        .and_then(|i| i.loader.map(|l| l.kind.as_str()))
                {
                    crate::stats::note(
                        state,
                        &Note::Event {
                            area: crate::stats::Area::InstallLoader,
                            word: kind,
                        },
                    );
                }
                // Metadata the launcher refused: why, the version's kind and its
                // loader, so a new format or rule shows without its version.
                if e.code == ErrorCode::UnsupportedVersionMetadata
                    && let Some(instance) = state.instance(self.instance_id)
                {
                    let loader = instance.loader.map_or("vanilla", |l| l.kind.as_str());
                    for (area, word) in [
                        (crate::stats::Area::MetadataReason, metadata_reason(e)),
                        (
                            crate::stats::Area::MetadataVersion,
                            version_kind(&instance.version_id),
                        ),
                        (crate::stats::Area::MetadataLoader, loader),
                    ] {
                        crate::stats::note(state, &Note::Event { area, word });
                    }
                }
                let os = crate::stats::usage::this_os();
                // Java that failed its check: why and where, so one system's antivirus
                // or a slow first start shows apart from a wrong download.
                if e.code == ErrorCode::RuntimeMismatch {
                    for (area, word) in [
                        (crate::stats::Area::JavaCheck, java_check(e)),
                        (crate::stats::Area::JavaCheckOs, os),
                    ] {
                        crate::stats::note(state, &Note::Event { area, word });
                    }
                }
                // What refused the install, or how a mod loader's installer failed.
                let why = match e.code {
                    ErrorCode::PermissionDenied => Some([
                        (crate::stats::Area::InstallDenied, install_denied(e, step)),
                        (crate::stats::Area::InstallDeniedOs, os),
                    ]),
                    ErrorCode::LoaderInstallFailed => Some([
                        (crate::stats::Area::LoaderFail, loader_fail(e)),
                        (crate::stats::Area::LoaderFailOs, os),
                    ]),
                    _ => None,
                };
                for (area, word) in why.into_iter().flatten() {
                    crate::stats::note(state, &Note::Event { area, word });
                }
                crate::stats::note(
                    state,
                    &Note::Error {
                        section: Section::Install,
                        code: e.code,
                    },
                );
            }
        }
    }

    fn invalidate_users_of(&self, corrupt: &BTreeSet<String>) {
        let state = self.state();
        for id in state.instance_ids() {
            if id == self.instance_id {
                continue;
            }
            let Ok(LockState::Complete(lock)) = reconcile::read_lock(&self.root.install_lock(id))
            else {
                continue;
            };
            if lock.artifacts.iter().any(|a| corrupt.contains(&a.path)) {
                let _ = state.update_instance(id, |i| {
                    if i.health == InstallationHealth::Ready {
                        i.health = InstallationHealth::RepairRequired;
                    }
                });
            }
        }
    }
}

#[cfg(test)]
#[cfg(unix)]
pub(crate) mod tests;

impl InstallService {
    /// About how many bytes installing this installation would add to the disk now
    /// the planned files not there yet, and its Java unpacked when it is
    /// missing. Shared files other installations already brought count as nothing.
    pub async fn size_estimate(&self, instance_id: InstanceId) -> LauncherResult<u64> {
        let state = self.host.app_state();
        let instance = state.require_instance(instance_id)?;
        let root = state.require_data_root()?;
        let java = instance
            .java_provider
            .unwrap_or_else(|| state.java_provider());
        let (game, mut runtime) = self
            .source
            .resolve(&instance.version_id, instance.loader.as_ref(), java)
            .await?;
        let need = runtime_need(&game.runtime, instance.java_major);
        if need.major != runtime.key.major {
            runtime = self.source.runtime(&need, java).await?;
        }
        let runtime_dir = crate::runtime::package_dir(&root, &runtime);
        tokio::task::spawn_blocking(move || size::missing(&root, game, &runtime, &runtime_dir))
            .await
            .map_err(|_| LauncherError::internal("Couldn’t calculate the installation’s size."))
    }

    /// The free room a download keeps on top of its files (refused below it).
    pub fn disk_reserve(&self) -> u64 {
        self.config.disk_reserve
    }
}

mod size {
    use std::path::Path;

    use super::GamePlan;
    use crate::install::plan::{self, PlannedArtifact};
    use crate::runtime::adoptium::{ArchiveFormat, RuntimePackage};
    use crate::storage::paths::DataRoot;

    /// An unpacked Java takes about this many times its archive.
    const UNPACKED: u64 = 2;
    /// About what Mojang's Java takes unpacked; its listing names no total.
    const MOJANG_JAVA: u64 = 200 * 1024 * 1024;
    /// The largest asset index read from the disk.
    const MAX_INDEX: u64 = 32 * 1024 * 1024;

    fn absent(root: &DataRoot, artifact: &PlannedArtifact) -> u64 {
        if root.path().join(&artifact.path).is_file() {
            0
        } else {
            artifact.size
        }
    }

    pub(super) fn missing(
        root: &DataRoot,
        mut game: GamePlan,
        runtime: &RuntimePackage,
        runtime_dir: &Path,
    ) -> u64 {
        let mut bytes: u64 = 0;
        let mut add = |n: u64| bytes = bytes.saturating_add(n);
        add(absent(root, &game.client));
        for artifact in game
            .libraries
            .iter()
            .chain(game.loader_files.iter())
            .chain(game.mappings.iter())
            .chain(game.logging.iter().map(|l| &l.artifact))
        {
            add(absent(root, artifact));
        }
        // The assets: counted one by one when the index is already here, else the
        // total the version names.
        let index_path = root.path().join(&game.asset_index.artifact.path);
        let index = std::fs::metadata(&index_path)
            .ok()
            .filter(|m| m.is_file() && m.len() <= MAX_INDEX)
            .and_then(|_| std::fs::read(&index_path).ok());
        match index.map(|bytes| plan::plan_assets(&mut game, &bytes)) {
            Some(Ok(())) => {
                for asset in &game.assets {
                    add(absent(root, asset));
                }
            }
            _ => {
                add(game.asset_index.artifact.size);
                add(game.asset_index.declared_total_size);
            }
        }
        if !runtime_dir.is_dir() {
            add(match runtime.archive_format {
                ArchiveFormat::App => 0,
                ArchiveFormat::MojangManifest => MOJANG_JAVA,
                ArchiveFormat::TarGz | ArchiveFormat::Zip => {
                    runtime.archive_size.saturating_mul(UNPACKED)
                }
            });
        }
        bytes
    }
}
