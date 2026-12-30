use super::*;
use serde_json::json;

fn sum(bytes: &[u8]) -> String {
    hex::encode(Sha256Hasher::digest(bytes))
}

fn file(name: &str, bytes: &[u8]) -> NativeFile {
    NativeFile {
        name: name.to_owned(),
        sha256: sum(bytes),
        size: bytes.len() as u64,
    }
}

fn patch(id: &str, games: &[&str], below: Option<&str>, files: Vec<NativeFile>) -> Patch {
    Patch {
        id: id.to_owned(),
        games: games.iter().map(|g| (*g).to_owned()).collect(),
        below: below.map(str::to_owned),
        files,
    }
}

#[test]
fn the_built_in_list_reads() {
    assert!(parse(LIST).is_some());
}

#[test]
fn only_library_names_ids_and_bounds_are_taken() {
    for name in [
        "libjnidispatch.so",
        "libshaderc.so",
        "libc++_shared.so",
        "libsdl3.so",
    ] {
        assert!(name_ok(name), "{name}");
    }
    for name in [
        "",
        "lib.so",
        "jnidispatch.so",
        "libjnidispatch.so.1",
        "libjnidispatch",
        "../libx.so",
        "lib/x.so",
        "libX.so",
        "lib..so",
        "lib..x.so",
        "libx\u{0}.so",
        &format!("lib{}.so", "a".repeat(62)),
    ] {
        assert!(!name_ok(name), "{name:?}");
    }
    for id in ["26.4-1", "a", "jna-5.19.1"] {
        assert!(id_ok(id), "{id}");
    }
    for id in ["", "-a", ".a", "A", "a/b", "a..b", "a b", &"a".repeat(33)] {
        assert!(!id_ok(id), "{id:?}");
    }
    let good = patch(
        "26.4-1",
        &["26.4"],
        Some("1.1.1"),
        vec![file("libjnidispatch.so", b"x")],
    );
    assert!(patch_ok(&good));
    let mut bad = good.clone();
    bad.below = Some("1.1".into());
    assert!(!patch_ok(&bad));
    bad.below = Some("1.1.1-beta".into());
    assert!(!patch_ok(&bad));
    bad = good.clone();
    bad.games = vec!["26.4/..".into()];
    assert!(!patch_ok(&bad));
    bad = good.clone();
    bad.files.push(file("libjnidispatch.so", b"y"));
    assert!(!patch_ok(&bad), "a name twice");
    bad = good.clone();
    bad.files.clear();
    assert!(!patch_ok(&bad));
    bad = good.clone();
    bad.files[0].sha256 = "0".repeat(64);
    assert!(!patch_ok(&bad));
    bad = good.clone();
    bad.files[0].size = MAX_FILE_BYTES + 1;
    assert!(!patch_ok(&bad));
    bad = good.clone();
    bad.files = (0..=MAX_FILES)
        .map(|n| file(&format!("lib{n}.so"), b"x"))
        .collect();
    assert!(!patch_ok(&bad));
}

#[test]
fn the_list_is_read_strictly_and_its_bad_patches_left_out() {
    let one = json!({ "id": "26.4-1", "games": ["26.4"], "below": "1.1.1",
        "files": [{ "name": "libjnidispatch.so", "sha256": sum(b"x"), "size": 1 }] });
    let body = json!({ "about": "x", "patches": [
        one,
        { "id": "bad id", "files": [{ "name": "libx.so", "sha256": sum(b"x"), "size": 1 }] },
    ]});
    let list = parse(&body.to_string()).unwrap();
    assert_eq!(list.len(), 1);
    assert_eq!(list[0].id, "26.4-1");
    // A field the launcher does not know refuses the whole list.
    let unknown = json!({ "patches": [], "run": "calc" });
    assert!(parse(&unknown.to_string()).is_none());
    let extra = json!({ "patches": [{ "id": "a", "files": [], "url": "https://x" }] });
    assert_eq!(parse(&extra.to_string()), None);
    let many: Vec<_> = (0..=MAX_PATCHES)
        .map(|n| json!({ "id": format!("p{n}"), "files": [{ "name": "libx.so", "sha256": sum(b"x"), "size": 1 }] }))
        .collect();
    assert!(parse(&json!({ "patches": many }).to_string()).is_none());
    assert!(parse("[]").is_none());
}

#[test]
fn a_game_takes_the_first_patch_for_it_while_the_launcher_lacks_the_fix() {
    let jna = patch(
        "26.4-1",
        &["26.4", "26.4.1-rc-1"],
        Some("1.1.1"),
        vec![file("libjnidispatch.so", b"x")],
    );
    let every = patch("all-1", &[], None, vec![file("libfoo.so", b"y")]);
    let list = vec![jna.clone(), every.clone()];
    assert_eq!(for_game(&list, "26.4", None, "1.1.0"), Some(&jna));
    assert_eq!(for_game(&list, "26.4.1-rc-1", None, "1.0.9"), Some(&jna));
    // The APK of 1.1.1 carries the fix, a test build of it too.
    assert_eq!(for_game(&list, "26.4", None, "1.1.1"), Some(&every));
    assert_eq!(for_game(&list, "26.4", None, "1.1.1-beta"), Some(&every));
    assert_eq!(for_game(&list, "1.21.4", None, "1.1.0"), Some(&every));
    assert_eq!(for_game(&[jna], "1.21.4", None, "1.1.0"), None);
    assert_eq!(for_game(&list, "26.4", None, "junk"), None);
}

#[test]
fn a_patch_can_be_for_one_loader_of_a_game() {
    use crate::loader::LoaderKind::{Cleanroom, Forge};
    let list = parse(LIST).unwrap();
    let id = |game, loader| for_game(&list, game, loader, "1.2.10").map(|p| p.id.as_str());
    // Cleanroom's JNA is as new as the APK's; Forge 1.12.2 has the game's own.
    assert_eq!(id("1.12.2", Some(Forge)), Some("mods-5"));
    assert_eq!(id("1.12.2", Some(Cleanroom)), None);
    assert_eq!(id("1.12.2", None), None);
    assert_eq!(id("1.16.5", Some(Forge)), Some("mods-5"));
    assert_eq!(id("1.20.4", None), Some("mods-6"));
    assert_eq!(id("1.20.5", None), None);
}

#[test]
fn a_patch_is_kept_apart_from_another_of_other_files() {
    let a = patch("26.4-1", &[], None, vec![file("libjnidispatch.so", b"x")]);
    let mut b = a.clone();
    b.files[0] = file("libjnidispatch.so", b"y");
    assert_ne!(key(&a), key(&b));
    assert!(Sha256::parse(&key(&a)).is_ok());
    let mut c = a.clone();
    c.games = vec!["26.4".into()];
    assert_eq!(key(&a), key(&c), "what it is for is not what it holds");
}

#[test]
fn the_folder_must_hold_the_patch_exactly() {
    let dir = tempfile::tempdir().unwrap();
    let p = patch(
        "26.4-1",
        &[],
        None,
        vec![
            file("libjnidispatch.so", b"x"),
            file("libshaderc.so", b"yy"),
        ],
    );
    std::fs::write(dir.path().join("libjnidispatch.so"), b"x").unwrap();
    assert!(!verified(dir.path(), &p), "a file missing");
    std::fs::write(dir.path().join("libshaderc.so"), b"yy").unwrap();
    assert!(verified(dir.path(), &p));
    std::fs::write(dir.path().join("libshaderc.so"), b"zz").unwrap();
    assert!(!verified(dir.path(), &p), "a file changed");
    std::fs::write(dir.path().join("libshaderc.so"), b"yy").unwrap();
    std::fs::write(dir.path().join("libother.so"), b"o").unwrap();
    assert!(!verified(dir.path(), &p), "a file more");
    std::fs::remove_file(dir.path().join("libother.so")).unwrap();
    #[cfg(unix)]
    {
        let elsewhere = tempfile::tempdir().unwrap();
        std::fs::write(elsewhere.path().join("libshaderc.so"), b"yy").unwrap();
        std::fs::remove_file(dir.path().join("libshaderc.so")).unwrap();
        std::os::unix::fs::symlink(
            elsewhere.path().join("libshaderc.so"),
            dir.path().join("libshaderc.so"),
        )
        .unwrap();
        assert!(!verified(dir.path(), &p), "a link");
    }
    assert!(!verified(&dir.path().join("none"), &p));
}

#[test]
fn only_the_update_servers_patch_folder_is_a_source() {
    let p = patch("26.4-1", &[], None, vec![file("libjnidispatch.so", b"x")]);
    let url = url_of(&p, &p.files[0]);
    assert_eq!(
        url,
        "https://upd.lapi.sh/phone-natives/26.4-1/libjnidispatch.so"
    );
    assert!(SourcePolicy::PhoneNatives.check(&url).is_ok());
    for other in [
        "https://upd.lapi.sh/phone-mesa/26.3.0-1/mesa-android-arm64.tar.gz",
        "http://upd.lapi.sh/phone-natives/26.4-1/libjnidispatch.so",
        "https://example.com/phone-natives/26.4-1/libjnidispatch.so",
    ] {
        assert!(SourcePolicy::PhoneNatives.check(other).is_err(), "{other}");
    }
    assert!(!SourcePolicy::PhoneNatives.mirrored());
}

#[test]
fn a_folder_in_use_outlives_the_list_that_named_it() {
    let dir = tempfile::tempdir().unwrap();
    for name in ["listed", "in-use", "old"] {
        std::fs::create_dir_all(dir.path().join(name)).unwrap();
        std::fs::write(dir.path().join(name).join("liba.so"), b"x").unwrap();
    }
    tidy(dir.path(), &["listed".to_owned(), "in-use".to_owned()]);
    assert!(dir.path().join("listed").join("liba.so").exists());
    assert!(dir.path().join("in-use").join("liba.so").exists());
    assert!(!dir.path().join("old").exists());
}
