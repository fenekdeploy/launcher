use std::fs;
use std::io::Write;

use super::*;

fn world() -> tempfile::TempDir {
    let dir = tempfile::tempdir().unwrap();
    fs::create_dir(dir.path().join(ON)).unwrap();
    dir
}

fn folder_pack(dir: &Path, name: &str, meta: &str) {
    let pack = dir.join(name);
    fs::create_dir_all(&pack).unwrap();
    fs::write(pack.join("pack.mcmeta"), meta).unwrap();
}

fn zip_pack(dir: &Path, file: &str, meta: &str) {
    let mut zip = zip::ZipWriter::new(fs::File::create(dir.join(file)).unwrap());
    zip.start_file("pack.mcmeta", zip::write::SimpleFileOptions::default())
        .unwrap();
    zip.write_all(meta.as_bytes()).unwrap();
    zip.finish().unwrap();
}

const META: &str = r#"{"pack":{"pack_format":48,"description":"Your things wait in a grave."}}"#;

#[test]
fn lists_folders_and_zips_on_and_off_by_name() {
    let w = world();
    folder_pack(&w.path().join(ON), "afk_display", META);
    zip_pack(&w.path().join(ON), "Terralith.zip", META);
    fs::create_dir(w.path().join(OFF)).unwrap();
    zip_pack(&w.path().join(OFF), "graves.zip", META);
    // Not packs: a stray file, a folder without pack.mcmeta, a dot file.
    fs::write(w.path().join(ON).join("notes.txt"), "x").unwrap();
    fs::create_dir(w.path().join(ON).join("empty")).unwrap();
    zip_pack(&w.path().join(ON), ".hidden.zip", META);
    let packs = list(w.path()).unwrap();
    let names: Vec<(&str, bool, bool)> = packs
        .iter()
        .map(|p| (p.name.as_str(), p.on, p.folder))
        .collect();
    assert_eq!(
        names,
        [
            ("afk_display", true, true),
            ("graves", false, false),
            ("Terralith", true, false)
        ]
    );
    assert_eq!(
        packs[1].description.as_deref(),
        Some("Your things wait in a grave.")
    );
}

#[test]
fn a_world_without_packs_has_none() {
    let dir = tempfile::tempdir().unwrap();
    assert!(list(dir.path()).unwrap().is_empty());
}

#[test]
fn descriptions_are_text_without_codes_or_hidden_marks() {
    let d = |s: &str| description(s.as_bytes());
    assert_eq!(
        d(r#"{"pack":{"description":"§aGreen §lbold"}}"#).as_deref(),
        Some("Green bold")
    );
    assert_eq!(
        d(r#"{"pack":{"description":[{"text":"New "},{"text":"biomes","extra":[" too"]}]}}"#)
            .as_deref(),
        Some("New biomes too")
    );
    assert_eq!(
        d("{\"pack\":{\"description\":\"a\u{202E}b\\u0007c\"}}").as_deref(),
        Some("a b c")
    );
    assert_eq!(d(r#"{"pack":{"description":123}}"#), None);
    assert_eq!(d("not json"), None);
    assert_eq!(
        d(&format!(
            r#"{{"pack":{{"description":"{}"}}}}"#,
            "x".repeat(10_000)
        ))
        .unwrap()
        .len(),
        160
    );
    // Deep nesting stops, without a crash.
    let deep = format!(
        r#"{{"pack":{{"description":{}"x"{}}}}}"#,
        "[".repeat(100),
        "]".repeat(100)
    );
    assert_eq!(d(&deep), None);
}

#[test]
fn off_and_on_again_moves_the_pack() {
    let w = world();
    zip_pack(&w.path().join(ON), "graves.zip", META);
    set(w.path(), "graves.zip", false).unwrap();
    assert!(!w.path().join(ON).join("graves.zip").exists());
    assert!(w.path().join(OFF).join("graves.zip").is_file());
    assert!(!list(w.path()).unwrap()[0].on);
    set(w.path(), "graves.zip", true).unwrap();
    assert!(w.path().join(ON).join("graves.zip").is_file());
    assert!(list(w.path()).unwrap()[0].on);
}

#[test]
fn junk_names_and_missing_packs_are_refused_with_nothing_moved() {
    let w = world();
    zip_pack(&w.path().join(ON), "graves.zip", META);
    fs::write(w.path().join("level.dat"), "keep").unwrap();
    for junk in [
        "",
        ".",
        "..",
        "../level.dat",
        "..\\level.dat",
        "a/b.zip",
        "/etc/passwd",
        "C:\\x.zip",
        "graves.zip ",
        "gra\u{202E}ves.zip",
        "x\0.zip",
        ".graves.zip",
        "nope.zip",
        &"a".repeat(200),
    ] {
        assert!(set(w.path(), junk, false).is_err(), "{junk:?}");
    }
    // On again when already on: there is nothing off to bring back.
    assert!(set(w.path(), "graves.zip", true).is_err());
    assert!(w.path().join(ON).join("graves.zip").is_file());
    assert_eq!(
        fs::read_to_string(w.path().join("level.dat")).unwrap(),
        "keep"
    );
}

#[test]
fn a_pack_of_the_same_name_on_the_other_side_stays() {
    let w = world();
    zip_pack(&w.path().join(ON), "graves.zip", META);
    fs::create_dir(w.path().join(OFF)).unwrap();
    zip_pack(
        &w.path().join(OFF),
        "graves.zip",
        r#"{"pack":{"description":"old"}}"#,
    );
    assert!(set(w.path(), "graves.zip", false).is_err());
    let packs = list(w.path()).unwrap();
    assert_eq!(packs.len(), 1);
    assert!(packs[0].on);
}

#[cfg(unix)]
#[test]
fn links_are_not_packs() {
    let w = world();
    let outside = tempfile::tempdir().unwrap();
    zip_pack(outside.path(), "far.zip", META);
    std::os::unix::fs::symlink(
        outside.path().join("far.zip"),
        w.path().join(ON).join("far.zip"),
    )
    .unwrap();
    assert!(list(w.path()).unwrap().is_empty());
    assert!(set(w.path(), "far.zip", false).is_err());
    assert!(outside.path().join("far.zip").is_file());
    // A link in place of the off folder is not followed either.
    zip_pack(&w.path().join(ON), "graves.zip", META);
    std::os::unix::fs::symlink(outside.path(), w.path().join(OFF)).unwrap();
    assert!(set(w.path(), "graves.zip", false).is_err());
    assert!(w.path().join(ON).join("graves.zip").is_file());
}

#[test]
fn a_huge_meta_in_a_zip_is_not_read() {
    let w = world();
    let big = format!(
        r#"{{"pack":{{"description":"{}"}}}}"#,
        "x".repeat(100 * 1024)
    );
    zip_pack(&w.path().join(ON), "big.zip", &big);
    let packs = list(w.path()).unwrap();
    assert_eq!(packs[0].description, None);
}

#[cfg(unix)]
#[test]
fn a_meta_left_as_a_link_or_a_pipe_is_not_read() {
    let w = world();
    let outside = tempfile::tempdir().unwrap();
    fs::write(outside.path().join("pack.mcmeta"), META).unwrap();
    let linked = w.path().join(ON).join("linked");
    fs::create_dir(&linked).unwrap();
    std::os::unix::fs::symlink(
        outside.path().join("pack.mcmeta"),
        linked.join("pack.mcmeta"),
    )
    .unwrap();
    let piped = w.path().join(ON).join("piped");
    fs::create_dir(&piped).unwrap();
    rustix::fs::mkfifoat(
        rustix::fs::CWD,
        piped.join("pack.mcmeta"),
        rustix::fs::Mode::from_raw_mode(0o600),
    )
    .unwrap();
    rustix::fs::mkfifoat(
        rustix::fs::CWD,
        w.path().join(ON).join("pipe.zip"),
        rustix::fs::Mode::from_raw_mode(0o600),
    )
    .unwrap();
    // Listed at once, and nothing of the outside file shows.
    let packs = list(w.path()).unwrap();
    assert!(packs.iter().all(|p| p.description.is_none()));
    assert!(packs.iter().all(|p| p.file != "pipe.zip"));
}
