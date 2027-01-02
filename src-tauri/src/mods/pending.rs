//! Resumable pending setup for an installation (`instances/<id>/pending-setup.json`).
//!
//! Kept beside `instance.json` rather than inside it so older launcher versions
//! opening the same data folder ignore it without touching `schema_version`.
//! Written before queueing an `Install` operation in [`crate::install::service::InstallService`]
//! and deleted once the modpack (or mood / import) step succeeds; if cancelled or
//! interrupted mid-way, the next `Install` resumes from already-verified files.

use std::fs;
use std::path::PathBuf;

use serde::{Deserialize, Serialize};

use crate::error::{LauncherError, LauncherResult};
use crate::storage::document;
use crate::storage::paths::{DataRoot, InstanceId};

const FILE: &str = "pending-setup.json";

/// Pending modpack (or mood / import / room pack) work executed inside `InstallService`
/// before Minecraft, the mod loader and Java are installed.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum PendingSetup {
    Pack {
        version: String,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        share: Option<String>,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        off: Option<Vec<String>>,
        #[serde(default, skip_serializing_if = "std::ops::Not::not")]
        update: bool,
        #[serde(default, skip_serializing_if = "std::ops::Not::not")]
        without_copy: bool,
        #[serde(default, skip_serializing_if = "std::ops::Not::not")]
        launch_after: bool,
        /// What the player picked for their own mods in the update window
        /// none: what the window would pick at first.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        yours: Option<Vec<super::changes::YoursPick>>,
    },
    Mood {
        mood: String,
        game: String,
        blocks: Vec<String>,
    },
    Import,
    /// A guest's room pack (W12), checked again by its SHA-256 when it runs.
    RoomPack {
        version: String,
        sha256: String,
        title: String,
    },
    /// A Studio mod's filming world: the mod, one of its places and what the
    /// world is called.
    Filming {
        slug: String,
        place: String,
        world_name: String,
    },
}

pub fn path(root: &DataRoot, id: InstanceId) -> PathBuf {
    root.instance_dir(id).join(FILE)
}

/// Reads the pending setup if present and valid; missing or unreadable returns `None`.
pub fn load(root: &DataRoot, id: InstanceId) -> Option<PendingSetup> {
    let bytes = fs::read(path(root, id)).ok()?;
    serde_json::from_slice(&bytes).ok()
}

/// Atomically writes `setup` to `instances/<id>/pending-setup.json`.
pub fn save(root: &DataRoot, id: InstanceId, setup: &PendingSetup) -> LauncherResult<()> {
    document::save(&path(root, id), setup, None)
        .map_err(|e| LauncherError::from_io(&e, "Saving the pending setup"))
}

/// Removes `pending-setup.json`, ignoring `NotFound`.
pub fn clear(root: &DataRoot, id: InstanceId) {
    let _ = fs::remove_file(path(root, id));
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn roundtrip_and_clear_pending_setup() {
        let dir = tempfile::tempdir().unwrap();
        let root = DataRoot::new(dir.path().to_path_buf()).unwrap();
        let id = InstanceId::generate();
        assert_eq!(load(&root, id), None);

        let pack = PendingSetup::Pack {
            version: "01900000-0000-7000-8000-000000000001".into(),
            share: Some("ABCD-1234".into()),
            off: Some(vec!["mods/opt.jar".into()]),
            update: true,
            without_copy: false,
            launch_after: true,
            yours: Some(vec![crate::mods::changes::YoursPick {
                path: "mods/map.jar".into(),
                pick: "off".into(),
                to: None,
            }]),
        };
        save(&root, id, &pack).unwrap();
        assert_eq!(load(&root, id), Some(pack));

        let mood = PendingSetup::Mood {
            mood: "adventure".into(),
            game: "1.21.1".into(),
            blocks: vec!["dungeons".into(), "bosses".into()],
        };
        save(&root, id, &mood).unwrap();
        assert_eq!(load(&root, id), Some(mood));

        save(&root, id, &PendingSetup::Import).unwrap();
        assert_eq!(load(&root, id), Some(PendingSetup::Import));

        let room = PendingSetup::RoomPack {
            version: "01900000-0000-7000-8000-000000000002".into(),
            sha256: "ab".repeat(32),
            title: "Our world".into(),
        };
        save(&root, id, &room).unwrap();
        assert_eq!(load(&root, id), Some(room));

        let filming = PendingSetup::Filming {
            slug: "fenek-grapple".into(),
            place: "badlands-1".into(),
            world_name: "Badlands".into(),
        };
        save(&root, id, &filming).unwrap();
        assert_eq!(load(&root, id), Some(filming));

        clear(&root, id);
        assert_eq!(load(&root, id), None);
        // Clearing twice is a no-op.
        clear(&root, id);
    }
}
