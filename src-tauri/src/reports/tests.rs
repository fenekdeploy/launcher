use std::sync::Arc;

use super::*;
use crate::state::dto::{MutationRequest, SettingsPatch};
use crate::validation::MemoryPolicy;

/// Records what would be sent and answers with fixed statuses.
#[derive(Clone, Default)]
struct Fake {
    sent: Arc<Mutex<Vec<(String, Value)>>>,
    status: Arc<Mutex<u16>>,
    /// The work headers sent, and the bits a 428 asks for.
    work: Arc<Mutex<Vec<Option<String>>>>,
    asks: Arc<Mutex<Option<u32>>>,
}

impl Poster for Fake {
    fn post<'a>(
        &'a self,
        url: &'a str,
        gzip_json: Vec<u8>,
        work: Option<String>,
    ) -> std::pin::Pin<Box<dyn std::future::Future<Output = Result<Answer, String>> + Send + 'a>>
    {
        Box::pin(async move {
            self.work.lock().unwrap().push(work);
            let mut json = Vec::new();
            std::io::Read::read_to_end(
                &mut flate2::read::GzDecoder::new(&gzip_json[..]),
                &mut json,
            )
            .unwrap();
            self.sent
                .lock()
                .unwrap()
                .push((url.to_owned(), serde_json::from_slice(&json).unwrap()));
            Ok(Answer {
                status: *self.status.lock().unwrap(),
                bits: *self.asks.lock().unwrap(),
            })
        })
    }
}

fn setup(status: u16) -> (tempfile::TempDir, AppState, Reports, Fake) {
    let dir = tempfile::tempdir().unwrap();
    let root = DataRoot::new(dir.path().join("data")).unwrap();
    let state = AppState::initialize(
        Ok(root),
        "0.1.0",
        MemoryPolicy::from_physical_bytes(16 * 1024 * 1024 * 1024),
        Box::new(crate::state::NoopSink),
    );
    let fake = Fake::default();
    *fake.status.lock().unwrap() = status;
    let reports = Reports::new(Box::new(fake.clone()));
    (dir, state, reports, fake)
}

fn crashed_run(state: &AppState) -> Subject {
    let root = state.data_root().unwrap();
    let run = uuid::Uuid::new_v4();
    let logs = root.run_logs(run);
    fs::create_dir_all(&logs).unwrap();
    fs::write(
        logs.join("output.log"),
        "[Render thread/INFO]: Setting user: Steve_Secret\n\
         [Render thread/INFO]: [CHAT] <Steve_Secret> meet me at 203.0.113.5\n\
         java.lang.OutOfMemoryError: Java heap space\n",
    )
    .unwrap();
    let diagnosis = crate::launch::crash::CrashDiagnosis {
        kind: crate::launch::crash::CrashKind::OutOfMemory,
        details: [("memory".to_owned(), "2048".to_owned())].into(),
        evidence: vec!["java.lang.OutOfMemoryError: Java heap space".into()],
        suspects: Vec::new(),
        report: None,
        actions: Vec::new(),
        notes: Vec::new(),
        signature: String::new(),
        fix: Default::default(),
        ours: false,
        skins_fault: None,
        skins_eased: None,
        changes: None,
        in_world: None,
    };
    fs::write(
        logs.join("diagnosis.json"),
        serde_json::to_vec(&json!({ "analyzerVersion": 2, "diagnosis": diagnosis })).unwrap(),
    )
    .unwrap();
    Subject::Game {
        run_id: run.to_string(),
        instance_id: uuid::Uuid::new_v4().to_string(),
    }
}

#[tokio::test]
async fn a_game_report_is_scrubbed_previewed_and_sent_with_the_chosen_files() {
    let (_dir, state, reports, fake) = setup(201);
    let preview = reports.preview(&state, &crashed_run(&state), None).unwrap();
    assert_eq!(
        (preview.source.as_str(), preview.kind.as_str()),
        ("game", "out_of_memory")
    );
    let names: Vec<&str> = preview.files.iter().map(|f| f.name.as_str()).collect();
    assert_eq!(names, ["output.log", "diagnosis.json"]);
    let output = &preview.files[0].text;
    assert!(
        !output.contains("Steve_Secret") && !output.contains("203.0.113.5"),
        "{output}"
    );
    assert!(output.contains("OutOfMemoryError"));
    assert_eq!(preview.removed.chat_lines, 1);

    let delivery = reports
        .send(
            &state,
            &preview.id,
            &["output.log".to_owned()],
            "It crashed at night",
            None,
        )
        .await
        .unwrap();
    assert_eq!(delivery, Delivery::Sent);
    let (url, body) = fake.sent.lock().unwrap()[0].clone();
    assert_eq!(url, REPORTS_URL);
    // With its work: the report's own id, today, and a number that does it.
    let work = fake.work.lock().unwrap()[0].clone().unwrap();
    let parts: Vec<&str> = work.split(':').collect();
    assert_eq!(parts.len(), 3, "{work}");
    assert!(uuid::Uuid::parse_str(parts[0]).is_ok());
    assert_eq!(parts[1], Utc::now().date_naive().to_string());
    let digest = <sha2::Sha256 as sha2::Digest>::digest(
        format!("crash.lapi.sh|{}|{}|{}", parts[0], parts[1], parts[2]).as_bytes(),
    );
    assert!(crate::stats::zeros(&digest) >= WORK_BITS);
    assert_eq!(body["kind"], "out_of_memory");
    assert_eq!(
        body["files"].as_array().unwrap().len(),
        1,
        "only the chosen file"
    );
    assert_eq!(body["note"], "It crashed at night");
    assert_eq!(
        body["installId"],
        state.settings().install_id.unwrap().as_str()
    );
    assert!(
        fs::read_dir(outbox(&state.data_root().unwrap()))
            .unwrap()
            .next()
            .is_none()
    );
    // A preview is used once.
    assert!(
        reports
            .send(&state, &preview.id, &[], "", None)
            .await
            .is_err()
    );
}

#[tokio::test]
async fn an_unreachable_service_keeps_the_report_for_later() {
    let (_dir, state, reports, fake) = setup(503);
    let preview = reports.preview(&state, &crashed_run(&state), None).unwrap();
    let names: Vec<String> = preview.files.iter().map(|f| f.name.clone()).collect();
    assert_eq!(
        reports
            .send(&state, &preview.id, &names, "", None)
            .await
            .unwrap(),
        Delivery::Queued
    );
    let root = state.data_root().unwrap();
    let meta: Pending = fs::read_dir(outbox(&root))
        .unwrap()
        .flatten()
        .find(|e| e.file_name().to_string_lossy().ends_with(".meta.json"))
        .map(|e| serde_json::from_slice(&fs::read(e.path()).unwrap()).unwrap())
        .unwrap();
    assert_eq!(meta.attempts, 1);
    assert!(meta.next > Utc::now(), "not retried at once");
    // Later the service is back and the retry is due.
    *fake.status.lock().unwrap() = 201;
    for entry in fs::read_dir(outbox(&root)).unwrap().flatten() {
        if entry.file_name().to_string_lossy().ends_with(".meta.json") {
            let due = Pending {
                next: Utc::now(),
                ..meta.clone()
            };
            fs::write(entry.path(), serde_json::to_vec(&due).unwrap()).unwrap();
        }
    }
    reports.flush(&state).await;
    assert_eq!(fake.sent.lock().unwrap().len(), 2);
    assert!(fs::read_dir(outbox(&root)).unwrap().next().is_none());
}

#[tokio::test]
async fn a_service_that_asks_for_more_work_gets_it_and_a_known_report_is_done() {
    let (_dir, state, reports, fake) = setup(428);
    *fake.asks.lock().unwrap() = Some(12);
    let preview = reports.preview(&state, &crashed_run(&state), None).unwrap();
    assert_eq!(
        reports
            .send(&state, &preview.id, &[], "", None)
            .await
            .unwrap(),
        Delivery::Queued
    );
    // Asked once more at once with the bits asked; still refused, it waits
    // and remembers them.
    let work = fake.work.lock().unwrap().clone();
    assert_eq!(work.len(), 2);
    // The work each did, by its header's own id, day and nonce: the second does
    // the bits asked. (Its nonce may be the first's: the smallest nonce of 8 bits
    // has 12 one time in 16.)
    let done = |w: &Option<String>| {
        use sha2::{Digest, Sha256};
        let header = w.as_ref().unwrap();
        let mut parts = header.split(':');
        let (id, day, nonce) = (
            parts.next().unwrap(),
            parts.next().unwrap(),
            parts.next().unwrap(),
        );
        let digest = Sha256::digest(format!("crash.lapi.sh|{id}|{day}|{nonce}").as_bytes());
        crate::stats::zeros(&digest)
    };
    assert!(done(&work[0]) >= WORK_BITS);
    assert!(done(&work[1]) >= 12, "{work:?}");
    let root = state.data_root().unwrap();
    let meta_path = fs::read_dir(outbox(&root))
        .unwrap()
        .flatten()
        .find(|e| e.file_name().to_string_lossy().ends_with(".meta.json"))
        .unwrap()
        .path();
    let meta: Pending = serde_json::from_slice(&fs::read(&meta_path).unwrap()).unwrap();
    assert_eq!(meta.work_bits, Some(12));
    // A service asking for more than a launcher does, or junk, is not followed.
    assert_eq!(work_asked(br#"{"error":"work","bits":40}"#), None);
    assert_eq!(work_asked(br#"{"error":"other","bits":12}"#), None);
    assert_eq!(work_asked(b"not json"), None);
    assert_eq!(work_asked(br#"{"error":"work","bits":12}"#), Some(12));
    // The service already has it (an answer lost on the way): done.
    *fake.status.lock().unwrap() = 409;
    let due = Pending {
        next: Utc::now(),
        ..meta
    };
    fs::write(&meta_path, serde_json::to_vec(&due).unwrap()).unwrap();
    reports.flush(&state).await;
    assert!(fs::read_dir(outbox(&root)).unwrap().next().is_none());
}

#[tokio::test]
async fn a_launcher_failure_report_marks_the_record_sent() {
    let (_dir, state, reports, _fake) = setup(201);
    let logs = state.data_root().unwrap().path().join("logs");
    let mut failure = crate::journal::Failure::new(
        crate::journal::FailureKind::Panic,
        "0.1.0",
        "called `Option::unwrap()` on a `None` value",
    );
    failure.place = Some("src/state/mod.rs:42".into());
    failure.log_tail = vec!["INFO Launcher 0.1.0 started".into()];
    crate::journal::record(&logs, &failure).unwrap();
    let preview = reports
        .preview(
            &state,
            &Subject::Launcher {
                failure_id: failure.id.clone(),
            },
            None,
        )
        .unwrap();
    assert_eq!(preview.kind, "panic");
    assert_eq!(preview.signature, "panic:src/state/mod.rs:42");
    let names: Vec<String> = preview.files.iter().map(|f| f.name.clone()).collect();
    assert_eq!(names, ["failure.json", "launcher.log"]);
    reports
        .send(&state, &preview.id, &names, "", None)
        .await
        .unwrap();
    assert!(crate::journal::failures(&logs)[0].reported);
}

#[tokio::test]
async fn a_deferred_launcher_failure_keeps_its_original_version() {
    let (_dir, state, reports, fake) = setup(201);
    let logs = state.data_root().unwrap().path().join("logs");
    let failure = crate::journal::Failure::new(
        crate::journal::FailureKind::Hang,
        "1.0.0",
        "the launcher stopped answering",
    );
    crate::journal::record(&logs, &failure).unwrap();
    let preview = reports
        .preview(
            &state,
            &Subject::Launcher {
                failure_id: failure.id.clone(),
            },
            None,
        )
        .unwrap();
    let names: Vec<String> = preview.files.iter().map(|f| f.name.clone()).collect();
    reports
        .send(&state, &preview.id, &names, "", None)
        .await
        .unwrap();
    let sent = fake.sent.lock().unwrap();
    assert_eq!(sent.len(), 1);
    assert_eq!(sent[0].1["launcher"]["version"], "1.0.0");
    assert_ne!(state.app_version(), "1.0.0");
}

#[tokio::test]
async fn crash_statistics_no_longer_go_to_the_crash_service() {
    let (_dir, state, reports, fake) = setup(204);
    let event = Event {
        source: "game".into(),
        kind: "out_of_memory".into(),
        signature: "out_of_memory:".into(),
        launcher_version: "0.1.0".into(),
        os: "linux".into(),
        game_version: "1.21.1".into(),
        loader: "fabric".into(),
        loader_version: "0.18.2".into(),
        analyzer_version: 2,
        exit_code: Some(-1),
    };
    // A queue an earlier version left for crash.lapi.sh joins the own use
    // and goes; nothing is posted to crash.lapi.sh any more.
    let queue = stats_queue(&state.data_root().unwrap());
    fs::create_dir_all(queue.parent().unwrap()).unwrap();
    fs::write(&queue, serde_json::to_vec(&[&event, &event]).unwrap()).unwrap();
    reports.flush(&state).await;
    assert!(!queue.exists());
    assert!(fake.sent.lock().unwrap().is_empty());

    // Turned off: the queue left goes, and nothing is counted.
    fs::write(&queue, serde_json::to_vec(&[&event]).unwrap()).unwrap();
    state
        .set_app_settings(MutationRequest {
            request_id: uuid::Uuid::new_v4().to_string(),
            payload: SettingsPatch {
                stats: Some(false),
                ..SettingsPatch::default()
            },
        })
        .unwrap();
    forget_stats(&state);
    assert!(!queue.exists());
    count(&state, event);
    reports.flush(&state).await;
    assert!(fake.sent.lock().unwrap().is_empty());
}

#[test]
fn the_output_keeps_its_start_and_its_end() {
    let text: String = (0..3000).map(|i| format!("line {i}\n")).collect();
    let kept = start_and_end(&text);
    assert!(
        kept.starts_with("line 0\n"),
        "the start: Java, loader, mods"
    );
    assert!(kept.contains("line 299\n[… 1200 lines left out]\nline 1500"));
    assert!(kept.ends_with("line 2999"));
    let short = "one\ntwo";
    assert_eq!(start_and_end(short), short);
}

#[test]
fn the_graphics_come_from_the_crash_report_or_the_output() {
    let report = "-- System Details --\n\tBackend API: NVIDIA GeForce RTX 3060/PCIe/SSE2 GL version 4.6.0, NVIDIA Corporation\n";
    assert_eq!(
        graphics_line("", Some(report)).as_deref(),
        Some("NVIDIA GeForce RTX 3060/PCIe/SSE2 GL version 4.6.0, NVIDIA Corporation")
    );
    assert_eq!(
        graphics_line("Backend API: /home/someone/libGL.so", None),
        None
    );
    let report = "\tBackend API: AMD Radeon RX 6600 GL version 4.6, ATI Technologies\n";
    assert_eq!(
        graphics_line("", Some(report)).as_deref(),
        Some("AMD Radeon RX 6600 GL version 4.6, ATI Technologies")
    );
    let old =
        "\tGL info: ' Vendor: 'Intel' Version: '4.5.0' Renderer: 'Intel(R) UHD Graphics 620'\n";
    assert_eq!(
        graphics_line(old, None).as_deref(),
        Some("Intel(R) UHD Graphics 620")
    );
    assert_eq!(graphics_line("nothing here", None), None);
}

#[test]
fn mods_are_listed_with_hashes_and_the_launchers_own_marked() {
    let (_dir, state, _reports, _fake) = setup(201);
    let root = state.data_root().unwrap();
    let id: crate::storage::paths::InstanceId = uuid::Uuid::new_v4().to_string().parse().unwrap();
    let mods = root.game_dir(id).join("mods");
    fs::create_dir_all(&mods).unwrap();
    fs::write(mods.join("sodium.jar"), b"sodium").unwrap();
    fs::write(mods.join("old.jar.disabled"), b"old").unwrap();
    fs::write(mods.join("fenekskins-fabric-1.21-0.8.3.jar"), b"ours").unwrap();
    let lines = mod_list(&root, id, None);
    assert_eq!(lines.len(), 3, "{lines:?}");
    let sodium = lines.iter().find(|l| l.starts_with("sodium.jar")).unwrap();
    // SHA-1 of "sodium".
    assert!(sodium.contains("| sha1 "), "{sodium}");
    assert!(
        lines
            .iter()
            .any(|l| l.starts_with("old.jar.disabled [off]")),
        "{lines:?}"
    );
    assert!(
        lines.iter().any(
            |l| l.starts_with("fenekskins-") && l.ends_with("added by the launcher: skins mod")
        ),
        "{lines:?}"
    );
}

#[test]
fn a_report_names_the_catalogs_modpack_and_never_a_players_own() {
    let dir = tempfile::tempdir().unwrap();
    let root = DataRoot::new(dir.path().to_path_buf()).unwrap();
    let id: crate::storage::paths::InstanceId = uuid::Uuid::new_v4().to_string().parse().unwrap();
    fs::create_dir_all(root.instance_dir(id)).unwrap();
    let version = uuid::Uuid::new_v4().to_string();
    let named = |share: Option<&str>| {
        let pack = serde_json::from_value(json!({
            "projectId": uuid::Uuid::new_v4().to_string(),
            "versionId": version,
            "title": "Cozy Valley",
            "versionNumber": "1.7.0",
            "installedAt": 1,
            "share": share,
        }))
        .unwrap();
        let lock = crate::mods::content::ContentLock {
            schema_version: crate::storage::document::SCHEMA_VERSION,
            pack: Some(pack),
            ..Default::default()
        };
        crate::mods::content::save_lock(&root, id, &lock).unwrap();
        pack_facts(&root, id)
    };
    assert_eq!(
        named(None),
        json!({ "title": "Cozy Valley", "number": "1.7.0", "version": version })
    );
    assert_eq!(named(Some("K7Q2M9XA")), Value::Null);
}

#[tokio::test]
async fn a_report_names_the_system_and_the_window_engine() {
    let (_dir, state, reports, fake) = setup(201);
    let preview = reports.preview(&state, &crashed_run(&state), None).unwrap();
    reports
        .send(&state, &preview.id, &[], "", None)
        .await
        .unwrap();
    let (_, body) = fake.sent.lock().unwrap()[0].clone();
    let launcher = &body["launcher"];
    assert_eq!(
        launcher["osVersion"],
        crate::stats::system::facts().os_version.as_str()
    );
    assert_eq!(launcher["memoryGiB"], "16-32");
    assert_eq!(launcher["channel"], "stable");
    assert!(launcher["bundle"].is_string() && launcher["webview"].is_string());
}

#[tokio::test]
async fn a_game_stopped_with_a_snapshot_of_its_threads_is_reported_as_frozen() {
    let (_dir, state, reports, _fake) = setup(201);
    let root = state.data_root().unwrap();
    let run = uuid::Uuid::new_v4();
    let logs = root.run_logs(run);
    fs::create_dir_all(&logs).unwrap();
    fs::write(
        logs.join("output.log"),
        "[Render thread/INFO]: Loaded\n\
         Full thread dump OpenJDK 64-Bit Server VM:\n\n\
         \"Render thread\" #1 prio=5 runnable\n   java.lang.Thread.State: RUNNABLE\n\
         \tat org.lwjgl.opengl.GL11C.nglFinish(Native Method)\n\
         \tat net.minecraft.client.renderer.GameRenderer.render(GameRenderer.java:812)\n",
    )
    .unwrap();
    let subject = Subject::Game {
        run_id: run.to_string(),
        instance_id: uuid::Uuid::new_v4().to_string(),
    };
    let preview = reports.preview(&state, &subject, None).unwrap();
    assert_eq!(preview.kind, "game_hang");
    assert_eq!(
        preview.signature,
        "game_hang:org.lwjgl.opengl.GL11C.nglFinish,net.minecraft.client.renderer.GameRenderer.render"
    );
    // Windows' snapshot is a file of its own beside the output.
    fs::write(logs.join("output.log"), "[Render thread/INFO]: Loaded\n").unwrap();
    fs::write(
        logs.join(crate::launch::hang::THREADS_FILE),
        "4242:\n\"Render thread\" #1\n\tat a.b.C.d(C.java:1)\n",
    )
    .unwrap();
    let preview = reports.preview(&state, &subject, None).unwrap();
    assert_eq!(preview.signature, "game_hang:a.b.C.d");
    assert!(preview.files.iter().any(|f| f.name == "threads.txt"));
}

#[tokio::test]
async fn a_crash_search_result_goes_with_its_crash_only_when_sound() {
    let (_dir, state, reports, fake) = setup(201);
    let subject = crashed_run(&state);
    let Subject::Game { run_id, .. } = &subject else {
        unreachable!()
    };
    let logs = state
        .data_root()
        .unwrap()
        .run_logs(uuid::Uuid::parse_str(run_id).unwrap());
    // A planted record is no result.
    fs::write(
        logs.join(crate::bisect::result::FILE),
        r#"{"end":"found","mods":["../Steve_Secret"],"runs":3}"#,
    )
    .unwrap();
    let preview = reports.preview(&state, &subject, None).unwrap();
    assert!(preview.summary.get("search").is_none());
    assert!(
        preview
            .files
            .iter()
            .all(|f| f.name != crate::bisect::result::FILE)
    );

    crate::bisect::result::Record {
        end: "found".to_owned(),
        mods: vec!["entityculling".to_owned()],
        versions: vec!["1.7.3".to_owned()],
        runs: 7,
    }
    .save(&logs);
    let preview = reports.preview(&state, &subject, None).unwrap();
    assert_eq!(
        preview.summary["search"],
        json!({ "end": "found", "mods": ["entityculling"], "versions": ["1.7.3"], "runs": 7 })
    );
    // The player sees it among the files.
    assert!(
        preview
            .files
            .iter()
            .any(|f| f.name == crate::bisect::result::FILE)
    );
    reports
        .send(&state, &preview.id, &[], "", None)
        .await
        .unwrap();
    let (_, body) = fake.sent.lock().unwrap()[0].clone();
    assert_eq!(body["summary"]["search"]["mods"], json!(["entityculling"]));
}

#[tokio::test]
async fn a_world_server_report_hides_the_guests_and_says_crash_or_hang() {
    let (_dir, state, reports, fake) = setup(201);
    let root = state.data_root().unwrap();
    let world = crate::worlds::world::create(
        &root,
        "Island",
        "1.21.1",
        crate::worlds::properties::WorldSettings::default(),
    )
    .unwrap();
    let server = root.world_server_dir(world.id);
    // What a real run leaves: the folder as the launcher prepares it, no log in it, and
    // the last lines of the console in memory.
    let world = crate::worlds::world::accept_eula(&root, world.id).unwrap();
    let nick = |name| crate::worlds::identity::Nick::parse(name).unwrap();
    crate::worlds::world::prepare_run(
        &root,
        &world,
        &crate::worlds::properties::RunBinding {
            port: 25001,
            rcon_port: 25002,
            rcon_password: crate::secrets::SecretString::new("secret"),
            most_view_distance: None,
        },
        &[nick("Mitya_2014"), nick("Quiet_Ann")],
        None,
    )
    .unwrap();
    fs::write(
        server.join("usercache.json"),
        r#"[{"name":"Past_Guest","uuid":"x","expiresOn":"y"}]"#,
    )
    .unwrap();
    let mut console = crate::worlds::console::Console::default();
    for line in [
        "[21:24:25] [Server thread/INFO]: Mitya_2014[/203.0.113.9:52494] logged in with entity id 1",
        "[21:24:25] [Server thread/INFO]: Mitya_2014 joined the game",
        "[21:24:50] [Server thread/INFO]: Quiet_Ann was slain by Past_Guest",
        "[21:25:00] [Server thread/ERROR]: Encountered an unexpected exception",
    ] {
        console.push(line);
    }
    crate::worlds::console::keep_ended(world.id, &console);
    fs::create_dir_all(server.join("crash-reports")).unwrap();
    fs::write(
        server.join("crash-reports/crash-2026-11-16_21.25.00-server.txt"),
        "---- Minecraft Crash Report ----\n\nDescription: Exception in server tick loop\n\n\
         java.lang.NullPointerException: boom\n\tat a.b.C.d(C.java:1)\n",
    )
    .unwrap();
    let subject = Subject::World {
        world_id: world.id.to_string(),
    };
    let preview = reports.preview(&state, &subject, None).unwrap();
    assert_eq!(
        (preview.source.as_str(), preview.kind.as_str()),
        ("game", "world_server_crash")
    );
    assert_eq!(
        preview.signature,
        "Exception in server tick loop | java.lang.NullPointerException: boom"
    );
    let names: Vec<&str> = preview.files.iter().map(|f| f.name.as_str()).collect();
    assert_eq!(names, ["latest.log", crate::launch::crash::REPORT_COPY]);
    let log = &preview.files[0].text;
    assert!(
        ["Mitya_2014", "Quiet_Ann", "Past_Guest", "203.0.113.9"]
            .iter()
            .all(|hidden| !log.contains(hidden)),
        "{log}"
    );
    assert!(log.contains("Encountered an unexpected exception"), "{log}");
    assert_eq!(preview.game.as_ref().unwrap().version, "1.21.1");

    // A snapshot of its threads newer than the crash report: it hung.
    std::thread::sleep(Duration::from_millis(20));
    fs::write(
        server.join(crate::launch::hang::THREADS_FILE),
        "\"Server thread\" #1\n   java.lang.Thread.State: RUNNABLE\n\tat a.b.Loop.spin(Loop.java:3)\n",
    )
    .unwrap();
    let hung = reports.preview(&state, &subject, None).unwrap();
    assert_eq!(hung.kind, "world_server_hang");

    reports
        .send(&state, &preview.id, &["latest.log".to_owned()], "", None)
        .await
        .unwrap();
    assert_eq!(fake.sent.lock().unwrap().len(), 1);

    for junk in ["", "../x", "not-a-world"] {
        let subject = Subject::World {
            world_id: junk.to_owned(),
        };
        assert!(reports.preview(&state, &subject, None).is_err());
    }
}

#[test]
fn server_log_nicks_are_found_where_players_come_and_go() {
    let log = "[10:00:00] [Server thread/INFO]: Alex_1[/127.0.0.1:1] logged in with entity id 3\n\
               [10:00:01] [Server thread/INFO]: Alex_1 joined the game\n\
               [10:00:02] [Server thread/INFO]: <Bob> hi\n\
               [10:00:03] [Server thread/INFO]: Bob left the game\n";
    assert_eq!(log_nicks(log), ["Alex_1", "Bob"]);
    // The console's folded lines, a mod loader's, and the line before a sign-in.
    let folded = "[Server thread/INFO] net.minecraft.class_3324: OtherKid[/203.0.113.5:4] logged in\n\
                  [12:00:00] [Server thread/INFO] [minecraft/MinecraftServer]: Mia left the game\n\
                  [User Authenticator #1/INFO] a.b$C: UUID of player Zed is 0-0\n\
                  [Render thread/INFO] mod.Loader: the world joined the game\n";
    assert_eq!(log_nicks(folded), ["Mia", "OtherKid", "Zed"]);
    let chat = "[12:00:01] [Render thread/INFO]: [System] [CHAT] Kim joined the game\n\
<log4j:Message><![CDATA[[CHAT] Lee left the game]]></log4j:Message>";
    assert_eq!(log_nicks(chat), ["Kim", "Lee"]);
}

// Sparse files take no disk on Unix only.
#[cfg(unix)]
#[test]
fn a_game_file_is_read_only_at_its_end() {
    let dir = tempfile::tempdir().unwrap();
    std::fs::create_dir(dir.path().join("logs")).unwrap();
    let path = dir.path().join("logs/debug.log");
    let file = std::fs::File::create(&path).unwrap();
    // Sparse: no disk is used for it.
    file.set_len(3 << 30).unwrap();
    drop(file);
    let text = read_game_text(dir.path(), Path::new("logs/debug.log")).unwrap();
    assert_eq!(text.len() as u64, GAME_FILE_BYTES);
}

#[cfg(unix)]
#[test]
fn a_game_file_is_never_read_through_a_link() {
    let dir = tempfile::tempdir().unwrap();
    let outside = dir.path().join("outside");
    std::fs::create_dir(&outside).unwrap();
    std::fs::write(outside.join("latest.log"), "PRIVATE").unwrap();
    let server = dir.path().join("server");
    std::fs::create_dir(&server).unwrap();
    std::os::unix::fs::symlink(&outside, server.join("logs")).unwrap();
    assert_eq!(read_game_text(&server, Path::new("logs/latest.log")), None);
    std::fs::remove_file(server.join("logs")).unwrap();
    std::fs::create_dir(server.join("logs")).unwrap();
    std::os::unix::fs::symlink(outside.join("latest.log"), server.join("logs/latest.log")).unwrap();
    assert_eq!(read_game_text(&server, Path::new("logs/latest.log")), None);
}

/// A mod's hash in the report is read from the jar as it is now: a link a game
/// swapped in is never followed (a link to `/dev/zero` would never end), a pipe is
/// never waited on, and a plain jar still gets its hash.
#[cfg(unix)]
#[test]
fn a_mods_hash_never_follows_a_link_or_waits_on_a_pipe() {
    let game = tempfile::tempdir().unwrap();
    let mods = game.path().join("mods");
    fs::create_dir_all(&mods).unwrap();
    fs::write(mods.join("plain.jar"), b"abc").unwrap();
    assert_eq!(
        super::sha1_of_game_file(game.path(), Path::new("mods/plain.jar")).as_deref(),
        Some("a9993e364706816aba3e25717850c26c9cd0d89d")
    );
    std::os::unix::fs::symlink("/dev/zero", mods.join("zero.jar")).unwrap();
    assert_eq!(
        super::sha1_of_game_file(game.path(), Path::new("mods/zero.jar")),
        None
    );
    crate::test_script::fifo(mods.join("pipe.jar"));
    let (sent, got) = std::sync::mpsc::channel();
    let base = game.path().to_path_buf();
    std::thread::spawn(move || {
        sent.send(super::sha1_of_game_file(&base, Path::new("mods/pipe.jar")))
    });
    let hashed = got
        .recv_timeout(std::time::Duration::from_secs(10))
        .expect("a pipe is never waited on");
    assert_eq!(hashed, None);
}

/// The launcher account's nick is a name of the player's too: the launcher's log can
/// hold it, so what leaves the computer has it replaced like a game nick.
#[test]
fn the_launcher_accounts_nick_is_hidden_like_a_game_nick() {
    let (_dir, state, _reports, _fake) = setup(200);
    state
        .update_accounts_file(Box::new(|file| {
            file.launcher_account = Some(crate::storage::models::LauncherAccountRecord {
                id: "a1".into(),
                nick: "Fennec_Fan".into(),
                email_verified: true,
            });
        }))
        .unwrap();
    let root = state.require_data_root().unwrap();
    let cx = scrub_context(&state, &root, None);
    assert!(cx.names.iter().any(|name| name == "Fennec_Fan"));
    let (out, counts) = scrub::text("Friends: Fennec_Fan is online", &cx);
    assert!(!out.contains("Fennec_Fan"), "{out}");
    assert!(counts.names >= 1);
}

#[test]
fn a_cut_text_fits_its_room() {
    for (text, max) in [
        ("one\ntwo\nthree\n".repeat(20), 100),
        ("x".repeat(500), 100),
        (format!("{}\n", "y".repeat(500)), 100),
        ("\u{1f600}".repeat(100), 51),
        ("z".repeat(50), 10),
    ] {
        let cut = newest(&text, max);
        assert!(cut.len() <= max, "{} > {max}", cut.len());
        assert!(!cut.trim_end().ends_with("left out]"), "{cut}");
    }
    assert_eq!(newest("short", 100), "short");
}

/// A phone's list of memory alone is longer than a report: the crashed thread, which
/// stands before it, stays, and so does the memory at the end.
#[test]
fn a_long_java_error_keeps_its_crashed_thread() {
    let start = "---------------  T H R E A D  ---------------\nC  [libIMGegl.so+0x35eb0]\n";
    let maps = "7248f53000-7248f6d000 r--p /vendor/lib64/libIMGegl.so \u{1f600}\n".repeat(20_000);
    let cut = jvm_error(&format!("{start}{maps}MemAvailable: 485536 kB\n"));
    assert!(cut.len() <= MAX_FILE_BYTES, "{}", cut.len());
    assert!(cut.starts_with(start));
    assert!(cut.ends_with("MemAvailable: 485536 kB\n"));
    assert_eq!(cut.matches("lines left out]").count(), 1);
    assert_eq!(jvm_error(start), start);
}

#[tokio::test]
async fn too_many_reports_are_tried_again_under_a_new_id() {
    let (_dir, state, reports, fake) = setup(429);
    let preview = reports.preview(&state, &crashed_run(&state), None).unwrap();
    let delivery = reports
        .send(&state, &preview.id, &["output.log".to_owned()], "", None)
        .await
        .unwrap();
    assert_eq!(delivery, Delivery::Queued);
    let first = fake.work.lock().unwrap()[0].clone().unwrap();
    let first = first.split(':').next().unwrap().to_owned();
    let dir = outbox(&state.data_root().unwrap());
    let mut names: Vec<String> = fs::read_dir(&dir)
        .unwrap()
        .map(|e| e.unwrap().file_name().into_string().unwrap())
        .collect();
    names.sort();
    assert_eq!(names.len(), 2, "{names:?}");
    let id = names[0].strip_suffix(".json.gz").unwrap().to_owned();
    assert_eq!(names[1], format!("{id}.meta.json"));
    assert_ne!(id, first);
    *fake.status.lock().unwrap() = 201;
    assert_eq!(
        reports
            .deliver(&state, &state.data_root().unwrap(), &id)
            .await,
        Delivery::Sent
    );
    assert_eq!(fs::read_dir(&dir).unwrap().count(), 0);
}

#[tokio::test]
async fn a_report_that_could_not_be_saved_can_be_sent_again() {
    let (_dir, state, reports, _fake) = setup(201);
    let preview = reports.preview(&state, &crashed_run(&state), None).unwrap();
    let dir = outbox(&state.data_root().unwrap());
    fs::create_dir_all(dir.parent().unwrap()).unwrap();
    let _ = fs::remove_dir_all(&dir);
    fs::write(&dir, b"in the way").unwrap();
    let files = ["output.log".to_owned()];
    assert!(
        reports
            .send(&state, &preview.id, &files, "", None)
            .await
            .is_err()
    );
    fs::remove_file(&dir).unwrap();
    let sent = reports.send(&state, &preview.id, &files, "", None).await;
    assert_eq!(sent.unwrap(), Delivery::Sent);
}

#[tokio::test]
async fn a_report_the_service_refuses_is_said_to_be_refused() {
    for status in [400, 413, 415, 422] {
        let (_dir, state, reports, _fake) = setup(status);
        let preview = reports.preview(&state, &crashed_run(&state), None).unwrap();
        let sent = reports.send(&state, &preview.id, &[], "", None).await;
        assert_eq!(sent.unwrap(), Delivery::Refused, "{status}");
        let dir = outbox(&state.data_root().unwrap());
        assert_eq!(fs::read_dir(&dir).unwrap().count(), 0);
    }
}

#[test]
fn a_signature_fits_the_services_limit() {
    assert_eq!(within_limit("short".to_owned()), "short");
    let long = within_limit("\u{1f600}".repeat(100));
    assert!(long.len() <= MAX_SIGNATURE_BYTES && long.len() > MAX_SIGNATURE_BYTES - 4);
}

/// An installation whose last start is `run`'s, as the launcher records both.
fn played(
    root: &DataRoot,
    run: uuid::Uuid,
    at: DateTime<Utc>,
) -> crate::storage::paths::InstanceId {
    let id: crate::storage::paths::InstanceId = uuid::Uuid::new_v4().to_string().parse().unwrap();
    let print = json!({
        "format": 1, "at": at, "launcher": "1.2.10", "game": "1.21.1", "heapMib": 2048,
    });
    let bytes = serde_json::to_vec(&print).unwrap();
    for (dir, name) in [
        (
            root.instance_dir(id),
            crate::launch::fingerprint::LAST_START_FILE,
        ),
        (root.run_logs(run), crate::launch::fingerprint::START_FILE),
    ] {
        fs::create_dir_all(&dir).unwrap();
        fs::write(dir.join(name), &bytes).unwrap();
    }
    id
}

/// Every file under `dir` with its bytes; of the lock that the open launcher holds only
/// its size, as Windows lets nobody else read it.
fn all_files(root: &DataRoot) -> std::collections::BTreeMap<PathBuf, Vec<u8>> {
    let held = root.supervisor_lock();
    walkdir_files(root.path())
        .into_iter()
        .map(|p| {
            let bytes = if p == held {
                fs::metadata(&p).unwrap().len().to_le_bytes().to_vec()
            } else {
                fs::read(&p).unwrap()
            };
            (p, bytes)
        })
        .collect()
}

fn walkdir_files(dir: &Path) -> Vec<PathBuf> {
    fs::read_dir(dir)
        .unwrap()
        .flatten()
        .flat_map(|e| {
            if e.path().is_dir() {
                walkdir_files(&e.path())
            } else {
                vec![e.path()]
            }
        })
        .collect()
}

#[test]
fn the_uninstaller_gets_the_last_games_logs_scrubbed_and_nothing_changes() {
    let (_dir, state, _reports, _fake) = setup(201);
    let root = state.data_root().unwrap();
    state
        .update_accounts_file(Box::new(|accounts| {
            accounts
                .accounts
                .push(crate::storage::models::AccountRecord {
                    profile_id: "p".into(),
                    profile_name: "Steve_Secret".into(),
                    vault_key: "k".into(),
                });
        }))
        .unwrap();
    // An older good game, and the crashed one after it.
    let old = uuid::Uuid::new_v4();
    played(&root, old, Utc::now() - chrono::Duration::days(2));
    fs::write(root.run_logs(old).join("output.log"), "an older game\n").unwrap();
    let Subject::Game { run_id, .. } = crashed_run(&state) else {
        unreachable!()
    };
    // Friends came to its world: their nicks go too.
    let output = root.run_logs(run_id.parse().unwrap()).join("output.log");
    let mut text = fs::read_to_string(&output).unwrap();
    text.push_str("[Server thread/INFO] a.b: OtherKid[/203.0.113.5:4] logged in\n");
    text.push_str("[12:00:00] [Server thread/WARN]: OtherKid moved too quickly!\n");
    fs::write(&output, text).unwrap();
    let at = Utc::now() - chrono::Duration::hours(1);
    played(&root, run_id.parse().unwrap(), at);
    fs::create_dir_all(root.logs_dir()).unwrap();
    fs::write(
        root.logs_dir().join(crate::journal::LOG_FILE),
        "Signed in as Steve_Secret\nThe game ended\n",
    )
    .unwrap();
    let failure = crate::journal::Failure::new(
        crate::journal::FailureKind::Panic,
        "1.2.10",
        "failed for Steve_Secret",
    );
    crate::journal::record(&root.logs_dir(), &failure).unwrap();

    // The launcher is still open: it holds the folder's lock, and nothing is written.
    let before = all_files(&root);
    let seen = AppState::observe(
        root.clone(),
        "1.2.10",
        MemoryPolicy::from_physical_bytes(16 * 1024 * 1024 * 1024),
    )
    .unwrap();
    let leaving = uninstall::collect(&seen, None, Utc::now());
    assert_eq!(all_files(&root), before);

    assert_eq!(leaving.crash, "out_of_memory");
    assert_eq!(leaving.played, Some(at));
    assert_eq!(leaving.memory_gib, "16-32");
    let names: Vec<&str> = leaving.files.iter().map(|f| f.name.as_str()).collect();
    assert_eq!(
        names,
        [
            "diagnosis.json",
            "failure.json",
            "launcher.log",
            "output.log"
        ]
    );
    let all = serde_json::to_string(&leaving).unwrap();
    for secret in ["Steve_Secret", "OtherKid", "203.0.113.5", "an older game"] {
        assert!(!all.contains(secret), "{secret} in {all}");
    }
    assert!(all.contains("OutOfMemoryError") && !all.contains('\n'));

    // Accounts that are there but cannot be read: their names could not be hidden.
    fs::write(root.accounts(), "{").unwrap();
    let blind = AppState::observe(
        root,
        "1.2.10",
        MemoryPolicy::from_physical_bytes(16 * 1024 * 1024 * 1024),
    );
    assert!(blind.is_err());
}

#[test]
fn only_its_one_argument_asks_for_the_uninstallers_logs() {
    let args = |list: &[&str]| list.iter().map(|s| (*s).to_owned()).collect::<Vec<_>>();
    for other in [
        args(&["launcher"]),
        args(&["launcher", "fenek://open/--uninstall-report"]),
        args(&["launcher", "--uninstall-report", "x"]),
        args(&["launcher", "--background", "--uninstall-report"]),
    ] {
        assert_eq!(uninstall::from_command_line(&other), None, "{other:?}");
    }
}
