//! Pieces of big downloads kept for the next try (stage 2).
//!
//! A piece of at least [`KEEP_MIN`] bytes leaves its job's staging for
//! `cache/partial/<alg>-<hex>.part` when the job fails, is cancelled or the
//! launcher stopped during it; the next download of the same digest takes it
//! back and continues with a range request. Pieces are only ever a start of
//! the file: the bytes are hashed again before they are continued and the
//! whole file is checked as before. Kept pieces live [`KEEP_FOR`], take at
//! most [`KEEP_TOTAL`] together and never the disk reserve.

use std::fs;
use std::path::Path;
use std::time::{Duration, SystemTime};

use crate::storage::paths::DataRoot;

/// A smaller piece is cheap to bring again.
pub const KEEP_MIN: u64 = 8 * 1024 * 1024;
/// All kept pieces together.
pub const KEEP_TOTAL: u64 = 2 * 1024 * 1024 * 1024;
/// Since the piece's last byte was written.
pub const KEEP_FOR: Duration = Duration::from_secs(7 * 24 * 60 * 60);
/// More files in the folder than can be valid is junk.
const MAX_ENTRIES: usize = 4096;

/// Whether `name` is a staging name the executor writes: `sha1-<40 hex>.part`
/// or `sha256-<64 hex>.part`, lower case.
pub fn is_part_name(name: &str) -> bool {
    let Some(stem) = name.strip_suffix(".part") else {
        return false;
    };
    let (alg, hex) = match stem.split_once('-') {
        Some(split) => split,
        None => return false,
    };
    let len = match alg {
        "sha1" => 40,
        "sha256" => 64,
        _ => return false,
    };
    hex.len() == len && hex.bytes().all(|b| matches!(b, b'0'..=b'9' | b'a'..=b'f'))
}

/// The size of `path` if it is a plain file, never followed through a link.
fn plain_len(path: &Path) -> Option<u64> {
    let meta = fs::symlink_metadata(path).ok()?;
    meta.file_type().is_file().then_some(meta.len())
}

/// Moves the pieces worth keeping out of a job's staging folder; the caller
/// removes the folder afterwards. Returns how many were kept.
pub fn keep_from(root: &DataRoot, staging: &Path) -> usize {
    let Ok(entries) = fs::read_dir(staging) else {
        return 0;
    };
    let dir = root.partial_downloads_dir();
    let mut kept = 0;
    for entry in entries.flatten().take(MAX_ENTRIES) {
        let name = entry.file_name();
        let Some(name) = name.to_str().filter(|n| is_part_name(n)) else {
            continue;
        };
        let from = entry.path();
        let Some(len) = plain_len(&from).filter(|len| *len >= KEEP_MIN) else {
            continue;
        };
        if fs::create_dir_all(&dir).is_err() {
            return kept;
        }
        let to = dir.join(name);
        // Another job may have kept a longer start of the same file.
        if plain_len(&to).is_some_and(|have| have >= len) {
            continue;
        }
        if fs::rename(&from, &to).is_ok() {
            kept += 1;
        }
    }
    kept
}

/// Takes a kept piece of `name` to `to` (a job's staging path). The piece is
/// moved, so two jobs never continue the same one.
pub fn take(root: &DataRoot, name: &str, to: &Path) -> bool {
    if !is_part_name(name) {
        return false;
    }
    let from = root.partial_downloads_dir().join(name);
    if plain_len(&from).is_none() {
        return false;
    }
    fs::rename(&from, to).is_ok()
}

/// Removes old, surplus and unknown entries, then the oldest pieces while
/// less than `free_at_least` bytes are free on the disk (`available` as the
/// executor's space probe reports it).
pub fn prune(root: &DataRoot, free_at_least: u64, available: Option<u64>) {
    let dir = root.partial_downloads_dir();
    let Ok(entries) = fs::read_dir(&dir) else {
        return;
    };
    let now = SystemTime::now();
    let mut pieces: Vec<(SystemTime, u64, std::path::PathBuf)> = Vec::new();
    for (index, entry) in entries.flatten().enumerate() {
        let path = entry.path();
        let name = entry.file_name();
        let valid = index < MAX_ENTRIES && name.to_str().is_some_and(is_part_name);
        let meta = match fs::symlink_metadata(&path) {
            Ok(meta) => meta,
            Err(_) => continue,
        };
        if !meta.file_type().is_file() {
            // Only plain files belong here; a link is removed, never followed.
            if meta.file_type().is_symlink() {
                let _ = fs::remove_file(&path);
            } else {
                let _ = fs::remove_dir_all(&path);
            }
            continue;
        }
        let written = meta.modified().unwrap_or(SystemTime::UNIX_EPOCH);
        let old = now.duration_since(written).is_ok_and(|age| age > KEEP_FOR);
        // A date in the future is a clock that moved: keep it no longer.
        let future = written.duration_since(now).is_ok_and(|d| d > KEEP_FOR);
        if !valid || old || future || meta.len() < KEEP_MIN {
            let _ = fs::remove_file(&path);
            continue;
        }
        pieces.push((written, meta.len(), path));
    }
    // Newest first, so the oldest go when there is too much.
    pieces.sort_by_key(|p| std::cmp::Reverse(p.0));
    let mut total: u64 = pieces.iter().map(|p| p.1).sum();
    let mut free = available;
    while let Some((_, len, path)) = pieces.last() {
        let short = free.is_some_and(|free| free < free_at_least);
        if total <= KEEP_TOTAL && !short {
            break;
        }
        let (len, path) = (*len, path.clone());
        pieces.pop();
        if fs::remove_file(&path).is_ok() {
            total -= len;
            free = free.map(|f| f.saturating_add(len));
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn piece(path: &Path, len: u64) {
        fs::create_dir_all(path.parent().unwrap()).unwrap();
        let file = fs::File::create(path).unwrap();
        file.set_len(len).unwrap();
    }

    fn root() -> (tempfile::TempDir, DataRoot) {
        let dir = tempfile::tempdir().unwrap();
        let root = DataRoot::new(dir.path().to_path_buf()).unwrap();
        (dir, root)
    }

    const SHA1: &str = "sha1-0123456789abcdef0123456789abcdef01234567.part";

    #[test]
    fn only_executor_names_are_parts() {
        assert!(is_part_name(SHA1));
        assert!(is_part_name(&format!("sha256-{}.part", "a".repeat(64))));
        for bad in [
            "sha1-0123.part",
            "sha1-0123456789ABCDEF0123456789abcdef01234567.part",
            "md5-0123456789abcdef0123456789abcdef01234567.part",
            "sha1-0123456789abcdef0123456789abcdef01234567",
            "sha1-../../0123456789abcdef0123456789abcdef.part",
            "../sha1-0123456789abcdef0123456789abcdef01234567.part",
            "",
        ] {
            assert!(!is_part_name(bad), "{bad}");
        }
    }

    #[test]
    fn big_pieces_are_kept_small_and_unknown_ones_are_not() {
        let (_dir, root) = root();
        let staging = root.download_staging(uuid::Uuid::new_v4());
        piece(&staging.join(SHA1), KEEP_MIN);
        let small = format!("sha256-{}.part", "b".repeat(64));
        piece(&staging.join(&small), KEEP_MIN - 1);
        piece(&staging.join("other.part"), KEEP_MIN);
        assert_eq!(keep_from(&root, &staging), 1);
        let dir = root.partial_downloads_dir();
        assert_eq!(plain_len(&dir.join(SHA1)), Some(KEEP_MIN));
        assert!(!dir.join(&small).exists() && !dir.join("other.part").exists());

        // Taken once: a second job finds nothing.
        let to = root.download_staging(uuid::Uuid::new_v4());
        fs::create_dir_all(&to).unwrap();
        assert!(take(&root, SHA1, &to.join(SHA1)));
        assert!(!take(&root, SHA1, &to.join("again.part")));
        assert!(!take(&root, "../x.part", &to.join("x.part")));
    }

    #[test]
    fn a_shorter_piece_never_replaces_a_longer_one() {
        let (_dir, root) = root();
        piece(&root.partial_downloads_dir().join(SHA1), KEEP_MIN + 10);
        let staging = root.download_staging(uuid::Uuid::new_v4());
        piece(&staging.join(SHA1), KEEP_MIN);
        assert_eq!(keep_from(&root, &staging), 0);
        assert_eq!(
            plain_len(&root.partial_downloads_dir().join(SHA1)),
            Some(KEEP_MIN + 10)
        );
    }

    #[test]
    fn pruning_keeps_the_limits_and_the_disk_reserve() {
        let (_dir, root) = root();
        let dir = root.partial_downloads_dir();
        let name = |c: char| format!("sha1-{}.part", c.to_string().repeat(40));
        // Oldest first: a, b, c.
        for (i, c) in ['a', 'b', 'c'].into_iter().enumerate() {
            let path = dir.join(name(c));
            piece(&path, KEEP_MIN);
            let when = SystemTime::now() - Duration::from_secs(3600 * (3 - i as u64));
            fs::File::options()
                .write(true)
                .open(&path)
                .unwrap()
                .set_modified(when)
                .unwrap();
        }
        let stale = dir.join(name('d'));
        piece(&stale, KEEP_MIN);
        fs::File::options()
            .write(true)
            .open(&stale)
            .unwrap()
            .set_modified(SystemTime::now() - KEEP_FOR - Duration::from_secs(60))
            .unwrap();
        piece(&dir.join("junk.bin"), 10);
        fs::create_dir_all(dir.join("folder")).unwrap();

        prune(&root, 100, Some(1_000));
        assert!(!stale.exists() && !dir.join("junk.bin").exists());
        assert!(!dir.join("folder").exists());
        // 1 000 bytes free, 100 wanted: nothing more goes.
        assert!(dir.join(name('a')).exists());

        // 8 MB short of the reserve: the oldest piece gives way.
        prune(&root, KEEP_MIN + 1_000, Some(1_000));
        assert!(!dir.join(name('a')).exists());
        assert!(dir.join(name('b')).exists() && dir.join(name('c')).exists());
    }
}
