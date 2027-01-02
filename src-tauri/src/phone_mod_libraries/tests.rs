use std::io::Write as _;

use serde_json::json;

use super::*;
use crate::storage::paths::Sha256;

fn library(id: &str, ours: &str, replaces: &[(&str, u64)]) -> Library {
    Library {
        id: id.to_owned(),
        file: NativeFile {
            name: ours.to_owned(),
            sha256: "ab".repeat(32),
            size: 4,
        },
        replaces: replaces
            .iter()
            .map(|(name, size)| NativeFile {
                name: (*name).to_owned(),
                sha256: "cd".repeat(32),
                size: *size,
            })
            .collect(),
        properties: BTreeMap::new(),
        since: None,
    }
}

fn jar(entries: &[(&str, &[u8])]) -> Vec<u8> {
    let mut zip = zip::ZipWriter::new(std::io::Cursor::new(Vec::new()));
    for (name, bytes) in entries {
        zip.start_file(*name, zip::write::SimpleFileOptions::default())
            .unwrap();
        zip.write_all(bytes).unwrap();
    }
    zip.finish().unwrap().into_inner()
}

#[test]
fn the_built_in_list_reads() {
    let list = parse(LIST).unwrap();
    let raw: Raw = serde_json::from_str(LIST).unwrap();
    assert_eq!(list.len(), raw.libraries.len());
}

#[test]
fn a_library_out_of_shape_is_left_out_and_junk_refuses_the_list() {
    let good = json!({
        "id": "mods-1",
        "file": {"name": "libzstd.so", "sha256": "ab".repeat(32), "size": 4},
        "replaces": [{"name": "libZstd-1.6.so", "sha256": "cd".repeat(32), "size": 5}],
    });
    let read = |library: serde_json::Value| {
        parse(&json!({"about": "x", "libraries": [library]}).to_string()).map(|l| l.len())
    };
    assert_eq!(read(good.clone()), Some(1));
    // A fix of the engine (`crate::phone_engine`) is no library, and costs no other entry.
    let fix = json!({"id": "engine-1", "engine": 1, "java": [8], "files": [good["file"]]});
    let both = json!({"libraries": [fix, good]}).to_string();
    assert_eq!(parse(&both).unwrap().len(), 1);
    for (pointer, value) in [
        ("/id", json!("../x")),
        ("/file/name", json!("../libx.so")),
        ("/file/sha256", json!("ab")),
        ("/file/size", json!(0)),
        ("/file/size", json!(MAX_FILE_BYTES + 1)),
        ("/replaces", json!([])),
        (
            "/replaces",
            json!(vec![good["replaces"][0].clone(); MAX_REPLACES + 1]),
        ),
        ("/replaces/0/name", json!("a/libx.so")),
        ("/replaces/0/name", json!("libx.so\n")),
        ("/replaces/0/sha256", json!("gh".repeat(32))),
        ("/replaces/0/sha256", json!("ab".repeat(32))),
        ("/replaces/0/size", json!(0)),
    ] {
        let mut bad = good.clone();
        *bad.pointer_mut(pointer).unwrap() = value.clone();
        assert_eq!(read(bad), Some(0), "{pointer} {value}");
    }
    for (name, taken) in [
        ("dh_sqlite.lib.path", 1),
        ("org.sqlite.lib.path", 1),
        ("ZstdNative.Path-x", 1),
        ("", 0),
        ("one", 0),
        ("org..sqlite", 0),
        ("org.sqlite.", 0),
        ("a.b=c", 0),
        ("a.b c", 0),
        ("-Xmx.a", 0),
        ("a.b\n", 0),
        (&format!("a.{}", "b".repeat(95)), 0),
        // The game process refuses these.
        ("java.library.path", 0),
        ("jdk.x", 0),
        ("jna.library.path", 0),
        ("org.lwjgl.librarypath", 0),
    ] {
        let mut with = good.clone();
        with["properties"] = json!({name: "folder"});
        assert_eq!(read(with), Some(taken), "{name:?}");
    }
    for (value, taken) in [
        (json!({}), 1),
        (json!({"a.b": "name", "a.c": "file"}), 1),
        // A value of the list's own is never passed on.
        (json!({"a.b": "true"}), 0),
        (json!({"a.b": "/system/lib64/x.so"}), 0),
        (
            json!({"a.a": "file", "a.b": "file", "a.c": "file", "a.d": "file", "a.e": "file"}),
            0,
        ),
    ] {
        let mut with = good.clone();
        with["properties"] = value.clone();
        assert_eq!(read(with), Some(taken), "{value}");
    }
    for (since, taken) in [
        ("1.2.11", 1),
        ("1.2", 0),
        ("1.2.11-beta", 0),
        ("", 0),
        ("1.2.11111111111111111", 0),
    ] {
        let mut with = good.clone();
        with["since"] = json!(since);
        assert_eq!(read(with), Some(taken), "{since:?}");
    }
    let mut extra = good.clone();
    extra["url"] = json!("https://example.com");
    assert_eq!(read(extra.clone()), Some(0));
    // A later launcher's entry does not take the others with it.
    let both = json!({"libraries": [extra, "junk", good.clone()]}).to_string();
    assert_eq!(parse(&both).map(|l| l.len()), Some(1));
    assert!(parse(&json!({"libraries": vec![good; MAX_LIBRARIES + 1]}).to_string()).is_none());
    assert!(parse(r#"{"about": "x"}"#).is_none());
    assert!(parse("[]").is_none());
}

#[test]
fn only_the_libraries_the_mods_carry_are_needed() {
    let dir = tempfile::tempdir().unwrap();
    let mods = dir.path().join("game").join("mods");
    std::fs::create_dir_all(&mods).unwrap();
    let list = [
        library("1", "libzstd.so", &[("libzstd-1.6.so", 3)]),
        library(
            "1",
            "libsqlite.so",
            &[("libsqlite.so", 9), ("libsqlite.so", 4)],
        ),
        library("1", "libother.so", &[("libzstd-1.6.so", 8)]),
        library("1", "liboff.so", &[("liboff.so", 3)]),
        // A library the mod keeps in an archive of its own: the archive tells.
        library(
            "1",
            "librapier.so",
            &[("rapier_linux.so", 9), ("rapier.zip.l4z", 5)],
        ),
    ];
    assert!(needed(&mods, &list, &CancelToken::new()).is_empty());
    let nested = jar(&[("org/sqlite/linux/libsqlite.so", b"four")]);
    std::fs::write(
        mods.join("a.jar"),
        jar(&[
            ("linux/aarch64/libzstd-1.6.so", b"abc"),
            ("natives/rapier.zip.l4z", b"packs"),
            ("META-INF/jars/sqlite.jar", &nested),
        ]),
    )
    .unwrap();
    std::fs::write(mods.join("junk.jar"), b"not a jar").unwrap();
    // A mod that is turned off is not looked at.
    std::fs::write(mods.join("b.jar.disabled"), jar(&[("liboff.so", b"abc")])).unwrap();
    let names: Vec<String> = needed(&mods, &list, &CancelToken::new())
        .into_iter()
        .map(|l| l.file.name)
        .collect();
    assert_eq!(names, ["libzstd.so", "libsqlite.so", "librapier.so"]);
    let cancelled = CancelToken::new();
    cancelled.cancel();
    assert!(needed(&mods, &list, &cancelled).is_empty());
}

#[test]
fn a_jar_is_read_again_only_once_it_changed() {
    let temp = tempfile::tempdir().unwrap();
    let path = temp.path().join("a.jar");
    let look = |budget: &mut mod_meta::Budget| {
        let file = std::fs::File::open(&path).unwrap();
        carried(&path, file, budget)
    };
    let inner = jar(&[("libinner.so", b"four")]);
    std::fs::write(&path, jar(&[("liba.so", b"abc"), ("in.jar", &inner)])).unwrap();
    // A spent budget leaves the jar inside closed, and that look is not remembered.
    let mut spent = mod_meta::Budget::new(0, 0);
    assert_eq!(look(&mut spent), [("liba.so".to_owned(), 3)]);
    // Nor one that had too little left for it.
    let mut short = mod_meta::Budget::new(8, inner.len() as u64 - 1);
    assert_eq!(look(&mut short).len(), 1);
    assert!(short.spent());
    let whole = look(&mut budget());
    assert_eq!(whole.len(), 2);
    assert_eq!(look(&mut spent), whole);
    std::fs::write(&path, jar(&[("libother.so", b"another")])).unwrap();
    assert_eq!(look(&mut spent), [("libother.so".to_owned(), 7)]);
}

#[test]
fn a_mod_with_a_build_of_ours_is_not_for_computers_only() {
    let ours = library("1", "libzstd.so", &[("libzstd-1.6.so", 3)]);
    let mut later = library("1", "libphysx.so", &[("libphysx.so", 4)]);
    later.since = Some("999.0.0".to_owned());
    let list = [ours, later];
    let carries = |name: &str, size| vec![("liblz4.so".to_owned(), 1), (name.to_owned(), size)];
    assert!(runs_with_ours(&list, &carries("libzstd-1.6.so", 3)));
    assert!(!runs_with_ours(&list, &carries("libzstd-1.6.so", 4)));
    assert!(!runs_with_ours(&list, &carries("libz.so", 3)));
    // This launcher has to be updated first: the mod still does not start here.
    assert!(!runs_with_ours(&list, &carries("libphysx.so", 4)));
    assert!(!runs_with_ours(&list, &[]));
}

#[tokio::test]
async fn a_kept_library_is_swapped_and_a_missing_one_named() {
    use sha2::Digest as _;
    let dir = tempfile::tempdir().unwrap();
    let root = DataRoot::new(dir.path().join("data")).unwrap();
    let mut kept = library("1", "libzstd.so", &[("libzstd-1.6.so", 3), ("libz.so", 5)]);
    kept.file.sha256 = hex::encode(sha2::Sha256::digest(b"ours"));
    let home = phone_natives::patch_dir(&root, &kept.patch());
    std::fs::create_dir_all(&home).unwrap();
    std::fs::write(home.join("libzstd.so"), b"ours").unwrap();
    kept.properties = BTreeMap::from([
        ("dh_sqlite.lib.file".to_owned(), Place::File),
        ("dh_sqlite.lib.name".to_owned(), Place::Name),
        ("dh_sqlite.lib.path".to_owned(), Place::Folder),
    ]);
    let mut gone = library("1", "libsqlite.so", &[("libsqlite.so", 4)]);
    gone.properties = BTreeMap::from([("org.sqlite.lib.path".to_owned(), Place::Folder)]);
    let Ready {
        swaps,
        options,
        missing,
    } = have(&root, None, &[kept.clone(), gone], &[], &CancelToken::new()).await;
    assert_eq!(missing, ["libsqlite.so"]);
    assert_eq!(
        swaps.iter().map(|s| s.size).collect::<Vec<_>>(),
        [3, 5],
        "a line for each file of a mod"
    );
    assert!(swaps.iter().all(|s| s.path == home.join("libzstd.so")));
    // A mod is shown only a build that is there.
    assert_eq!(
        options,
        [
            format!("-Ddh_sqlite.lib.file={}", home.join("libzstd.so").display()),
            "-Ddh_sqlite.lib.name=libzstd.so".to_owned(),
            format!("-Ddh_sqlite.lib.path={}", home.display()),
        ]
    );
    assert!(Sha256::parse(&swaps[0].sha256).is_ok());
    // Another file in its place is not ours.
    std::fs::write(home.join("libzstd.so"), b"evil").unwrap();
    let ready = have(&root, None, &[kept], &[], &CancelToken::new()).await;
    assert!(ready.swaps.is_empty() && ready.options.is_empty());
    assert_eq!(ready.missing, ["libzstd.so"]);
}

#[test]
fn a_library_waits_for_the_launcher_its_mod_needs() {
    let mut one = library("1", "liba.so", &[("a.so", 1)]);
    assert!(!one.needs_newer("1.2.10"));
    one.since = Some("1.2.11".to_owned());
    assert!(one.needs_newer("1.2.10"));
    assert!(!one.needs_newer("1.2.11-beta"));
    assert!(!one.needs_newer("1.3.0"));
    assert!(one.needs_newer("junk"));
}
