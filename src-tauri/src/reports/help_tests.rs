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
    assert_eq!(read(428, false), Step::Work);
    assert_eq!(read(401, true), Step::Token);
    assert_eq!(read(401, false), Step::Done(Helped::Busy));
    assert_eq!(
        read(429, false),
        Step::Done(Helped::Limit { signed_in: false })
    );
    assert_eq!(
        read(429, true),
        Step::Done(Helped::Limit { signed_in: true })
    );
    assert_eq!(read(422, false), Step::Done(Helped::Report));
    for status in [503, 500, 404, 302] {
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
