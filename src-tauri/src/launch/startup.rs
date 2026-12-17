//! How the game's start goes until its window opens: what the launch bar shows
//! in place of a still "Starting…".
//!
//! The launcher knows its own steps (the checks before the game, the game's process)
//! and reads the rest from the game's output: its first line (Java runs), the loader's
//! "Loading N mods" (how many mods load), Fabric's note that it prepares its files on
//! the installation's first start, how many lines came and the last one. The loaders
//! say nothing as each mod loads, so no count of loaded mods is made up.
//!
//! The progress compares this start with the installation's last one that opened its
//! window: the time and the lines it took (`startup.json` in the installation's folder,
//! on this computer only, never sent). The lines change little from start to start
//! (a pack of 150 mods: 255 and 248 lines; 27 s and 16 s), the time more.

use std::path::{Path, PathBuf};
use std::sync::LazyLock;
use std::time::{Duration, Instant};

use regex::Regex;
use serde::{Deserialize, Serialize};

use crate::storage::paths::{DataRoot, InstanceId};

/// The file in the installation's folder.
pub const FILE: &str = "startup.json";
/// The longest start kept; a longer one says nothing of the next.
pub const MAX_MS: u64 = 60 * 60 * 1000;
/// The most lines a start is taken to print before its window.
pub const MAX_LINES: u32 = 1_000_000;
/// The most mods a loader is believed to load.
const MAX_MODS: u32 = 10_000;
/// Lines that change nothing but the count go to the interface at
/// most this often.
const EVERY: Duration = Duration::from_millis(400);
/// The largest file read.
const MAX_FILE_BYTES: u64 = 4 * 1024;

/// What the interface reads of a start (on [`crate::state::dto::RunSummary`]). Times
/// are milliseconds since the run began (Play).
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Startup {
    /// The checks were done and the game's process started.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub spawned_ms: Option<u64>,
    /// The game's first line: Java runs.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub first_line_ms: Option<u64>,
    /// The installation's own enabled mods (the loader's count also holds its built-in
    /// libraries), once the loader says it loads them, and when.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub mods: Option<u32>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub mods_ms: Option<u64>,
    /// The loader prepares its files on the installation's first start (Fabric).
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub first_start: bool,
    /// Lines the game printed so far.
    #[serde(default)]
    pub lines: u32,
    /// When the last line came: a long silence means the game is thinking.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub last_line_ms: Option<u64>,
    /// The installation's last start that opened its window.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub before: Option<Before>,
}

/// A start that opened its window: how long it took from Play and how many lines.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct Before {
    pub ms: u64,
    pub lines: u32,
}

impl Before {
    fn sound(self) -> bool {
        self.ms > 0 && self.ms <= MAX_MS && self.lines <= MAX_LINES
    }
}

fn file(root: &DataRoot, id: InstanceId) -> PathBuf {
    root.instance_dir(id).join(FILE)
}

/// The installation's last start, if one is kept and sound.
pub fn before(root: &DataRoot, id: InstanceId) -> Option<Before> {
    read(&file(root, id))
}

fn read(path: &Path) -> Option<Before> {
    let meta = std::fs::metadata(path).ok()?;
    if !meta.is_file() || meta.len() > MAX_FILE_BYTES {
        return None;
    }
    let before: Before = serde_json::from_slice(&std::fs::read(path).ok()?).ok()?;
    before.sound().then_some(before)
}

/// Keeps this start for the next one to compare with.
pub fn keep(root: &DataRoot, id: InstanceId, start: Before) {
    if !start.sound() {
        return;
    }
    let path = file(root, id);
    if let Ok(bytes) = serde_json::to_vec(&start) {
        let _ = crate::storage::atomic::write(&path, &bytes);
    }
}

static MODS: LazyLock<Regex> =
    LazyLock::new(|| Regex::new(r"\bLoading (\d{1,6}) mods:").expect("mods line"));

/// The loader's count of the mods it loads, from its line ("Loading 150 mods:").
pub fn mods_in(text: &str) -> Option<u32> {
    MODS.captures(text)?
        .get(1)?
        .as_str()
        .parse::<u32>()
        .ok()
        .filter(|n| *n <= MAX_MODS)
}

/// Fabric's (and Quilt's) note on an installation's first start.
pub fn first_start_in(text: &str) -> bool {
    text.contains("is preparing JARs on first launch")
}

/// Follows one start's lines until its window opens.
pub struct Watch {
    began: Instant,
    // The installation's enabled mods; 0 takes the loader's count.
    own_mods: u32,
    now: Startup,
    sent: Option<Instant>,
}

impl Watch {
    /// A start whose run began `since_play` ago and whose game started now.
    pub fn new(since_play: Duration, before: Option<Before>, own_mods: u32) -> Self {
        let began = Instant::now()
            .checked_sub(since_play)
            .unwrap_or_else(Instant::now);
        Self {
            began,
            own_mods: own_mods.min(MAX_MODS),
            now: Startup {
                spawned_ms: Some(ms(since_play)),
                before,
                ..Startup::default()
            },
            sent: None,
        }
    }

    /// What the interface shows now.
    pub fn now(&self) -> &Startup {
        &self.now
    }

    fn elapsed(&self, at: Instant) -> u64 {
        ms(at.saturating_duration_since(self.began))
    }

    /// Takes one line of the game (already redacted). The start as it is now when the
    /// interface should hear of it: at once for a new step, else at most every
    /// [`EVERY`].
    pub fn line(&mut self, text: &str, at: Instant) -> Option<Startup> {
        let elapsed = self.elapsed(at);
        let mut step = false;
        if self.now.first_line_ms.is_none() {
            self.now.first_line_ms = Some(elapsed);
            step = true;
        }
        if self.now.mods.is_none()
            && let Some(n) = mods_in(text)
        {
            self.now.mods = Some(if self.own_mods > 0 { self.own_mods } else { n });
            self.now.mods_ms = Some(elapsed);
            step = true;
        }
        if !self.now.first_start && first_start_in(text) {
            self.now.first_start = true;
            step = true;
        }
        self.now.lines = self.now.lines.saturating_add(1).min(MAX_LINES);
        self.now.last_line_ms = Some(elapsed);
        let due = self
            .sent
            .is_none_or(|sent| at.saturating_duration_since(sent) >= EVERY);
        (step || due).then(|| {
            self.sent = Some(at);
            self.now.clone()
        })
    }

    /// The start that opened its window now, to keep for the next one.
    pub fn opened(&self, at: Instant) -> Before {
        Before {
            ms: self.elapsed(at).max(1),
            lines: self.now.lines,
        }
    }
}

fn ms(d: Duration) -> u64 {
    u64::try_from(d.as_millis()).unwrap_or(u64::MAX)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_loaders_count_of_mods_is_read_and_bounded() {
        assert_eq!(
            mods_in("[main/INFO] FabricLoader: Loading 463 mods:"),
            Some(463)
        );
        assert_eq!(
            mods_in("[12:00:01] [main/INFO]: Loading 150 mods:"),
            Some(150)
        );
        assert_eq!(mods_in("Loading 99999 mods:"), None);
        assert_eq!(mods_in("Loading mods: 3"), None);
        assert_eq!(mods_in("Reloading 12 mods: no"), None);
        assert_eq!(mods_in("Loading 1234567 mods:"), None);
    }

    #[test]
    fn fabrics_first_start_note_is_seen() {
        assert!(first_start_in(
            "[main/INFO] FabricLoader/GameRemap: Fabric is preparing JARs on first launch, this may take a few seconds..."
        ));
        assert!(!first_start_in("[main/INFO] FabricLoader: Loading 3 mods:"));
    }

    #[test]
    fn steps_go_out_at_once_and_other_lines_at_most_every_400_ms() {
        let mut watch = Watch::new(Duration::from_secs(2), None, 0);
        assert_eq!(watch.now().spawned_ms, Some(2000));
        let t0 = Instant::now();
        let first = watch
            .line("[main/INFO] Loading Minecraft 1.21.1", t0)
            .unwrap();
        assert!(first.first_line_ms.unwrap() >= 2000);
        assert_eq!(first.lines, 1);
        // An ordinary line right after waits.
        assert!(watch.line("[main/INFO] something", t0).is_none());
        // A new step does not.
        let mods = watch
            .line("[main/INFO] FabricLoader: Loading 150 mods:", t0)
            .unwrap();
        assert_eq!(mods.mods, Some(150));
        assert_eq!(mods.lines, 3);
        // Later lines go out after the pause.
        assert!(watch.line("a", t0 + Duration::from_millis(100)).is_none());
        let later = watch.line("b", t0 + Duration::from_millis(500)).unwrap();
        assert_eq!(later.lines, 5);
        // The count is kept once.
        assert!(
            watch
                .line("Loading 3 mods:", t0 + Duration::from_millis(600))
                .is_none()
        );
        assert_eq!(watch.now().mods, Some(150));
        let opened = watch.opened(t0 + Duration::from_millis(700));
        assert_eq!(opened.lines, 6);
        assert!(opened.ms >= 2700);
    }

    #[test]
    fn xml_events_count_the_pack_s_own_mods() {
        let mut watch = Watch::new(Duration::ZERO, None, 48);
        let t0 = Instant::now();
        watch.line(
            r#"<log4j:Event logger="FabricLoader" timestamp="1" level="INFO" thread="main">"#,
            t0,
        );
        watch.line(
            "  <log4j:Message><![CDATA[Loading 145 mods:]]></log4j:Message>",
            t0,
        );
        let done = watch
            .line("</log4j:Event>", t0 + Duration::from_secs(1))
            .unwrap();
        // The pack's own 48 mods, not the loader's count with its libraries.
        assert_eq!(done.mods, Some(48));
        assert_eq!(done.lines, 3);
    }

    #[test]
    fn the_last_start_is_kept_and_junk_is_refused() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join(FILE);
        crate::storage::atomic::write(&path, br#"{"ms":16000,"lines":248}"#).unwrap();
        assert_eq!(
            read(&path),
            Some(Before {
                ms: 16000,
                lines: 248
            })
        );
        for junk in [
            &br#"{"ms":0,"lines":2}"#[..],
            br#"{"ms":99999999999,"lines":2}"#,
            br#"{"ms":5,"lines":99999999}"#,
            br#"{"ms":5,"lines":2,"more":1}"#,
            br#"{"ms":-5,"lines":2}"#,
            b"not json",
        ] {
            crate::storage::atomic::write(&path, junk).unwrap();
            assert_eq!(read(&path), None, "{}", String::from_utf8_lossy(junk));
        }
        crate::storage::atomic::write(&path, &vec![b' '; 5000]).unwrap();
        assert_eq!(read(&path), None);
    }
}
