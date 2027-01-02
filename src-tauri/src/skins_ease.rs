//! A crash of our own skins mod is ours to deal with, not the player's. After one the
//! launcher eases the mod for that installation's next game by itself: first without the cape,
//! the glow and the cosmetics where drawing them ended the game, else without the mod. The
//! player's own switch "Launcher skins" stays as it is, and the easing ends by itself once the
//! installation would get another version of the mod or its other mods change.

use std::path::Path;

use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};

use crate::launch::crash::SkinsFault;

/// The run's file with the version of the skins mod the game started with.
pub const VERSION_FILE: &str = "skins-mod.txt";
/// `-Dfenekskins.looks.off=all`: skins stay, nothing else is drawn on a player.
pub const LOOKS_OFF: &str = "-Dfenekskins.looks.off=all";
const MAX_VERSION: u64 = 64;

/// What the next games go without.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum Step {
    /// The cape, the glow and the cosmetics.
    Looks,
    /// The whole mod; what the parental control needs of it stays, without skins.
    All,
}

/// Kept on the installation while its games go without a part of the mod.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Record {
    pub step: Step,
    /// The mod version that crashed.
    pub version: String,
    /// The installation's other mods at the time, as [`mods_mark`] has them.
    pub mods: String,
}

impl Record {
    /// Whether the easing still stands for a game that would get this version of the mod
    /// beside these mods.
    pub fn holds(&self, version: &str, mods: &str) -> bool {
        self.version == version && self.mods == mods
    }
}

/// What comes after a crash of the mod: a second one, or one that drawing did not cause,
/// takes the mod out.
pub fn next(fault: SkinsFault, now: Option<Step>) -> Step {
    match (fault, now) {
        (SkinsFault::Looks, None) => Step::Looks,
        _ => Step::All,
    }
}

/// The mods that are on beside ours, by name and size.
pub fn mods_mark(mods: &Path) -> String {
    let mut hash = Sha256::new();
    for name in crate::launch::crash::fix::jars_in(mods) {
        if crate::skins_mod::is_ours(&name) {
            continue;
        }
        let size = std::fs::symlink_metadata(mods.join(&name)).map_or(0, |m| m.len());
        hash.update(name.as_bytes());
        hash.update([0]);
        hash.update(size.to_le_bytes());
    }
    hex::encode(hash.finalize())
}

/// The version a run's game started with; none when it went without the mod.
pub fn version_of_run(logs_dir: &Path) -> Option<String> {
    use std::io::Read;
    let file = std::fs::File::open(logs_dir.join(VERSION_FILE)).ok()?;
    let mut text = String::new();
    file.take(MAX_VERSION).read_to_string(&mut text).ok()?;
    semver::Version::parse(&text).ok().map(|_| text)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn drawing_goes_first_and_then_the_mod() {
        assert_eq!(next(SkinsFault::Looks, None), Step::Looks);
        assert_eq!(next(SkinsFault::Looks, Some(Step::Looks)), Step::All);
        assert_eq!(next(SkinsFault::Mod, None), Step::All);
        assert_eq!(next(SkinsFault::Mod, Some(Step::Looks)), Step::All);
    }

    #[test]
    fn it_ends_with_another_version_or_other_mods() {
        let game = tempfile::tempdir().unwrap();
        let mods = game.path().join("mods");
        std::fs::create_dir(&mods).unwrap();
        std::fs::write(mods.join("other.jar"), b"one").unwrap();
        std::fs::write(mods.join("fenekskins-fabric-1.21.1-1.0.84.jar"), b"ours").unwrap();
        let mark = mods_mark(&mods);
        let record = Record {
            step: Step::Looks,
            version: "1.0.84".to_owned(),
            mods: mark.clone(),
        };
        assert!(record.holds("1.0.84", &mark));
        assert!(!record.holds("1.0.85", &mark));
        // Our own jar goes and comes with the easing itself: no change of the mods.
        std::fs::remove_file(mods.join("fenekskins-fabric-1.21.1-1.0.84.jar")).unwrap();
        assert!(record.holds("1.0.84", &mods_mark(&mods)));
        std::fs::write(mods.join("other.jar"), b"newer").unwrap();
        assert!(!record.holds("1.0.84", &mods_mark(&mods)));
    }

    #[test]
    fn a_runs_version_is_read_only_as_a_version() {
        let logs = tempfile::tempdir().unwrap();
        assert_eq!(version_of_run(logs.path()), None);
        std::fs::write(logs.path().join(VERSION_FILE), "1.0.84").unwrap();
        assert_eq!(version_of_run(logs.path()).as_deref(), Some("1.0.84"));
        std::fs::write(logs.path().join(VERSION_FILE), "junk\n").unwrap();
        assert_eq!(version_of_run(logs.path()), None);
    }
}
