//! Whether the data folder is a poor place for the launcher's data: in a folder a
//! cloud client syncs, on a network drive, or where the launcher cannot write.
//!
//! The check itself is the `data-place` crate, shared with the installer; this module
//! gives it the folder names (the signed `risky-folders` list, else the built-in copy),
//! remembers "Keep" for a folder, and keeps the record of a move out of a cloud so the
//! old copy can be freed after the launcher started from the new folder.

use std::fs;
use std::path::{Path, PathBuf};

use data_place::{Cloud, FolderName, Places, Risk};
use serde::{Deserialize, Serialize};
use serde_json::Value;

use crate::error::{LauncherError, LauncherResult};
use crate::storage::atomic;

/// In the data folder: the folder whose warning the player chose to keep quiet.
pub const KEPT_FILE: &str = "data-place-kept.json";
/// In the new data folder after a move to a safe folder: where the data was before.
pub const MOVED_FROM_FILE: &str = "data-moved-from.json";

const BUILT_IN: &str = include_str!("../../shared/risky-folders.json");

/// Why the data folder is a poor place, for the interface.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct RiskView {
    /// `cloud`, `network` or `readOnly`.
    pub kind: &'static str,
    pub cloud: Option<&'static str>,
    pub kept: bool,
}

/// The copy a move left in the old folder.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Leftover {
    pub bytes: u64,
    pub cloud: Option<&'static str>,
    /// The move was to make room on a full disk: the old copy is freed at once.
    pub auto: bool,
}

/// The data folder's place.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct PlaceView {
    pub risk: Option<RiskView>,
    pub leftover: Option<Leftover>,
}

impl RiskView {
    pub fn of(risk: Risk, kept: bool) -> RiskView {
        let (kind, cloud) = match risk {
            Risk::Cloud(cloud) => ("cloud", Some(cloud.key())),
            Risk::Network => ("network", None),
            Risk::ReadOnly => ("readOnly", None),
        };
        RiskView { kind, cloud, kept }
    }
}

/// The word anonymous statistics count for a risk.
pub fn stats_word(risk: Risk) -> &'static str {
    match risk {
        Risk::Cloud(Cloud::OneDrive) => "cloud_onedrive",
        Risk::Cloud(Cloud::Dropbox) => "cloud_dropbox",
        Risk::Cloud(Cloud::ICloud) => "cloud_icloud",
        Risk::Cloud(Cloud::GoogleDrive) => "cloud_google",
        Risk::Cloud(Cloud::YandexDisk) => "cloud_yandex",
        Risk::Cloud(Cloud::Box) => "cloud_box",
        Risk::Cloud(Cloud::Other) => "cloud_other",
        Risk::Network => "network",
        Risk::ReadOnly => "read_only",
    }
}

/// The folder names in use: the signed list when it holds and passes, else the
/// built-in one.
pub fn folder_names() -> Vec<FolderName> {
    crate::signed_data::current(crate::signed_data::RISKY_FOLDERS)
        .and_then(|data| names_in(&data))
        .or_else(|| names_in(&serde_json::from_str(BUILT_IN).ok()?))
        .unwrap_or_default()
}

/// The list's names, or `None` when anything in it is junk: an unknown field, an entry
/// that is not `{name, cloud, prefix?}`, an unsound name, an unknown cloud, too many.
pub(crate) fn names_in(data: &Value) -> Option<Vec<FolderName>> {
    let object = data.as_object()?;
    if object.keys().any(|k| k != "about" && k != "folders")
        || object.get("about").is_some_and(|a| !a.is_string())
    {
        return None;
    }
    let list = object.get("folders")?.as_array()?;
    if list.len() > data_place::MAX_NAMES {
        return None;
    }
    let mut out = Vec::with_capacity(list.len());
    for entry in list {
        let entry = entry.as_object()?;
        if entry
            .keys()
            .any(|k| !matches!(k.as_str(), "name" | "cloud" | "prefix"))
        {
            return None;
        }
        let cloud_key = entry.get("cloud")?.as_str()?;
        let cloud = Cloud::from_key(cloud_key);
        if cloud.key() != cloud_key {
            return None;
        }
        let prefix = match entry.get("prefix") {
            None => false,
            Some(v) => v.as_bool()?,
        };
        out.push(FolderName::new(
            entry.get("name")?.as_str()?,
            cloud,
            prefix,
        )?);
    }
    Some(out)
}

/// Why `folder` is a poor place for the data, by this computer's places, the write
/// probe and Windows' placeholder marks. `check_write` is false for a folder that is
/// only being chosen (it may not exist yet; the move itself finds out).
pub fn risk_of(folder: &Path, check_write: bool) -> Option<Risk> {
    if check_write && !data_place::writable(folder) {
        return Some(Risk::ReadOnly);
    }
    let places = Places::of_this_computer(folder_names());
    data_place::assess(folder, &places).or_else(|| {
        (data_place::cloud_attributes(folder)
            || data_place::cloud_attributes(&folder.join("settings.json")))
        .then_some(Risk::Cloud(Cloud::Other))
    })
}

#[derive(Serialize, Deserialize)]
struct Record {
    path: PathBuf,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    cloud: Option<String>,
    /// A move to another disk for room: the old copy goes without asking.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    auto: bool,
}

fn read_record(file: &Path) -> Option<Record> {
    let bytes = fs::read(file).ok()?;
    if bytes.len() > 8 * 1024 {
        return None;
    }
    serde_json::from_slice::<Record>(&bytes)
        .ok()
        .filter(|r| r.path.is_absolute())
}

fn write_record(file: &Path, record: &Record) -> LauncherResult<()> {
    let bytes = serde_json::to_vec_pretty(record)
        .map_err(|_| LauncherError::internal("Couldn’t save the data folder’s record."))?;
    atomic::write(file, &bytes).map_err(|e| LauncherError::from_io(&e, "Saving the data folder"))
}

/// Whether the player chose "Keep" for `root`.
pub fn kept(root: &Path) -> bool {
    read_record(&root.join(KEPT_FILE)).is_some_and(|r| r.path == root)
}

/// "Keep": quiets the home screen's warning for this folder (a moved folder warns again).
pub fn keep(root: &Path) -> LauncherResult<()> {
    write_record(
        &root.join(KEPT_FILE),
        &Record {
            path: root.to_path_buf(),
            cloud: None,
            auto: false,
        },
    )
}

/// Records, in the new folder, the folder a move to safety (or, `auto`, to another disk
/// for room) left.
pub fn record_moved_from(
    new_root: &Path,
    old: &Path,
    cloud: Option<Cloud>,
    auto: bool,
) -> LauncherResult<()> {
    write_record(
        &new_root.join(MOVED_FROM_FILE),
        &Record {
            path: old.to_path_buf(),
            cloud: cloud.map(|c| c.key().to_owned()),
            auto,
        },
    )
}

/// What a move leaves in the launcher's own folder that a "Free" deletes: the
/// data the move copied. The folder itself stays, with the pointer to the new place, the
/// installer's choices, the logs and the window's cache.
const OWN_DATA: &[&str] = &[
    "instances",
    "shared",
    "runtimes",
    "worlds",
    "jobs",
    "metadata",
    "cache",
    "downloads",
    "backups",
    "updates",
    "reports",
    "shots",
    "reviews",
    "stats",
    "world-rules",
    "settings.json",
    "settings.json.bak",
    "accounts.json",
    "compatibility.json",
    "traffic.json",
    "download-speed.json",
    "feed-channels.json",
    "feed-watched.json",
    "feed-reminders.json",
    "parental.json",
    "parental-today.json",
    "phone-vulkan.json",
    "play-history.json",
];

/// The old copy a move left: the folder, or in the launcher's own folder only its data.
struct Old {
    path: PathBuf,
    cloud: Option<Cloud>,
    auto: bool,
    own: bool,
}

impl Old {
    /// The entries that go: the whole folder, or the own folder's data that is there.
    /// Links are never followed or removed.
    fn parts(&self) -> Vec<PathBuf> {
        if !self.own {
            return vec![self.path.clone()];
        }
        OWN_DATA
            .iter()
            .map(|name| self.path.join(name))
            .filter(|p| fs::symlink_metadata(p).is_ok_and(|m| !m.file_type().is_symlink()))
            .collect()
    }

    fn bytes(&self) -> u64 {
        self.parts().iter().fold(0u64, |total, part| {
            let size = match fs::symlink_metadata(part) {
                Ok(m) if m.is_file() => m.len(),
                _ => tree_size(part),
            };
            total.saturating_add(size)
        })
    }
}

/// The old folder a move left, when it is still there and still safe to free: launcher
/// data, apart from the folder in use. In the launcher's own folder only the data goes.
fn leftover_folder(root: &Path) -> Option<Old> {
    let record = read_record(&root.join(MOVED_FROM_FILE))?;
    let old = record.path;
    let old_real = fs::canonicalize(&old).ok()?;
    let root_real = fs::canonicalize(root).unwrap_or_else(|_| root.to_path_buf());
    let apart = !old_real.starts_with(&root_real) && !root_real.starts_with(&old_real);
    let cloud = record
        .cloud
        .as_deref()
        .map(Cloud::from_key)
        .filter(|c| record.cloud.as_deref() == Some(c.key()));
    // The launcher's own folder also holds the pointer to the new one and the window's
    // cache: it is never freed whole.
    let own = old_real.join(crate::location::POINTER_FILE).exists();
    (apart && old_real.parent().is_some() && crate::location::holds_launcher_data(&old_real))
        .then_some(Old {
            path: old_real,
            cloud,
            auto: record.auto,
            own,
        })
}

/// The bytes of the files under `path`; links are not followed.
pub fn tree_size(path: &Path) -> u64 {
    let mut total = 0u64;
    let mut stack = vec![path.to_path_buf()];
    while let Some(dir) = stack.pop() {
        let Ok(entries) = fs::read_dir(&dir) else {
            continue;
        };
        for entry in entries.flatten() {
            let Ok(kind) = entry.file_type() else {
                continue;
            };
            if kind.is_dir() {
                stack.push(entry.path());
            } else if kind.is_file() {
                total = total.saturating_add(entry.metadata().map(|m| m.len()).unwrap_or(0));
            }
        }
    }
    total
}

/// The old copy a move left, for "Free N GB".
pub fn leftover(root: &Path) -> Option<Leftover> {
    let old = leftover_folder(root)?;
    Some(Leftover {
        bytes: old.bytes(),
        cloud: old.cloud.map(Cloud::key),
        auto: old.auto,
    })
}

/// "Free": deletes the old copy and forgets it, answering the bytes freed; `forget`
/// ("Not now") only forgets it. Nothing is lost: the move copied all of it.
pub fn free(root: &Path, forget: bool) -> LauncherResult<u64> {
    let record = root.join(MOVED_FROM_FILE);
    let freed = match leftover_folder(root) {
        Some(old) if !forget => {
            let bytes = old.bytes();
            for part in old.parts() {
                let gone = if part.is_dir() {
                    fs::remove_dir_all(&part)
                } else {
                    fs::remove_file(&part)
                };
                gone.map_err(|e| LauncherError::from_io(&e, "Deleting the old data folder"))?;
            }
            bytes
        }
        _ => 0,
    };
    match fs::remove_file(&record) {
        Err(e) if e.kind() != std::io::ErrorKind::NotFound => {
            Err(LauncherError::from_io(&e, "Saving the data folder"))
        }
        _ => Ok(freed),
    }
}

/// The data folder's place now.
pub fn view(root: &Path) -> PlaceView {
    PlaceView {
        risk: risk_of(root, true).map(|risk| RiskView::of(risk, kept(root))),
        leftover: leftover(root),
    }
}

#[cfg(test)]
mod tests;
