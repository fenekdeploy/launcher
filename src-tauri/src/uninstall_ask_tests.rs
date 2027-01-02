use std::path::Path;

use serde_json::json;

use super::*;
use crate::loader::{LoaderChoice, LoaderKind};
use crate::state::dto::{CreateInstancePayload, MutationRequest};
use crate::storage::paths::DataRoot;
use crate::validation::MemoryPolicy;

const LOG: &str = "[Render thread/INFO]: Setting user: Steve_Secret\n\
    [Render thread/INFO]: [CHAT] <Steve_Secret> meet me at 203.0.113.5\n\
    [Server thread/WARN]: Can't keep up!\n\
    java.lang.RuntimeException: boom\n\tat x.sodium.Y.z(Y.java:1)\n";

fn asked(words: &str) -> Asked {
    Asked {
        lang: "ru-RU".to_owned(),
        words: words.to_owned(),
    }
}

fn jar(mods: &Path, id: &str) {
    let mut zip =
        zip::ZipWriter::new(std::fs::File::create(mods.join(format!("{id}.jar"))).unwrap());
    zip.start_file("fabric.mod.json", zip::write::SimpleFileOptions::default())
        .unwrap();
    let manifest = json!({"schemaVersion": 1, "id": id, "name": "Sodium", "version": "1.0.0"});
    zip.write_all(manifest.to_string().as_bytes()).unwrap();
    zip.finish().unwrap();
}

/// A launcher with one installation, Fabric with Sodium, whose last game crashed or not.
fn played(crash: Option<CrashKind>) -> (tempfile::TempDir, AppState) {
    let dir = tempfile::tempdir().unwrap();
    let root = DataRoot::new(dir.path().join("data")).unwrap();
    let state = AppState::initialize(
        Ok(root.clone()),
        "1.2.10",
        MemoryPolicy::from_physical_bytes(16 * 1024 * 1024 * 1024),
        Box::new(crate::state::NoopSink),
    );
    let made = state
        .create_instance(MutationRequest {
            request_id: uuid::Uuid::new_v4().to_string(),
            payload: CreateInstancePayload {
                liteloader: false,
                display_name: "Test".into(),
                version_id: "1.21.1".into(),
                loader: Some(LoaderChoice {
                    kind: LoaderKind::Fabric,
                    version: "0.16.9".into(),
                }),
            },
        })
        .unwrap();
    let mods = root.game_dir(made.id).join("mods");
    std::fs::create_dir_all(&mods).unwrap();
    jar(&mods, "sodium");
    let run = uuid::Uuid::new_v4();
    let print = json!({
        "format": 1, "at": chrono::Utc::now(), "launcher": "1.2.10", "game": "1.21.1",
        "heapMib": 2048,
    });
    let logs = root.run_logs(run);
    std::fs::create_dir_all(&logs).unwrap();
    for file in [
        root.instance_dir(made.id)
            .join(crate::launch::fingerprint::LAST_START_FILE),
        logs.join(crate::launch::fingerprint::START_FILE),
    ] {
        std::fs::write(file, print.to_string()).unwrap();
    }
    std::fs::write(logs.join("output.log"), LOG).unwrap();
    if let Some(kind) = crash {
        let kept = json!({"analyzerVersion": 1, "diagnosis": CrashDiagnosis {
            kind,
            details: [("modId".to_owned(), "iris".to_owned())].into(),
            evidence: Vec::new(),
            suspects: Vec::new(),
            report: None,
            actions: vec![CrashAction::OpenMods, CrashAction::Repair],
            notes: Vec::new(),
            signature: "mixin_failed:x".into(),
            fix: Default::default(),
            ours: false,
            skins_fault: None,
            skins_eased: None,
            changes: None,
            in_world: None,
        }});
        let file = logs.join(crate::launch::crash::DIAGNOSIS_FILE);
        std::fs::write(file, kept.to_string()).unwrap();
    }
    (dir, state)
}

#[test]
fn the_question_holds_the_last_game_and_nothing_private() {
    let (_dir, state) = played(Some(CrashKind::MixinFailed));
    let (question, last) = compose(&state, &asked("  не\u{202E}\nзапускается \u{0}"));
    assert!(last.is_some());
    assert_eq!(
        (question.lang.as_str(), question.game.as_str()),
        ("ru", "1.21.1")
    );
    assert_eq!(question.loader, "fabric");
    assert_eq!(question.kind, "mixin_failed");
    assert_eq!(question.signature, "mixin_failed:x");
    assert_eq!(question.mods.len(), 1);
    assert!(question.log.contains("boom"));
    let leaving = question.leaving.as_ref().unwrap();
    assert_eq!(leaving.words, "не запускается");
    assert_eq!(leaving.last, "crash");
    assert!(leaving.memory > 0);
    assert!(
        leaving
            .notes
            .starts_with("Launcher: mixin_failed, mod iris\n")
    );
    assert!(leaving.notes.contains("Can't keep up!"));
    let sent = serde_json::to_string(&question).unwrap();
    for secret in ["Steve_Secret", "203.0.113.5", "meet me"] {
        assert!(!sent.contains(secret), "{secret} in {sent}");
    }

    let (_dir, state) = played(None);
    let (question, _) = compose(&state, &asked(&"ы".repeat(900)));
    let leaving = question.leaving.unwrap();
    assert_eq!((leaving.last, question.kind.as_str()), ("fine", "unknown"));
    assert_eq!(leaving.words.chars().count(), MAX_WORDS);
    assert!(!leaving.notes.contains("Launcher:"));
}

#[test]
fn a_launcher_without_a_game_still_asks_with_the_words_alone() {
    let dir = tempfile::tempdir().unwrap();
    let state = AppState::initialize(
        DataRoot::new(dir.path().join("data")),
        "1.2.10",
        MemoryPolicy::from_physical_bytes(16 * 1024 * 1024 * 1024),
        Box::new(crate::state::NoopSink),
    );
    let (question, last) = compose(&state, &asked("не входит"));
    assert!(last.is_none() && question.log.is_empty() && question.mods.is_empty());
    assert_eq!(question.leaving.unwrap().last, "never");
}

#[test]
fn a_button_stays_only_where_it_does_something() {
    let (_dir, state) = played(Some(CrashKind::MixinFailed));
    let last = topics::last_game(&state).unwrap();
    let root = state.data_root().unwrap();
    let mods = help::mods_of(&root, last.instance.id);
    let said = |last: Option<&LastGame>, button: &'static str, about: &str| {
        let cause = "Sodium мешает".to_owned();
        settled(&state, last, &mods, cause, button, about.to_owned())
    };
    let off = said(Some(&last), topics::DISABLE_MOD, "sodium");
    assert_eq!(
        (off.button.as_str(), off.about.as_str(), off.name.as_str()),
        // A jar put in by hand has no title from the catalog.
        ("disable-mod", "sodium", "")
    );
    for (button, about, works) in [
        (topics::DISABLE_MOD, "gone", false),
        (topics::DISABLE_MOD, "", false),
        (topics::UPDATE_MOD, "sodium", true),
        (topics::MEMORY, "", true),
        (topics::REPAIR, "", true),
        // The version's own Java ran already.
        (topics::JAVA, "", false),
        (topics::GRAPHICS, "", crate::compat::OFFERED),
        (topics::SMOOTH, "", true),
        (topics::AGAIN, "", true),
        ("nick", "", true),
    ] {
        let said = said(Some(&last), button, about);
        assert_eq!(said.button == button, works, "{button} {about}");
        assert_eq!(said.button.is_empty(), !works, "{button} {about}");
    }
    for button in [
        topics::MEMORY,
        topics::REPAIR,
        topics::SMOOTH,
        topics::AGAIN,
    ] {
        assert_eq!(said(None, button, "").button, "", "{button}");
    }
    // A game that did not crash has nothing of a crash to mend.
    let (_dir, state) = played(None);
    let fine = topics::last_game(&state).unwrap();
    for topic in topics::FIXES {
        assert!(
            fitted(&state, &fine, topic, Some("sodium")).is_none(),
            "{topic}"
        );
    }
}

#[test]
fn the_fix_goes_first_into_the_crash_window() {
    let (_dir, state) = played(Some(CrashKind::MixinFailed));
    let last = topics::last_game(&state).unwrap();
    let fit = |topic, about| fitted(&state, &last, topic, about).unwrap();
    let (action, d) = fit(topics::DISABLE_MOD, Some("sodium"));
    assert_eq!(action, CrashAction::DisableMod);
    assert_eq!(d.actions[0], CrashAction::DisableMod);
    assert_eq!(d.fix.disable.as_deref(), Some("sodium.jar"));
    assert_eq!(d.details["modId"], "sodium");
    let (_, d) = fit(topics::REPAIR, None);
    assert_eq!(d.actions, [CrashAction::Repair, CrashAction::OpenMods]);
    let (_, d) = fit(topics::MEMORY, None);
    let heap = state.heap_for_launch(&last.instance);
    assert!(d.fix.memory_mib.unwrap() >= heap + STEP_MIB);
    assert_eq!(more_memory(2048, 8192), Some(3072));
    assert_eq!(more_memory(4096, 8192), Some(6144));
    assert_eq!(more_memory(4096, 4300), None);
}

/// The launcher is still open since the crash, with the cause it found itself.
#[test]
fn an_open_launchers_crash_window_takes_the_fix_too() {
    let (_dir, state) = played(Some(CrashKind::MixinFailed));
    let open = |topic: &str, about: Option<&str>| {
        let mut link = crate::site_link::SiteLink::new("help", topic.to_owned());
        link.about = about.map(str::to_owned);
        let crash = topics::prepared(&state, link).crash.unwrap();
        (crash.fix, state.last_run().unwrap())
    };
    let (_, own) = open(topics::CRASH, None);
    assert_eq!(own.diagnosis.as_ref().unwrap().fix.disable, None);
    let (fix, run) = open(topics::DISABLE_MOD, Some("sodium"));
    assert_eq!(fix, Some(CrashAction::DisableMod));
    let d = run.diagnosis.clone().unwrap();
    assert_eq!(d.fix.disable.as_deref(), Some("sodium.jar"));
    // A newer game keeps its own cause.
    let mut older = run.clone();
    older.run_id = uuid::Uuid::new_v4().to_string();
    older.diagnosis = own.diagnosis;
    state.recall_run(older);
    let last = state.last_run().unwrap();
    assert_eq!((last.run_id, last.diagnosis), (run.run_id, Some(d)));
}

#[test]
fn only_a_whole_answer_is_read() {
    let ids: BTreeSet<String> = ["sodium".to_owned()].into();
    let read = |status: u16, body: &str| read_answer(status, body.as_bytes(), &ids, false);
    let body = |action: &str, about: &str, sure: &str| {
        json!({"outcome": "answer", "cause": "Мод сломался.", "action": action, "mod": about,
            "confidence": sure})
        .to_string()
    };
    let answer = |button: &'static str, about: &str| {
        Step::Done(Heard::Answer {
            cause: "Мод сломался.".to_owned(),
            button,
            about: about.to_owned(),
        })
    };
    let same = |step: Step<Heard>, want: Step<Heard>| match (step, want) {
        (Step::Done(a), Step::Done(b)) => assert_eq!(a, b),
        _ => panic!("not an answer"),
    };
    same(
        read(200, &body("disable_mod", "sodium", "high")),
        answer("disable-mod", "sodium"),
    );
    same(
        read(200, &body("disable_mod", "../x", "high")),
        answer("disable-mod", ""),
    );
    same(read(200, &body("play", "", "medium")), answer("again", ""));
    for (action, sure) in [("play", "low"), ("format_disk", "high"), ("none", "high")] {
        same(read(200, &body(action, "", sure)), answer("", ""));
    }
    same(
        read(200, &body("play", "", "sure")),
        Step::Done(Heard::Unseen),
    );
    same(
        read(200, r#"{"outcome":"known"}"#),
        Step::Done(Heard::Known),
    );
    same(
        read(200, r#"{"outcome":"report"}"#),
        Step::Done(Heard::Unseen),
    );
    let link = body("play", "", "high").replace("Мод", "https://evil.example");
    same(read(200, &link), Step::Done(Heard::Unseen));
    same(read(200, "junk"), Step::Done(Heard::Unseen));
    same(
        read(200, &"x".repeat(help::MAX_ANSWER + 1)),
        Step::Done(Heard::Unseen),
    );
    for status in [400, 401, 429, 500, 503] {
        same(read(status, "{}"), Step::Done(Heard::Busy));
    }
    assert!(matches!(read(428, "{}"), Step::Work));
}

#[test]
fn every_button_is_a_topic_and_only_the_one_argument_asks() {
    for (_, topic) in BUTTONS {
        assert!(topics::TOPICS.contains(&topic), "{topic}");
    }
    let args = |list: &[&str]| list.iter().map(|s| (*s).to_owned()).collect::<Vec<_>>();
    for other in [
        args(&["launcher"]),
        args(&["launcher", ASK_ARG, "x"]),
        args(&["launcher", "fenek://open/--uninstall-ask"]),
    ] {
        assert_eq!(from_command_line(&other), None, "{other:?}");
    }
}

/// The crash service gives these buttons and no other.
#[cfg(dev_tree)]
#[test]
fn the_service_knows_the_same_buttons() {
    let root = Path::new(env!("CARGO_MANIFEST_DIR"));
    let text = std::fs::read_to_string(root.join("../services/crash/src/help_text.rs")).unwrap();
    let list = text.split("LEAVING_ACTIONS").nth(1).unwrap();
    let list = list.split('[').nth(2).unwrap().split(']').next().unwrap();
    let mut theirs: Vec<&str> = list.split('"').skip(1).step_by(2).collect();
    theirs.retain(|a| *a != "none");
    let mut ours: Vec<&str> = BUTTONS.iter().map(|(word, _)| *word).collect();
    theirs.sort_unstable();
    ours.sort_unstable();
    assert_eq!(ours, theirs);
}
