//! Folders the launcher writes beside the worlds in an installation's `saves`: a copy
//! before it is moved in whole, and a deleted world while its files go. A launcher that
//! stopped halfway, or a file another program holds, leaves one behind, and the game
//! shows it as one more world: [`sweep`] removes those no work here uses now.

use std::collections::HashSet;
use std::fs;
use std::path::{Path, PathBuf};
use std::sync::Mutex;

use uuid::Uuid;

const COPYING: &str = ".copying-";
const DELETING: &str = ".deleting-";

/// The names of the staged folders in use now; one ID is never given twice.
static IN_USE: Mutex<Option<HashSet<String>>> = Mutex::new(None);

fn in_use<T>(work: impl FnOnce(&mut HashSet<String>) -> T) -> T {
    let mut set = IN_USE.lock().unwrap_or_else(|e| e.into_inner());
    work(set.get_or_insert_default())
}

/// A staged folder's name, kept from [`sweep`] while this lives.
pub struct Staged(PathBuf);

impl Staged {
    /// For a copy written beside the worlds in `saves`.
    pub fn copy(saves: &Path) -> Self {
        Self::named(saves, COPYING)
    }

    /// For a world on its way out of `saves`.
    pub fn delete(saves: &Path) -> Self {
        Self::named(saves, DELETING)
    }

    fn named(saves: &Path, prefix: &str) -> Self {
        let name = format!("{prefix}{}", Uuid::new_v4().simple());
        let path = saves.join(&name);
        in_use(|set| set.insert(name));
        Self(path)
    }

    pub fn path(&self) -> &Path {
        &self.0
    }
}

impl Drop for Staged {
    fn drop(&mut self) {
        if let Some(name) = self.0.file_name().and_then(|n| n.to_str()) {
            in_use(|set| set.remove(name));
        }
    }
}

/// Whether the launcher made a folder of this name.
fn ours(name: &str) -> bool {
    [COPYING, DELETING].iter().any(|prefix| {
        name.strip_prefix(prefix).is_some_and(|id| {
            id.len() == 32 && id.bytes().all(|b| matches!(b, b'0'..=b'9' | b'a'..=b'f'))
        })
    })
}

/// Removes the staged folders left in the installation's `saves`. What is still held
/// waits for the next time.
pub fn sweep(game_dir: &Path) {
    let saves = game_dir.join("saves");
    // Never through a link the game left in place of `saves`.
    if !fs::symlink_metadata(&saves).is_ok_and(|m| m.is_dir()) {
        return;
    }
    let Ok(entries) = fs::read_dir(&saves) else {
        return;
    };
    // Listed first, asked about after: a folder that is there was marked before it was made.
    let found: Vec<String> = entries
        .flatten()
        .filter(|e| e.file_type().is_ok_and(|t| t.is_dir()))
        .filter_map(|e| e.file_name().into_string().ok())
        .filter(|name| ours(name))
        .collect();
    for name in found {
        if !in_use(|set| set.contains(&name)) {
            let _ = fs::remove_dir_all(saves.join(&name));
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn leftovers_go_and_what_is_in_use_or_not_ours_stays() {
        let game = tempfile::tempdir().unwrap();
        let saves = game.path().join("saves");
        let id = "0123456789abcdef0123456789abcdef";
        let make = |name: &str| {
            let dir = saves.join(name);
            fs::create_dir_all(dir.join("region")).unwrap();
            fs::write(dir.join("level.dat"), b"x").unwrap();
            dir
        };
        let copied = make(&format!(".copying-{id}"));
        let deleted = make(&format!(".deleting-{id}"));
        let world = make("World");
        let named = make(".copying-by-hand");
        let live = Staged::copy(&saves);
        fs::create_dir_all(live.path()).unwrap();

        sweep(game.path());
        assert!(!copied.exists() && !deleted.exists());
        assert!(world.exists() && named.exists() && live.path().exists());

        let path = live.path().to_owned();
        drop(live);
        sweep(game.path());
        assert!(!path.exists());
    }

    #[cfg(unix)]
    #[test]
    fn a_link_is_never_followed() {
        let game = tempfile::tempdir().unwrap();
        let elsewhere = tempfile::tempdir().unwrap();
        let kept = elsewhere
            .path()
            .join(".deleting-0123456789abcdef0123456789abcdef");
        fs::create_dir_all(&kept).unwrap();
        std::os::unix::fs::symlink(elsewhere.path(), game.path().join("saves")).unwrap();
        sweep(game.path());
        assert!(kept.exists());
    }
}
