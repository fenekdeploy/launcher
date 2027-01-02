//! "Find the culprit in this world": a crash search whose runs open a copy of
//! the world that crashes instead of stopping at the menu.
//!
//! Before every run the world is copied afresh to [`COPY`] in `saves/`, so each run
//! starts where the crash did and the player's own world is never opened. The game
//! opens the copy through Quick Play from 1.20 on, and before that the skins mod opens it
//! from the menu (`-Dfenekskins.probe.open`). The mod writes `world` once its server has run [`World::seconds`] of ticks there without a crash
//! (`-Dfenekskins.probe.world`). The copy goes when the search puts its files back.

use std::path::{Path, PathBuf};

use serde::{Deserialize, Serialize};

use crate::error::{ErrorCode, LauncherError, LauncherResult};

/// The copy's folder in `saves/`: the launcher's own, replaced before every run.
pub const COPY: &str = "launcher-culprit-search";
/// The word the skins mod writes after the world has played.
pub const WORD: &str = "world";
/// How long a run plays the world: about as long as the game took to crash, in these
/// bounds (the mod takes 10 to 1800).
pub const MIN_SECONDS: u32 = 60;
pub const MAX_SECONDS: u32 = 600;
/// The largest world copied for a search.
pub const MAX_BYTES: u64 = 8 * 1024 * 1024 * 1024;
/// What a run takes beyond its play: starting Java and loading the world.
const LOAD_SECONDS: u64 = 180;

/// The world a search plays.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct World {
    /// The player's world, a folder in `saves/`; only ever read.
    pub folder: String,
    /// Seconds of the world's ticks a run plays.
    pub seconds: u32,
}

impl World {
    /// A world to search in, for a crash that came `crash_seconds` after the start.
    pub fn new(folder: &str, crash_seconds: u32) -> Option<Self> {
        let world = Self {
            folder: folder.to_owned(),
            seconds: crash_seconds.clamp(MIN_SECONDS, MAX_SECONDS),
        };
        world.is_sound().then_some(world)
    }

    pub fn is_sound(&self) -> bool {
        crate::backup::store::valid_world_name(&self.folder)
            && self.folder.len() <= 255
            && !self.folder.eq_ignore_ascii_case(COPY)
            && (MIN_SECONDS..=MAX_SECONDS).contains(&self.seconds)
    }

    /// How long a run may take before the player is asked.
    pub fn wait(&self) -> std::time::Duration {
        std::time::Duration::from_secs(LOAD_SECONDS + 2 * u64::from(self.seconds))
    }

    /// About how long one run takes, for the offer.
    pub fn run_seconds(&self) -> u64 {
        u64::from(self.seconds) + 60
    }
}

fn saves(game: &Path) -> PathBuf {
    game.join("saves")
}

/// No link the game left in place of `saves`.
fn plain_saves(game: &Path) -> bool {
    crate::sandbox::plain_way(game, Path::new("saves/x"))
}

/// The player's world folder when it is a real folder, not a link.
pub fn source(game: &Path, folder: &str) -> Option<PathBuf> {
    if !crate::backup::store::valid_world_name(folder)
        || folder.eq_ignore_ascii_case(COPY)
        || !plain_saves(game)
    {
        return None;
    }
    let dir = saves(game).join(folder);
    std::fs::symlink_metadata(&dir)
        .is_ok_and(|m| m.is_dir())
        .then_some(dir)
}

/// The world's size, or `None` when it holds more files or bytes than a search copies
/// (links are never copied).
pub fn size(dir: &Path) -> Option<u64> {
    crate::worlds::safety::files_of(dir)
        .ok()
        .map(|(_, bytes)| bytes)
        .filter(|bytes| *bytes <= MAX_BYTES)
}

/// Copies the world afresh to [`COPY`]: written beside the saves, without
/// `session.lock`, and moved in whole once the last run's copy is gone.
pub fn refresh(game: &Path, world: &World) -> LauncherResult<()> {
    let from = source(game, &world.folder).ok_or_else(|| {
        LauncherError::new(ErrorCode::InvalidInput, "This world no longer exists.")
    })?;
    let (files, bytes) = crate::worlds::safety::files_of(&from)?;
    if bytes > MAX_BYTES {
        return Err(LauncherError::invalid_input(
            "The world is too big to copy for a search.",
        ));
    }
    if !remove(game) {
        return Err(LauncherError::new(
            ErrorCode::StorageUnavailable,
            "Couldn’t remove the old copy of the world made for the search.",
        ));
    }
    if !plain_saves(game) {
        return Err(LauncherError::invalid_input(
            "The saves folder isn’t a normal folder.",
        ));
    }
    let saves = saves(game);
    crate::worlds::safety::ensure_space(&saves, bytes)?;
    let staged = crate::worlds::staged::Staged::copy(&saves);
    let copied = crate::worlds::safety::copy_files(&files, staged.path()).and_then(|()| {
        crate::storage::atomic::rename(staged.path(), &saves.join(COPY))
            .map_err(|e| LauncherError::from_io(&e, "Copying the world for the search"))
    });
    if copied.is_err() {
        let _ = std::fs::remove_dir_all(staged.path());
    }
    copied
}

/// Removes the copy: true when none is left.
pub fn remove(game: &Path) -> bool {
    if !plain_saves(game) {
        return false;
    }
    let copy = saves(game).join(COPY);
    match std::fs::symlink_metadata(&copy) {
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => true,
        Err(_) => false,
        // A link is taken away, never followed.
        Ok(meta) if meta.is_dir() => std::fs::remove_dir_all(&copy).is_ok(),
        Ok(_) => std::fs::remove_file(&copy).is_ok(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn world(game: &Path, name: &str) -> PathBuf {
        let dir = game.join("saves").join(name);
        std::fs::create_dir_all(dir.join("region")).unwrap();
        std::fs::write(dir.join("level.dat"), b"level").unwrap();
        std::fs::write(dir.join("region").join("r.0.0.mca"), b"chunks").unwrap();
        std::fs::write(dir.join("session.lock"), b"x").unwrap();
        dir
    }

    #[test]
    fn a_world_is_taken_only_by_a_plain_name_and_its_time_is_bounded() {
        assert_eq!(World::new("New World", 10).unwrap().seconds, MIN_SECONDS);
        assert_eq!(World::new("New World", 5000).unwrap().seconds, MAX_SECONDS);
        assert_eq!(World::new("New World", 200).unwrap().seconds, 200);
        for bad in [
            "",
            ".",
            "..",
            "a/b",
            "a\\b",
            "C:",
            " x",
            "x\0",
            COPY,
            "Launcher-Culprit-Search",
        ] {
            assert!(World::new(bad, 100).is_none(), "{bad:?}");
        }
        assert!(World::new(&"w".repeat(256), 100).is_none());
        let planted = World {
            folder: "ok".into(),
            seconds: 5,
        };
        assert!(!planted.is_sound());
    }

    #[test]
    fn every_run_gets_a_fresh_copy_and_the_world_itself_is_untouched() {
        let game = tempfile::tempdir().unwrap();
        let original = world(game.path(), "Home");
        let w = World::new("Home", 120).unwrap();
        refresh(game.path(), &w).unwrap();
        let copy = game.path().join("saves").join(COPY);
        assert_eq!(
            std::fs::read(copy.join("region/r.0.0.mca")).unwrap(),
            b"chunks"
        );
        assert!(!copy.join("session.lock").exists());
        // A run changed the copy; the next one starts from the world again.
        std::fs::write(copy.join("level.dat"), b"played").unwrap();
        std::fs::write(copy.join("new.dat"), b"new").unwrap();
        refresh(game.path(), &w).unwrap();
        assert_eq!(std::fs::read(copy.join("level.dat")).unwrap(), b"level");
        assert!(!copy.join("new.dat").exists());
        assert_eq!(std::fs::read(original.join("level.dat")).unwrap(), b"level");
        assert!(original.join("session.lock").exists());
        assert!(remove(game.path()));
        assert!(!copy.exists());
        assert!(original.join("level.dat").exists());
        assert!(remove(game.path()), "nothing left is fine");
    }

    #[test]
    fn a_missing_world_is_not_copied_and_no_link_is_followed() {
        let game = tempfile::tempdir().unwrap();
        let w = World::new("Gone", 120).unwrap();
        assert!(refresh(game.path(), &w).is_err());
        #[cfg(unix)]
        {
            let outside = tempfile::tempdir().unwrap();
            std::fs::write(outside.path().join("secret"), b"s").unwrap();
            // A link inside the world is left out, never followed.
            let dir = world(game.path(), "Linked");
            std::os::unix::fs::symlink(outside.path(), dir.join("escape")).unwrap();
            let linked = World::new("Linked", 120).unwrap();
            refresh(game.path(), &linked).unwrap();
            let copy = game.path().join("saves").join(COPY);
            assert!(copy.join("level.dat").exists());
            assert!(std::fs::symlink_metadata(copy.join("escape")).is_err());
            // A link planted where the copy goes is taken away, not followed.
            assert!(remove(game.path()));
            world(game.path(), "Home");
            std::os::unix::fs::symlink(outside.path(), game.path().join("saves").join(COPY))
                .unwrap();
            refresh(game.path(), &World::new("Home", 120).unwrap()).unwrap();
            assert!(outside.path().join("secret").exists());
            assert!(
                std::fs::symlink_metadata(game.path().join("saves").join(COPY))
                    .unwrap()
                    .is_dir()
            );
            // The world itself as a link is not a world.
            std::os::unix::fs::symlink(outside.path(), game.path().join("saves").join("Fake"))
                .unwrap();
            assert!(source(game.path(), "Fake").is_none());
        }
    }
}
