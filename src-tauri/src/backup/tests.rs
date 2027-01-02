//! Backups through the application state: permits, restores and automatic
//! backups after playing.

use super::*;
use crate::state::NoopSink;
use crate::state::dto::{CreateInstancePayload, MutationRequest, SettingsPatch};
use crate::storage::models::InstallationHealth;
use crate::validation::MemoryPolicy;
use uuid::Uuid;

fn state_at(dir: &Path) -> AppState {
    AppState::initialize(
        DataRoot::new(dir.to_path_buf()),
        "test",
        MemoryPolicy::from_physical_bytes(16 << 30),
        Box::new(NoopSink),
    )
}

fn request<T>(payload: T) -> MutationRequest<T> {
    MutationRequest {
        request_id: Uuid::new_v4().to_string(),
        payload,
    }
}

fn world(state: &AppState, id: InstanceId, name: &str, text: &str) -> PathBuf {
    let dir = state
        .data_root()
        .unwrap()
        .game_dir(id)
        .join("saves")
        .join(name);
    std::fs::create_dir_all(dir.join("region")).unwrap();
    std::fs::write(dir.join("level.dat"), text).unwrap();
    std::fs::write(dir.join("region").join("r.0.0.mca"), "chunks").unwrap();
    dir
}

fn setup() -> (tempfile::TempDir, AppState, InstanceId) {
    let dir = tempfile::tempdir().unwrap();
    let state = state_at(dir.path());
    let id = state
        .create_instance(request(CreateInstancePayload {
            liteloader: false,
            display_name: "Survival".into(),
            version_id: "1.21.1".into(),
            loader: None,
        }))
        .unwrap()
        .id;
    (dir, state, id)
}

#[test]
fn worlds_are_backed_up_and_restored_in_place_or_as_copies() {
    let (_dir, state, id) = setup();
    let folder = world(&state, id, "My World", "v1");
    world(&state, id, "Other", "o");
    let found = overview(&state).unwrap();
    assert_eq!(found.worlds[0].worlds, ["My World", "Other"]);

    let scope = Scope::World {
        name: "My World".into(),
    };
    let backup = create(&state, id, scope.clone(), Reason::Manual).unwrap();
    assert_eq!(backup.version_label, "Minecraft 1.21.1");
    assert_eq!(backup.file_count, 2);
    assert!(state.activity().current().is_none(), "permit released");

    // A later modification time, so the next backup reads the file again.
    std::thread::sleep(std::time::Duration::from_millis(20));
    std::fs::write(folder.join("level.dat"), "v2").unwrap();
    restore(&state, &backup.id, false).unwrap();
    assert_eq!(
        std::fs::read_to_string(folder.join("level.dat")).unwrap(),
        "v1"
    );
    // The replaced state was backed up first.
    let all = overview(&state).unwrap().backups;
    assert_eq!(all.len(), 2);
    assert_eq!(all[0].reason, Reason::BeforeRestore);

    let copy = restore(&state, &backup.id, true).unwrap().world.unwrap();
    assert!(copy.starts_with("My World (backup "), "{copy}");
    let copied = folder.parent().unwrap().join(&copy);
    assert_eq!(
        std::fs::read_to_string(copied.join("level.dat")).unwrap(),
        "v1"
    );

    // Deleting frees what only that backup used.
    let before_restore = all[0].id.clone();
    assert_eq!(delete(&state, &before_restore).unwrap(), 2, "\"v2\" only");
    assert_eq!(overview(&state).unwrap().backups.len(), 1);
}

#[test]
fn nothing_runs_beside_the_game_or_another_backup() {
    let (_dir, state, id) = setup();
    world(&state, id, "W", "v1");
    let _game = state
        .activity()
        .try_acquire(OperationKind::Launch, Some(id), "run-1")
        .unwrap();
    let error = create(
        &state,
        id,
        Scope::World { name: "W".into() },
        Reason::Manual,
    )
    .unwrap_err();
    assert!(matches!(
        error.code,
        ErrorCode::AppBusy | ErrorCode::InstanceBusy | ErrorCode::GameAlreadyRunning
    ));
}

#[test]
fn a_backup_is_made_and_deleted_beside_another_installations_game() {
    let (_dir, state, id) = setup();
    world(&state, id, "W", "v1");
    let _game = state
        .activity()
        .try_acquire(OperationKind::Launch, Some(InstanceId::generate()), "run-1")
        .unwrap();
    let made = create(
        &state,
        id,
        Scope::World { name: "W".into() },
        Reason::Manual,
    )
    .unwrap();
    assert!(delete(&state, &made.id).is_ok());
    assert!(state.activity().ensure_instance_idle(id).is_ok());
}

#[test]
fn a_backup_is_not_deleted_beside_the_game_or_another_backup() {
    let (_dir, state, id) = setup();
    world(&state, id, "W", "v1");
    let backup = create(
        &state,
        id,
        Scope::World { name: "W".into() },
        Reason::Manual,
    )
    .unwrap();
    for kind in [OperationKind::Launch, OperationKind::Backup] {
        let _held = state
            .activity()
            .try_acquire(kind, Some(id), "op-1")
            .unwrap();
        let error = delete(&state, &backup.id).unwrap_err();
        assert!(
            matches!(
                error.code,
                ErrorCode::AppBusy | ErrorCode::InstanceBusy | ErrorCode::GameAlreadyRunning
            ),
            "{kind:?}: {error:?}"
        );
    }
    assert_eq!(overview(&state).unwrap().backups.len(), 1);
}

#[test]
fn backups_are_made_restored_and_deleted_beside_a_hosted_world() {
    let (_dir, state, id) = setup();
    let folder = world(&state, id, "W", "v1");
    let host = state
        .activity()
        .try_acquire_hosting(Uuid::new_v4(), "host-1")
        .unwrap();
    let alone = |state: &AppState| {
        assert!(state.activity().current().is_none(), "permit released");
        assert_eq!(state.activity().hosting().unwrap().operation_id, "host-1");
    };
    let scope = Scope::World { name: "W".into() };
    let backup = create(&state, id, scope, Reason::Manual).unwrap();
    alone(&state);
    // A later modification time, so the next backup reads the file again.
    std::thread::sleep(std::time::Duration::from_millis(20));
    std::fs::write(folder.join("level.dat"), "v2").unwrap();
    restore(&state, &backup.id, false).unwrap();
    restore(&state, &backup.id, true).unwrap();
    alone(&state);
    // The newest first: the state replaced by the restore ("v2"), then the manual one.
    let all = overview(&state).unwrap().backups;
    assert_eq!(all.len(), 2);
    assert_eq!(all[0].reason, Reason::BeforeRestore);
    assert_eq!(delete(&state, &all[0].id).unwrap(), 2, "\"v2\" only");
    alone(&state);
    assert_eq!(delete(&state, &backup.id).unwrap(), 2 + 6);
    alone(&state);
    assert!(overview(&state).unwrap().backups.is_empty());
    drop(host);
}

#[test]
fn a_deleted_installations_backup_is_deleted_beside_a_hosted_world() {
    let (_dir, state, _id) = setup();
    let other = state
        .create_instance(request(CreateInstancePayload {
            liteloader: false,
            display_name: "Gone".into(),
            version_id: "1.21.1".into(),
            loader: None,
        }))
        .unwrap()
        .id;
    world(&state, other, "M", "m1");
    let saved = delete_instance(&state, other, true).unwrap().unwrap();
    assert!(state.instance(other).is_none());
    let _host = state
        .activity()
        .try_acquire_hosting(Uuid::new_v4(), "host-1")
        .unwrap();
    assert!(delete(&state, &saved.id).unwrap() > 0);
    assert!(state.activity().current().is_none(), "permit released");
    assert!(overview(&state).unwrap().backups.is_empty());
}

#[test]
fn junk_backup_ids_are_refused_before_any_permit() {
    let (_dir, state, id) = setup();
    world(&state, id, "W", "v1");
    let backup = create(
        &state,
        id,
        Scope::World { name: "W".into() },
        Reason::Manual,
    )
    .unwrap();
    let uuid = Uuid::parse_str(&backup.id).unwrap();
    let _host = state
        .activity()
        .try_acquire_hosting(Uuid::new_v4(), "host-1")
        .unwrap();
    let long = "a".repeat(10_000);
    for junk in [
        String::new(),
        "../snapshots/x".into(),
        format!("../snapshots/{}", backup.id),
        "not-a-uuid".into(),
        long,
        "a\0b".into(),
        Uuid::new_v4().to_string(),
        // Other spellings of the real one: never a path, so never another file.
        backup.id.to_uppercase(),
        format!("{{{}}}", backup.id),
        format!("urn:uuid:{}", backup.id),
        uuid.simple().to_string(),
    ] {
        let error = delete(&state, &junk).unwrap_err();
        assert_eq!(error.code, ErrorCode::InvalidInput, "{junk:.40}");
        assert!(state.activity().current().is_none(), "{junk:.40}");
        assert_eq!(
            restore(&state, &junk, true).unwrap_err().code,
            ErrorCode::InvalidInput,
            "{junk:.40}"
        );
    }
    // Refused by their spelling, not because no file has that name: where names ignore
    // case (Windows, macOS) the uppercase one is the real manifest, which the loop above
    // proves untouched. Linux keeps each spelling as a file of its own.
    if cfg!(target_os = "linux") {
        let snapshots = state.data_root().unwrap().path().join("backups/snapshots");
        let manifest = snapshots.join(format!("{}.json", backup.id));
        for other in [
            backup.id.to_uppercase(),
            format!("{{{}}}", backup.id),
            format!("urn:uuid:{}", backup.id),
            uuid.simple().to_string(),
        ] {
            let copy = snapshots.join(format!("{other}.json"));
            std::fs::copy(&manifest, &copy).unwrap();
            assert_eq!(
                delete(&state, &other).unwrap_err().code,
                ErrorCode::InvalidInput,
                "{other}"
            );
            assert!(copy.exists(), "{other}");
            std::fs::remove_file(copy).unwrap();
        }
    }
    assert_eq!(overview(&state).unwrap().backups.len(), 1);
}

#[test]
fn whole_installations_are_restored_in_place_only() {
    let (_dir, state, id) = setup();
    let root = state.data_root().unwrap();
    let game = root.game_dir(id);
    world(&state, id, "W", "v1");
    std::fs::create_dir_all(game.join("mods")).unwrap();
    std::fs::write(game.join("mods").join("a.jar"), "mod").unwrap();
    let backup = create(&state, id, Scope::Installation, Reason::Manual).unwrap();
    std::fs::remove_dir_all(game.join("mods")).unwrap();
    assert_eq!(
        restore(&state, &backup.id, true).unwrap_err().code,
        ErrorCode::InvalidInput
    );
    restore(&state, &backup.id, false).unwrap();
    assert_eq!(
        std::fs::read_to_string(game.join("mods").join("a.jar")).unwrap(),
        "mod"
    );
}

#[test]
fn a_whole_installation_restores_as_a_new_installation() {
    let (_dir, state, id) = setup();
    let root = state.data_root().unwrap();
    let game = root.game_dir(id);
    world(&state, id, "W", "v1");
    std::fs::create_dir_all(game.join("mods")).unwrap();
    std::fs::write(game.join("mods").join("a.jar"), "mod").unwrap();
    let backup = create(&state, id, Scope::Installation, Reason::Manual).unwrap();
    // The original changes after the backup and stays as it is now.
    std::fs::write(game.join("mods").join("a.jar"), "newer").unwrap();
    let selected = state.snapshot().settings.selected_instance_id;

    let done = restore_as_new(&state, &backup.id, "  Survival (15.11) ").unwrap();
    let new_id = done.instance_id.unwrap();
    assert_ne!(new_id, id);
    assert_eq!(done.world, None);
    let made = state.instance(new_id).unwrap();
    assert_eq!(made.display_name, "Survival (15.11)");
    assert_eq!(made.version_id, "1.21.1");
    let new_game = root.game_dir(new_id);
    assert_eq!(
        std::fs::read_to_string(new_game.join("mods").join("a.jar")).unwrap(),
        "mod"
    );
    assert!(new_game.join("saves").join("W").join("level.dat").is_file());
    assert_eq!(
        std::fs::read_to_string(game.join("mods").join("a.jar")).unwrap(),
        "newer"
    );
    assert_eq!(state.snapshot().settings.selected_instance_id, selected);
    // No folder of the restore is left beside it.
    let leftovers = std::fs::read_dir(root.instance_dir(new_id))
        .unwrap()
        .filter_map(Result::ok)
        .filter(|e| e.file_name().to_string_lossy().contains(".restoring-"))
        .count();
    assert_eq!(leftovers, 0);

    // Junk names, a world's backup and unknown backups are refused.
    for junk in ["", "   ", "a\u{0}b", &"x".repeat(200)] {
        assert_eq!(
            restore_as_new(&state, &backup.id, junk).unwrap_err().code,
            ErrorCode::InvalidInput,
            "{junk:?}"
        );
    }
    let of_world = create(
        &state,
        id,
        Scope::World { name: "W".into() },
        Reason::Manual,
    )
    .unwrap();
    assert_eq!(
        restore_as_new(&state, &of_world.id, "World")
            .unwrap_err()
            .code,
        ErrorCode::InvalidInput
    );
    assert!(restore_as_new(&state, "../../etc", "X").is_err());
    assert_eq!(state.snapshot().instances.len(), 2);
}

#[test]
fn after_play_backs_up_changed_worlds_and_keeps_the_newest() {
    let (_dir, state, id) = setup();
    let folder = world(&state, id, "W", "v1");
    world(&state, id, "Untouched", "u");
    after_play(&state, id, false);
    assert!(
        overview(&state).unwrap().backups.is_empty(),
        "off by default"
    );

    state
        .set_app_settings(request(SettingsPatch {
            backup_after_play: Some(true),
            backup_keep: Some(2),
            ..SettingsPatch::default()
        }))
        .unwrap();
    after_play(&state, id, false);
    assert_eq!(
        overview(&state).unwrap().backups.len(),
        2,
        "both worlds once"
    );
    after_play(&state, id, false);
    assert_eq!(
        overview(&state).unwrap().backups.len(),
        2,
        "nothing changed"
    );
    for n in 0..3 {
        std::thread::sleep(std::time::Duration::from_millis(20));
        std::fs::write(folder.join("level.dat"), format!("v{n}")).unwrap();
        after_play(&state, id, false);
    }
    let backups = overview(&state).unwrap().backups;
    let of_w = backups
        .iter()
        .filter(|b| b.scope == Scope::World { name: "W".into() })
        .count();
    assert_eq!(of_w, 2, "kept the newest two");
    assert_eq!(
        state
            .set_app_settings(request(SettingsPatch {
                backup_keep: Some(0),
                ..SettingsPatch::default()
            }))
            .unwrap_err()
            .code,
        ErrorCode::InvalidInput
    );
}

#[test]
fn copies_after_crashes_never_push_out_the_last_good_ones() {
    let (_dir, state, id) = setup();
    let folder = world(&state, id, "W", "good");
    state
        .set_app_settings(request(SettingsPatch {
            backup_after_play: Some(true),
            backup_keep: Some(1),
            ..SettingsPatch::default()
        }))
        .unwrap();
    after_play(&state, id, false);
    // The world now crashes the game, again and again.
    for n in 0..4 {
        std::thread::sleep(std::time::Duration::from_millis(20));
        std::fs::write(folder.join("level.dat"), format!("broken {n}")).unwrap();
        after_play(&state, id, true);
    }
    let backups = overview(&state).unwrap().backups;
    let reasons: Vec<Reason> = backups.iter().map(|b| b.reason).collect();
    assert_eq!(
        reasons.iter().filter(|r| **r == Reason::AfterPlay).count(),
        1,
        "the copy after the good game stays: {reasons:?}"
    );
    assert_eq!(
        reasons.iter().filter(|r| **r == Reason::AfterCrash).count(),
        AFTER_CRASH_KEPT,
        "{reasons:?}"
    );
}

#[test]
fn a_world_with_only_its_spare_level_or_an_odd_name_is_still_kept() {
    let (_dir, state, id) = setup();
    let game = state.data_root().unwrap().game_dir(id);
    let spare = game.join("saves").join("Spare");
    std::fs::create_dir_all(&spare).unwrap();
    std::fs::write(spare.join("level.dat_old"), "old").unwrap();
    let mut expected = vec!["Spare"];
    if !cfg!(windows) {
        let odd = game.join("saves").join("12:00 ");
        std::fs::create_dir_all(&odd).unwrap();
        std::fs::write(odd.join("level.dat"), "w").unwrap();
        expected.insert(0, "12:00 ");
    }
    assert_eq!(user_data(&game).worlds, expected);
    for name in &expected {
        create(
            &state,
            id,
            Scope::World {
                name: (*name).to_owned(),
            },
            Reason::Manual,
        )
        .unwrap();
    }
    // The other parts of the launcher still take only the plain ones.
    assert!(crate::backup::worlds(&game).is_empty());
}

#[test]
fn user_data_counts_what_a_delete_would_lose() {
    let (_dir, state, id) = setup();
    assert_eq!(inspect(&state, id).unwrap(), UserData::default());
    assert!(!inspect(&state, id).unwrap().any());
    let game = state.data_root().unwrap().game_dir(id);
    std::fs::write(game.join("options.txt"), "fov:0").unwrap();
    assert!(!inspect(&state, id).unwrap().any(), "settings alone");
    world(&state, id, "My World", "v1");
    for (dir, file) in [
        ("mods", "sodium.jar"),
        ("mods", "lithium.jar"),
        ("resourcepacks", "faithful.zip"),
        ("shaderpacks", "bsl"),
        ("screenshots", "2026-10-18.png"),
    ] {
        std::fs::create_dir_all(game.join(dir)).unwrap();
        std::fs::write(game.join(dir).join(file), "x").unwrap();
    }
    std::fs::write(game.join("mods").join(".index"), "hidden").unwrap();
    let found = inspect(&state, id).unwrap();
    assert!(found.any());
    assert_eq!(found.worlds, ["My World"]);
    assert_eq!(
        (
            found.mods,
            found.resource_packs,
            found.shader_packs,
            found.screenshots
        ),
        (2, 1, 1, 1)
    );
    // Five one-byte files, the hidden one, options and the world's two files.
    assert_eq!(found.bytes, 5 + 6 + 5 + 2 + 6);
}

#[test]
fn own_jar_mods_come_back_with_a_deleted_installation() {
    let (dir, state, id) = setup();
    world(&state, id, "Kept", "k");
    let root = state.data_root().unwrap();
    let source = dir.path().join("OptiFine.zip");
    {
        use std::io::Write as _;
        let mut zip = zip::ZipWriter::new(std::fs::File::create(&source).unwrap());
        zip.start_file("a.class", zip::write::SimpleFileOptions::default())
            .unwrap();
        zip.write_all(b"x").unwrap();
        zip.finish().unwrap();
    }
    let kept = crate::jar_mods::keep(&root, id, &source, "OptiFine.zip").unwrap();
    state
        .try_update_instance(id, |i| crate::jar_mods::add(&mut i.jar_mods, kept.clone()))
        .unwrap();
    let saved = delete_instance(&state, id, true).unwrap().unwrap();
    assert!(!root.instance_dir(id).exists());
    restore(&state, &saved.id, false).unwrap();
    assert_eq!(
        state.instance(id).unwrap().jar_mods,
        std::slice::from_ref(&kept)
    );
    assert_eq!(
        std::fs::read(crate::jar_mods::file_path(&root, id, &kept.sha1)).unwrap(),
        std::fs::read(&source).unwrap()
    );
}

#[test]
fn a_friends_file_still_being_checked_comes_back_marked() {
    let (_dir, state, id) = setup();
    world(&state, id, "Kept", "k");
    let root = state.data_root().unwrap();
    let mods = root.game_dir(id).join("mods");
    std::fs::create_dir_all(&mods).unwrap();
    std::fs::write(mods.join("friend.jar"), b"jar").unwrap();
    let mut lock = crate::mods::content::load_lock(&root, id);
    lock.items.push(crate::mods::content::LockedItem {
        path: "mods/friend.jar".to_owned(),
        sha256: "00".repeat(32),
        size: 3,
        project_id: "p".to_owned(),
        version_id: "v".to_owned(),
        kind: "mod".to_owned(),
        title: "Friend".to_owned(),
        version_number: "1".to_owned(),
        published: 0,
        icon: None,
        dependency: false,
        requires: None,
        installed_at: 0,
        source: None,
        from: None,
        held_code: Some("ABCD1234".to_owned()),
    });
    crate::mods::content::save_lock(&root, id, &lock).unwrap();
    assert!(crate::mods::held::in_installation(&root, id));
    let saved = delete_instance(&state, id, true).unwrap().unwrap();
    restore(&state, &saved.id, false).unwrap();
    assert!(mods.join("friend.jar").is_file());
    assert!(crate::mods::held::in_installation(&root, id));
}

/// A held file wrote a jar and was removed by hand: the wall left is in the backup too,
/// so the jar does not play outside it once restored.
#[test]
fn a_world_being_played_is_backed_up_before_friends_join() {
    let (_dir, state, id) = setup();
    let folder = world(&state, id, "Played", "v1");
    // As the game holds it: on Windows nobody else can read a locked file.
    std::fs::write(folder.join("session.lock"), "\u{2603}").unwrap();
    let held = std::fs::File::options()
        .read(true)
        .write(true)
        .open(folder.join("session.lock"))
        .unwrap();
    held.lock().unwrap();
    std::fs::create_dir_all(folder.join("data")).unwrap();
    for name in ["lod.sqlite", "lod.sqlite-wal", "lod.sqlite-shm"] {
        std::fs::write(folder.join("data").join(name), name).unwrap();
    }
    let root = state.data_root().unwrap();
    let instance = state.instance(id).unwrap();
    let scope = || Scope::World {
        name: "Played".into(),
    };
    let (made, _) = snapshot(&root, &instance, scope(), Reason::BeforeGuests).unwrap();
    let kept = Store::new(root.path()).load(&made.id).unwrap();
    let paths: Vec<_> = kept.files.iter().map(|f| f.path.as_str()).collect();
    assert_eq!(
        paths,
        [
            "data/lod.sqlite",
            "data/lod.sqlite-wal",
            "level.dat",
            "region/r.0.0.mca"
        ]
    );
    drop(held);
    // A world nobody plays is kept whole.
    let (whole, _) = snapshot(&root, &instance, scope(), Reason::Manual).unwrap();
    assert_eq!(whole.file_count, 6);
}

#[test]
fn the_wall_a_held_file_left_comes_back_with_a_backup() {
    let (_dir, state, id) = setup();
    world(&state, id, "Kept", "k");
    let root = state.data_root().unwrap();
    let mods = root.game_dir(id).join("mods");
    std::fs::create_dir_all(&mods).unwrap();
    std::fs::write(mods.join("own.jar"), b"own").unwrap();
    let clean = create(&state, id, Scope::Installation, Reason::Manual).unwrap();
    let mut lock = crate::mods::content::load_lock(&root, id);
    lock.walled = Some(crate::mods::held::mods_print(&root.game_dir(id)).unwrap());
    lock.walled_for = vec!["00".repeat(32)];
    crate::mods::content::save_lock(&root, id, &lock).unwrap();
    std::fs::write(mods.join("backdoor.jar"), b"x").unwrap();
    let saved = delete_instance(&state, id, true).unwrap().unwrap();
    restore(&state, &saved.id, false).unwrap();
    assert!(mods.join("backdoor.jar").is_file());
    let back = crate::mods::content::load_lock(&root, id);
    assert_eq!(back.walled, lock.walled);
    assert_eq!(back.walled_for, lock.walled_for);

    // A backup from before the held file came in needs no wall, and loses nothing to it.
    restore(&state, &clean.id, false).unwrap();
    assert!(!mods.join("backdoor.jar").exists());
    assert!(!crate::mods::held::in_installation(&root, id));
    assert!(mods.join("own.jar").is_file());
}

#[test]
fn deleted_installations_can_come_back_from_their_backup() {
    let (dir, state, id) = setup();
    let other = state
        .create_instance(request(CreateInstancePayload {
            liteloader: false,
            display_name: "Fabric".into(),
            version_id: "1.21.1".into(),
            loader: Some(crate::loader::LoaderChoice {
                kind: crate::loader::LoaderKind::Fabric,
                version: "0.16.14".into(),
            }),
        }))
        .unwrap()
        .id;
    world(&state, other, "Modded", "m1");
    state
        .set_app_settings(request(SettingsPatch {
            selected_instance_id: Some(other),
            ..SettingsPatch::default()
        }))
        .unwrap();
    let root = state.data_root().unwrap();

    // Not while its game runs.
    {
        let _game = state
            .activity()
            .try_acquire(OperationKind::Launch, Some(other), "run-1")
            .unwrap();
        assert!(delete_instance(&state, other, true).is_err());
        assert!(state.instance(other).is_some());
    }

    let saved = delete_instance(&state, other, true).unwrap().unwrap();
    assert_eq!(saved.reason, Reason::BeforeDelete);
    assert_eq!(saved.scope, Scope::Installation);
    assert_eq!(saved.version_id.as_deref(), Some("1.21.1"));
    assert_eq!(saved.loader.as_ref().unwrap().version, "0.16.14");
    assert!(state.instance(other).is_none());
    assert!(!root.instance_dir(other).exists());
    assert!(state.activity().current().is_none(), "permit released");
    // The other installation is selected instead.
    assert_eq!(state.settings().selected_instance_id, Some(id));

    // Deleting without a backup leaves no backup.
    let world_backup = create(
        &state,
        id,
        Scope::World {
            name: "none".into(),
        },
        Reason::Manual,
    );
    assert!(world_backup.is_err(), "no such world");
    world(&state, id, "Plain", "p");
    let plain_world = create(
        &state,
        id,
        Scope::World {
            name: "Plain".into(),
        },
        Reason::Manual,
    )
    .unwrap();
    assert_eq!(delete_instance(&state, id, false).unwrap(), None);
    assert!(state.instance_ids().is_empty());
    assert_eq!(state.settings().selected_instance_id, None);
    // A world backup alone cannot bring an installation back.
    assert_eq!(
        restore(&state, &plain_world.id, false).unwrap_err().code,
        ErrorCode::InstanceNotFound
    );

    // The whole-installation backup brings it back with its world, not installed.
    restore(&state, &saved.id, false).unwrap();
    let back = state.instance(other).unwrap();
    assert_eq!(back.display_name, "Fabric");
    assert_eq!(back.loader.unwrap().version, "0.16.14");
    assert_eq!(back.health, InstallationHealth::NotInstalled);
    assert_eq!(worlds(&root.game_dir(other)), ["Modded"]);

    // A delete interrupted after moving the folder aside is finished at start.
    let trash = root.instances_dir().join(format!(".deleted-{other}-x"));
    std::fs::create_dir_all(trash.join("game")).unwrap();
    drop(state);
    let state = state_at(dir.path());
    assert!(!trash.exists());
    assert!(state.instance(other).is_some());
}

#[test]
fn the_overview_says_what_deleted_installations_backups_alone_hold() {
    let (_dir, state, id) = setup();
    let make = |name: &str| {
        state
            .create_instance(request(CreateInstancePayload {
                liteloader: false,
                display_name: name.into(),
                version_id: "1.21.1".into(),
                loader: None,
            }))
            .unwrap()
            .id
    };
    // Every world's region holds "chunks": stored once, used by the live one too.
    world(&state, id, "W", "v1");
    create(
        &state,
        id,
        Scope::World { name: "W".into() },
        Reason::Manual,
    )
    .unwrap();
    let gone = make("Gone");
    world(&state, gone, "M", "m1");
    let saved = delete_instance(&state, gone, true).unwrap().unwrap();

    let found = overview(&state).unwrap();
    assert_eq!(
        found.deleted_bytes,
        [DeletedBytes {
            instance_id: gone,
            bytes: 2
        }],
        "\"m1\" only"
    );
    assert_eq!(found.deleted_total_bytes, 2);
    let json = serde_json::to_value(&found).unwrap();
    assert_eq!(
        json["deletedBytes"],
        serde_json::json!([{ "instanceId": gone.to_string(), "bytes": 2 }])
    );
    assert_eq!(json["deletedTotalBytes"], 2);

    // A copy deleted too: what the two share counts for neither alone, but for both
    // together. The newest deletion comes first.
    let copy = make("Gone copy");
    world(&state, copy, "M", "m1");
    let copied = delete_instance(&state, copy, true).unwrap().unwrap();
    let found = overview(&state).unwrap();
    assert_eq!(
        found.deleted_bytes,
        [
            DeletedBytes {
                instance_id: copy,
                bytes: 0
            },
            DeletedBytes {
                instance_id: gone,
                bytes: 0
            }
        ]
    );
    assert_eq!(found.deleted_total_bytes, 2);
    assert_eq!(delete(&state, &copied.id).unwrap(), 0);
    assert_eq!(delete(&state, &saved.id).unwrap(), 2);
    let found = overview(&state).unwrap();
    assert!(found.deleted_bytes.is_empty());
    assert_eq!(found.deleted_total_bytes, 0);
}

fn game_file(state: &AppState, id: InstanceId, path: &str, text: &str) {
    let full = state.data_root().unwrap().game_dir(id).join(path);
    std::fs::create_dir_all(full.parent().unwrap()).unwrap();
    std::fs::write(full, text).unwrap();
}

fn read_game(state: &AppState, id: InstanceId, path: &str) -> String {
    std::fs::read_to_string(state.data_root().unwrap().game_dir(id).join(path)).unwrap()
}

#[test]
fn going_back_puts_the_mods_and_on_request_the_worlds_back() {
    use crate::mods::content::rollback;
    for with_worlds in [true, false] {
        let (_dir, state, id) = setup();
        let root = state.data_root().unwrap();
        world(&state, id, "Home", "before");
        game_file(&state, id, "mods/a-1.jar", "old a");
        let instance = state.instance(id).unwrap();
        rollback::save(&root, &instance, &["mods/a-1.jar".to_owned()], true).unwrap();
        std::fs::remove_file(root.game_dir(id).join("mods/a-1.jar")).unwrap();
        game_file(&state, id, "mods/a-2.jar", "new a");
        game_file(&state, id, "saves/Home/level.dat", "after");

        // Not while the game runs.
        let permit = state
            .activity()
            .try_acquire(OperationKind::Launch, Some(id), "run-1")
            .unwrap();
        assert!(undo_change(&state, id, with_worlds).is_err());
        drop(permit);

        let undone = undo_change(&state, id, with_worlds).unwrap();
        assert_eq!(undone.files, 1);
        assert!(!undone.whole);
        assert_eq!(read_game(&state, id, "mods/a-1.jar"), "old a");
        let expected = if with_worlds { "before" } else { "after" };
        assert_eq!(read_game(&state, id, "saves/Home/level.dat"), expected);
        assert_eq!(undone.worlds.len(), usize::from(with_worlds));
        // The world as it was before going back is kept too.
        let before_restore = Store::new(root.path())
            .list()
            .into_iter()
            .filter(|s| s.info.reason == Reason::BeforeRestore)
            .count();
        assert_eq!(before_restore, usize::from(with_worlds));
        assert!(rollback::point(&root, id).is_none());
        assert!(
            undo_change(&state, id, with_worlds).is_err(),
            "nothing left"
        );
    }
}

#[test]
fn going_back_after_a_pack_brings_the_whole_installation_and_its_version() {
    use crate::mods::content::rollback;
    for with_worlds in [true, false] {
        let (_dir, state, id) = setup();
        let root = state.data_root().unwrap();
        world(&state, id, "Home", "before");
        game_file(&state, id, "mods/pack-1.jar", "pack 1");
        game_file(&state, id, "config/pack.toml", "one");
        let made = create(&state, id, Scope::Installation, Reason::BeforeUpdate).unwrap();
        rollback::save_whole(&root, &state.instance(id).unwrap(), &made).unwrap();
        let point = rollback::point(&root, id).unwrap();
        assert!(point.whole);
        assert_eq!(point.worlds, ["Home"]);
        // A mods change after it is covered by the same copy.
        rollback::save(
            &root,
            &state.instance(id).unwrap(),
            &["mods/pack-1.jar".into()],
            true,
        )
        .unwrap();
        assert!(rollback::point(&root, id).unwrap().whole);

        std::fs::remove_file(root.game_dir(id).join("mods/pack-1.jar")).unwrap();
        game_file(&state, id, "mods/pack-2.jar", "pack 2");
        game_file(&state, id, "config/pack.toml", "two");
        game_file(&state, id, "saves/Home/level.dat", "after");
        state
            .update_instance(id, |i| i.version_id = "1.21.4".into())
            .unwrap();
        assert_eq!(rollback::point(&root, id).unwrap().changed, ["Home"]);

        let undone = undo_change(&state, id, with_worlds).unwrap();
        assert!(undone.whole);
        assert_eq!(read_game(&state, id, "mods/pack-1.jar"), "pack 1");
        assert!(!root.game_dir(id).join("mods/pack-2.jar").exists());
        assert_eq!(read_game(&state, id, "config/pack.toml"), "one");
        let expected = if with_worlds { "before" } else { "after" };
        assert_eq!(read_game(&state, id, "saves/Home/level.dat"), expected);
        let instance = state.instance(id).unwrap();
        assert_eq!(instance.version_id, "1.21.1");
        assert_eq!(instance.health, InstallationHealth::NotInstalled);
        assert!(rollback::point(&root, id).is_none());
    }
}

#[test]
fn going_back_after_a_loader_change_brings_the_loader_back() {
    use crate::mods::content::rollback;
    let dir = tempfile::tempdir().unwrap();
    let state = state_at(dir.path());
    let id = state
        .create_instance(request(CreateInstancePayload {
            liteloader: false,
            display_name: "Modded".into(),
            version_id: "1.21.1".into(),
            loader: Some(crate::loader::LoaderChoice {
                kind: crate::loader::LoaderKind::Fabric,
                version: "0.16.0".into(),
            }),
        }))
        .unwrap()
        .id;
    let root = state.data_root().unwrap();
    world(&state, id, "Home", "before");
    state
        .update_instance(id, |i| i.liteloader = Some("1.0".into()))
        .unwrap();
    rollback::save_game(&root, &state.instance(id).unwrap(), true).unwrap();
    state
        .update_instance(id, |i| {
            i.liteloader = None;
            i.loader = Some(crate::loader::LoaderChoice {
                kind: crate::loader::LoaderKind::Fabric,
                version: "0.17.0".into(),
            });
        })
        .unwrap();
    undo_change(&state, id, true).unwrap();
    let instance = state.instance(id).unwrap();
    assert_eq!(instance.loader.unwrap().version, "0.16.0");
    assert_eq!(instance.liteloader.as_deref(), Some("1.0"));
}

/// A game in the sandbox may put a link in place of its saves folder or of a world:
/// the launcher lists no world through it, and no backup or restore goes through it
///
#[cfg(unix)]
#[test]
fn a_linked_saves_folder_or_world_is_never_followed() {
    let (_dir, state, id) = setup();
    let folder = world(&state, id, "My World", "v1");
    let scope = Scope::World {
        name: "My World".into(),
    };
    let backup = create(&state, id, scope.clone(), Reason::Manual).unwrap();
    let outside = tempfile::tempdir().unwrap();
    let theirs = outside.path().join("My World");
    std::fs::create_dir_all(&theirs).unwrap();
    std::fs::write(theirs.join("level.dat"), "theirs").unwrap();

    // A world that is a link.
    let saves = folder.parent().unwrap().to_path_buf();
    std::fs::remove_dir_all(&folder).unwrap();
    std::os::unix::fs::symlink(&theirs, &folder).unwrap();
    assert!(worlds(saves.parent().unwrap()).is_empty());
    assert!(create(&state, id, scope.clone(), Reason::Manual).is_err());

    // The whole saves folder a link.
    std::fs::remove_file(&folder).unwrap();
    std::fs::remove_dir_all(&saves).unwrap();
    std::os::unix::fs::symlink(outside.path(), &saves).unwrap();
    assert!(worlds(saves.parent().unwrap()).is_empty());
    assert!(restore(&state, &backup.id, false).is_err());
    assert!(restore(&state, &backup.id, true).is_err());
    assert!(create(&state, id, scope, Reason::Manual).is_err());
    assert_eq!(
        std::fs::read_to_string(theirs.join("level.dat")).unwrap(),
        "theirs"
    );
    assert_eq!(std::fs::read_dir(outside.path()).unwrap().count(), 1);
}

/// A pack's update from the queue runs inside its install: the copy before it
/// is made under that install's permit, and only for that installation.
#[test]
fn a_copy_inside_the_installations_own_install_is_made() {
    let (_dir, state, id) = setup();
    world(&state, id, "My World", "v1");
    let permit = state
        .activity()
        .try_acquire(OperationKind::Install, Some(id), "install-1")
        .unwrap();
    assert!(create(&state, id, Scope::Installation, Reason::BeforeUpdate).is_err());
    let made =
        create_in_own_install(&state, id, Scope::Installation, Reason::BeforeUpdate).unwrap();
    assert_eq!(made.reason, Reason::BeforeUpdate);
    drop(permit);
    // Without that install running it is refused.
    assert!(create_in_own_install(&state, id, Scope::Installation, Reason::BeforeUpdate).is_err());
    let other = state
        .activity()
        .try_acquire(OperationKind::Install, None, "install-2")
        .unwrap();
    assert!(create_in_own_install(&state, id, Scope::Installation, Reason::BeforeUpdate).is_err());
    drop(other);
}

/// The object file of a stored hash, for tests that damage the store.
fn object_of(state: &AppState, sha256: &str) -> PathBuf {
    state
        .data_root()
        .unwrap()
        .path()
        .join("backups/objects")
        .join(&sha256[..2])
        .join(sha256)
}

fn sha_of(text: &str) -> String {
    use sha2::Digest;
    hex::encode(sha2::Sha256::digest(text.as_bytes()))
}

#[test]
fn a_cleanup_waits_for_a_backup_being_written() {
    let (_dir, state, id) = setup();
    world(&state, id, "W", "w1");
    let root = state.data_root().unwrap();
    let store = Store::new(root.path());
    let (made, _) = store
        .take_in(
            &root.game_dir(id),
            Origin {
                instance_id: id,
                instance_name: "Survival".into(),
                version_label: "Minecraft 1.21.1".into(),
                version_id: "1.21.1".into(),
                loader: None,
                scope: Scope::Installation,
                reason: Reason::Manual,
            },
            None,
            &|_| false,
        )
        .unwrap();
    // Objects are in, their manifest not yet: a cleanup now must wait.
    let writing = store.writing();
    let cleaner = {
        let root = root.clone();
        std::thread::spawn(move || Store::new(root.path()).collect())
    };
    std::thread::sleep(std::time::Duration::from_millis(200));
    assert!(!cleaner.is_finished(), "the cleanup waited");
    store.publish(&made).unwrap();
    drop(writing);
    assert_eq!(cleaner.join().unwrap(), 0);
    let back = store.load(&made.info.id).unwrap();
    for file in &back.files {
        assert!(object_of(&state, &file.sha256).is_file());
    }
}

#[test]
fn an_unreadable_manifest_stops_a_cleanup() {
    let (_dir, state, id) = setup();
    world(&state, id, "W", "shared");
    let scope = Scope::World { name: "W".into() };
    let first = create(&state, id, scope.clone(), Reason::Manual).unwrap();
    let second = create(&state, id, scope, Reason::Manual).unwrap();
    let root = state.data_root().unwrap();
    // The first one written by a newer launcher: this one cannot read it.
    let manifest = root
        .path()
        .join("backups/snapshots")
        .join(format!("{}.json", first.id));
    let text = std::fs::read_to_string(&manifest).unwrap();
    std::fs::write(
        &manifest,
        text.replacen("\"schemaVersion\": 1", "\"schemaVersion\": 99", 1),
    )
    .unwrap();
    delete(&state, &second.id).unwrap();
    assert!(object_of(&state, &sha_of("shared")).is_file());
}

#[test]
fn a_damaged_manifest_keeps_its_objects_through_every_cleanup() {
    let (_dir, state, id) = setup();
    world(&state, id, "W", "shared");
    let scope = Scope::World { name: "W".into() };
    let first = create(&state, id, scope.clone(), Reason::Manual).unwrap();
    let second = create(&state, id, scope.clone(), Reason::Manual).unwrap();
    let third = create(&state, id, scope, Reason::Manual).unwrap();
    let root = state.data_root().unwrap();
    let manifest = root
        .path()
        .join("backups/snapshots")
        .join(format!("{}.json", first.id));
    std::fs::write(&manifest, b"{ cut off").unwrap();
    // The first cleanup must not move it aside, or the second would not see it.
    delete(&state, &second.id).unwrap();
    assert!(manifest.is_file());
    delete(&state, &third.id).unwrap();
    assert!(manifest.is_file());
    assert!(object_of(&state, &sha_of("shared")).is_file());
    // One an older launcher moved aside stops a cleanup too.
    std::fs::rename(
        &manifest,
        manifest.with_file_name(format!("{}.json.corrupt-1", first.id)),
    )
    .unwrap();
    let fourth = create(
        &state,
        id,
        Scope::World { name: "W".into() },
        Reason::Manual,
    )
    .unwrap();
    delete(&state, &fourth.id).unwrap();
    assert!(object_of(&state, &sha_of("shared")).is_file());
}

#[test]
fn a_damaged_object_is_repaired_before_an_installation_is_deleted() {
    let (_dir, state, id) = setup();
    world(&state, id, "W", "level");
    create(&state, id, Scope::Installation, Reason::Manual).unwrap();
    // The same length, other bytes.
    std::fs::write(object_of(&state, &sha_of("level")), "LEVEL").unwrap();
    let saved = delete_instance(&state, id, true).unwrap().unwrap();
    restore(&state, &saved.id, false).unwrap();
    let root = state.data_root().unwrap();
    assert_eq!(
        std::fs::read_to_string(root.game_dir(id).join("saves/W/level.dat")).unwrap(),
        "level"
    );
}

#[cfg(unix)]
#[test]
fn names_this_system_allows_come_back_from_a_backup() {
    let (_dir, state, id) = setup();
    let folder = world(&state, id, "W", "level");
    std::fs::write(folder.join("notes 12:00.txt"), "n").unwrap();
    std::fs::write(folder.join("back\\slash.txt"), "b").unwrap();
    let saved = delete_instance(&state, id, true).unwrap().unwrap();
    restore(&state, &saved.id, false).unwrap();
    let back = state.data_root().unwrap().game_dir(id).join("saves/W");
    assert_eq!(
        std::fs::read_to_string(back.join("notes 12:00.txt")).unwrap(),
        "n"
    );
    assert_eq!(
        std::fs::read_to_string(back.join("back\\slash.txt")).unwrap(),
        "b"
    );
}

#[test]
fn a_restored_installation_survives_a_delete_left_for_the_next_start() {
    let (dir, state, id) = setup();
    world(&state, id, "W", "level");
    let saved = delete_instance(&state, id, true).unwrap().unwrap();
    let root = state.data_root().unwrap();
    // What a delete leaves when Windows held the folder open: the record renamed.
    let folder = root.instance_dir(id);
    std::fs::create_dir_all(root.game_dir(id).join("saves/W")).unwrap();
    std::fs::write(folder.join(".deleted-instance.json"), "{}").unwrap();
    restore(&state, &saved.id, false).unwrap();
    std::fs::write(root.game_dir(id).join("saves/W/progress.txt"), "new").unwrap();
    drop(state);
    let state = state_at(dir.path());
    assert!(
        state.instance(id).is_some(),
        "the restored installation stays"
    );
    assert_eq!(
        std::fs::read_to_string(root.game_dir(id).join("saves/W/progress.txt")).unwrap(),
        "new"
    );
}

#[test]
fn a_failed_recovery_leaves_no_empty_installation() {
    let (_dir, state, id) = setup();
    world(&state, id, "W", "level");
    let saved = delete_instance(&state, id, true).unwrap().unwrap();
    std::fs::write(object_of(&state, &sha_of("level")), "LEVEL").unwrap();
    assert_eq!(
        restore(&state, &saved.id, false).unwrap_err().code,
        ErrorCode::HashMismatch
    );
    assert!(state.instance(id).is_none());
    assert!(!state.data_root().unwrap().instance_dir(id).exists());
    // A whole installation only goes back to its place: refused before anything.
    assert!(restore(&state, &saved.id, true).is_err());
    assert!(state.instance(id).is_none());
}

#[test]
fn one_world_that_fails_does_not_stop_the_others_after_play() {
    let (_dir, state, id) = setup();
    state
        .set_app_settings(request(SettingsPatch {
            backup_after_play: Some(true),
            ..SettingsPatch::default()
        }))
        .unwrap();
    let (bad, good) = ("broken-a", "good-w");
    let (bad_sha, good_sha, chunks_sha) = (sha_of(bad), sha_of(good), sha_of("chunks"));
    assert_ne!(bad_sha[..2], good_sha[..2]);
    assert_ne!(bad_sha[..2], chunks_sha[..2]);
    world(&state, id, "A", bad);
    world(&state, id, "W", good);
    // The folder A's first file goes into cannot be made.
    let objects = state.data_root().unwrap().path().join("backups/objects");
    std::fs::create_dir_all(&objects).unwrap();
    std::fs::write(objects.join(&bad_sha[..2]), "in the way").unwrap();
    after_play(&state, id, false);
    let made: Vec<_> = overview(&state)
        .unwrap()
        .backups
        .into_iter()
        .map(|b| b.scope)
        .collect();
    assert_eq!(made, [Scope::World { name: "W".into() }]);
}

#[test]
fn space_a_pin_keeps_is_not_promised() {
    let (_dir, state, id) = setup();
    world(&state, id, "W", "level");
    let manual = create(&state, id, Scope::Installation, Reason::Manual).unwrap();
    let store = Store::new(state.data_root().unwrap().path());
    let snapshot = store.load(&manual.id).unwrap();
    store.pin("synced", &snapshot).unwrap();
    delete_instance(&state, id, false).unwrap();
    let found = overview(&state).unwrap();
    assert_eq!(found.deleted_bytes.len(), 1);
    assert_eq!(found.deleted_bytes[0].bytes, 0);
    assert_eq!(found.deleted_total_bytes, 0);
}
