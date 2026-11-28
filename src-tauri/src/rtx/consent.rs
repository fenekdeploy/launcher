//! NVIDIA's reports from the RTX Remix runtime.
//!
//! The runtime keeps the player's choice per game folder in
//! `%LOCALAPPDATA%\NVIDIA\RTXRemix\user_settings\<hash>.conf`: `allowCrashReporting`
//! and `allowUsageTracking`, which its first-start guide shows checked when they are
//! missing (dxvk-remix `util_local_data.cpp`, `util_per_game_config.h`: the hash is
//! XXH3-64 of the folder's full path in UTF-8, 16 hex digits). The launcher writes
//! both as the player chose, off unless they turned them on, before every game.
//!
//! While they are off, the runtime is also given an address for its reports on this
//! computer where nothing listens (`RTX_SENTRY_TEST_DSN`, which NVIDIA's own tools
//! use to keep reports from leaving), so a guide that sets them on again sends
//! nothing. The reports it keeps waiting and the crash dumps go after every game:
//! a dump of the game's memory can hold its sign-in.

use std::io;
use std::path::{Path, PathBuf};

/// The runtime's address for its reports, and one on this computer where nothing
/// listens.
pub const DSN_VAR: &str = "RTX_SENTRY_TEST_DSN";
pub const NOWHERE: &str = "https://00000000000000000000000000000000@127.0.0.1:9/0";
const CRASH: &str = "allowCrashReporting";
const USAGE: &str = "allowUsageTracking";
const MAX_CONF_BYTES: u64 = 64 * 1024;
const MAX_LINES: usize = 1000;

/// `%LOCALAPPDATA%\NVIDIA\RTXRemix\user_settings`, on Windows.
pub fn settings_dir() -> Option<PathBuf> {
    if !cfg!(windows) {
        return None;
    }
    let base = std::env::var_os("LOCALAPPDATA")?;
    let base = PathBuf::from(base);
    base.is_absolute()
        .then(|| base.join("NVIDIA").join("RTXRemix").join("user_settings"))
}

/// The full path as the runtime writes it: no `\\?\` before it.
fn plain_path(path: &Path) -> Option<String> {
    let full = std::fs::canonicalize(path).ok()?;
    let text = full.to_str()?;
    Some(match text.strip_prefix(r"\\?\UNC\") {
        Some(rest) => format!(r"\\{rest}"),
        None => text.strip_prefix(r"\\?\").unwrap_or(text).to_owned(),
    })
}

/// The settings file's name for a full path.
pub(super) fn file_name_for(full_path: &str) -> String {
    format!(
        "{:016x}.conf",
        xxhash_rust::xxh3::xxh3_64(full_path.as_bytes())
    )
}

/// The file with both keys set to `allow`, every other line kept as it was.
pub(super) fn with_choice(text: Option<&str>, allow: bool) -> String {
    let value = if allow { "True" } else { "False" };
    let mut out: Vec<String> = text
        .unwrap_or("")
        .lines()
        .take(MAX_LINES)
        .filter(|line| {
            let key = line.split('=').next().unwrap_or("").trim();
            key != CRASH && key != USAGE
        })
        .map(str::to_owned)
        .collect();
    out.push(format!("{CRASH} = {value}"));
    out.push(format!("{USAGE} = {value}"));
    let mut text = out.join("\n");
    text.push('\n');
    text
}

/// Writes the player's choice for each game folder the runtime may take as its own.
pub fn write(dir: &Path, roots: &[PathBuf], allow: bool) -> io::Result<()> {
    std::fs::create_dir_all(dir)?;
    for root in roots {
        let Some(full) = plain_path(root) else {
            continue;
        };
        let path = dir.join(file_name_for(&full));
        let meta = std::fs::symlink_metadata(&path);
        if meta.as_ref().is_ok_and(|m| m.file_type().is_symlink()) {
            std::fs::remove_file(&path)?;
        }
        let old = match meta {
            Ok(m) if m.is_file() && m.len() <= MAX_CONF_BYTES => {
                std::fs::read_to_string(&path).ok()
            }
            _ => None,
        };
        crate::storage::atomic::write(&path, with_choice(old.as_deref(), allow).as_bytes())?;
    }
    Ok(())
}

/// Removes a folder without following a link in it or in its place.
fn remove_tree(path: &Path) {
    if std::fs::symlink_metadata(path).is_ok_and(|m| m.is_dir()) {
        let _ = std::fs::remove_dir_all(path);
    }
}

/// `.dmp` files in a folder and the folders under it, `depth` levels at most.
fn remove_dumps(dir: &Path, depth: usize, budget: &mut usize) {
    // A link or junction the game left as the folder is never followed;
    // `is_dir` is false for both.
    if !std::fs::symlink_metadata(dir).is_ok_and(|m| m.is_dir()) {
        return;
    }
    let Ok(entries) = std::fs::read_dir(dir) else {
        return;
    };
    for entry in entries.flatten() {
        if *budget == 0 {
            return;
        }
        *budget -= 1;
        let Ok(meta) = std::fs::symlink_metadata(entry.path()) else {
            continue;
        };
        if meta.file_type().is_symlink() {
            continue;
        }
        if meta.is_dir() {
            if depth > 0 {
                remove_dumps(&entry.path(), depth - 1, budget);
            }
        } else if entry
            .file_name()
            .to_str()
            .is_some_and(|n| n.to_ascii_lowercase().ends_with(".dmp"))
        {
            let _ = std::fs::remove_file(entry.path());
        }
    }
}

/// The runtime's waiting reports and every crash dump in the game folder's
/// runtime folders, before and after every game.
pub fn clear_reports(game_dir: &Path) {
    let runtime = game_dir.join("rtx-remix");
    let reports = Path::new("rtx-remix").join("logs").join(".sentry-native");
    if crate::sandbox::plain_way(game_dir, &reports) {
        remove_tree(&game_dir.join(reports));
    }
    let mut budget = 20_000;
    remove_dumps(&runtime, 4, &mut budget);
    remove_dumps(&game_dir.join("crash"), 2, &mut budget);
    remove_dumps(&game_dir.join(super::files::SDK_DIR), 2, &mut budget);
    // Only the game folder itself, not its worlds and the like.
    remove_dumps(game_dir, 0, &mut budget);
}
