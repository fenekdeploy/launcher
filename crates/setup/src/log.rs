//! Short diagnostic log in `%TEMP%\fenek-setup.log`.
//!
//! Records only fixed step names, exit codes and Windows error numbers (never
//! user paths or player data), so a hang or startup failure on a computer or VM
//! shows where it stopped. Multiple instances append to the same file; a file
//! larger than [`MAX_FILE_BYTES`] is truncated at the next start, and a link or
//! folder at that path is never touched.

use std::fs::{self, File, OpenOptions};
use std::io::Write;
use std::path::{Path, PathBuf};
use std::sync::{Mutex, OnceLock};
use std::time::Instant;

/// Name of the log file inside `%TEMP%`.
pub const FILE_NAME: &str = "fenek-setup.log";
/// Truncated at the next start once it grows past this size.
const MAX_FILE_BYTES: u64 = 64 * 1024;
/// Most lines one run may write, so a repeated error cannot fill the disk.
const MAX_LINES: usize = 200;
/// Longest message kept on one line.
const MAX_LINE_BYTES: usize = 256;

struct State {
    file: Option<File>,
    lines: usize,
    /// This run's lines, for a report the player sends (`report.rs`).
    kept: Vec<String>,
}

struct Logger {
    started: Instant,
    pid: u32,
    state: Mutex<State>,
}

impl Logger {
    fn open(path: &Path) -> Self {
        Self {
            started: Instant::now(),
            pid: std::process::id(),
            state: Mutex::new(State {
                file: open_log_file(path),
                lines: 0,
                kept: Vec::new(),
            }),
        }
    }

    fn write_line(&self, message: &str) {
        let Ok(mut state) = self.state.lock() else {
            return;
        };
        if state.lines >= MAX_LINES {
            return;
        }
        let clean = sanitize(message);
        let ms = self.started.elapsed().as_millis();
        state.lines += 1;
        if let Some(file) = state.file.as_mut()
            && writeln!(file, "[pid={} +{ms}ms] {clean}", self.pid).is_ok()
        {
            let _ = file.flush();
        }
        state.kept.push(format!("+{ms}ms {clean}"));
    }
}

/// Keeps one clean ASCII/UTF-8 line, bounded to [`MAX_LINE_BYTES`].
fn sanitize(message: &str) -> String {
    let mut out = String::with_capacity(message.len().min(MAX_LINE_BYTES));
    for ch in message.chars() {
        let next = if ch.is_control() { ' ' } else { ch };
        if out.len() + next.len_utf8() > MAX_LINE_BYTES {
            break;
        }
        out.push(next);
    }
    out
}

/// Opens `path` for appending if it is missing or a plain file; refuses links and
/// folders. Truncates an oversized plain file first so the log stays bounded.
fn open_log_file(path: &Path) -> Option<File> {
    match fs::symlink_metadata(path) {
        Ok(meta) => {
            if !meta.is_file() || meta.file_type().is_symlink() {
                return None;
            }
            if meta.len() > MAX_FILE_BYTES {
                let _ = OpenOptions::new().write(true).truncate(true).open(path);
            }
        }
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => {}
        Err(_) => return None,
    }
    let file = OpenOptions::new()
        .create(true)
        .append(true)
        .open(path)
        .ok()?;
    // Recheck after opening in case the path was replaced between check and open.
    if fs::symlink_metadata(path).is_ok_and(|meta| meta.is_file() && !meta.file_type().is_symlink())
    {
        Some(file)
    } else {
        None
    }
}

fn default_logger() -> &'static Logger {
    static LOGGER: OnceLock<Logger> = OnceLock::new();
    LOGGER.get_or_init(|| {
        let path: PathBuf = std::env::temp_dir().join(FILE_NAME);
        Logger::open(&path)
    })
}

/// Writes one fixed diagnostic line to `%TEMP%\fenek-setup.log`.
pub fn line(message: &str) {
    default_logger().write_line(message);
}

/// This run's lines, oldest first.
pub fn recent() -> Vec<String> {
    default_logger()
        .state
        .lock()
        .map(|s| s.kept.clone())
        .unwrap_or_default()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn temp_path(name: &str) -> PathBuf {
        std::env::temp_dir().join(format!("setup-log-{name}-{}", std::process::id()))
    }

    #[test]
    fn writes_bounded_sanitized_lines() {
        let path = temp_path("basic.log");
        let _ = fs::remove_file(&path);
        let logger = Logger::open(&path);
        logger.write_line("start\nwith\rcontrol");
        for i in 0..(MAX_LINES + 20) {
            logger.write_line(&format!("step {i}"));
        }
        let text = fs::read_to_string(&path).unwrap();
        let lines: Vec<&str> = text.lines().collect();
        assert_eq!(lines.len(), MAX_LINES);
        assert!(lines[0].contains("start with control"));
        let _ = fs::remove_file(&path);
    }

    #[test]
    fn truncates_oversized_file_on_next_open() {
        let path = temp_path("oversize.log");
        let _ = fs::remove_file(&path);
        fs::write(&path, vec![b'x'; (MAX_FILE_BYTES as usize) + 1024]).unwrap();
        let logger = Logger::open(&path);
        logger.write_line("fresh");
        let text = fs::read_to_string(&path).unwrap();
        assert!(text.len() < 128, "file was not truncated: {}", text.len());
        assert!(text.contains("fresh"));
        let _ = fs::remove_file(&path);
    }

    #[test]
    fn refuses_directory_and_symlink() {
        let dir = temp_path("dir");
        let _ = fs::remove_dir_all(&dir);
        fs::create_dir(&dir).unwrap();
        assert!(open_log_file(&dir).is_none());
        let _ = fs::remove_dir_all(&dir);

        #[cfg(unix)]
        {
            let target = temp_path("target.txt");
            let link = temp_path("link.log");
            let _ = fs::remove_file(&target);
            let _ = fs::remove_file(&link);
            fs::write(&target, "untouched").unwrap();
            std::os::unix::fs::symlink(&target, &link).unwrap();
            assert!(open_log_file(&link).is_none());
            assert_eq!(fs::read_to_string(&target).unwrap(), "untouched");
            let _ = fs::remove_file(&link);
            let _ = fs::remove_file(&target);
        }
    }
}
