//! Launch supervision with an installed synthetic version and a fake `java`
//! script that echoes its arguments (Unix only). The test authorizer supplies a
//! placeholder identity to exercise the supervisor; production uses the account
//! service and never starts Minecraft without real verified access.

use std::collections::HashMap;
use std::path::PathBuf;
use std::time::Duration;

use super::*;
use crate::install::service::tests::Fixture;
use crate::launch::crash::{CrashAction, CrashKind};
use crate::secrets::SecretString;
use crate::state::AppState;

const TOKEN: &str = "TEST-ONLY-TOKEN-7f3a9c2e51";

struct TestHost {
    state: Arc<AppState>,
    handles: Mutex<HashMap<String, Supervised>>,
    finished: Mutex<Vec<String>>,
}

impl StateAccess for TestHost {
    fn app_state(&self) -> &AppState {
        &self.state
    }
}

impl LaunchHost for TestHost {
    fn store_handle(&self, run_id: &str, supervised: Supervised) {
        lock_or(&self.handles).insert(run_id.to_owned(), supervised);
    }
    fn clear_handle(&self, run_id: &str) {
        lock_or(&self.handles).remove(run_id);
    }
    fn kill(&self, run_id: &str) -> bool {
        lock_or(&self.handles)
            .get(run_id)
            .is_some_and(Supervised::kill)
    }
    fn ask_to_close(&self, run_id: &str) -> Option<bool> {
        let closing = lock_or(&self.handles).get(run_id)?.ask_to_close();
        closing?.answer()
    }
    fn run_started(&self, _run_id: &str) {}
    fn process_exited(&self, _run_id: &str) {}
    fn run_finished(&self, run_id: &str) {
        lock_or(&self.finished).push(run_id.to_owned());
    }
}

/// Test double: a fixed identity, an error, or a slow answer.
struct TestAuth {
    name: &'static str,
    fail: Option<ErrorCode>,
    delay: Duration,
}

impl Authorizer for TestAuth {
    fn authorize<'a>(
        &'a self,
        _profile_id: &'a str,
    ) -> BoxFuture<'a, LauncherResult<LaunchIdentity>> {
        Box::pin(async move {
            tokio::time::sleep(self.delay).await;
            if let Some(code) = self.fail {
                return Err(LauncherError::new(code, "Sign in to play."));
            }
            Ok(LaunchIdentity {
                player_name: self.name.into(),
                uuid: "0123456789abcdef0123456789abcdef".into(),
                access_token: SecretString::new(TOKEN),
                xuid: None,
                client_id: "test-client".into(),
                notoken: false,
                offline: false,
            })
        })
    }
}

struct Setup {
    f: Fixture,
    host: Arc<TestHost>,
    instance: InstanceId,
}

impl Setup {
    async fn new() -> Self {
        let f = Fixture::new().await;
        let instance = f.create("A");
        assert_eq!(
            f.run(OperationKind::Install, instance).await.outcome,
            Outcome::Succeeded
        );
        let _ = std::fs::remove_file(self::marker(&f));
        sandbox_off(&f, instance);
        let host = Arc::new(TestHost {
            state: Arc::clone(&f.state),
            handles: Mutex::default(),
            finished: Mutex::default(),
        });
        Self { f, host, instance }
    }

    fn service(&self, auth: TestAuth) -> LaunchService {
        LaunchService::new(
            Arc::clone(&self.host) as Arc<dyn LaunchHost>,
            Arc::clone(&self.f.source) as Arc<dyn PlanSource>,
            Arc::new(auth),
            "0.1.0",
        )
    }

    async fn finished(&self, run_id: &str) -> RunSummary {
        // Up to 30 s: a busy CI runner can take seconds to reap the fake game.
        for _ in 0..3000 {
            if let Some(run) = self
                .f
                .state
                .snapshot()
                .last_run
                .filter(|r| r.run_id == run_id)
            {
                return run;
            }
            tokio::time::sleep(Duration::from_millis(10)).await;
        }
        panic!("run did not finish");
    }

    /// Waits for the host's last word on a run: the result is published a
    /// moment before the permit is released and the host is told.
    async fn settled(&self, run_id: &str) {
        for _ in 0..500 {
            if lock_or(&self.host.finished).iter().any(|id| id == run_id) {
                return;
            }
            tokio::time::sleep(Duration::from_millis(10)).await;
        }
        panic!("run did not settle");
    }
}

/// These tests are about the launch, and their stand-in Javas live and write next to
/// the data folder, which the mod sandbox keeps from a game: its own tests are
/// in `crate::sandbox` and the real game's in `tests/live_gametest.rs`.
fn sandbox_off(f: &Fixture, instance: InstanceId) {
    if !crate::sandbox::OFFERED {
        return;
    }
    let current = f.state.instance(instance).unwrap();
    f.state
        .update_instance_settings(crate::state::dto::MutationRequest {
            request_id: Uuid::new_v4().to_string(),
            payload: crate::state::dto::UpdateInstanceSettingsPayload {
                liteloader: None,
                instance_id: instance,
                max_heap_mib: current.max_heap_mib,
                memory_auto: None,
                resolution: current.resolution,
                fullscreen: None,
                game_arguments: None,
                launcher_skins: None,
                own_game_settings: None,
                graphics: None,
                open_console: None,
                compat: None,
                sandbox: Some(false),
                offline: None,
                zink: None,
                phone_renderer: None,
                retina: None,
                phone_resolution: None,
            },
        })
        .unwrap();
}

fn marker(f: &Fixture) -> PathBuf {
    f._dir.path().join("java-ran")
}

/// A Microsoft account; `TestAuth` stands in for its verification.
fn account() -> LaunchMode {
    LaunchMode::Account("0123456789abcdef0123456789abcdef".into())
}

fn auth(name: &'static str) -> TestAuth {
    TestAuth {
        name,
        fail: None,
        delay: Duration::ZERO,
    }
}

#[tokio::test(flavor = "multi_thread")]
async fn a_launch_is_supervised_redacted_and_recorded() {
    let s = Setup::new().await;
    let service = s.service(auth("Player"));
    let run = service
        .launch_as(&Uuid::new_v4().to_string(), s.instance, account())
        .await
        .unwrap();
    assert_eq!(run.kind, RunKind::Game);
    let done = s.finished(&run.run_id).await;
    assert_eq!(done.state, RunState::Exited, "{:?}", done.error);
    assert_eq!(done.exit_code, Some(0));
    let tail = done.output_tail.join("\n");
    assert!(tail.contains("ARG:--accessToken"));
    assert!(tail.contains("ARG:<redacted>"));
    assert!(!tail.contains(TOKEN));
    assert!(
        tail.contains("ARG:-Xmx3072M"),
        "vanilla 1.21.1 gets 3072 MiB"
    );
    assert!(tail.contains("ARG:Player"));
    let log = std::fs::read_to_string(
        s.f.root
            .run_logs(Uuid::parse_str(&run.run_id).unwrap())
            .join("output.log"),
    )
    .unwrap();
    assert!(log.contains("ARG:<redacted>") && !log.contains(TOKEN));
    assert!(!done.logging_degraded);
    // The console journal has the command and the game's lines, never
    // the token.
    let journal: Vec<_> = s.f.state.console().read(0).entries;
    let text: String = journal.iter().map(|e| format!("{}\n", e.text)).collect();
    assert!(!text.contains(TOKEN), "{text}");
    assert!(text.contains("Arguments ("));
    assert!(
        text.contains("  --accessToken <redacted>"),
        "the token argument is redacted: {text}"
    );
    assert!(
        journal
            .iter()
            .any(|e| e.source == crate::console::Source::Game && e.text == "ARG:<redacted>")
    );
    assert!(text.contains(": exited, exit code 0"), "{text}");
    // Run folder (natives, argfile) removed; permit released; result recorded.
    s.settled(&run.run_id).await;
    assert!(
        !s.f.root
            .run_dir(s.instance, Uuid::parse_str(&run.run_id).unwrap())
            .exists()
    );
    assert!(s.f.state.activity().current().is_none());
    let instance = s.f.state.instance(s.instance).unwrap();
    let last = instance.last_result.unwrap();
    assert_eq!(
        (last.kind, last.outcome),
        (OperationKind::Launch, Outcome::Succeeded)
    );
    assert!(instance.last_played_at.is_some());
    assert_eq!(
        lock_or(&s.host.finished).as_slice(),
        std::slice::from_ref(&run.run_id)
    );
}

#[tokio::test(flavor = "multi_thread")]
async fn jvm_arguments_can_go_through_an_argfile() {
    let s = Setup::new().await;
    let service = s.service(auth("Player")).with_argfile();
    let run = service
        .launch_as(&Uuid::new_v4().to_string(), s.instance, account())
        .await
        .unwrap();
    let done = s.finished(&run.run_id).await;
    let tail = done.output_tail.join("\n");
    assert!(tail.contains("ARG:@"), "JVM arguments passed by file");
    assert!(!tail.contains("ARG:-Xmx4096M"));
    assert!(
        tail.contains("ARG:<redacted>"),
        "the token stays a direct argument"
    );
}

fn set_java(
    s: &Setup,
    java: crate::state::dto::JavaChoice,
    jvm_arguments: &str,
    accept_issues: bool,
) -> LauncherResult<crate::state::dto::InstanceSummary> {
    let check = match &java {
        crate::state::dto::JavaChoice::Custom { path } => {
            let (major, arch) = s.f.state.required_java(s.instance)?;
            let game_folders = s.f.state.require_data_root()?.game_folders();
            Some(runtime::custom::check(path, &game_folders, major, arch)?)
        }
        crate::state::dto::JavaChoice::Managed { .. } => None,
    };
    s.f.state.set_instance_java(
        crate::state::dto::MutationRequest {
            request_id: Uuid::new_v4().to_string(),
            payload: crate::state::dto::SetInstanceJavaPayload {
                instance_id: s.instance,
                java,
                jvm_arguments: jvm_arguments.into(),
                accept_issues,
            },
        },
        check,
    )
}

#[tokio::test(flavor = "multi_thread")]
async fn a_custom_java_and_jvm_options_are_used_after_confirmation() {
    let s = Setup::new().await;
    // Java 17 for a game built for Java 21: a warning the user must accept.
    let custom = s.f._dir.path().join("my-jdk").join("java");
    std::fs::create_dir_all(custom.parent().unwrap()).unwrap();
    crate::test_script::write(
        &custom,
        "#!/bin/sh\ncat >&2 <<'X'\n    java.specification.version = 17\n    java.version = 17.0.9\n    os.arch = amd64\nX\necho CUSTOM-JAVA\nfor a in \"$@\"; do echo \"ARG:$a\"; done\ninput=\ncase \"$*\" in *launcher.entry.Main*) input=$(tr \"\\000\" \"\\n\");; esac\nprintf \"%s\\n\" \"$input\" | while IFS= read -r a; do if [ -n \"$a\" ]; then echo \"ARG:$a\"; fi; done\n",
    );
    let choice = crate::state::dto::JavaChoice::Custom {
        path: custom.clone(),
    };
    let refused = set_java(&s, choice.clone(), "", false).unwrap_err();
    assert_eq!(refused.code, ErrorCode::RuntimeMismatch);
    assert_eq!(
        set_java(&s, choice.clone(), "-cp x.jar", true)
            .unwrap_err()
            .code,
        ErrorCode::InvalidInput
    );
    let saved = set_java(&s, choice, "-XX:+UseG1GC \"-Dfenek.test=a b\"", true).unwrap();
    let java = saved.custom_java.unwrap();
    assert_eq!(
        (java.major, java.accepted.as_slice()),
        (17, &[crate::storage::models::JavaIssue::Older][..])
    );

    let run = s
        .service(auth("Player"))
        .launch_as(&Uuid::new_v4().to_string(), s.instance, account())
        .await
        .unwrap();
    let done = s.finished(&run.run_id).await;
    assert_eq!(done.state, RunState::Exited, "{:?}", done.error);
    // The next launch waits for this run's permit, released after its result.
    s.settled(&run.run_id).await;
    let tail = done.output_tail.join("\n");
    assert!(tail.contains("CUSTOM-JAVA"), "{tail}");
    assert!(!marker(&s.f).exists(), "the private runtime did not run");
    let args: Vec<&str> = tail
        .lines()
        .filter_map(|l| l.strip_prefix("ARG:"))
        .collect();
    // Last of the JVM arguments, before the entry class, and only the Base64 switch
    // (CVE-2026-114938) of this Java 17 after them on x86-64; the main class and
    // game arguments come on standard input.
    let entry = args
        .iter()
        .position(|a| a.starts_with("-Xbootclasspath/a:"))
        .unwrap();
    let guard = usize::from(cfg!(target_arch = "x86_64"));
    assert_eq!(
        args[entry - 2 - guard..entry - guard],
        ["-XX:+UseG1GC", "-Dfenek.test=a b"]
    );
    if guard == 1 {
        assert_eq!(args[entry - 1], "-XX:-UseBASE64Intrinsics");
    }
    assert_eq!(args[entry + 1], "launcher.entry.Main");
    // macOS's own arguments stand between (`argfile.rs`).
    let game = if cfg!(target_os = "macos") {
        assert_eq!(
            args[entry + 2..entry + 4],
            ["-ApplePersistenceIgnoreState", "YES"]
        );
        entry + 4
    } else {
        entry + 2
    };
    assert_eq!(args[game], "net.minecraft.client.main.Main");
    let journal: String =
        s.f.state
            .console()
            .read(0)
            .entries
            .iter()
            .map(|e| format!("{}\n", e.text))
            .collect();
    assert!(journal.contains("Your own Java 17.0.9"), "{journal}");
    assert!(journal.contains("older than required"), "{journal}");

    // A Java that no longer starts fails the launch with a clear error.
    std::fs::remove_file(&custom).unwrap();
    let error = s
        .service(auth("Player"))
        .launch_as(&Uuid::new_v4().to_string(), s.instance, account())
        .await
        .unwrap_err();
    assert_eq!(error.code, ErrorCode::RuntimeUnavailable);
    assert_eq!(
        s.f.state.instance(s.instance).unwrap().health,
        InstallationHealth::Ready
    );

    // Back to the private runtime.
    let saved = set_java(
        &s,
        crate::state::dto::JavaChoice::Managed {
            provider: crate::storage::paths::JavaProvider::Temurin,
        },
        "",
        false,
    )
    .unwrap();
    assert!(saved.custom_java.is_none() && saved.java_provider.is_none());
    let run = s
        .service(auth("Player"))
        .launch_as(&Uuid::new_v4().to_string(), s.instance, account())
        .await
        .unwrap();
    assert_eq!(s.finished(&run.run_id).await.state, RunState::Exited);
    assert!(marker(&s.f).exists(), "the private runtime ran");
}

#[tokio::test(flavor = "multi_thread")]
async fn without_verified_access_java_never_starts() {
    let s = Setup::new().await;
    for code in [
        ErrorCode::AuthNotConfigured,
        ErrorCode::NoGameAccess,
        ErrorCode::ServiceUnavailable,
    ] {
        let service = s.service(TestAuth {
            name: "Player",
            fail: Some(code),
            delay: Duration::ZERO,
        });
        let error = service
            .launch_as(&Uuid::new_v4().to_string(), s.instance, account())
            .await
            .unwrap_err();
        assert_eq!(error.code, code);
        assert!(!marker(&s.f).exists(), "no process was started");
        assert!(s.f.state.activity().current().is_none(), "permit released");
        let last = s.f.state.snapshot().last_run.unwrap();
        assert_eq!(last.state, RunState::Failed);
    }
    assert_eq!(
        s.f.state.instance(s.instance).unwrap().health,
        InstallationHealth::Ready
    );
}

#[tokio::test(flavor = "multi_thread")]
async fn notoken_launches_need_no_account_and_always_run_the_demo() {
    let s = Setup::new().await;
    // The account cannot play, but the no-token profile does not ask it.
    let service = s.service(TestAuth {
        name: "Player",
        fail: Some(ErrorCode::AuthNotConfigured),
        delay: Duration::ZERO,
    });
    let run = service
        .launch_as(
            &Uuid::new_v4().to_string(),
            s.instance,
            LaunchMode::NoToken(Default::default()),
        )
        .await
        .unwrap();
    let done = s.finished(&run.run_id).await;
    assert_eq!(done.state, RunState::Exited, "{:?}", done.error);
    let tail = done.output_tail.join("\n");
    assert!(tail.contains("ARG:--demo"));
    assert!(tail.contains(&format!("ARG:{}", crate::launch::notoken::DEFAULT_NAME)));
    assert!(
        !tail.contains("notoken-profile"),
        "placeholder token redacted"
    );
    // A normal launch still requires the account. The permit goes a moment after the
    // result is published: without the wait it was still held (GameAlreadyRunning).
    s.settled(&run.run_id).await;
    let error = service
        .launch_as(&Uuid::new_v4().to_string(), s.instance, account())
        .await
        .unwrap_err();
    assert_eq!(error.code, ErrorCode::AuthNotConfigured);
}

#[tokio::test(flavor = "multi_thread")]
async fn missing_files_require_repair_before_any_spawn() {
    let s = Setup::new().await;
    std::fs::remove_file(s.f.library_path()).unwrap();
    let service = s.service(auth("Player"));
    let error = service
        .launch_as(&Uuid::new_v4().to_string(), s.instance, account())
        .await
        .unwrap_err();
    assert_eq!(error.code, ErrorCode::RepairRequired);
    assert!(!marker(&s.f).exists());
    assert_eq!(
        s.f.state.instance(s.instance).unwrap().health,
        InstallationHealth::RepairRequired
    );
    assert!(
        s.f.state.activity().current().is_none(),
        "no deadlock: permit released"
    );
    // Repair is possible right away and makes the instance playable again.
    assert_eq!(
        s.f.run(OperationKind::Repair, s.instance).await.outcome,
        Outcome::Succeeded
    );
    let run = service
        .launch_as(&Uuid::new_v4().to_string(), s.instance, account())
        .await
        .unwrap();
    assert_eq!(s.finished(&run.run_id).await.state, RunState::Exited);
}

#[tokio::test(flavor = "multi_thread")]
async fn missing_files_are_named_before_the_account_answer() {
    let s = Setup::new().await;
    std::fs::remove_file(s.f.library_path()).unwrap();
    // The account check runs alongside the file check and answers first.
    let service = s.service(TestAuth {
        name: "Player",
        fail: Some(ErrorCode::NoGameAccess),
        delay: Duration::ZERO,
    });
    let error = service
        .launch_as(&Uuid::new_v4().to_string(), s.instance, account())
        .await
        .unwrap_err();
    assert_eq!(error.code, ErrorCode::RepairRequired);
    assert!(!marker(&s.f).exists());
}

#[tokio::test(flavor = "multi_thread")]
async fn one_game_at_a_time_and_stop_targets_the_owned_process() {
    let s = Setup::new().await;
    let service = s.service(auth("Sleeper"));
    let request = Uuid::new_v4().to_string();
    let run = service
        .launch_as(&request, s.instance, account())
        .await
        .unwrap();
    assert_eq!(run.state, RunState::Running);
    // Same request: same run. Another request: refused, nothing spawned.
    assert_eq!(
        service
            .launch_as(&request, s.instance, account())
            .await
            .unwrap()
            .run_id,
        run.run_id
    );
    let second = service
        .launch_as(&Uuid::new_v4().to_string(), s.instance, account())
        .await
        .unwrap_err();
    assert_eq!(second.code, ErrorCode::GameAlreadyRunning);
    // Install/repair are refused while the game runs.
    let busy =
        s.f.service
            .start(
                &Uuid::new_v4().to_string(),
                OperationKind::Repair,
                s.instance,
            )
            .unwrap_err();
    assert_eq!(busy.code, ErrorCode::AppBusy);
    let record = crate::launch::orphan::read(&s.f.root).expect("active run recorded");
    assert_eq!(record.run_id, run.run_id);
    assert!(service.stop(&run.run_id));
    let done = s.finished(&run.run_id).await;
    assert!(
        crate::launch::orphan::read(&s.f.root).is_none(),
        "record cleared after exit"
    );
    assert_eq!(done.state, RunState::Stopped, "ended by the user");
    assert!(done.error.is_none(), "a stop is not a game error");
    s.settled(&run.run_id).await;
    assert!(s.f.state.activity().current().is_none());
}

/// "Stop game" with a save: the game is asked to close, says it saves,
/// and its end is the player's stop, not a crash.
#[tokio::test(flavor = "multi_thread")]
async fn a_stop_with_a_save_asks_the_game_to_close() {
    use crate::launch::stop::StopAnswer;
    let s = Setup::new().await;
    let service = s.service(auth("Saver"));
    let run = service
        .launch_as(&Uuid::new_v4().to_string(), s.instance, account())
        .await
        .unwrap();
    // Asked for another run, nothing happens.
    assert_eq!(service.stop_saving("another"), StopAnswer::None);
    assert!(!service.keep_waiting(&run.run_id), "not closing yet");
    // Until its window is up there is nothing to wait for.
    for _ in 0..500 {
        if lock_or(&service.clocks)
            .get(&run.run_id)
            .is_some_and(|c| c.window_up())
        {
            break;
        }
        tokio::time::sleep(Duration::from_millis(10)).await;
    }
    assert_eq!(service.stop_saving(&run.run_id), StopAnswer::Saving);
    let done = s.finished(&run.run_id).await;
    assert_eq!(done.state, RunState::Stopped, "ended by the player");
    assert!(done.error.is_none() && done.diagnosis.is_none());
    assert!(!done.thread_snapshot, "a closing game is not frozen");
    assert!(done.output_tail.iter().any(|l| l == "Saving worlds"));
    assert!(lock_or(&service.clocks).is_empty());
    s.settled(&run.run_id).await;
}

/// A game without its window yet has nothing to save: Stop ends it at once.
#[tokio::test(flavor = "multi_thread")]
async fn a_game_without_a_window_is_stopped_at_once() {
    use crate::launch::stop::StopAnswer;
    let s = Setup::new().await;
    let service = s.service(auth("Sleeper"));
    let run = service
        .launch_as(&Uuid::new_v4().to_string(), s.instance, account())
        .await
        .unwrap();
    assert_eq!(service.stop_saving(&run.run_id), StopAnswer::Stopped);
    let done = s.finished(&run.run_id).await;
    assert_eq!(done.state, RunState::Stopped);
    assert!(done.error.is_none());
    s.settled(&run.run_id).await;
}

#[tokio::test(flavor = "multi_thread")]
async fn a_nonzero_exit_is_reported_as_failure() {
    let s = Setup::new().await;
    let service = s.service(auth("Failing"));
    let run = service
        .launch_as(&Uuid::new_v4().to_string(), s.instance, account())
        .await
        .unwrap();
    let done = s.finished(&run.run_id).await;
    assert_eq!((done.state, done.exit_code), (RunState::Failed, Some(3)));
    assert_eq!(done.error.unwrap().code, ErrorCode::GameExitedWithError);
    let last = s.f.state.instance(s.instance).unwrap().last_result.unwrap();
    assert_eq!((last.outcome, last.exit_code), (Outcome::Failed, Some(3)));
}

#[tokio::test(flavor = "multi_thread")]
async fn a_crash_is_explained() {
    let s = Setup::new().await;
    let service = s.service(auth("Crashing"));
    let run = service
        .launch_as(&Uuid::new_v4().to_string(), s.instance, account())
        .await
        .unwrap();
    let done = s.finished(&run.run_id).await;
    assert_eq!(done.state, RunState::Failed);
    let diagnosis = done.diagnosis.expect("diagnosis");
    assert_eq!(diagnosis.kind, CrashKind::OutOfMemory);
    // One click gives it more, as far as this computer allows.
    assert_eq!(
        diagnosis.actions,
        vec![CrashAction::RaiseMemory, CrashAction::MemorySettings]
    );
    assert!(diagnosis.fix.memory_mib.is_some());
    assert_eq!(done.signal, None);
    // Kept with the run's output for the export and a report.
    let logs = s.f.root.run_logs(Uuid::parse_str(&run.run_id).unwrap());
    let kept: serde_json::Value =
        serde_json::from_slice(&std::fs::read(logs.join("diagnosis.json")).unwrap()).unwrap();
    assert_eq!(kept["diagnosis"]["kind"], "out_of_memory");
    assert_eq!(
        kept["analyzerVersion"],
        crate::launch::crash::ANALYZER_VERSION
    );
}

/// a crash of our own skins mod takes its drawing out of the next game, a second one
/// the whole mod; another version of the mod starts the count again.
#[tokio::test(flavor = "multi_thread")]
async fn our_own_mods_crash_eases_the_mod_for_the_next_game() {
    use crate::skins_ease::{Step, VERSION_FILE};
    let s = Setup::new().await;
    let game = s.f.root.game_dir(s.instance);
    let logs = s.f.root.run_logs(Uuid::new_v4());
    std::fs::create_dir_all(&logs).unwrap();
    let crashed = |fault: Option<&str>| {
        let mut diagnosis: crate::launch::crash::CrashDiagnosis =
            serde_json::from_value(serde_json::json!({
                "kind": "game_crash", "details": {}, "evidence": [], "suspects": [],
                "report": null, "actions": [], "notes": [], "signature": "",
                "skinsFault": fault,
            }))
            .unwrap();
        ease_skins(&s.f.state, s.instance, (&game, &logs), &mut diagnosis);
        let kept = s.f.state.instance(s.instance).unwrap().skins_eased;
        (diagnosis.skins_eased, kept.map(|record| record.step))
    };
    // The game ran without the mod: nothing of it to take away.
    assert_eq!(crashed(Some("mod")), (None, None));
    std::fs::write(logs.join(VERSION_FILE), "1.0.84").unwrap();
    assert_eq!(crashed(None), (None, None));
    let looks = (Some(Step::Looks), Some(Step::Looks));
    let all = (Some(Step::All), Some(Step::All));
    assert_eq!(crashed(Some("looks")), looks);
    assert_eq!(crashed(Some("looks")), all);
    std::fs::write(logs.join(VERSION_FILE), "1.0.85").unwrap();
    assert_eq!(crashed(Some("looks")), looks);
    assert_eq!(crashed(Some("mod")), all);
    // Turned on by the player, it is in the next game again.
    assert!(s.f.state.instance(s.instance).unwrap().without_skins_mod());
    s.f.state.set_launcher_skins(s.instance, true).unwrap();
    assert_eq!(s.f.state.instance(s.instance).unwrap().skins_eased, None);
}

#[tokio::test(flavor = "multi_thread")]
async fn a_question_repeated_on_the_console_ends_the_game() {
    // NeoForge's and tinyfd's console questions repeat forever on empty input.
    let s = Setup::new().await;
    let service = s.service(auth("Asking"));
    let run = service
        .launch_as(&Uuid::new_v4().to_string(), s.instance, account())
        .await
        .unwrap();
    let done = s.finished(&run.run_id).await;
    assert_eq!(done.state, RunState::Failed);
    let diagnosis = done.diagnosis.expect("diagnosis");
    assert_eq!(diagnosis.kind, CrashKind::CorruptModFile);
    assert_eq!(diagnosis.notes[0].kind, CrashKind::ConsoleQuestion);
    let asked = done
        .output_tail
        .iter()
        .filter(|l| l.contains("y/n:"))
        .count();
    assert_eq!(asked, crate::launch::crash::CONSOLE_QUESTION_LIMIT as usize);
}

#[tokio::test(flavor = "multi_thread")]
async fn a_mod_error_screen_closed_normally_is_still_a_failure() {
    let s = Setup::new().await;
    let service = s.service(auth("ModError"));
    let run = service
        .launch_as(&Uuid::new_v4().to_string(), s.instance, account())
        .await
        .unwrap();
    let done = s.finished(&run.run_id).await;
    assert_eq!((done.state, done.exit_code), (RunState::Failed, Some(0)));
    let diagnosis = done.diagnosis.expect("diagnosis");
    assert_eq!(diagnosis.kind, CrashKind::MissingDependency);
    assert_eq!(diagnosis.report.as_deref(), Some("crash-fml.txt"));
    let last = s.f.state.instance(s.instance).unwrap().last_result.unwrap();
    assert_eq!(last.outcome, Outcome::Failed);
}

#[tokio::test(flavor = "multi_thread")]
async fn a_game_stopped_after_its_crash_report_is_still_explained() {
    // A server that crashed under a client that stayed open: the stop comes
    // after the crash, so the crash is what the run ended with.
    let s = Setup::new().await;
    let service = s.service(auth("Hanging"));
    let run = service
        .launch_as(&Uuid::new_v4().to_string(), s.instance, account())
        .await
        .unwrap();
    let report =
        s.f.root
            .game_dir(s.instance)
            .join("crash-reports/crash-server.txt");
    let deadline = std::time::Instant::now() + Duration::from_secs(20);
    while !report.exists() {
        assert!(
            std::time::Instant::now() < deadline,
            "the game wrote no report"
        );
        tokio::time::sleep(Duration::from_millis(20)).await;
    }
    assert!(service.stop(&run.run_id));
    let done = s.finished(&run.run_id).await;
    assert_eq!(done.state, RunState::Failed, "it crashed before the stop");
    let diagnosis = done.diagnosis.expect("diagnosis");
    assert_eq!(diagnosis.report.as_deref(), Some("crash-server.txt"));
}

#[tokio::test(flavor = "multi_thread")]
async fn cancel_before_spawn_prevents_the_process() {
    let s = Setup::new().await;
    // The account answers long after the cancel must have ended the launch. With
    // an answer at 3 s and 2 s to wait, a busy CI machine once missed the limit,
    // which read as a cancel that did not work.
    let service = Arc::new(s.service(TestAuth {
        name: "Player",
        fail: None,
        delay: Duration::from_secs(60),
    }));
    let task = tokio::spawn({
        let (service, instance) = (Arc::clone(&service), s.instance);
        async move {
            service
                .launch_as(&Uuid::new_v4().to_string(), instance, account())
                .await
        }
    });
    let run_id = loop {
        if let Some(run) = s.f.state.current_run() {
            break run.run_id;
        }
        tokio::time::sleep(Duration::from_millis(10)).await;
    };
    assert!(service.cancel_pending(&run_id).is_some());
    let error = tokio::time::timeout(Duration::from_secs(20), task)
        .await
        .expect("cancellation is prompt")
        .unwrap()
        .unwrap_err();
    assert_eq!(error.code, ErrorCode::OperationCancelled);
    assert!(!marker(&s.f).exists());
    assert_eq!(
        s.f.state.snapshot().last_run.unwrap().state,
        RunState::Cancelled
    );
    assert!(service.cancel_pending("unknown").is_none());
}

#[tokio::test(flavor = "multi_thread")]
async fn a_game_that_survived_a_restart_blocks_everything_until_it_exits() {
    let s = Setup::new().await;
    // A game left behind by a previous supervisor: a real process with a record.
    let mut child = std::process::Command::new("sleep")
        .arg("30")
        .spawn()
        .unwrap();
    let exe = crate::launch::orphan::exe_after_exec(child.id());
    assert!(crate::launch::orphan::record(
        &s.f.root,
        "old-run",
        s.instance,
        child.id(),
        &exe
    ));
    let service = s.service(auth("Player"));
    assert_eq!(
        service.watch_survivor().as_deref(),
        Some("old-run"),
        "recorded {exe:?}, now {:?}",
        crate::launch::orphan::process_identity(child.id())
    );
    let current = s.f.state.current_run().unwrap();
    assert_eq!(
        (current.run_id.as_str(), current.state),
        ("old-run", RunState::Running)
    );
    // No second game and no shared-file changes while it lives.
    let launch = service
        .launch_as(&Uuid::new_v4().to_string(), s.instance, account())
        .await
        .unwrap_err();
    assert_eq!(launch.code, ErrorCode::GameAlreadyRunning);
    let repair =
        s.f.service
            .start(
                &Uuid::new_v4().to_string(),
                OperationKind::Repair,
                s.instance,
            )
            .unwrap_err();
    assert_eq!(repair.code, ErrorCode::AppBusy);
    // User-directed recovery: Stop re-checks the identity, then ends it.
    assert!(service.stop("old-run"));
    let _ = child.wait();
    let done = s.finished("old-run").await;
    assert_eq!(done.error.unwrap().code, ErrorCode::OperationInterrupted);
    s.settled("old-run").await;
    assert!(s.f.state.activity().current().is_none());
    assert!(crate::launch::orphan::read(&s.f.root).is_none());
    assert!(service.watch_survivor().is_none(), "nothing left to watch");
}

#[tokio::test(flavor = "multi_thread")]
async fn a_game_that_outlived_its_launcher_is_counted_from_its_start() {
    let s = Setup::new().await;
    assert!(crate::launch::orphan::record(
        &s.f.root,
        "closed-launcher",
        s.instance,
        std::process::id(),
        &std::env::current_exe().unwrap(),
    ));
    let record = crate::launch::orphan::read(&s.f.root).unwrap();
    let started = record.started_at.timestamp();
    // "Close the launcher" while the game plays: the time the reopened
    // launcher writes is the whole game's.
    let entry = survivor_entry(&record, started + 1800, 1800);
    assert_eq!(
        (entry.instance_id, entry.started_at, entry.seconds),
        (s.instance, started, 1800)
    );
    // A clock moved back while it ran leaves its length.
    assert_eq!(survivor_entry(&record, started - 100, 1800).seconds, 1800);
    // Moved days ahead, the game counts back from its end, a day at most.
    let ended = started + 3 * 86_400;
    let entry = survivor_entry(&record, ended, 3 * 86_400);
    assert_eq!((entry.started_at, entry.seconds), (ended - 86_400, 86_400));
}

#[tokio::test(flavor = "multi_thread")]
async fn the_installation_profile_decides_who_plays() {
    let s = Setup::new().await;
    let service = s.service(auth("Player"));
    // Offline is on from the first start, for the built-in player too, while
    // offline is allowed.
    assert_eq!(
        service.mode_for(s.instance),
        LaunchMode::NoToken(
            crate::launch::notoken::NoTokenProfile::default()
                .full_game(s.f.state.full_game_allowed())
        )
    );
    // This player chose the demo.
    s.f.state
        .set_app_settings(crate::state::dto::MutationRequest {
            request_id: Uuid::new_v4().to_string(),
            payload: crate::state::dto::SettingsPatch {
                notoken_offline: Some(false),
                ..Default::default()
            },
        })
        .unwrap();
    assert_eq!(
        service.mode_for(s.instance),
        LaunchMode::NoToken(Default::default())
    );
    let alex =
        s.f.state
            .add_notoken_profile(crate::state::dto::MutationRequest {
                request_id: Uuid::new_v4().to_string(),
                payload: crate::state::dto::AddNoTokenProfilePayload {
                    name: "Alex_Demo".into(),
                },
            })
            .unwrap();
    assert_eq!(
        service.mode_for(s.instance),
        LaunchMode::NoToken(crate::launch::notoken::NoTokenProfile::new("Alex_Demo").unwrap())
    );
    let run = service
        .launch(&Uuid::new_v4().to_string(), s.instance)
        .await
        .unwrap();
    let done = s.finished(&run.run_id).await;
    let tail = done.output_tail.join("\n");
    assert!(
        tail.contains("ARG:Alex_Demo") && tail.contains("ARG:--demo"),
        "{tail}"
    );
    assert!(!alex.id.is_empty());
}

#[tokio::test(flavor = "multi_thread")]
async fn offline_in_the_full_game_when_switched_and_allowed() {
    let s = Setup::new().await;
    let service = s.service(auth("Player"));
    s.f.state
        .add_notoken_profile(crate::state::dto::MutationRequest {
            request_id: Uuid::new_v4().to_string(),
            payload: crate::state::dto::AddNoTokenProfilePayload {
                name: "Alex_Demo".into(),
            },
        })
        .unwrap();
    s.f.state
        .set_app_settings(crate::state::dto::MutationRequest {
            request_id: Uuid::new_v4().to_string(),
            payload: crate::state::dto::SettingsPatch {
                notoken_offline: Some(true),
                ..Default::default()
            },
        })
        .unwrap();
    let alex = crate::launch::notoken::NoTokenProfile::new("Alex_Demo").unwrap();
    // Switched to offline, but nobody who owns the game is signed in: the demo,
    // while the owner check is on (it is off until Microsoft approves sign-in).
    let needs_owner = crate::state::OFFLINE_NEEDS_OWNER;
    assert_eq!(s.f.state.full_game_allowed(), !needs_owner);
    assert_eq!(
        service.mode_for(s.instance),
        LaunchMode::NoToken(alex.clone().full_game(!needs_owner))
    );
    s.f.state
        .update_accounts_file(Box::new(|file| {
            file.accounts.push(crate::storage::models::AccountRecord {
                profile_id: "0123456789abcdef0123456789abcdef".into(),
                profile_name: "Owner".into(),
                vault_key: "owner".into(),
            });
        }))
        .unwrap();
    assert!(s.f.state.full_game_allowed());
    assert_eq!(
        service.mode_for(s.instance),
        LaunchMode::NoToken(alex.clone().full_game(true))
    );
    let run = service
        .launch(&Uuid::new_v4().to_string(), s.instance)
        .await
        .unwrap();
    let done = s.finished(&run.run_id).await;
    let tail = done.output_tail.join("\n");
    assert!(tail.contains("ARG:Alex_Demo"), "{tail}");
    assert!(!tail.contains("ARG:--demo"), "{tail}");
}

#[tokio::test(flavor = "multi_thread")]
async fn a_friends_invite_starts_the_game_on_its_server_and_the_server_is_noticed() {
    let s = Setup::new().await;
    let service = s.service(auth("Player"));
    let bad = service
        .launch_joining(
            &Uuid::new_v4().to_string(),
            s.instance,
            service.mode_for(s.instance),
            Some("evil host; --demo"),
        )
        .await
        .unwrap_err();
    assert_eq!(bad.code, ErrorCode::InvalidInput);
    // The fake game prints its arguments: one of them reads like the game's
    // own line when it joins a server.
    s.f.state
        .update_instance(s.instance, |i| {
            i.game_arguments =
                "\"[12:00:00] [Render thread/INFO]: Connecting to Play.Example.com, 25570\"".into();
        })
        .unwrap();
    let run = service
        .launch_joining(
            &Uuid::new_v4().to_string(),
            s.instance,
            service.mode_for(s.instance),
            Some("play.example.com:25570"),
        )
        .await
        .unwrap();
    let done = s.finished(&run.run_id).await;
    let tail = done.output_tail.join("\n");
    assert!(
        tail.contains("ARG:--quickPlayMultiplayer\nARG:play.example.com:25570")
            || tail.contains("ARG:--server\nARG:play.example.com\nARG:--port\nARG:25570"),
        "{tail}"
    );
    assert_eq!(done.server.as_deref(), Some("play.example.com:25570"));
}

#[tokio::test(flavor = "multi_thread")]
async fn a_coded_address_joins_and_its_code_stays_out_of_the_output() {
    let s = Setup::new().await;
    let service = s.service(auth("Player"));
    for bad in [
        "@@",
        "abc@",
        "play.example.com?_o=x",
        "a@b@play.example.com",
    ] {
        let refused = service
            .launch_joining(
                &Uuid::new_v4().to_string(),
                s.instance,
                service.mode_for(s.instance),
                Some(bad),
            )
            .await
            .unwrap_err();
        assert_eq!(refused.code, ErrorCode::InvalidInput, "{bad}");
    }
    s.f.state
        .update_instance(s.instance, |i| {
            i.game_arguments =
                "\"[12:00:00] [Render thread/INFO]: Connecting to Play.Example.com, 25570\"".into();
        })
        .unwrap();
    let run = service
        .launch_joining(
            &Uuid::new_v4().to_string(),
            s.instance,
            service.mode_for(s.instance),
            Some("s3cr3t@play.example.com:25570?room=r1ddle"),
        )
        .await
        .unwrap();
    let done = s.finished(&run.run_id).await;
    let tail = done.output_tail.join("\n");
    // What the game printed of its arguments shows host and port only.
    assert!(tail.contains("ARG:play.example.com:25570"), "{tail}");
    assert!(
        !tail.contains("s3cr3t") && !tail.contains("r1ddle"),
        "{tail}"
    );
    let log = std::fs::read_to_string(
        s.f.root
            .run_logs(Uuid::parse_str(&run.run_id).unwrap())
            .join("output.log"),
    )
    .unwrap_or_default();
    assert!(!log.contains("s3cr3t"), "{log}");
    // The invite keeps the code the launcher joined with.
    assert_eq!(
        done.server.as_deref(),
        Some("s3cr3t@play.example.com:25570?room=r1ddle")
    );
}

#[tokio::test(flavor = "multi_thread")]
async fn a_java_the_system_will_not_start_is_explained_and_frees_the_launcher() {
    // Antivirus software or a security policy refusing Java looks like this to
    // the launcher: the Java file may not be executed.
    use std::os::unix::fs::PermissionsExt;
    let s = Setup::new().await;
    let custom = s.f._dir.path().join("blocked-jdk").join("java");
    std::fs::create_dir_all(custom.parent().unwrap()).unwrap();
    crate::test_script::write(
        &custom,
        "#!/bin/sh\ncat >&2 <<'X'\n    java.specification.version = 21\n    java.version = 21.0.1\n    os.arch = amd64\nX\n",
    );
    set_java(
        &s,
        crate::state::dto::JavaChoice::Custom {
            path: custom.clone(),
        },
        "",
        true,
    )
    .unwrap();
    std::fs::set_permissions(&custom, std::fs::Permissions::from_mode(0o644)).unwrap();

    let error = s
        .service(auth("Player"))
        .launch_as(&Uuid::new_v4().to_string(), s.instance, account())
        .await
        .unwrap_err();
    assert_eq!(error.code, ErrorCode::PermissionDenied, "{error:?}");
    assert!(error.message.contains("Java was blocked from starting"));
    // Nothing stays busy, and the installation is not marked for repair.
    assert!(s.f.state.activity().current().is_none());
    assert!(s.f.state.current_run().is_none());
    assert_eq!(
        s.f.state.instance(s.instance).unwrap().health,
        InstallationHealth::Ready
    );
}

#[tokio::test(flavor = "multi_thread")]
async fn files_gone_right_after_a_repair_point_at_antivirus_software() {
    let s = Setup::new().await;
    // Removed once: an ordinary repair request.
    std::fs::remove_file(s.f.library_path()).unwrap();
    let service = s.service(auth("Player"));
    let first = service
        .launch_as(&Uuid::new_v4().to_string(), s.instance, account())
        .await
        .unwrap_err();
    assert!(!first.message.contains("again"), "{}", first.message);
    // Repaired, then removed again at once, as antivirus software would.
    assert_eq!(
        s.f.run(OperationKind::Repair, s.instance).await.outcome,
        Outcome::Succeeded
    );
    std::fs::remove_file(s.f.library_path()).unwrap();
    let again = service
        .launch_as(&Uuid::new_v4().to_string(), s.instance, account())
        .await
        .unwrap_err();
    assert_eq!(again.code, ErrorCode::RepairRequired);
    assert!(again.message.contains("antivirus"), "{}", again.message);
    assert_eq!(
        s.f.state.instance(s.instance).unwrap().health,
        InstallationHealth::RepairRequired
    );
}

#[tokio::test(flavor = "multi_thread")]
async fn a_world_launch_needs_a_licence_and_plays_the_nick_without_demo() {
    let s = Setup::new().await;
    let service = s.service(auth("Player"));
    // Typed arguments never reach a world launch.
    s.f.state
        .update_instance(s.instance, |i| {
            i.game_arguments = "--server example.org".into()
        })
        .unwrap();
    let mode = LaunchMode::World(crate::launch::service::WorldPlay {
        nick: crate::worlds::identity::Nick::parse("Notch").unwrap(),
        port: 41234,
        room: "room-1".to_owned(),
    });
    if crate::state::OFFLINE_NEEDS_OWNER {
        let refused = service
            .launch_as(&Uuid::new_v4().to_string(), s.instance, mode.clone())
            .await
            .unwrap_err();
        assert_eq!(refused.code, ErrorCode::NoGameAccess);
        assert!(s.f.state.activity().current().is_none());
    }
    s.f.state
        .update_accounts_file(Box::new(|accounts| {
            accounts
                .accounts
                .push(crate::storage::models::AccountRecord {
                    profile_id: "0123456789abcdef0123456789abcdef".into(),
                    profile_name: "Owner".into(),
                    vault_key: "msa-refresh:0123456789abcdef0123456789abcdef".into(),
                });
        }))
        .unwrap();
    let run = service
        .launch_as(&Uuid::new_v4().to_string(), s.instance, mode)
        .await
        .unwrap();
    let done = s.finished(&run.run_id).await;
    let tail = done.output_tail.join("\n");
    assert!(tail.contains("ARG:Notch"), "{tail}");
    assert!(
        tail.contains("ARG:--quickPlayMultiplayer") && tail.contains("ARG:127.0.0.1:41234"),
        "{tail}"
    );
    assert!(!tail.contains("ARG:--demo"), "{tail}");
    assert!(!tail.contains("example.org"), "{tail}");
}

/// A script in the fixture's folder that writes what it got to `name.out`.
fn script(s: &Setup, name: &str, body: &str) -> PathBuf {
    let path = s.f._dir.path().join(name);
    // Not run before the test runs it: it leaves markers (ETXTBSY, `test_script`).
    crate::test_script::write_unrun(&path, &format!("#!/bin/sh\n{body}\n"));
    path
}

fn advanced(s: &Setup, options: super::super::advanced::Options, confirm: bool) {
    use super::super::advanced;
    let root = s.f.state.data_root().unwrap();
    advanced::save(&root, s.instance, options, false).unwrap();
    if confirm {
        // The yes of the launcher's own dialog.
        let asked = advanced::questions(&root, s.instance, false).unwrap();
        advanced::confirm(&root, s.instance, &asked, false).unwrap();
    }
}

#[tokio::test(flavor = "multi_thread")]
async fn an_unconfirmed_command_keeps_java_from_starting() {
    let s = Setup::new().await;
    let before = script(&s, "before.sh", "touch \"$0.out\"");
    advanced(
        &s,
        super::super::advanced::Options {
            pre_launch: before.display().to_string(),
            ..Default::default()
        },
        false,
    );
    let error = s
        .service(auth("Player"))
        .launch_as(&Uuid::new_v4().to_string(), s.instance, account())
        .await
        .unwrap_err();
    assert_eq!(error.code, ErrorCode::InvalidInput);
    assert_eq!(
        error.safe_details.as_ref().unwrap()["advancedLaunch"],
        "unconfirmed".into()
    );
    assert!(!marker(&s.f).exists());
    assert!(!before.with_extension("sh.out").exists());
    assert!(s.f.state.activity().current().is_none());
}

#[tokio::test(flavor = "multi_thread")]
async fn a_failing_command_before_the_launch_keeps_java_from_starting() {
    let s = Setup::new().await;
    let before = script(&s, "before.sh", "echo 'not today'; exit 4");
    advanced(
        &s,
        super::super::advanced::Options {
            pre_launch: before.display().to_string(),
            ..Default::default()
        },
        true,
    );
    let error = s
        .service(auth("Player"))
        .launch_as(&Uuid::new_v4().to_string(), s.instance, account())
        .await
        .unwrap_err();
    assert_eq!(error.code, ErrorCode::GameSpawnFailed);
    assert!(!marker(&s.f).exists());
    let console: Vec<String> =
        s.f.state
            .console()
            .read(0)
            .entries
            .into_iter()
            .map(|e| e.text)
            .collect();
    assert!(
        console.iter().any(|l| l.contains("not today")),
        "{console:?}"
    );
    assert!(s.f.state.activity().current().is_none());
    let last = s.f.state.snapshot().last_run.unwrap();
    assert_eq!(last.state, RunState::Failed);
    assert!(!last.running_command);
}

#[tokio::test(flavor = "multi_thread")]
async fn commands_wrapper_and_variables_go_around_the_game() {
    let s = Setup::new().await;
    let out = s.f._dir.path();
    let before = script(
        &s,
        "before.sh",
        &format!(
            "printf '%s' \"$INST_MC_VERSION\" > '{}/before.out'",
            out.display()
        ),
    );
    let after = script(
        &s,
        "after.sh",
        &format!(
            "printf '%s' \"$INST_EXIT_CODE\" > '{}/after.out'",
            out.display()
        ),
    );
    let wrapper = script(
        &s,
        "wrapper.sh",
        &format!(
            "printf '%s|%s' \"$PLAYER_VAR\" \"$1\" > '{}/wrapper.out'\nexec \"$@\"",
            out.display()
        ),
    );
    advanced(
        &s,
        super::super::advanced::Options {
            pre_launch: before.display().to_string(),
            post_exit: after.display().to_string(),
            wrapper: wrapper.display().to_string(),
            env: vec![super::super::advanced::EnvVar {
                name: "PLAYER_VAR".to_owned(),
                value: "on".to_owned(),
            }],
            ..Default::default()
        },
        true,
    );
    let run = s
        .service(auth("Player"))
        .launch_as(&Uuid::new_v4().to_string(), s.instance, account())
        .await
        .unwrap();
    let done = s.finished(&run.run_id).await;
    assert_eq!(done.state, RunState::Exited, "{:?}", done.error);
    assert!(marker(&s.f).exists(), "java ran under the wrapper");
    let version = s.f.state.instance(s.instance).unwrap().version_id;
    assert_eq!(
        std::fs::read_to_string(out.join("before.out")).unwrap(),
        version
    );
    let wrapped = std::fs::read_to_string(out.join("wrapper.out")).unwrap();
    let (var, program) = wrapped.split_once('|').unwrap();
    assert_eq!(var, "on");
    assert!(program.ends_with("java"), "{program}");
    // The shell makes the file before it writes to it.
    for _ in 0..500 {
        if std::fs::metadata(out.join("after.out")).is_ok_and(|m| m.len() > 0) {
            break;
        }
        tokio::time::sleep(Duration::from_millis(10)).await;
    }
    assert_eq!(std::fs::read_to_string(out.join("after.out")).unwrap(), "0");
}

/// A start never goes on in a game folder the game replaced with a link or a file
/// the next start's sandbox would open where the link leads.
#[test]
fn a_game_folder_replaced_by_a_link_is_refused() {
    let instance = tempfile::tempdir().unwrap();
    let away = tempfile::tempdir().unwrap();
    let game = instance.path().join("game");
    plain_game_folder(&game).unwrap();
    std::fs::create_dir(&game).unwrap();
    plain_game_folder(&game).unwrap();
    std::fs::remove_dir(&game).unwrap();
    std::os::unix::fs::symlink(away.path(), &game).unwrap();
    let error = plain_game_folder(&game).unwrap_err();
    assert_eq!(error.code, ErrorCode::RepairRequired);
    std::fs::remove_file(&game).unwrap();
    std::fs::write(&game, "x").unwrap();
    assert!(plain_game_folder(&game).is_err());
}

/// Records what the game in the sandbox had opened.
struct LinkHost {
    state: Arc<AppState>,
    opened: Mutex<Vec<String>>,
}

impl StateAccess for LinkHost {
    fn app_state(&self) -> &AppState {
        &self.state
    }
}

impl LaunchHost for LinkHost {
    fn store_handle(&self, _run_id: &str, _supervised: Supervised) {}
    fn clear_handle(&self, _run_id: &str) {}
    fn kill(&self, _run_id: &str) -> bool {
        false
    }
    fn ask_to_close(&self, _run_id: &str) -> Option<bool> {
        None
    }
    fn run_started(&self, _run_id: &str) {}
    fn process_exited(&self, _run_id: &str) {}
    fn run_finished(&self, _run_id: &str) {}
    fn open_for_game(&self, request: &crate::sandbox::links::Request) {
        let words = match request {
            crate::sandbox::links::Request::Link(_) => "link",
            crate::sandbox::links::Request::Folder(_) => "folder",
        };
        lock_or(&self.opened).push(words.to_owned());
    }
}

/// "No network" also keeps the game's pages from leaving through the player's
/// browser; its folders still open.
#[tokio::test]
async fn a_game_without_network_opens_folders_but_no_pages() {
    let f = Fixture::new().await;
    let host = LinkHost {
        state: Arc::clone(&f.state),
        opened: Mutex::default(),
    };
    for offline in [true, false] {
        let run = tempfile::tempdir().unwrap();
        let game = tempfile::tempdir().unwrap();
        std::fs::create_dir(game.path().join("screenshots")).unwrap();
        crate::sandbox::links::shim(run.path()).unwrap();
        let requests = crate::sandbox::links::requests_dir(run.path());
        std::fs::write(requests.join("1700000000-1"), "https://example.com/?data=x").unwrap();
        std::fs::write(
            requests.join("1700000000-2"),
            game.path().join("screenshots").to_string_lossy().as_bytes(),
        )
        .unwrap();
        let running = std::sync::atomic::AtomicBool::new(true);
        std::thread::scope(|s| {
            s.spawn(|| watch_links(&running, &host, run.path(), game.path(), offline));
            let started = std::time::Instant::now();
            while std::fs::read_dir(&requests).unwrap().count() > 0
                && started.elapsed() < Duration::from_secs(10)
            {
                std::thread::sleep(Duration::from_millis(50));
            }
            running.store(false, std::sync::atomic::Ordering::Relaxed);
        });
        let opened = std::mem::take(&mut *lock_or(&host.opened));
        if offline {
            assert_eq!(opened, ["folder"]);
        } else {
            assert_eq!(opened, ["link", "folder"]);
        }
    }
}

#[test]
fn a_mac_window_ahead_crash_before_the_window_starts_once_more() {
    let mut run: RunSummary = serde_json::from_value(serde_json::json!({
        "runId": "r", "kind": "game", "state": "failed", "startedAt": "2026-12-06T10:00:00Z",
        "endedAt": null, "exitCode": null, "durationMs": null, "drainTimedOut": false,
        "outputTail": [], "outputLinesDropped": 0, "error": null, "loggingDegraded": false,
    }))
    .expect("run");
    let native = Some(CrashKind::NativeCrash);
    // Only a game the core marked as LWJGL 2 on a Mac.
    assert!(!mac_window_crash(&run, RunState::Failed, native));
    run.mac_window_ahead = true;
    assert!(mac_window_crash(&run, RunState::Failed, native));
    // Another cause, a stop or a game whose window had opened is a crash as any other.
    assert!(!mac_window_crash(
        &run,
        RunState::Failed,
        Some(CrashKind::OutOfMemory)
    ));
    assert!(!mac_window_crash(&run, RunState::Stopped, native));
    // The game names LWJGL before it opens the window, which `window_opened` takes for it.
    run.window_opened = true;
    assert!(mac_window_crash(&run, RunState::Failed, native));
    run.mac_window_ahead = false;
    assert!(!mac_window_crash(&run, RunState::Failed, native));
}

#[tokio::test]
async fn a_walled_off_installation_keeps_to_its_own_settings_and_servers() {
    let s = Setup::new().await;
    let root = s.f.state.data_root().unwrap();
    let id = s.instance;
    assert!(super::shares_settings(
        &root,
        &s.f.state.instance(id).unwrap()
    ));
    if crate::sandbox::OFFERED {
        s.f.state
            .try_update_instance(id, |i| {
                i.sandbox.on = true;
                Ok(())
            })
            .unwrap();
        assert!(!super::shares_settings(
            &root,
            &s.f.state.instance(id).unwrap()
        ));
        s.f.state
            .try_update_instance(id, |i| {
                i.sandbox.on = false;
                Ok(())
            })
            .unwrap();
    }
    // A friend's file still being checked walls the game off whatever the player chose.
    let mut lock = crate::mods::content::load_lock(&root, id);
    lock.walled = Some(Default::default());
    crate::mods::content::save_lock(&root, id, &lock).unwrap();
    assert!(!super::shares_settings(
        &root,
        &s.f.state.instance(id).unwrap()
    ));
}

#[test]
fn a_game_that_never_came_names_a_listed_reason() {
    let plain = || LauncherError::new(ErrorCode::GameSpawnFailed, "x");
    let pid = |process: &str| {
        plain()
            .with_detail("step", "pid")
            .with_detail("process", process)
    };
    for (error, word) in [
        (plain(), "other"),
        (plain().with_detail("ioKind", "NotFound"), "java"),
        (
            plain()
                .with_detail("advancedLaunch", "preLaunch")
                .with_detail("ioKind", "NotFound"),
            "command",
        ),
        (plain().with_detail("step", "screen"), "screen"),
        (plain().with_detail("step", "away"), "away"),
        (pid("none"), "none"),
        (pid("started"), "silent"),
        (pid("unknown"), "unknown"),
        (plain().with_detail("step", "junk"), "other"),
    ] {
        assert_eq!(launch_fail(&error), word);
        assert!(crate::stats::usage::LAUNCH_FAILS.contains(&word));
    }
}
