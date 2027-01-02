use super::*;
use crate::storage::document::SCHEMA_VERSION;
use crate::storage::models::{InstallationHealth, Resolution};

fn root() -> (tempfile::TempDir, DataRoot) {
    let dir = tempfile::tempdir().unwrap();
    let root = DataRoot::new(dir.path().to_path_buf()).unwrap();
    (dir, root)
}

/// A world whose server has run once: its save holds a few files.
fn played(root: &DataRoot) -> WorldFile {
    let world = world::create(root, "Our base", "1.21.1", WorldSettings::default()).unwrap();
    let save = save_dir(root, world.id);
    fs::create_dir_all(save.join("region")).unwrap();
    fs::write(save.join("level.dat"), b"level one").unwrap();
    fs::write(save.join("region/r.0.0.mca"), vec![7u8; 10_000]).unwrap();
    world
}

fn read(path: &Path) -> Vec<u8> {
    fs::read(path).unwrap()
}

fn instance(id: InstanceId, loader: Option<crate::loader::LoaderChoice>) -> InstanceFile {
    InstanceFile {
        schema_version: SCHEMA_VERSION,
        id,
        display_name: "Survival".into(),
        version_id: "1.21.1".into(),
        manifest_sha1: None,
        created_at: Utc::now(),
        last_played_at: None,
        played_seconds: 0,
        max_heap_mib: 4096,
        memory_auto: false,
        resolution: Resolution::default(),
        health: InstallationHealth::Ready,
        last_result: None,
        java: None,
        loader,
        jar_mods: Vec::new(),
        liteloader: None,
        notes: String::new(),
        java_provider: None,
        custom_java: None,
        java_major: None,
        smooth: None,
        smooth_declined: false,
        gamepad: None,
        rtx: None,
        frames: None,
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
        frames_resolution: None,
        zink: false,
        phone_renderer: Default::default(),
        retina_off: false,
    }
}

#[test]
fn space_is_checked_with_a_margin() {
    assert!(enough_space(None, u64::MAX));
    assert!(enough_space(Some(SPACE_MARGIN + 10), 10));
    assert!(!enough_space(Some(SPACE_MARGIN + 9), 10));
    assert!(!enough_space(Some(0), u64::MAX));
}

#[test]
fn a_restore_backs_up_the_current_save_first() {
    let (_dir, root) = root();
    let world = played(&root);
    let save = save_dir(&root, world.id);
    let first = backup(&root, world.id, Reason::Manual).unwrap().unwrap();
    assert_eq!(first.file_count, 2);

    fs::write(save.join("level.dat"), b"level two").unwrap();
    // A backup reuses a file of the same size and time; written in the backup's own
    // millisecond, "level two" (as long as "level one") would read as unchanged.
    fs::File::options()
        .write(true)
        .open(save.join("level.dat"))
        .unwrap()
        .set_modified(std::time::SystemTime::now() + std::time::Duration::from_secs(2))
        .unwrap();
    fs::remove_file(save.join("region/r.0.0.mca")).unwrap();
    restore(&root, world.id, &first.id).unwrap();
    assert_eq!(read(&save.join("level.dat")), b"level one");
    assert_eq!(read(&save.join("region/r.0.0.mca")).len(), 10_000);

    let reasons: Vec<Reason> = list(&root, world.id).iter().map(|b| b.reason).collect();
    assert_eq!(reasons, [Reason::BeforeRestore, Reason::Manual]);
    // What the restore replaced can come back too.
    let before = &list(&root, world.id)[0];
    restore(&root, world.id, &before.id).unwrap();
    assert_eq!(read(&save.join("level.dat")), b"level two");
    assert!(!save.join("region/r.0.0.mca").exists());
    assert!(world::load(&root, world.id).unwrap().mutation.is_none());
    // Nothing staged is left beside the save.
    let names: Vec<String> = fs::read_dir(root.world_server_dir(world.id))
        .unwrap()
        .map(|e| e.unwrap().file_name().to_string_lossy().into_owned())
        .collect();
    assert_eq!(names, [SAVE]);
}

#[test]
fn a_backup_while_hosting_leaves_the_servers_lock_and_its_record_alone() {
    let (_dir, root) = root();
    let world = played(&root);
    let save = save_dir(&root, world.id);
    fs::write(save.join("session.lock"), b"held by the server").unwrap();
    let mut hosted = world::load(&root, world.id).unwrap();
    hosted.mutation = Some(Mutation {
        kind: MutationKind::Host,
        operation_id: "run-1".into(),
        started_at: Utc::now(),
    });
    let after_play = backup(&root, world.id, Reason::AfterPlay).unwrap().unwrap();
    world::save(&root, &hosted).unwrap();
    fs::write(save.join("level.dat"), b"level one!").unwrap();
    let made = backup_while_hosting(&root, world.id).unwrap().unwrap();
    assert_eq!(made.file_count, 2, "level.dat and the region, no lock");
    assert_eq!(made.reason, Reason::WhilePlaying);
    // Unchanged since: none.
    assert!(backup_while_hosting(&root, world.id).unwrap().is_none());
    assert_eq!(
        world::load(&root, world.id)
            .unwrap()
            .mutation
            .map(|m| m.kind),
        Some(MutationKind::Host)
    );
    // Restored later, the world comes back without the lock.
    fs::write(save.join("level.dat"), b"level two").unwrap();
    fs::remove_file(save.join("session.lock")).unwrap();
    hosted.mutation = None;
    world::save(&root, &hosted).unwrap();
    restore(&root, world.id, &made.id).unwrap();
    assert_eq!(read(&save.join("level.dat")), b"level one!");
    assert!(!save.join("session.lock").exists());

    // A day of them is kept, apart from the backups after play.
    for round in 0..20u8 {
        fs::write(save.join("stats.json"), vec![b'x'; usize::from(round) + 1]).unwrap();
        backup_while_hosting(&root, world.id).unwrap().unwrap();
    }
    let all = list(&root, world.id);
    assert_eq!(
        all.iter()
            .filter(|b| b.reason == Reason::WhilePlaying)
            .count(),
        KEEP_WHILE_PLAYING
    );
    assert!(all.iter().any(|b| b.id == after_play.id));

    // A world never played has nothing to back up.
    let fresh = world::create(&root, "New", "1.21.1", WorldSettings::default()).unwrap();
    assert!(backup_while_hosting(&root, fresh.id).unwrap().is_none());
}

#[test]
fn backups_after_play_skip_an_unchanged_world_and_keep_ten() {
    let (_dir, root) = root();
    let world = played(&root);
    let save = save_dir(&root, world.id);
    assert!(
        backup(&root, world.id, Reason::AfterPlay)
            .unwrap()
            .is_some()
    );
    assert!(
        backup(&root, world.id, Reason::AfterPlay)
            .unwrap()
            .is_none()
    );
    for round in 0..12u8 {
        fs::write(save.join("level.dat"), [round; 3]).unwrap();
        // A different size, so the change shows without waiting for the clock.
        fs::write(save.join("stats.json"), vec![b'x'; usize::from(round) + 1]).unwrap();
        backup(&root, world.id, Reason::AfterPlay).unwrap().unwrap();
    }
    let manual = backup(&root, world.id, Reason::Manual).unwrap().unwrap();
    let all = list(&root, world.id);
    assert_eq!(
        all.iter().filter(|b| b.reason == Reason::AfterPlay).count(),
        KEEP_AFTER_PLAY
    );
    assert!(all.iter().any(|b| b.id == manual.id));
}

#[test]
fn a_forgotten_world_leaves_no_files_and_no_backups_but_others_stay() {
    let (_dir, root) = root();
    let gone = played(&root);
    let kept = played(&root);
    backup(&root, gone.id, Reason::Manual).unwrap().unwrap();
    fs::write(save_dir(&root, kept.id).join("level.dat"), b"level two").unwrap();
    let other = backup(&root, kept.id, Reason::Manual).unwrap().unwrap();
    forget(&root, gone.id).unwrap();
    assert!(!root.world_dir(gone.id).exists());
    assert!(list(&root, gone.id).is_empty());
    assert_eq!(list(&root, kept.id)[0].id, other.id);
    assert!(save_dir(&root, kept.id).join("level.dat").is_file());
    // The other world's backup still restores: its objects stayed.
    restore(&root, kept.id, &other.id).unwrap();
    assert_eq!(
        read(&save_dir(&root, kept.id).join("level.dat")),
        b"level two"
    );
    // Again: nothing left, nothing fails.
    forget(&root, gone.id).unwrap();
}

#[test]
fn a_world_never_played_has_nothing_to_back_up() {
    let (_dir, root) = root();
    let world = world::create(&root, "New", "1.21.1", WorldSettings::default()).unwrap();
    assert!(backup(&root, world.id, Reason::Manual).is_err());
    assert!(world::load(&root, world.id).unwrap().mutation.is_none());
}

#[test]
fn a_damaged_backup_leaves_the_world_as_it_was() {
    let (_dir, root) = root();
    let world = played(&root);
    let save = save_dir(&root, world.id);
    let first = backup(&root, world.id, Reason::Manual).unwrap().unwrap();
    fs::write(save.join("level.dat"), b"level now").unwrap();
    for prefix in fs::read_dir(root.world_backups_dir().join("objects")).unwrap() {
        for object in fs::read_dir(prefix.unwrap().path()).unwrap() {
            fs::write(object.unwrap().path(), b"junk").unwrap();
        }
    }
    let error = restore(&root, world.id, &first.id).unwrap_err();
    assert_eq!(error.code, ErrorCode::HashMismatch);
    assert_eq!(read(&save.join("level.dat")), b"level now");
    assert!(world::load(&root, world.id).unwrap().mutation.is_none());
}

#[test]
fn a_backup_of_another_world_or_junk_is_refused() {
    let (_dir, root) = root();
    let ours = played(&root);
    let theirs = played(&root);
    let their_backup = backup(&root, theirs.id, Reason::Manual).unwrap().unwrap();
    assert!(restore(&root, ours.id, &their_backup.id).is_err());
    for junk in [
        "",
        "../../objects",
        "not-a-uuid",
        "7f1d3b8e-2c4a-4f7e-9b1a-0c2d3e4f5a6b",
    ] {
        assert!(restore(&root, ours.id, junk).is_err(), "{junk}");
    }
}

#[test]
fn an_interrupted_restore_puts_the_world_back() {
    let (_dir, root) = root();
    let mut world = played(&root);
    let server = root.world_server_dir(world.id);
    // Cut between moving the save aside and moving the restored one in.
    fs::rename(
        server.join(SAVE),
        server.join(format!("{SAVE}.replaced-abc")),
    )
    .unwrap();
    fs::create_dir_all(server.join(format!("{SAVE}.restoring-abc"))).unwrap();
    world.mutation = Some(Mutation {
        kind: MutationKind::Restore,
        operation_id: "op".into(),
        started_at: Utc::now(),
    });
    world::save(&root, &world).unwrap();

    assert!(recover(&root, &mut world).unwrap());
    assert_eq!(read(&server.join(SAVE).join("level.dat")), b"level one");
    assert!(!server.join(format!("{SAVE}.restoring-abc")).exists());
    assert!(!server.join(format!("{SAVE}.replaced-abc")).exists());
    assert!(world::load(&root, world.id).unwrap().mutation.is_none());

    // Cut after the swap: the restored save stays, the old one goes.
    fs::create_dir_all(server.join(format!("{SAVE}.replaced-def"))).unwrap();
    world.mutation = Some(Mutation {
        kind: MutationKind::Restore,
        operation_id: "op".into(),
        started_at: Utc::now(),
    });
    assert!(recover(&root, &mut world).unwrap());
    assert_eq!(read(&server.join(SAVE).join("level.dat")), b"level one");
    assert!(!server.join(format!("{SAVE}.replaced-def")).exists());
}

#[test]
fn an_interrupted_import_leaves_no_world_and_hosting_marks_stay() {
    let (_dir, root) = root();
    let mut world = world::create(&root, "Half", "1.21.1", WorldSettings::default()).unwrap();
    fs::create_dir_all(
        root.world_server_dir(world.id)
            .join(format!("{SAVE}.importing-x")),
    )
    .unwrap();
    world.mutation = Some(Mutation {
        kind: MutationKind::Import,
        operation_id: "op".into(),
        started_at: Utc::now(),
    });
    world::save(&root, &world).unwrap();
    assert!(!recover(&root, &mut world).unwrap());
    assert!(!root.world_dir(world.id).exists());

    // A hosting mark is the host's to read, not this module's.
    let mut hosted = played(&root);
    hosted.mutation = Some(Mutation {
        kind: MutationKind::Host,
        operation_id: "op".into(),
        started_at: Utc::now(),
    });
    world::save(&root, &hosted).unwrap();
    assert!(recover(&root, &mut hosted).unwrap());
    assert!(world::load(&root, hosted.id).unwrap().mutation.is_some());
}

#[test]
fn an_import_copies_the_world_and_leaves_the_original() {
    let (_dir, root) = root();
    let id = InstanceId::generate();
    let source = root.game_dir(id).join("saves").join("Home");
    fs::create_dir_all(source.join("region")).unwrap();
    fs::write(source.join("level.dat"), b"home").unwrap();
    fs::write(source.join("region/r.0.0.mca"), vec![1u8; 4096]).unwrap();
    fs::write(source.join("session.lock"), b"lock").unwrap();
    fs::create_dir_all(root.game_dir(id).join("saves").join("Notes")).unwrap();
    let survival = instance(id, None);

    let found = importable(&root, std::slice::from_ref(&survival));
    assert_eq!(found.len(), 1);
    assert_eq!(found[0].saves, ["Home"]);
    // Its files: level.dat, the region and the lock.
    assert_eq!(found[0].sizes, [Some(4 + 4096 + 4)]);
    assert_eq!(found[0].icons, [None]);

    let world = import(&root, &survival, "Home", "Home together").unwrap();
    assert_eq!(world.name, "Home together");
    assert_eq!(world.minecraft, "1.21.1");
    assert!(world.mutation.is_none());
    let save = save_dir(&root, world.id);
    assert_eq!(read(&save.join("level.dat")), b"home");
    assert_eq!(read(&save.join("region/r.0.0.mca")).len(), 4096);
    assert!(!save.join("session.lock").exists());
    assert_eq!(read(&source.join("level.dat")), b"home");
    assert!(source.join("session.lock").exists());

    // Not a world, a path out of saves.
    assert!(import(&root, &survival, "Notes", "x").is_err());
    for junk in ["../Home", "..", "", "a/b", " Home"] {
        assert!(import(&root, &survival, junk, "x").is_err(), "{junk:?}");
    }
    // Only the one world was made.
    assert_eq!(world::list(&root).len(), 1);

    // An installation with a loader worlds with mods run is listed with it;
    // another loader, or a release older than its servers, is not (W12).
    let loader = |kind, version: &str| {
        Some(crate::loader::LoaderChoice {
            kind,
            version: version.into(),
        })
    };
    let fabric = instance(id, loader(crate::loader::LoaderKind::Fabric, "0.17.2"));
    let found = importable(&root, std::slice::from_ref(&fabric));
    assert_eq!(found.len(), 1);
    assert_eq!(found[0].loader, fabric.loader);
    let optifine = instance(
        id,
        loader(crate::loader::LoaderKind::OptiFine, "1.20.1_HD_U_I6"),
    );
    assert!(importable(&root, &[optifine]).is_empty());
    let mut old = fabric.clone();
    old.version_id = "1.13.2".into();
    assert!(importable(&root, &[old]).is_empty());
}

#[test]
fn a_saves_size_counts_its_files_within_a_bound() {
    let dir = tempfile::tempdir().unwrap();
    let save = dir.path().join("Home");
    fs::create_dir_all(save.join("region/deep")).unwrap();
    fs::write(save.join("level.dat"), [0u8; 10]).unwrap();
    fs::write(save.join("region/r.0.0.mca"), [0u8; 100]).unwrap();
    fs::write(save.join("region/deep/x"), [0u8; 1000]).unwrap();
    let outside = dir.path().join("outside");
    fs::write(&outside, vec![0u8; 50_000]).unwrap();
    #[cfg(unix)]
    {
        // Links are not followed, to a file or a folder.
        std::os::unix::fs::symlink(&outside, save.join("link")).unwrap();
        std::os::unix::fs::symlink(dir.path(), save.join("loop")).unwrap();
    }
    assert_eq!(super::save_bytes(&save, 100), Some(1110));
    // Too many entries to count, or none to read.
    assert_eq!(super::save_bytes(&save, 3), None);
    assert_eq!(super::save_bytes(&dir.path().join("missing"), 100), None);
}

#[test]
fn an_export_holds_the_manifest_and_the_save_only() {
    let (dir, root) = root();
    let world = played(&root);
    let server = root.world_server_dir(world.id);
    fs::write(server.join("server.properties"), b"rcon.password=secret").unwrap();
    fs::write(save_dir(&root, world.id).join("session.lock"), b"lock").unwrap();
    let out = dir.path().join("out");
    fs::create_dir_all(&out).unwrap();
    let destination = out.join("Our base.zip");
    assert!(export(&root, world.id, &destination).unwrap() > 0);

    let mut zip = zip::ZipArchive::new(fs::File::open(&destination).unwrap()).unwrap();
    let mut names: Vec<String> = (0..zip.len())
        .map(|i| zip.by_index(i).unwrap().name().unwrap().into_owned())
        .collect();
    names.sort();
    assert_eq!(
        names,
        ["manifest.json", "world/level.dat", "world/region/r.0.0.mca"]
    );
    let mut manifest = String::new();
    zip.by_name("manifest.json")
        .unwrap()
        .read_to_string(&mut manifest)
        .unwrap();
    let manifest: serde_json::Value = serde_json::from_str(&manifest).unwrap();
    assert_eq!(manifest["format"], FORMAT);
    assert_eq!(manifest["name"], "Our base");
    assert!(
        !manifest
            .to_string()
            .contains(dir.path().to_string_lossy().as_ref())
    );
    // Only the finished zip is in the folder.
    assert_eq!(fs::read_dir(&out).unwrap().count(), 1);
    // No folder to write to: nothing is written.
    assert!(export(&root, world.id, &dir.path().join("missing/x.zip")).is_err());
}

#[test]
fn a_deleted_rooms_world_is_kept_as_a_zip_that_outlives_the_world() {
    let (_dir, root) = root();
    let world = played(&root);
    let first = keep_final(&root, world.id).unwrap().unwrap();
    let day = Utc::now().format("%Y-%m-%d").to_string();
    assert_eq!(first.parent().unwrap(), root.deleted_worlds_dir());
    assert_eq!(
        first.file_name().unwrap().to_str().unwrap(),
        format!("Our base {day}.zip")
    );
    // The same name the same day: a second file, the first stays.
    let second = keep_final(&root, world.id).unwrap().unwrap();
    assert_eq!(
        second.file_name().unwrap().to_str().unwrap(),
        format!("Our base {day} (2).zip")
    );
    forget(&root, world.id).unwrap();
    let mut zip = zip::ZipArchive::new(fs::File::open(&first).unwrap()).unwrap();
    let mut level = Vec::new();
    zip.by_name("world/level.dat")
        .unwrap()
        .read_to_end(&mut level)
        .unwrap();
    assert_eq!(level, b"level one");
    assert!(second.is_file());
    // The folder is no world: the list passes it by.
    assert!(world::trials(&root).is_empty());
    // A world never played has nothing to keep.
    let new = world::create(&root, "New", "1.21.1", WorldSettings::default()).unwrap();
    assert_eq!(keep_final(&root, new.id).unwrap(), None);
    // A name unfit for a file stays inside the folder.
    let odd = world::create(&root, "../../x", "1.21.1", WorldSettings::default());
    if let Ok(odd) = odd {
        fs::create_dir_all(save_dir(&root, odd.id)).unwrap();
        fs::write(save_dir(&root, odd.id).join("level.dat"), b"odd").unwrap();
        let kept = keep_final(&root, odd.id).unwrap().unwrap();
        assert_eq!(kept.parent().unwrap(), root.deleted_worlds_dir());
    }
}

/// A PNG of `width`×`height` grey pixels with a text chunk.
fn png_icon(width: u32, height: u32) -> Vec<u8> {
    let mut out = Vec::new();
    let mut encoder = png::Encoder::new(&mut out, width, height);
    encoder.set_color(png::ColorType::Grayscale);
    encoder.set_depth(png::BitDepth::Eight);
    encoder
        .add_text_chunk("Comment".into(), "<script>alert(1)</script>".into())
        .unwrap();
    let mut writer = encoder.write_header().unwrap();
    writer
        .write_image_data(&vec![128u8; (width * height) as usize])
        .unwrap();
    writer.finish().unwrap();
    out
}

#[test]
fn a_save_icon_is_its_pixels_again_or_nothing() {
    use base64::Engine as _;
    let dir = tempfile::tempdir().unwrap();
    let save = &dir.path().join("saves/W");
    fs::create_dir_all(save).unwrap();
    assert_eq!(save_icon(save), None);

    fs::write(save.join("icon.png"), png_icon(2, 3)).unwrap();
    let url = save_icon(save).unwrap();
    let data = url.strip_prefix("data:image/png;base64,").unwrap();
    let bytes = base64::engine::general_purpose::STANDARD
        .decode(data)
        .unwrap();
    let mut reader = png::Decoder::new(std::io::Cursor::new(bytes))
        .read_info()
        .unwrap();
    let mut pixels = vec![0; reader.output_buffer_size().unwrap()];
    let info = reader.next_frame(&mut pixels).unwrap();
    assert_eq!((info.width, info.height), (2, 3));
    assert_eq!(info.color_type, png::ColorType::Rgba);
    assert_eq!(&pixels[..4], [128, 128, 128, 255]);
    // Only the pixels: the text chunk is gone.
    assert!(reader.info().uncompressed_latin1_text.is_empty());

    // Junk, a too large picture, a too large file, a folder.
    fs::write(save.join("icon.png"), b"<script>alert(1)</script>").unwrap();
    assert_eq!(save_icon(save), None);
    fs::write(save.join("icon.png"), png_icon(257, 1)).unwrap();
    assert_eq!(save_icon(save), None);
    let mut big = png_icon(1, 1);
    big.resize(300 * 1024, 0);
    fs::write(save.join("icon.png"), big).unwrap();
    assert_eq!(save_icon(save), None);
    fs::remove_file(save.join("icon.png")).unwrap();
    fs::create_dir(save.join("icon.png")).unwrap();
    assert_eq!(save_icon(save), None);
    // A link to a good icon elsewhere, or a pipe that never answers, is
    // nothing, at once.
    #[cfg(unix)]
    {
        fs::remove_dir(save.join("icon.png")).unwrap();
        let outside = dir.path().join("outside.png");
        fs::write(&outside, png_icon(2, 3)).unwrap();
        std::os::unix::fs::symlink(&outside, save.join("icon.png")).unwrap();
        assert_eq!(save_icon(save), None);
        fs::remove_file(save.join("icon.png")).unwrap();
        crate::test_script::fifo(save.join("icon.png"));
        assert_eq!(save_icon(save), None);
    }
}

#[test]
fn a_save_is_copied_into_another_installation_as_a_real_copy() {
    let (_dir, root) = root();
    let (from, to) = (InstanceId::generate(), InstanceId::generate());
    let save = root.game_dir(from).join("saves").join("Base");
    fs::create_dir_all(save.join("region")).unwrap();
    fs::write(save.join("level.dat"), b"level").unwrap();
    fs::write(save.join("region/r.0.0.mca"), vec![3u8; 5000]).unwrap();
    fs::write(save.join("session.lock"), b"lock").unwrap();
    assert_eq!(copy_save(&root, from, "Base", to).unwrap(), "Base");
    // A second copy takes the next free name.
    assert_eq!(copy_save(&root, from, "Base", to).unwrap(), "Base (2)");
    let copy = root.game_dir(to).join("saves").join("Base");
    assert_eq!(read(&copy.join("region/r.0.0.mca")), vec![3u8; 5000]);
    assert!(!copy.join("session.lock").exists());
    // Writing the copy leaves the original as it was: no hard links.
    fs::write(copy.join("region/r.0.0.mca"), b"changed").unwrap();
    assert_eq!(read(&save.join("region/r.0.0.mca")), vec![3u8; 5000]);
    // Nothing is left half-written beside the saves.
    let names: Vec<_> = fs::read_dir(root.game_dir(to).join("saves"))
        .unwrap()
        .map(|e| e.unwrap().file_name().into_string().unwrap())
        .collect();
    assert!(names.iter().all(|n| !n.starts_with('.')));
}

#[test]
fn a_save_copy_refuses_junk_names_and_non_worlds() {
    let (_dir, root) = root();
    let (from, to) = (InstanceId::generate(), InstanceId::generate());
    let saves = root.game_dir(from).join("saves");
    fs::create_dir_all(saves.join("Empty")).unwrap();
    for bad in ["", "..", "../x", "a/b", "a\\b", "C:x", " lead", "nul\0"] {
        assert!(copy_save(&root, from, bad, to).is_err(), "{bad:?}");
    }
    assert!(copy_save(&root, from, "Empty", to).is_err());
    assert!(copy_save(&root, from, "Missing", to).is_err());
    assert!(copy_save(&root, from, "Empty", from).is_err());
    #[cfg(unix)]
    {
        let elsewhere = root.path().join("elsewhere");
        fs::create_dir_all(&elsewhere).unwrap();
        fs::write(elsewhere.join("level.dat"), b"x").unwrap();
        std::os::unix::fs::symlink(&elsewhere, saves.join("Linked")).unwrap();
        assert!(copy_save(&root, from, "Linked", to).is_err());
    }
}

/// A game in the sandbox may leave its `saves` folder as a link to another
/// folder of worlds: neither a copy nor an import reads through it.
#[cfg(unix)]
#[test]
fn a_link_left_for_the_saves_folder_is_never_copied_from() {
    let (_dir, root) = root();
    let (from, to) = (InstanceId::generate(), InstanceId::generate());
    let elsewhere = root.path().join("elsewhere");
    fs::create_dir_all(elsewhere.join("W")).unwrap();
    fs::write(elsewhere.join("W/level.dat"), b"x").unwrap();
    fs::write(elsewhere.join("W/marker.txt"), b"theirs").unwrap();
    fs::create_dir_all(root.game_dir(from)).unwrap();
    std::os::unix::fs::symlink(&elsewhere, root.game_dir(from).join("saves")).unwrap();
    assert!(copy_save(&root, from, "W", to).is_err());
    assert!(!root.game_dir(to).join("saves/W").exists());
    assert!(import(&root, &instance(from, None), "W", "x").is_err());
    assert!(world::list(&root).is_empty());
}

/// A server in the sandbox may put a link in place of its world: no backup, export or
/// restore goes through it, so nothing outside comes into a backup.
#[cfg(unix)]
#[test]
fn a_linked_save_is_never_backed_up_or_restored() {
    let (_dir, root) = root();
    let world = played(&root);
    let kept = backup(&root, world.id, Reason::Manual).unwrap().unwrap();
    let outside = tempfile::tempdir().unwrap();
    fs::write(outside.path().join("level.dat"), b"theirs").unwrap();
    let save = save_dir(&root, world.id);
    fs::remove_dir_all(&save).unwrap();
    std::os::unix::fs::symlink(outside.path(), &save).unwrap();
    assert!(!super::played(&root, world.id));
    assert!(backup(&root, world.id, Reason::AfterPlay).is_err());
    assert!(backup_while_hosting(&root, world.id).unwrap().is_none());
    assert!(keep_final(&root, world.id).unwrap().is_none());
    let to = tempfile::tempdir().unwrap();
    assert!(export(&root, world.id, &to.path().join("w.zip")).is_err());
    assert!(restore(&root, world.id, &kept.id).is_err());
    assert_eq!(read(&outside.path().join("level.dat")), b"theirs");
    assert_eq!(fs::read_dir(outside.path()).unwrap().count(), 1);
}

#[test]
fn a_restored_save_gets_back_who_played_its_player_files() {
    let (_dir, root) = root();
    let world = played(&root);
    let save = save_dir(&root, world.id);
    fs::create_dir_all(save.join("playerdata")).unwrap();
    let account = "b".repeat(32);
    let alex = crate::worlds::identity::Nick::parse("Alex").unwrap();
    let steve = crate::worlds::identity::Nick::parse("Steve").unwrap();
    super::super::players::admitted(&root, world.id, &account, &alex, 1).unwrap();
    let before = super::super::players::record(&root, world.id).unwrap();
    let first = backup(&root, world.id, Reason::Manual).unwrap().unwrap();

    // The member comes back under another nick; their files move with them.
    super::super::players::admitted(&root, world.id, &account, &steve, 2).unwrap();
    assert_ne!(
        super::super::players::record(&root, world.id).unwrap(),
        before
    );
    fs::write(save.join("level.dat"), b"level two").unwrap();
    restore(&root, world.id, &first.id).unwrap();
    // The save is back under the old nick, and so is the record of whose it is.
    assert_eq!(
        super::super::players::record(&root, world.id).unwrap(),
        before
    );
}
