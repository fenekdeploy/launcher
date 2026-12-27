use super::*;
use crate::install::plan::plan_game;
use crate::install::rules::{MetaOs, RuleContext};

const B1_7_3: &[u8] = include_bytes!("../../../tests/fixtures/mojang/b1.7.3.json");

fn zip(path: &Path, entries: &[(&str, &[u8])]) {
    let mut zip = zip::ZipWriter::new(fs::File::create(path).unwrap());
    for (name, body) in entries {
        if name.ends_with('/') {
            zip.add_directory(*name, zip::write::SimpleFileOptions::default())
                .unwrap();
        } else {
            zip.start_file(*name, zip::write::SimpleFileOptions::default())
                .unwrap();
            zip.write_all(body).unwrap();
        }
    }
    zip.finish().unwrap();
}

fn sha(text: &str) -> Sha1 {
    Sha1::parse(&hex::encode(sha1::Sha1::digest(text.as_bytes()))).unwrap()
}

fn item(text: &str) -> OwnJarMod {
    OwnJarMod {
        sha1: sha(text),
        size: 10,
        name: format!("{text}.zip"),
    }
}

#[test]
fn a_name_is_the_file_s_own_and_plain() {
    assert_eq!(
        clean_name("C:\\Users\\x\\OptiFine_1.5.2.zip"),
        "OptiFine_1.5.2.zip"
    );
    assert_eq!(clean_name("/home/x/mo creatures.zip"), "mo creatures.zip");
    assert_eq!(clean_name("evil\u{202e}piz.jar"), "evilpiz.jar");
    assert_eq!(clean_name("a\nb\u{0}c.zip"), "abc.zip");
    assert_eq!(
        clean_name(
            "a\u{200b}b\u{feff}c\u{061c}d\u{2028}e\u{2029}f\u{200d}\u{00ad}\u{2060}\u{180e}.zip"
        ),
        "abcdef.zip"
    );
    assert_eq!(clean_name("  "), "jar mod");
    assert_eq!(clean_name("dir/"), "jar mod");
    assert_eq!(clean_name(&"x".repeat(500)).chars().count(), MAX_NAME_CHARS);
}

#[test]
fn the_list_is_read_leniently() {
    let good = sha("a");
    let json = serde_json::json!([
        {"sha1": good.as_str(), "size": 5, "name": "a\u{0}.zip"},
        {"sha1": good.as_str(), "size": 5, "name": "again.zip"},
        {"sha1": "not hex", "size": 5, "name": "x"},
        {"sha1": sha("b").as_str(), "size": 0, "name": "empty"},
        {"sha1": sha("c").as_str(), "size": MAX_FILE_BYTES + 1, "name": "big"},
        {"sha1": sha("d").as_str(), "name": "no size"},
        "junk",
        7
    ]);
    let list = read_lenient(json).unwrap();
    assert_eq!(list.len(), 1);
    assert_eq!(list[0].name, "a.zip");
    assert!(
        read_lenient(serde_json::json!({"a": 1}))
            .unwrap()
            .is_empty()
    );
    let many: Vec<_> = (0..100)
        .map(|i| serde_json::json!({"sha1": sha(&i.to_string()).as_str(), "size": 1, "name": "x"}))
        .collect();
    assert_eq!(
        read_lenient(serde_json::Value::Array(many)).unwrap().len(),
        MAX_OWN
    );
}

#[test]
fn only_safe_archives_with_classes_are_taken() {
    let dir = tempfile::tempdir().unwrap();
    let ok = dir.path().join("ok.zip");
    zip(
        &ok,
        &[
            ("a/", b""),
            ("a/B.class", b"x"),
            ("META-INF/MANIFEST.MF", b"m"),
        ],
    );
    check_archive(&ok).unwrap();

    for (name, entries) in [
        ("up.zip", vec![("../evil.class", &b"x"[..])]),
        ("abs.zip", vec![("/etc/x.class", &b"x"[..])]),
        ("back.zip", vec![("a\\..\\b.class", &b"x"[..])]),
        ("drive.zip", vec![("C:/x.class", &b"x"[..])]),
        ("meta.zip", vec![("META-INF/x.class", &b"x"[..])]),
        ("dirs.zip", vec![("a/", &b""[..])]),
    ] {
        let path = dir.path().join(name);
        zip(&path, &entries);
        assert!(check_archive(&path).is_err(), "{name}");
    }
    let text = dir.path().join("text.zip");
    fs::write(&text, b"not a zip").unwrap();
    assert!(check_archive(&text).is_err());
    assert!(check_archive(dir.path()).is_err());
    let big = dir.path().join("big.zip");
    fs::File::create(&big)
        .unwrap()
        .set_len(MAX_FILE_BYTES + 1)
        .unwrap();
    assert!(check_archive(&big).is_err());
}

#[test]
fn a_kept_file_is_named_by_its_sum_and_nothing_stays_of_a_refused_one() {
    let dir = tempfile::tempdir().unwrap();
    let root = DataRoot::new(dir.path().join("data")).unwrap();
    let id = InstanceId::generate();
    let source = dir.path().join("Mod.zip");
    zip(&source, &[("Mod.class", b"x")]);
    let kept = keep(&root, id, &source, "/x/Mod.zip").unwrap();
    assert_eq!(kept.name, "Mod.zip");
    let path = file_path(&root, id, &kept.sha1);
    assert_eq!(fs::read(&path).unwrap(), fs::read(&source).unwrap());
    assert_eq!(kept.size, fs::metadata(&source).unwrap().len());

    let bad = dir.path().join("bad.zip");
    fs::write(&bad, b"junk").unwrap();
    assert!(keep(&root, id, &bad, "bad.zip").is_err());
    let names: Vec<_> = fs::read_dir(folder(&root, id))
        .unwrap()
        .map(|e| e.unwrap().file_name().into_string().unwrap())
        .collect();
    assert_eq!(names, [format!("{}.jar", kept.sha1.as_str())]);

    fs::write(folder(&root, id).join(".incoming-1-2"), b"left").unwrap();
    fs::write(
        folder(&root, id).join(format!("{}.jar", sha("old").as_str())),
        b"o",
    )
    .unwrap();
    // Just written, they may be an add on its way into the list: they stay.
    sweep(&root, id, std::slice::from_ref(&kept));
    assert_eq!(fs::read_dir(folder(&root, id)).unwrap().count(), 3);
    let age = |dir: &Path| {
        for entry in fs::read_dir(dir).unwrap() {
            fs::File::options()
                .write(true)
                .open(entry.unwrap().path())
                .unwrap()
                .set_modified(std::time::SystemTime::now() - std::time::Duration::from_secs(3600))
                .unwrap();
        }
    };
    age(&folder(&root, id));
    sweep(&root, id, std::slice::from_ref(&kept));
    assert_eq!(fs::read_dir(folder(&root, id)).unwrap().count(), 1);
    sweep(&root, id, &[]);
    assert_eq!(fs::read_dir(folder(&root, id)).unwrap().count(), 0);
}

#[test]
fn the_list_moves_and_bounds() {
    let mut list = Vec::new();
    add(&mut list, item("a")).unwrap();
    add(&mut list, item("b")).unwrap();
    add(&mut list, item("c")).unwrap();
    assert!(add(&mut list, item("a")).is_err());
    shift(&mut list, &sha("c"), true).unwrap();
    shift(&mut list, &sha("a"), true).unwrap();
    shift(&mut list, &sha("b"), false).unwrap();
    let names: Vec<_> = list.iter().map(|o| o.name.as_str()).collect();
    assert_eq!(names, ["a.zip", "c.zip", "b.zip"]);
    assert!(shift(&mut list, &sha("z"), true).is_err());
    remove(&mut list, &sha("c")).unwrap();
    assert!(remove(&mut list, &sha("c")).is_err());
    assert_eq!(list.len(), 2);
    for i in 0..MAX_OWN - 2 {
        add(&mut list, item(&format!("n{i}"))).unwrap();
    }
    assert!(add(&mut list, item("over")).is_err());
}

#[test]
fn a_pinned_modloader_is_known_by_its_sum() {
    let build = crate::loader::modloader::build("b1.7.3", "b1.7.3").unwrap();
    let sha1 = Sha1::parse(&build.sha1).unwrap();
    assert_eq!(known(&sha1).as_deref(), Some("ModLoader b1.7.3"));
    assert!(known(&sha("other")).is_none());
}

#[test]
fn a_start_plays_the_game_jar_with_the_player_s_archives_laid_over() {
    let dir = tempfile::tempdir().unwrap();
    let root = DataRoot::new(dir.path().join("data")).unwrap();
    let id = InstanceId::generate();
    let descriptor = Sha1::parse(&hex::encode(sha1::Sha1::digest(B1_7_3))).unwrap();
    let mut plan = plan_game(
        B1_7_3,
        "https://piston-meta.mojang.com/v1/packages/x/b1.7.3.json",
        &descriptor,
        "b1.7.3",
        &RuleContext::with_default_features(MetaOs::Linux, "x86_64", Some("6.0".to_owned())),
    )
    .unwrap();
    let client = crate::download::resolve_managed_path(&root, &plan.client.path).unwrap();
    fs::create_dir_all(client.parent().unwrap()).unwrap();
    zip(&client, &[("a.class", b"game"), ("b.class", b"game")]);
    let source = dir.path().join("first.zip");
    zip(&source, &[("a.class", b"first")]);
    let first = keep(&root, id, &source, "first.zip").unwrap();
    zip(&source, &[("a.class", b"second"), ("c.class", b"second")]);
    let second = keep(&root, id, &source, "second.zip").unwrap();

    let untouched = plan.clone();
    apply(&root, id, &[], &mut plan).unwrap();
    assert_eq!(plan, untouched);

    let own = [first.clone(), second.clone()];
    apply(&root, id, &own, &mut plan).unwrap();
    assert!(!plan.classpath.contains(&untouched.client.path));
    let built = plan
        .classpath
        .iter()
        .find(|p| p.starts_with("shared/clients/jarmods/own/"))
        .unwrap()
        .clone();
    let mut jar = zip::ZipArchive::new(
        fs::File::open(crate::download::resolve_managed_path(&root, &built).unwrap()).unwrap(),
    )
    .unwrap();
    let mut read = |name: &str| {
        let mut body = String::new();
        jar.by_name(name)
            .unwrap()
            .read_to_string(&mut body)
            .unwrap();
        body
    };
    assert_eq!(read("a.class"), "second");
    assert_eq!(read("b.class"), "game");
    assert_eq!(read("c.class"), "second");

    // Another order is another jar.
    let mut again = untouched.clone();
    apply(&root, id, &[second.clone(), first.clone()], &mut again).unwrap();
    assert_ne!(again.classpath, plan.classpath);

    // A changed file stops the start.
    fs::write(file_path(&root, id, &first.sha1), b"changed").unwrap();
    let mut changed_plan = untouched.clone();
    let error = apply(&root, id, &own, &mut changed_plan).unwrap_err();
    assert_eq!(error.code, ErrorCode::HashMismatch);
    fs::remove_file(file_path(&root, id, &second.sha1)).unwrap();
    assert!(apply(&root, id, &[second], &mut untouched.clone()).is_err());
}

#[test]
fn the_block_is_offered_on_games_of_the_jar_mod_time() {
    for game in [
        "a1.1.2_01",
        "b1.7.3",
        "c0.30_01c",
        "inf-20100618",
        "rd-132211",
        "1.0",
        "1.2.5",
        "1.5.2",
        "1.6.4",
    ] {
        assert!(jar_mod_era(game), "{game}");
    }
    for game in [
        "1.7.10",
        "1.12.2",
        "26.4-snapshot-8",
        "12w34a",
        "1.6.4-pre",
        "about",
        "1.",
        "b",
        "1.6.4.1.2",
    ] {
        assert!(!jar_mod_era(game), "{game}");
    }
}

/// An archive the game jar's builder could not unpack is refused when it is added,
/// not on every install after: here one whose bytes no longer match their CRC.
#[test]
fn an_archive_that_does_not_unpack_is_refused_at_once() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("broken.zip");
    let mut writer = zip::ZipWriter::new(fs::File::create(&path).unwrap());
    let stored =
        zip::write::SimpleFileOptions::default().compression_method(zip::CompressionMethod::Stored);
    writer.start_file("a.class", stored).unwrap();
    std::io::Write::write_all(&mut writer, b"CAFEBABE-the-class").unwrap();
    writer.finish().unwrap();
    let mut bytes = fs::read(&path).unwrap();
    let at = bytes.windows(8).position(|w| w == b"CAFEBABE").unwrap();
    bytes[at] = b'X';
    fs::write(&path, &bytes).unwrap();
    assert!(check_archive(&path).is_err());
}
