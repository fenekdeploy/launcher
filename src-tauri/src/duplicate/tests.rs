//! Duplicating installations through the application state.

use std::sync::Mutex;

use uuid::Uuid;

use super::*;
use crate::mods::content::{ContentLock, LockedItem};
use crate::state::NoopSink;
use crate::state::dto::{CreateInstancePayload, MutationRequest};
use crate::validation::MemoryPolicy;

fn request<T>(payload: T) -> MutationRequest<T> {
    MutationRequest {
        request_id: Uuid::new_v4().to_string(),
        payload,
    }
}

fn setup() -> (tempfile::TempDir, AppState, InstanceId, DataRoot) {
    let dir = tempfile::tempdir().unwrap();
    let state = AppState::initialize(
        DataRoot::new(dir.path().to_path_buf()),
        "test",
        MemoryPolicy::from_physical_bytes(16 << 30),
        Box::new(NoopSink),
    );
    let id = state
        .create_instance(request(CreateInstancePayload {
            liteloader: false,
            display_name: "Survival".into(),
            version_id: "1.21.1".into(),
            loader: None,
        }))
        .unwrap()
        .id;
    let root = state.data_root().unwrap();
    (dir, state, id, root)
}

fn write(path: &Path, text: &str) {
    fs::create_dir_all(path.parent().unwrap()).unwrap();
    fs::write(path, text).unwrap();
}

/// A game folder with a world, a screenshot, a catalog mod, an own mod, a
/// config, logs and crash reports.
fn fill(root: &DataRoot, id: InstanceId) {
    let game = root.game_dir(id);
    write(&game.join("saves/My World/level.dat"), "level");
    write(&game.join("saves/My World/region/r.0.0.mca"), "chunks");
    write(&game.join("screenshots/one.png"), "png");
    write(&game.join("mods/sodium.jar"), "catalog jar");
    write(&game.join("mods/mine.jar"), "own jar");
    write(&game.join("config/sodium.json"), "{}");
    write(&game.join("options.txt"), "fov:1.0");
    write(&game.join("logs/latest.log"), "log");
    write(&game.join("crash-reports/crash.txt"), "crash");
    write(&game.join("mods/.incoming-abc"), "half");
    let lock = ContentLock {
        schema_version: crate::storage::document::SCHEMA_VERSION,
        items: vec![LockedItem {
            path: "mods/sodium.jar".into(),
            sha256: "a".repeat(64),
            size: 11,
            project_id: "sodium".into(),
            version_id: "v1".into(),
            kind: "mod".into(),
            title: "Sodium".into(),
            version_number: "1".into(),
            published: 0,
            icon: None,
            dependency: false,
            requires: None,
            installed_at: 0,
            source: None,
            from: None,
            held_code: None,
        }],
        pack: None,
        published: Some("ourproject".into()),
        published_print: None,
        pinned: Vec::new(),
        walled: None,
        walled_for: Vec::new(),
    };
    crate::storage::document::save(
        &root.instance_dir(id).join("content.lock.json"),
        &lock,
        None,
    )
    .unwrap();
    write(&root.instance_dir(id).join("options.own.txt"), "own");
    write(
        &root
            .instance_dir(id)
            .join("gamepad.own/config__controlify.json"),
        "pad",
    );
    write(&root.instance_dir(id).join("keys.json"), "{}");
    write(&root.instance_dir(id).join("share.json"), "{}");
    write(&root.instance_dir(id).join("runs/x/out.log"), "run");
}

fn both() -> Choice {
    Choice {
        worlds: true,
        screenshots: true,
        select: true,
    }
}

fn duplicate(
    state: &AppState,
    id: InstanceId,
    name: &str,
    choice: Choice,
) -> LauncherResult<InstanceSummary> {
    run(state, id, name, choice, &CancelToken::new(), &|_| {})
}

#[test]
fn a_duplicate_is_a_new_selected_installation_with_the_chosen_parts() {
    let (_dir, state, id, root) = setup();
    fill(&root, id);
    state
        .update_instance(id, |i| {
            i.last_played_at = Some(Utc::now());
            i.notes = "my notes".into();
            i.group = "Tests".into();
            i.world_room = Some(Uuid::new_v4().to_string());
        })
        .unwrap();

    let made = duplicate(
        &state,
        id,
        "  Survival (duplicate) ",
        Choice {
            worlds: true,
            screenshots: false,
            select: true,
        },
    )
    .unwrap();
    assert_ne!(made.id, id);
    assert_eq!(made.display_name, "Survival (duplicate)");
    assert_eq!(state.settings().selected_instance_id, Some(made.id));
    assert!(state.activity().current().is_none(), "permit released");

    let record = state.instance(made.id).unwrap();
    assert_eq!(record.notes, "my notes");
    assert_eq!(record.group, "Tests");
    assert_eq!(record.version_id, "1.21.1");
    assert!(record.last_played_at.is_none());
    assert!(record.world_room.is_none());

    let game = root.game_dir(made.id);
    assert_eq!(
        fs::read_to_string(game.join("saves/My World/region/r.0.0.mca")).unwrap(),
        "chunks"
    );
    assert!(!game.join("screenshots").exists(), "screenshots not ticked");
    assert_eq!(
        fs::read_to_string(game.join("mods/mine.jar")).unwrap(),
        "own jar"
    );
    assert_eq!(
        fs::read_to_string(game.join("config/sodium.json")).unwrap(),
        "{}"
    );
    assert!(!game.join("logs").exists());
    assert!(!game.join("crash-reports").exists());
    assert!(!game.join("mods/.incoming-abc").exists());
    let dir = root.instance_dir(made.id);
    assert_eq!(
        fs::read_to_string(dir.join("options.own.txt")).unwrap(),
        "own"
    );
    // The gamepad mod's own files and the key conflicts said to be fine come too.
    assert_eq!(
        fs::read_to_string(dir.join("gamepad.own/config__controlify.json")).unwrap(),
        "pad"
    );
    assert_eq!(fs::read_to_string(dir.join("keys.json")).unwrap(), "{}");
    assert!(!dir.join("share.json").exists());
    assert!(!dir.join("runs").exists());
    // What the player published stays with the original.
    let lock = crate::mods::content::load_lock(&root, made.id);
    assert_eq!(lock.items.len(), 1);
    assert!(lock.published.is_none());
    assert!(
        crate::mods::content::load_lock(&root, id)
            .published
            .is_some()
    );

    // No staging folder is left, and the list reads the same after a restart.
    let names: Vec<String> = fs::read_dir(root.instances_dir())
        .unwrap()
        .filter_map(|e| e.ok()?.file_name().into_string().ok())
        .collect();
    assert!(names.iter().all(|n| !n.starts_with('.')), "{names:?}");
    drop(state);
    let again = AppState::initialize(
        DataRoot::new(root.path().to_path_buf()),
        "test",
        MemoryPolicy::from_physical_bytes(16 << 30),
        Box::new(NoopSink),
    );
    assert_eq!(
        again.instance(made.id).unwrap().display_name,
        "Survival (duplicate)"
    );
}

#[cfg(unix)]
#[test]
fn catalog_files_are_linked_and_changes_stay_in_one_installation() {
    use std::os::unix::fs::MetadataExt;
    let (_dir, state, id, root) = setup();
    fill(&root, id);
    let made = duplicate(&state, id, "Copy", both()).unwrap();
    let (a, b) = (root.game_dir(id), root.game_dir(made.id));
    let ino = |p: &Path| fs::metadata(p).unwrap().ino();
    assert_eq!(
        ino(&a.join("mods/sodium.jar")) == ino(&b.join("mods/sodium.jar")),
        crate::sandbox::LINKS_SHARED
    );
    assert_ne!(ino(&a.join("mods/mine.jar")), ino(&b.join("mods/mine.jar")));

    // An update puts a new file in place: the original keeps its own.
    let incoming = b.join("mods/.incoming-1");
    fs::write(&incoming, "new version").unwrap();
    fs::rename(&incoming, b.join("mods/sodium.jar")).unwrap();
    assert_eq!(
        fs::read_to_string(a.join("mods/sodium.jar")).unwrap(),
        "catalog jar"
    );
    // A world played in the duplicate does not change the original's.
    fs::write(b.join("saves/My World/level.dat"), "played").unwrap();
    assert_eq!(
        fs::read_to_string(a.join("saves/My World/level.dat")).unwrap(),
        "level"
    );
}

#[test]
fn a_duplicate_for_an_update_leaves_the_original_selected() {
    let (_dir, state, id, root) = setup();
    fill(&root, id);
    let quiet = Choice {
        select: false,
        ..both()
    };
    state
        .update_instance(id, |i| i.played_seconds = 7200)
        .unwrap();
    let made = duplicate(&state, id, "Test", quiet).unwrap();
    assert_eq!(state.settings().selected_instance_id, Some(id));
    // The hours played stay the original's alone.
    assert_eq!(state.instance(made.id).unwrap().played_seconds, 0);
    assert_eq!(state.instance(id).unwrap().played_seconds, 7200);
}

#[test]
fn the_preview_counts_worlds_screenshots_and_links() {
    let (_dir, state, id, root) = setup();
    fill(&root, id);
    write(&root.game_dir(id).join("saves/not a world/x"), "x");
    let found = preview(&state, id).unwrap();
    assert_eq!(found.worlds, 1);
    assert_eq!(
        found.world_bytes,
        ("level".len() + "chunks".len() + 1) as u64
    );
    assert_eq!(found.screenshots, 1);
    assert_eq!(found.screenshot_bytes, 3);
    let linked = if crate::sandbox::LINKS_SHARED {
        "catalog jar".len() as u64
    } else {
        0
    };
    assert_eq!(found.linked_bytes, linked);
    assert!(found.other_bytes >= ("own jar".len() + "{}".len() + "fov:1.0".len()) as u64);
}

#[test]
fn a_stop_leaves_nothing_behind() {
    let (_dir, state, id, root) = setup();
    fill(&root, id);
    let cancel = CancelToken::new();
    let seen = Mutex::new(Vec::new());
    cancel.cancel();
    let error = run(&state, id, "Copy", both(), &cancel, &|p| {
        seen.lock().unwrap().push(p.phase)
    })
    .unwrap_err();
    assert_eq!(error.code, ErrorCode::OperationCancelled);
    assert_eq!(state.instance_ids(), [id]);
    let left: Vec<_> = fs::read_dir(root.instances_dir()).unwrap().collect();
    assert_eq!(left.len(), 1, "only the original's folder");
    assert_eq!(seen.lock().unwrap().last(), Some(&"cancelled"));
    assert!(state.activity().current().is_none());
}

#[test]
fn a_left_staging_folder_is_removed_at_start() {
    let (_dir, state, _id, root) = setup();
    drop(state);
    let staging = root
        .instances_dir()
        .join(format!("{STAGING_PREFIX}{}", InstanceId::generate()));
    write(&staging.join("game/saves/w/level.dat"), "x");
    let _again = AppState::initialize(
        DataRoot::new(root.path().to_path_buf()),
        "test",
        MemoryPolicy::from_physical_bytes(16 << 30),
        Box::new(NoopSink),
    );
    assert!(!staging.exists());
}

#[test]
fn junk_names_and_busy_installations_are_refused() {
    let (_dir, state, id, root) = setup();
    fill(&root, id);
    for bad in ["", "   ", "a\u{0}b", &"x".repeat(200)] {
        let error = duplicate(&state, id, bad, both()).unwrap_err();
        assert_eq!(error.code, ErrorCode::InvalidInput, "{bad:?}");
    }
    // Text that looks like markup or a path is only a name.
    let made = duplicate(&state, id, "<img src=x> ../../etc", both()).unwrap();
    assert_eq!(made.display_name, "<img src=x> ../../etc");
    assert!(root.instance_dir(made.id).join("instance.json").is_file());

    // Another installation's game does not hold it, its own does.
    let other = state
        .activity()
        .try_acquire(OperationKind::Launch, Some(made.id), "other game")
        .unwrap();
    assert!(duplicate(&state, id, "Beside a game", both()).is_ok());
    drop(other);
    let _busy = state
        .activity()
        .try_acquire(OperationKind::Launch, Some(id), "game")
        .unwrap();
    let error = duplicate(&state, id, "Copy 2", both()).unwrap_err();
    assert_eq!(error.code, ErrorCode::InstanceBusy);

    let error = duplicate(&state, InstanceId::generate(), "Copy", both()).unwrap_err();
    assert_eq!(error.code, ErrorCode::InstanceNotFound);
}

#[cfg(unix)]
#[test]
fn links_are_never_followed_nor_copied() {
    let (dir, state, id, root) = setup();
    fill(&root, id);
    let outside = dir.path().join("outside");
    write(&outside.join("secret.txt"), "secret");
    let game = root.game_dir(id);
    std::os::unix::fs::symlink(&outside, game.join("saves/linked")).unwrap();
    std::os::unix::fs::symlink(outside.join("secret.txt"), game.join("config/secret.txt")).unwrap();
    let made = duplicate(&state, id, "Copy", both()).unwrap();
    let copy = root.game_dir(made.id);
    assert!(fs::symlink_metadata(copy.join("saves/linked")).is_err());
    assert!(fs::symlink_metadata(copy.join("config/secret.txt")).is_err());
    assert_eq!(
        fs::read_to_string(outside.join("secret.txt")).unwrap(),
        "secret"
    );
}

#[test]
fn too_deep_folders_are_refused() {
    let (_dir, state, id, root) = setup();
    let mut deep = root.game_dir(id).join("config");
    for _ in 0..=MAX_DEPTH {
        deep = deep.join("d");
    }
    fs::create_dir_all(&deep).unwrap();
    let error = duplicate(&state, id, "Copy", both()).unwrap_err();
    assert_eq!(error.code, ErrorCode::InvalidInput);
    assert_eq!(state.instance_ids(), [id]);
}

#[test]
fn the_install_lock_follows_the_new_id() {
    let (_dir, state, id, root) = setup();
    fill(&root, id);
    let lock = crate::storage::reconcile::tests::lock_for(&state.instance(id).unwrap());
    crate::storage::document::save(&root.install_lock(id), &lock, None).unwrap();
    let made = duplicate(&state, id, "Copy", both()).unwrap();
    let copied: InstallLock = match crate::storage::document::load_limited(
        &root.install_lock(made.id),
        None,
        crate::storage::document::MAX_LARGE_DOCUMENT_BYTES,
    )
    .unwrap()
    {
        crate::storage::document::Loaded::Valid(lock) => lock,
        other => panic!("{other:?}"),
    };
    assert_eq!(copied.instance_id, made.id);
}

#[test]
fn own_jar_mods_come_along() {
    let (dir, state, id, root) = setup();
    let source = dir.path().join("OptiFine.zip");
    {
        use std::io::Write as _;
        let mut zip = zip::ZipWriter::new(fs::File::create(&source).unwrap());
        zip.start_file("a.class", zip::write::SimpleFileOptions::default())
            .unwrap();
        zip.write_all(b"x").unwrap();
        zip.finish().unwrap();
    }
    let kept = crate::jar_mods::keep(&root, id, &source, "OptiFine.zip").unwrap();
    state
        .try_update_instance(id, |i| crate::jar_mods::add(&mut i.jar_mods, kept.clone()))
        .unwrap();
    let made = duplicate(&state, id, "Copy", both()).unwrap();
    assert_eq!(
        state.instance(made.id).unwrap().jar_mods,
        std::slice::from_ref(&kept)
    );
    assert_eq!(
        fs::read(crate::jar_mods::file_path(&root, made.id, &kept.sha1)).unwrap(),
        fs::read(&source).unwrap()
    );
}

/// Sizes a game in the sandbox set on sparse files never wrap the space needed below
/// what the disk must hold: the sum stops at the largest number, which no check passes.
#[test]
fn sizes_near_the_largest_never_wrap_the_space_needed() {
    let entry = |size| Entry {
        relative: PathBuf::from("big"),
        dir: false,
        size,
        way: Way::Copy,
        part: Part::Other,
    };
    let plan = Plan {
        entries: vec![entry(u64::MAX / 2), entry(u64::MAX / 2), entry(10)],
        skipped: 0,
    };
    assert_eq!(plan.bytes(), u64::MAX);
    assert!(!crate::worlds::safety::enough_space(
        Some(1 << 60),
        plan.bytes()
    ));
    let plan = Plan {
        entries: vec![entry(3), entry(4)],
        skipped: 0,
    };
    assert_eq!(plan.bytes(), 7);
}
