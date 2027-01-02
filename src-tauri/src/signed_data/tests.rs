use super::*;

struct Keys {
    pk: minisign::PublicKey,
    sk: minisign::SecretKey,
}

fn b64(text: &str) -> String {
    base64::engine::general_purpose::STANDARD.encode(text)
}

fn keys() -> Keys {
    let pair = minisign::KeyPair::generate_unencrypted_keypair().unwrap();
    Keys {
        pk: pair.pk,
        sk: pair.sk,
    }
}

const NOW: u64 = 1_800_000_000;
const DAY: u64 = 86_400;

fn list_json(kind: &str, serial: u64, expires: u64, data: &Value) -> String {
    serde_json::json!({ "kind": kind, "serial": serial, "expires": expires, "data": data })
        .to_string()
}

/// The repository's own copy of the phone's Javas, as the workflow signs it.
fn phone_data() -> Value {
    serde_json::from_str(include_str!("../../../shared/phone-runtimes.json")).unwrap()
}

impl Keys {
    fn public(&self) -> String {
        b64(&self.pk.to_box().unwrap().to_string())
    }

    fn envelope(&self, list: &str, comment: &str) -> Vec<u8> {
        let signature = minisign::sign(
            Some(&self.pk),
            &self.sk,
            list.as_bytes(),
            Some(comment),
            None,
        )
        .unwrap();
        serde_json::to_vec(&serde_json::json!({
            "list": list,
            "signature": b64(&signature.to_string()),
        }))
        .unwrap()
    }

    fn signed(&self, kind: &str, serial: u64, expires: u64, data: &Value) -> Vec<u8> {
        self.envelope(
            &list_json(kind, serial, expires, data),
            &format!("timestamp:{serial}\tfile:{kind}.json\tkind:{kind}\tserial:{serial}"),
        )
    }
}

#[test]
fn a_signed_file_verifies_and_nothing_else_does() {
    let keys = keys();
    let data = phone_data();
    let good = keys.signed(PHONE_RUNTIMES, NOW, NOW + 30 * DAY, &data);
    let signed = verify(&keys.public(), PHONE_RUNTIMES, &good, NOW + 1).unwrap();
    assert_eq!(signed.serial, NOW);
    assert_eq!(signed.data, data);

    // Another key; another kind asked; expired; held too long; not yet a serial.
    assert!(verify(&self::keys().public(), PHONE_RUNTIMES, &good, NOW + 1).is_none());
    assert!(verify(&keys.public(), COMPAT_MESA, &good, NOW + 1).is_none());
    assert!(verify(&keys.public(), PHONE_RUNTIMES, &good, NOW + 30 * DAY).is_none());
    let long = keys.signed(PHONE_RUNTIMES, NOW, NOW + 121 * DAY, &data);
    assert!(verify(&keys.public(), PHONE_RUNTIMES, &long, NOW + 1).is_none());
    let zero = keys.signed(PHONE_RUNTIMES, 0, 30 * DAY, &data);
    assert!(verify(&keys.public(), PHONE_RUNTIMES, &zero, 1).is_none());

    // Changed after signing.
    let mut changed: Value = serde_json::from_slice(&good).unwrap();
    let list = changed["list"].as_str().unwrap();
    let text = list.replacen("aarch64", "x86_64", 1);
    assert_ne!(text, list);
    changed["list"] = text.into();
    let changed = serde_json::to_vec(&changed).unwrap();
    assert!(verify(&keys.public(), PHONE_RUNTIMES, &changed, NOW + 1).is_none());

    // A signature that names another kind or serial than the list.
    let list = list_json(PHONE_RUNTIMES, NOW, NOW + DAY, &data);
    for comment in [
        format!("timestamp:{NOW}\tkind:compat-mesa\tserial:{NOW}"),
        format!("timestamp:{NOW}\tkind:phone-runtimes\tserial:{}", NOW + 1),
        format!("timestamp:{NOW}\tserial:{NOW}"),
        format!("timestamp:{NOW}\tkind:phone-runtimes"),
    ] {
        let bytes = keys.envelope(&list, &comment);
        assert!(
            verify(&keys.public(), PHONE_RUNTIMES, &bytes, NOW + 1).is_none(),
            "{comment}"
        );
    }

    // Another signed file of ours (an RTX list, a revocation) never passes as this kind.
    let other = keys.envelope(
        &serde_json::json!({"kind": "rtx-remix", "serial": NOW, "expires": NOW + DAY, "releases": []})
            .to_string(),
        &format!("timestamp:{NOW}\tkind:rtx-remix\tserial:{NOW}"),
    );
    assert!(verify(&keys.public(), PHONE_RUNTIMES, &other, NOW + 1).is_none());
    // A list with a field of its own.
    let extra = keys.envelope(
        &serde_json::json!({"kind": PHONE_RUNTIMES, "serial": NOW, "expires": NOW + DAY, "data": data, "x": 1})
            .to_string(),
        &format!("timestamp:{NOW}\tkind:phone-runtimes\tserial:{NOW}"),
    );
    assert!(verify(&keys.public(), PHONE_RUNTIMES, &extra, NOW + 1).is_none());
}

#[test]
fn junk_and_unknown_kinds_are_refused() {
    let keys = keys();
    let public = keys.public();
    for junk in [
        &b""[..],
        b"null",
        b"{}",
        b"[]",
        b"{\"list\":1,\"signature\":2}",
        b"{\"list\":\"{}\",\"signature\":\"not base64\"}",
        b"{\"list\":\"{}\",\"signature\":\"\"}",
        b"\xff\xfe",
    ] {
        assert!(verify(&public, PHONE_RUNTIMES, junk, NOW).is_none());
    }
    assert!(verify("not a key", PHONE_RUNTIMES, b"{}", NOW).is_none());
    let good = keys.signed("unknown", NOW, NOW + DAY, &Value::Null);
    assert!(verify(&public, "unknown", &good, NOW + 1).is_none());

    // Larger than its kind's bound, however well signed.
    let big = Value::String("x".repeat(40 * 1024));
    let bytes = keys.signed(PHONE_RUNTIMES, NOW, NOW + DAY, &big);
    assert!(verify(&public, PHONE_RUNTIMES, &bytes, NOW + 1).is_none());
}

#[test]
fn only_the_kinds_have_a_path_on_the_server() {
    assert!(is_path("/v1/signed/phone-runtimes.json"));
    assert!(is_path("/v1/signed/compat-mesa.json"));
    for refused in [
        "/v1/signed/",
        "/v1/signed/.json",
        "/v1/signed/other.json",
        "/v1/signed/phone-runtimes",
        "/v1/signed/phone-runtimes.json/x",
        "/v1/signed/../rtx-remix.json",
        "/v1/signed/phone-runtimes.json.bak",
        "/v2/signed/phone-runtimes.json",
    ] {
        assert!(!is_path(refused), "{refused}");
    }
    for (kind, max) in KINDS {
        assert!(kind.len() <= 32);
        assert!(kind.bytes().next().is_some_and(|b| b.is_ascii_lowercase()));
        assert!(
            kind.bytes()
                .all(|b| b.is_ascii_lowercase() || b.is_ascii_digit() || b == b'-')
        );
        assert!((1024..=1024 * 1024).contains(max));
    }
}

#[test]
fn a_file_is_kept_used_and_never_replaced_by_an_older_one() {
    let keys = keys();
    let temp = tempfile::tempdir().unwrap();
    let root = DataRoot::new(temp.path().join("data")).unwrap();
    // The repository's own list, so other tests that read the phone's Javas see the
    // same entries while this one holds.
    let data = phone_data();
    let first = keys.signed(PHONE_RUNTIMES, NOW + 10, NOW + 30 * DAY, &data);
    assert_eq!(
        take(&root, &keys.public(), PHONE_RUNTIMES, &first, NOW + 11),
        Taken::New
    );
    assert_eq!(*current_at(PHONE_RUNTIMES, NOW + 11).unwrap(), data);
    assert!(current_at(PHONE_RUNTIMES, NOW + 30 * DAY + 10).is_none());
    let kept = temp.path().join("data/shared/signed/phone-runtimes.json");
    assert_eq!(std::fs::read(&kept).unwrap(), first);

    // The same again, an older one, junk: nothing changes.
    assert_eq!(
        take(&root, &keys.public(), PHONE_RUNTIMES, &first, NOW + 12),
        Taken::Same
    );
    let older = keys.signed(PHONE_RUNTIMES, NOW + 5, NOW + 30 * DAY, &data);
    assert_eq!(
        take(&root, &keys.public(), PHONE_RUNTIMES, &older, NOW + 12),
        Taken::Same
    );
    assert_eq!(
        take(&root, &keys.public(), PHONE_RUNTIMES, b"junk", NOW + 12),
        Taken::Refused
    );
    assert_eq!(std::fs::read(&kept).unwrap(), first);
}

#[test]
fn the_signed_data_reads_as_the_built_in_copies_do() {
    // What the workflow signs is the repository's file as it is: the phone's reader
    // takes it back whole.
    let text = serde_json::to_string(&phone_data()).unwrap();
    let listed = crate::runtime::app::parse(&text, crate::storage::paths::TargetArch::Aarch64);
    assert_eq!(listed.len(), 3);
    // Mesa's pins as text, read by the same reader as the built-in table.
    let pins = include_str!("../../../data/compat-mesa.txt");
    assert!(crate::compat::parse(pins).is_some());
    assert!(pins.len() <= 16 * 1024);
    assert!(
        include_str!("../../../data/compat-mesa-licenses.txt").len() <= compat_mesa::MAX_LICENSES
    );
}

fn zip_of(entries: &[(&str, &[u8])]) -> Vec<u8> {
    use std::io::Write as _;
    let mut out = std::io::Cursor::new(Vec::new());
    let mut zip = zip::ZipWriter::new(&mut out);
    for (name, bytes) in entries {
        zip.start_file(*name, zip::write::SimpleFileOptions::default())
            .unwrap();
        zip.write_all(bytes).unwrap();
    }
    zip.finish().unwrap();
    out.into_inner()
}

#[test]
fn only_a_jar_of_the_launchers_own_package_with_its_classes_is_taken() {
    let tweaker = include_bytes!("../../../java/legacy-tweaker/legacy-tweaker.jar");
    let agent = include_bytes!("../../../java/compat-agent/compat-agent.jar");
    let tweaker_classes = [
        "to/fenek/legacy/LegacyTweaker.class",
        "to/fenek/legacy/AlphaTweaker.class",
        "to/fenek/legacy/FmlSortTweaker.class",
    ];
    assert!(launcher_jars::checked(tweaker, &tweaker_classes));
    assert!(launcher_jars::checked(
        agent,
        &["to/fenek/compat/Agent.class"]
    ));
    // A class the launcher names is missing.
    assert!(!launcher_jars::checked(agent, &tweaker_classes));

    let class = "to/fenek/compat/Agent.class";
    let fine = zip_of(&[
        ("META-INF/MANIFEST.MF", b"Manifest-Version: 1.0\r\n"),
        (class, b"x"),
    ]);
    assert!(launcher_jars::checked(&fine, &[class]));
    for entries in [
        vec![(class, &b"x"[..]), ("org/evil/Main.class", b"x")],
        vec![
            (class, &b"x"[..]),
            ("META-INF/services/java.lang.instrument", b"x"),
        ],
        vec![(class, &b"x"[..]), ("to/fenek/../../evil.class", b"x")],
        vec![(class, &b"x"[..]), ("to/fenek/a b.class", b"x")],
        vec![(class, &b"x"[..]), ("native.dll", b"x")],
    ] {
        assert!(
            !launcher_jars::checked(&zip_of(&entries), &[class]),
            "{entries:?}"
        );
    }
    // Junk, and a jar too large.
    assert!(!launcher_jars::checked(b"", &[]));
    assert!(!launcher_jars::checked(b"PK\x03\x04junk", &[]));
    let big = vec![0u8; launcher_jars::MAX_ENTRY_TEST + 1];
    assert!(!launcher_jars::checked(&zip_of(&[(class, &big)]), &[class]));
}

#[test]
fn the_launchers_jar_numbers_are_the_repositorys() {
    let numbers: Value =
        serde_json::from_str(include_str!("../../../data/launcher-jars.json")).unwrap();
    assert_eq!(
        numbers["legacy-tweaker"].as_u64(),
        Some(crate::launch::legacy::LEGACY_TWEAKER_INTERFACE)
    );
    assert_eq!(
        numbers["compat-agent"].as_u64(),
        Some(crate::compat::COMPAT_AGENT_INTERFACE)
    );
}

#[cfg(dev_tree)] // its shared/ file stays in the development repository
#[test]
fn mod_ids_from_the_server_are_plain_and_bounded() {
    let data = serde_json::json!([
        "sodium",
        "Iris",
        "a b",
        "../x",
        "",
        "c2me_fork-2",
        7,
        "x".repeat(65)
    ]);
    assert_eq!(ids_of(Some(&data)), ["sodium", "c2me_fork-2"]);
    assert!(ids_of(None).is_empty());
    assert!(ids_of(Some(&serde_json::json!({"a": 1}))).is_empty());
    let many: Vec<String> = (0..200).map(|i| format!("mod{i}")).collect();
    assert_eq!(ids_of(Some(&serde_json::json!(many))).len(), MAX_IDS);
    // The repository's file has every list, empty or of plain IDs.
    let file: Value =
        serde_json::from_str(include_str!("../../../shared/mod-knowledge.json")).unwrap();
    assert!(file["rtxConflicts"].is_array() && file["gamepadHas"].is_array());
    // Screen-only key starts: plain, ending with a dot, never all of the game's keys.
    let starts = serde_json::json!({"screenKeys": [
        "key.rei.", "bqtweaker.key.", "key.", "key.mouse.", "key.jei.showRecipe", "a b.", 7
    ]});
    assert_eq!(
        super::mod_knowledge::screen_keys_in(&starts),
        ["key.rei.", "bqtweaker.key."]
    );
    assert_eq!(
        super::mod_knowledge::gamepad_phone_in(&file),
        Some(crate::gamepad::OnPhone::built_in())
    );
    // Controller mods on a phone: junk is left out, and a list without them says nothing.
    let phone = |data: Value| super::mod_knowledge::gamepad_phone_in(&data);
    assert_eq!(phone(serde_json::json!({"gamepadHas": []})), None);
    for half in [
        serde_json::json!([]),
        serde_json::json!({}),
        serde_json::json!({"needsLibrary": []}),
        serde_json::json!({"stops": {}}),
    ] {
        assert_eq!(phone(serde_json::json!({ "gamepadPhone": half })), None);
    }
    assert_eq!(
        phone(serde_json::json!({"gamepadPhone": {"needsLibrary": [], "stops": {}}})),
        Some(crate::gamepad::OnPhone::new(Vec::new(), Vec::new()))
    );
    assert_eq!(
        phone(serde_json::json!({"gamepadPhone": {
            "needsLibrary": ["controllable", "a b", 7],
            "stops": {"controllable": ["1.12.2", "1 <b>", 7], "a b": ["1.12.2"]}
        }})),
        Some(crate::gamepad::OnPhone::new(
            vec!["controllable".to_owned()],
            vec![("controllable".to_owned(), vec!["1.12.2".to_owned()])],
        ))
    );
}

#[cfg(dev_tree)] // its shared/ file stays in the development repository
#[test]
fn a_threshold_from_the_server_counts_only_within_its_bounds() {
    use crate::smooth::{
        PC_LIGHT_BELOW_MIB, PC_LIGHT_MAX_THREADS, PC_STRONG_FROM_MIB, PC_STRONG_FROM_THREADS,
        PHONE_LIGHT_BELOW, PHONE_LIGHT_BELOW_MIB, PHONE_SMALL_BELOW_MIB, PHONE_STRONG_FROM_MIB,
    };
    let knobs = [
        &PC_LIGHT_BELOW_MIB,
        &PC_LIGHT_MAX_THREADS,
        &PC_STRONG_FROM_MIB,
        &PC_STRONG_FROM_THREADS,
        &PHONE_SMALL_BELOW_MIB,
        &PHONE_LIGHT_BELOW_MIB,
        &PHONE_LIGHT_BELOW,
        &PHONE_STRONG_FROM_MIB,
        &crate::phone_resolution::LIGHT,
        &crate::phone_pace::MAX_HZ,
        &crate::phone_pace::HOT_STATUS,
        &crate::phone_pace::COOL_SECONDS,
        &crate::phone_pace::SPAWN_CHUNKS,
        &crate::phone_pace::CATCH_UP_MS,
        &crate::phone_pace::KEEP_LAUNCHER,
        &crate::duty::RESTARTS,
        &crate::duty::RESTART_HOLD,
        &crate::duty::HANG_AFTER,
        &crate::worlds::memory::LEAST_SERVER_HEAP,
        &crate::worlds::memory::LEAST_MODDED_SERVER_HEAP,
        &crate::worlds::memory::LEAST_GAME_HEAP,
        &crate::worlds::memory::LEAST_MODDED_GAME_HEAP,
        &crate::log_share::MAX_KIB,
        &crate::log_share::PER_DAY,
        &crate::friends::COMEBACK,
        &crate::smooth::CHECK_MINUTES,
        &crate::smooth::WORSE_PERCENT,
        &crate::smooth::WORSE_LOW_PERCENT,
        &crate::smooth::CPU_MAX_THREADS,
        &crate::smooth::CPU_BEHIND_MS,
        &crate::smooth::MEMORY_BELOW_MIB,
        &crate::smooth::SLOW_FPS,
        &crate::smooth::AUTO_FPS,
        &crate::smooth::AUTO_LOW_FPS,
        &crate::smooth::AUTO_MINUTES,
        &crate::loader::binpatch::OWN_STEP,
        &crate::validation::PHONE_PACK_FROM_MODS,
        &crate::validation::PHONE_PACK_FROM_MIB,
        &crate::validation::PHONE_PACK_HEAP_MIB,
        &crate::mods::PACK_WARN_ABOVE_MODS,
        &crate::mods::PACK_WARN_PERCENT,
    ];
    // The repository's file holds every threshold with the launcher's own value, and
    // nothing else.
    let file: Value = serde_json::from_str(include_str!("../../../shared/tuning.json")).unwrap();
    assert_eq!(file.as_object().unwrap().len(), knobs.len());
    for knob in knobs {
        assert_eq!(
            file[knob.name].as_u64(),
            Some(knob.built_in),
            "{}",
            knob.name
        );
        assert!(
            (knob.min..=knob.max).contains(&knob.built_in),
            "{}",
            knob.name
        );
        assert_eq!(knob.from(&file), knob.built_in);
        // Nothing is under a lowest value of 0.
        for out in [knob.min.checked_sub(1), Some(knob.max + 1)]
            .into_iter()
            .flatten()
        {
            assert_eq!(
                knob.from(&serde_json::json!({ knob.name: out })),
                knob.built_in
            );
        }
        assert_eq!(
            knob.from(&serde_json::json!({ knob.name: knob.max })),
            knob.max
        );
        for junk in [
            serde_json::json!("70"),
            serde_json::json!(-1),
            serde_json::json!(70.5),
            Value::Null,
        ] {
            assert_eq!(
                knob.from(&serde_json::json!({ knob.name: junk })),
                knob.built_in
            );
        }
    }
}

#[test]
fn crash_patterns_keep_only_well_formed_entries() {
    // Until the server's copy is here, the launcher's own.
    assert_eq!(
        crash_patterns::entries().len(),
        crash_analyze::bundled_patterns().len()
    );
    use crash_analyze::CrashPattern;

    let long = "a".repeat(CrashPattern::MAX_CHARS + 1);
    let data = serde_json::json!({ "patterns": [
        { "kind": "graphics_driver", "pattern": "newdriver" },
        { "kind": "overlay", "pattern": "" },
        { "kind": "overlay", "pattern": long },
        { "kind": "overlay" },
        { "kind": "disk_full", "pattern": ["x"] },
        { "kind": "mod_failed_to_load", "pattern": "x", "mod": "sodium", "version": 3 },
        "junk",
    ]});
    let read = CrashPattern::read(&data);
    assert_eq!(read.len(), 2);
    assert_eq!(read[0].pattern, "newdriver");
    assert_eq!(read[1].r#mod.as_deref(), Some("sodium"));
    assert_eq!(read[1].version, None);

    let many: Vec<Value> = (0..CrashPattern::MAX + 5)
        .map(|i| serde_json::json!({ "kind": "overlay", "pattern": format!("p{i}") }))
        .collect();
    let data = serde_json::json!({ "patterns": many });
    assert_eq!(CrashPattern::read(&data).len(), CrashPattern::MAX);
    for junk in [
        Value::Null,
        serde_json::json!({ "patterns": "x" }),
        serde_json::json!([]),
    ] {
        assert!(CrashPattern::read(&junk).is_empty());
    }
}

#[test]
fn help_pages_keep_only_plain_codes_and_languages() {
    let file: Value =
        serde_json::from_str(include_str!("../../../shared/help-errors.json")).unwrap();
    assert!(help_pages::codes_in(&file).len() >= 24);
    assert_eq!(
        help_pages::languages_in(&file),
        [
            "ru", "en", "ar", "uk", "es", "pl", "tr", "ro", "hi", "id", "vi", "th", "pt-br"
        ]
    );

    let data = serde_json::json!({
        "codes": ["DISK_FULL", "disk_full", "_X", "X_", "A-B", "A B", "../X", 3, "", "A".repeat(41)],
        "languages": ["de", "DE", "d", "deut", "d-e", "../", 1, "pt", "pt-br", "pt-BR", "pt_br", "pt-", "es-419", "pt-brazil"],
    });
    assert_eq!(help_pages::codes_in(&data), ["DISK_FULL"]);
    assert_eq!(
        help_pages::languages_in(&data),
        ["de", "pt", "pt-br", "es-419"]
    );

    let many: Vec<String> = (0..100).map(|_| "de".to_owned()).collect();
    let data = serde_json::json!({ "codes": vec!["X"; 100], "languages": many });
    assert_eq!(help_pages::codes_in(&data).len(), help_pages::MAX_CODES);
    assert_eq!(
        help_pages::languages_in(&data).len(),
        help_pages::MAX_LANGUAGES
    );
    for junk in [
        Value::Null,
        serde_json::json!({"codes": "X", "languages": {}}),
    ] {
        assert!(help_pages::codes_in(&junk).is_empty());
        assert!(help_pages::languages_in(&junk).is_empty());
    }
}

#[test]
fn the_automatic_percent_is_a_known_familys_and_a_percent_drawn_at() {
    use phone_auto::percent_in;
    let data = serde_json::json!({"chips": {"adreno-6xx": 70, "mali-valhall": 85, "other": 60}});
    assert_eq!(percent_in(&data, "adreno-6xx"), Some(70));
    assert_eq!(percent_in(&data, "mali-valhall"), Some(85));
    assert_eq!(percent_in(&data, "adreno-7xx"), None);
    assert_eq!(percent_in(&data, "other"), None);
    assert_eq!(percent_in(&data, "unknown"), None);
    for bad in [
        serde_json::json!({"chips": {"adreno-6xx": 72}}),
        serde_json::json!({"chips": {"adreno-6xx": 45}}),
        serde_json::json!({"chips": {"adreno-6xx": 105}}),
        serde_json::json!({"chips": {"adreno-6xx": 356}}),
        serde_json::json!({"chips": {"adreno-6xx": "70"}}),
        serde_json::json!({"chips": {"adreno-6xx": -70}}),
        serde_json::json!({"chips": {"adreno-6xx": 70.0}}),
        serde_json::json!({"chips": []}),
        serde_json::json!({"adreno-6xx": 70}),
        serde_json::json!([]),
    ] {
        assert_eq!(percent_in(&bad, "adreno-6xx"), None, "{bad}");
    }
}

/// The update service takes the kind with the launcher's bound and families.
#[cfg(dev_tree)]
#[test]
fn the_automatic_percents_kind_is_the_servers() {
    let server = include_str!("../../../services/upd/src/signed_data.rs");
    assert!(server.contains("(\"phone-auto\", 4 * 1024),"));
    assert!(server.contains("|| [\"other\", \"unknown\"].contains(&chip.as_str())"));
    for family in crate::launch::phone::GPU_FAMILIES {
        assert!(server.contains(&format!("    \"{family}\",\n")), "{family}");
    }
}

#[test]
fn the_safe_chat_lists_are_read_with_care() {
    let file: Value =
        serde_json::from_str(include_str!("../../../shared/chat-guard.json")).unwrap();
    let text = chat_guard::file_of(&file).expect("the repository's lists");
    let back: Value = serde_json::from_str(&text).unwrap();
    assert!(back.get("about").is_none());
    for name in chat_guard::LISTS {
        assert!(!back[name].as_array().unwrap().is_empty(), "{name}");
    }
    // Never a phrase a world's code or its invitation would meet.
    for phrase in back["scam"].as_array().unwrap() {
        let phrase = phrase.as_str().unwrap();
        for safe in [
            "\u{43a}\u{43e}\u{434} \u{43e}\u{442} \u{43c}\u{438}\u{440}\u{430}",
            "\u{43a}\u{43e}\u{434} \u{43f}\u{440}\u{438}\u{433}\u{43b}\u{430}\u{448}\u{435}\u{43d}\u{438}\u{44f}",
            "invite code",
            "world code",
        ] {
            assert!(!safe.contains(phrase), "{phrase}");
        }
    }
    assert!(chat_guard::file().is_some());
    let junk = [
        serde_json::json!([]),
        serde_json::json!({"roots": [], "words": [], "allow": [], "scam": []}),
        serde_json::json!({"roots": [""], "words": [], "allow": [], "scam": [], "tlds": []}),
        serde_json::json!({"roots": ["a\nb"], "words": [], "allow": [], "scam": [], "tlds": []}),
        serde_json::json!({"roots": [1], "words": [], "allow": [], "scam": [], "tlds": []}),
        serde_json::json!({"roots": ["x".repeat(65)], "words": [], "allow": [], "scam": [], "tlds": []}),
        serde_json::json!({"roots": [], "words": [], "allow": [], "scam": [], "tlds": [], "run": "x"}),
        serde_json::json!({"roots": vec!["ab"; 8_001], "words": [], "allow": [], "scam": [], "tlds": []}),
    ];
    for data in junk {
        assert_eq!(chat_guard::file_of(&data), None, "{data}");
    }
}

#[test]
fn the_closed_servers_are_read_with_care() {
    let a = "0".repeat(40);
    let b = format!("{}1", "a".repeat(39));
    let data = serde_json::json!({ "hashes": [a, b] });
    assert_eq!(
        blocked_servers::file_of(&data).as_deref(),
        Some(format!("{a}\n{b}\n").as_str())
    );
    let junk = [
        serde_json::json!([]),
        serde_json::json!({ "hashes": [] }),
        serde_json::json!({ "hashes": [a], "note": "x" }),
        serde_json::json!({ "hashes": [b, a] }),
        serde_json::json!({ "hashes": [a, a] }),
        serde_json::json!({ "hashes": ["A".repeat(40)] }),
        serde_json::json!({ "hashes": ["0".repeat(39)] }),
        serde_json::json!({ "hashes": [format!("{}\n", "0".repeat(39))] }),
        serde_json::json!({ "hashes": [1] }),
        serde_json::json!({ "hashes": (0..20_001).map(|n| format!("{n:040x}")).collect::<Vec<_>>() }),
    ];
    for data in junk {
        assert_eq!(blocked_servers::file_of(&data), None);
    }
    assert!(KINDS.contains(&(BLOCKED_SERVERS, 1024 * 1024)));
}

/// The update service takes the kind with the launcher's bounds.
#[cfg(dev_tree)]
#[test]
fn the_closed_servers_kind_is_the_servers() {
    let server = include_str!("../../../services/upd/src/signed_data.rs");
    assert!(server.contains("(\"blocked-servers\", 1024 * 1024),"));
    assert!(server.contains(&format!("const MAX_BLOCKED_SERVERS: usize = {};", "20_000")));
    assert_eq!(blocked_servers::MAX_HASHES, 20_000);
}

#[test]
fn help_pages_reads_optional_named_pages() {
    let file: Value =
        serde_json::from_str(include_str!("../../../shared/help-errors.json")).unwrap();
    assert!(help_pages::pages_in(&file).contains(&"touch-controls".to_owned()));
    let mixed = serde_json::json!({
        "pages": ["touch-controls", "java-17", "../evil", "Bad", "-lead", "trail-"],
    });
    assert_eq!(
        help_pages::pages_in(&mixed),
        vec!["touch-controls".to_owned(), "java-17".to_owned()]
    );
    assert_eq!(help_pages::MAX_LANGUAGES, 64);
}

/// Every Priority 1 kind and byte bound matches the update service.
#[cfg(dev_tree)]
#[test]
fn priority1_kinds_match_the_update_service() {
    let server = include_str!("../../../services/upd/src/signed_data.rs");
    for (kind, max, expected) in [
        (PUBLIC_MIRROR, 4 * 1024, "(\"public-mirror\", 4 * 1024),"),
        (EXTERNAL_LINKS, 8 * 1024, "(\"external-links\", 8 * 1024),"),
        (
            LWJGL3IFY_MODS,
            16 * 1024,
            "(\"lwjgl3ify-mods\", 16 * 1024),",
        ),
        (LITELOADER, 32 * 1024, "(\"liteloader\", 32 * 1024),"),
        (MODLOADER, 64 * 1024, "(\"modloader\", 64 * 1024),"),
        (SERVER_BUILDS, 4 * 1024, "(\"server-builds\", 4 * 1024),"),
    ] {
        assert!(KINDS.contains(&(kind, max)), "{kind}");
        assert!(server.contains(expected), "{expected}");
        assert!(is_path(&format!("/v1/signed/{kind}.json")), "{kind}");
    }
    assert!(server.contains("list(\"languages\", 64,"));
}

#[cfg(dev_tree)] // its shared/ file stays in the development repository
#[test]
fn upstream_endpoints_locks_each_key_to_its_host_and_policy() {
    let file: Value =
        serde_json::from_str(include_str!("../../../shared/upstream-endpoints.json")).unwrap();
    assert_eq!(
        upstream_endpoints::resolve_in(
            &file,
            "mojang_java_index",
            crate::runtime::mojang::INDEX_URL,
            SourcePolicy::MojangMetadata
        )
        .as_deref(),
        Some(crate::runtime::mojang::INDEX_URL)
    );
    for (key, built_in) in [
        ("fabric_meta", crate::loader::meta::FABRIC_META),
        ("quilt_meta", crate::loader::meta::QUILT_META),
        (
            "legacy_fabric_meta",
            crate::loader::meta::LEGACY_FABRIC_META,
        ),
        ("ornithe_meta", crate::loader::meta::ORNITHE_META),
        ("babric_meta", crate::loader::meta::BABRIC_META),
        ("forge_maven", crate::loader::meta::FORGE_MAVEN),
        ("forge_promotions", crate::loader::meta::FORGE_PROMOTIONS),
        ("neoforge_maven", crate::loader::meta::NEOFORGE_MAVEN),
        ("cleanroom_maven", crate::loader::meta::CLEANROOM_MAVEN),
        ("lwjgl3ify_maven", crate::loader::lwjgl3ify::MAVEN),
        ("lwjgl3ify_versions", crate::loader::lwjgl3ify::VERSIONS),
    ] {
        assert_eq!(
            upstream_endpoints::resolve_in(&file, key, built_in, SourcePolicy::ModLoaders)
                .as_deref(),
            Some(built_in),
            "{key}"
        );
    }

    // Same-host path update (e.g. rotated Mojang product hash or Fabric v3) is accepted.
    let rotated = serde_json::json!({
        "endpoints": {
            "mojang_java_index": "https://piston-meta.mojang.com/v1/products/java-runtime/0000000000000000000000000000000000000001/all.json",
            "fabric_meta": "https://meta.fabricmc.net/v3",
        }
    });
    assert_eq!(
        upstream_endpoints::resolve_in(
            &rotated,
            "mojang_java_index",
            crate::runtime::mojang::INDEX_URL,
            SourcePolicy::MojangMetadata
        )
        .as_deref(),
        Some(
            "https://piston-meta.mojang.com/v1/products/java-runtime/0000000000000000000000000000000000000001/all.json"
        )
    );
    assert_eq!(
        upstream_endpoints::resolve_in(
            &rotated,
            "fabric_meta",
            crate::loader::meta::FABRIC_META,
            SourcePolicy::ModLoaders
        )
        .as_deref(),
        Some("https://meta.fabricmc.net/v3")
    );

    // Host switches, HTTP, ports, userinfo, trailing slashes, traversal, queries, fragments, extra fields are rejected.
    for bad in [
        serde_json::json!({"endpoints": {"fabric_meta": "https://meta.quiltmc.org/v3"}}),
        serde_json::json!({"endpoints": {"fabric_meta": "https://evil.example/v2"}}),
        serde_json::json!({"endpoints": {"fabric_meta": "https://meta.fabricmc.net.evil.example/v2"}}),
        serde_json::json!({"endpoints": {"fabric_meta": "https://meta.fabricmc.net@evil.example/v2"}}),
        serde_json::json!({"endpoints": {"fabric_meta": "http://meta.fabricmc.net/v2"}}),
        serde_json::json!({"endpoints": {"fabric_meta": "https://meta.fabricmc.net:8443/v2"}}),
        serde_json::json!({"endpoints": {"fabric_meta": "https://meta.fabricmc.net/v2/"}}),
        serde_json::json!({"endpoints": {"fabric_meta": "https://meta.fabricmc.net/../v2"}}),
        serde_json::json!({"endpoints": {"fabric_meta": "https://meta.fabricmc.net/v2?x=1"}}),
        serde_json::json!({"endpoints": {"fabric_meta": "https://meta.fabricmc.net/v2#frag"}}),
        serde_json::json!({"endpoints": {"fabric_meta": "https://meta.fabricmc.net/v2"}, "extra": 1}),
    ] {
        assert_eq!(
            upstream_endpoints::resolve_in(
                &bad,
                "fabric_meta",
                crate::loader::meta::FABRIC_META,
                SourcePolicy::ModLoaders
            ),
            None,
            "{bad}"
        );
    }
}

#[cfg(dev_tree)] // its shared/ file stays in the development repository
#[test]
fn discord_config_supports_kill_switch_override_and_fallback() {
    let file: Value =
        serde_json::from_str(include_str!("../../../shared/discord-config.json")).unwrap();
    // Repository default: enabled = true, appId = null -> preserves build-time ID.
    assert_eq!(
        discord_config::resolve_in(&file, Some("111111111111111111")),
        Some(Some("111111111111111111".to_owned()))
    );
    assert_eq!(discord_config::resolve_in(&file, None), Some(None));

    // Kill-switch turns Discord off even when build-time ID is present.
    assert_eq!(
        discord_config::resolve_in(
            &serde_json::json!({"enabled": false, "appId": "222222222222222222"}),
            Some("111111111111111111")
        ),
        Some(None)
    );
    // Valid snowflake overrides build-time ID.
    assert_eq!(
        discord_config::resolve_in(
            &serde_json::json!({"enabled": true, "appId": "222222222222222222"}),
            Some("111111111111111111")
        ),
        Some(Some("222222222222222222".to_owned()))
    );
    // The community switch: on in the repository since the server opened,
    // on only as a true bool, and it leaves the application ID alone.
    assert!(discord_config::community_in(&file));
    let open = serde_json::json!({"enabled": true, "appId": null, "community": true});
    assert!(discord_config::community_in(&open));
    assert_eq!(
        discord_config::resolve_in(&open, Some("111111111111111111")),
        Some(Some("111111111111111111".to_owned()))
    );
    for closed in [
        serde_json::json!({"enabled": true, "community": "yes"}),
        serde_json::json!({"enabled": true, "community": true, "extra": 1}),
        serde_json::json!({}),
    ] {
        assert!(!discord_config::community_in(&closed), "{closed}");
    }
    // Invalid data returns None so caller falls back safely to built_in.
    for bad in [
        serde_json::json!({}),
        serde_json::json!({"enabled": "yes", "appId": null}),
        serde_json::json!({"enabled": true, "appId": ""}),
        serde_json::json!({"enabled": true, "appId": "12345"}),
        serde_json::json!({"enabled": true, "appId": "12345678901234567a"}),
        serde_json::json!({"enabled": true, "appId": null, "extra": 1}),
    ] {
        assert_eq!(
            discord_config::resolve_in(&bad, Some("111111111111111111")),
            None,
            "{bad}"
        );
    }
}

/// Every Priority 2 kind and byte bound matches the update service.
#[cfg(dev_tree)]
#[test]
fn priority2_kinds_match_the_update_service() {
    let server = include_str!("../../../services/upd/src/signed_data.rs");
    for (kind, max, expected) in [
        (
            UPSTREAM_ENDPOINTS,
            8 * 1024,
            "(\"upstream-endpoints\", 8 * 1024),",
        ),
        (DISCORD_CONFIG, 2 * 1024, "(\"discord-config\", 2 * 1024),"),
        (
            crate::achievements::book::KIND,
            1024 * 1024,
            "(\"achievements\", 1024 * 1024),",
        ),
    ] {
        assert!(KINDS.contains(&(kind, max)), "{kind}");
        assert!(server.contains(expected), "{expected}");
        assert!(is_path(&format!("/v1/signed/{kind}.json")), "{kind}");
    }
}

#[test]
fn signed_index_parses_and_filters_by_platform_and_serial() {
    assert!(!is_path(INDEX_PATH), "index is not a signed kind");
    assert!(
        SourcePolicy::Routes
            .check(&format!("https://upd.lapi.sh{INDEX_PATH}"))
            .is_ok(),
        "Routes policy must allow /v1/signed/index.json"
    );
    let parsed = parse_index(br#"{"serials":{"tuning":100,"phone-runtimes":200,"compat-mesa":300,"labymod":400,"filming":500,"unknown":999}}"#).unwrap();
    assert_eq!(parsed.get("tuning"), Some(&100));
    assert!(parse_index(b"{}").is_none());
    assert!(parse_index(br#"{"serials":{},"extra":1}"#).is_none());
    assert!(parse_index(&vec![b' '; MAX_INDEX_BYTES + 1]).is_none());

    // Platform filter skips irrelevant OS kinds.
    assert_eq!(
        active_on_this_platform(PHONE_RUNTIMES),
        crate::smooth::PHONE
    );
    assert_eq!(active_on_this_platform(PHONE_MESA), crate::smooth::PHONE);
    assert_eq!(active_on_this_platform(COMPAT_MESA), cfg!(windows));
    assert_eq!(active_on_this_platform(LABYMOD), !crate::smooth::PHONE);
    // The community switch is read on phones too.
    assert!(active_on_this_platform(DISCORD_CONFIG));
    assert!(active_on_this_platform(TUNING));

    // kinds_to_fetch skips OS-irrelevant and unknown kinds.
    let to_fetch: Vec<&str> = kinds_to_fetch(&parsed, NOW)
        .into_iter()
        .map(|(k, _)| k)
        .collect();
    assert!(!to_fetch.contains(&"unknown"));
    // The filming worlds' list is fetched only for their window.
    assert!(!to_fetch.contains(&FILMING));
    assert!(is_newer(&parsed, FILMING, NOW));
    assert_eq!(to_fetch.contains(&PHONE_RUNTIMES), crate::smooth::PHONE);
    assert_eq!(to_fetch.contains(&COMPAT_MESA), cfg!(windows));
    assert_eq!(to_fetch.contains(&LABYMOD), !crate::smooth::PHONE);
}

/// The update service takes the broken mods' kind with the launcher's bounds.
#[cfg(dev_tree)]
#[test]
fn the_broken_mods_kind_is_the_servers() {
    let server = include_str!("../../../services/upd/src/signed_data.rs");
    assert!(KINDS.contains(&(BROKEN_MODS, 256 * 1024)));
    assert!(server.contains("(\"broken-mods\", 256 * 1024),"));
    assert!(server.contains("const MAX_BROKEN_MODS: usize = 2000;"));
    assert!(server.contains("const MAX_BROKEN_VERSIONS: usize = 16;"));
    assert!(server.contains("const MAX_BROKEN_GAMES: usize = 32;"));
    assert!(server.contains("const MAX_BROKEN_VERSION_CHARS: usize = 64;"));
    assert_eq!(crate::mods::broken::MAX_ENTRIES, 2000);
    assert_eq!(crate::mods::broken::MAX_VERSIONS, 16);
    assert_eq!(crate::mods::broken::MAX_GAMES, 32);
    assert_eq!(crate::mods::broken::MAX_VERSION_CHARS, 64);
    assert!(is_path("/v1/signed/broken-mods.json"));
}

/// The update service takes the broken drivers' kind with the launcher's bounds.
#[cfg(dev_tree)]
#[test]
fn the_broken_drivers_kind_is_the_servers() {
    let server = include_str!("../../../services/upd/src/signed_data.rs");
    assert!(KINDS.contains(&(BROKEN_DRIVERS, 64 * 1024)));
    assert!(server.contains("(\"broken-drivers\", 64 * 1024),"));
    assert!(server.contains("const MAX_BROKEN_DRIVERS: usize = 500;"));
    assert_eq!(crate::broken_drivers::MAX_ENTRIES, 500);
    assert!(is_path("/v1/signed/broken-drivers.json"));
    assert_eq!(active_on_this_platform(BROKEN_DRIVERS), cfg!(windows));
}

/// The update service takes the refused loader builds' kind with the launcher's bounds
/// and names.
#[cfg(dev_tree)]
#[test]
fn the_refused_builds_kind_is_the_servers() {
    let server = include_str!("../../../services/upd/src/signed_data.rs");
    assert!(KINDS.contains(&(REFUSED_BUILDS, 128 * 1024)));
    assert!(server.contains("(\"refused-builds\", 128 * 1024),"));
    assert!(server.contains("const MAX_REFUSED_BUILDS: usize = 1000;"));
    assert_eq!(crate::loader::refused::MAX_ENTRIES, 1000);
    assert!(is_path("/v1/signed/refused-builds.json"));
    assert!(active_on_this_platform(REFUSED_BUILDS));
    let (_, loaders) = server
        .split_once("const REFUSED_LOADERS: [&str; 14] = [")
        .unwrap();
    let mut loaders: Vec<_> = loaders
        .split_once("];")
        .unwrap()
        .0
        .split(',')
        .map(|l| l.trim().trim_matches('"'))
        .filter(|l| !l.is_empty())
        .collect();
    loaders.sort_unstable();
    let mut ours: Vec<_> = crate::loader::LoaderKind::ALL
        .iter()
        .map(|k| k.as_str())
        .collect();
    ours.sort_unstable();
    assert_eq!(loaders, ours);
}

/// The update service takes the filming worlds' kind with the launcher's bounds.
#[cfg(dev_tree)]
#[test]
fn the_filming_kind_is_the_servers() {
    use crate::filming::{MAX_MODS, MAX_PICTURE, MAX_PLACES, MAX_SCENES, MAX_WORLD};
    let server = include_str!("../../../services/upd/src/signed_data.rs");
    assert!(KINDS.contains(&(FILMING, 512 * 1024)));
    assert!(server.contains("(\"filming\", 512 * 1024),"));
    for line in [
        "const MAX_FILMED_MODS: usize = 64;",
        "const MAX_FILMING_PLACES: usize = 64;",
        "const MAX_FILMING_SCENES: u64 = 24;",
        "const MAX_FILMING_WORLD: u64 = 16 * 1024 * 1024;",
        "const MAX_FILMING_PICTURE: u64 = 300 * 1024;",
    ] {
        assert!(server.contains(line), "{line}");
    }
    assert_eq!((MAX_MODS, MAX_PLACES, MAX_SCENES), (64, 64, 24));
    assert_eq!((MAX_WORLD, MAX_PICTURE), (16 * 1024 * 1024, 300 * 1024));
    assert!(is_path("/v1/signed/filming.json"));
}

/// The update service takes the installer tools' kind with the launcher's bounds, and only
/// habits the launcher has.
#[cfg(dev_tree)]
#[test]
fn the_loader_tools_kind_is_the_servers() {
    let server = include_str!("../../../services/upd/src/signed_data.rs");
    assert!(KINDS.contains(&(LOADER_TOOLS, 32 * 1024)));
    assert!(server.contains("(\"loader-tools\", 32 * 1024),"));
    assert!(server.contains("const MAX_LOADER_TOOLS: usize = 200;"));
    assert_eq!(crate::loader::tools::MAX_TOOLS, 200);
    assert!(is_path("/v1/signed/loader-tools.json"));
    assert!(active_on_this_platform(LOADER_TOOLS));
    let code = concat!(
        include_str!("../loader/binpatch.rs"),
        include_str!("../loader/tools.rs"),
        include_str!("../loader/renamer.rs"),
        include_str!("../loader/splitter.rs")
    );
    let (_, habits) = server
        .split_once("const LOADER_TOOL_HABITS: &[&str] = &[")
        .unwrap();
    for habit in habits.split_once("];").unwrap().0.split(',') {
        let habit = habit.trim();
        assert!(habit.is_empty() || code.contains(habit), "{habit}");
    }
}
