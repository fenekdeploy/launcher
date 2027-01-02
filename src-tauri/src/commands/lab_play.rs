//! Debug builds only: Firebase Test Lab's real game.
//! Test Lab starts the debug APK's launcher as a Game Loop test; on Test Lab's own
//! phones the Kotlin side leaves `files/lab-play` (LabPlay in the debug source set), and the
//! launcher's page (`src/app/labPlay.ts`) then makes an installation, puts a new world in
//! it and plays it, saying each step in the system log for `.github/test-lab/run.mjs`.
//! These commands are that page's only ways in; a release build has none of them.

use std::io::Write;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU8, Ordering};

use tauri::{AppHandle, Manager, Runtime, State};

use crate::error::{LauncherError, LauncherResult};
use crate::state::AppState;
use crate::storage::paths::InstanceId;

/// The file the Kotlin side leaves (`LabPlay.FILE`), in the app's files folder.
const ASKED: &str = "lab-play";
/// The world's folder in the installation's saves, as `src/app/labPlay.ts` opens it.
pub const WORLD: &str = "lab";
/// A fixed seed: every phone gets the same land.
const SEED: i64 = 20_261_206;
/// What Test Lab asked to try, by the words after `play` in the file (LabPlay), one bit a
/// try: [`NEAR`], [`TWICE`], [`LATEST`], [`STEPS`], [`VULKAN`], [`OLD`],
/// [`ZINK`] and [`PACK`].
static TRIES: AtomicU8 = AtomicU8::new(0);
/// `near`: the game draws 2 chunks and simulates the fewest it can, 5.
const NEAR: u8 = 1;
/// `twice`: the page starts the game twice and the second start is measured, as a player's
/// next game finds what the first one kept (the shaders MobileGlues translated).
const TWICE: u8 = 2;
/// `latest`: the page plays [`LabGame::Newest`] instead of 1.21.4.
const LATEST: u8 = 4;
/// `steps`: the game catches its world up its own way, up to 10 steps before a frame, with
/// no part of the agent for it, on a phone whose rules limit their time
/// (`phone_pace::catch_up`).
const STEPS: u8 = 8;
/// `vulkan`: the installation asks for Vulkan, as a player's own choice in its settings
/// does, on a phone whose chip "Smoothest" does not trust with it yet.
const VULKAN: u8 = 16;
/// `old`: the page plays [`LabGame::Old`], which draws through gl4es (before 1.17) and opens
/// no world by itself: the Kotlin side presses its menu (MenuLab).
const OLD: u8 = 32;
/// `zink`: the installation asks for zink, as a player's own choice in its settings does; a
/// phone it is not offered on draws as usual, and its log has no zink context.
const ZINK: u8 = 64;
/// `pack`: the page installs [`PACK_VERSION`] from the catalog instead of a bare game, and
/// plays [`LabGame::Packed`] in it.
const PACK: u8 = 128;
/// The catalog's version of the modpack [`PACK`] plays: Cobblemon Official Modpack 1.8.4
/// (Fabric, 75 mods, Sodium among them), which the phone lab measured on its own phones.
const PACK_VERSION: &str = "01a17e7e-5595-74b8-a7a9-2698aec97390";

/// The games the lab plays, each with its own layout of the world's files: a game opens a
/// world of an older one only after asking about a backup or not at all, and nobody
/// answers there.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum LabGame {
    /// 1.16.5.
    Old,
    /// 1.21.1, the game of the modpack [`PACK_VERSION`].
    Packed,
    /// 1.21.4, the one played by default.
    Usual,
    /// 26.4.1, the newest release the lab knows.
    Newest,
}

impl LabGame {
    const ALL: [Self; 4] = [Self::Old, Self::Packed, Self::Usual, Self::Newest];

    /// The one whose layout the world of an installation of `version_id` gets.
    pub fn of(version_id: &str) -> Self {
        Self::ALL
            .into_iter()
            .find(|game| game.version() == version_id)
            .unwrap_or(Self::Usual)
    }

    fn asked(tries: u8) -> Self {
        if tries & PACK != 0 {
            Self::Packed
        } else if tries & LATEST != 0 {
            Self::Newest
        } else if tries & OLD != 0 {
            Self::Old
        } else {
            Self::Usual
        }
    }

    const fn version(self) -> &'static str {
        match self {
            Self::Old => "1.16.5",
            Self::Packed => "1.21.1",
            Self::Usual => "1.21.4",
            Self::Newest => "26.4.1",
        }
    }

    const fn data_version(self) -> i32 {
        match self {
            Self::Old => 2586,
            Self::Packed => 3955,
            Self::Usual => 4189,
            Self::Newest => 5141,
        }
    }
}

/// What the page plays: once, or [`TWICE`].
#[derive(Debug, Clone, Copy, PartialEq, Eq, serde::Serialize)]
pub struct LabAsked {
    pub twice: bool,
    /// The game version the page installs and plays.
    pub version: &'static str,
    /// The catalog's version of the modpack to install instead of the bare game.
    pub pack: Option<&'static str>,
}

fn marker_places<R: Runtime>(app: &AppHandle<R>) -> Vec<PathBuf> {
    let path = app.path();
    [path.app_data_dir(), path.app_local_data_dir()]
        .into_iter()
        .filter_map(Result::ok)
        .flat_map(|dir| [dir.join("files").join(ASKED), dir.join(ASKED)])
        .collect()
}

/// Whether Test Lab left the marker file, checked at start before statistics begin
/// without taking it (`lab_play_take` takes it once the page is ready).
pub fn is_pending<R: Runtime>(app: &AppHandle<R>) -> bool {
    marker_places(app).iter().any(|place| place.is_file())
}

/// Whether Test Lab asked for the real game, and how: the file is taken, so a second start
/// of the launcher on the same phone plays nothing.
#[tauri::command]
pub fn lab_play_take<R: Runtime>(app: AppHandle<R>) -> Option<LabAsked> {
    let places = marker_places(&app);
    let mut tries = 0;
    let taken = places.iter().any(|place| {
        if !place.is_file() {
            return false;
        }
        tries = std::fs::read(place).map_or(0, |words| tries_of(&words));
        std::fs::remove_file(place).is_ok()
    });
    let tries = if taken { tries } else { 0 };
    TRIES.store(tries, Ordering::Relaxed);
    // Standard error reaches the phone's log (tag RustStdoutStderr) for run.mjs.
    eprintln!(
        "lab play: asked, {} ({} places looked at){}",
        if taken { "mark taken" } else { "no mark" },
        places.len(),
        if tries & NEAR != 0 {
            ", nearest view"
        } else {
            ""
        }
    );
    if tries & TWICE != 0 {
        eprintln!("lab play: the game starts twice");
    }
    taken.then_some(LabAsked {
        twice: tries & TWICE != 0,
        version: LabGame::asked(tries).version(),
        pack: (tries & PACK != 0).then_some(PACK_VERSION),
    })
}

/// The tries the file's first line asks for: `play`, then any of `near`, `twice`,
/// `latest`, `steps`, `vulkan`, `old`, `zink` and `pack`.
fn tries_of(words: &[u8]) -> u8 {
    let line = words.split(|b| *b == b'\n').next().unwrap_or_default();
    let mut parts = line.split(|b| *b == b' ');
    if parts.next() != Some(b"play".as_slice()) {
        return 0;
    }
    parts.fold(0, |tries, word| match word {
        b"near" => tries | NEAR,
        b"twice" => tries | TWICE,
        b"latest" => tries | LATEST,
        b"steps" => tries | STEPS,
        b"vulkan" => tries | VULKAN,
        b"old" => tries | OLD,
        b"zink" => tries | ZINK,
        b"pack" => tries | PACK,
        _ => tries,
    })
}

/// Whether the lab asked for the game's own steps: no part of the agent for them then.
pub fn game_steps() -> bool {
    TRIES.load(Ordering::Relaxed) & STEPS != 0
}

/// One step of the page's play, in the phone's log: printable words alone, bounded.
#[tauri::command]
pub fn lab_play_say(words: String) {
    let plain: String = words
        .chars()
        .filter(|c| c.is_ascii_graphic() || *c == ' ')
        .take(200)
        .collect();
    eprintln!("lab play: {plain}");
}

/// The spawn chunk radii a lab world may ask for (the game's rule `spawnChunkRadius`,
/// 1.20.5 to 1.21.8; 2 is the game's own).
const SPAWN_RADII: [&str; 4] = ["0", "1", "2", "3"];

/// Puts a new world in the installation's saves: a `level.dat` alone, which the game
/// fills as a new world on its first open (creative, peaceful, a fixed seed). The phone
/// lab's `spawn-radius` test (`.github/android-lab/play.mjs`) also sets the game's spawn
/// chunk radius, to measure what the land made around the spawn costs a new world.
#[tauri::command]
pub fn lab_play_world(
    state: State<'_, AppState>,
    instance_id: InstanceId,
    spawn_chunk_radius: Option<u8>,
) -> LauncherResult<()> {
    if spawn_chunk_radius.is_some_and(|r| usize::from(r) >= SPAWN_RADII.len()) {
        return Err(LauncherError::invalid_input("This value is out of range."));
    }
    let root = state.require_data_root()?;
    let Some(instance) = state.instance(instance_id) else {
        return Err(LauncherError::instance_not_found());
    };
    if TRIES.load(Ordering::Relaxed) & VULKAN != 0 {
        state.update_instance(instance_id, |i| {
            i.graphics.chosen_by_hand(crate::graphics::Choice::Vulkan);
        })?;
    }
    if TRIES.load(Ordering::Relaxed) & ZINK != 0 {
        state.update_instance(instance_id, |i| {
            i.set_phone_renderer(crate::launch::phone::PhoneRendererChoice::Zink);
        })?;
    }
    let game = root.game_dir(instance_id);
    let lab_game = LabGame::of(&instance.version_id);
    // The device's first settings, as the launch would write them (launch/service.rs):
    // `keep_frames` makes the file, and the launch writes them only where there is none.
    let threads = std::thread::available_parallelism().map_or(0, usize::from);
    let tier = crate::smooth::device_tier(state.physical_mib(), threads);
    write_world(
        &game.join("saves").join(WORLD),
        spawn_chunk_radius,
        lab_game,
    )
    .and_then(|()| crate::smooth::first_options(&game, tier, false))
    .and_then(|_| keep_frames(&game, TRIES.load(Ordering::Relaxed)))
    .map_err(|e| LauncherError::from_io(&e, "Opening the world for the game"))
}

/// The game's own rule (1.21.2+, "Reduce FPS when: AFK", the default) holds a world with no
/// input for a minute at 30 frames a second, then 10: the lab never touches the screen, so
/// every phone measured 30. Only a minimized game is held instead. Nor does the lab's game
/// pause when the phone takes the focus away (a system dialog): it would measure the menu.
/// The `tries` are tests of where a weak phone's time goes: [`NEAR`] draws the nearest
/// view.
fn keep_frames(game: &Path, tries: u8) -> std::io::Result<()> {
    let options = game.join("options.txt");
    let old = std::fs::read_to_string(&options).unwrap_or_default();
    let mut ours = vec!["inactivityFpsLimit:minimized", "pauseOnLostFocus:false"];
    if tries & NEAR != 0 {
        ours.extend(["renderDistance:2", "simulationDistance:5"]);
    }
    let mut text: String = old
        .lines()
        .filter(|line| {
            !ours.iter().any(|own| {
                own.split_once(':')
                    .is_some_and(|(key, _)| line.starts_with(&format!("{key}:")))
            })
        })
        .flat_map(|line| [line, "\n"])
        .collect();
    for own in ours {
        text.push_str(own);
        text.push('\n');
    }
    crate::storage::atomic::write(&options, text.as_bytes())
}

/// Writes the world's `level.dat` into `dir` unless one is there, with the game's own
/// spawn chunk radius unless one is given (an index of [`SPAWN_RADII`]), in the
/// layout of `game` (the newest keeps its world generation in a file of its own), and the
/// data pack that puts water and lava in front of the player ([`pools`]); also
/// the game test's way in (`live_gametest.rs`, the lab's world).
pub fn write_world(
    dir: &Path,
    spawn_chunk_radius: Option<u8>,
    game: LabGame,
) -> std::io::Result<()> {
    std::fs::create_dir_all(dir)?;
    let level = dir.join("level.dat");
    if level.exists() {
        return Ok(());
    }
    let now = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map_or(0, |d| d.as_millis());
    write_pools(dir, game)?;
    if game == LabGame::Newest {
        let data = dir.join("data").join("minecraft");
        std::fs::create_dir_all(&data)?;
        crate::storage::atomic::write(
            &data.join("world_gen_settings.dat"),
            &packed(&world_gen_settings_dat()),
        )?;
    }
    crate::storage::atomic::write(
        &level,
        &packed(&level_dat(
            i64::try_from(now).unwrap_or(0),
            spawn_chunk_radius,
            game,
        )),
    )
}

/// The data pack's folder in the world's `datapacks/`.
const POOLS_PACK: &str = "fenek-lab";
/// What the data pack builds in front of the player the first time they are in the world,
/// looking level: a stone floor in a cleared space, a pool of water on the left and one of
/// lava on the right with a wall between, and a spring of each falling into its pool, so
/// every phone has still and flowing water and lava in sight (the animated textures whose
/// updates is about). Fire does not spread (the jungle around the spawn would burn):
/// the game's rule, by its name in `game`.
fn pools(game: LabGame) -> String {
    let fire = if game == LabGame::Newest {
        "gamerule fire_spread_radius_around_player 0"
    } else {
        "gamerule doFireTick false"
    };
    format!("{fire}\n{POOLS}")
}

const POOLS: &str = "\
fill ^-10 ^-1 ^1 ^7 ^9 ^17 air
fill ^-10 ^-2 ^1 ^7 ^-1 ^17 stone
fill ^0 ^ ^2 ^0 ^ ^17 stone
fill ^1 ^-1 ^4 ^5 ^-1 ^9 water
fill ^-5 ^-1 ^4 ^-1 ^-1 ^9 lava
setblock ^3 ^ ^11 stone
setblock ^3 ^1 ^11 water
setblock ^-3 ^ ^11 stone
setblock ^-3 ^1 ^11 lava
tag @s add fenek_lab
";

/// The data pack of [`pools`]: run once for each player, from the game's tick, in the
/// format of `game`.
fn write_pools(world: &Path, game: LabGame) -> std::io::Result<()> {
    let pack = world.join("datapacks").join(POOLS_PACK);
    // The folders' names are plural before 1.21.
    let (meta, functions): (&[u8], _) = match game {
        LabGame::Old => (
            br#"{"pack":{"description":"","pack_format":6}}"#,
            "functions",
        ),
        LabGame::Packed => (
            br#"{"pack":{"description":"","pack_format":48}}"#,
            "function",
        ),
        LabGame::Usual => (
            br#"{"pack":{"description":"","pack_format":61}}"#,
            "function",
        ),
        LabGame::Newest => (
            br#"{"pack":{"description":"","min_format":129,"max_format":129}}"#,
            "function",
        ),
    };
    let tags = pack
        .join("data")
        .join("minecraft")
        .join("tags")
        .join(functions);
    let functions = pack.join("data").join("fenek_lab").join(functions);
    std::fs::create_dir_all(&tags)?;
    std::fs::create_dir_all(&functions)?;
    crate::storage::atomic::write(&pack.join("pack.mcmeta"), meta)?;
    crate::storage::atomic::write(&tags.join("tick.json"), br#"{"values":["fenek_lab:tick"]}"#)?;
    crate::storage::atomic::write(
        &functions.join("tick.mcfunction"),
        b"execute as @a[tag=!fenek_lab] at @s rotated ~ 0 run function fenek_lab:pools\n",
    )?;
    crate::storage::atomic::write(&functions.join("pools.mcfunction"), pools(game).as_bytes())
}

/// Ends the launcher once the game was played: Test Lab's test ends with the app.
#[tauri::command]
pub fn lab_play_end() {
    #[cfg(target_os = "android")]
    crate::launch::android::end_own_process();
    #[cfg(not(target_os = "android"))]
    std::process::exit(0);
}

/// A tag of NBT, as much of it as a `level.dat` needs.
enum Tag<'a> {
    Byte(i8),
    Int(i32),
    Long(i64),
    Text(&'a str),
    Compound(Vec<(&'static str, Tag<'a>)>),
}

impl Tag<'_> {
    fn kind(&self) -> u8 {
        match self {
            Tag::Byte(_) => 1,
            Tag::Int(_) => 3,
            Tag::Long(_) => 4,
            Tag::Text(_) => 8,
            Tag::Compound(_) => 10,
        }
    }

    fn write(&self, out: &mut Vec<u8>) {
        match self {
            Tag::Byte(v) => out.extend_from_slice(&v.to_be_bytes()),
            Tag::Int(v) => out.extend_from_slice(&v.to_be_bytes()),
            Tag::Long(v) => out.extend_from_slice(&v.to_be_bytes()),
            Tag::Text(text) => name(text, out),
            Tag::Compound(items) => {
                for (key, tag) in items {
                    out.push(tag.kind());
                    name(key, out);
                    tag.write(out);
                }
                out.push(0);
            }
        }
    }
}

/// A name or a text: its length in two bytes, then its letters (all plain here).
fn name(text: &str, out: &mut Vec<u8>) {
    let length = u16::try_from(text.len()).unwrap_or(u16::MAX);
    out.extend_from_slice(&length.to_be_bytes());
    out.extend_from_slice(&text.as_bytes()[..usize::from(length)]);
}

/// A dimension of the world's land: the game's own generator and biomes. 1.16.5 keeps the
/// world's seed in each generator and each choice of biomes too.
fn dimension(
    game: LabGame,
    kind: &'static str,
    settings: &'static str,
    mut biomes: Vec<(&'static str, Tag<'static>)>,
) -> Tag<'static> {
    let mut generator = vec![
        ("type", Tag::Text("minecraft:noise")),
        ("settings", Tag::Text(settings)),
    ];
    if game == LabGame::Old {
        biomes.push(("seed", Tag::Long(SEED)));
        generator.push(("seed", Tag::Long(SEED)));
    }
    generator.push(("biome_source", Tag::Compound(biomes)));
    Tag::Compound(vec![
        ("type", Tag::Text(kind)),
        ("generator", Tag::Compound(generator)),
    ])
}

fn multi_noise(preset: &'static str) -> Vec<(&'static str, Tag<'static>)> {
    vec![
        ("type", Tag::Text("minecraft:multi_noise")),
        ("preset", Tag::Text(preset)),
    ]
}

/// The data version [`LabGame::Newest`] gives its file of world generation, as its own
/// upgrade of a 1.21.4 world wrote it.
const LATEST_WORLD_GEN_VERSION: i32 = 4772;

/// The land of every dimension: the game's own generators and biomes, a fixed seed.
fn world_gen(game: LabGame) -> Vec<(&'static str, Tag<'static>)> {
    let features = if game == LabGame::Newest {
        "generate_structures"
    } else {
        "generate_features"
    };
    let land = if game == LabGame::Old {
        vec![
            ("type", Tag::Text("minecraft:vanilla_layered")),
            ("large_biomes", Tag::Byte(0)),
        ]
    } else {
        multi_noise("minecraft:overworld")
    };
    vec![
        ("seed", Tag::Long(SEED)),
        (features, Tag::Byte(1)),
        ("bonus_chest", Tag::Byte(0)),
        (
            "dimensions",
            Tag::Compound(vec![
                (
                    "minecraft:overworld",
                    dimension(game, "minecraft:overworld", "minecraft:overworld", land),
                ),
                (
                    "minecraft:the_nether",
                    dimension(
                        game,
                        "minecraft:the_nether",
                        "minecraft:nether",
                        multi_noise("minecraft:nether"),
                    ),
                ),
                (
                    "minecraft:the_end",
                    dimension(
                        game,
                        "minecraft:the_end",
                        "minecraft:end",
                        vec![("type", Tag::Text("minecraft:the_end"))],
                    ),
                ),
            ]),
        ),
    ]
}

/// [`LabGame::Newest`]'s `data/minecraft/world_gen_settings.dat`, unpacked.
fn world_gen_settings_dat() -> Vec<u8> {
    let mut out = vec![10, 0, 0];
    Tag::Compound(vec![
        ("data", Tag::Compound(world_gen(LabGame::Newest))),
        ("DataVersion", Tag::Int(LATEST_WORLD_GEN_VERSION)),
    ])
    .write(&mut out);
    out
}

/// The world's `level.dat`, unpacked: not yet `initialized`, so the game picks its spawn
/// as for a world made on its menu.
fn level_dat(last_played: i64, spawn_chunk_radius: Option<u8>, game: LabGame) -> Vec<u8> {
    let data = game.data_version();
    let rules = spawn_chunk_radius
        .and_then(|r| SPAWN_RADII.get(usize::from(r)))
        .map(|radius| {
            (
                "GameRules",
                Tag::Compound(vec![("spawnChunkRadius", Tag::Text(radius))]),
            )
        });
    let common = [
        ("DataVersion", Tag::Int(data)),
        ("version", Tag::Int(19_133)),
        ("LevelName", Tag::Text("Lab")),
        ("GameType", Tag::Int(1)),
        ("allowCommands", Tag::Byte(1)),
        ("initialized", Tag::Byte(0)),
        ("LastPlayed", Tag::Long(last_played)),
        (
            "Version",
            Tag::Compound(vec![
                ("Id", Tag::Int(data)),
                ("Name", Tag::Text(game.version())),
                ("Series", Tag::Text("main")),
                ("Snapshot", Tag::Byte(0)),
            ]),
        ),
    ];
    let own: Vec<(&'static str, Tag<'static>)> = if game == LabGame::Newest {
        vec![(
            "difficulty_settings",
            Tag::Compound(vec![
                ("difficulty", Tag::Text("peaceful")),
                ("hardcore", Tag::Byte(0)),
                ("locked", Tag::Byte(0)),
            ]),
        )]
    } else {
        vec![
            ("Difficulty", Tag::Byte(0)),
            ("hardcore", Tag::Byte(0)),
            ("WorldGenSettings", Tag::Compound(world_gen(game))),
        ]
    };
    let data = Tag::Compound(rules.into_iter().chain(common).chain(own).collect());
    // The root compound has a name too: an empty one.
    let mut out = vec![10, 0, 0];
    Tag::Compound(vec![("Data", data)]).write(&mut out);
    out
}

/// Gzipped, as the game keeps `level.dat`.
fn packed(unpacked: &[u8]) -> Vec<u8> {
    let mut gz = flate2::write::GzEncoder::new(Vec::new(), flate2::Compression::default());
    // Writing into memory does not fail.
    let _ = gz.write_all(unpacked);
    gz.finish().unwrap_or_default()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_lab_game_is_not_held_at_30_frames_when_left_alone() {
        let dir = tempfile::tempdir().unwrap();
        keep_frames(dir.path(), 0).unwrap();
        let options = dir.path().join("options.txt");
        assert_eq!(
            std::fs::read_to_string(&options).unwrap(),
            "inactivityFpsLimit:minimized\npauseOnLostFocus:false\n"
        );
        std::fs::write(
            &options,
            "lang:en_us\ninactivityFpsLimit:afk\npauseOnLostFocus:true\nmaxFps:120\n",
        )
        .unwrap();
        keep_frames(dir.path(), 0).unwrap();
        assert_eq!(
            std::fs::read_to_string(&options).unwrap(),
            "lang:en_us\nmaxFps:120\ninactivityFpsLimit:minimized\npauseOnLostFocus:false\n"
        );
    }

    #[test]
    fn the_lab_game_draws_the_nearest_view_when_asked() {
        let dir = tempfile::tempdir().unwrap();
        let options = dir.path().join("options.txt");
        std::fs::write(
            &options,
            "renderDistance:6\nsimulationDistance:5\nrenderClouds:\"false\"\n",
        )
        .unwrap();
        keep_frames(dir.path(), NEAR).unwrap();
        assert_eq!(
            std::fs::read_to_string(&options).unwrap(),
            "renderClouds:\"false\"\ninactivityFpsLimit:minimized\npauseOnLostFocus:false\n\
             renderDistance:2\nsimulationDistance:5\n"
        );
    }

    #[test]
    fn the_lab_file_says_what_to_try() {
        assert_eq!(tries_of(b"play\n"), 0);
        assert_eq!(tries_of(b"play near\n"), NEAR);
        assert_eq!(tries_of(b"play twice\n"), TWICE);
        assert_eq!(tries_of(b"play near twice\n"), NEAR | TWICE);
        assert_eq!(tries_of(b"play latest moving\n"), LATEST);
        assert_eq!(tries_of(b"play still\n"), 0);
        assert_eq!(tries_of(b"play steps\n"), STEPS);
        assert_eq!(tries_of(b"play latest vulkan\n"), LATEST | VULKAN);
        assert_eq!(tries_of(b"play old\n"), OLD);
        assert_eq!(tries_of(b"play zink\n"), ZINK);
        assert_eq!(tries_of(b"play near pack\n"), NEAR | PACK);
        assert_eq!(tries_of(b"play loud\n"), 0);
        assert_eq!(tries_of(b"stay near\n"), 0);
        assert_eq!(tries_of(b"\xff\x00near"), 0);
    }

    #[test]
    fn the_lab_world_is_a_world_the_launcher_reads() {
        let dir = tempfile::tempdir().unwrap();
        let world = dir.path().join(WORLD);
        write_world(&world, None, LabGame::Usual).unwrap();
        assert_eq!(crate::worlds::map::data_version(&world), Some(Some(4189)));
    }

    #[test]
    fn the_lab_world_puts_water_and_lava_in_sight_in_every_game() {
        let dir = tempfile::tempdir().unwrap();
        for (version, format, folder, rule) in [
            (
                "1.16.5",
                "\"pack_format\":6}",
                "functions",
                "doFireTick false",
            ),
            (
                "1.21.1",
                "\"pack_format\":48}",
                "function",
                "doFireTick false",
            ),
            (
                "1.21.4",
                "\"pack_format\":61}",
                "function",
                "doFireTick false",
            ),
            (
                "26.4.1",
                "\"min_format\":129",
                "function",
                "fire_spread_radius_around_player 0",
            ),
        ] {
            let world = dir.path().join(version);
            write_world(&world, None, LabGame::of(version)).unwrap();
            let pack = world.join("datapacks").join(POOLS_PACK);
            let read = |p: &str| std::fs::read_to_string(pack.join(p)).unwrap();
            let own = |name: &str| read(&format!("data/fenek_lab/{folder}/{name}.mcfunction"));
            assert!(read("pack.mcmeta").contains(format));
            assert!(
                read(&format!("data/minecraft/tags/{folder}/tick.json")).contains("fenek_lab:tick")
            );
            assert!(own("tick").contains("tag=!fenek_lab"));
            let pools = own("pools");
            assert!(pools.starts_with(&format!("gamerule {rule}\n")));
            assert!(pools.contains(" water\n") && pools.contains(" lava\n"));
            assert!(pools.ends_with("tag @s add fenek_lab\n"));
        }
    }

    #[test]
    fn the_lab_plays_the_game_it_was_asked_for() {
        assert_eq!(LabGame::asked(0).version(), "1.21.4");
        assert_eq!(LabGame::asked(OLD).version(), "1.16.5");
        assert_eq!(LabGame::asked(LATEST | VULKAN).version(), "26.4.1");
        assert_eq!(LabGame::asked(PACK).version(), "1.21.1");
        // Any other installation's world is the usual one.
        assert_eq!(LabGame::of("1.20.1"), LabGame::Usual);
    }

    #[test]
    fn the_lab_world_takes_a_spawn_chunk_radius_when_asked() {
        let has = |data: &[u8], what: &[u8]| data.windows(what.len()).any(|w| w == what);
        let rule: &[u8] = b"\x08\x00\x10spawnChunkRadius\x00\x010";
        assert!(has(&level_dat(0, Some(0), LabGame::Usual), rule));
        assert!(!has(&level_dat(0, None, LabGame::Usual), b"GameRules"));
        // Out of bounds writes no rule.
        assert!(!has(&level_dat(0, Some(9), LabGame::Usual), b"GameRules"));
    }
}
