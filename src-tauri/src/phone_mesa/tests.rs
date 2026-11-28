use std::fs;
use std::path::Path;

use super::*;

fn sum(bytes: &[u8]) -> String {
    hex::encode(Sha256Hasher::digest(bytes))
}

fn contents() -> Vec<(&'static str, Vec<u8>)> {
    FILES
        .iter()
        .map(|name| (*name, format!("bytes of {name}").into_bytes()))
        .collect()
}

fn build_of(files: &[(&'static str, Vec<u8>)], archive: &[u8]) -> Build {
    Build {
        arch: "aarch64".to_owned(),
        release: "26.3.0-1".to_owned(),
        url: format!("{BASE}26.3.0-1/{ARCHIVE}"),
        sha256: sum(archive),
        size: archive.len() as u64,
        files: files
            .iter()
            .map(|(path, bytes)| FileSum {
                path: (*path).to_owned(),
                sha256: sum(bytes),
                size: bytes.len() as u64,
            })
            .collect(),
    }
}

enum Extra<'a> {
    None,
    Link(&'a str, &'a str),
    File(&'a str, &'a [u8]),
}

/// A .tar.gz as the workflow packs it: `./`, `./lib/` and `./<file>`.
fn archive(files: &[(&str, Vec<u8>)], extra: Extra<'_>) -> Vec<u8> {
    let gz = flate2::write::GzEncoder::new(Vec::new(), flate2::Compression::fast());
    let mut tar = tar::Builder::new(gz);
    for dir in ["./", "./lib/"] {
        let mut header = tar::Header::new_gnu();
        header.set_entry_type(tar::EntryType::Directory);
        header.set_size(0);
        header.set_mode(0o755);
        header.set_cksum();
        tar.append_data(&mut header, dir, std::io::empty()).unwrap();
    }
    for (path, bytes) in files {
        let mut header = tar::Header::new_gnu();
        header.set_size(bytes.len() as u64);
        header.set_mode(0o644);
        header.set_cksum();
        tar.append_data(&mut header, format!("./{path}"), &bytes[..])
            .unwrap();
    }
    match extra {
        Extra::None => {}
        Extra::Link(path, target) => {
            let mut header = tar::Header::new_gnu();
            header.set_entry_type(tar::EntryType::Symlink);
            header.set_size(0);
            header.set_cksum();
            tar.append_link(&mut header, path, target).unwrap();
        }
        Extra::File(path, bytes) => {
            // Raw, as a hostile archive would have it: the tar crate refuses `..` and `/`.
            let mut header = tar::Header::new_gnu();
            header.set_size(bytes.len() as u64);
            header.set_mode(0o644);
            header.as_gnu_mut().unwrap().name[..path.len()].copy_from_slice(path.as_bytes());
            header.set_cksum();
            tar.append(&header, bytes).unwrap();
        }
    }
    tar.into_inner().unwrap().finish().unwrap()
}

fn list_text(builds: &[&Build]) -> String {
    let builds: Vec<Value> = builds
        .iter()
        .map(|b| {
            serde_json::json!({
                "arch": b.arch, "release": b.release, "url": b.url, "sha256": b.sha256,
                "size": b.size,
                "files": b.files.iter().map(|f| serde_json::json!({
                    "path": f.path, "sha256": f.sha256, "size": f.size,
                })).collect::<Vec<_>>(),
            })
        })
        .collect();
    serde_json::json!({"about": "test", "families": ["adreno-7xx"], "off": [], "builds": builds})
        .to_string()
}

fn phone(gpu: &'static str) -> crate::phone_pace::Phone<'static> {
    crate::phone_pace::Phone {
        model: Some("HONOR ELI-NX9"),
        gpu,
        android: 35,
    }
}

#[test]
fn the_built_in_list_is_right_and_offers_zink_on_adreno_7xx_only() {
    let list = parse(LIST).unwrap();
    assert_eq!(list.families, vec!["adreno-7xx"]);
    if let Some(build) = &list.build {
        assert!(build_ok(build));
    }
    let with = List {
        build: Some(build_of(&contents(), b"a")),
        ..list
    };
    assert!(offered(&with, 21, phone("adreno-7xx")).is_ok());
    assert!(offered(&with, 8, phone("adreno-7xx")).is_ok());
    assert_eq!(
        offered(&with, 25, phone("adreno-7xx")),
        Err(Refusal::Version)
    );
    assert_eq!(offered(&with, 21, phone("mali-5th")), Err(Refusal::Phone));
    assert_eq!(offered(&with, 21, phone("unknown")), Err(Refusal::Phone));
    let none = List {
        build: None,
        ..with.clone()
    };
    assert_eq!(
        offered(&none, 21, phone("adreno-7xx")),
        Err(Refusal::NoBuild)
    );
    let off = List {
        off: vec![serde_json::json!({"models": ["honor eli-nx9"]})],
        ..with
    };
    assert_eq!(offered(&off, 21, phone("adreno-7xx")), Err(Refusal::Phone));
}

#[test]
fn the_choice_shows_only_where_a_game_would_get_zink() {
    let list = List {
        build: Some(build_of(&contents(), b"a")),
        ..parse(LIST).unwrap()
    };
    assert!(shown_on(&list, Some(21), Some(phone("adreno-7xx"))));
    // Not before the game's Java is known, nor before the phone answered.
    assert!(!shown_on(&list, None, Some(phone("adreno-7xx"))));
    assert!(!shown_on(&list, Some(21), None));
    assert!(!shown_on(&list, Some(25), Some(phone("adreno-7xx"))));
    assert!(!shown_on(&list, Some(17), Some(phone("mali-valhall"))));
    let none = List {
        build: None,
        ..list
    };
    assert!(!shown_on(&none, Some(21), Some(phone("adreno-7xx"))));
    // A computer never asks the phone, so it never shows.
    assert!(!shown(Some(21)));
}

#[test]
fn a_build_is_taken_only_with_its_one_address_and_every_file() {
    let files = contents();
    let good = build_of(&files, b"archive");
    assert!(build_ok(&good));
    let list = parse(&list_text(&[&good])).unwrap();
    assert_eq!(list.build.as_ref(), Some(&good));

    let mut bad = Vec::new();
    for change in 0..12 {
        let mut b = good.clone();
        match change {
            0 => b.arch = "x86_64".to_owned(),
            1 => b.release = "26.3.0".to_owned(),
            2 => b.release = "../26.3.0-1".to_owned(),
            3 => b.url = format!("https://example.com/phone-mesa/26.3.0-1/{ARCHIVE}"),
            4 => b.url = format!("{BASE}26.3.0-2/{ARCHIVE}"),
            5 => b.sha256 = "0".repeat(64),
            6 => b.size = MAX_ARCHIVE_BYTES + 1,
            7 => {
                b.files.pop();
            }
            8 => b.files[2].path = "lib/libother.so".to_owned(),
            9 => b.files[2].path = "../lib/libEGL_mesa.so".to_owned(),
            10 => b.files[3].size = MAX_FILE_BYTES + 1,
            _ => b.files[1] = b.files[0].clone(),
        }
        bad.push(b);
    }
    for b in &bad {
        assert!(!build_ok(b), "{b:?}");
        assert_eq!(parse(&list_text(&[b])).unwrap().build, None);
    }
    // The first right build is taken.
    assert_eq!(
        parse(&list_text(&[&bad[0], &good])).unwrap().build,
        Some(good)
    );
}

#[test]
fn a_list_that_is_not_right_is_none() {
    for text in [
        "",
        "[]",
        "{}",
        r#"{"families": [], "builds": [], "extra": 1}"#,
        r#"{"families": "adreno-7xx", "builds": []}"#,
        r#"{"families": [], "builds": [], "about": 3}"#,
    ] {
        assert_eq!(parse(text), None, "{text}");
    }
    let list =
        parse(r#"{"families": ["adreno-7xx", "nothing", "other", "unknown"], "builds": []}"#)
            .unwrap();
    assert_eq!(list.families, vec!["adreno-7xx"]);
    let many = format!(
        r#"{{"families": [{}], "builds": []}}"#,
        vec!["\"adreno-7xx\""; 17].join(",")
    );
    assert_eq!(parse(&many), None);
}

#[test]
fn release_words() {
    assert!(release_ok("26.3.0-1"));
    assert!(release_ok("1.2.3-456789"));
    for bad in [
        "",
        "26.3.0",
        "26.3-1",
        "26.3.0-",
        "26.3.0-1a",
        "26.3.0.1-1",
        "a.b.c-1",
        "1234567.0.0-1",
    ] {
        assert!(!release_ok(bad), "{bad}");
    }
}

fn unpacked(
    temp: &Path,
    files: &[(&'static str, Vec<u8>)],
    extra: Extra<'_>,
) -> (Result<(), &'static str>, std::path::PathBuf, Build) {
    let bytes = archive(files, extra);
    let build = build_of(&contents(), &bytes);
    let path = temp.join("a.tar.gz");
    fs::write(&path, &bytes).unwrap();
    let dest = temp.join("tree");
    let _ = fs::remove_dir_all(&dest);
    (unpack(&path, &dest, &build), dest, build)
}

#[test]
fn a_right_archive_unpacks_and_is_verified_until_a_file_changes() {
    let temp = tempfile::tempdir().unwrap();
    let (result, dest, build) = unpacked(temp.path(), &contents(), Extra::None);
    result.unwrap();
    assert!(verified(&dest, &build));
    assert_eq!(
        fs::read(dest.join("lib/libEGL_mesa.so")).unwrap(),
        b"bytes of lib/libEGL_mesa.so"
    );

    // A changed byte, a file more, a file less or a link: not the build any more.
    fs::write(
        dest.join("lib/libhardware.so"),
        b"bytes of lib/libhardware.sX",
    )
    .unwrap();
    assert!(!verified(&dest, &build));
    fs::write(
        dest.join("lib/libhardware.so"),
        b"bytes of lib/libhardware.so",
    )
    .unwrap();
    assert!(verified(&dest, &build));
    fs::write(dest.join("lib/libextra.so"), b"x").unwrap();
    assert!(!verified(&dest, &build));
    fs::remove_file(dest.join("lib/libextra.so")).unwrap();
    fs::write(dest.join("extra"), b"x").unwrap();
    assert!(!verified(&dest, &build));
    fs::remove_file(dest.join("extra")).unwrap();
    assert!(verified(&dest, &build));
    fs::remove_file(dest.join("VERSION")).unwrap();
    assert!(!verified(&dest, &build));
    #[cfg(unix)]
    {
        fs::write(temp.path().join("version"), b"bytes of VERSION").unwrap();
        std::os::unix::fs::symlink(temp.path().join("version"), dest.join("VERSION")).unwrap();
        assert!(!verified(&dest, &build));
    }
}

#[test]
fn an_archive_with_anything_else_is_refused() {
    let temp = tempfile::tempdir().unwrap();
    let files = contents();
    // A file of another name, outside, or a link.
    for extra in [
        Extra::File("./lib/libother.so", b"x"),
        Extra::File("../escape", b"x"),
        Extra::File("/etc/x", b"x"),
        Extra::Link("./lib/link.so", "/system/lib64/libc.so"),
    ] {
        let (result, _, _) = unpacked(temp.path(), &files, extra);
        assert!(result.is_err());
    }
    // A listed name twice.
    let (result, _, _) = unpacked(
        temp.path(),
        &files,
        Extra::File("./VERSION", b"bytes of VERSION"),
    );
    assert!(result.is_err());
    // A file missing.
    let (result, _, _) = unpacked(temp.path(), &files[1..], Extra::None);
    assert_eq!(result, Err("a missing file"));
    // Other bytes than the list's.
    let mut changed = files.clone();
    changed[3].1 = b"other bytes of lib/libc++_shared.so".to_vec();
    let (result, _, _) = unpacked(temp.path(), &changed, Extra::None);
    assert!(result.is_err());
    let mut same_size = files.clone();
    let last = same_size[6].1.len() - 1;
    same_size[6].1[last] ^= 1;
    let (result, _, _) = unpacked(temp.path(), &same_size, Extra::None);
    assert_eq!(result, Err("a sum"));
    // Not an archive at all.
    let path = temp.path().join("junk.tar.gz");
    fs::write(&path, b"junk").unwrap();
    let build = build_of(&files, b"junk");
    assert!(unpack(&path, &temp.path().join("junk"), &build).is_err());
}

#[test]
fn the_refused_environment_holds_every_name_the_security_review_named() {
    for name in [
        "ZINK_ICD_PATH",
        "VK_ICD_FILENAMES",
        "VK_DRIVER_FILES",
        "VK_ADD_DRIVER_FILES",
        "VK_LAYER_PATH",
        "VK_INSTANCE_LAYERS",
        "LD_PRELOAD",
        "LD_LIBRARY_PATH",
    ] {
        assert!(REFUSED_ENV.contains(&name), "{name}");
    }
}

// The game's own sources live only in the development repository (publish/allow.txt
// leaves android/ out of the public one), as the services do: cfg `dev_tree`.
#[cfg(dev_tree)]
#[test]
fn the_game_host_removes_every_refused_name() {
    // The game host removes them all (android/game/host/gamehost.c).
    let host = include_str!("../../../android/game/host/gamehost.c");
    for name in REFUSED_ENV {
        assert!(host.contains(&format!("\"{name}\"")), "{name}");
    }
}

#[cfg(dev_tree)]
#[test]
fn the_window_stand_in_says_the_context_line_and_loads_mesa_from_its_folder() {
    let glfw = include_str!("../../../android/game/glfw/glfw.c");
    assert!(glfw.contains(&format!("\"{CONTEXT_LINE}%d.%d %s\\n\"")));
    assert!(glfw.contains("getenv(\"LAUNCHER_MESA\")"));
    for file in FILES.iter().filter_map(|f| f.strip_prefix("lib/")) {
        assert!(glfw.contains(&format!("\"{file}\"")), "{file}");
    }
}

#[test]
fn only_the_update_servers_mesa_path_is_reached() {
    let policy = SourcePolicy::PhoneMesa;
    assert!(policy.check(&format!("{BASE}26.3.0-1/{ARCHIVE}")).is_ok());
    for bad in [
        "https://upd.lapi.sh/phone-java/8u492-2/jre-8-android-arm64.tar.gz",
        "http://upd.lapi.sh/phone-mesa/26.3.0-1/mesa-android-arm64.tar.gz",
        "https://example.com/phone-mesa/26.3.0-1/mesa-android-arm64.tar.gz",
        "https://upd.lapi.sh:8443/phone-mesa/26.3.0-1/mesa-android-arm64.tar.gz",
    ] {
        assert!(policy.check(bad).is_err(), "{bad}");
    }
    assert!(!policy.mirrored());
}
