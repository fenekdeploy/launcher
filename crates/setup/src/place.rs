//! Whether the folder for games, mods and worlds is a poor place for them: a
//! folder a cloud client syncs, or a network drive. The check is the `data-place`
//! crate the launcher uses too; the installer only warns, never refuses, and the
//! launcher offers to move the data later.

use std::path::Path;

use data_place::{Cloud, FolderName, Places, Risk};

/// The folder names that mark a cloud's folder, as the launcher has them built in.
const RISKY_FOLDERS: &str = include_str!("../../../shared/risky-folders.json");

/// The names in `json`; entries that are not sound are left out.
pub fn folder_names(json: &str) -> Vec<FolderName> {
    let Ok(value) = serde_json::from_str::<serde_json::Value>(json) else {
        return Vec::new();
    };
    let Some(list) = value.get("folders").and_then(|f| f.as_array()) else {
        return Vec::new();
    };
    list.iter()
        .take(data_place::MAX_NAMES)
        .filter_map(|entry| {
            let key = entry.get("cloud")?.as_str()?;
            let cloud = Cloud::from_key(key);
            if cloud.key() != key {
                return None;
            }
            let prefix = entry.get("prefix").and_then(serde_json::Value::as_bool);
            FolderName::new(entry.get("name")?.as_str()?, cloud, prefix.unwrap_or(false))
        })
        .collect()
}

/// This computer's cloud and network folders; read once, when the window opens.
#[cfg(windows)]
pub fn of_this_computer() -> Places {
    Places::of_this_computer(folder_names(RISKY_FOLDERS))
}

/// The places without this computer's own lists: the folder names alone.
#[cfg_attr(windows, allow(dead_code))]
pub fn by_names() -> Places {
    Places {
        folder_names: folder_names(RISKY_FOLDERS),
        ..Places::default()
    }
}

/// What the installer warns about for `folder`: a cloud or a network drive. A folder
/// the player cannot write to is the administrator's question (`admin`), not this.
pub fn risk(folder: &str, places: &Places) -> Option<Risk> {
    let path = Path::new(folder);
    let risk = data_place::assess(path, places).or_else(|| {
        // A cloud on Windows' own file API marks its folders, listed or not.
        path.ancestors()
            .find(|a| a.is_dir())
            .filter(|a| data_place::cloud_attributes(a))
            .map(|_| Risk::Cloud(Cloud::Other))
    });
    risk.filter(|r| *r != Risk::ReadOnly)
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A Windows path with this system's separator, so the parts are parts here too.
    fn path(parts: &[&str]) -> String {
        parts.join(std::path::MAIN_SEPARATOR_STR)
    }

    #[test]
    fn the_built_in_names_are_read() {
        let names = folder_names(RISKY_FOLDERS);
        assert!(names.len() >= 5, "{}", names.len());
        let places = by_names();
        let documents = path(&[
            "C:",
            "Users",
            "Alex",
            "OneDrive",
            "Documents",
            "Fenek Launcher",
        ]);
        assert_eq!(
            risk(&documents, &places),
            Some(Risk::Cloud(Cloud::OneDrive))
        );
        let work = path(&["C:", "Users", "Alex", "OneDrive - Contoso", "Games"]);
        assert_eq!(risk(&work, &places), Some(Risk::Cloud(Cloud::OneDrive)));
        let dropbox = path(&["D:", "Dropbox", "Minecraft"]);
        assert_eq!(risk(&dropbox, &places), Some(Risk::Cloud(Cloud::Dropbox)));
        let usual = path(&[
            "C:",
            "Users",
            "Alex",
            "AppData",
            "Local",
            "to.fenek.launcher",
        ]);
        assert_eq!(risk(&usual, &places), None);
    }

    #[test]
    fn junk_names_are_left_out() {
        assert!(folder_names("not json").is_empty());
        assert!(folder_names(r#"{"folders":7}"#).is_empty());
        let some = folder_names(
            r#"{"folders":[{"name":"Dropbox","cloud":"dropbox"},{"name":"x","cloud":"nope"},{"name":"a/b","cloud":"box"},{"cloud":"box"}]}"#,
        );
        assert_eq!(some.len(), 1);
    }

    #[test]
    fn a_network_drive_is_a_risk_too() {
        let places = Places {
            network_roots: vec![std::path::PathBuf::from(r"Z:\")],
            ..by_names()
        };
        // Only on Windows is "Z:\\" an absolute root.
        if cfg!(windows) {
            assert_eq!(risk(r"Z:\Games", &places), Some(Risk::Network));
        }
    }
}
