//! Files and folders dropped on the main window.
//!
//! The native drop handler hands the core the dropped paths. The page is told
//! only where the pointer is and how many things it carries, and asks for what
//! was dropped by command: a field takes the files' contents (`take_files`),
//! the import dialog the one folder or zip (`take_one`). Nothing but a drop
//! the player made puts a path here; it is taken once, and a drop older than a
//! minute or followed by a new drag is forgotten.

use std::io::{Read, Seek, SeekFrom};
use std::path::{Path, PathBuf};
use std::sync::Mutex;
use std::time::{Duration, Instant};

use base64::Engine as _;
use serde::Serialize;
use tauri::{DragDropEvent, Emitter, Manager, Runtime, Window};

use crate::error::{LauncherError, LauncherResult};

/// The event the main page hears; it never carries a path.
pub const EVENT: &str = "file-drop";
/// Paths kept from one drop.
const MAX_PATHS: usize = 64;
/// Paths looked at to tell folders from files while the drag goes on.
const LOOKED_AT: usize = 16;
/// How long a drop waits for a field to take it.
const KEPT_FOR: Duration = Duration::from_secs(60);

/// Files handed to the page from one drop.
pub const MAX_FILES: usize = 10;
/// The largest file read whole.
pub const MAX_FILE_BYTES: u64 = 16 * 1024 * 1024;
/// The largest end of a file read when the whole is too large.
pub const MAX_TAIL_BYTES: u64 = 4 * 1024 * 1024;
/// What one drop hands to the page in all.
const MAX_TOTAL_BYTES: u64 = 48 * 1024 * 1024;
const MAX_NAME_CHARS: usize = 120;

#[derive(Default)]
pub struct Dropped(Mutex<Option<(Instant, Vec<PathBuf>)>>);

impl Dropped {
    fn set(&self, paths: Option<Vec<PathBuf>>) {
        *self
            .0
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner) =
            paths.map(|paths| (Instant::now(), paths));
    }

    /// The last drop, once; `None` when there is none or it is too old.
    fn take(&self) -> Option<Vec<PathBuf>> {
        self.0
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner)
            .take()
            .filter(|(at, _)| at.elapsed() <= KEPT_FOR)
            .map(|(_, paths)| paths)
    }
}

/// What the page hears while something is dragged over the window.
#[derive(Debug, Clone, Copy, Serialize, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct Signal {
    pub phase: Phase,
    /// The pointer in physical pixels of the page; 0 on leave.
    pub x: f64,
    pub y: f64,
    /// Counted on enter and drop: things carried, and which of them are
    /// folders or zips. 0 while moving.
    pub items: u32,
    pub folders: u32,
    pub zips: u32,
}

#[derive(Debug, Clone, Copy, Serialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub enum Phase {
    Enter,
    Over,
    Leave,
    Drop,
}

/// Maximum regular files taken from one drop for installation content.
pub const MAX_CONTENT_FILES: usize = 32;

fn is_archive(path: &Path) -> bool {
    path.extension()
        .is_some_and(|e| e.eq_ignore_ascii_case("zip") || e.eq_ignore_ascii_case("mrpack"))
}

fn counted(phase: Phase, x: f64, y: f64, paths: &[PathBuf]) -> Signal {
    let looked = &paths[..paths.len().min(LOOKED_AT)];
    let folders = looked.iter().filter(|p| p.is_dir()).count();
    let zips = looked
        .iter()
        .filter(|p| is_archive(p) && p.is_file())
        .count();
    Signal {
        phase,
        x,
        y,
        items: u32::try_from(paths.len()).unwrap_or(u32::MAX),
        folders: u32::try_from(folders).unwrap_or(0),
        zips: u32::try_from(zips).unwrap_or(0),
    }
}

/// Keeps a drop on the main window and tells its page, without the paths.
pub fn on_drag_drop<R: Runtime>(window: &Window<R>, event: &DragDropEvent) {
    let dropped = window.state::<Dropped>();
    let signal = match event {
        DragDropEvent::Enter { paths, position } => {
            dropped.set(None);
            counted(Phase::Enter, position.x, position.y, paths)
        }
        DragDropEvent::Over { position } => Signal {
            phase: Phase::Over,
            x: position.x,
            y: position.y,
            items: 0,
            folders: 0,
            zips: 0,
        },
        DragDropEvent::Drop { paths, position } => {
            let kept: Vec<PathBuf> = paths.iter().take(MAX_PATHS).cloned().collect();
            dropped.set((!kept.is_empty()).then_some(kept));
            counted(Phase::Drop, position.x, position.y, paths)
        }
        DragDropEvent::Leave => Signal {
            phase: Phase::Leave,
            x: 0.0,
            y: 0.0,
            items: 0,
            folders: 0,
            zips: 0,
        },
        _ => return,
    };
    let _ = window.emit_to(window.label(), EVENT, signal);
}

fn drop_one_thing() -> LauncherError {
    LauncherError::invalid_input("Drag in just one folder, zip or .mrpack.")
}

/// The one folder, zip or `.mrpack` of the last drop.
pub fn take_one(dropped: &Dropped) -> LauncherResult<PathBuf> {
    let mut paths = dropped.take().ok_or_else(drop_one_thing)?;
    if paths.len() != 1 {
        return Err(drop_one_thing());
    }
    let path = paths.remove(0);
    let meta = std::fs::metadata(&path).map_err(|_| drop_one_thing())?;
    if meta.is_dir() || (meta.is_file() && is_archive(&path)) {
        Ok(path)
    } else {
        Err(drop_one_thing())
    }
}

/// The regular files of the last drop (folders left out), up to
/// [`MAX_CONTENT_FILES`], kept inside the core without reading them into base64.
pub fn take_paths(dropped: &Dropped) -> LauncherResult<Vec<PathBuf>> {
    let Some(paths) = dropped.take() else {
        return Ok(Vec::new());
    };
    let mut out = Vec::new();
    for path in paths {
        if out.len() >= MAX_CONTENT_FILES {
            break;
        }
        // A link is followed: the player dropped it as the file it opens.
        if std::fs::metadata(&path).is_ok_and(|m| m.is_file()) {
            out.push(path);
        }
    }
    Ok(out)
}

/// A dropped file for a field of the page.
#[derive(Debug, Clone, Serialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct DroppedFile {
    pub name: String,
    pub size: u64,
    /// Base64 of the file, or of its end when `tail`; `None` when it is
    /// larger than the field takes.
    pub data: Option<String>,
    pub tail: bool,
}

/// The regular files of the last drop (folders are left out), at most
/// `MAX_FILES`. A file up to `max_bytes` is read whole; a larger one, its last
/// `tail_bytes` when that is not 0, else nothing. Both are bounded here.
pub fn take_files(
    dropped: &Dropped,
    max_bytes: u64,
    tail_bytes: u64,
) -> LauncherResult<Vec<DroppedFile>> {
    let Some(paths) = dropped.take() else {
        return Ok(Vec::new());
    };
    let max_bytes = max_bytes.min(MAX_FILE_BYTES);
    let tail_bytes = tail_bytes.min(MAX_TAIL_BYTES);
    let mut left = MAX_TOTAL_BYTES;
    let mut files = Vec::new();
    for path in paths {
        if files.len() >= MAX_FILES {
            break;
        }
        // A link is followed: the player dropped it as the file it opens.
        let Ok(meta) = std::fs::metadata(&path) else {
            continue;
        };
        if !meta.is_file() {
            continue;
        }
        let name: String = path
            .file_name()
            .map(|n| {
                n.to_string_lossy()
                    .chars()
                    .filter(|c| !c.is_control())
                    .take(MAX_NAME_CHARS)
                    .collect()
            })
            .unwrap_or_default();
        let size = meta.len();
        let (want, tail) = if size <= max_bytes {
            (Some(size), false)
        } else if tail_bytes > 0 {
            (Some(tail_bytes), true)
        } else {
            (None, false)
        };
        let data = match want.filter(|&n| n <= left) {
            Some(n) => match read(&path, n, tail) {
                Ok(bytes) => {
                    left -= bytes.len() as u64;
                    Some(base64::engine::general_purpose::STANDARD.encode(bytes))
                }
                Err(_) => continue,
            },
            None => None,
        };
        files.push(DroppedFile {
            name,
            size,
            data,
            tail: tail && want.is_some(),
        });
    }
    Ok(files)
}

/// At most `n` bytes: the start, or the end when `tail`. A file that grew
/// since it was measured is still read only that far.
fn read(path: &Path, n: u64, tail: bool) -> std::io::Result<Vec<u8>> {
    let mut file = std::fs::File::open(path)?;
    if tail {
        file.seek(SeekFrom::End(-i64::try_from(n).unwrap_or(i64::MAX)))?;
    }
    let mut bytes = Vec::new();
    file.take(n).read_to_end(&mut bytes)?;
    Ok(bytes)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn dropped(paths: Vec<PathBuf>) -> Dropped {
        let dropped = Dropped::default();
        dropped.set(Some(paths));
        dropped
    }

    #[test]
    fn a_drop_is_taken_once() {
        let dir = tempfile::tempdir().unwrap();
        let state = dropped(vec![dir.path().to_path_buf()]);
        assert_eq!(take_one(&state).unwrap(), dir.path());
        assert!(take_one(&state).is_err());
        assert!(take_files(&state, 1024, 0).unwrap().is_empty());
    }

    #[test]
    fn an_old_drop_is_forgotten() {
        let dir = tempfile::tempdir().unwrap();
        let state = Dropped::default();
        *state.0.lock().unwrap() = Some((
            Instant::now() - KEPT_FOR - Duration::from_secs(1),
            vec![dir.path().to_path_buf()],
        ));
        assert!(take_one(&state).is_err());
    }

    #[test]
    fn the_import_takes_one_folder_or_one_zip() {
        let dir = tempfile::tempdir().unwrap();
        let zip = dir.path().join("Pack.ZIP");
        let mrpack = dir.path().join("MyPack.MRPACK");
        let text = dir.path().join("notes.txt");
        std::fs::write(&zip, b"PK").unwrap();
        std::fs::write(&mrpack, b"PK").unwrap();
        std::fs::write(&text, b"hi").unwrap();
        assert_eq!(take_one(&dropped(vec![zip.clone()])).unwrap(), zip);
        assert_eq!(take_one(&dropped(vec![mrpack.clone()])).unwrap(), mrpack);
        assert!(take_one(&dropped(vec![text.clone()])).is_err());
        assert!(take_one(&dropped(vec![zip.clone(), text])).is_err());
        assert!(take_one(&dropped(vec![dir.path().join("gone")])).is_err());
    }

    #[test]
    fn files_are_read_within_bounds() {
        let dir = tempfile::tempdir().unwrap();
        let small = dir.path().join("a.png");
        let large = dir.path().join("latest.log");
        std::fs::write(&small, b"12345").unwrap();
        std::fs::write(&large, b"0123456789").unwrap();
        let sub = dir.path().join("folder");
        std::fs::create_dir(&sub).unwrap();
        let files = take_files(&dropped(vec![small, sub, large.clone()]), 5, 3).unwrap();
        assert_eq!(files.len(), 2, "the folder is left out");
        assert_eq!(files[0].name, "a.png");
        assert_eq!(files[0].data.as_deref(), Some("MTIzNDU="));
        assert!(!files[0].tail);
        assert_eq!(files[1].size, 10);
        assert_eq!(files[1].data.as_deref(), Some("Nzg5"), "the end: 789");
        assert!(files[1].tail);

        let files = take_files(&dropped(vec![large]), 5, 0).unwrap();
        assert_eq!(files[0].data, None, "too large and no end asked");
    }

    #[test]
    fn a_drop_hands_at_most_ten_files() {
        let dir = tempfile::tempdir().unwrap();
        let paths: Vec<PathBuf> = (0..14)
            .map(|i| {
                let path = dir.path().join(format!("{i}.txt"));
                std::fs::write(&path, b"x").unwrap();
                path
            })
            .collect();
        assert_eq!(take_files(&dropped(paths), 1, 0).unwrap().len(), MAX_FILES);
    }

    #[test]
    fn take_paths_keeps_regular_files_up_to_limit() {
        let dir = tempfile::tempdir().unwrap();
        let sub = dir.path().join("folder");
        std::fs::create_dir(&sub).unwrap();
        let mut paths = vec![sub];
        for i in 0..(MAX_CONTENT_FILES + 4) {
            let path = dir.path().join(format!("mod-{i}.jar"));
            std::fs::write(&path, b"PK").unwrap();
            paths.push(path);
        }
        let state = dropped(paths);
        let taken = take_paths(&state).unwrap();
        assert_eq!(taken.len(), MAX_CONTENT_FILES);
        assert!(take_paths(&state).unwrap().is_empty());
    }

    #[test]
    fn the_signal_counts_folders_and_zips() {
        let dir = tempfile::tempdir().unwrap();
        let zip = dir.path().join("a.zip");
        let mrpack = dir.path().join("b.mrpack");
        std::fs::write(&zip, b"PK").unwrap();
        std::fs::write(&mrpack, b"PK").unwrap();
        let signal = counted(
            Phase::Drop,
            1.0,
            2.0,
            &[dir.path().to_path_buf(), zip, mrpack],
        );
        assert_eq!((signal.items, signal.folders, signal.zips), (3, 1, 2));
        let json = serde_json::to_value(signal).unwrap();
        assert_eq!(json["phase"], "drop");
        assert!(json.get("paths").is_none());
    }
}
