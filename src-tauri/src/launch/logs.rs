//! Launcher-captured game output on disk.
//!
//! Each run writes redacted lines to `logs/runs/<run>/output.log`, rotated at
//! 10 MiB with at most 5 files. A write failure (disk full, permissions) switches
//! the run to "logging degraded": output keeps being drained and kept in the
//! bounded memory tail, nothing raw is written anywhere, and the run records the
//! condition. Completed runs are pruned to the newest 20 and 200 MiB in total.
//! Game-owned logs and worlds are never touched.

use std::fs::{self, File, OpenOptions};
use std::io::Write;
use std::path::{Path, PathBuf};

/// Log lines that appear once the client window is up, newest era first:
/// texture atlases (1.13+), the 1.7–1.12 atlas and sound engine, the 1.6 resource
/// manager, the launch wrapper of older versions (1.5.2 and before), and the sound
/// library that the games before 1.6 start right after their window when Fabric's
/// launcher runs them without the wrapper (Ornithe).
pub const READY_MARKERS: &[&str] = &[
    "minecraft:textures/atlas/",
    "textures-atlas",
    "Sound engine started",
    "Reloading ResourceManager",
    "Launching wrapped minecraft",
    "Starting up SoundSystem",
];

/// Earlier log lines emitted right as the game creates its graphical window,
/// before texture/sound loading finishes: LWJGL 3 backend init (1.14+), LWJGL 2
/// display init (1.7–1.13), and Forge/NeoForge early loading screen (1.19.3+).
/// Used to hide or close the launcher window promptly without waiting for full
/// resource loading; `shows_game_window` keeps its stricter readiness meaning
/// for stop-with-save and bisect.
const WINDOW_OPEN_MARKERS: &[&str] = &[
    "Backend library: LWJGL version",
    "LWJGL Version:",
    "ImmediateWindowHandler",
    "EarlyDisplay",
    "earlydisplay/",
];

/// Whether a run's log shows that the game window is up.
pub fn shows_game_window(text: &str) -> bool {
    READY_MARKERS.iter().any(|m| text.contains(m))
}

/// Whether a run's log shows that the game window has opened (either an early
/// graphical window marker or any [`READY_MARKERS`] line). An indented line is a
/// crash report's system details, which name the LWJGL backend of a game that never
/// opened its window, so it never counts; an indented log4j XML element is the game's
/// own message and does.
pub fn opens_game_window(text: &str) -> bool {
    if text.starts_with(char::is_whitespace) && !text.trim_start().starts_with("<log4j:") {
        return false;
    }
    shows_game_window(text) || WINDOW_OPEN_MARKERS.iter().any(|m| text.contains(m))
}

/// Whether a run is past its loading, for a game whose window stopped responding:
/// closed before the main menu, a large pack was only still loading. Stricter than
/// [`shows_game_window`], whose first lines come minutes before a pack's menu.
#[derive(Debug, Default)]
pub struct Loaded {
    /// Forge up to 1.12.2 makes the textures before most of its mods load.
    old_forge: bool,
    done: bool,
}

impl Loaded {
    /// Reads the next line; true once the game has its menu.
    pub fn line(&mut self, text: &str) -> bool {
        if self.done {
            return true;
        }
        self.old_forge |= text.contains("Forge Mod Loader version ");
        // A world or its chat, for the versions that never name their textures.
        self.done = text.contains("Starting integrated minecraft server")
            || text.contains("[CHAT]")
            || if self.old_forge {
                text.contains("Forge Mod Loader has successfully loaded")
            } else {
                // 1.7's last one is the items'.
                [
                    "minecraft:textures/atlas/",
                    "textures-atlas",
                    "textures/items-atlas",
                ]
                .iter()
                .any(|atlas| text.contains(atlas))
            };
        self.done
    }
}

/// When a game on LWJGL 2 on a Mac has its window. It logs "LWJGL Version:", one of the
/// [`WINDOW_OPEN_MARKERS`], just before it makes the window, and macOS may end it right
/// then: only what the game logs after that shows that the window is there.
#[derive(Debug, Default)]
pub struct MacWindow {
    named: bool,
    since: u8,
}

impl MacWindow {
    /// A mod may still log a line or two before the window.
    const LINES: u8 = 3;

    /// Whether the window is open once the run has printed `text`. Java's crash report
    /// (`#`) and our agents' own words do not count.
    pub fn opened_by(&mut self, text: &str) -> bool {
        // The wrapper's line comes before the game's own first word.
        if shows_game_window(text) && !text.contains("Launching wrapped minecraft") {
            return true;
        }
        if text.contains("LWJGL Version:") {
            self.named = true;
            return false;
        }
        // One entry of the XML log is several lines; its message is the one with the words.
        let of_game = text.starts_with('[')
            || text.trim_start().starts_with("<log4j:Message")
            || text.contains("[INFO]");
        if self.named && of_game && !text.contains("[launcher-") {
            self.since += 1;
        }
        self.since >= Self::LINES
    }
}

pub const MAX_FILE_BYTES: u64 = 10 * 1024 * 1024;
pub const MAX_FILES: usize = 5;
pub const MAX_RUNS: usize = 20;
pub const MAX_TOTAL_BYTES: u64 = 200 * 1024 * 1024;

pub struct RunLog {
    dir: PathBuf,
    file: Option<File>,
    index: usize,
    written: u64,
    degraded: bool,
    max_file_bytes: u64,
}

fn file_name(index: usize) -> String {
    if index == 0 {
        "output.log".into()
    } else {
        format!("output.{index}.log")
    }
}

impl RunLog {
    pub fn open(dir: &Path) -> Self {
        Self::with_limit(dir, MAX_FILE_BYTES)
    }

    pub fn with_limit(dir: &Path, max_file_bytes: u64) -> Self {
        let mut log = Self {
            dir: dir.to_path_buf(),
            file: None,
            index: 0,
            written: 0,
            degraded: false,
            max_file_bytes,
        };
        if fs::create_dir_all(dir).is_err() {
            log.degraded = true;
        } else {
            log.file = log.create(0);
            log.degraded = log.file.is_none();
        }
        log
    }

    fn create(&self, index: usize) -> Option<File> {
        OpenOptions::new()
            .write(true)
            .create(true)
            .truncate(true)
            .open(self.dir.join(file_name(index)))
            .ok()
    }

    /// True once writing failed; capture continues in memory only.
    pub fn degraded(&self) -> bool {
        self.degraded
    }

    /// Writes one already-redacted line. Never blocks on repeated failures.
    pub fn write_line(&mut self, line: &str) {
        if self.degraded {
            return;
        }
        let bytes = line.len() as u64 + 1;
        if self.written + bytes > self.max_file_bytes && self.written > 0 {
            // Rotate: output.log is the newest; older parts shift up, oldest dropped.
            self.file = None;
            let _ = fs::remove_file(self.dir.join(file_name(MAX_FILES - 1)));
            for index in (0..MAX_FILES - 1).rev() {
                let _ = fs::rename(
                    self.dir.join(file_name(index)),
                    self.dir.join(file_name(index + 1)),
                );
            }
            self.index += 1;
            self.written = 0;
            self.file = self.create(0);
        }
        let ok = match self.file.as_mut() {
            Some(file) => file
                .write_all(line.as_bytes())
                .and_then(|()| file.write_all(b"\n"))
                .is_ok(),
            None => false,
        };
        if ok {
            self.written += bytes;
        } else {
            self.degraded = true;
            self.file = None;
        }
    }
}

fn dir_size(dir: &Path) -> u64 {
    fs::read_dir(dir)
        .map(|entries| {
            entries
                .flatten()
                .filter_map(|e| e.metadata().ok())
                .filter(|m| m.is_file())
                .map(|m| m.len())
                .sum()
        })
        .unwrap_or(0)
}

/// Removes the oldest completed run logs beyond the count and size limits.
/// `active` is never removed.
pub fn prune(runs_dir: &Path, active: Option<&str>, max_runs: usize, max_bytes: u64) {
    let Ok(entries) = fs::read_dir(runs_dir) else {
        return;
    };
    let mut runs: Vec<(std::time::SystemTime, PathBuf, u64)> = entries
        .flatten()
        .filter(|e| e.file_type().is_ok_and(|t| t.is_dir()))
        .filter(|e| active != Some(e.file_name().to_string_lossy().as_ref()))
        .map(|e| {
            let modified = e
                .metadata()
                .and_then(|m| m.modified())
                .unwrap_or(std::time::UNIX_EPOCH);
            let size = dir_size(&e.path());
            (modified, e.path(), size)
        })
        .collect();
    runs.sort_by_key(|run| std::cmp::Reverse(run.0));
    let mut total = 0u64;
    for (index, (_, path, size)) in runs.into_iter().enumerate() {
        total += size;
        if index >= max_runs || total > max_bytes {
            let _ = fs::remove_dir_all(path);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn old_games_under_fabrics_launcher_show_their_window() {
        // Beta 1.7.3 with Ornithe: Knot runs the game without the launch wrapper.
        assert!(!shows_game_window(
            "[INFO] [FabricLoader/GameProvider]: Loading Minecraft b1.7.3 with Fabric Loader 0.20.1"
        ));
        assert!(shows_game_window("Starting up SoundSystem..."));
    }

    #[test]
    fn an_old_games_window_on_a_mac_opens_after_it_names_lwjgl() {
        let mut window = MacWindow::default();
        // A crash as the window opens, with our agent's word before it.
        for line in [
            "[main/INFO] LaunchWrapper: Launching wrapped minecraft",
            "[Client thread/INFO] net.minecraft.client.Minecraft: Setting user: Steve",
            "[Client thread/INFO] net.minecraft.client.Minecraft: LWJGL Version: 2.9.2",
            "[Client thread/INFO] STDOUT: [launcher-compat] window calls on the main thread",
            "#",
            "# A fatal error has been detected by the Java Runtime Environment:",
            "#  SIGILL (0x4) at pc=0x00007ff81659dc6f, pid=1, tid=259",
        ] {
            assert!(!window.opened_by(line), "{line}");
        }
        let game = "[Client thread/INFO] FML: MinecraftForge v14.23.5.2859 Initialized";
        assert!(!window.opened_by(game) && !window.opened_by(game));
        assert!(window.opened_by(game));
        assert!(MacWindow::default().opened_by("Starting up SoundSystem..."));
    }

    #[test]
    fn an_xml_log_counts_one_line_of_each_entry_for_the_mac_window() {
        let mut window = MacWindow::default();
        let mut entry = |words: &str| {
            let message = format!("  <log4j:Message><![CDATA[{words}]]></log4j:Message>");
            let mut opened = false;
            for line in [
                "<log4j:Event logger=\"net.minecraft.client.Minecraft\" level=\"INFO\">",
                message.as_str(),
                "</log4j:Event>",
            ] {
                opened |= window.opened_by(line);
            }
            opened
        };
        for words in [
            "LWJGL Version: 2.9.2",
            "[launcher-compat] window calls on the main thread",
            "MinecraftForge v14.23.5.2859 Initialized",
            "Loaded 3 options",
        ] {
            assert!(!entry(words), "{words}");
        }
        assert!(entry("Found 0 mods to load"));
    }

    #[test]
    fn a_game_is_loaded_at_its_menu_and_not_at_its_window() {
        let loaded = |lines: &[&str]| {
            let mut game = Loaded::default();
            lines.iter().fold(false, |_, line| game.line(line))
        };
        assert!(!loaded(&[]));
        // The window is there, and the mods still load.
        let window = [
            "[main/INFO] [earlydisplay/]: GL info: NVIDIA GeForce RTX",
            "[Render thread/INFO]: Backend library: LWJGL version 3.3.1+7",
            "[Render thread/INFO]: Reloading ResourceManager: vanilla, mod_resources",
        ];
        assert!(!loaded(&window));
        let atlas =
            "[Render thread/INFO]: Created: 1024x1024x4 minecraft:textures/atlas/blocks.png-atlas";
        assert!(loaded(&[window[2], atlas]));
        // It stays loaded.
        assert!(loaded(&[atlas, window[2]]));
        let old = [
            "[main/INFO] [FML]: Forge Mod Loader version 14.23.5.2859 for Minecraft 1.12.2 loading",
            "[Client thread/INFO]: Created: 16x16 textures-atlas",
        ];
        assert!(!loaded(&old));
        assert!(loaded(&old[1..]));
        let blocks = "[Client thread/INFO]: Created: 512x256 textures/blocks-atlas";
        let items = "[Client thread/INFO]: Created: 256x256 textures/items-atlas";
        assert!(!loaded(&[blocks]));
        assert!(loaded(&[blocks, items]));
        assert!(!loaded(&[old[0], blocks, items]));
        assert!(loaded(&[
            old[0],
            "[Client thread/INFO] [FML]: Forge Mod Loader has successfully loaded 142 mods",
        ]));
        assert!(loaded(&[
            "[INFO] Starting integrated minecraft server version 1.5.2"
        ]));
    }

    #[test]
    fn opens_game_window_matches_early_window_markers_without_pre_window_lines() {
        // Printed before any graphical window exists.
        assert!(!opens_game_window(
            "[Render thread/INFO]: Setting user: Steve"
        ));
        assert!(!opens_game_window(
            "[main/INFO]: Loading Minecraft 1.21.1 with Fabric Loader 0.16.5"
        ));
        // Modern LWJGL 3 (1.14+), legacy LWJGL 2 (1.7-1.13), Forge/NeoForge early display,
        // and all READY_MARKERS lines.
        assert!(opens_game_window(
            "[Render thread/INFO]: Backend library: LWJGL version 3.3.3+5"
        ));
        assert!(opens_game_window(
            "[Client thread/INFO]: LWJGL Version: 2.9.4"
        ));
        assert!(opens_game_window(
            "[main/INFO] [earlydisplay/]: GL info: NVIDIA GeForce RTX"
        ));
        assert!(opens_game_window(
            "[main/INFO] [net.minecraftforge.fml.earlydisplay.EarlyDisplay/]: Window ready"
        ));
        assert!(opens_game_window(
            "[main/INFO]: ImmediateWindowHandler initialized"
        ));
        assert!(opens_game_window(
            "[Render thread/INFO]: Created: 1024x512x4 minecraft:textures/atlas/blocks.png-atlas"
        ));
        // A crash report's system details name the backend of a game that never opened.
        assert!(!opens_game_window(
            "\tBackend library: LWJGL version 3.3.3-snapshot"
        ));
        assert!(!opens_game_window("    LWJGL Version: 2.9.4"));
        // The same marker as the game's own XML log event does count.
        assert!(opens_game_window(
            "  <log4j:Message><![CDATA[Backend library: LWJGL version 3.3.3+5]]></log4j:Message>"
        ));
        // Stricter `shows_game_window` stays unchanged for early LWJGL lines.
        assert!(!shows_game_window(
            "[Render thread/INFO]: Backend library: LWJGL version 3.3.3+5"
        ));
    }

    #[test]
    fn rotation_keeps_at_most_five_bounded_files() {
        let dir = tempfile::tempdir().unwrap();
        let mut log = RunLog::with_limit(dir.path(), 100);
        for i in 0..100 {
            log.write_line(&format!("line {i:03} ........................"));
        }
        assert!(!log.degraded());
        let mut files: Vec<_> = fs::read_dir(dir.path())
            .unwrap()
            .map(|e| e.unwrap())
            .collect();
        assert_eq!(files.len(), MAX_FILES);
        files.sort_by_key(|e| e.file_name());
        for file in &files {
            assert!(file.metadata().unwrap().len() <= 100);
        }
        let newest = fs::read_to_string(dir.path().join("output.log")).unwrap();
        assert!(newest.contains("line 099"));
    }

    #[cfg(unix)]
    #[test]
    fn write_failures_degrade_without_blocking() {
        // A directory below a regular file cannot be created, even by root.
        let dir = tempfile::tempdir().unwrap();
        let file = dir.path().join("file");
        fs::write(&file, b"x").unwrap();
        let mut log = RunLog::open(&file.join("logs"));
        assert!(log.degraded(), "directory cannot be created");
        log.write_line("still drained");
        // /dev/full accepts the open and fails every write with ENOSPC.
        if Path::new("/dev/full").exists() {
            let mut log = RunLog {
                dir: PathBuf::from("/dev"),
                file: OpenOptions::new().write(true).open("/dev/full").ok(),
                index: 0,
                written: 0,
                degraded: false,
                max_file_bytes: MAX_FILE_BYTES,
            };
            log.write_line("a line that cannot be stored");
            assert!(log.degraded());
            log.write_line("ignored, not retried");
        }
    }

    #[test]
    fn pruning_keeps_the_newest_runs_within_limits() {
        let dir = tempfile::tempdir().unwrap();
        for i in 0..5 {
            let run = dir.path().join(format!("run-{i}"));
            fs::create_dir(&run).unwrap();
            fs::write(run.join("output.log"), vec![b'x'; 1000]).unwrap();
            std::thread::sleep(std::time::Duration::from_millis(15));
        }
        prune(dir.path(), Some("run-0"), 3, 10_000);
        let mut left: Vec<_> = fs::read_dir(dir.path())
            .unwrap()
            .map(|e| e.unwrap().file_name().to_string_lossy().into_owned())
            .collect();
        left.sort();
        assert_eq!(
            left,
            ["run-0", "run-2", "run-3", "run-4"],
            "active run kept"
        );
        prune(dir.path(), None, 20, 2500);
        assert_eq!(fs::read_dir(dir.path()).unwrap().count(), 2);
    }
}
