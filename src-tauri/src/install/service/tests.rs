//! Install/repair orchestration against the local fixture server, a synthetic
//! game plan and a fake `java` (Unix only).

use std::path::Path;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::time::Duration;

use sha1::Digest as _;

use super::*;
use crate::download::tests::{Reply, Server, content, fast_config};
use crate::install::plan::{AssetIndexPlan, LoggingPlan, PlannedArtifact, RuntimeRequirement};
use crate::runtime::adoptium::ArchiveFormat;
use crate::runtime::extract::tests::{E, tar_gz};
use crate::state::dto::BackendEvent;
use crate::state::{
    EventSink,
    dto::{MutationRequest, SettingsPatch},
};
use crate::storage::models::ArtifactRole;
use crate::storage::paths::{DataRoot, ImageType, RuntimeKey, Sha256, TargetArch, TargetOs};
use crate::validation::MemoryPolicy;

#[derive(Clone, Default)]
pub(crate) struct Events(Arc<Mutex<Vec<(String, serde_json::Value)>>>);

impl EventSink for Events {
    fn emit(&self, event: &BackendEvent) {
        lock_or(&self.0).push((event.name().to_owned(), event.payload()));
    }
}

impl Events {
    fn named(&self, name: &str) -> Vec<serde_json::Value> {
        lock_or(&self.0)
            .iter()
            .filter(|(n, _)| n == name)
            .map(|(_, p)| p.clone())
            .collect()
    }
}

pub(crate) struct FakeSource {
    pub(crate) plan: Mutex<(GamePlan, RuntimePackage)>,
    pub(crate) resolves: AtomicUsize,
    /// The runtimes asked for on their own (a switch), in order.
    pub(crate) asked: Mutex<Vec<RuntimeRequirement>>,
}

impl PlanSource for FakeSource {
    fn resolve<'a>(
        &'a self,
        _version: &'a str,
        _loader: Option<&'a crate::loader::LoaderChoice>,
        _java: crate::storage::paths::JavaProvider,
    ) -> BoxFuture<'a, LauncherResult<(GamePlan, RuntimePackage)>> {
        self.resolves.fetch_add(1, Ordering::SeqCst);
        let plan = lock_or(&self.plan).clone();
        Box::pin(async move { Ok(plan) })
    }

    fn locked<'a>(&'a self, _lock: &'a InstallLock) -> BoxFuture<'a, LauncherResult<GamePlan>> {
        let plan = lock_or(&self.plan).0.clone();
        Box::pin(async move { Ok(plan) })
    }

    fn runtime<'a>(
        &'a self,
        requirement: &'a RuntimeRequirement,
        _java: crate::storage::paths::JavaProvider,
    ) -> BoxFuture<'a, LauncherResult<RuntimePackage>> {
        self.resolves.fetch_add(1, Ordering::SeqCst);
        lock_or(&self.asked).push(requirement.clone());
        let runtime = lock_or(&self.plan).1.clone();
        Box::pin(async move { Ok(runtime) })
    }
}

pub(crate) fn sha1(bytes: &[u8]) -> Sha1 {
    Sha1::parse(&hex::encode(sha1::Sha1::digest(bytes))).unwrap()
}

type FinalInstallPlanParts = (GamePlan, RuntimePackage);

pub(crate) fn state_at(root: &DataRoot, events: Events) -> AppState {
    AppState::initialize(
        Ok(root.clone()),
        "test",
        MemoryPolicy::from_physical_bytes(16 * 1024 * 1024 * 1024),
        Box::new(events),
    )
}

pub(crate) fn create_in(state: &AppState, name: &str) -> InstanceId {
    state
        .create_instance(MutationRequest {
            request_id: Uuid::new_v4().to_string(),
            payload: crate::state::dto::CreateInstancePayload {
                liteloader: false,
                display_name: name.into(),
                version_id: "1.21.1".into(),
                loader: None,
            },
        })
        .unwrap()
        .id
}

pub(crate) struct Fixture {
    pub(crate) _dir: tempfile::TempDir,
    pub(crate) root: DataRoot,
    pub(crate) server: Server,
    pub(crate) state: Arc<AppState>,
    pub(crate) events: Events,
    pub(crate) source: Arc<FakeSource>,
    pub(crate) service: InstallService,
    pub(crate) library: Vec<u8>,
}

fn artifact(
    server: &Server,
    role: ArtifactRole,
    path: String,
    url_path: &str,
    body: &[u8],
) -> PlannedArtifact {
    server.serve(url_path, body);
    PlannedArtifact {
        role,
        path,
        url: server.url(url_path).to_string(),
        sha1: sha1(body),
        size: body.len() as u64,
        provenance: None,
    }
}

fn java_package(server: &Server, marker: &Path) -> RuntimePackage {
    let script = format!(
        "#!/bin/sh\ntouch '{}'\ncat >&2 <<'X'\n    java.specification.version = 21\n    java.version = 21.0.1\n    os.arch = amd64\nX\nfor a in \"$@\"; do echo \"ARG:$a\"; done\ninput=\ncase \"$*\" in *launcher.entry.Main*) input=$(tr \"\\000\" \"\\n\");; esac\nprintf \"%s\\n\" \"$input\" | while IFS= read -r a; do if [ -n \"$a\" ]; then echo \"ARG:$a\"; fi; done\ncase \"$* $input\" in *Hanging*) mkdir -p crash-reports; printf 'Description: Exception ticking world\\n\\njava.lang.IllegalStateException: broken\\n' > crash-reports/crash-server.txt; exec sleep 30;; *Sleeper*) exec sleep 30;; *Saver*) echo 'Sound engine started'; trap \"echo 'Saving worlds'; exit 0\" TERM; while :; do sleep 0.05; done;; *Failing*) exit 3;; *Crashing*) echo 'Exception in thread \"main\" java.lang.OutOfMemoryError: Java heap space'; exit 1;; *ModError*) mkdir -p crash-reports; printf 'Description: Mod loading error has occurred\\n\\nMod jeresources requires jei 15.2.0 or above\\n' > crash-reports/crash-fml.txt; exit 0;; *Asking*) echo 'zip END header not found'; while true; do printf 'y/n: \\n'; done;; esac\n",
        marker.display()
    );
    let bytes = tar_gz(&[
        E::Dir("jre/"),
        E::File("jre/bin/java", script.as_bytes(), 0o755),
        E::File("jre/lib/modules", b"modules", 0o644),
    ]);
    server.serve("/jre.tar.gz", &bytes);
    RuntimePackage {
        provider: "temurin".into(),
        key: RuntimeKey {
            provider: crate::storage::paths::JavaProvider::Temurin,
            os: TargetOs::Linux,
            arch: TargetArch::X64,
            major: 21,
            image_type: ImageType::Jre,
            archive_sha256: Sha256::parse(&hex::encode(sha2::Sha256::digest(&bytes))).unwrap(),
        },
        release_name: "jdk-21.0.1+1".into(),
        openjdk_version: "21.0.1+1".into(),
        archive_name: "jre.tar.gz".into(),
        archive_url: server.url("/jre.tar.gz").to_string(),
        archive_size: bytes.len() as u64,
        archive_format: ArchiveFormat::TarGz,
        jdk_fallback: false,
    }
}

impl Fixture {
    pub(crate) async fn new() -> Self {
        Self::new_after(|_, _| {}).await
    }

    /// `before` runs on the data directory before this fixture's app state
    /// takes the DATA_ROOT lock, e.g. to simulate an earlier process.
    pub(crate) async fn new_after(before: impl FnOnce(&DataRoot, FinalInstallPlanParts)) -> Self {
        let dir = tempfile::tempdir().unwrap();
        let root = DataRoot::new(dir.path().join("data")).unwrap();
        let server = Server::start().await;
        let library = content(1, 50_000);
        let client = content(2, 80_000);
        let (a1, a2) = (content(3, 300), content(4, 400));
        let index = serde_json::json!({"objects": {
            "minecraft/sounds/a.ogg": {"hash": sha1(&a1).to_string(), "size": a1.len()},
            "minecraft/lang/b.json": {"hash": sha1(&a2).to_string(), "size": a2.len()},
        }})
        .to_string()
        .into_bytes();
        let log = b"<Configuration/>".to_vec();
        let lib = artifact(
            &server,
            ArtifactRole::Library,
            format!("shared/libraries/{}/artifact.jar", sha1(&library)),
            "/lib.jar",
            &library,
        );
        let client_a = artifact(
            &server,
            ArtifactRole::Client,
            format!("shared/clients/{}/client.jar", sha1(&client)),
            "/client.jar",
            &client,
        );
        let index_a = artifact(
            &server,
            ArtifactRole::AssetIndex,
            format!("metadata/asset-indexes/{}.json", sha1(&index)),
            "/index.json",
            &index,
        );
        let log_a = artifact(
            &server,
            ArtifactRole::LoggingConfig,
            format!("shared/logging/{}/client-1.21.2.xml", sha1(&log)),
            "/log.xml",
            &log,
        );
        let assets = [a1, a2]
            .iter()
            .enumerate()
            .map(|(i, body)| {
                let hash = sha1(body).to_string();
                artifact(
                    &server,
                    ArtifactRole::AssetObject,
                    format!("shared/assets/objects/{}/{hash}", &hash[..2]),
                    &format!("/asset{i}"),
                    body,
                )
            })
            .collect();
        let marker = dir.path().join("java-ran");
        let runtime = java_package(&server, &marker);
        let game = GamePlan {
            version_id: "1.21.1".into(),
            version_type: "release".into(),
            descriptor_url: "https://piston-meta.mojang.com/v1/packages/x/1.21.1.json".into(),
            descriptor_sha1: Sha1::parse("499680d659b7a0ccb2fa9a809c345c5baf2ace7d").unwrap(),
            main_class: "net.minecraft.client.main.Main".into(),
            classpath: vec![lib.path.clone(), client_a.path.clone()],
            client: client_a,
            libraries: vec![lib],
            asset_index: AssetIndexPlan {
                id: SafeName::parse("17").unwrap(),
                artifact: index_a,
                declared_total_size: 700,
            },
            assets,
            asset_layout: crate::install::plan::AssetLayout::Modern,
            natives: Vec::new(),
            logging: Some(LoggingPlan {
                id: SafeName::parse("client-1.21.2.xml").unwrap(),
                argument: "-Dlog4j.configurationFile=${path}".into(),
                artifact: log_a,
            }),
            jvm_arguments: vec![
                "-Djava.library.path=${natives_directory}".into(),
                "-Djna.tmpdir=${natives_directory}/jna".into(),
                "-cp".into(),
                "${classpath}".into(),
            ],
            game_arguments: [
                "--username",
                "${auth_player_name}",
                "--version",
                "${version_name}",
                "--gameDir",
                "${game_directory}",
                "--accessToken",
                "${auth_access_token}",
                "--width",
                "${resolution_width}",
            ]
            .map(String::from)
            .to_vec(),
            runtime: RuntimeRequirement {
                major: 21,
                os: TargetOs::Linux,
                arch: TargetArch::X64,
                component: None,
            },
            mappings: None,
            loader_files: Vec::new(),
            loader: None,
            jar_mods: None,
            game_files: Vec::new(),
        };
        before(&root, (game.clone(), runtime.clone()));
        let events = Events::default();
        let state = Arc::new(state_at(&root, events.clone()));
        let source = Arc::new(FakeSource {
            plan: Mutex::new((game, runtime)),
            resolves: AtomicUsize::new(0),
            asked: Mutex::new(Vec::new()),
        });
        let service = InstallService::new(
            Arc::new(Arc::clone(&state)),
            Arc::clone(&source) as Arc<dyn PlanSource>,
            HttpTransport::loopback(),
            fast_config(),
        );
        Self {
            _dir: dir,
            root,
            server,
            state,
            events,
            source,
            service,
            library,
        }
    }

    pub(crate) fn create(&self, name: &str) -> InstanceId {
        create_in(&self.state, name)
    }

    pub(crate) async fn wait(&self, operation_id: &str) -> OperationResult {
        // A bound by the clock, not by turns: on a busy test machine an install
        // with its Java check can take many seconds.
        let deadline = std::time::Instant::now() + Duration::from_secs(60);
        while std::time::Instant::now() < deadline {
            if let Some(result) = self.state.operation_result(operation_id) {
                return result;
            }
            tokio::time::sleep(Duration::from_millis(10)).await;
        }
        panic!("operation did not finish");
    }

    pub(crate) async fn run(&self, kind: OperationKind, id: InstanceId) -> OperationResult {
        let started = self
            .service
            .start(&Uuid::new_v4().to_string(), kind, id)
            .unwrap();
        self.wait(&started.operation_id).await
    }

    pub(crate) fn library_path(&self) -> std::path::PathBuf {
        self.root.path().join(format!(
            "shared/libraries/{}/artifact.jar",
            sha1(&self.library)
        ))
    }
}

#[tokio::test(flavor = "multi_thread")]
async fn fresh_install_commits_lock_then_summary_and_second_instance_reuses() {
    let f = Fixture::new().await;
    let a = f.create("A");
    let result = f.run(OperationKind::Install, a).await;
    assert_eq!(result.outcome, Outcome::Succeeded, "{:?}", result.error);
    assert_eq!(
        result.downloaded_files, 7,
        "6 game files and the Java archive"
    );

    let lock = match reconcile::read_lock(&f.root.install_lock(a)).unwrap() {
        LockState::Complete(lock) => lock,
        other => panic!("{other:?}"),
    };
    assert_eq!(lock.artifacts.len(), 6);
    assert_eq!(lock.runtime.major, 21);
    let instance = f.state.instance(a).unwrap();
    assert_eq!(instance.health, InstallationHealth::Ready);
    assert_eq!(instance.manifest_sha1, Some(lock.descriptor.sha1.clone()));
    assert!(
        f.root.path().join("shared/assets/indexes/17.json").exists(),
        "index projected"
    );
    assert!(f.state.activity().current().is_none(), "permit released");

    // Progress was published; exactly one terminal event.
    let progress = f.events.named("operation_progress");
    assert!(progress.iter().any(|p| p["phase"] == "downloading"));
    assert!(progress.iter().any(|p| p["phase"] == "extracting_runtime"));
    assert!(progress.iter().any(|p| p["phase"] == "finalizing"));
    assert_eq!(f.events.named("operation_finished").len(), 1);
    assert!(f.state.snapshot().operation_progress.is_none());

    // MV01: a second instance of the same version transfers nothing.
    let b = f.create("B");
    let result = f.run(OperationKind::Install, b).await;
    assert_eq!(result.outcome, Outcome::Succeeded);
    assert_eq!((result.downloaded_files, result.network_bytes), (0, 0));
    assert_eq!(f.server.hits("/jre.tar.gz"), 1, "verified runtime reused");
    assert_ne!(f.root.game_dir(a), f.root.game_dir(b));
}

#[tokio::test(flavor = "multi_thread")]
async fn cancelled_install_resumes_with_the_frozen_plan_and_kept_files() {
    let f = Fixture::new().await;
    let library = f.library.clone();
    f.server.route("/lib.jar", move |n| {
        if n == 0 {
            Reply::Stall {
                body: library.clone(),
                first: 100,
                wait: Duration::from_secs(30),
            }
        } else {
            Reply::Body(library.clone())
        }
    });
    let a = f.create("A");
    let started = f
        .service
        .start(&Uuid::new_v4().to_string(), OperationKind::Install, a)
        .unwrap();
    while f.server.hits("/lib.jar") == 0 {
        tokio::time::sleep(Duration::from_millis(10)).await;
    }
    tokio::time::sleep(Duration::from_millis(200)).await;
    let ack = f.service.cancel(&started.operation_id).unwrap();
    assert_eq!(ack.state, "cancel_requested");
    let result = f.wait(&started.operation_id).await;
    assert_eq!(result.outcome, Outcome::Cancelled);
    assert_eq!(
        f.service.cancel(&started.operation_id).unwrap().state,
        "cancelled"
    );
    let instance = f.state.instance(a).unwrap();
    assert_eq!(
        instance.health,
        InstallationHealth::NotInstalled,
        "never ready"
    );
    assert_eq!(instance.last_result.unwrap().outcome, Outcome::Cancelled);
    assert!(!f.root.install_lock(a).exists());
    let client_hits = f.server.hits("/client.jar");
    assert_eq!(client_hits, 1, "client finished before the cancel");

    // The catalog would now give another plan; the retry keeps the frozen one.
    lock_or(&f.source.plan).0.main_class = "changed.Main".into();
    let result = f.run(OperationKind::Install, a).await;
    assert_eq!(result.outcome, Outcome::Succeeded, "{:?}", result.error);
    assert_eq!(f.source.resolves.load(Ordering::SeqCst), 1);
    assert_eq!(
        f.server.hits("/client.jar"),
        client_hits,
        "verified file not fetched again"
    );
    assert!(result.reused_files >= 1);
}

#[tokio::test(flavor = "multi_thread")]
async fn repair_replaces_one_file_and_keeps_user_data_identical() {
    let f = Fixture::new().await;
    let a = f.create("A");
    assert_eq!(
        f.run(OperationKind::Install, a).await.outcome,
        Outcome::Succeeded
    );
    let game = f.root.game_dir(a);
    std::fs::create_dir_all(game.join("saves/World/region")).unwrap();
    let sentinels = [
        (game.join("saves/World/level.dat"), content(9, 4096)),
        (game.join("saves/World/region/r.0.0.mca"), content(10, 8192)),
        (game.join("options.txt"), b"fov:90\n".to_vec()),
    ];
    for (path, bytes) in &sentinels {
        std::fs::write(path, bytes).unwrap();
    }
    std::fs::write(f.library_path(), b"corrupted").unwrap();

    let result = f.run(OperationKind::Repair, a).await;
    assert_eq!(result.outcome, Outcome::Succeeded, "{:?}", result.error);
    assert_eq!(result.downloaded_files, 1, "only the damaged file");
    assert_eq!(
        f.server.hits("/jre.tar.gz"),
        1,
        "verified runtime not rebuilt"
    );
    assert_eq!(std::fs::read(f.library_path()).unwrap(), f.library);
    for (path, bytes) in &sentinels {
        assert_eq!(&std::fs::read(path).unwrap(), bytes, "{}", path.display());
    }
    assert_eq!(
        f.state.instance(a).unwrap().health,
        InstallationHealth::Ready
    );
}

#[tokio::test(flavor = "multi_thread")]
async fn failed_repair_of_shared_corruption_invalidates_every_user() {
    let f = Fixture::new().await;
    let (a, b) = (f.create("A"), f.create("B"));
    assert_eq!(
        f.run(OperationKind::Install, a).await.outcome,
        Outcome::Succeeded
    );
    assert_eq!(
        f.run(OperationKind::Install, b).await.outcome,
        Outcome::Succeeded
    );
    std::fs::write(f.library_path(), b"corrupted").unwrap();
    f.server.route("/lib.jar", |_| Reply::Status(404, vec![]));

    let result = f.run(OperationKind::Repair, a).await;
    assert_eq!(result.outcome, Outcome::Failed);
    assert_eq!(
        f.state.instance(a).unwrap().health,
        InstallationHealth::RepairRequired
    );
    assert_eq!(
        f.state.instance(b).unwrap().health,
        InstallationHealth::RepairRequired
    );
    assert!(f.root.install_lock(b).exists(), "locks stay immutable");
}

#[tokio::test(flavor = "multi_thread")]
async fn permits_requests_and_cancellation_are_explicit() {
    let f = Fixture::new().await;
    let library = f.library.clone();
    f.server.route("/lib.jar", move |_| Reply::Stall {
        body: library.clone(),
        first: 10,
        wait: Duration::from_secs(30),
    });
    let (a, b) = (f.create("A"), f.create("B"));
    let request_id = Uuid::new_v4().to_string();
    let first = f
        .service
        .start(&request_id, OperationKind::Install, a)
        .unwrap();
    // The same request again is the same operation; reuse for another is refused.
    assert_eq!(
        f.service
            .start(&request_id, OperationKind::Install, a)
            .unwrap(),
        first
    );
    assert_eq!(
        f.service
            .start(&request_id, OperationKind::Install, b)
            .unwrap_err()
            .code,
        ErrorCode::RequestIdConflict
    );
    let busy = f
        .service
        .start(&Uuid::new_v4().to_string(), OperationKind::Install, b)
        .unwrap_err();
    assert_eq!(busy.code, ErrorCode::AppBusy);
    assert_eq!(
        busy.operation_id.as_deref(),
        Some(first.operation_id.as_str())
    );
    assert_eq!(
        f.service.cancel("unknown").unwrap_err().code,
        ErrorCode::OperationNotFound
    );
    f.service.cancel(&first.operation_id).unwrap();
    assert_eq!(
        f.wait(&first.operation_id).await.outcome,
        Outcome::Cancelled
    );
    assert_eq!(f.events.named("operation_finished").len(), 1);
}

#[tokio::test(flavor = "multi_thread")]
async fn crash_during_install_is_reported_and_resumed() {
    let instance = Arc::new(Mutex::new(None));
    let slot = Arc::clone(&instance);
    let f = Fixture::new_after(move |root, (game, runtime)| {
        // An earlier process created the instance, froze a plan and died
        // mid-download, leaving a running receipt and a partial file.
        let earlier = state_at(root, Events::default());
        let a = create_in(&earlier, "A");
        drop(earlier);
        let crashed = Uuid::new_v4();
        let plan = FinalInstallPlan {
            instance_id: a,
            game,
            runtime,
        };
        JobReceipt::start(root, crashed, OperationKind::Install, Some(a), Some(plan)).unwrap();
        let part = root.download_part(crashed, "sha1", "00");
        std::fs::create_dir_all(part.parent().unwrap()).unwrap();
        std::fs::write(&part, b"partial").unwrap();
        *lock_or(&slot) = Some(a);
    })
    .await;
    let a = lock_or(&instance).unwrap();
    let snapshot = f.state.snapshot();
    assert_eq!(snapshot.recent_operations[0].outcome, Outcome::Interrupted);
    let recorded = f.state.instance(a).unwrap();
    assert_eq!(recorded.last_result.unwrap().outcome, Outcome::Interrupted);
    assert_eq!(recorded.health, InstallationHealth::NotInstalled);
    assert!(
        !f.root.downloads_dir().exists(),
        "staging removed at startup"
    );

    // The frozen plan is used; nothing is resolved again.
    let result = f.run(OperationKind::Install, a).await;
    assert_eq!(result.outcome, Outcome::Succeeded, "{:?}", result.error);
    assert_eq!(f.source.resolves.load(Ordering::SeqCst), 0);
}

#[test]
fn asset_index_projection_follows_the_selected_hash() {
    let dir = tempfile::tempdir().unwrap();
    let root = DataRoot::new(dir.path().to_path_buf()).unwrap();
    let id = SafeName::parse("17").unwrap();
    let (a, b) = (
        b"{\"objects\":{\"a\":1}}".to_vec(),
        b"{\"objects\":{\"b\":2}}".to_vec(),
    );
    for bytes in [&a, &b] {
        let path = root.asset_index_source(&sha1(bytes));
        std::fs::create_dir_all(path.parent().unwrap()).unwrap();
        std::fs::write(path, bytes).unwrap();
    }
    for bytes in [&a, &b, &a] {
        lock::project_asset_index(&root, &id, &sha1(bytes)).unwrap();
        assert_eq!(
            &std::fs::read(root.asset_index_projection(&id)).unwrap(),
            bytes
        );
    }
    // Both immutable sources are untouched.
    assert_eq!(
        std::fs::read(root.asset_index_source(&sha1(&a))).unwrap(),
        a
    );
    assert_eq!(
        std::fs::read(root.asset_index_source(&sha1(&b))).unwrap(),
        b
    );
    // A damaged source is not projected.
    std::fs::write(root.asset_index_source(&sha1(&b)), b"x").unwrap();
    assert_eq!(
        lock::project_asset_index(&root, &id, &sha1(&b))
            .unwrap_err()
            .code,
        ErrorCode::RepairRequired
    );
}

/// Regression: a frozen plan for a real release is about 1.6 MB and was once set
/// aside as corrupt by the 1 MiB app-document limit, losing the frozen plan.
#[tokio::test]
async fn large_frozen_plans_survive_a_reload() {
    let f = Fixture::new().await;
    let a = f.create("A");
    let (mut game, runtime) = lock_or(&f.source.plan).clone();
    let template = game.assets[0].clone();
    game.assets = (0..6000)
        .map(|i| PlannedArtifact {
            path: format!("shared/assets/objects/ab/{i:040}"),
            provenance: Some(format!("minecraft/sounds/ambient/cave/cave{i}.ogg")),
            ..template.clone()
        })
        .collect();
    let plan = FinalInstallPlan {
        instance_id: a,
        game,
        runtime,
    };
    JobReceipt::start(
        &f.root,
        Uuid::new_v4(),
        OperationKind::Install,
        Some(a),
        Some(plan.clone()),
    )
    .unwrap();
    let file = std::fs::read_dir(f.root.jobs_dir())
        .unwrap()
        .next()
        .unwrap()
        .unwrap()
        .path();
    assert!(std::fs::metadata(&file).unwrap().len() > 1024 * 1024);
    assert_eq!(receipt::resumable_plan(&f.root, a).unwrap(), Some(plan));
    assert!(file.exists(), "not set aside");
}

/// Only a recent stop is taken up with its frozen plan: a failed try, or one stopped
/// more than a day ago, plans anew.
#[tokio::test]
async fn only_a_recent_stop_keeps_its_frozen_plan() {
    let f = Fixture::new().await;
    let a = f.create("A");
    let (game, runtime) = lock_or(&f.source.plan).clone();
    let plan = FinalInstallPlan {
        instance_id: a,
        game,
        runtime,
    };
    let receipt = JobReceipt::start(
        &f.root,
        Uuid::new_v4(),
        OperationKind::Install,
        Some(a),
        Some(plan.clone()),
    )
    .unwrap();
    let file = f.root.jobs_dir().join(format!("{}.json", receipt.job_id));
    let set = |key: &str, value: serde_json::Value| {
        let mut json: serde_json::Value =
            serde_json::from_slice(&std::fs::read(&file).unwrap()).unwrap();
        json[key] = value;
        std::fs::write(&file, serde_json::to_vec(&json).unwrap()).unwrap();
    };
    set("state", serde_json::json!("cancelled"));
    assert_eq!(receipt::resumable_plan(&f.root, a).unwrap(), Some(plan));
    set("state", serde_json::json!("failed"));
    assert_eq!(receipt::resumable_plan(&f.root, a).unwrap(), None);
    set("state", serde_json::json!("cancelled"));
    set(
        "createdAt",
        serde_json::json!((Utc::now() - chrono::Duration::hours(25)).to_rfc3339()),
    );
    assert_eq!(receipt::resumable_plan(&f.root, a).unwrap(), None);
}

#[tokio::test(flavor = "multi_thread")]
async fn repair_switches_the_runtime_provider_the_user_chose() {
    use crate::storage::paths::JavaProvider;
    let f = Fixture::new().await;
    let a = f.create("A");
    assert_eq!(
        f.run(OperationKind::Install, a).await.outcome,
        Outcome::Succeeded
    );
    let installed = f.state.instance(a).unwrap().java.unwrap();
    assert_eq!(installed.provider, JavaProvider::Temurin);
    // The same provider changes nothing; another one waits for a repair.
    let choose = |provider| {
        f.state.set_instance_java(
            MutationRequest {
                request_id: Uuid::new_v4().to_string(),
                payload: crate::state::dto::SetInstanceJavaPayload {
                    instance_id: a,
                    java: crate::state::dto::JavaChoice::Managed { provider },
                    jvm_arguments: String::new(),
                    accept_issues: false,
                },
            },
            None,
        )
    };
    assert_eq!(choose(JavaProvider::Temurin).unwrap().java_provider, None);
    assert_eq!(
        choose(JavaProvider::Mojang).unwrap().java_provider,
        Some(JavaProvider::Mojang)
    );
    let before = match reconcile::read_lock(&f.root.install_lock(a)).unwrap() {
        LockState::Complete(lock) => lock,
        other => panic!("{other:?}"),
    };
    let resolves = f.source.resolves.load(Ordering::SeqCst);
    assert_eq!(
        f.run(OperationKind::Repair, a).await.outcome,
        Outcome::Succeeded
    );
    assert_eq!(f.source.resolves.load(Ordering::SeqCst), resolves + 1);
    let after = match reconcile::read_lock(&f.root.install_lock(a)).unwrap() {
        LockState::Complete(lock) => lock,
        other => panic!("{other:?}"),
    };
    assert!(
        after.validated_at > before.validated_at,
        "the lock was rewritten"
    );
    assert_eq!(after.artifacts, before.artifacts);
    let instance = f.state.instance(a).unwrap();
    assert_eq!(instance.java_provider, None, "the choice is now recorded");
    assert_eq!(instance.health, InstallationHealth::Ready);
    let journal: String = f
        .state
        .console()
        .read(0)
        .entries
        .iter()
        .map(|e| format!("{}\n", e.text))
        .collect();
    assert!(
        journal.contains("Switching Java to temurin 21"),
        "{journal}"
    );
    // Mojang publishes nothing in this fixture, so the console says so.
    assert!(journal.contains("Mojang publishes no Java"), "{journal}");
    // Without a new choice, a repair keeps the locked runtime.
    assert_eq!(
        f.run(OperationKind::Repair, a).await.outcome,
        Outcome::Succeeded
    );
    assert_eq!(f.source.resolves.load(Ordering::SeqCst), resolves + 1);
}

#[tokio::test(flavor = "multi_thread")]
async fn a_java_chosen_for_mods_is_put_in_by_a_repair_and_kept() {
    let f = Fixture::new().await;
    let a = f.create("A");
    assert_eq!(
        f.run(OperationKind::Install, a).await.outcome,
        Outcome::Succeeded
    );
    let declared = lock_or(&f.source.plan).0.runtime.clone();
    assert_eq!(declared.major, 21);
    // Nothing chosen: a repair keeps the locked runtime.
    assert_eq!(
        f.run(OperationKind::Repair, a).await.outcome,
        Outcome::Succeeded
    );
    assert!(lock_or(&f.source.asked).is_empty());
    let choose = |major| {
        f.state.use_launcher_java(MutationRequest {
            request_id: Uuid::new_v4().to_string(),
            payload: crate::state::dto::UseLauncherJavaPayload {
                instance_id: a,
                major,
            },
        })
    };
    assert_eq!(choose(Some(25)).unwrap().java_major, Some(25));
    assert_eq!(
        f.run(OperationKind::Repair, a).await.outcome,
        Outcome::Succeeded
    );
    // Java 25 of no Mojang component: the provider picks one of that major.
    let asked = lock_or(&f.source.asked).clone();
    assert_eq!(
        asked,
        [RuntimeRequirement {
            major: 25,
            component: None,
            ..declared.clone()
        }]
    );
    // The choice stays with the installation: a later repair keeps it.
    assert_eq!(f.state.instance(a).unwrap().java_major, Some(25));
}

#[tokio::test(flavor = "multi_thread")]
async fn requests_wait_in_the_queue_and_start_in_order() {
    let f = Fixture::new().await;
    let (a, b) = (f.create("A"), f.create("B"));
    // A game holds the permit: both installs wait.
    let game = f
        .state
        .activity()
        .try_acquire(OperationKind::Launch, None, "run-1")
        .unwrap();
    let first = f
        .service
        .enqueue(&Uuid::new_v4().to_string(), OperationKind::Install, a)
        .unwrap();
    let second = f
        .service
        .enqueue(&Uuid::new_v4().to_string(), OperationKind::Install, b)
        .unwrap();
    assert!(first.queued && second.queued);
    assert_eq!(
        f.service
            .enqueue(&Uuid::new_v4().to_string(), OperationKind::Repair, a)
            .unwrap_err()
            .code,
        ErrorCode::InstanceBusy,
        "one entry per installation"
    );
    let queue: Vec<InstanceId> = f.state.queue().iter().map(|q| q.instance_id).collect();
    assert_eq!(queue, [a, b]);
    f.service.start_queued();
    assert_eq!(f.state.queue().len(), 2, "nothing starts beside the game");

    // A queued request can be removed.
    assert!(f.service.dequeue(&second.operation_id));
    assert!(!f.service.dequeue(&second.operation_id));
    drop(game);

    f.service.start_queued();
    assert!(f.state.queue().is_empty());
    let running = f.state.activity().current().unwrap();
    assert_eq!(running.instance_id, Some(a));
    let result = f.wait(&running.operation_id).await;
    assert_eq!(result.outcome, Outcome::Succeeded);
    assert_eq!(
        f.state.instance(b).unwrap().health,
        InstallationHealth::NotInstalled
    );

    // With nothing running, a request starts at once.
    let started = f
        .service
        .enqueue(&Uuid::new_v4().to_string(), OperationKind::Install, b)
        .unwrap();
    assert!(!started.queued);
    assert_eq!(
        f.wait(&started.operation_id).await.outcome,
        Outcome::Succeeded
    );
}

#[tokio::test(flavor = "multi_thread")]
async fn requests_at_the_same_moment_both_stay_in_the_queue() {
    let f = Fixture::new().await;
    let _game = f
        .state
        .activity()
        .try_acquire(OperationKind::Launch, None, "run-1")
        .unwrap();
    for round in 0..20 {
        let ids: Vec<InstanceId> = (0..4).map(|n| f.create(&format!("R{round}-{n}"))).collect();
        let barrier = std::sync::Barrier::new(ids.len());
        std::thread::scope(|scope| {
            for &id in &ids {
                let (service, barrier) = (&f.service, &barrier);
                scope.spawn(move || {
                    barrier.wait();
                    let started = service
                        .enqueue(&Uuid::new_v4().to_string(), OperationKind::Install, id)
                        .unwrap();
                    assert!(started.queued);
                });
            }
        });
        let queued: Vec<InstanceId> = f.state.queue().iter().map(|q| q.instance_id).collect();
        for id in &ids {
            assert!(
                queued.contains(id),
                "round {round}: a queued request was lost"
            );
        }
        for entry in f.state.queue() {
            assert!(f.service.dequeue(&entry.queue_id));
        }
    }
}

#[tokio::test(flavor = "multi_thread")]
async fn progress_names_the_files_being_downloaded() {
    let f = Fixture::new().await;
    let a = f.create("A");
    assert_eq!(
        f.run(OperationKind::Install, a).await.outcome,
        Outcome::Succeeded
    );
    let names: Vec<String> = f
        .events
        .named("operation_progress")
        .iter()
        .flat_map(|p| {
            p["currentFiles"]
                .as_array()
                .cloned()
                .unwrap_or_default()
                .into_iter()
                .filter_map(|n| n.as_str().map(str::to_owned))
        })
        .collect();
    assert!(names.iter().all(|n| !n.contains('/')), "{names:?}");
}

/// The first progress that waits for the user's answer.
async fn awaiting_approval(f: &Fixture) -> serde_json::Value {
    for _ in 0..500 {
        if let Some(p) = f
            .events
            .named("operation_progress")
            .into_iter()
            .find(|p| p["phase"] == "awaiting_approval")
        {
            return p;
        }
        tokio::time::sleep(Duration::from_millis(10)).await;
    }
    panic!("no download waited for approval");
}

#[tokio::test(flavor = "multi_thread")]
async fn metered_downloads_wait_until_the_user_allows_or_declines() {
    let f = Fixture::new().await;
    f.state
        .set_app_settings(MutationRequest {
            request_id: Uuid::new_v4().to_string(),
            payload: SettingsPatch {
                metered: Some(true),
                // Ask before every download.
                metered_warn_mib: Some(0),
                ..SettingsPatch::default()
            },
        })
        .unwrap();
    let a = f.create("A");
    let started = f
        .service
        .start(&Uuid::new_v4().to_string(), OperationKind::Install, a)
        .unwrap();
    let waiting = awaiting_approval(&f).await;
    let approval = &waiting["approval"];
    assert_eq!(approval["reason"], "large");
    assert!(approval["bytes"].as_u64().unwrap() > 0);
    assert!(approval["files"].as_u64().unwrap() > 0);
    // Nothing is downloaded before the answer.
    assert!(!f.library_path().exists());
    assert_eq!(
        f.service
            .answer_download("not-this-one", true)
            .unwrap_err()
            .code,
        ErrorCode::OperationNotFound
    );
    f.service
        .answer_download(&started.operation_id, true)
        .unwrap();
    let result = f.wait(&started.operation_id).await;
    assert_eq!(result.outcome, Outcome::Succeeded, "{:?}", result.error);

    // Declining cancels the operation and downloads nothing.
    std::fs::remove_file(f.library_path()).unwrap();
    let before = f.events.named("operation_progress").len();
    let repair = f
        .service
        .start(&Uuid::new_v4().to_string(), OperationKind::Repair, a)
        .unwrap();
    for _ in 0..500 {
        if f.events.named("operation_progress")[before..]
            .iter()
            .any(|p| p["phase"] == "awaiting_approval")
        {
            break;
        }
        tokio::time::sleep(Duration::from_millis(10)).await;
    }
    f.service
        .answer_download(&repair.operation_id, false)
        .unwrap();
    let declined = f.wait(&repair.operation_id).await;
    assert_eq!(declined.outcome, Outcome::Cancelled);
    assert!(!f.library_path().exists());
}

#[tokio::test(flavor = "multi_thread")]
async fn offline_requests_wait_in_the_queue_until_the_connection_returns() {
    use crate::state::dto::NetworkStatus;
    let f = Fixture::new().await;
    let a = f.create("A");
    f.state.set_network(NetworkStatus::Offline);
    let started = f
        .service
        .enqueue(&Uuid::new_v4().to_string(), OperationKind::Install, a)
        .unwrap();
    assert!(started.queued, "nothing runs, but there is no connection");
    f.service.start_queued();
    assert!(f.state.activity().current().is_none());
    assert_eq!(f.state.queue().len(), 1);

    f.state.set_network(NetworkStatus::Online);
    f.service.start_queued();
    assert!(f.state.queue().is_empty());
    let running = f.state.activity().current().expect("started");
    assert_eq!(
        f.wait(&running.operation_id).await.outcome,
        Outcome::Succeeded
    );
}

#[tokio::test(flavor = "multi_thread")]
async fn an_install_cut_off_for_long_goes_on_when_the_connection_returns() {
    use crate::state::dto::NetworkStatus;
    let f = Fixture::new().await;
    let a = f.create("A");
    // The line breaks under the file, and the launcher knows why.
    let broken = |_| Reply::Short {
        declared: 50_000,
        body: vec![1; 10],
    };
    f.server.route("/lib.jar", broken);
    f.state.set_network(NetworkStatus::Offline);
    assert_eq!(
        f.run(OperationKind::Install, a).await.outcome,
        Outcome::Failed
    );
    for _ in 0..100 {
        if !f.state.queue().is_empty() {
            break;
        }
        tokio::time::sleep(Duration::from_millis(20)).await;
    }
    assert_eq!(f.state.queue().len(), 1, "asked for again by itself");

    let library = f.library.clone();
    f.server
        .route("/lib.jar", move |_| Reply::Body(library.clone()));
    f.state.set_network(NetworkStatus::Online);
    f.service.start_queued();
    assert!(f.state.queue().is_empty());
    let running = f.state.activity().current().expect("started");
    assert_eq!(
        f.wait(&running.operation_id).await.outcome,
        Outcome::Succeeded
    );
    assert!(f.state.queue().is_empty());

    // A failure with the internet there is the player's to retry.
    std::fs::write(f.library_path(), b"corrupted").unwrap();
    f.server.route("/lib.jar", broken);
    assert_eq!(
        f.run(OperationKind::Repair, a).await.outcome,
        Outcome::Failed
    );
    tokio::time::sleep(Duration::from_millis(100)).await;
    assert!(f.state.queue().is_empty());
}

fn active_entry(operation_id: &str) -> Active {
    Active {
        operation_id: operation_id.to_owned(),
        cancel: CancelToken::new(),
        progress: Arc::new(Mutex::new(ProgressUpdate {
            operation_id: operation_id.to_owned(),
            instance_id: None,
            kind: OperationKind::Install,
            phase: InstallState::Resolving,
            downloaded_bytes: 0,
            total_download_bytes: None,
            verified_files: 0,
            total_files: None,
            bytes_per_second: None,
            current_files: Vec::new(),
            approval: None,
        })),
        gate: Arc::new(Gate::default()),
    }
}

#[test]
fn a_finished_operation_clears_only_its_own_active_entry() {
    // The next operation took the slot between the permit's release and the clear.
    let slot = Mutex::new(Some(active_entry("next")));
    clear_active(&slot, "finished");
    assert_eq!(
        lock_or(&slot)
            .as_ref()
            .map(|entry| entry.operation_id.as_str()),
        Some("next")
    );
    clear_active(&slot, "next");
    assert!(lock_or(&slot).is_none());
    clear_active(&slot, "next");
    assert!(lock_or(&slot).is_none());
}

type PrepareFn = Box<
    dyn Fn(PrepareContext<'_>) -> LauncherResult<Option<PreparedInstance>> + Send + Sync + 'static,
>;

struct HookState {
    state: Arc<AppState>,
    prepare: Mutex<Option<PrepareFn>>,
    launched: Arc<Mutex<Vec<InstanceId>>>,
    /// What a look at the connection finds.
    found: crate::state::dto::NetworkStatus,
}

impl StateAccess for HookState {
    fn app_state(&self) -> &AppState {
        &self.state
    }

    fn prepare_instance<'a>(
        &'a self,
        ctx: PrepareContext<'a>,
    ) -> BoxFuture<'a, LauncherResult<Option<PreparedInstance>>> {
        let out = match lock_or(&self.prepare).as_ref() {
            Some(f) => f(ctx),
            None => Ok(None),
        };
        Box::pin(async move { out })
    }

    fn launch_after_install(&self, instance_id: InstanceId) {
        lock_or(&self.launched).push(instance_id);
    }

    fn look_at_connection(&self) -> BoxFuture<'_, ()> {
        self.state.set_network(self.found);
        Box::pin(async {})
    }
}

/// The install ends before the launcher has noticed that the internet is gone: it looks,
/// and only then decides whose turn it is to try again.
#[tokio::test(flavor = "multi_thread")]
async fn an_install_that_ends_first_looks_at_the_connection() {
    use crate::state::dto::NetworkStatus;
    for found in [NetworkStatus::Offline, NetworkStatus::Online] {
        let f = Fixture::new().await;
        let a = f.create("A");
        f.server.route("/lib.jar", |_| Reply::Short {
            declared: 50_000,
            body: vec![1; 10],
        });
        f.state.set_network(NetworkStatus::Online);
        let service = InstallService::new(
            Arc::new(HookState {
                state: Arc::clone(&f.state),
                prepare: Mutex::new(None),
                launched: Arc::default(),
                found,
            }),
            Arc::clone(&f.source) as Arc<dyn PlanSource>,
            HttpTransport::loopback(),
            fast_config(),
        );
        let started = service
            .start(&Uuid::new_v4().to_string(), OperationKind::Install, a)
            .unwrap();
        let ended = f.wait(&started.operation_id).await;
        assert_eq!(ended.outcome, Outcome::Failed);
        let offline = found == NetworkStatus::Offline;
        for _ in 0..if offline { 100 } else { 5 } {
            if !f.state.queue().is_empty() {
                break;
            }
            tokio::time::sleep(Duration::from_millis(20)).await;
        }
        assert_eq!(f.state.queue().len(), usize::from(offline));
    }
}

#[tokio::test(flavor = "multi_thread")]
async fn prepare_instance_runs_before_game_install_merges_stats_and_launches() {
    let f = Fixture::new().await;
    let launched = Arc::new(Mutex::new(Vec::new()));
    let host = Arc::new(HookState {
        state: Arc::clone(&f.state),
        prepare: Mutex::new(Some(Box::new(|ctx| {
            (ctx.phase)(InstallState::DownloadingMods, Some((1, 2)));
            (ctx.phase)(InstallState::UnpackingPack, Some((2, 2)));
            Ok(Some(PreparedInstance {
                skip_game_install: false,
                downloads: DownloadReport {
                    downloaded_files: 3,
                    network_bytes: 1234,
                    reused_files: 1,
                    ..DownloadReport::default()
                },
                pack: Some(crate::state::dto::PackOutcome {
                    updated: false,
                    kept_yours: 1,
                    left_out: 2,
                    removed_by_you: 0,
                    pinned: 1,
                }),
                launch_after: true,
            }))
        }))),
        launched: Arc::clone(&launched),
        found: crate::state::dto::NetworkStatus::Online,
    });
    let service = InstallService::new(
        host,
        Arc::clone(&f.source) as Arc<dyn PlanSource>,
        HttpTransport::loopback(),
        fast_config(),
    );

    let a = f.create("Pack");
    let started = service
        .start(&Uuid::new_v4().to_string(), OperationKind::Install, a)
        .unwrap();
    let result = f.wait(&started.operation_id).await;
    assert_eq!(result.outcome, Outcome::Succeeded, "{:?}", result.error);
    assert_eq!(
        result.downloaded_files, 10,
        "3 pack files + 7 game/java files"
    );
    assert!(result.network_bytes >= 1234);
    assert_eq!(result.reused_files, 1);
    assert_eq!(
        result.pack,
        Some(crate::state::dto::PackOutcome {
            updated: false,
            kept_yours: 1,
            left_out: 2,
            removed_by_you: 0,
            pinned: 1,
        })
    );
    let phases: Vec<String> = f
        .events
        .named("operation_progress")
        .iter()
        .filter_map(|p| p["phase"].as_str().map(str::to_owned))
        .collect();
    assert!(phases.iter().any(|p| p == "downloading_mods"), "{phases:?}");
    assert!(phases.iter().any(|p| p == "unpacking_pack"), "{phases:?}");
    assert_eq!(
        f.state.instance(a).unwrap().health,
        InstallationHealth::Ready
    );
    wait_launched(&launched, a).await;
}

/// The result is stored before the game is launched, so the launch may come a moment later.
async fn wait_launched(launched: &Mutex<Vec<InstanceId>>, id: InstanceId) {
    let deadline = std::time::Instant::now() + Duration::from_secs(60);
    while lock_or(launched).is_empty() && std::time::Instant::now() < deadline {
        tokio::time::sleep(Duration::from_millis(10)).await;
    }
    assert_eq!(*lock_or(launched), vec![id]);
}

#[tokio::test(flavor = "multi_thread")]
async fn prepare_instance_skip_and_failure_preserve_ready_health() {
    let f = Fixture::new().await;
    let a = f.create("Pack");
    assert_eq!(
        f.run(OperationKind::Install, a).await.outcome,
        Outcome::Succeeded
    );
    let resolves_before = f.source.resolves.load(Ordering::SeqCst);

    let launched = Arc::new(Mutex::new(Vec::new()));
    let host = Arc::new(HookState {
        state: Arc::clone(&f.state),
        prepare: Mutex::new(Some(Box::new(|ctx| {
            (ctx.phase)(InstallState::BackingUp, None);
            Ok(Some(PreparedInstance {
                skip_game_install: true,
                downloads: DownloadReport {
                    downloaded_files: 2,
                    network_bytes: 500,
                    reused_files: 4,
                    ..DownloadReport::default()
                },
                pack: Some(crate::state::dto::PackOutcome {
                    updated: true,
                    kept_yours: 2,
                    left_out: 0,
                    removed_by_you: 1,
                    pinned: 0,
                }),
                launch_after: true,
            }))
        }))),
        launched: Arc::clone(&launched),
        found: crate::state::dto::NetworkStatus::Online,
    });
    let service = InstallService::new(
        Arc::clone(&host) as Arc<dyn StateAccess>,
        Arc::clone(&f.source) as Arc<dyn PlanSource>,
        HttpTransport::loopback(),
        fast_config(),
    );

    // Pack update whose Minecraft/loader lock still matches skips game install.
    let started = service
        .start(&Uuid::new_v4().to_string(), OperationKind::Install, a)
        .unwrap();
    let result = f.wait(&started.operation_id).await;
    assert_eq!(result.outcome, Outcome::Succeeded, "{:?}", result.error);
    assert_eq!(f.source.resolves.load(Ordering::SeqCst), resolves_before);
    assert_eq!(result.downloaded_files, 2);
    assert_eq!(result.reused_files, 4);
    assert_eq!(
        f.state.instance(a).unwrap().health,
        InstallationHealth::Ready
    );
    wait_launched(&launched, a).await;

    // A failure during pre-install setup must not degrade Ready health or launch.
    *lock_or(&host.prepare) = Some(Box::new(|_| {
        Err(LauncherError::new(ErrorCode::ServiceUnavailable, "offline"))
    }));
    let started = service
        .start(&Uuid::new_v4().to_string(), OperationKind::Install, a)
        .unwrap();
    let failed = f.wait(&started.operation_id).await;
    assert_eq!(failed.outcome, Outcome::Failed);
    assert_eq!(
        f.state.instance(a).unwrap().health,
        InstallationHealth::Ready,
        "failed pre-install setup must keep Ready health intact"
    );
    assert_eq!(
        *lock_or(&launched),
        vec![a],
        "failed update must not auto-launch"
    );
}

#[tokio::test]
async fn pack_install_retry_replays_operation_without_error_or_removal() {
    let f = Fixture::new().await;
    // Hold offline so the first enqueue queues the installation and keeps it busy.
    f.state
        .set_network(crate::state::dto::NetworkStatus::Offline);
    let root = f.state.require_data_root().unwrap();
    let req_id = Uuid::new_v4().to_string();
    let create = || crate::state::dto::MutationRequest {
        request_id: req_id.clone(),
        payload: crate::state::dto::CreateInstancePayload {
            liteloader: false,
            display_name: "Retry Pack".into(),
            version_id: "1.21.4".into(),
            loader: None,
        },
    };
    let created = f.state.create_instance_with(create(), 10).unwrap();
    let setup = crate::mods::pending::PendingSetup::Pack {
        version: "ver-1".into(),
        share: None,
        off: None,
        update: false,
        without_copy: false,
        launch_after: false,
        yours: None,
    };

    let first = crate::commands::enqueue_with_setup(&f.service, &root, &req_id, created.id, &setup)
        .unwrap();
    assert!(first.queued);

    // Retry with the same request_id: ledger replays the existing instance, and
    // enqueue_with_setup returns the same operation without hitting ensure_not_queued.
    let replayed = f.state.create_instance_with(create(), 10).unwrap();
    assert_eq!(replayed.id, created.id);
    let second =
        crate::commands::enqueue_with_setup(&f.service, &root, &req_id, replayed.id, &setup)
            .unwrap();
    assert_eq!(second, first);
    assert!(f.state.instance(created.id).is_some());
    assert!(crate::mods::pending::load(&root, created.id).is_some());

    // A distinct request_id for the same busy installation is still refused.
    let other_req = Uuid::new_v4().to_string();
    assert!(
        crate::commands::enqueue_with_setup(&f.service, &root, &other_req, created.id, &setup)
            .is_err()
    );
    assert!(f.state.instance(created.id).is_some());
}

/// The console's journal: with nothing in the queue the installation of a modpack
/// starts as it is queued, and it goes on in the task the catalog's work began.
#[tokio::test]
async fn a_prepared_modpack_starts_in_the_task_its_preparing_began() {
    use crate::steps::TaskState;
    let f = Fixture::new().await;
    let root = f.state.require_data_root().unwrap();
    let make = |name: &str| {
        let create = crate::state::dto::MutationRequest {
            request_id: Uuid::new_v4().to_string(),
            payload: crate::state::dto::CreateInstancePayload {
                liteloader: false,
                display_name: name.into(),
                version_id: "1.21.4".into(),
                loader: None,
            },
        };
        f.state.create_instance_with(create, 10).unwrap()
    };
    let prepare = |id: &str| {
        f.state
            .upsert_preparing_pack(crate::state::dto::PreparingPackView {
                id: id.into(),
                version: "ver-1".into(),
                title: "Pack".into(),
                display_name: "Pack".into(),
                kept: 1,
                total: 2,
                state: "preparing".into(),
                error: None,
            });
    };
    let setup = crate::mods::pending::PendingSetup::Pack {
        version: "ver-1".into(),
        share: None,
        off: None,
        update: false,
        without_copy: false,
        launch_after: false,
        yours: None,
    };
    let tasks = || f.state.steps().read(None, None).unwrap().tasks;

    prepare("one");
    let made = make("One");
    crate::commands::enqueue_prepared(&f.service, &f.state, &root, "one", made.id, &setup).unwrap();
    f.state.remove_preparing_pack("one");
    assert_eq!(tasks().len(), 1, "a second card for the same installation");
    assert_eq!(tasks()[0].instance_id, Some(made.id));

    // The same installation is refused a second place: the second pack's task ends.
    f.state
        .set_network(crate::state::dto::NetworkStatus::Offline);
    prepare("two");
    let refused =
        crate::commands::enqueue_prepared(&f.service, &f.state, &root, "two", made.id, &setup);
    f.state.remove_preparing_pack("two");
    assert!(refused.is_err());
    let second = tasks().into_iter().next().unwrap();
    assert_eq!(second.state, TaskState::Failed);
    assert!(second.error.is_some());
}

#[test]
fn a_versions_kind_is_told_by_its_id() {
    for id in ["1.21.11", "26.4", "1.8.9", "1.0"] {
        assert_eq!(version_kind(id), "release", "{id}");
    }
    for id in [
        "26.4.1-rc-2",
        "1.21.11-pre-1",
        "25w45a",
        "26.4-snapshot-10",
        "3D Shareware v1.34",
        "",
        "1.2.3.4",
    ] {
        assert_eq!(version_kind(id), "snapshot", "{id}");
    }
    for id in ["b1.7.3", "a1.0.4", "c0.30_01c", "inf-20100618", "rd-132211"] {
        assert_eq!(version_kind(id), "old", "{id}");
    }
}

#[test]
fn refused_metadata_names_a_listed_reason() {
    let plain = || LauncherError::new(ErrorCode::UnsupportedVersionMetadata, "x");
    assert_eq!(metadata_reason(&plain()), "other");
    assert_eq!(
        metadata_reason(&plain().with_detail("rule", "os.arch")),
        "rule"
    );
    assert_eq!(
        metadata_reason(&crate::install::descriptor::unsupported("version type")),
        "format"
    );
    assert_eq!(
        metadata_reason(&crate::net::untrusted_url()),
        "untrusted_host"
    );
    assert_eq!(
        metadata_reason(&plain().with_detail("metadata", "not a word")),
        "other"
    );
    for word in crate::stats::usage::METADATA_REASONS {
        assert_eq!(
            metadata_reason(&plain().with_detail("metadata", word)),
            word
        );
    }
}

#[test]
fn failed_java_check_names_a_listed_reason() {
    use crate::runtime::probe::{JavaProbe, check};
    use crate::storage::paths::TargetArch;
    let probe = |major: u16, arch: &str| JavaProbe {
        java_version: format!("{major}.0.1"),
        specification_version: major,
        os_arch: arch.to_owned(),
        vendor: None,
    };
    let failed = |p: JavaProbe| check(&p, 21, TargetArch::X64).unwrap_err();
    assert_eq!(java_check(&failed(probe(17, "amd64"))), "version");
    assert_eq!(java_check(&failed(probe(21, "aarch64"))), "arch");
    let plain = || LauncherError::new(ErrorCode::RuntimeMismatch, "x");
    assert_eq!(java_check(&plain()), "receipt");
    for (reason, word) in [
        ("spawn", "spawn"),
        ("pipe", "pipe"),
        ("timeout", "timeout"),
        ("wait", "wait"),
        ("exit status", "exit"),
        ("unrecognized output", "output"),
        ("not a word", "other"),
    ] {
        let word_seen = java_check(&plain().with_detail("reason", reason));
        assert_eq!(word_seen, word, "{reason}");
        assert!(crate::stats::usage::JAVA_CHECKS.contains(&word_seen));
    }
}

#[test]
fn a_refused_install_and_a_failed_loader_name_a_listed_reason() {
    let denied = LauncherError::from_io(
        &std::io::Error::from(std::io::ErrorKind::PermissionDenied),
        "Saving the settings",
    );
    assert_eq!(install_denied(&denied, "files"), "files");
    let java =
        crate::error::java_blocked(&std::io::Error::from(std::io::ErrorKind::PermissionDenied))
            .expect("blocked");
    assert_eq!(install_denied(&java, "java"), "java_start");
    let known = denied.with_detail("antivirus", "yes");
    assert_eq!(install_denied(&known, "files"), "antivirus");
    for step in [
        "resolve", "pack", "backup", "files", "java", "loader", "finish", "other",
    ] {
        assert!(crate::stats::usage::INSTALL_DENIALS.contains(&step));
    }
    let failed = || LauncherError::new(ErrorCode::LoaderInstallFailed, "x");
    assert_eq!(loader_fail(&failed()), "other");
    for word in ["step", "stalled", "phone"] {
        assert_eq!(loader_fail(&failed().with_detail("installer", word)), word);
    }
    assert_eq!(
        loader_fail(&failed().with_detail("installer", "junk")),
        "other"
    );
}

/// Players' phones locked to the Java of before 2026-12-18 could neither start nor be
/// repaired: another build of the phone's Java is recorded, never refused.
#[test]
fn a_repair_records_the_phones_new_java_and_a_computers_never_changes() {
    let listed = |release: &str, sum: &str| crate::runtime::app::Listed {
        major: 17,
        arch: "aarch64".to_owned(),
        release: release.to_owned(),
        java_version: "17.0.21".to_owned(),
        url: format!("https://upd.lapi.sh/phone-java/{release}/jre-17-android-arm64.tar.gz"),
        sha256: sum.repeat(32),
        size: 1,
    };
    let package = |release, sum| {
        crate::runtime::app::downloaded(&listed(release, sum), TargetArch::Aarch64).unwrap()
    };
    let locked = |package: &RuntimePackage| crate::storage::models::LockedRuntime {
        provider: package.provider.clone(),
        release_name: package.release_name.clone(),
        major: package.key.major,
        image_type: package.key.image_type,
        archive_url: package.archive_url.clone(),
        archive_sha256: package.key.archive_sha256.clone(),
        archive_size: package.archive_size,
        tree_receipt_sha256: Sha256::parse(&"0e".repeat(32)).unwrap(),
    };
    let (old, new) = (package("17.0.21-0", "aa"), package("17.0.21-9", "bb"));
    assert!(phone_java_replaced(&locked(&old), &new));
    assert!(!phone_java_replaced(&locked(&old), &old));
    // The APK's own Java stood in without the internet.
    assert!(phone_java_replaced(
        &locked(&old),
        &crate::runtime::app::fixed()
    ));
    let mut computer = locked(&old);
    computer.provider = "mojang".to_owned();
    assert!(!phone_java_replaced(&computer, &new));
}

#[tokio::test(flavor = "multi_thread")]
async fn a_start_repairs_what_a_changed_phone_java_stopped() {
    use crate::runtime::app;
    use crate::state::dto::NetworkStatus;
    use crate::storage::paths::{TargetArch, TargetOs};
    let f = Fixture::new().await;
    let names = ["stopped", "works", "today", "computer"];
    let ids = names.map(|name| f.create(name));
    for id in ids {
        assert_eq!(
            f.run(OperationKind::Install, id).await.outcome,
            Outcome::Succeeded
        );
    }
    let [stopped, works, today, computer] = ids;
    let releases = app::listed(TargetArch::Aarch64);
    let newest = releases.iter().find(|e| e.major == 21).unwrap();
    let relock = |id, sha256: &str| {
        let path = f.root.install_lock(id);
        let LockState::Complete(mut lock) = reconcile::read_lock(&path).unwrap() else {
            panic!("no lock");
        };
        (lock.os, lock.arch) = (TargetOs::Linux, TargetArch::Aarch64);
        lock.runtime.provider = app::PROVIDER.to_owned();
        lock.runtime.major = 21;
        lock.runtime.archive_url.clone_from(&newest.url);
        lock.runtime.archive_sha256 = Sha256::parse(sha256).unwrap();
        std::fs::write(&path, serde_json::to_vec(&lock).unwrap()).unwrap();
    };
    relock(stopped, &"aa".repeat(32));
    relock(works, &"aa".repeat(32));
    relock(today, &newest.sha256);
    for id in [stopped, today, computer] {
        f.state
            .update_instance(id, |i| i.health = InstallationHealth::RepairRequired)
            .unwrap();
    }
    // Offline, so what is asked for stays in the queue to be looked at.
    f.state.set_network(NetworkStatus::Offline);

    // The player removed this Java: nothing brings it back by itself.
    f.service.repair_replaced_javas();
    assert!(f.state.queue().is_empty());

    let kept = app::major_dir(&f.root, TargetArch::Aarch64, 21).join("any");
    std::fs::create_dir_all(&kept).unwrap();
    std::fs::write(kept.join("release"), "java").unwrap();
    f.service.repair_replaced_javas();
    let queued: Vec<_> = f
        .state
        .queue()
        .iter()
        .map(|q| (q.instance_id, q.kind))
        .collect();
    assert_eq!(queued, [(stopped, OperationKind::Repair)]);
}
