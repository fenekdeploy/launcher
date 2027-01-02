use super::*;
use crate::storage::document::SCHEMA_VERSION;
use crate::storage::models::{InstallationHealth, Resolution};
use crate::storage::paths::InstanceId;
use std::io::Write;

fn instance() -> InstanceFile {
    InstanceFile {
        schema_version: SCHEMA_VERSION,
        id: InstanceId::generate(),
        display_name: "Survival".into(),
        version_id: "26.3".into(),
        manifest_sha1: None,
        created_at: Utc::now(),
        last_played_at: None,
        played_seconds: 0,
        max_heap_mib: 4096,
        memory_auto: false,
        resolution: Resolution::default(),
        health: InstallationHealth::NotInstalled,
        last_result: None,
        java: None,
        loader: None,
        jar_mods: Vec::new(),
        liteloader: None,
        notes: String::new(),
        java_provider: None,
        custom_java: None,
        java_major: Some(25),
        smooth: None,
        smooth_declined: false,
        gamepad: None,
        rtx: None,
        frames: None,
        frames_resolution: None,
        zink: false,
        phone_renderer: Default::default(),
        retina_off: false,
        guard: false,
        guarded: None,
        skins_eased: None,
        graphics: Default::default(),
        compat: Default::default(),
        sandbox: Default::default(),
        jvm_arguments: String::new(),
        profile: None,
        game_arguments: String::new(),
        fullscreen: false,
        launcher_skins: true,
        own_game_settings: false,
        world_room: None,
        server_build: None,
        icon: None,
        group: String::new(),
        labels: Vec::new(),
        shared: None,
        open_console: false,
        phone_resolution: Default::default(),
    }
}

/// A Fabric mod jar with one class in `package`.
fn fabric_jar(path: &Path, id: &str, version: &str, package: &str) {
    let mut zip = zip::ZipWriter::new(std::fs::File::create(path).unwrap());
    let options = zip::write::SimpleFileOptions::default();
    zip.start_file("fabric.mod.json", options).unwrap();
    write!(
        zip,
        r#"{{"schemaVersion":1,"id":"{id}","version":"{version}"}}"#
    )
    .unwrap();
    zip.start_file(
        format!("{}/Thing.class", package.replace('.', "/")),
        options,
    )
    .unwrap();
    zip.write_all(b"\xca\xfe\xba\xbe").unwrap();
    zip.finish().unwrap();
}

fn take_now(game: &Path, instance: &InstanceFile, previous: Option<&Fingerprint>) -> Fingerprint {
    take(
        &Setup {
            launcher: "1.0.0",
            instance,
            heap_mib: 4096,
            placed: Vec::new(),
        },
        game,
        previous,
        &crate::mods::content::ContentLock::default(),
    )
}

fn game_folder() -> (tempfile::TempDir, PathBuf) {
    let dir = tempfile::tempdir().unwrap();
    let game = dir.path().join("game");
    for folder in ["mods", "config/create", "resourcepacks", "shaderpacks"] {
        std::fs::create_dir_all(game.join(folder)).unwrap();
    }
    (dir, game)
}

#[test]
fn a_start_records_mods_packs_and_configs_but_no_private_files() {
    let (_dir, game) = game_folder();
    fabric_jar(
        &game.join("mods/create.jar"),
        "create",
        "6.0.4",
        "com.simibubi.create.content",
    );
    fabric_jar(
        &game.join("mods/jei.jar.disabled"),
        "jei",
        "19.0",
        "mezz.jei.api",
    );
    std::fs::write(game.join("mods/notes.txt"), "not a mod").unwrap();
    std::fs::write(game.join("config/create/create-common.toml"), "a = 1").unwrap();
    std::fs::write(game.join("config/accounts.json"), "secret").unwrap();
    std::fs::write(game.join("config/Token_store.dat"), "secret").unwrap();
    std::fs::write(game.join("shaderpacks/Complementary.zip"), "pack").unwrap();
    let print = take_now(&game, &instance(), None);
    let ids: Vec<(Option<&str>, bool)> = print
        .mods
        .iter()
        .map(|m| (m.id.as_deref(), m.enabled))
        .collect();
    assert_eq!(ids, [(Some("create"), true), (Some("jei"), false)]);
    assert_eq!(print.mods[0].version.as_deref(), Some("6.0.4"));
    assert_eq!(print.mods[0].packages, ["com.simibubi.create"]);
    assert_eq!(print.mods[1].file.path, "mods/jei.jar", "kept as when on");
    assert!(
        print.mods[0]
            .file
            .sha256
            .as_ref()
            .is_some_and(|s| s.len() == 64)
    );
    let configs: Vec<&str> = print.configs.iter().map(|c| c.path.as_str()).collect();
    assert_eq!(configs, ["config/create/create-common.toml"]);
    assert_eq!(print.packs[0].path, "shaderpacks/Complementary.zip");
    assert_eq!(print.java, Some(25));
}

#[cfg(unix)]
#[test]
fn links_are_not_followed() {
    let (dir, game) = game_folder();
    let outside = dir.path().join("outside");
    std::fs::create_dir_all(&outside).unwrap();
    std::fs::write(outside.join("big.toml"), "x").unwrap();
    fabric_jar(&outside.join("evil.jar"), "evil", "1", "evil.pkg");
    std::os::unix::fs::symlink(&outside, game.join("config/linked")).unwrap();
    std::os::unix::fs::symlink(outside.join("evil.jar"), game.join("mods/evil.jar")).unwrap();
    let print = take_now(&game, &instance(), None);
    assert!(print.configs.is_empty());
    assert!(print.mods.is_empty());
    // Nor a folder the game linked elsewhere as a whole.
    for folder in ["config", "mods", "shaderpacks"] {
        std::fs::remove_dir_all(game.join(folder)).unwrap();
        std::os::unix::fs::symlink(&outside, game.join(folder)).unwrap();
    }
    std::fs::write(outside.join("pack.zip"), "pack").unwrap();
    let print = take_now(&game, &instance(), None);
    assert!(print.configs.is_empty(), "{:?}", print.configs);
    assert!(print.mods.is_empty());
    assert!(print.packs.is_empty());
}

#[test]
fn an_unchanged_file_keeps_its_sum_without_reading_it_again() {
    let (_dir, game) = game_folder();
    let config = game.join("config/create/create-common.toml");
    std::fs::write(&config, "a = 1").unwrap();
    let first = take_now(&game, &instance(), None);
    // The same size and time, other bytes: the old sum stays, so it was not read.
    let time = std::fs::metadata(&config).unwrap().modified().unwrap();
    std::fs::write(&config, "a = 2").unwrap();
    std::fs::File::options()
        .write(true)
        .open(&config)
        .unwrap()
        .set_modified(time)
        .unwrap();
    let second = take_now(&game, &instance(), Some(&first));
    assert_eq!(first.configs, second.configs);
    // Without the earlier record it is read.
    let fresh = take_now(&game, &instance(), None);
    assert_ne!(first.configs[0].sha256, fresh.configs[0].sha256);
}

fn modded(id: &str, version: &str, sha: &str, enabled: bool) -> ModPrint {
    ModPrint {
        file: FilePrint {
            path: format!("mods/{id}-{version}.jar"),
            size: 10,
            modified: 1,
            sha256: Some(sha.repeat(64)),
        },
        enabled,
        id: Some(id.to_owned()),
        version: Some(version.to_owned()),
        title: None,
        project: None,
        catalog_version: None,
        packages: Vec::new(),
    }
}

fn record(mods: Vec<ModPrint>) -> Fingerprint {
    Fingerprint {
        format: FORMAT,
        at: Utc::now(),
        launcher: "1.0.0".into(),
        game: "26.3".into(),
        loader: Some("neoforge 21.1.80".into()),
        liteloader: None,
        java: Some(21),
        own_java: false,
        heap_mib: 6144,
        jvm_args: String::new(),
        game_args: String::new(),
        switches: BTreeMap::new(),
        mods,
        packs: Vec::new(),
        configs: Vec::new(),
    }
}

#[test]
fn nothing_changed_is_an_empty_list() {
    let good = record(vec![modded("create", "6.0.4", "a", true)]);
    let mut now = good.clone();
    now.at = Utc::now();
    let changes = compare(&good, &now);
    assert!(changes.items.is_empty());
    assert_eq!(changes.since, good.at);
}

#[test]
fn changes_come_mods_first_and_the_launcher_last() {
    let good = record(vec![
        modded("create", "6.0.4", "a", true),
        modded("jei", "19.0", "b", true),
        modded("sodium", "0.6.1", "c", true),
        modded("old", "1.0", "d", true),
    ]);
    let mut now = record(vec![
        modded("create", "6.0.4", "e", true),
        modded("jei", "19.0", "b", false),
        modded("sodium", "0.6.3", "f", true),
        modded("alexsmobs", "1.22", "g", true),
    ]);
    now.loader = Some("neoforge 21.1.95".into());
    now.java = Some(25);
    now.heap_mib = 4096;
    now.jvm_args = "-XX:+UseZGC".into();
    now.switches.insert("smooth".into(), "light".into());
    now.configs.push(FilePrint {
        path: "config/create-common.toml".into(),
        size: 1,
        modified: 1,
        sha256: Some("1".repeat(64)),
    });
    now.launcher = "1.1.0".into();
    let kinds: Vec<(ChangeKind, String)> = compare(&good, &now)
        .items
        .into_iter()
        .map(|c| (c.kind, c.name))
        .collect();
    assert_eq!(
        kinds,
        [
            (ChangeKind::ModAdded, "alexsmobs".into()),
            (ChangeKind::ModReplaced, "create".into()),
            (ChangeKind::ModOff, "jei".into()),
            (ChangeKind::ModUpdated, "sodium".into()),
            (ChangeKind::ModRemoved, "old".into()),
            (ChangeKind::Loader, "loader".into()),
            (ChangeKind::Java, "launcher>launcher".into()),
            (ChangeKind::Memory, "memory".into()),
            (ChangeKind::JvmArgs, "jvm".into()),
            (ChangeKind::Switch, "smooth".into()),
            (ChangeKind::ConfigAdded, "config/create-common.toml".into()),
            (ChangeKind::Launcher, "launcher".into()),
        ]
    );
    let updated = compare(&good, &now)
        .items
        .into_iter()
        .find(|c| c.kind == ChangeKind::ModUpdated)
        .unwrap();
    assert_eq!(
        (updated.from.as_deref(), updated.to.as_deref()),
        (Some("0.6.1"), Some("0.6.3"))
    );
    assert_eq!(updated.file.as_deref(), Some("mods/sodium-0.6.3.jar"));
    assert!(updated.back.is_none(), "not from the catalog");
    // The player's options themselves are not in the list.
    let args = compare(&good, &now)
        .items
        .into_iter()
        .find(|c| c.kind == ChangeKind::JvmArgs)
        .unwrap();
    assert!(args.from.is_none() && args.to.is_none());
}

#[test]
fn a_catalog_mod_can_go_back_to_its_last_good_version() {
    let mut old = modded("sodium", "0.6.1", "a", true);
    old.project = Some("AANobbMI".into());
    old.catalog_version = Some("v061".into());
    let mut new = modded("sodium", "0.6.3", "b", true);
    new.project = Some("AANobbMI".into());
    new.catalog_version = Some("v063".into());
    let changes = compare(&record(vec![old]), &record(vec![new]));
    assert_eq!(
        changes.items[0].back,
        Some(CatalogVersion {
            project: "AANobbMI".into(),
            version: "v061".into()
        })
    );
}

#[test]
fn a_long_list_is_cut() {
    let good = record(Vec::new());
    let now = record(
        (0..MAX_CHANGES + 7)
            .map(|n| modded(&format!("m{n}"), "1", "a", true))
            .collect(),
    );
    let changes = compare(&good, &now);
    assert_eq!(changes.items.len(), MAX_CHANGES);
    assert_eq!(changes.more, 7);
}

#[test]
fn a_broken_large_or_foreign_record_is_no_record() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join(START_FILE);
    assert!(read(&path).is_none(), "missing");
    std::fs::write(&path, b"{ not json").unwrap();
    assert!(read(&path).is_none(), "broken");
    let mut other = serde_json::to_value(record(Vec::new())).unwrap();
    other["format"] = serde_json::json!(99);
    std::fs::write(&path, serde_json::to_vec(&other).unwrap()).unwrap();
    assert!(read(&path).is_none(), "another format");
    let big = vec![b' '; (MAX_RECORD_BYTES + 1) as usize];
    std::fs::write(&path, big).unwrap();
    assert!(read(&path).is_none(), "too large");
    std::fs::write(&path, serde_json::to_vec(&record(Vec::new())).unwrap()).unwrap();
    assert!(read(&path).is_some());
}

#[test]
fn names_from_jars_are_plain_text() {
    let (_dir, game) = game_folder();
    let long = "x".repeat(500);
    fabric_jar(
        &game.join("mods/odd.jar"),
        "odd",
        &format!("1.0\u{202e}evil\u{7}{long}"),
        "odd.pkg",
    );
    let print = take_now(&game, &instance(), None);
    let version = print.mods[0].version.clone().unwrap_or_default();
    assert!(
        !version.contains('\u{202e}') && !version.contains('\u{7}'),
        "{version}"
    );
    assert!(version.chars().count() <= MAX_TEXT);
}

#[test]
fn a_good_game_becomes_the_last_good_record_and_a_crash_is_compared_with_it() {
    let dir = tempfile::tempdir().unwrap();
    let root = crate::storage::paths::DataRoot::new(dir.path().to_path_buf()).unwrap();
    let instance = instance();
    let game = root.game_dir(instance.id);
    std::fs::create_dir_all(game.join("mods")).unwrap();
    fabric_jar(
        &game.join("mods/create.jar"),
        "create",
        "6.0.4",
        "com.simibubi.create",
    );
    let setup = Setup {
        launcher: "1.0.0",
        instance: &instance,
        heap_mib: 4096,
        placed: Vec::new(),
    };
    let first_run = root.run_dir(instance.id, uuid::Uuid::new_v4());
    before_launch(&root, &setup, &first_run);
    assert!(
        changes_for(&root, instance.id, &first_run).is_none(),
        "no good game yet"
    );
    after_good_game(&root, instance.id, &first_run);
    fabric_jar(
        &game.join("mods/create.jar"),
        "create",
        "6.0.5",
        "com.simibubi.create",
    );
    let second_run = root.run_dir(instance.id, uuid::Uuid::new_v4());
    before_launch(&root, &setup, &second_run);
    let (changes, start) = changes_for(&root, instance.id, &second_run).unwrap();
    assert_eq!(changes.items.len(), 1);
    assert_eq!(changes.items[0].kind, ChangeKind::ModUpdated);
    assert_eq!(start.mods[0].version.as_deref(), Some("6.0.5"));
}

#[test]
fn configs_a_good_game_wrote_are_no_change_at_the_next_start() {
    let dir = tempfile::tempdir().unwrap();
    let root = crate::storage::paths::DataRoot::new(dir.path().to_path_buf()).unwrap();
    let instance = instance();
    let game = root.game_dir(instance.id);
    std::fs::create_dir_all(game.join("config")).unwrap();
    let setup = Setup {
        launcher: "1.0.0",
        instance: &instance,
        heap_mib: 4096,
        placed: Vec::new(),
    };
    let good = root.run_dir(instance.id, uuid::Uuid::new_v4());
    before_launch(&root, &setup, &good);
    // The game writes its mods' configs while it runs.
    std::fs::write(game.join("config/sodium-options.json"), "{}").unwrap();
    after_good_game(&root, instance.id, &good);
    let next = root.run_dir(instance.id, uuid::Uuid::new_v4());
    before_launch(&root, &setup, &next);
    let (changes, _) = changes_for(&root, instance.id, &next).unwrap();
    assert_eq!(changes.items, []);
    // A config changed after the good game still is one.
    std::fs::write(game.join("config/sodium-options.json"), "{\"a\":1}").unwrap();
    let after = root.run_dir(instance.id, uuid::Uuid::new_v4());
    before_launch(&root, &setup, &after);
    let (changes, _) = changes_for(&root, instance.id, &after).unwrap();
    assert_eq!(changes.items.len(), 1);
    assert_eq!(changes.items[0].kind, ChangeKind::ConfigChanged);
}

#[test]
fn the_launchers_own_skins_mod_is_no_change() {
    let dir = tempfile::tempdir().unwrap();
    let root = crate::storage::paths::DataRoot::new(dir.path().to_path_buf()).unwrap();
    let instance = instance();
    let game = root.game_dir(instance.id);
    std::fs::create_dir_all(game.join("mods")).unwrap();
    let setup = Setup {
        launcher: "1.0.0",
        instance: &instance,
        heap_mib: 4096,
        placed: Vec::new(),
    };
    let good = root.run_dir(instance.id, uuid::Uuid::new_v4());
    before_launch(&root, &setup, &good);
    after_good_game(&root, instance.id, &good);
    // The launcher put its skins mod in during that start, after the record.
    fabric_jar(
        &game.join("mods/fenekskins-fabric-26.1-26.3-0.8.7.jar"),
        "fenekskins",
        "0.8.7",
        "to.fenek.skins",
    );
    let next = root.run_dir(instance.id, uuid::Uuid::new_v4());
    before_launch(&root, &setup, &next);
    let (changes, start) = changes_for(&root, instance.id, &next).unwrap();
    assert_eq!(changes.items, []);
    assert!(start.mods.is_empty());
}

#[test]
fn a_mod_the_launcher_placed_is_no_change_of_the_players() {
    let (_dir, game) = game_folder();
    let instance = instance();
    fabric_jar(&game.join("mods/own.jar"), "own", "1.0", "a.b");
    fabric_jar(&game.join("mods/placed.jar"), "placed", "1.0", "a.c");
    let print = take(
        &Setup {
            launcher: "1.0.0",
            instance: &instance,
            heap_mib: 4096,
            placed: vec!["placed.jar".to_owned()],
        },
        &game,
        None,
        &crate::mods::content::ContentLock::default(),
    );
    let ids: Vec<_> = print.mods.iter().map(|m| m.id.as_deref()).collect();
    assert_eq!(ids, [Some("own")]);
}
