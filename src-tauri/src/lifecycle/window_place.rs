//! Where the main and console windows stand (the main window since the owner,
//! 2026-11-24): each opens where the player left it, maximized if it was, and where it
//! would be out of reach (a monitor unplugged since) it opens as at first.
//!
//! The place is kept in logical pixels in `<label>-window.json` in the data folder
//! (`main-window.json`, `console-window.json`), on this computer only. A file that is
//! junk, out of bounds or unreadable is ignored.

use std::path::{Path, PathBuf};

use serde::{Deserialize, Serialize};

/// The smallest window kept: the console's own smallest size (`show_console_window`);
/// the main window's own is larger, and its builder holds it.
pub const MIN_WIDTH: f64 = 560.0;
pub const MIN_HEIGHT: f64 = 320.0;
/// No screen is larger; a bigger number is junk.
const MAX_SIDE: f64 = 16_384.0;
/// How much of the window's top edge must lie on a monitor: enough to take it by its
/// title bar.
const GRIP_WIDTH: f64 = 120.0;
const GRIP_HEIGHT: f64 = 24.0;
/// The file never grows beyond this.
const MAX_FILE_BYTES: u64 = 4096;

/// The window's outer corner and inner size, in logical pixels, as it was last shown
/// not maximized, and whether it was maximized.
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Place {
    pub x: f64,
    pub y: f64,
    pub width: f64,
    pub height: f64,
    #[serde(default)]
    pub maximized: bool,
}

impl Place {
    /// A place within the bounds any real screen has; `None` for junk.
    pub fn checked(self) -> Option<Self> {
        let finite = [self.x, self.y, self.width, self.height]
            .iter()
            .all(|v| v.is_finite());
        (finite
            && self.x.abs() <= MAX_SIDE * 4.0
            && self.y.abs() <= MAX_SIDE * 4.0
            && (MIN_WIDTH..=MAX_SIDE).contains(&self.width)
            && (MIN_HEIGHT..=MAX_SIDE).contains(&self.height))
        .then(|| Self {
            x: self.x.round(),
            y: self.y.round(),
            width: self.width.round(),
            height: self.height.round(),
            maximized: self.maximized,
        })
    }

    /// Whether the window's title bar lies on one of `monitors` (x, y, width, height,
    /// in logical pixels) enough to be taken with the mouse.
    pub fn reachable(&self, monitors: &[(f64, f64, f64, f64)]) -> bool {
        let grip = (self.x, self.y, self.width, GRIP_HEIGHT);
        monitors.iter().any(|&(mx, my, mw, mh)| {
            let left = grip.0.max(mx);
            let right = (grip.0 + grip.2).min(mx + mw);
            let top = grip.1.max(my);
            let bottom = (grip.1 + grip.3).min(my + mh);
            right - left >= GRIP_WIDTH.min(grip.2) && bottom - top >= GRIP_HEIGHT
        })
    }
}

/// The file of the window `label` ("main" or "console"; nothing else is kept).
pub fn path(data_root: &Path, label: &str) -> Option<PathBuf> {
    matches!(label, "main" | "console").then(|| data_root.join(format!("{label}-window.json")))
}

pub fn read(file: &Path) -> Option<Place> {
    let metadata = std::fs::metadata(file).ok()?;
    if !metadata.is_file() || metadata.len() > MAX_FILE_BYTES {
        return None;
    }
    let text = std::fs::read_to_string(file).ok()?;
    serde_json::from_str::<Place>(&text).ok()?.checked()
}

/// Best effort: a place not kept only means the next window opens as at first.
pub fn write(file: &Path, place: Place) {
    if let Some(place) = place.checked()
        && let Ok(bytes) = serde_json::to_vec(&place)
    {
        let _ = crate::storage::atomic::write(file, &bytes);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const SCREEN: (f64, f64, f64, f64) = (0.0, 0.0, 1920.0, 1080.0);
    const LEFT: (f64, f64, f64, f64) = (-1280.0, 0.0, 1280.0, 1024.0);

    fn place(x: f64, y: f64) -> Place {
        Place {
            x,
            y,
            width: 980.0,
            height: 620.0,
            maximized: false,
        }
    }

    #[test]
    fn a_place_is_kept_and_read_back() {
        let dir = tempfile::tempdir().unwrap();
        let file = path(dir.path(), "main").unwrap();
        assert_eq!(read(&file), None);
        write(&file, place(100.4, 80.6));
        assert_eq!(read(&file), Some(place(100.0, 81.0)));
        let maximized = Place {
            maximized: true,
            ..place(10.0, 20.0)
        };
        write(&file, maximized);
        assert_eq!(read(&file), Some(maximized));
        // A console file from before keeps reading.
        let console = path(dir.path(), "console").unwrap();
        std::fs::write(&console, "{\"x\":1,\"y\":2,\"width\":980,\"height\":620}").unwrap();
        assert_eq!(read(&console), Some(place(1.0, 2.0)));
        // Only the two windows have a file.
        assert_eq!(path(dir.path(), "../x"), None);
    }

    #[test]
    fn junk_is_never_a_place() {
        let dir = tempfile::tempdir().unwrap();
        let file = path(dir.path(), "console").unwrap();
        for junk in [
            "",
            "null",
            "[]",
            "{\"x\":1}",
            "{\"x\":0,\"y\":0,\"width\":10,\"height\":620}",
            "{\"x\":0,\"y\":0,\"width\":980,\"height\":1e300}",
            "{\"x\":1e9,\"y\":0,\"width\":980,\"height\":620}",
            "{\"x\":0,\"y\":0,\"width\":980,\"height\":620,\"more\":1}",
            "{\"x\":\"0\",\"y\":0,\"width\":980,\"height\":620}",
            "{\"x\":0,\"y\":0,\"width\":980,\"height\":620,\"maximized\":1}",
        ] {
            std::fs::write(&file, junk).unwrap();
            assert_eq!(read(&file), None, "{junk}");
        }
        std::fs::write(&file, " ".repeat(5000)).unwrap();
        assert_eq!(read(&file), None);
        // Junk is not written either.
        let _ = std::fs::remove_file(&file);
        write(
            &file,
            Place {
                width: f64::NAN,
                ..place(0.0, 0.0)
            },
        );
        assert!(!file.exists());
    }

    #[test]
    fn a_window_off_every_monitor_is_not_reachable() {
        assert!(place(100.0, 100.0).reachable(&[SCREEN]));
        // Partly off the edge, its title bar still in reach.
        assert!(place(1700.0, 100.0).reachable(&[SCREEN]));
        assert!(place(-800.0, 100.0).reachable(&[SCREEN]));
        // The second monitor was unplugged.
        assert!(place(-1000.0, 200.0).reachable(&[LEFT, SCREEN]));
        assert!(!place(-1000.0, 200.0).reachable(&[SCREEN]));
        // Title bar above the top or below the bottom.
        assert!(!place(100.0, -100.0).reachable(&[SCREEN]));
        assert!(!place(100.0, 1070.0).reachable(&[SCREEN]));
        assert!(!place(1850.0, 100.0).reachable(&[SCREEN]));
        assert!(!place(100.0, 100.0).reachable(&[]));
    }
}
