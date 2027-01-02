use std::io::Write as _;

use serde_json::json;

use super::*;

fn context(root: &Path) -> scrub::Context<'_> {
    scrub::Context {
        names: vec!["Steve_Player".into()],
        home: Some(Path::new("/home/steve")),
        data_root: root,
    }
}

fn jar(dir: &Path, name: &str, id: &str, version: &str) {
    let manifest = json!({ "schemaVersion": 1, "id": id, "version": version });
    let file = std::fs::File::create(dir.join(name)).unwrap();
    let mut zip = zip::ZipWriter::new(file);
    zip.start_file("fabric.mod.json", zip::write::SimpleFileOptions::default())
        .unwrap();
    zip.write_all(manifest.to_string().as_bytes()).unwrap();
    zip.finish().unwrap();
}

#[test]
fn only_the_errors_lines_are_kept() {
    let log = "\
[12:00:00] [main/INFO]: Loading 3 mods for Steve_Player
[12:00:01] [Render thread/ERROR]: Unreported exception thrown!
java.lang.NullPointerException: Cannot invoke \"x\" because \"y\" is null
\tat net.minecraft.client.Main.run(Main.java:12)
Caused by: java.lang.IllegalStateException: boom
\t... 4 more
Some chat line with a nick
[12:00:02] [main/ERROR]: java.lang.RuntimeException: mixin failed";
    let lines = error_lines(log, 100);
    assert_eq!(
        lines,
        [
            "java.lang.NullPointerException: Cannot invoke \"x\" because \"y\" is null",
            "\tat net.minecraft.client.Main.run(Main.java:12)",
            "Caused by: java.lang.IllegalStateException: boom",
            "\t... 4 more",
            "[12:00:02] [main/ERROR]: java.lang.RuntimeException: mixin failed",
        ]
    );
    assert_eq!(error_lines(log, 2).len(), 2);
    // What a loader puts after a frame is left out.
    assert_eq!(
        error_lines(
            "\tat TRANSFORMER/sable@2.0.7/a.B.<init>(B.java:67) ~[a.jar%23187!/:2.0.7] {re:mixin}",
            1
        ),
        ["\tat TRANSFORMER/sable@2.0.7/a.B.<init>(B.java:67)"]
    );
    // A very long line is cut, on a character boundary.
    let long = format!("java.lang.Error: {}", "я".repeat(2000));
    assert!(error_lines(&long, 1)[0].len() <= 1000);
}

#[test]
fn the_log_is_scrubbed_and_within_bounds() {
    let root = tempfile::tempdir().unwrap();
    let logs = root.path().join("run");
    std::fs::create_dir_all(&logs).unwrap();
    std::fs::write(
        logs.join(crate::launch::crash::REPORT_COPY),
        "---- Minecraft Crash Report ----\nDescription: Rendering overlay\n\
         java.lang.IllegalStateException: Steve_Player at /home/steve/game\n\
         \tat a.b.C.d(C.java:1)\n",
    )
    .unwrap();
    let mut output = String::new();
    for i in 0..1000 {
        output.push_str(&format!("[x] [main/ERROR]: java.lang.Error: line {i}\n"));
    }
    std::fs::write(logs.join("output.log"), output).unwrap();
    let log = log_of(&logs, &context(root.path()));
    assert!(log.len() <= MAX_LOG);
    let lines: Vec<&str> = log.lines().collect();
    assert_eq!(lines.len(), MAX_LOG_LINES);
    assert_eq!(lines[0], "Description: Rendering overlay");
    // The crash report first, then the newest of the output.
    assert!(lines[MAX_LOG_LINES - 1].ends_with("line 999"));
    assert!(!log.contains("Steve_Player"));
    assert!(!log.contains("/home/steve"));
    // A run with no logs sends nothing.
    assert!(log_of(&root.path().join("none"), &context(root.path())).is_empty());
}

#[test]
fn mods_are_their_own_ids_with_the_catalogs_title() {
    let dir = tempfile::tempdir().unwrap();
    jar(dir.path(), "sodium-0.6.jar", "sodium", "0.6.0");
    jar(dir.path(), "iris-1.8.jar", "iris", "1.8.0");
    jar(dir.path(), "bad-1.0.jar", "Bad Id!", "1.0");
    std::fs::write(dir.path().join("off-1.0.jar.disabled"), b"x").unwrap();
    std::fs::write(dir.path().join("broken.jar"), b"not a zip").unwrap();
    let titles = HashMap::from([
        ("sodium-0.6.jar".to_owned(), "Sodium".to_owned()),
        ("iris-1.8.jar".to_owned(), "Iris\u{202E} Shaders".to_owned()),
    ]);
    let mods = mods_in(dir.path(), &titles);
    assert_eq!(
        mods,
        [
            Mod {
                id: "iris".into(),
                name: String::new(),
                version: "1.8.0".into()
            },
            Mod {
                id: "sodium".into(),
                name: "Sodium".into(),
                version: "0.6.0".into()
            },
        ]
    );
}

#[test]
fn the_work_is_the_services() {
    let body = br#"{"schema":1}"#;
    let challenge = "0123456789abcdef0123456789abcdef";
    // The formula, spelled out.
    let body_hex = hex::encode(Sha256::digest(body));
    let plain: [u8; 32] =
        Sha256::digest(format!("crash.lapi.sh|help|{challenge}|{body_hex}|42").as_bytes()).into();
    assert_eq!(digest(challenge, body, "42"), plain);
    let nonce = solve(challenge, body, 10).unwrap();
    assert!(nonce.bytes().all(|b| b.is_ascii_digit()) && (1..=20).contains(&nonce.len()));
    assert!(crate::stats::zeros(&digest(challenge, body, &nonce)) >= 10);
    // Another body needs its own work.
    assert!(crate::stats::zeros(&digest(challenge, b"{}", &nonce)) < 10 || nonce == "0");
    let mut digits = Digits([0; 20]);
    assert_eq!(digits.format(0), b"0");
    assert_eq!(digits.format(u64::MAX), b"18446744073709551615");
}

#[test]
fn a_challenge_is_hex_and_its_bits_bounded() {
    let ok = br#"{"challenge":"0123456789abcdef0123456789abcdef","bits":22,"expires":300}"#;
    assert_eq!(
        challenge_of(ok),
        Some(("0123456789abcdef0123456789abcdef".into(), 22))
    );
    for bad in [
        br#"{"challenge":"0123456789ABCDEF0123456789abcdef","bits":22}"#.as_slice(),
        br#"{"challenge":"0123","bits":22}"#,
        br#"{"challenge":"0123456789abcdef0123456789abcdef","bits":40}"#,
        br#"{"challenge":"0123456789abcdef0123456789abcdef","bits":0}"#,
        br#"{"challenge":"0123456789abcdef0123456789abcdef"}"#,
        b"junk",
    ] {
        assert_eq!(challenge_of(bad), None, "{}", String::from_utf8_lossy(bad));
    }
}

fn answer(cause: &str, id: &str, action: &str, confidence: &str) -> Vec<u8> {
    json!({
        "outcome": "answer", "cause": cause, "mod": id, "action": action,
        "confidence": confidence, "cached": false,
    })
    .to_string()
    .into_bytes()
}

#[test]
fn an_answer_is_checked_again() {
    let ids: BTreeSet<String> = ["sodium".to_owned()].into();
    let read = |body: &[u8]| read_answer(200, body, "ru", &ids, false);
    let words = "Игру остановил Sodium. Выключите его и запустите игру снова.";
    let Step::Done(Helped::Answer { action, mod_id, .. }) =
        read(&answer(words, "sodium", "disable_mod", "high"))
    else {
        panic!("not an answer");
    };
    assert_eq!(
        (action, mod_id.as_deref()),
        (Some(CrashAction::DisableMod), Some("sodium"))
    );
    // A mod that was not sent is no mod.
    let Step::Done(Helped::Answer { mod_id, .. }) =
        read(&answer(words, "other", "open_mods", "high"))
    else {
        panic!("not an answer");
    };
    assert_eq!(mod_id, None);
    // Low confidence and `none` carry no button.
    for (action, confidence) in [("open_mods", "low"), ("none", "high")] {
        let Step::Done(Helped::Answer { action, .. }) =
            read(&answer(words, "", action, confidence))
        else {
            panic!("not an answer");
        };
        assert_eq!(action, None);
    }
    // Links, markup, control characters, junk: a report instead.
    for bad in [
        answer("See https://evil.example for a fix.", "", "none", "high"),
        answer("Write to me@evil.example.", "", "none", "high"),
        answer("Run <script>x</script>", "", "none", "high"),
        answer("Two\nlines", "", "none", "high"),
        answer("Hidden \u{202E} turn", "", "none", "high"),
        answer(&"x".repeat(401), "", "none", "high"),
        answer("", "", "none", "high"),
        answer(words, "", "download_mod", "high"),
        answer(words, "", "none", "sure"),
        br#"{"outcome":"known"}"#.to_vec(),
        br#"{"outcome":"report"}"#.to_vec(),
        b"junk".to_vec(),
        vec![b' '; 20_000],
    ] {
        assert_eq!(read(&bad), Step::Done(Helped::Report));
    }
}

#[test]
fn statuses_mean_what_the_window_shows() {
    let ids = BTreeSet::new();
    let read = |status: u16, signed_in: bool| read_answer(status, b"{}", "en", &ids, signed_in);
    let day = |signed_in: bool| read_answer(429, br#"{"error":"day"}"#, "en", &ids, signed_in);
    assert_eq!(read(428, false), Step::Work);
    assert_eq!(read(401, true), Step::Token);
    assert_eq!(read(401, false), Step::Done(Helped::Busy));
    assert_eq!(day(false), Step::Done(Helped::Limit { signed_in: false }));
    assert_eq!(day(true), Step::Done(Helped::Limit { signed_in: true }));
    assert_eq!(read(422, false), Step::Done(Helped::Report));
    for status in [429, 503, 500, 404, 302] {
        assert_eq!(read(status, false), Step::Done(Helped::Busy));
    }
}

#[test]
fn a_mod_is_turned_off_only_when_its_jar_is_found() {
    let helped = |action| Helped::Answer {
        cause: "x".into(),
        lang: "en".into(),
        action,
        disable: None,
        mod_id: Some("sodium".into()),
    };
    let found = settle(helped(Some(CrashAction::DisableMod)), |id| {
        Some(format!("{id}-0.6.jar"))
    });
    assert_eq!(
        found,
        Helped::Answer {
            cause: "x".into(),
            lang: "en".into(),
            action: Some(CrashAction::DisableMod),
            disable: Some("sodium-0.6.jar".into()),
            mod_id: Some("sodium".into()),
        }
    );
    let none = settle(helped(Some(CrashAction::DisableMod)), |_| None);
    assert!(matches!(
        none,
        Helped::Answer {
            action: None,
            disable: None,
            ..
        }
    ));
    let other = settle(helped(Some(CrashAction::OpenMods)), |_| panic!("not asked"));
    assert_eq!(other, helped(Some(CrashAction::OpenMods)));
}

#[test]
fn the_window_reads_the_outcome() {
    assert_eq!(
        serde_json::to_value(Helped::Limit { signed_in: true }).unwrap(),
        json!({ "outcome": "limit", "signedIn": true })
    );
    assert_eq!(
        serde_json::to_value(Helped::Answer {
            cause: "x".into(),
            lang: "ar".into(),
            action: Some(CrashAction::DisableMod),
            disable: Some("a.jar".into()),
            mod_id: Some("a".into()),
        })
        .unwrap(),
        json!({ "outcome": "answer", "cause": "x", "lang": "ar", "action": "disable_mod", "disable": "a.jar", "mod": "a" })
    );
}

/// The service's question, limits, buttons and work (`services/crash/src/help.rs`,
/// `help_text.rs`): the launcher's are the same.
#[cfg(dev_tree)]
#[test]
fn the_question_is_the_services() {
    let help = include_str!("../../../services/crash/src/help.rs");
    let text = include_str!("../../../services/crash/src/help_text.rs");
    let list = |source: &str, name: &str| -> Vec<String> {
        let start = source.find(&format!("pub const {name}: [&str; ")).unwrap();
        let rest = &source[start..];
        let body = &rest[rest.find("= [").unwrap() + 3..rest.find("];").unwrap()];
        body.split(',')
            .map(|w| w.trim().trim_matches('"').to_owned())
            .filter(|w| !w.is_empty())
            .collect()
    };
    assert_eq!(list(text, "ACTIONS"), ACTIONS);
    assert_eq!(list(text, "CONFIDENCES"), CONFIDENCES);
    assert_eq!(list(help, "KINDS"), KINDS);
    assert!(text.contains(&format!(
        "pub const MAX_LOG_LINES: usize = {MAX_LOG_LINES};"
    )));
    assert!(text.contains(&format!("pub const MAX_CAUSE: usize = {MAX_CAUSE};")));
    assert!(help.contains("const MAX_LOG: usize = 64 * 1024;") && MAX_LOG == 64 * 1024);
    assert!(help.contains(&format!("const MAX_MODS: usize = {MAX_MODS};")));
    assert!(help.contains(r#"format!("crash.lapi.sh|help|{challenge}|{body}|{nonce}")"#));
    assert!(help.contains("pub const WORK_HEADER: &str = \"launcher-work\";"));
    for field in [
        "schema",
        "lang",
        "kind",
        "signature",
        "log",
        "mods",
        "loader",
        "game",
    ] {
        assert!(help.contains(&format!("    pub {field}: ")), "{field}");
    }
}

#[test]
fn a_cause_may_join_letters_but_never_hide_or_turn_them() {
    // ZWNJ and ZWJ are letters' own joiners in some scripts.
    assert!(cause_ok("a\u{200C}b c"));
    assert!(cause_ok("a\u{200D}b c"));
    for hidden in ['\u{200B}', '\u{200E}', '\u{200F}', '\u{202E}', '\u{FEFF}'] {
        assert!(!cause_ok(&format!("a{hidden}b c")), "{hidden:?}");
    }
}

#[test]
fn an_error_of_the_games_own_xml_log_is_read_whole() {
    let log = "\
  <log4j:Event logger=\"net.minecraft.Util\" timestamp=\"1\" level=\"ERROR\" thread=\"Worker-Main-1\">
    <log4j:Message><![CDATA[Caught exception in thread Thread[Worker-Main-1,5,main]]]></log4j:Message>
    <log4j:Throwable><![CDATA[java.lang.OutOfMemoryError: Java heap space
\tat a.B.c(B.java:1)
]]></log4j:Throwable>
  </log4j:Event>
  <log4j:Event logger=\"chat\" timestamp=\"2\" level=\"INFO\" thread=\"Render thread\">
    <log4j:Message><![CDATA[[CHAT] <Steve> hello]]></log4j:Message>
  </log4j:Event>
Unrecognized VM option 'X'";
    assert_eq!(
        error_lines(log, 100),
        [
            "java.lang.OutOfMemoryError: Java heap space",
            "\tat a.B.c(B.java:1)"
        ]
    );
    // The rest of what it complains of, and never the chat.
    assert_eq!(
        complaints(log),
        [
            "Caught exception in thread Thread[Worker-Main-1,5,main]",
            "Unrecognized VM option 'X'"
        ]
    );
}

#[test]
fn complaints_keep_the_first_and_last_errors_and_the_last_warnings() {
    let mut log = String::new();
    for i in 0..100 {
        log.push_str(&format!(
            "[12:00:00] [main/ERROR]: error {i}\n\t- its line {i}\n"
        ));
        log.push_str(&format!("[12:00:00] [main/WARN]: warning {i}\n"));
        log.push_str("[12:00:00] [main/INFO]: all is well\n\tits line\n");
        log.push_str("[12:00:00] [main/WARN]: the same\n");
    }
    let kept = complaints(&log);
    assert_eq!(kept.len(), 25 + 35 + 15);
    assert_eq!(kept[0], "[12:00:00] [main/ERROR]: error 0");
    assert_eq!(kept[1], "\t- its line 0");
    assert_eq!(kept.last().unwrap(), "[12:00:00] [main/WARN]: warning 99");
    assert!(!kept.iter().any(|l| l.contains("well") || l == "\tits line"));
    let long = format!("[12:00:00] [main/ERROR]: {}", "я".repeat(500));
    assert!(complaints(&long)[0].len() <= 240);
}

/// Writes the logs of the trial's cases (`services/bot/leaving-trial.json`) that come
/// from the crash tests' own: `cargo test the_trial_s_logs -- --ignored`.
#[cfg(dev_tree)]
#[test]
#[ignore = "writes the trial's file"]
fn the_trial_s_logs_are_what_the_launcher_sends() {
    let root = Path::new(env!("CARGO_MANIFEST_DIR"));
    let file = root.join("../services/bot/leaving-trial.json");
    let mut trial: Value = serde_json::from_slice(&std::fs::read(&file).unwrap()).unwrap();
    for case in trial["cases"].as_array_mut().unwrap() {
        let from = case["from"].as_str().unwrap().to_owned();
        if from.is_empty() {
            continue;
        }
        let text = std::fs::read(root.join("src/launch/crash/fixtures").join(&from)).unwrap();
        let run = tempfile::tempdir().unwrap();
        let name = if from.ends_with("report.txt") {
            crate::launch::crash::REPORT_COPY
        } else {
            "output.log"
        };
        std::fs::write(run.path().join(name), text).unwrap();
        let cx = context(run.path());
        case["log"] = log_of(run.path(), &cx).trim_end().into();
        case["notes"] = notes_of(run.path(), &cx).trim_end().into();
    }
    let text = serde_json::to_string_pretty(&trial).unwrap();
    std::fs::write(&file, text + "\n").unwrap();
}

#[test]
fn a_huge_log_gives_its_first_cause_and_its_last_words() {
    let run = tempfile::tempdir().unwrap();
    let trace = |what: &str| {
        format!(
            "java.lang.IllegalStateException: {what}\n\tat a.B.c(B.java:1)\nCaused by: java.lang.NullPointerException\n\tat d.E.f(E.java:2)\n"
        )
    };
    // The cause, then the same error every tick, each at a time of its own.
    let mut old = "[12:00:00] [main/INFO]: starting\n".repeat(30_000);
    old.push_str(&trace("the cause"));
    let mut new = String::new();
    for tick in 0..5_000 {
        new.push_str(&format!("[12:{:02}:{:02}] [Server thread/ERROR]: java.lang.Error: again and again\n\tat x.Y.z(Y.java:3)\n", tick / 60 % 60, tick % 60));
    }
    for i in 0..60 {
        new.push_str(&format!(
            "[12:59:00] [main/ERROR]: {i} {}\n",
            "x".repeat(200)
        ));
    }
    new.push_str("[13:00:00] [main/ERROR]: OtherKid99 moved too quickly!\n");
    new.push_str("[13:00:00] [Render thread/INFO]: [CHAT] OtherKid99 joined the game\n");
    new.push_str(&trace("the end"));
    // The game was cut off in the middle of a line, of a character even.
    let mut new = new.into_bytes();
    new.extend_from_slice(b"\tat last.Line.of(\xd0");
    std::fs::write(run.path().join("output.1.log"), &old).unwrap();
    std::fs::write(run.path().join("output.log"), &new).unwrap();
    let cx = context(run.path());
    let log = log_of(run.path(), &cx);
    let at = |text: &str| log.find(text).unwrap_or_else(|| panic!("{text}: {log}"));
    assert!(at("the cause") < at("again and again") && at("again and again") < at("the end"));
    assert_eq!(log.matches("again and again").count(), 1);
    assert!(log.lines().count() < 20, "{log}");
    let notes = notes_of(run.path(), &cx);
    assert!(
        notes.contains("moved too quickly") && !notes.contains("OtherKid99"),
        "{notes}"
    );
}

#[test]
fn the_other_players_are_hidden_in_the_errors_too() {
    let run = tempfile::tempdir().unwrap();
    let error =
        "java.lang.IllegalStateException: Player OtherKid99 is broken\n\tat a.B.c(B.java:1)\n";
    std::fs::write(
        run.path().join("output.log"),
        format!("[12:00:00] [Server thread/INFO]: OtherKid99 joined the game\n{error}"),
    )
    .unwrap();
    std::fs::write(
        run.path().join(crate::launch::crash::REPORT_COPY),
        format!("---- Minecraft Crash Report ----\nDescription: Ticking OtherKid99\n{error}"),
    )
    .unwrap();
    let log = log_of(run.path(), &context(run.path()));
    assert!(
        log.contains("is broken") && log.contains("Ticking"),
        "{log}"
    );
    assert!(!log.contains("OtherKid99"), "{log}");
}

#[test]
fn a_crash_report_in_the_output_is_not_sent_twice() {
    let run = tempfile::tempdir().unwrap();
    let report = "---- Minecraft Crash Report ----\nDescription: Initializing game\n\
java.lang.RuntimeException: boom\n\tat a.B.c(B.java:1)\n-- System Details --\n\
\tFabric Mods:\n\t\tsodium: Sodium 0.6\n\tType: Client\n";
    std::fs::write(run.path().join(crate::launch::crash::REPORT_COPY), report).unwrap();
    let output =
        format!("[main/WARN] a.B: Bad recipe\n{report}#@!@# Game crashed! Crash report saved\n");
    std::fs::write(run.path().join("output.log"), output).unwrap();
    let cx = context(run.path());
    let log = log_of(run.path(), &cx);
    assert_eq!(log.matches("boom").count(), 1, "{log}");
    assert_eq!(log.matches("Description: ").count(), 1, "{log}");
    assert_eq!(
        notes_of(run.path(), &cx),
        "[main/WARN] a.B: Bad recipe\n#@!@# Game crashed! Crash report saved"
    );
}

#[test]
fn the_newest_errors_stay_when_there_are_too_many() {
    let run = tempfile::tempdir().unwrap();
    let mut output = String::new();
    for i in 0..1_000 {
        output.push_str(&format!("java.lang.Error: {i} {}\n", "x".repeat(900)));
    }
    std::fs::write(run.path().join("output.log"), output).unwrap();
    let log = log_of(run.path(), &context(run.path()));
    assert!(log.len() <= MAX_LOG);
    assert!(
        log.lines()
            .last()
            .unwrap()
            .starts_with("java.lang.Error: 999 ")
    );
    assert!(log.lines().count() > 60);
}
