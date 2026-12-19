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
/// The data version of Minecraft 1.21.4, the version the world is made for; a newer game
/// brings it up to its own as it does any older world.
const DATA_VERSION: i32 = 4189;
/// A fixed seed: every phone gets the same land.
const SEED: i64 = 20_261_206;
/// What Test Lab asked to try, by the words after `play` in the file (LabPlay), one bit a
/// try: [`NEAR`] and [`TWICE`].
static TRIES: AtomicU8 = AtomicU8::new(0);
/// `near`: the game draws 2 chunks and simulates the fewest it can, 5.
const NEAR: u8 = 1;
/// `twice`: the page starts the game twice and the second start is measured, as a player's
/// next game finds what the first one kept (the shaders MobileGlues translated).
const TWICE: u8 = 2;

/// What the page plays: once, or [`TWICE`].
#[derive(Debug, Clone, Copy, PartialEq, Eq, serde::Serialize)]
pub struct LabAsked {
    pub twice: bool,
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
    })
}

/// The tries the file's first line asks for: `play`, then any of `near` and `twice`.
fn tries_of(words: &[u8]) -> u8 {
    let line = words.split(|b| *b == b'\n').next().unwrap_or_default();
    let mut parts = line.split(|b| *b == b' ');
    if parts.next() != Some(b"play".as_slice()) {
        return 0;
    }
    parts.fold(0, |tries, word| match word {
        b"near" => tries | NEAR,
        b"twice" => tries | TWICE,
        _ => tries,
    })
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

/// Puts a new world in the installation's saves: a `level.dat` alone, which the game
/// fills as a new world on its first open (creative, peaceful, a fixed seed).
#[tauri::command]
pub fn lab_play_world(state: State<'_, AppState>, instance_id: InstanceId) -> LauncherResult<()> {
    let root = state.require_data_root()?;
    if state.instance(instance_id).is_none() {
        return Err(LauncherError::instance_not_found());
    }
    let game = root.game_dir(instance_id);
    // The device's first settings, as the launch would write them (launch/service.rs):
    // `keep_frames` makes the file, and the launch writes them only where there is none.
    let threads = std::thread::available_parallelism().map_or(0, usize::from);
    let tier = crate::smooth::device_tier(state.physical_mib(), threads);
    write_world(&game.join("saves").join(WORLD))
        .and_then(|()| crate::smooth::first_options(&game, tier))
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

/// Writes the world's `level.dat` into `dir` unless one is there; also the game test's
/// way in (`live_gametest.rs`, the lab's world).
pub fn write_world(dir: &Path) -> std::io::Result<()> {
    std::fs::create_dir_all(dir)?;
    let level = dir.join("level.dat");
    if level.exists() {
        return Ok(());
    }
    let now = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map_or(0, |d| d.as_millis());
    crate::storage::atomic::write(&level, &packed(&level_dat(i64::try_from(now).unwrap_or(0))))
}

/// Ends the launcher once the game was played: Test Lab's test ends with the app.
#[tauri::command]
pub fn lab_play_end() {
    std::process::exit(0);
}

/// A tag of NBT, as much of it as a `level.dat` needs.
enum Tag {
    Byte(i8),
    Int(i32),
    Long(i64),
    Text(&'static str),
    Compound(Vec<(&'static str, Tag)>),
}

impl Tag {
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

/// A dimension of the world's land: the game's own generator and biomes.
fn dimension(kind: &'static str, settings: &'static str, biomes: Tag) -> Tag {
    Tag::Compound(vec![
        ("type", Tag::Text(kind)),
        (
            "generator",
            Tag::Compound(vec![
                ("type", Tag::Text("minecraft:noise")),
                ("settings", Tag::Text(settings)),
                ("biome_source", biomes),
            ]),
        ),
    ])
}

fn multi_noise(preset: &'static str) -> Tag {
    Tag::Compound(vec![
        ("type", Tag::Text("minecraft:multi_noise")),
        ("preset", Tag::Text(preset)),
    ])
}

/// The world's `level.dat`, unpacked: not yet `initialized`, so the game picks its spawn
/// as for a world made on its menu.
fn level_dat(last_played: i64) -> Vec<u8> {
    let data = Tag::Compound(vec![
        ("DataVersion", Tag::Int(DATA_VERSION)),
        ("version", Tag::Int(19_133)),
        ("LevelName", Tag::Text("Lab")),
        ("GameType", Tag::Int(1)),
        ("Difficulty", Tag::Byte(0)),
        ("hardcore", Tag::Byte(0)),
        ("allowCommands", Tag::Byte(1)),
        ("initialized", Tag::Byte(0)),
        ("LastPlayed", Tag::Long(last_played)),
        (
            "Version",
            Tag::Compound(vec![
                ("Id", Tag::Int(DATA_VERSION)),
                ("Name", Tag::Text("1.21.4")),
                ("Series", Tag::Text("main")),
                ("Snapshot", Tag::Byte(0)),
            ]),
        ),
        (
            "WorldGenSettings",
            Tag::Compound(vec![
                ("seed", Tag::Long(SEED)),
                ("generate_features", Tag::Byte(1)),
                ("bonus_chest", Tag::Byte(0)),
                (
                    "dimensions",
                    Tag::Compound(vec![
                        (
                            "minecraft:overworld",
                            dimension(
                                "minecraft:overworld",
                                "minecraft:overworld",
                                multi_noise("minecraft:overworld"),
                            ),
                        ),
                        (
                            "minecraft:the_nether",
                            dimension(
                                "minecraft:the_nether",
                                "minecraft:nether",
                                multi_noise("minecraft:nether"),
                            ),
                        ),
                        (
                            "minecraft:the_end",
                            dimension(
                                "minecraft:the_end",
                                "minecraft:end",
                                Tag::Compound(vec![("type", Tag::Text("minecraft:the_end"))]),
                            ),
                        ),
                    ]),
                ),
            ]),
        ),
    ]);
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
        assert_eq!(tries_of(b"play still\n"), 0);
        assert_eq!(tries_of(b"play loud\n"), 0);
        assert_eq!(tries_of(b"stay near\n"), 0);
        assert_eq!(tries_of(b"\xff\x00near"), 0);
    }

    #[test]
    fn the_lab_world_is_a_world_the_launcher_reads() {
        let dir = tempfile::tempdir().unwrap();
        let world = dir.path().join(WORLD);
        write_world(&world).unwrap();
        assert_eq!(
            crate::worlds::map::data_version(&world),
            Some(Some(DATA_VERSION))
        );
    }
}
