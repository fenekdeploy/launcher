use super::*;

/// NBT as the game writes it, for the tests.
enum N {
    Byte(i8),
    Int(i32),
    Long(i64),
    Double(f64),
    Text(Vec<u8>),
    List(u8, Vec<N>),
    Compound(Vec<(&'static str, N)>),
}

fn text(s: &str) -> N {
    N::Text(encode_text(s))
}

impl N {
    fn kind(&self) -> u8 {
        match self {
            N::Byte(_) => 1,
            N::Int(_) => 3,
            N::Long(_) => 4,
            N::Double(_) => 6,
            N::Text(_) => 8,
            N::List(..) => 9,
            N::Compound(_) => 10,
        }
    }

    fn write(&self, out: &mut Vec<u8>) {
        match self {
            N::Byte(b) => out.push(*b as u8),
            N::Int(i) => out.extend_from_slice(&i.to_be_bytes()),
            N::Long(l) => out.extend_from_slice(&l.to_be_bytes()),
            N::Double(d) => out.extend_from_slice(&d.to_be_bytes()),
            N::Text(t) => {
                out.extend_from_slice(&(t.len() as u16).to_be_bytes());
                out.extend_from_slice(t);
            }
            N::List(kind, items) => {
                out.push(*kind);
                out.extend_from_slice(&(items.len() as i32).to_be_bytes());
                items.iter().for_each(|item| item.write(out));
            }
            N::Compound(entries) => {
                for (name, tag) in entries {
                    out.push(tag.kind());
                    out.extend_from_slice(&(name.len() as u16).to_be_bytes());
                    out.extend_from_slice(name.as_bytes());
                    tag.write(out);
                }
                out.push(0);
            }
        }
    }

    /// The root compound, named "" as in `level.dat`.
    fn root(&self) -> Vec<u8> {
        let mut out = vec![10, 0, 0];
        self.write(&mut out);
        out
    }
}

fn gzip(bytes: &[u8]) -> Vec<u8> {
    let mut packed = flate2::write::GzEncoder::new(Vec::new(), flate2::Compression::fast());
    packed.write_all(bytes).unwrap();
    packed.finish().unwrap()
}

/// A `level.dat` of 1.21.10 as the game writes it, with `data` in `Data`.
fn data(name: N) -> Vec<u8> {
    data_played(name, 1_794_600_000_000)
}

/// [`data`] last played at `last` (milliseconds, as the file has it).
fn data_played(name: N, last: i64) -> Vec<u8> {
    N::Compound(vec![(
        "Data",
        N::Compound(vec![
            ("DataVersion", N::Int(4556)),
            ("GameType", N::Int(0)),
            ("hardcore", N::Byte(0)),
            ("Difficulty", N::Byte(2)),
            ("allowCommands", N::Byte(0)),
            ("BorderSize", N::Double(5.9e7)),
            ("LevelName", name),
            ("Time", N::Long(41 * 3600 * 20)),
            ("LastPlayed", N::Long(last)),
            (
                "Version",
                N::Compound(vec![("Name", text("1.21.10")), ("Id", N::Int(4556))]),
            ),
            (
                "WorldGenSettings",
                N::Compound(vec![("seed", N::Long(-4_172_144_997_902_289_642))]),
            ),
            (
                "DataPacks",
                N::Compound(vec![
                    ("Enabled", N::List(8, vec![text("vanilla")])),
                    ("Disabled", N::List(8, vec![])),
                ]),
            ),
        ]),
    )])
    .root()
}

/// A game folder with one world `folder` whose `level.dat` is `level` (raw).
fn game_with(folder: &str, level: &[u8]) -> tempfile::TempDir {
    let game = tempfile::tempdir().unwrap();
    let dir = game.path().join("saves").join(folder);
    fs::create_dir_all(dir.join("region")).unwrap();
    fs::write(dir.join("level.dat"), gzip(level)).unwrap();
    fs::write(dir.join("region/r.0.0.mca"), b"region").unwrap();
    fs::write(dir.join("session.lock"), b"lock").unwrap();
    game
}

#[test]
fn a_last_played_past_any_date_is_no_time() {
    for (last, read) in [
        (i64::MAX, None),
        (8_640_000_000_000_001, None),
        (8_640_000_000_000_000, Some(8_640_000_000_000_000)),
        (0, None),
    ] {
        let game = game_with("Map", &data_played(text("Map"), last));
        assert_eq!(
            details(game.path(), "Map").unwrap().summary.last_played,
            read
        );
    }
}

#[test]
fn a_world_reads_as_the_game_wrote_it() {
    let game = game_with("New World", &data(text("Остров на краю")));
    let details = details(game.path(), "New World").unwrap();
    assert_eq!(details.summary.name, "Остров на краю");
    assert_eq!(details.summary.mode, Some(Mode::Survival));
    assert_eq!(details.summary.played_ticks, Some(41 * 3600 * 20));
    assert_eq!(details.summary.last_played, Some(1_794_600_000_000));
    assert_eq!(details.seed.as_deref(), Some("-4172144997902289642"));
    assert_eq!(details.difficulty, Some(Difficulty::Normal));
    assert_eq!(details.cheats, Some(false));
    assert_eq!(details.version.as_deref(), Some("1.21.10"));
    assert_eq!(details.data_version, Some(4556));
    assert!(details.bytes.unwrap() > 0);
}

#[test]
fn a_26_1_world_reads_its_seed_from_the_world_gen_file() {
    // 26.1 keeps the difficulty in `difficulty_settings` and the seed apart.
    let level = N::Compound(vec![(
        "Data",
        N::Compound(vec![
            ("DataVersion", N::Int(5023)),
            ("GameType", N::Int(0)),
            ("LevelName", text("world")),
            (
                "difficulty_settings",
                N::Compound(vec![("difficulty", text("easy")), ("hardcore", N::Byte(0))]),
            ),
            (
                "Version",
                N::Compound(vec![("Name", text("26.3")), ("Id", N::Int(5023))]),
            ),
        ]),
    )])
    .root();
    let game = game_with("world", &level);
    let dir = game.path().join("saves/world");
    let details = details(game.path(), "world").unwrap();
    assert_eq!(details.seed, None);
    assert_eq!(details.difficulty, Some(Difficulty::Easy));

    fs::create_dir_all(dir.join("data/minecraft")).unwrap();
    let settings = N::Compound(vec![(
        "data",
        N::Compound(vec![("seed", N::Long(42)), ("bonus_chest", N::Byte(0))]),
    )])
    .root();
    fs::write(
        dir.join("data/minecraft/world_gen_settings.dat"),
        gzip(&settings),
    )
    .unwrap();
    assert_eq!(details_of(game.path()).seed.as_deref(), Some("42"));

    // Junk there is no seed.
    fs::write(dir.join("data/minecraft/world_gen_settings.dat"), b"junk").unwrap();
    assert_eq!(details_of(game.path()).seed, None);
}

fn details_of(game: &Path) -> SaveDetails {
    details(game, "world").unwrap()
}

#[test]
fn hardcore_old_seeds_and_newer_settings_read() {
    let level = N::Compound(vec![(
        "Data",
        N::Compound(vec![
            ("GameType", N::Int(0)),
            ("RandomSeed", N::Long(42)),
            (
                "difficulty_settings",
                N::Compound(vec![("difficulty", text("hard")), ("hardcore", N::Byte(1))]),
            ),
        ]),
    )])
    .root();
    let parsed = read_level(&level).unwrap();
    assert_eq!(parsed.mode, Some(Mode::Hardcore));
    assert_eq!(parsed.difficulty, Some(Difficulty::Hard));
    assert_eq!(parsed.seed, Some(42));
}

#[test]
fn a_world_without_a_readable_level_shows_its_folder() {
    let game = game_with("Broken", b"not nbt at all");
    let (worlds, total) = list(game.path());
    assert_eq!(total, 1);
    assert_eq!(worlds[0].name, "Broken");
    assert_eq!(worlds[0].mode, None);
    assert!(details(game.path(), "Broken").is_err());
}

#[test]
fn names_are_text_without_controls_or_direction_marks() {
    let raw = "\u{202E}evil\u{0000}\n name\u{2066}";
    assert_eq!(clean_name(raw).as_deref(), Some("evil name"));
    assert_eq!(clean_name("\u{200B}\u{0007}  "), None);
    let long = "я".repeat(500);
    assert_eq!(clean_name(&long).unwrap().chars().count(), NAME_CHARS);
    assert!(valid_new_name(&long).is_err());
    assert!(valid_new_name(" \t").is_err());
    assert_eq!(
        valid_new_name("  Город  с  Димой ").unwrap(),
        "Город с Димой"
    );
}

#[test]
fn modified_utf8_round_trips_and_junk_does_not_panic() {
    for s in ["plain", "Город", "a\u{0}b", "🙂 emoji", "عالم"] {
        assert_eq!(decode_text(&encode_text(s)), s);
    }
    // A lone surrogate, a cut sequence and stray continuation bytes.
    for junk in [
        &[0xED, 0xA0, 0x80][..],
        &[0xE0, 0x80][..],
        &[0x80, 0xBF, 0xFF][..],
        &[0xC0][..],
    ] {
        let out = decode_text(junk);
        assert!(out.contains(char::REPLACEMENT_CHARACTER));
    }
}

#[test]
fn versions_with_odd_characters_are_left_out() {
    assert_eq!(version_name("1.20.1-rc1").as_deref(), Some("1.20.1-rc1"));
    assert_eq!(version_name("<script>"), None);
    assert_eq!(version_name(&"1".repeat(40)), None);
    assert_eq!(version_name(""), None);
}

#[test]
fn worlds_are_listed_last_played_first_and_links_are_not_worlds() {
    let game = game_with("Old", &data(text("Old")));
    let newer = N::Compound(vec![(
        "Data",
        N::Compound(vec![
            ("LevelName", text("New")),
            ("LastPlayed", N::Long(1_900_000_000_000)),
        ]),
    )])
    .root();
    let dir = game.path().join("saves/New");
    fs::create_dir_all(&dir).unwrap();
    fs::write(dir.join("level.dat"), gzip(&newer)).unwrap();
    #[cfg(unix)]
    {
        let elsewhere = tempfile::tempdir().unwrap();
        fs::write(elsewhere.path().join("level.dat"), gzip(&newer)).unwrap();
        std::os::unix::fs::symlink(elsewhere.path(), game.path().join("saves/Linked")).unwrap();
        assert!(world_dir(game.path(), "Linked").is_err());
    }
    let (worlds, _) = list(game.path());
    let names: Vec<&str> = worlds.iter().map(|w| w.name.as_str()).collect();
    assert_eq!(names, ["New", "Old"]);
}

#[test]
fn folder_names_outside_the_saves_are_refused() {
    let game = game_with("World", &data(text("World")));
    for bad in [
        "", ".", "..", "../World", "a/b", "a\\b", "C:", " World", ".hidden",
    ] {
        assert!(world_dir(game.path(), bad).is_err(), "{bad:?}");
    }
    assert!(world_dir(game.path(), "Missing").is_err());
}

#[test]
fn a_rename_changes_only_the_name() {
    let level = data(text("Old name"));
    let renamed = with_level_name(&level, "Новое 🙂 имя").unwrap();
    let before = read_level(&level).unwrap();
    let after = read_level(&renamed).unwrap();
    assert_eq!(after.name.as_deref(), Some("Новое 🙂 имя"));
    assert_eq!(
        Level {
            name: None,
            ..after
        },
        Level {
            name: None,
            ..before
        }
    );
    // Everything around the name is byte for byte the same.
    let old = encode_text("Old name");
    let new = encode_text("Новое 🙂 имя");
    assert_eq!(renamed.len(), level.len() - old.len() + new.len());
}

#[test]
fn a_rename_is_refused_for_junk_and_writes_nothing() {
    // No LevelName, a name of another type, junk, a truncated file.
    let none = N::Compound(vec![("Data", N::Compound(vec![("Time", N::Long(1))]))]).root();
    let number = N::Compound(vec![("Data", N::Compound(vec![("LevelName", N::Int(1))]))]).root();
    let full = data(text("Name"));
    for junk in [
        none,
        number,
        b"\x0a\x00".to_vec(),
        full[..full.len() / 2].to_vec(),
        vec![],
    ] {
        assert!(with_level_name(&junk, "x").is_none());
    }
    let game = game_with("Junk", b"junk");
    let dir = game.path().join("saves/Junk");
    let before = fs::read(dir.join("level.dat")).unwrap();
    assert!(rename(&dir, "New").is_err());
    assert_eq!(fs::read(dir.join("level.dat")).unwrap(), before);
    assert!(!dir.join("level.dat_old").exists());
}

#[test]
fn a_rename_keeps_the_old_level_beside() {
    let game = game_with("World", &data(text("World")));
    let dir = game.path().join("saves/World");
    let before = fs::read(dir.join("level.dat")).unwrap();
    rename(&dir, "Renamed").unwrap();
    assert_eq!(fs::read(dir.join("level.dat_old")).unwrap(), before);
    assert_eq!(
        details(game.path(), "World").unwrap().summary.name,
        "Renamed"
    );
}

#[test]
fn a_copy_gets_its_own_folder_and_name_without_the_lock() {
    let game = game_with("World", &data(text("World")));
    let first = duplicate(game.path(), "World", "World (копия)").unwrap();
    let second = duplicate(game.path(), "World", "World (копия)").unwrap();
    assert_eq!(first, "World (копия)");
    assert_eq!(second, "World (копия) (2)");
    let copy = game.path().join("saves").join(&first);
    assert!(copy.join("region/r.0.0.mca").is_file());
    assert!(!copy.join("session.lock").exists());
    assert_eq!(
        details(game.path(), &first).unwrap().summary.name,
        "World (копия)"
    );
    // The original is as it was.
    assert_eq!(details(game.path(), "World").unwrap().summary.name, "World");
    // Nothing staged is left behind.
    let hidden = fs::read_dir(game.path().join("saves"))
        .unwrap()
        .filter_map(Result::ok)
        .any(|e| e.file_name().to_string_lossy().starts_with('.'));
    assert!(!hidden);
}

fn png(width: u32, height: u32) -> Vec<u8> {
    let mut out = Vec::new();
    let mut encoder = png::Encoder::new(&mut out, width, height);
    encoder.set_color(png::ColorType::Rgb);
    encoder.set_depth(png::BitDepth::Eight);
    let mut writer = encoder.write_header().unwrap();
    writer
        .write_image_data(&vec![120; (width * height * 3) as usize])
        .unwrap();
    writer.finish().unwrap();
    out
}

#[test]
fn an_icon_is_a_clean_64_square_png() {
    let clean = clean_icon(&png(64, 64)).unwrap();
    let (pixels, w, h) = super::super::safety::png_pixels(&clean).unwrap();
    assert_eq!((w, h), (64, 64));
    assert_eq!(&pixels[..4], &[120, 120, 120, 255]);
    assert!(clean_icon(&png(128, 128)).is_err());
    assert!(clean_icon(&png(64, 32)).is_err());
    assert!(clean_icon(b"\x89PNG\r\n\x1a\njunk").is_err());
    assert!(clean_icon(&vec![0; ICON_BYTES + 1]).is_err());
    let game = game_with("World", &data(text("World")));
    let dir = game.path().join("saves/World");
    set_icon(&dir, &clean).unwrap();
    assert!(list(game.path()).0[0].icon.is_some());
}

#[test]
fn a_zip_round_trips_without_the_lock() {
    let game = game_with("World", &data(text("World")));
    let dir = game.path().join("saves/World");
    let out = tempfile::tempdir().unwrap();
    let zip_path = out.path().join("World.zip");
    export(&dir, "World", &zip_path).unwrap();
    let archive = zip::ZipArchive::new(fs::File::open(&zip_path).unwrap()).unwrap();
    let names: Vec<String> = archive
        .file_names()
        .map(|n| n.unwrap().into_owned())
        .collect();
    assert!(names.iter().any(|n| n == "World/level.dat"));
    assert!(names.iter().any(|n| n == "World/region/r.0.0.mca"));
    assert!(!names.iter().any(|n| n.ends_with("session.lock")));
    let other = tempfile::tempdir().unwrap();
    let added = import_zip(other.path(), &zip_path).unwrap();
    assert_eq!(added, "World");
    assert_eq!(details(other.path(), &added).unwrap().summary.name, "World");
    // Again: a new name, nothing overwritten.
    assert_eq!(import_zip(other.path(), &zip_path).unwrap(), "World (2)");
}

#[test]
fn a_zip_without_a_world_or_with_bad_names_adds_nothing() {
    use zip::write::SimpleFileOptions;
    let out = tempfile::tempdir().unwrap();
    let make = |name: &str, entries: &[(&str, &[u8])]| {
        let path = out.path().join(name);
        let mut zip = zip::ZipWriter::new(fs::File::create(&path).unwrap());
        for (entry, bytes) in entries {
            zip.start_file(*entry, SimpleFileOptions::default())
                .unwrap();
            zip.write_all(bytes).unwrap();
        }
        zip.finish().unwrap();
        path
    };
    let level = gzip(&data(text("W")));
    let empty = make("empty.zip", &[("readme.txt", b"hi")]);
    let escape = make(
        "escape.zip",
        &[("../level.dat", &level), ("../../evil.txt", b"x")],
    );
    let game = tempfile::tempdir().unwrap();
    assert!(import_zip(game.path(), &empty).is_err());
    assert!(import_zip(game.path(), &escape).is_err());
    assert!(!game.path().join("evil.txt").exists());
    assert!(!out.path().join("evil.txt").exists());
    let junk = out.path().join("junk.zip");
    fs::write(&junk, b"PK not really").unwrap();
    assert!(import_zip(game.path(), &junk).is_err());
    // Odd names inside a world are left out, the world comes in.
    let odd = make(
        "odd.zip",
        &[
            ("W/level.dat", &level),
            ("W/../../evil.txt", b"x"),
            ("W/CON", b"x"),
        ],
    );
    let added = import_zip(game.path(), &odd).unwrap();
    let dir = game.path().join("saves").join(&added);
    assert!(dir.join("level.dat").is_file());
    assert!(!dir.join("CON").exists());
    assert!(!game.path().join("evil.txt").exists());
}

#[test]
fn a_removed_world_is_gone_whole() {
    let game = game_with("World", &data(text("World")));
    remove(&game.path().join("saves/World")).unwrap();
    assert!(
        fs::read_dir(game.path().join("saves"))
            .unwrap()
            .next()
            .is_none()
    );
}

/// A game in the sandbox may put a link in place of its saves folder: no world is
/// reached through it.
#[cfg(unix)]
#[test]
fn a_world_behind_a_linked_saves_folder_is_not_a_world() {
    let outside = game_with("W", b"theirs");
    let game = tempfile::tempdir().unwrap();
    std::os::unix::fs::symlink(outside.path().join("saves"), game.path().join("saves")).unwrap();
    assert!(world_dir(game.path(), "W").is_err());
    assert!(world_dir(outside.path(), "W").is_ok());
}

/// The game may swap its saves folder, or the world's own, for a link after the world
/// was found: what is read next comes from the game's folder still, or not at all
///
#[cfg(unix)]
#[test]
fn a_folder_swapped_for_a_link_after_the_world_was_found_is_not_read() {
    let game = game_with("W", &data(text("Mine")));
    let outside = game_with("W", &data(text("Theirs")));
    let dir = world_dir(game.path(), "W").unwrap();
    assert_eq!(level_of(&dir).name.as_deref(), Some("Mine"));
    // The saves folder, then the world's own folder.
    let saves = game.path().join("saves");
    fs::rename(&saves, game.path().join("kept")).unwrap();
    std::os::unix::fs::symlink(outside.path().join("saves"), &saves).unwrap();
    assert!(map::level(&dir).is_none());
    assert!(rename(&dir, "Changed").is_err());
    fs::remove_file(&saves).unwrap();
    fs::create_dir(&saves).unwrap();
    std::os::unix::fs::symlink(outside.path().join("saves/W"), saves.join("W")).unwrap();
    assert!(map::level(&dir).is_none());
    assert!(crate::worlds::level_rules::rules(&dir).is_none());
    let level = fs::read(outside.path().join("saves/W/level.dat")).unwrap();
    assert_eq!(
        level,
        gzip(&data(text("Theirs"))),
        "nothing written outside"
    );
}

#[test]
fn a_world_name_keeps_letters_joiners() {
    assert!(!super::hidden('\u{200C}') && !super::hidden('\u{200D}'));
    for c in [
        '\u{200B}', '\u{200E}', '\u{200F}', '\u{202E}', '\u{2066}', '\u{FEFF}',
    ] {
        assert!(super::hidden(c), "{c:?}");
    }
}

#[cfg(unix)]
#[test]
fn a_rename_never_writes_through_a_level_dat_old_link() {
    let game = game_with("World", &data(text("World")));
    let dir = game.path().join("saves/World");
    let outside = game.path().join("authorized_keys");
    fs::write(&outside, "KEEP").unwrap();
    std::os::unix::fs::symlink(&outside, dir.join("level.dat_old")).unwrap();
    let before = fs::read(dir.join("level.dat")).unwrap();
    rename(&dir, "Renamed").unwrap();
    assert_eq!(fs::read_to_string(&outside).unwrap(), "KEEP");
    let old = fs::symlink_metadata(dir.join("level.dat_old")).unwrap();
    assert!(old.is_file(), "the link was replaced");
    assert_eq!(fs::read(dir.join("level.dat_old")).unwrap(), before);
    // A link to nothing does not make the file it points at.
    let missing = game.path().join("missing");
    fs::remove_file(dir.join("level.dat_old")).unwrap();
    std::os::unix::fs::symlink(&missing, dir.join("level.dat_old")).unwrap();
    rename(&dir, "Again").unwrap();
    assert!(!missing.exists());
}

#[test]
fn a_shared_map_leaves_its_players_and_what_the_catalog_refuses_out() {
    let game = game_with("World", &data(text("World")));
    let dir = game.path().join("saves/World");
    for path in [
        "playerdata/0f.dat",
        "PlayerData/1a.dat",
        "players/data/2b.dat",
        "stats/0f.json",
        "advancements/0f.json",
        "level.dat_old",
        "level.dat_new",
        "datapacks/magic.zip",
        "datapacks/tools/pack.mcmeta",
        "data/scoreboard.dat",
        "resources.zip",
    ] {
        let file = dir.join(path);
        fs::create_dir_all(file.parent().unwrap()).unwrap();
        fs::write(file, b"x").unwrap();
    }
    let out = tempfile::tempdir().unwrap();
    let zip_path = out.path().join("World.zip");
    let packed = pack_map(&dir, "World", &zip_path, 64 << 20).unwrap();
    let mut left = packed.left_out.clone();
    left.sort();
    assert_eq!(left, ["datapacks/magic.zip", "resources.zip"]);
    let mut archive = zip::ZipArchive::new(fs::File::open(&zip_path).unwrap()).unwrap();
    let mut names: Vec<String> = archive
        .file_names()
        .map(|n| n.unwrap().into_owned())
        .collect();
    names.sort();
    assert_eq!(
        names,
        [
            "World/data/scoreboard.dat",
            "World/datapacks/tools/pack.mcmeta",
            "World/level.dat",
            "World/region/r.0.0.mca",
        ]
    );
    // level.dat is the cleaned copy, still a world the game reads.
    let mut level = Vec::new();
    archive
        .by_name("World/level.dat")
        .unwrap()
        .read_to_end(&mut level)
        .unwrap();
    assert!(!level.is_empty());
    let other = tempfile::tempdir().unwrap();
    let added = import_zip(other.path(), &zip_path).unwrap();
    assert_eq!(details(other.path(), &added).unwrap().summary.name, "World");
    // Too large packed: refused.
    assert!(pack_map(&dir, "World", &zip_path, 10).is_err());
    // A world whose level.dat does not read is not shared.
    fs::write(dir.join("level.dat"), b"junk").unwrap();
    assert!(pack_map(&dir, "World", &zip_path, 64 << 20).is_err());
}

#[test]
fn a_map_too_big_to_share_stops_at_the_bound() {
    let game = game_with("World", &data(text("World")));
    let dir = game.path().join("saves/World");
    // Bytes that don't compress, many times the bound.
    let mut noise = vec![0u8; 8 << 20];
    let mut x = 0x2545_f491_4f6c_dd1du64;
    for byte in &mut noise {
        x ^= x << 13;
        x ^= x >> 7;
        x ^= x << 17;
        *byte = x as u8;
    }
    fs::write(dir.join("region/r.1.0.mca"), &noise).unwrap();
    let out = tempfile::tempdir().unwrap();
    let zip_path = out.path().join("World.zip");
    let error = pack_map(&dir, "World", &zip_path, 256 << 10).unwrap_err();
    assert!(error.message.contains("64 MB"), "{}", error.message);
    let left = fs::metadata(&zip_path).map_or(0, |m| m.len());
    assert!(left < 1 << 20, "stopped early, wrote {left} bytes");
}
