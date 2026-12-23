use super::*;

const NOW: i64 = 1_762_584_012_000;

fn ask_json(seq: &str, act: &str, file: &str, at: &str) -> Vec<u8> {
    format!(r#"{{"seq":{seq},"act":{act},"file":{file},"at":{at}}}"#).into_bytes()
}

fn good() -> Vec<u8> {
    ask_json(
        "4",
        r#""copy""#,
        r#""2026-11-08_06.40.12.png""#,
        &NOW.to_string(),
    )
}

fn ask(seq: u64, at: i64) -> Ask {
    Ask {
        seq,
        act: Act::Copy("2026-11-08_06.40.12.png".into()),
        at,
    }
}

fn id() -> InstanceId {
    "7f000000-0000-4000-8000-000000000001".parse().unwrap()
}

#[test]
fn names_are_taken_only_in_the_mods_form() {
    for name in [
        "2026-11-08_06.40.12.png",
        "2026-11-08_06.40.12_1.png",
        "a.png",
        "Z9.png",
    ] {
        assert!(valid_name(name), "{name}");
    }
    let longest = format!("a{}.png", "b".repeat(95));
    assert_eq!(longest.len(), 100);
    assert!(valid_name(&longest));
    for name in [
        "",
        ".png",
        "png",
        "a.PNG",
        "a.png.exe",
        "_a.png",
        "-a.png",
        ".hidden.png",
        "../a.png",
        "a/b.png",
        "a\\b.png",
        "C:a.png",
        "a b.png",
        "кадр.png",
        "a\u{0}.png",
        "a\n.png",
        "a%2e.png",
        "~a.png",
    ] {
        assert!(!valid_name(name), "{name:?}");
    }
    assert!(!valid_name(&format!("a{}.png", "b".repeat(96))));
}

#[test]
fn a_good_request_reads_and_unknown_fields_are_left() {
    assert_eq!(parse_ask(&good()), Some(ask(4, NOW)));
    let friend = ask_json("9", r#""friend""#, r#""a.png""#, "5");
    assert_eq!(
        parse_ask(&friend),
        Some(Ask {
            seq: 9,
            act: Act::Friend("a.png".into()),
            at: 5
        })
    );
    let more = br#"{"seq":4,"act":"copy","file":"a.png","at":5,"later":[1,2]}"#;
    assert!(parse_ask(more).is_some());
    assert_eq!(
        parse_ask(br#"{"seq":4,"act":"invite","at":5}"#),
        Some(Ask {
            seq: 4,
            act: Act::Invite,
            at: 5
        })
    );
}

#[test]
fn junk_and_broken_rules_are_ignored_whole() {
    let at = NOW.to_string();
    let refused: Vec<Vec<u8>> = vec![
        ask_json("0", r#""copy""#, r#""a.png""#, &at),
        ask_json("-1", r#""copy""#, r#""a.png""#, &at),
        ask_json("4.5", r#""copy""#, r#""a.png""#, &at),
        ask_json(r#""4""#, r#""copy""#, r#""a.png""#, &at),
        ask_json("18446744073709551616", r#""copy""#, r#""a.png""#, &at),
        ask_json("4", r#""delete""#, r#""a.png""#, &at),
        ask_json("4", r#""Copy""#, r#""a.png""#, &at),
        ask_json("4", r#""send""#, r#""a.png""#, &at),
        ask_json("4", "null", r#""a.png""#, &at),
        ask_json("4", r#""copy""#, r#""../../.ssh/id.png""#, &at),
        ask_json("4", r#""copy""#, r#""C:\\Windows\\a.png""#, &at),
        ask_json("4", r#""copy""#, r#""/etc/a.png""#, &at),
        ask_json("4", r#""copy""#, r#""a.txt""#, &at),
        ask_json("4", r#""copy""#, r#"["a.png"]"#, &at),
        ask_json("4", r#""copy""#, r#""a.png""#, "0"),
        ask_json("4", r#""copy""#, r#""a.png""#, "-5"),
        ask_json("4", r#""copy""#, r#""a.png""#, r#""now""#),
        br#"{"seq":4,"act":"copy","file":"a.png"}"#.to_vec(),
        br#"{"seq":4,"act":"copy","at":5}"#.to_vec(),
        br#"{"seq":4,"act":"friend","file":null,"at":5}"#.to_vec(),
        br#"{"seq":4,"act":"invite","file":"a.png","at":5}"#.to_vec(),
        br#"{"seq":0,"act":"invite","at":5}"#.to_vec(),
        br#"{"seq":4,"act":"invite"}"#.to_vec(),
        br#"{"seq":4,"seq":5,"act":"copy","file":"a.png","at":5}"#.to_vec(),
        br#"{"seq":4,"act":"copy","act":"friend","file":"a.png","at":5}"#.to_vec(),
        b"[4,\"copy\",\"a.png\",5]".to_vec(),
        b"null".to_vec(),
        b"not json".to_vec(),
        Vec::new(),
    ];
    for bytes in refused {
        assert_eq!(
            parse_ask(&bytes),
            None,
            "{}",
            String::from_utf8_lossy(&bytes)
        );
    }
    let padded = format!(
        r#"{{"seq":4,"act":"copy","file":"a.png","at":5,"pad":"{}"}}"#,
        "x".repeat(4100)
    );
    assert_eq!(parse_ask(padded.as_bytes()), None);
}

#[test]
fn the_request_is_read_only_from_a_small_regular_file() {
    let dir = tempfile::tempdir().unwrap();
    let share = dir.path();
    assert_eq!(read_ask(share), None);
    std::fs::write(share.join(ASK), good()).unwrap();
    assert_eq!(read_ask(share), Some(ask(4, NOW)));

    std::fs::write(share.join(ASK), vec![b' '; 5000]).unwrap();
    assert_eq!(read_ask(share), None);
    std::fs::remove_file(share.join(ASK)).unwrap();
    std::fs::create_dir(share.join(ASK)).unwrap();
    assert_eq!(read_ask(share), None);
}

#[cfg(unix)]
#[test]
fn a_request_or_an_answer_behind_a_link_is_not_followed() {
    use std::os::unix::fs::symlink;
    let dir = tempfile::tempdir().unwrap();
    let share = dir.path().join("share");
    std::fs::create_dir(&share).unwrap();
    let elsewhere = dir.path().join("elsewhere.json");
    std::fs::write(&elsewhere, good()).unwrap();
    symlink(&elsewhere, share.join(ASK)).unwrap();
    assert_eq!(read_ask(&share), None);

    std::fs::write(&elsewhere, br#"{"seq":7,"ok":true}"#).unwrap();
    symlink(&elsewhere, share.join(DONE)).unwrap();
    assert_eq!(last_answered(&share), 0);
    // The answer replaces the link; the file it pointed at is left as it was.
    write_done(&share, 8, true).unwrap();
    assert_eq!(
        std::fs::read(&elsewhere).unwrap(),
        br#"{"seq":7,"ok":true}"#.to_vec()
    );
    assert!(
        std::fs::symlink_metadata(share.join(DONE))
            .unwrap()
            .is_file()
    );
    assert_eq!(last_answered(&share), 8);

    // A tmp file planted as a link is removed, not written through.
    let victim = dir.path().join("victim");
    std::fs::write(&victim, b"keep").unwrap();
    symlink(&victim, share.join(format!("{DONE}.tmp"))).unwrap();
    write_done(&share, 9, false).unwrap();
    assert_eq!(std::fs::read(&victim).unwrap(), b"keep".to_vec());

    // A share folder that is a link takes no answer.
    let linked = dir.path().join("linked");
    symlink(&share, &linked).unwrap();
    assert!(write_done(&linked, 10, true).is_err());
}

#[test]
fn the_answer_is_written_whole_as_the_game_reads_it() {
    let dir = tempfile::tempdir().unwrap();
    let share = dir.path();
    assert_eq!(last_answered(share), 0);
    write_done(share, 4, true).unwrap();
    let written: serde_json::Value =
        serde_json::from_slice(&std::fs::read(share.join(DONE)).unwrap()).unwrap();
    assert_eq!(written, serde_json::json!({ "seq": 4, "ok": true }));
    assert!(!share.join(format!("{DONE}.tmp")).exists());
    write_done(share, 5, false).unwrap();
    assert_eq!(last_answered(share), 5);
    std::fs::write(share.join(DONE), b"junk").unwrap();
    assert_eq!(last_answered(share), 0);
    assert!(write_done(&share.join("gone"), 6, true).is_err());
}

#[test]
fn each_request_counts_once_only_rising_and_while_the_game_waits() {
    let start = Instant::now();
    let mut gate = Gate::default();
    assert!(!gate.follows("run"));
    gate.start("run", 3);
    assert!(gate.follows("run"));
    // Answered before (the launcher started again while the game ran).
    assert_eq!(gate.judge(&ask(3, NOW), NOW, start), Verdict::Leave);
    assert_eq!(gate.judge(&ask(4, NOW), NOW, start), Verdict::Take);
    assert_eq!(gate.judge(&ask(4, NOW), NOW, start), Verdict::Leave);
    assert_eq!(gate.judge(&ask(2, NOW), NOW, start), Verdict::Leave);
    // The game stopped waiting, or the time is nowhere near now: left, and not taken later.
    assert_eq!(
        gate.judge(&ask(5, NOW - 31_000), NOW, start),
        Verdict::Leave
    );
    assert_eq!(gate.judge(&ask(5, NOW), NOW, start), Verdict::Leave);
    assert_eq!(
        gate.judge(&ask(6, NOW + 31_000), NOW, start),
        Verdict::Leave
    );
    assert_eq!(gate.judge(&ask(7, NOW - 29_000), NOW, start), Verdict::Take);
    // A new run starts from its own last answer.
    gate.start("next", 0);
    assert_eq!(gate.judge(&ask(1, NOW), NOW, start), Verdict::Take);
}

#[test]
fn a_few_requests_a_minute_at_most() {
    let start = Instant::now();
    let mut gate = Gate::default();
    gate.start("run", 0);
    for seq in 1..=5 {
        assert_eq!(gate.judge(&ask(seq, NOW), NOW, start), Verdict::Take);
    }
    assert_eq!(gate.judge(&ask(6, NOW), NOW, start), Verdict::Refuse);
    let later = start + Duration::from_millis(59_999);
    assert_eq!(gate.judge(&ask(7, NOW), NOW, later), Verdict::Refuse);
    // Refusals are answered a few times too, then no more until the minute ends.
    for seq in 8..=10 {
        assert_eq!(gate.judge(&ask(seq, NOW), NOW, start), Verdict::Refuse);
    }
    assert_eq!(gate.judge(&ask(11, NOW), NOW, start), Verdict::Leave);
    let after = start + Duration::from_secs(60);
    assert_eq!(gate.judge(&ask(12, NOW), NOW, after), Verdict::Take);
}

#[test]
fn the_friends_window_takes_the_shot_once_and_only_its_sending_counts_as_the_games() {
    let shots = GameShots::default();
    assert_eq!(shots.take(), None);
    let start = Instant::now();
    let shot = ForFriend {
        instance_id: id(),
        file: "a.png".into(),
    };
    shots.offer(shot.clone(), start);
    assert_eq!(shots.take(), Some(shot.clone()));
    assert_eq!(shots.take(), None);

    assert_eq!(shots.sent_from(id(), "b.png", start), ShotFrom::Gallery);
    assert_eq!(shots.sent_from(id(), "a.png", start), ShotFrom::Game);
    assert_eq!(shots.sent_from(id(), "a.png", start), ShotFrom::Gallery);

    shots.offer(shot, start);
    assert_eq!(
        shots.sent_from(id(), "a.png", start + SENT_WITHIN),
        ShotFrom::Gallery
    );
    let json = serde_json::to_value(ForFriend {
        instance_id: id(),
        file: "a.png".into(),
    })
    .unwrap();
    assert_eq!(
        json,
        serde_json::json!({
            "instanceId": "7f000000-0000-4000-8000-000000000001",
            "file": "a.png"
        })
    );
}

#[cfg(target_os = "linux")]
#[test]
fn a_pipe_as_the_request_or_answer_is_not_waited_on() {
    let dir = tempfile::tempdir().unwrap();
    let share = dir.path().join("share");
    std::fs::create_dir(&share).unwrap();
    for name in [ASK, DONE] {
        crate::test_script::fifo(share.join(name));
    }
    assert_eq!(read_ask(&share), None);
    assert_eq!(last_answered(&share), 0);
    // Nor is a share folder that is a link.
    let linked = dir.path().join("linked");
    std::fs::remove_file(share.join(ASK)).unwrap();
    std::fs::write(share.join(ASK), good()).unwrap();
    std::os::unix::fs::symlink(&share, &linked).unwrap();
    assert_eq!(read_ask(&linked), None);
    assert!(read_ask(&share).is_some());
}

#[test]
fn an_invite_asked_from_the_game_is_taken_once_and_soon() {
    let shots = GameShots::default();
    let now = Instant::now();
    assert!(!shots.take_invite(now));
    shots.ask_invite(now);
    assert!(shots.take_invite(now + Duration::from_secs(5)));
    assert!(!shots.take_invite(now + Duration::from_secs(5)), "once");
    shots.ask_invite(now);
    assert!(!shots.take_invite(now + INVITE_WAITS), "too late");
}
