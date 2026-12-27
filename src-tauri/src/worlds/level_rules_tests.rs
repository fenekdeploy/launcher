use std::io::Write as _;

use super::*;

/// What the tests compare of a world's rules read from its `level.dat` alone.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
struct Flat {
    layout: Layout,
    difficulty: Difficulty,
    locked: Option<bool>,
    hardcore: bool,
    cheats: Option<bool>,
    mode: Option<GameMode>,
}

fn flat(layout: Layout, v: Values) -> Flat {
    Flat {
        layout,
        difficulty: v.difficulty,
        locked: v.locked,
        hardcore: v.hardcore,
        cheats: v.cheats,
        mode: v.mode,
    }
}

fn only(level: &[u8]) -> Files<'_> {
    Files {
        level,
        player: None,
        options: None,
        rules: None,
    }
}

fn read(bytes: &[u8]) -> Option<Flat> {
    super::read(only(bytes)).map(|r| flat(r.layout, r.values))
}

fn changed(bytes: &[u8], change: RulesChange) -> LauncherResult<(Option<Vec<u8>>, Flat)> {
    let layout = super::read(only(bytes)).map(|r| r.layout);
    let (plan, after) = plan(only(bytes), change)?;
    Ok((plan.level, flat(layout.unwrap(), after)))
}

/// `set` with the copies kept in the world's own temporary folder.
fn set_in(dir: &Path, change: RulesChange) -> LauncherResult<WorldRules> {
    let copies = dir.join("rules-copies");
    let place = Place {
        dir,
        copies: &copies,
        key: &copy_key("i", "w"),
    };
    set(place, change, Utc::now())
}

/// NBT as the game writes it, for the tests.
#[derive(Clone)]
enum N {
    Byte(i8),
    Int(i32),
    Long(i64),
    Text(&'static str),
    List(u8, Vec<N>),
    Compound(Vec<(&'static str, N)>),
    Ints(Vec<i32>),
}

impl N {
    fn kind(&self) -> u8 {
        match self {
            N::Byte(_) => 1,
            N::Int(_) => 3,
            N::Long(_) => 4,
            N::Text(_) => 8,
            N::List(..) => 9,
            N::Compound(_) => 10,
            N::Ints(_) => 11,
        }
    }

    fn write(&self, out: &mut Vec<u8>) {
        match self {
            N::Byte(b) => out.push(*b as u8),
            N::Int(i) => out.extend_from_slice(&i.to_be_bytes()),
            N::Long(l) => out.extend_from_slice(&l.to_be_bytes()),
            N::Text(t) => {
                let raw = crate::worlds::saves::encode_text(t);
                out.extend_from_slice(&(raw.len() as u16).to_be_bytes());
                out.extend_from_slice(&raw);
            }
            N::List(kind, items) => {
                out.push(*kind);
                out.extend_from_slice(&(items.len() as i32).to_be_bytes());
                items.iter().for_each(|item| item.write(out));
            }
            N::Ints(ints) => {
                out.extend_from_slice(&(ints.len() as i32).to_be_bytes());
                ints.iter()
                    .for_each(|i| out.extend_from_slice(&i.to_be_bytes()));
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

    fn root(&self) -> Vec<u8> {
        let mut out = vec![10, 0, 0];
        self.write(&mut out);
        out
    }
}

fn level(data: Vec<(&'static str, N)>) -> Vec<u8> {
    N::Compound(vec![("Data", N::Compound(data))]).root()
}

/// `Data` of a 1.21 world, with `extra` in front.
fn classic(extra: Vec<(&'static str, N)>) -> Vec<(&'static str, N)> {
    let mut data = extra;
    data.extend([
        ("DataVersion", N::Int(4556)),
        ("GameType", N::Int(0)),
        ("hardcore", N::Byte(0)),
        ("Difficulty", N::Byte(2)),
        ("DifficultyLocked", N::Byte(0)),
        ("allowCommands", N::Byte(0)),
        ("LevelName", N::Text("Остров")),
        ("Time", N::Long(1200)),
        (
            "GameRules",
            N::Compound(vec![("keepInventory", N::Text("false"))]),
        ),
        (
            "DataPacks",
            N::Compound(vec![("Enabled", N::List(8, vec![N::Text("vanilla")]))]),
        ),
    ]);
    data
}

/// `Data` of a 26.1+ world.
fn settings(hardcore: i8) -> Vec<(&'static str, N)> {
    vec![
        ("DataVersion", N::Int(4700)),
        ("GameType", N::Int(0)),
        ("hardcore", N::Byte(hardcore)),
        ("allowCommands", N::Byte(0)),
        (
            "difficulty_settings",
            N::Compound(vec![
                (
                    "difficulty",
                    N::Text(if hardcore == 1 { "hard" } else { "easy" }),
                ),
                ("hardcore", N::Byte(hardcore)),
                ("locked", N::Byte(0)),
            ]),
        ),
        ("LevelName", N::Text("New")),
        ("singleplayer_uuid", N::List(3, vec![N::Int(1), N::Int(2)])),
    ]
}

fn all(difficulty: Difficulty, locked: bool, cheats: bool) -> RulesChange {
    RulesChange {
        difficulty: Some(difficulty),
        locked: Some(locked),
        cheats: Some(cheats),
        ..RulesChange::default()
    }
}

#[test]
fn a_classic_world_reads_and_changes_only_its_fields() {
    let bytes = level(classic(vec![]));
    let rules = read(&bytes).unwrap();
    assert_eq!(rules.layout, Layout::Classic);
    assert_eq!(rules.difficulty, Difficulty::Normal);
    assert_eq!(rules.locked, Some(false));
    assert_eq!(rules.cheats, Some(false));
    assert!(!rules.hardcore);

    let (out, after) = changed(&bytes, all(Difficulty::Hard, true, true)).unwrap();
    let out = out.unwrap();
    assert_eq!(after.difficulty, Difficulty::Hard);
    assert_eq!(after.locked, Some(true));
    assert_eq!(after.cheats, Some(true));
    // Same length, three bytes differ: the three fields.
    assert_eq!(out.len(), bytes.len());
    let differ = bytes.iter().zip(&out).filter(|(a, b)| a != b).count();
    assert_eq!(differ, 3);
    let want = N::Compound(vec![(
        "Data",
        N::Compound(
            classic(vec![])
                .into_iter()
                .map(|(k, v)| match k {
                    "Difficulty" => (k, N::Byte(3)),
                    "DifficultyLocked" | "allowCommands" => (k, N::Byte(1)),
                    _ => (k, v),
                })
                .collect(),
        ),
    )])
    .root();
    assert_eq!(out, want);
}

#[test]
fn a_26_world_changes_its_difficulty_word() {
    let bytes = level(settings(0));
    let rules = read(&bytes).unwrap();
    assert_eq!(rules.layout, Layout::Settings);
    assert_eq!(rules.difficulty, Difficulty::Easy);
    for d in [
        Difficulty::Peaceful,
        Difficulty::Normal,
        Difficulty::Hard,
        Difficulty::Easy,
    ] {
        let change = RulesChange {
            difficulty: Some(d),
            ..RulesChange::default()
        };
        let (out, after) = changed(&bytes, change).unwrap();
        assert_eq!(after.difficulty, d);
        if d == Difficulty::Easy {
            assert!(out.is_none(), "nothing to write");
        } else {
            let out = out.unwrap();
            assert_eq!(read(&out).unwrap().difficulty, d);
            assert!(crate::worlds::map::nbt::parse(&out, &["Data"]).is_some());
        }
    }
    let (out, after) = changed(&bytes, all(Difficulty::Peaceful, true, true)).unwrap();
    assert_eq!(after.locked, Some(true));
    assert_eq!(after.cheats, Some(true));
    let out = out.unwrap();
    let mut want = settings(0);
    want[3].1 = N::Byte(1);
    want[4].1 = N::Compound(vec![
        ("difficulty", N::Text("peaceful")),
        ("hardcore", N::Byte(0)),
        ("locked", N::Byte(1)),
    ]);
    assert_eq!(out, level(want));
}

#[test]
fn a_hardcore_world_keeps_hard_and_takes_cheats() {
    for bytes in [
        level(settings(1)),
        level(
            classic(vec![])
                .into_iter()
                .map(|(k, v)| match k {
                    "hardcore" => (k, N::Byte(1)),
                    "Difficulty" => (k, N::Byte(3)),
                    _ => (k, v),
                })
                .collect(),
        ),
    ] {
        let rules = read(&bytes).unwrap();
        assert!(rules.hardcore);
        for refused in [
            RulesChange {
                difficulty: Some(Difficulty::Easy),
                ..RulesChange::default()
            },
            RulesChange {
                locked: Some(true),
                ..RulesChange::default()
            },
        ] {
            assert!(changed(&bytes, refused).is_err());
        }
        // Undo sends the values it had: the same lock and Hard pass.
        let undo = all(Difficulty::Hard, false, true);
        let (out, after) = changed(&bytes, undo).unwrap();
        assert!(out.is_some());
        assert_eq!(after.cheats, Some(true));
        assert!(after.hardcore);
    }
}

#[test]
fn fields_the_file_does_not_have_are_not_added() {
    // A 1.8 world: no lock, no cheats flag.
    let bytes = level(vec![
        ("Difficulty", N::Byte(1)),
        ("LevelName", N::Text("Old")),
    ]);
    let rules = read(&bytes).unwrap();
    assert_eq!(rules.locked, None);
    assert_eq!(rules.cheats, None);
    for change in [
        RulesChange {
            locked: Some(true),
            ..RulesChange::default()
        },
        RulesChange {
            cheats: Some(true),
            ..RulesChange::default()
        },
    ] {
        assert!(changed(&bytes, change).is_err());
    }
    let (out, _) = changed(
        &bytes,
        RulesChange {
            difficulty: Some(Difficulty::Peaceful),
            ..RulesChange::default()
        },
    )
    .unwrap();
    assert_eq!(out.unwrap().len(), bytes.len());
}

#[test]
fn odd_files_are_not_changed() {
    let mut cases: Vec<(&str, Vec<u8>)> = vec![
        // Before 1.8, or a layout we do not know: no difficulty in the world.
        ("none", level(vec![("LevelName", N::Text("Old"))])),
        // Both layouts at once.
        ("both", {
            let mut data = settings(0);
            data.push(("Difficulty", N::Byte(1)));
            level(data)
        }),
        ("twice", level(classic(vec![("Difficulty", N::Byte(0))]))),
        ("int", {
            let data = classic(vec![])
                .into_iter()
                .map(|(k, v)| {
                    if k == "Difficulty" {
                        (k, N::Int(2))
                    } else {
                        (k, v)
                    }
                })
                .collect();
            level(data)
        }),
        ("out of range", {
            let data = classic(vec![])
                .into_iter()
                .map(|(k, v)| {
                    if k == "Difficulty" {
                        (k, N::Byte(7))
                    } else {
                        (k, v)
                    }
                })
                .collect();
            level(data)
        }),
        ("flag 2", {
            let data = classic(vec![])
                .into_iter()
                .map(|(k, v)| {
                    if k == "allowCommands" {
                        (k, N::Byte(2))
                    } else {
                        (k, v)
                    }
                })
                .collect();
            level(data)
        }),
        ("word", {
            let mut data = settings(0);
            data[4].1 = N::Compound(vec![("difficulty", N::Text("insane"))]);
            level(data)
        }),
        ("settings not a compound", {
            let mut data = settings(0);
            data[4].1 = N::Text("easy");
            level(data)
        }),
        ("Data twice", {
            let mut bytes = vec![10, 0, 0];
            N::Compound(vec![
                ("Data", N::Compound(classic(vec![]))),
                ("Data", N::Compound(classic(vec![]))),
            ])
            .write(&mut bytes);
            bytes
        }),
        (
            "Data a list",
            N::Compound(vec![("Data", N::List(1, vec![N::Byte(2)]))]).root(),
        ),
        ("empty", Vec::new()),
        ("not nbt", b"not nbt at all".to_vec()),
    ];
    let mut tail = level(classic(vec![]));
    tail.extend_from_slice(b"junk");
    cases.push(("trailing bytes", tail));
    let whole = level(classic(vec![]));
    cases.push(("cut", whole[..whole.len() - 3].to_vec()));
    for (what, bytes) in cases {
        assert!(read(&bytes).is_none(), "{what}");
        assert!(
            changed(&bytes, all(Difficulty::Easy, true, true)).is_err(),
            "{what}"
        );
    }
}

#[test]
fn deep_or_huge_files_are_refused_without_panic() {
    // Lists inside lists, deeper than the bound.
    let mut deep = N::Byte(1);
    for _ in 0..40 {
        deep = N::List(deep.kind(), vec![deep]);
    }
    let bytes = level(classic(vec![("deep", deep)]));
    assert!(read(&bytes).is_none());
    // A list that says it holds more than the file has.
    let mut bytes = level(classic(vec![]));
    let at = bytes.len() - 1;
    bytes.splice(
        at..at,
        [9u8, 0, 1, b'x', 1, 0x7F, 0xFF, 0xFF, 0xFF].iter().copied(),
    );
    assert!(read(&bytes).is_none());
}

#[test]
fn mutated_files_never_panic_or_change_other_fields() {
    let good = level(settings(0));
    let mut seed: u32 = 0x2545_F491;
    let mut next = || {
        seed ^= seed << 13;
        seed ^= seed >> 17;
        seed ^= seed << 5;
        seed
    };
    for _ in 0..4000 {
        let mut bytes = good.clone();
        for _ in 0..(next() % 4 + 1) {
            let at = next() as usize % bytes.len();
            bytes[at] = next() as u8;
        }
        if let Ok((Some(out), after)) = changed(&bytes, all(Difficulty::Hard, true, true)) {
            // Whatever it took, the result reads with what was asked.
            let again = read(&out).unwrap();
            assert_eq!(again, after);
            assert_eq!(after.difficulty, Difficulty::Hard);
        }
    }
}

fn gzip(bytes: &[u8]) -> Vec<u8> {
    let mut packed = flate2::write::GzEncoder::new(Vec::new(), flate2::Compression::fast());
    packed.write_all(bytes).unwrap();
    packed.finish().unwrap()
}

fn unpacked(path: &Path) -> Vec<u8> {
    let mut out = Vec::new();
    flate2::read::GzDecoder::new(fs::File::open(path).unwrap())
        .read_to_end(&mut out)
        .unwrap();
    out
}

#[test]
fn a_change_is_written_with_the_old_file_kept() {
    let dir = tempfile::tempdir().unwrap();
    let bytes = level(classic(vec![]));
    fs::write(dir.path().join("level.dat"), gzip(&bytes)).unwrap();
    fs::write(dir.path().join("session.lock"), "☃").unwrap();
    assert!(!in_use(dir.path()));
    let before = rules(dir.path()).unwrap().values;
    let after = set_in(dir.path(), all(Difficulty::Peaceful, true, true)).unwrap();
    assert_eq!(after.values.difficulty, Difficulty::Peaceful);
    assert_eq!(rules(dir.path()).unwrap().values, after.values);
    // The rules from before are kept with the files.
    assert_eq!(after.earlier.map(|e| e.values), Some(before));
    assert_eq!(unpacked(&dir.path().join("level.dat_old")), bytes);
    // The session lock is left as it was.
    assert_eq!(
        fs::read_to_string(dir.path().join("session.lock")).unwrap(),
        "☃"
    );
    // Undo writes the values back: the same file again.
    let undo = RulesChange {
        difficulty: Some(before.difficulty),
        locked: before.locked,
        cheats: before.cheats,
        ..RulesChange::default()
    };
    assert_eq!(set_in(dir.path(), undo).unwrap().values, before);
    assert_eq!(unpacked(&dir.path().join("level.dat")), bytes);
}

#[test]
fn nothing_is_written_when_nothing_changes_or_the_file_is_odd() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("level.dat");
    let bytes = level(classic(vec![]));
    fs::write(&path, gzip(&bytes)).unwrap();
    set_in(dir.path(), all(Difficulty::Normal, false, false)).unwrap();
    assert!(!dir.path().join("level.dat_old").exists());
    fs::write(&path, gzip(b"junk")).unwrap();
    assert!(set_in(dir.path(), all(Difficulty::Hard, false, false)).is_err());
    assert!(rules(dir.path()).is_none());
    assert!(!dir.path().join("level.dat_old").exists());
}

#[test]
fn a_world_whose_lock_is_not_a_file_is_in_use() {
    let dir = tempfile::tempdir().unwrap();
    fs::write(dir.path().join("level.dat"), gzip(&level(classic(vec![])))).unwrap();
    assert!(!in_use(dir.path()), "never opened: no session.lock");
    fs::create_dir(dir.path().join("session.lock")).unwrap();
    assert!(in_use(dir.path()));
    assert!(rules(dir.path()).unwrap().in_use);
    let refused = set_in(dir.path(), all(Difficulty::Hard, false, false)).unwrap_err();
    assert_eq!(refused.code, ErrorCode::InstanceBusy);
    assert!(!dir.path().join("level.dat_old").exists());
}

#[cfg(unix)]
#[test]
fn a_linked_session_lock_is_in_use_and_not_followed() {
    let dir = tempfile::tempdir().unwrap();
    let elsewhere = tempfile::NamedTempFile::new().unwrap();
    std::os::unix::fs::symlink(elsewhere.path(), dir.path().join("session.lock")).unwrap();
    assert!(in_use(dir.path()));
}

/// A link the game left for its saves folder: the lock found through it is not
/// opened, and the world counts as in use.
#[cfg(unix)]
#[test]
fn a_lock_reached_through_a_linked_saves_folder_is_not_opened() {
    let dir = tempfile::tempdir().unwrap();
    let outside = dir.path().join("outside");
    fs::create_dir_all(outside.join("W")).unwrap();
    fs::write(outside.join("W/level.dat"), gzip(&level(classic(vec![])))).unwrap();
    fs::write(outside.join("W/session.lock"), "theirs").unwrap();
    let game = dir.path().join("game");
    fs::create_dir(&game).unwrap();
    std::os::unix::fs::symlink(&outside, game.join("saves")).unwrap();
    let world = game.join("saves/W");
    assert!(in_use(&world));
    assert!(set_in(&world, all(Difficulty::Hard, false, false)).is_err());
    assert!(!outside.join("W/level.dat_old").exists());
}

#[test]
fn a_change_from_the_page_takes_only_known_words() {
    let ok: RulesChange =
        serde_json::from_str(r#"{"difficulty":"hard","locked":true,"cheats":false}"#).unwrap();
    assert_eq!(ok, all(Difficulty::Hard, true, false));
    for bad in [
        r#"{"difficulty":"insane"}"#,
        r#"{"difficulty":3}"#,
        r#"{"locked":"yes"}"#,
        r#"{"cheats":1}"#,
        r#"{"gameType":"creative"}"#,
        r#"{"difficulty":"Hard"}"#,
    ] {
        assert!(serde_json::from_str::<RulesChange>(bad).is_err(), "{bad}");
    }
}

/// A `level.dat` the game wrote: 26.4 Snapshot 8, single player, after a game.
/// Kept as base64 text, since the public tree takes no binary file of this kind.
const REAL_26: &str = include_str!("../../../tests/fixtures/worlds/level-26.4-snapshot-8.dat.b64");

/// The `level.dat` bytes of a fixture kept as base64 text.
fn fixture(text: &str) -> Vec<u8> {
    use base64::Engine as _;
    let text: String = text.split_whitespace().collect();
    base64::engine::general_purpose::STANDARD
        .decode(text)
        .unwrap()
}

fn gunzip(packed: &[u8]) -> Vec<u8> {
    let mut out = Vec::new();
    flate2::read::GzDecoder::new(packed)
        .read_to_end(&mut out)
        .unwrap();
    out
}

#[test]
fn a_world_of_the_26_game_reads_and_changes() {
    let bytes = gunzip(&fixture(REAL_26));
    let rules = read(&bytes).unwrap();
    assert_eq!(
        rules,
        Flat {
            layout: Layout::Settings,
            difficulty: Difficulty::Easy,
            locked: Some(false),
            hardcore: false,
            cheats: Some(false),
            mode: Some(GameMode::Survival),
        }
    );
    let (out, after) = changed(&bytes, all(Difficulty::Hard, true, true)).unwrap();
    let out = out.unwrap();
    assert_eq!(read(&out).unwrap(), after);
    assert_eq!(after.difficulty, Difficulty::Hard);
    // The page's own reading agrees.
    let dir = tempfile::tempdir().unwrap();
    fs::write(dir.path().join("level.dat"), gzip(&out)).unwrap();
    let game = dir.path();
    let saves = game.join("saves").join("World");
    fs::create_dir_all(&saves).unwrap();
    fs::write(saves.join("level.dat"), gzip(&out)).unwrap();
    let details = crate::worlds::saves::details(game, "World").unwrap();
    assert_eq!(details.difficulty, Some(Difficulty::Hard));
    assert_eq!(details.cheats, Some(true));
    let shown = details.rules.unwrap();
    assert_eq!(flat(shown.layout, shown.values), after);
}

/// A `level.dat` the game wrote: 1.21.10, single player, after a game.
const REAL_1_21: &str = include_str!("../../../tests/fixtures/worlds/level-1.21.10.dat.b64");

#[test]
fn a_world_of_the_1_21_game_reads_and_changes_three_bytes() {
    let bytes = gunzip(&fixture(REAL_1_21));
    let rules = read(&bytes).unwrap();
    assert_eq!(rules.layout, Layout::Classic);
    assert_eq!(rules.difficulty, Difficulty::Easy);
    assert_eq!(rules.locked, Some(false));
    assert_eq!(rules.cheats, Some(false));
    let (out, after) = changed(&bytes, all(Difficulty::Peaceful, true, true)).unwrap();
    let out = out.unwrap();
    assert_eq!(out.len(), bytes.len());
    assert_eq!(bytes.iter().zip(&out).filter(|(a, b)| a != b).count(), 3);
    assert_eq!(read(&out).unwrap(), after);
}

// ---------------------------------------------------------------------------
// Stage 2: the player's mode, hardcore, worlds before 1.8, the copy.

const WHO: [i32; 4] = [0x0353_E271, -0x6993_C7CD, -0x7760_BF76, 0x1929_D7F2];

fn who() -> uuid::Uuid {
    let mut bytes = [0u8; 16];
    for (i, n) in WHO.iter().enumerate() {
        bytes[i * 4..i * 4 + 4].copy_from_slice(&n.to_be_bytes());
    }
    uuid::Uuid::from_bytes(bytes)
}

/// A 26.1+ world's `Data` with its single player, `hardcore` as given.
fn modern(hardcore: i8, game_type: i32) -> Vec<(&'static str, N)> {
    vec![
        ("DataVersion", N::Int(5128)),
        ("GameType", N::Int(game_type)),
        ("allowCommands", N::Byte(0)),
        (
            "difficulty_settings",
            N::Compound(vec![
                (
                    "difficulty",
                    N::Text(if hardcore == 1 { "hard" } else { "easy" }),
                ),
                ("hardcore", N::Byte(hardcore)),
                ("locked", N::Byte(0)),
            ]),
        ),
        ("singleplayer_uuid", N::Ints(WHO.to_vec())),
        ("LevelName", N::Text("New")),
    ]
}

/// A player's own file with `playerGameType`.
fn player(mode: i32) -> Vec<u8> {
    N::Compound(vec![
        ("DataVersion", N::Int(5128)),
        ("playerGameType", N::Int(mode)),
        (
            "Inventory",
            N::List(
                10,
                vec![N::Compound(vec![("id", N::Text("minecraft:dirt"))])],
            ),
        ),
        ("Health", N::Long(20)),
    ])
    .root()
}

/// A game folder with the world `W` in its saves; the world's folder.
fn world_in(game: &Path, level: &[u8], own: Option<&[u8]>) -> PathBuf {
    let dir = game.join("saves").join("W");
    fs::create_dir_all(&dir).unwrap();
    fs::write(dir.join("level.dat"), gzip(level)).unwrap();
    if let Some(own) = own {
        let data = dir.join("players").join("data");
        fs::create_dir_all(&data).unwrap();
        fs::write(data.join(format!("{}.dat", who().hyphenated())), gzip(own)).unwrap();
    }
    dir
}

fn own_file(dir: &Path) -> PathBuf {
    dir.join("players")
        .join("data")
        .join(format!("{}.dat", who().hyphenated()))
}

fn mode(m: GameMode) -> RulesChange {
    RulesChange {
        mode: Some(m),
        ..RulesChange::default()
    }
}

#[test]
fn the_classic_mode_is_the_players_own_and_both_change() {
    let mut data = classic(vec![]);
    data.push((
        "Player",
        N::Compound(vec![("playerGameType", N::Int(1)), ("Score", N::Int(4))]),
    ));
    let bytes = level(data);
    assert_eq!(read(&bytes).unwrap().mode, Some(GameMode::Creative));
    let (out, after) = changed(&bytes, mode(GameMode::Adventure)).unwrap();
    let out = out.unwrap();
    assert_eq!(after.mode, Some(GameMode::Adventure));
    // GameType from 0 and playerGameType from 1, to 2: two bytes.
    assert_eq!(bytes.iter().zip(&out).filter(|(a, b)| a != b).count(), 2);
    // Without the player, the world's own mode.
    assert_eq!(
        read(&level(classic(vec![]))).unwrap().mode,
        Some(GameMode::Survival)
    );
    // An odd mode leaves the mode out, not the rest.
    let odd = level(
        classic(vec![])
            .into_iter()
            .map(|(k, v)| {
                if k == "GameType" {
                    (k, N::Int(9))
                } else {
                    (k, v)
                }
            })
            .collect(),
    );
    let found = read(&odd).unwrap();
    assert_eq!(found.mode, None);
    assert!(changed(&odd, mode(GameMode::Creative)).is_err());
    assert!(changed(&odd, all(Difficulty::Hard, false, false)).is_ok());
}

#[test]
fn the_26_mode_is_in_the_players_file() {
    let game = tempfile::tempdir().unwrap();
    let own = player(3);
    let dir = world_in(game.path(), &level(modern(0, 0)), Some(&own));
    let found = rules(&dir).unwrap();
    assert_eq!(found.layout, Layout::Settings);
    assert_eq!(found.values.mode, Some(GameMode::Spectator));
    let after = set_in(&dir, mode(GameMode::Creative)).unwrap();
    assert_eq!(after.values.mode, Some(GameMode::Creative));
    assert_eq!(rules(&dir).unwrap().values.mode, Some(GameMode::Creative));
    // The player's old file stays beside the new one, the rest of it as it was.
    let mut old = own_file(&dir).into_os_string();
    old.push("_old");
    assert_eq!(unpacked(Path::new(&old)), own);
    let now = unpacked(&own_file(&dir));
    assert_eq!(now.len(), own.len());
    assert_eq!(own.iter().zip(&now).filter(|(a, b)| a != b).count(), 1);
    // The world's own mode follows.
    let level_now = unpacked(&dir.join("level.dat"));
    let spots = spots(&level_now).unwrap();
    assert_eq!(int_at(&level_now, &spots, GAME_TYPE), Some(1));
}

#[test]
fn a_26_world_without_the_players_file_changes_the_worlds_mode() {
    let game = tempfile::tempdir().unwrap();
    let dir = world_in(game.path(), &level(modern(0, 2)), None);
    assert_eq!(rules(&dir).unwrap().values.mode, Some(GameMode::Adventure));
    set_in(&dir, mode(GameMode::Survival)).unwrap();
    assert_eq!(rules(&dir).unwrap().values.mode, Some(GameMode::Survival));
    assert!(!dir.join("players").exists());
}

#[test]
fn an_odd_players_file_is_not_written() {
    let game = tempfile::tempdir().unwrap();
    let dir = world_in(game.path(), &level(modern(0, 0)), Some(b"junk"));
    fs::write(own_file(&dir), b"junk").unwrap();
    // Not gzip at all: the world is not changed.
    assert!(rules(&dir).is_none());
    // Gzip, but not NBT: the mode is left out, the difficulty still changes.
    fs::write(own_file(&dir), gzip(b"junk")).unwrap();
    let found = rules(&dir).unwrap();
    assert_eq!(found.values.mode, None);
    assert!(set_in(&dir, mode(GameMode::Creative)).is_err());
    set_in(&dir, all(Difficulty::Hard, false, false)).unwrap();
    assert_eq!(fs::read(own_file(&dir)).unwrap(), gzip(b"junk"));
    #[cfg(unix)]
    {
        let elsewhere = tempfile::NamedTempFile::new().unwrap();
        fs::write(elsewhere.path(), gzip(&player(0))).unwrap();
        fs::remove_file(own_file(&dir)).unwrap();
        std::os::unix::fs::symlink(elsewhere.path(), own_file(&dir)).unwrap();
        assert!(rules(&dir).is_none(), "a link is never read or written");
    }
}

#[test]
fn hardcore_turns_into_normal_survival_and_back() {
    let make_normal = RulesChange {
        hardcore: Some(false),
        mode: Some(GameMode::Survival),
        ..RulesChange::default()
    };
    // 26.x: the flag in difficulty_settings; a dead player watches as a spectator.
    let game = tempfile::tempdir().unwrap();
    let dir = world_in(game.path(), &level(modern(1, 0)), Some(&player(3)));
    let found = rules(&dir).unwrap();
    assert!(found.values.hardcore);
    let after = set_in(&dir, make_normal).unwrap();
    assert!(!after.values.hardcore);
    assert_eq!(after.values.mode, Some(GameMode::Survival));
    assert_eq!(after.values.difficulty, Difficulty::Hard);
    // Now the difficulty and its lock change again.
    set_in(&dir, all(Difficulty::Easy, true, false)).unwrap();
    // Back to hardcore: on Hard again.
    let back = set_in(
        &dir,
        RulesChange {
            hardcore: Some(true),
            ..RulesChange::default()
        },
    )
    .unwrap();
    assert!(back.values.hardcore);
    assert_eq!(back.values.difficulty, Difficulty::Hard);

    // Up to 25.x: the flag at the top of Data.
    let mut data = classic(vec![]);
    for (k, v) in &mut data {
        if *k == "hardcore" {
            *v = N::Byte(1);
        }
        if *k == "Difficulty" {
            *v = N::Byte(3);
        }
    }
    let (out, after) = changed(&level(data), make_normal).unwrap();
    assert!(out.is_some());
    assert!(!after.hardcore);
    // A world without a hardcore flag cannot be made hardcore.
    let plain = level(vec![
        ("Difficulty", N::Byte(1)),
        ("LevelName", N::Text("Old")),
    ]);
    let to_hardcore = RulesChange {
        hardcore: Some(true),
        ..RulesChange::default()
    };
    assert!(changed(&plain, to_hardcore).is_err());
}

/// A world before 1.8: no difficulty of its own, no data version.
fn ancient() -> Vec<u8> {
    level(vec![
        ("GameType", N::Int(0)),
        ("hardcore", N::Byte(0)),
        ("allowCommands", N::Byte(0)),
        ("LevelName", N::Text("Old")),
        ("version", N::Int(19133)),
    ])
}

#[test]
fn a_world_before_1_8_takes_the_installations_difficulty() {
    let game = tempfile::tempdir().unwrap();
    let dir = world_in(game.path(), &ancient(), None);
    // Without options.txt there is nothing to change.
    assert!(rules(&dir).is_none());
    fs::write(
        game.path().join("options.txt"),
        "invertYMouse:false\r\ndifficulty:1\r\nfov:0.0\r\n",
    )
    .unwrap();
    let found = rules(&dir).unwrap();
    assert_eq!(found.layout, Layout::Options);
    assert_eq!(found.values.difficulty, Difficulty::Easy);
    assert_eq!(found.values.locked, None);
    assert!(
        set_in(&dir, all(Difficulty::Hard, true, false)).is_err(),
        "no lock"
    );
    let after = set_in(
        &dir,
        RulesChange {
            difficulty: Some(Difficulty::Hard),
            ..RulesChange::default()
        },
    )
    .unwrap();
    assert_eq!(after.values.difficulty, Difficulty::Hard);
    assert_eq!(
        fs::read_to_string(game.path().join("options.txt")).unwrap(),
        "invertYMouse:false\r\ndifficulty:3\r\nfov:0.0\r\n"
    );
    assert!(
        !dir.join("level.dat_old").exists(),
        "the world itself is not written"
    );
    // A value the game does not write is not taken.
    fs::write(game.path().join("options.txt"), "difficulty:7\n").unwrap();
    assert!(rules(&dir).is_none());
}

#[test]
fn the_copy_keeps_the_first_rules_for_a_week() {
    let game = tempfile::tempdir().unwrap();
    let own = player(0);
    let dir = world_in(game.path(), &level(modern(0, 0)), Some(&own));
    let copies = game.path().join("copies");
    let key = copy_key("instance", "W");
    let place = Place {
        dir: &dir,
        copies: &copies,
        key: &key,
    };
    let start = Utc::now();
    let before = rules(&dir).unwrap().values;
    assert!(earlier(&copies, &key, start).is_none());
    set(place, all(Difficulty::Hard, false, true), start).unwrap();
    let kept = earlier(&copies, &key, start).unwrap();
    assert_eq!(kept.values, before);
    assert_eq!(
        fs::read(copies.join(&key).join("player.dat")).unwrap(),
        gzip(&own)
    );
    assert_eq!(
        unpacked(&copies.join(&key).join("level.dat")),
        level(modern(0, 0))
    );
    // A second change keeps the first copy.
    let later = start + chrono::Duration::days(2);
    set(place, mode(GameMode::Creative), later).unwrap();
    assert_eq!(earlier(&copies, &key, later).unwrap(), kept);
    // A week on it is gone, and the next change keeps a new one.
    let week = start + chrono::Duration::days(8);
    assert!(earlier(&copies, &key, week).is_none());
    assert_eq!(prune(&copies, week), 1);
    assert!(!copies.join(&key).exists());
    let after = set(place, all(Difficulty::Peaceful, false, true), week).unwrap();
    assert_eq!(after.earlier.unwrap().values.mode, Some(GameMode::Creative));
    // The key says nothing of the world.
    assert_eq!(key.len(), 64);
    assert!(!key.contains('W'));
}

#[test]
fn junk_in_the_copies_is_never_read_as_rules() {
    let copies = tempfile::tempdir().unwrap();
    let key = copy_key("i", "w");
    fs::create_dir_all(copies.path().join(&key)).unwrap();
    for junk in [
        &b"{"[..],
        b"{\"difficulty\":\"hard\"}",
        b"{\"difficulty\":\"insane\",\"locked\":null,\"hardcore\":false,\"cheats\":null,\"mode\":null,\"at\":1}",
    ] {
        fs::write(copies.path().join(&key).join("rules.json"), junk).unwrap();
        assert!(earlier(copies.path(), &key, Utc::now()).is_none());
    }
    // A copy dated in the future is not fresh.
    let future = Earlier {
        values: Values {
            difficulty: Difficulty::Easy,
            locked: None,
            hardcore: false,
            cheats: None,
            mode: None,
            game_rules: GameRules::default(),
        },
        at: (Utc::now() + chrono::Duration::days(3)).timestamp_millis(),
        world: None,
    };
    fs::write(
        copies.path().join(&key).join("rules.json"),
        serde_json::to_vec(&future).unwrap(),
    )
    .unwrap();
    assert!(earlier(copies.path(), &key, Utc::now()).is_none());
    // Other names in the folder are left alone.
    fs::write(copies.path().join("notes.txt"), "mine").unwrap();
    assert_eq!(prune(copies.path(), Utc::now()), 1);
    assert!(copies.path().join("notes.txt").exists());
}

#[test]
fn a_change_from_the_page_takes_known_modes_only() {
    let ok: RulesChange = serde_json::from_str(r#"{"mode":"spectator","hardcore":false}"#).unwrap();
    assert_eq!(ok.mode, Some(GameMode::Spectator));
    for bad in [r#"{"mode":"god"}"#, r#"{"mode":1}"#, r#"{"hardcore":"no"}"#] {
        assert!(serde_json::from_str::<RulesChange>(bad).is_err(), "{bad}");
    }
}

// ---------------------------------------------------------------------------
// Game rules (stage 4).

fn rules_of(level: &[u8]) -> GameRules {
    super::read(only(level)).unwrap().values.game_rules
}

fn game_rules(set: impl FnOnce(&mut GameRules)) -> RulesChange {
    let mut asked = GameRules::default();
    set(&mut asked);
    RulesChange {
        game_rules: Some(asked),
        ..RulesChange::default()
    }
}

#[test]
fn classic_game_rules_are_words_and_only_those_there_change() {
    let bytes = level(classic(vec![]));
    assert_eq!(
        rules_of(&bytes),
        GameRules {
            keep_inventory: Some(false),
            ..GameRules::default()
        }
    );
    let (plan, _) = plan(only(&bytes), game_rules(|r| r.keep_inventory = Some(true))).unwrap();
    let out = plan.level.unwrap();
    assert_eq!(rules_of(&out).keep_inventory, Some(true));
    // One word shorter, and every other tag as it was.
    assert_eq!(out.len() + 1, bytes.len());
    assert_eq!(read(&out), read(&bytes));
    // A rule the world does not have is not added.
    assert!(plan_err(
        &bytes,
        game_rules(|r| r.fire_spread = Some(false))
    ));
    // A word the game would not write leaves the rule out, and it cannot change.
    let odd = level(classic(vec![]))
        .windows(5)
        .position(|w| w == b"false")
        .map(|at| {
            let mut b = bytes.clone();
            b[at..at + 5].copy_from_slice(b"FALSE");
            b
        })
        .unwrap();
    assert_eq!(rules_of(&odd).keep_inventory, None);
    assert!(plan_err(
        &odd,
        game_rules(|r| r.keep_inventory = Some(true))
    ));
}

fn plan_err(bytes: &[u8], change: RulesChange) -> bool {
    plan(only(bytes), change).is_err()
}

#[test]
fn the_1_21_game_rules_read_from_a_real_world() {
    let bytes = gunzip(&fixture(REAL_1_21));
    assert_eq!(
        rules_of(&bytes),
        GameRules {
            keep_inventory: Some(false),
            daylight_cycle: Some(true),
            weather_cycle: Some(true),
            mob_griefing: Some(true),
            fire_spread: Some(true),
            immediate_respawn: Some(false),
        }
    );
    let all_flipped = game_rules(|r| {
        *r = GameRules {
            keep_inventory: Some(true),
            daylight_cycle: Some(false),
            weather_cycle: Some(false),
            mob_griefing: Some(false),
            fire_spread: Some(false),
            immediate_respawn: Some(true),
        }
    });
    let (plan, after) = plan(only(&bytes), all_flipped).unwrap();
    let out = plan.level.unwrap();
    assert_eq!(rules_of(&out), after.game_rules);
    assert_eq!(read(&out), read(&bytes));
}

/// `game_rules.dat` of a 26.1+ world.
fn rules_file(fire: i32, keep: i8) -> Vec<u8> {
    N::Compound(vec![
        (
            "data",
            N::Compound(vec![
                ("minecraft:spawn_monsters", N::Byte(1)),
                ("minecraft:keep_inventory", N::Byte(keep)),
                ("minecraft:advance_time", N::Byte(1)),
                ("minecraft:advance_weather", N::Byte(1)),
                ("minecraft:mob_griefing", N::Byte(1)),
                ("minecraft:fire_spread_radius_around_player", N::Int(fire)),
                ("minecraft:immediate_respawn", N::Byte(0)),
                ("minecraft:random_tick_speed", N::Int(3)),
            ]),
        ),
        ("DataVersion", N::Int(5128)),
    ])
    .root()
}

fn rules_path(dir: &Path) -> PathBuf {
    dir.join("data").join("minecraft").join("game_rules.dat")
}

fn with_rules(game: &Path, file: &[u8]) -> PathBuf {
    let dir = world_in(game, &level(modern(0, 0)), Some(&player(0)));
    fs::create_dir_all(rules_path(&dir).parent().unwrap()).unwrap();
    fs::write(rules_path(&dir), gzip(file)).unwrap();
    dir
}

#[test]
fn the_26_game_rules_are_in_their_own_file() {
    let game = tempfile::tempdir().unwrap();
    let dir = with_rules(game.path(), &rules_file(128, 0));
    let shown = rules(&dir).unwrap();
    assert_eq!(shown.layout, Layout::Settings);
    assert_eq!(
        shown.values.game_rules,
        GameRules {
            keep_inventory: Some(false),
            daylight_cycle: Some(true),
            weather_cycle: Some(true),
            mob_griefing: Some(true),
            fire_spread: Some(true),
            immediate_respawn: Some(false),
        }
    );
    let level_before = fs::read(dir.join("level.dat")).unwrap();
    let after = set_in(
        &dir,
        game_rules(|r| {
            r.keep_inventory = Some(true);
            r.fire_spread = Some(false);
        }),
    )
    .unwrap();
    assert_eq!(after.values.game_rules.keep_inventory, Some(true));
    assert_eq!(after.values.game_rules.fire_spread, Some(false));
    // Only the rules file changed, by exactly those two tags; its old one is kept.
    assert_eq!(fs::read(dir.join("level.dat")).unwrap(), level_before);
    let now = unpacked(&rules_path(&dir));
    let tags = spots(&now).unwrap();
    assert_eq!(
        byte_at(&now, &tags, Rule::KeepInventory.settings()),
        Some(1)
    );
    assert_eq!(int_at(&now, &tags, Rule::FireSpread.settings()), Some(0));
    assert_eq!(
        int_at(&now, &tags, &["data", "minecraft:random_tick_speed"]),
        Some(3)
    );
    assert_eq!(
        unpacked(&dir.join("data/minecraft/game_rules.dat_old")),
        rules_file(128, 0)
    );
    assert_eq!(
        rules(&dir).unwrap().values.game_rules,
        after.values.game_rules
    );
    // The copy keeps the rules file from before.
    let copy = dir.join("rules-copies").join(copy_key("i", "w"));
    assert_eq!(
        fs::read(copy.join("game_rules.dat")).unwrap(),
        gzip(&rules_file(128, 0))
    );
    // Fire turned on again spreads around players as a new world's does.
    set_in(&dir, game_rules(|r| r.fire_spread = Some(true))).unwrap();
    let now = unpacked(&rules_path(&dir));
    assert_eq!(
        int_at(&now, &spots(&now).unwrap(), Rule::FireSpread.settings()),
        Some(FIRE_RADIUS)
    );
}

#[test]
fn fire_everywhere_is_on_and_odd_26_rules_are_left_out() {
    assert_eq!(settings_rules(&rules_file(-1, 0)).fire_spread, Some(true));
    assert_eq!(settings_rules(&rules_file(0, 0)).fire_spread, Some(false));
    assert_eq!(settings_rules(&rules_file(-5, 0)).fire_spread, None);
    assert_eq!(settings_rules(&rules_file(128, 7)).keep_inventory, None);
    assert_eq!(settings_rules(b"junk"), GameRules::default());
    // A rules file that does not read hides the rules, not the rest.
    let game = tempfile::tempdir().unwrap();
    let dir = with_rules(game.path(), b"not nbt");
    fs::write(rules_path(&dir), b"not gzip").unwrap();
    let shown = rules(&dir).unwrap();
    assert_eq!(shown.values.game_rules, GameRules::default());
    assert!(set_in(&dir, game_rules(|r| r.keep_inventory = Some(true))).is_err());
    assert!(set_in(&dir, all(Difficulty::Hard, false, true)).is_ok());
    assert_eq!(fs::read(rules_path(&dir)).unwrap(), b"not gzip");
    // A link in its place is not followed.
    #[cfg(unix)]
    {
        let other = game.path().join("elsewhere.dat");
        fs::write(&other, gzip(&rules_file(128, 0))).unwrap();
        fs::remove_file(rules_path(&dir)).unwrap();
        std::os::unix::fs::symlink(&other, rules_path(&dir)).unwrap();
        assert_eq!(rules(&dir).unwrap().values.game_rules, GameRules::default());
        assert!(set_in(&dir, game_rules(|r| r.keep_inventory = Some(true))).is_err());
        assert_eq!(fs::read(&other).unwrap(), gzip(&rules_file(128, 0)));
    }
}

#[test]
fn game_rules_from_the_page_take_known_names_only() {
    let ok: RulesChange =
        serde_json::from_str(r#"{"gameRules":{"keepInventory":true,"fireSpread":false}}"#).unwrap();
    assert_eq!(
        ok.game_rules.unwrap(),
        GameRules {
            keep_inventory: Some(true),
            fire_spread: Some(false),
            ..GameRules::default()
        }
    );
    for bad in [
        r#"{"gameRules":{"keepInventory":1}}"#,
        r#"{"gameRules":{"randomTickSpeed":true}}"#,
        r#"{"gameRules":{"minecraft:keep_inventory":true}}"#,
        r#"{"gameRules":[true]}"#,
    ] {
        assert!(serde_json::from_str::<RulesChange>(bad).is_err(), "{bad}");
    }
    // A copy kept before game rules has none of them.
    let old: Earlier = serde_json::from_str(
        r#"{"difficulty":"easy","locked":false,"hardcore":false,"cheats":false,"mode":null,"at":1}"#,
    )
    .unwrap();
    assert_eq!(old.values.game_rules, GameRules::default());
}

#[cfg(unix)]
#[test]
fn links_the_game_left_beside_its_files_are_never_written_through() {
    use std::os::unix::fs::symlink;
    let game = tempfile::tempdir().unwrap();
    let dir = with_rules(game.path(), &rules_file(128, 0));
    let outside = game.path().join("authorized_keys");
    fs::write(&outside, "KEEP").unwrap();
    symlink(&outside, dir.join("data/minecraft/game_rules.dat_old")).unwrap();
    symlink(&outside, dir.join("level.dat_old")).unwrap();
    set_in(&dir, game_rules(|r| r.keep_inventory = Some(true))).unwrap();
    assert_eq!(fs::read_to_string(&outside).unwrap(), "KEEP");
    let old = fs::symlink_metadata(dir.join("data/minecraft/game_rules.dat_old")).unwrap();
    assert!(old.is_file());
    assert_eq!(
        unpacked(&dir.join("data/minecraft/game_rules.dat_old")),
        rules_file(128, 0)
    );
    // A linked players folder: the world's rules are not changed at all.
    let elsewhere = game.path().join("elsewhere");
    fs::rename(dir.join("players"), &elsewhere).unwrap();
    symlink(&elsewhere, dir.join("players")).unwrap();
    let own = fs::read(elsewhere.join(format!("data/{}.dat", who().hyphenated()))).unwrap();
    assert!(set_in(&dir, all(Difficulty::Hard, false, true)).is_err());
    assert_eq!(
        fs::read(elsewhere.join(format!("data/{}.dat", who().hyphenated()))).unwrap(),
        own
    );
    assert!(
        !elsewhere
            .join(format!("data/{}.dat_old", who().hyphenated()))
            .exists()
    );
}

#[test]
fn a_shared_map_leaves_its_single_player_out() {
    let player = N::Compound(vec![
        ("playerGameType", N::Int(0)),
        (
            "Inventory",
            N::List(
                10,
                vec![N::Compound(vec![("id", N::Text("minecraft:diamond"))])],
            ),
        ),
        ("Pos", N::List(4, vec![N::Long(1), N::Long(2)])),
    ]);
    let with = level(classic(vec![("Player", player)]));
    let cut = without_player(&with).unwrap();
    assert!(!has(&super::spots(&cut).unwrap(), &["Data", "Player"]));
    // Everything else stays as it was.
    assert_eq!(cut, level(classic(vec![])));
    assert_eq!(read(&cut).unwrap().difficulty, Difficulty::Normal);
    // No player: the same bytes; junk or a player that is not a compound: none.
    let without = level(classic(vec![]));
    assert_eq!(without_player(&without).unwrap(), without);
    assert!(without_player(b"junk").is_none());
    assert!(without_player(&level(classic(vec![("Player", N::Int(1))]))).is_none());
}

#[test]
fn a_shared_map_leaves_its_single_players_id_out() {
    let with = level(modern(0, 0));
    let cut = without_player(&with).unwrap();
    assert!(!has(
        &super::spots(&cut).unwrap(),
        &["Data", "singleplayer_uuid"]
    ));
    let mut rest = modern(0, 0);
    rest.retain(|(name, _)| *name != "singleplayer_uuid");
    assert_eq!(cut, level(rest));
    // An id of another type is not cut blindly.
    let odd = level(vec![("singleplayer_uuid", N::Int(1))]);
    assert!(without_player(&odd).is_none());
}

#[test]
fn a_world_from_before_a_rule_is_told_from_one_that_keeps_it() {
    let game = tempfile::tempdir().unwrap();
    let rule = "spawnChunkRadius";
    assert!(every_world_has(game.path(), rule), "no worlds yet");
    let put = |folder: &str, rules: Vec<(&'static str, N)>| {
        let dir = game.path().join("saves").join(folder);
        std::fs::create_dir_all(&dir).unwrap();
        let level = N::Compound(vec![(
            "Data",
            N::Compound(vec![("GameRules", N::Compound(rules))]),
        )]);
        let mut bytes = vec![10, 0, 0];
        level.write(&mut bytes);
        let file = std::fs::File::create(dir.join("level.dat")).unwrap();
        let mut gz = flate2::write::GzEncoder::new(file, flate2::Compression::fast());
        gz.write_all(&bytes).unwrap();
        gz.finish().unwrap();
    };
    put("new", vec![(rule, N::Text("2"))]);
    assert!(every_world_has(game.path(), rule));
    put("old", vec![("doFireTick", N::Text("true"))]);
    assert!(!every_world_has(game.path(), rule));
    put("old", vec![(rule, N::Text("2"))]);
    std::fs::write(game.path().join("saves/new/level.dat"), b"junk").unwrap();
    assert!(!every_world_has(game.path(), rule));
}

#[test]
fn a_new_world_of_the_same_name_is_not_offered_the_old_rules() {
    let game = tempfile::tempdir().unwrap();
    let dir = world_in(
        game.path(),
        &level(classic(vec![("RandomSeed", N::Long(42))])),
        None,
    );
    let copies = game.path().join("copies");
    let key = copy_key("instance", "W");
    let place = Place {
        dir: &dir,
        copies: &copies,
        key: &key,
    };
    let now = Utc::now();
    assert_eq!(world_seed(&dir), Some(42));
    set(place, all(Difficulty::Hard, false, true), now).unwrap();
    assert!(earlier_of(&copies, &key, &dir, now).is_some());
    // Deleted, and another world made under the same folder name.
    fs::remove_dir_all(&dir).unwrap();
    world_in(
        game.path(),
        &level(classic(vec![("RandomSeed", N::Long(7))])),
        None,
    );
    assert!(earlier_of(&copies, &key, &dir, now).is_none());
    // Its first change keeps its own copy.
    let after = set(place, all(Difficulty::Peaceful, false, true), now).unwrap();
    assert_eq!(after.earlier.unwrap().world, Some(7));
    forget(&copies, &key);
    assert!(earlier(&copies, &key, now).is_none());
}
