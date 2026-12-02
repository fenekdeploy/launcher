use super::*;

const ID: &str = "0b1e5c1a-7e0f-4b8e-9d5c-2f3a4b5c6d7e";

fn id() -> InstanceId {
    ID.parse().unwrap()
}

/// A Steam folder with one signed-in account (number 40) and a file of the player's.
fn steam() -> (tempfile::TempDir, Place, PathBuf) {
    let dir = tempfile::tempdir().unwrap();
    let root = dir.path().join("Steam");
    std::fs::create_dir_all(root.join("config")).unwrap();
    std::fs::create_dir_all(root.join("userdata/40/config")).unwrap();
    std::fs::write(
        root.join("config/loginusers.vdf"),
        r#""users"
{
	"76561197960265768"
	{
		"AccountName"		"me"
		"MostRecent"		"1"
	}
	"76561197960265769"
	{
		"AccountName"		"other"
		"MostRecent"		"0"
	}
}"#,
    )
    .unwrap();
    let place = place_in(&root).unwrap();
    let program = dir.path().join("Launcher.AppImage");
    std::fs::write(&program, b"ELF").unwrap();
    (dir, place, program)
}

/// The player's own non-Steam game, as Steam writes it.
fn players_file(place: &Place) -> Vec<u8> {
    let mut top = empty();
    entries(&mut top).unwrap().push((
        b"0".to_vec(),
        Value::Map(vec![
            (b"appid".to_vec(), Value::Int(0x8000_0001)),
            (b"AppName".to_vec(), Value::str("Emulator")),
            (b"Exe".to_vec(), Value::str("\"/usr/bin/emu\"")),
            (b"LaunchOptions".to_vec(), Value::str("--from steam")),
            (b"Weight".to_vec(), Value::Raw(0x03, vec![0, 0, 192, 63])),
        ]),
    ));
    let bytes = vdf::write_binary(&top).unwrap();
    std::fs::write(place.shortcuts(), &bytes).unwrap();
    bytes
}

fn add<'a>(target: Target, name: &'a str, covers: &'a Covers) -> Change<'a> {
    Change::Add {
        target,
        name,
        covers,
    }
}

fn png_of(width: u32, height: u32) -> Vec<u8> {
    let mut out = Vec::new();
    let mut encoder = png::Encoder::new(&mut out, width, height);
    encoder.set_color(png::ColorType::Rgba);
    encoder.set_depth(png::BitDepth::Eight);
    let mut writer = encoder.write_header().unwrap();
    writer
        .write_image_data(&vec![90; (width * height * 4) as usize])
        .unwrap();
    writer.finish().unwrap();
    out
}

#[test]
fn the_account_is_the_one_signed_in_last() {
    let (_dir, place, _) = steam();
    assert!(place.config.ends_with("userdata/40/config"));
    // Junk ids and a missing folder give no place.
    let dir = tempfile::tempdir().unwrap();
    let root = dir.path();
    std::fs::create_dir_all(root.join("config")).unwrap();
    for users in [
        r#""users" { "123" { "MostRecent" "1" } }"#,
        r#""users" { "x7656" { "MostRecent" "1" } }"#,
        r#""users" { "99999999999999999999999" { "MostRecent" "1" } }"#,
        r#""users" { "76561197960265768" { "MostRecent" "1" } }"#,
        "junk {",
    ] {
        std::fs::write(root.join("config/loginusers.vdf"), users).unwrap();
        assert_eq!(place_in(root), None, "{users}");
    }
}

#[test]
fn a_tile_is_added_beside_the_players_games_and_updated_in_place() {
    let (_dir, place, program) = steam();
    let before = players_file(&place);
    let none = Covers::default();
    assert_eq!(
        change_at(
            &place,
            &program,
            &add(Target::Instance(id()), "Survival", &none)
        ),
        Outcome::Done
    );
    // The old file is kept beside.
    assert_eq!(
        std::fs::read(place.shortcuts().with_extension("vdf.bak")).unwrap(),
        before
    );
    let top = read_file(&place.shortcuts()).unwrap();
    let Some(Value::Map(items)) = top.get("shortcuts") else {
        panic!()
    };
    assert_eq!(items.len(), 2);
    // The player's entry is untouched, though its options look like ours: its program is
    // not this launcher and is not gone either.
    let theirs = &items[0].1;
    assert_eq!(theirs.text("AppName"), Some("Emulator"));
    assert_eq!(
        theirs.get("Weight"),
        Some(&Value::Raw(0x03, vec![0, 0, 192, 63]))
    );
    let ours_entry = &items[1].1;
    assert_eq!(items[1].0, b"1");
    assert_eq!(ours_entry.text("AppName"), Some("Survival"));
    let exe = format!("\"{}\"", program.display());
    assert_eq!(ours_entry.text("Exe"), Some(exe.as_str()));
    assert_eq!(
        ours_entry.text("LaunchOptions"),
        Some(format!("--from steam --instance {ID}").as_str())
    );
    let app = ours_entry.int("appid").unwrap();
    assert_eq!(app, app_id(&exe, "Survival"));
    assert!(app & 0x8000_0000 != 0);
    // Added again under a new name: the same entry, the same id.
    change_at(
        &place,
        &program,
        &add(Target::Instance(id()), "Survival 2", &none),
    );
    let top = read_file(&place.shortcuts()).unwrap();
    let (targets, stale) = ours_in(&top, &program);
    assert_eq!(targets, vec![Target::Instance(id())]);
    assert_eq!(stale, 0);
    let Some(Value::Map(items)) = top.get("shortcuts") else {
        panic!()
    };
    assert_eq!(items.len(), 2);
    assert_eq!(items[1].1.text("AppName"), Some("Survival 2"));
    assert_eq!(items[1].1.int("appid"), Some(app));
    // The launcher's own tile.
    change_at(&place, &program, &add(Target::Launcher, "Launcher", &none));
    let top = read_file(&place.shortcuts()).unwrap();
    assert_eq!(ours_in(&top, &program).0.len(), 2);
    // Taken out: the player's entry stays, numbered from 0.
    assert_eq!(
        change_at(&place, &program, &Change::Remove(Target::Instance(id()))),
        Outcome::Done
    );
    let top = read_file(&place.shortcuts()).unwrap();
    assert_eq!(ours_in(&top, &program).0, vec![Target::Launcher]);
    let Some(Value::Map(items)) = top.get("shortcuts") else {
        panic!()
    };
    assert_eq!(
        items.iter().map(|(k, _)| k.as_slice()).collect::<Vec<_>>(),
        vec![b"0".as_slice(), b"1"]
    );
    assert_eq!(items[0].1.text("AppName"), Some("Emulator"));
}

#[test]
fn a_file_not_understood_is_never_written() {
    let (_dir, place, program) = steam();
    let junk = b"\x00shortcuts\x00\x09odd\x00\x08\x08".to_vec();
    std::fs::write(place.shortcuts(), &junk).unwrap();
    let none = Covers::default();
    assert_eq!(
        change_at(&place, &program, &add(Target::Launcher, "L", &none)),
        Outcome::Unreadable
    );
    assert_eq!(std::fs::read(place.shortcuts()).unwrap(), junk);
    assert!(!place.shortcuts().with_extension("vdf.bak").exists());
    // A file without a shortcuts map is not ours to fix either.
    let other = vdf::write_binary(&Value::Map(vec![(b"other".to_vec(), Value::Int(1))])).unwrap();
    std::fs::write(place.shortcuts(), &other).unwrap();
    assert_eq!(
        change_at(&place, &program, &add(Target::Launcher, "L", &none)),
        Outcome::Unreadable
    );
    // No file yet: made.
    std::fs::remove_file(place.shortcuts()).unwrap();
    assert_eq!(
        change_at(&place, &program, &add(Target::Launcher, "L", &none)),
        Outcome::Done
    );
}

#[test]
fn a_moved_launcher_is_found_and_its_tiles_pointed_at_the_new_place() {
    let (dir, place, old) = steam();
    let none = Covers::default();
    change_at(
        &place,
        &old,
        &add(Target::Instance(id()), "Survival", &none),
    );
    // The AppImage moved: the old one is gone.
    let new = dir.path().join("Apps").join("Launcher-2.AppImage");
    std::fs::create_dir_all(new.parent().unwrap()).unwrap();
    std::fs::rename(&old, &new).unwrap();
    let top = read_file(&place.shortcuts()).unwrap();
    assert_eq!(ours_in(&top, &new), (vec![Target::Instance(id())], 1));
    assert_eq!(change_at(&place, &new, &Change::Fix), Outcome::Done);
    let top = read_file(&place.shortcuts()).unwrap();
    assert_eq!(ours_in(&top, &new), (vec![Target::Instance(id())], 0));
    let Some(Value::Map(items)) = top.get("shortcuts") else {
        panic!()
    };
    let exe = format!("\"{}\"", new.display());
    assert_eq!(items[0].1.text("Exe"), Some(exe.as_str()));
}

#[test]
fn covers_are_checked_marked_and_never_over_the_players() {
    let (_dir, place, program) = steam();
    let covers = Covers {
        portrait: Some(png_of(600, 900)),
        wide: Some(png_of(920, 430)),
        hero: Some(png_of(10, 10)),
        logo: Some(png_of(640, 200)),
        icon: Some(b"not a png".to_vec()),
    };
    let grid = place.grid();
    std::fs::create_dir_all(&grid).unwrap();
    let exe = format!("\"{}\"", program.display());
    let app = app_id(&exe, "Survival");
    // The player's own wide picture.
    std::fs::write(grid.join(format!("{app}.png")), png_of(920, 430)).unwrap();
    change_at(
        &place,
        &program,
        &add(Target::Instance(id()), "Survival", &covers),
    );
    assert!(our_cover(&grid.join(format!("{app}p.png"))));
    assert!(our_cover(&grid.join(format!("{app}_logo.png"))));
    assert!(!our_cover(&grid.join(format!("{app}.png"))));
    // A wrong size or junk is not written.
    assert!(!grid.join(format!("{app}_hero.png")).exists());
    assert!(!grid.join(format!("{app}_icon.png")).exists());
    // Taken out: ours go, the player's stays.
    change_at(&place, &program, &Change::Remove(Target::Instance(id())));
    assert!(!grid.join(format!("{app}p.png")).exists());
    assert!(grid.join(format!("{app}.png")).exists());
}

#[test]
fn shortcut_icon_points_to_grid_png_and_survives_move() {
    let (dir, place, old) = steam();
    let grid = place.grid();
    let with_icon = Covers {
        icon: Some(png_of(256, 256)),
        ..Covers::default()
    };
    assert_eq!(
        change_at(
            &place,
            &old,
            &add(Target::Launcher, "Fenek Launcher", &with_icon)
        ),
        Outcome::Done
    );
    let top = read_file(&place.shortcuts()).unwrap();
    let Some(Value::Map(items)) = top.get("shortcuts") else {
        panic!()
    };
    let app = items[0].1.int("appid").unwrap();
    let expected_icon = grid.join(format!("{app}_icon.png"));
    assert!(our_cover(&expected_icon));
    assert_eq!(items[0].1.text("icon"), expected_icon.to_str());

    // Moving the AppImage repoints Exe and StartDir while keeping the grid icon path.
    let moved = dir.path().join("Apps").join("Launcher-next.AppImage");
    std::fs::create_dir_all(moved.parent().unwrap()).unwrap();
    std::fs::rename(&old, &moved).unwrap();
    assert_eq!(change_at(&place, &moved, &Change::Fix), Outcome::Done);
    let top = read_file(&place.shortcuts()).unwrap();
    let Some(Value::Map(items)) = top.get("shortcuts") else {
        panic!()
    };
    assert_eq!(items[0].1.text("icon"), expected_icon.to_str());

    // Without a valid icon cover or existing grid icon, the shortcut falls back to the executable.
    let junk_icon = Covers {
        icon: Some(b"not a png".to_vec()),
        ..Covers::default()
    };
    assert_eq!(
        change_at(
            &place,
            &moved,
            &add(Target::Instance(id()), "Survival", &junk_icon)
        ),
        Outcome::Done
    );
    let top = read_file(&place.shortcuts()).unwrap();
    let Some(Value::Map(items)) = top.get("shortcuts") else {
        panic!()
    };
    assert_eq!(items[1].1.text("icon"), moved.to_str());

    // If the player placed their own grid icon, it is kept and pointed to.
    let inst_app = items[1].1.int("appid").unwrap();
    let player_icon = grid.join(format!("{inst_app}_icon.png"));
    std::fs::write(&player_icon, png_of(256, 256)).unwrap();
    assert_eq!(
        change_at(
            &place,
            &moved,
            &add(Target::Instance(id()), "Survival", &Covers::default())
        ),
        Outcome::Done
    );
    let top = read_file(&place.shortcuts()).unwrap();
    let Some(Value::Map(items)) = top.get("shortcuts") else {
        panic!()
    };
    assert_eq!(items[1].1.text("icon"), player_icon.to_str());
    assert!(!our_cover(&player_icon));
}

#[test]
fn a_target_is_read_only_from_our_exact_options() {
    assert_eq!(Target::of("--from steam"), Some(Target::Launcher));
    assert_eq!(
        Target::of(&format!("--from steam --instance {ID}")),
        Some(Target::Instance(id()))
    );
    for odd in [
        "",
        "--from steam ",
        "--from steam --instance",
        "--from steam --instance ../x",
        &format!("--from steam --instance {ID} --x"),
        &format!("--instance {ID} --from steam"),
    ] {
        assert_eq!(Target::of(odd), None, "{odd}");
    }
    for target in [Target::Launcher, Target::Instance(id())] {
        assert_eq!(Target::of(&target.launch_options()), Some(target));
    }
}

#[test]
fn a_name_or_path_that_cannot_be_written_is_refused_or_kept_short() {
    let (_dir, place, program) = steam();
    let none = Covers::default();
    let long = "я".repeat(200);
    change_at(&place, &program, &add(Target::Launcher, &long, &none));
    let top = read_file(&place.shortcuts()).unwrap();
    let Some(Value::Map(items)) = top.get("shortcuts") else {
        panic!()
    };
    assert_eq!(
        items[0].1.text("AppName").unwrap().chars().count(),
        MAX_NAME
    );
    change_at(&place, &program, &add(Target::Launcher, "a\nb\u{0}", &none));
    let top = read_file(&place.shortcuts()).unwrap();
    let Some(Value::Map(items)) = top.get("shortcuts") else {
        panic!()
    };
    assert_eq!(items[0].1.text("AppName"), Some("ab"));
    assert_eq!(
        change_at(
            &place,
            Path::new("/tmp/a\"b/l"),
            &add(Target::Launcher, "L", &none)
        ),
        Outcome::Failed
    );
}

#[test]
fn steamos_is_read_from_os_release() {
    assert!(os_release_is_steamos(
        "NAME=\"SteamOS\"\nID=steamos\nID_LIKE=arch\n"
    ));
    assert!(os_release_is_steamos("ID=\"steamos\"\n"));
    assert!(!os_release_is_steamos("ID=arch\nID_LIKE=steamos\n"));
    assert!(!os_release_is_steamos("ID=steamos-fake\n"));
}

#[test]
fn an_app_id_is_crc32_with_the_top_bit() {
    // The CRC-32 check value.
    assert_eq!(app_id("123456789", ""), 0xCBF4_3926);
    assert_eq!(app_id("1234", "56789"), 0xCBF4_3926);
    assert_eq!(app_id("", ""), 0x8000_0000);
}

#[test]
fn leaving_takes_our_tiles_out_of_every_account_and_only_when_steam_is_closed() {
    let (_dir, place, program) = steam();
    let root = place.root.clone();
    let before = players_file(&place);
    let covers = Covers {
        portrait: Some(png_of(600, 900)),
        ..Covers::default()
    };
    change_at(
        &place,
        &program,
        &add(Target::Launcher, "Fenek Launcher", &covers),
    );
    change_at(
        &place,
        &program,
        &add(Target::Instance(id()), "Survival", &covers),
    );
    // A second account on this computer with a tile of ours; a third with none; junk.
    let other = Place {
        root: root.clone(),
        config: root.join("userdata/41/config"),
    };
    std::fs::create_dir_all(&other.config).unwrap();
    change_at(
        &other,
        &program,
        &add(Target::Launcher, "Fenek Launcher", &covers),
    );
    std::fs::create_dir_all(root.join("userdata/42/config")).unwrap();
    std::fs::create_dir_all(root.join("userdata/junk/config")).unwrap();
    let exe = format!("\"{}\"", program.display());
    let cover = place
        .grid()
        .join(format!("{}p.png", app_id(&exe, "Survival")));
    assert!(our_cover(&cover));

    // While Steam runs nothing is written: the tiles are counted as left.
    let written = std::fs::read(place.shortcuts()).unwrap();
    assert_eq!(
        leave_in(&root, &program, || true),
        Left {
            removed: 0,
            open: 3
        }
    );
    assert_eq!(std::fs::read(place.shortcuts()).unwrap(), written);

    // Closed: ours go with their covers and our copy; the player's game stays as it was.
    assert_eq!(
        leave_in(&root, &program, || false),
        Left {
            removed: 3,
            open: 0
        }
    );
    assert_eq!(std::fs::read(place.shortcuts()).unwrap(), before);
    assert!(!place.shortcuts().with_extension("vdf.bak").exists());
    assert!(!cover.exists());
    let (targets, _) = ours_in(&read_file(&other.shortcuts()).unwrap(), &program);
    assert!(targets.is_empty());
    assert!(!root.join("userdata/42/config/shortcuts.vdf").exists());
    // Again: nothing more to do.
    assert_eq!(leave_in(&root, &program, || false), Left::default());
}

#[test]
fn leaving_never_writes_a_file_it_does_not_understand() {
    let (_dir, place, program) = steam();
    std::fs::write(place.shortcuts(), b"\x00junk").unwrap();
    assert_eq!(leave_in(&place.root, &program, || false), Left::default());
    assert_eq!(std::fs::read(place.shortcuts()).unwrap(), b"\x00junk");
}

#[test]
fn flatpak_tiles_use_flatpak_run_and_app_id() {
    let (_dir, place, program) = steam();
    let mut top = empty();
    let id = id();
    let app = upsert_for(
        &mut top,
        Target::Instance(id),
        "Survival",
        &program,
        &place.grid(),
        false,
        Some("to.fenek.launcher"),
    )
    .unwrap();
    assert!(app != 0);
    let Value::Map(items) = top.get("shortcuts").unwrap() else {
        panic!("shortcuts");
    };
    let entry = &items[0].1;
    assert_eq!(entry.text("Exe"), Some("\"/usr/bin/flatpak\""));
    assert_eq!(entry.text("StartDir"), Some("\"/usr/bin\""));
    assert_eq!(entry.text("FlatpakAppID"), Some("to.fenek.launcher"));
    assert_eq!(
        entry.text("LaunchOptions"),
        Some(format!("run to.fenek.launcher --from steam --instance {id}").as_str())
    );
    assert_eq!(
        ours_for(entry, &program, Some("to.fenek.launcher")),
        Some((Target::Instance(id), false))
    );
    assert_eq!(ours_for(entry, &program, Some("org.other.App")), None);
    assert_eq!(ours_for(entry, &program, None), None);
}
