//! An installation's touch controls on a phone, as the card "Touch controls on a phone"
//! shows and sets them (stage 5).
//!
//! The game screen keeps where the player put the buttons in `launcher-touch.json` in
//! the game's folder (`TouchLayout.kt`). The card reads which ready layout it is and
//! writes one by its place alone (`{"version":2,"preset":N}` with how the player looks
//! around), which the game screen builds as its editor does. A mod in the same folder
//! could write the file too: it is read as anyone's, bounded, and never followed through
//! a link; only known words come out of it.
use std::path::Path;

use serde::Serialize;
use serde_json::{Map, Value, json};

use crate::error::{LauncherError, LauncherResult};

pub const FILE: &str = "launcher-touch.json";
const PART: &str = "launcher-touch.json.part";
/// As the game screen reads it.
const MAX_BYTES: u64 = 16 * 1024;
const FORMAT: i64 = 2;
/// The ready layouts, in the order of the game screen's `TouchLayout.PRESET_NAMES`.
pub const PRESETS: [&str; 7] = [
    "usual", "bedrock", "fight", "build", "large", "minimal", "left",
];
const SCHEMES: [&str; 3] = ["pad", "joystick", "crosshair"];
const MIN_SENSITIVITY: f64 = 0.25;
const MAX_SENSITIVITY: f64 = 3.0;

/// What the installation's file says.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum TouchState {
    /// No file: the layout for every installation without its own, or the usual one.
    None,
    /// A ready layout, untouched.
    Preset,
    /// The player's own, changed in the editor.
    Own,
    /// A file the game screen will not read: it plays with the usual layout.
    Broken,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct TouchLayoutView {
    pub state: TouchState,
    /// One of [`PRESETS`] while `state` is `preset`.
    pub preset: Option<&'static str>,
    /// One of the schemes while there is a file the game reads.
    pub scheme: Option<&'static str>,
}

impl TouchLayoutView {
    fn of(state: TouchState) -> Self {
        Self {
            state,
            preset: None,
            scheme: None,
        }
    }
}

/// The file as JSON, `None` when there is none, `Err(())` when it is not one the game
/// screen reads (too long, not a plain file, not a layout).
fn read_json(game_dir: &Path) -> Result<Option<Map<String, Value>>, ()> {
    let text = match crate::storage::plain::read_small(game_dir, Path::new(FILE), MAX_BYTES) {
        Ok(Some(text)) => text,
        Ok(None) => return Ok(None),
        Err(_) => return Err(()),
    };
    let Ok(Value::Object(json)) = serde_json::from_str::<Value>(&text) else {
        return Err(());
    };
    match whole(&json, "version") {
        Some(1..=FORMAT) => Ok(Some(json)),
        _ => Err(()),
    }
}

/// A whole number only, as the game screen reads it (TouchLayout.kt `whole`): `1.0` is 1,
/// `1.5` and `"1"` are none, so the card and the game never name different layouts.
fn whole(json: &Map<String, Value>, key: &str) -> Option<i64> {
    let n = json.get(key)?;
    if let Some(i) = n.as_i64() {
        return Some(i);
    }
    let f = n.as_f64()?;
    (f.fract() == 0.0 && f >= f64::from(i32::MIN) && f <= f64::from(i32::MAX)).then_some(f as i64)
}

fn preset_of(json: &Map<String, Value>) -> Option<usize> {
    whole(json, "preset")
        .and_then(|n| usize::try_from(n).ok())
        .filter(|&n| n < PRESETS.len())
}

/// Which layout the installation's game screen will take.
pub fn read(game_dir: &Path) -> TouchLayoutView {
    let json = match read_json(game_dir) {
        Ok(Some(json)) => json,
        Ok(None) => return TouchLayoutView::of(TouchState::None),
        Err(()) => return TouchLayoutView::of(TouchState::Broken),
    };
    let preset = preset_of(&json);
    // A ready layout by its place alone is built from it, the fights' with the crosshair.
    let alone = !json.contains_key("controls") && !json.contains_key("keys");
    let scheme = match (preset, alone) {
        (Some(2), true) => "crosshair",
        (Some(_), true) => "joystick",
        _ => json
            .get("scheme")
            .and_then(Value::as_str)
            .and_then(|s| SCHEMES.iter().find(|k| **k == s).copied())
            .unwrap_or("joystick"),
    };
    TouchLayoutView {
        state: if preset.is_some() {
            TouchState::Preset
        } else {
            TouchState::Own
        },
        preset: preset.map(|n| PRESETS[n]),
        scheme: Some(scheme),
    }
}

/// Puts a ready layout in the installation, keeping how the player looks around
/// (sensitivity, inverted looking, buzz) from the file there, or takes the file away
/// (`None`): the game screen then takes the layout for every installation without its
/// own, or the usual one. Written whole or not at all.
pub fn set(game_dir: &Path, preset: Option<&str>) -> LauncherResult<TouchLayoutView> {
    let file = game_dir.join(FILE);
    let Some(name) = preset else {
        match std::fs::symlink_metadata(&file) {
            Ok(meta) if meta.is_dir() => return Err(not_written()),
            Ok(_) => std::fs::remove_file(&file).map_err(|_| not_written())?,
            Err(_) => {}
        }
        return Ok(read(game_dir));
    };
    let index = PRESETS
        .iter()
        .position(|p| *p == name)
        .ok_or_else(|| LauncherError::invalid_input("This ready-made layout does not exist."))?;
    let old = read_json(game_dir).ok().flatten().unwrap_or_default();
    let sensitivity = old
        .get("sensitivity")
        .and_then(Value::as_f64)
        .filter(|v| v.is_finite())
        .map_or(1.0, |v| v.clamp(MIN_SENSITIVITY, MAX_SENSITIVITY));
    let flag = |key: &str, usual: bool| old.get(key).and_then(Value::as_bool).unwrap_or(usual);
    let body = json!({
        "version": FORMAT,
        "preset": index,
        "sensitivity": sensitivity,
        "invertY": flag("invertY", false),
        "vibrate": flag("vibrate", true),
    });
    if !game_dir.is_dir() {
        return Err(LauncherError::invalid_input(
            "The installation’s game folder doesn’t exist yet.",
        ));
    }
    let part = game_dir.join(PART);
    // The part is made new, never written through whatever the game left in its place.
    let written = remove_if_there(&part)
        .and_then(|()| {
            std::fs::OpenOptions::new()
                .write(true)
                .create_new(true)
                .open(&part)
        })
        .and_then(|mut out| {
            use std::io::Write;
            out.write_all(body.to_string().as_bytes())?;
            out.sync_all()
        })
        .and_then(|()| {
            // A folder in the file's place is not replaced.
            if std::fs::symlink_metadata(&file).is_ok_and(|m| m.is_dir()) {
                return Err(std::io::Error::other("a folder"));
            }
            std::fs::rename(&part, &file)
        });
    if written.is_err() {
        let _ = std::fs::remove_file(&part);
        return Err(not_written());
    }
    Ok(read(game_dir))
}

fn remove_if_there(path: &Path) -> std::io::Result<()> {
    match std::fs::remove_file(path) {
        Err(e) if e.kind() != std::io::ErrorKind::NotFound => Err(e),
        _ => Ok(()),
    }
}

fn not_written() -> LauncherError {
    LauncherError::internal("Couldn’t save the touch layout.")
}

#[cfg(test)]
mod tests {
    #![allow(clippy::unwrap_used)]
    use super::*;

    fn with(text: &str) -> tempfile::TempDir {
        let dir = tempfile::tempdir().unwrap();
        std::fs::write(dir.path().join(FILE), text).unwrap();
        dir
    }

    #[test]
    fn the_layout_is_read_as_the_game_screen_reads_it() {
        let dir = tempfile::tempdir().unwrap();
        assert_eq!(read(dir.path()).state, TouchState::None);
        let own = with(r#"{"version":2,"scheme":"pad","controls":{"jump":{"size":1.2}}}"#);
        assert_eq!(
            read(own.path()),
            TouchLayoutView {
                state: TouchState::Own,
                preset: None,
                scheme: Some("pad")
            }
        );
        let kept = with(r#"{"version":2,"preset":3,"scheme":"joystick","controls":{}}"#);
        assert_eq!(read(kept.path()).preset, Some("build"));
        let alone = with(r#"{"version":2,"preset":2}"#);
        assert_eq!(read(alone.path()).scheme, Some("crosshair"));
        let old = with(r#"{"version":1,"opacity":0.5,"controls":{}}"#);
        assert_eq!(read(old.path()).state, TouchState::Own);
        // A whole number written with a point is that number, as on the game screen.
        let point = with(r#"{"version":2.0,"preset":1.0,"controls":{}}"#);
        assert_eq!(read(point.path()).preset, Some("bedrock"));
        let unknown = with("{\"version\":2,\"scheme\":\"wasd\\u202e\",\"controls\":{}}");
        assert_eq!(read(unknown.path()).scheme, Some("joystick"));
    }

    #[test]
    fn junk_reads_as_broken_and_names_nothing() {
        for text in [
            "",
            "[]",
            "not json",
            r#"{"version":3}"#,
            r#"{"version":"2"}"#,
            r#"{"version":0}"#,
            r#"{"preset":1}"#,
        ] {
            assert_eq!(read(with(text).path()).state, TouchState::Broken, "{text}");
        }
        let big = format!(r#"{{"version":2,"pad":"{}"}}"#, "x".repeat(17 * 1024));
        assert_eq!(read(with(&big).path()).state, TouchState::Broken);
        for preset in ["-1", "7", "99999999999999999999", "1.5", "\"bedrock\""] {
            let dir = with(&format!(
                r#"{{"version":2,"preset":{preset},"controls":{{}}}}"#
            ));
            let view = read(dir.path());
            assert_eq!(view.preset, None, "{preset}");
        }
        let dir = tempfile::tempdir().unwrap();
        std::fs::create_dir(dir.path().join(FILE)).unwrap();
        assert_eq!(read(dir.path()).state, TouchState::Broken);
    }

    #[cfg(unix)]
    #[test]
    fn a_link_is_not_followed() {
        let outside = with(r#"{"version":2,"preset":1}"#);
        let dir = tempfile::tempdir().unwrap();
        std::os::unix::fs::symlink(outside.path().join(FILE), dir.path().join(FILE)).unwrap();
        assert_eq!(read(dir.path()).state, TouchState::Broken);
        // Setting a layout replaces the link, never the file it points at.
        set(dir.path(), Some("usual")).unwrap();
        assert!(
            !std::fs::symlink_metadata(dir.path().join(FILE))
                .unwrap()
                .is_symlink()
        );
        assert_eq!(
            std::fs::read_to_string(outside.path().join(FILE)).unwrap(),
            r#"{"version":2,"preset":1}"#
        );
    }

    #[cfg(unix)]
    #[test]
    fn a_part_left_as_a_link_is_not_written_through() {
        let outside = tempfile::tempdir().unwrap();
        let target = outside.path().join("target");
        std::fs::write(&target, "kept").unwrap();
        let dir = tempfile::tempdir().unwrap();
        std::os::unix::fs::symlink(&target, dir.path().join(PART)).unwrap();
        assert_eq!(
            set(dir.path(), Some("usual")).unwrap().preset,
            Some("usual")
        );
        assert_eq!(std::fs::read_to_string(&target).unwrap(), "kept");
        assert!(!dir.path().join(PART).exists());
    }

    #[cfg(target_os = "linux")]
    #[test]
    fn a_pipe_in_the_file_place_does_not_hold_the_read() {
        let dir = tempfile::tempdir().unwrap();
        rustix::fs::mknodat(
            rustix::fs::CWD,
            dir.path().join(FILE),
            rustix::fs::FileType::Fifo,
            rustix::fs::Mode::from_raw_mode(0o600),
            0,
        )
        .unwrap();
        assert_eq!(read(dir.path()).state, TouchState::Broken);
        assert!(crate::storage::plain::read_small(dir.path(), Path::new(FILE), 64).is_err());
    }

    #[test]
    fn a_ready_layout_keeps_how_the_player_looks_around() {
        let dir =
            with(r#"{"version":2,"sensitivity":2.5,"invertY":true,"vibrate":false,"controls":{}}"#);
        let view = set(dir.path(), Some("fight")).unwrap();
        assert_eq!(view.state, TouchState::Preset);
        assert_eq!(view.preset, Some("fight"));
        let json: Value =
            serde_json::from_str(&std::fs::read_to_string(dir.path().join(FILE)).unwrap()).unwrap();
        assert_eq!(
            json,
            json!({"version":2,"preset":2,"sensitivity":2.5,"invertY":true,"vibrate":false})
        );
        assert!(!dir.path().join(PART).exists());
        let wild = with(r#"{"version":2,"sensitivity":1e300,"invertY":"yes","controls":{}}"#);
        set(wild.path(), Some("usual")).unwrap();
        let json: Value =
            serde_json::from_str(&std::fs::read_to_string(wild.path().join(FILE)).unwrap())
                .unwrap();
        assert_eq!(json["sensitivity"], json!(MAX_SENSITIVITY));
        assert_eq!(json["invertY"], json!(false));
        // From a broken file only the usual look.
        let broken = with("{");
        set(broken.path(), Some("left")).unwrap();
        assert_eq!(read(broken.path()).preset, Some("left"));
    }

    #[test]
    fn only_known_layouts_are_written_and_taking_one_away_leaves_none() {
        let dir = with(r#"{"version":2,"controls":{}}"#);
        for name in ["", "own", "USUAL", "usual ", "../usual", "left\u{0}"] {
            assert!(set(dir.path(), Some(name)).is_err(), "{name:?}");
        }
        assert_eq!(read(dir.path()).state, TouchState::Own);
        assert_eq!(set(dir.path(), None).unwrap().state, TouchState::None);
        assert_eq!(set(dir.path(), None).unwrap().state, TouchState::None);
        let gone = tempfile::tempdir().unwrap();
        assert!(set(&gone.path().join("missing"), Some("usual")).is_err());
        let folder = tempfile::tempdir().unwrap();
        std::fs::create_dir(folder.path().join(FILE)).unwrap();
        assert!(set(folder.path(), Some("usual")).is_err());
        assert!(set(folder.path(), None).is_err());
        assert!(!folder.path().join(PART).exists());
    }
}
