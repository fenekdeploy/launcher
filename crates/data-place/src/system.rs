//! The places of this computer: what its own lists say about cloud and network folders.

use std::path::PathBuf;

#[cfg(any(windows, target_os = "macos"))]
use crate::Cloud;
use crate::{FolderName, Places};

/// The most entries read from any one system list: a list longer than this is junk.
const MAX_ENTRIES: usize = 64;

impl Places {
    /// The cloud and network folders this computer lists, plus `folder_names`.
    pub fn of_this_computer(folder_names: Vec<FolderName>) -> Places {
        let mut places = Places {
            folder_names,
            ..Places::default()
        };
        gather(&mut places);
        places.cloud_roots.retain(|(p, _)| p.is_absolute());
        places.cloud_roots.truncate(4 * MAX_ENTRIES);
        places.network_roots.truncate(MAX_ENTRIES);
        places
    }
}

#[cfg(windows)]
fn gather(places: &mut Places) {
    use windows_registry::{CURRENT_USER, LOCAL_MACHINE};

    // The cloud folders Windows' own cloud file API knows, for every client on it:
    // SyncRootManager\<client!user!account>\UserSyncRoots holds one path per user.
    if let Ok(manager) =
        LOCAL_MACHINE.open(r"SOFTWARE\Microsoft\Windows\CurrentVersion\Explorer\SyncRootManager")
        && let Ok(clients) = manager.keys()
    {
        for client in clients.take(MAX_ENTRIES) {
            let cloud = Cloud::from_client(&client);
            let Ok(roots) = manager.open(format!(r"{client}\UserSyncRoots")) else {
                continue;
            };
            let Ok(values) = roots.values() else {
                continue;
            };
            for (_, value) in values.take(MAX_ENTRIES) {
                if let Ok(path) = String::try_from(value)
                    && let Some(path) = bounded(&path)
                {
                    places.cloud_roots.push((path, cloud));
                }
            }
        }
    }
    // OneDrive's own record of its folders, also from before the cloud file API.
    if let Ok(accounts) = CURRENT_USER.open(r"Software\Microsoft\OneDrive\Accounts")
        && let Ok(names) = accounts.keys()
    {
        for name in names.take(MAX_ENTRIES) {
            if let Ok(account) = accounts.open(&name)
                && let Ok(folder) = account.get_string("UserFolder")
                && let Some(path) = bounded(&folder)
            {
                places.cloud_roots.push((path, Cloud::OneDrive));
            }
        }
    }
    for var in ["OneDrive", "OneDriveConsumer", "OneDriveCommercial"] {
        if let Some(path) = std::env::var(var).ok().as_deref().and_then(bounded) {
            places.cloud_roots.push((path, Cloud::OneDrive));
        }
    }
    // Mapped network drives: HKCU\Network\<letter>.
    if let Ok(network) = CURRENT_USER.open("Network")
        && let Ok(letters) = network.keys()
    {
        for letter in letters.take(MAX_ENTRIES) {
            let mut chars = letter.chars();
            if let (Some(c), None) = (chars.next(), chars.next())
                && c.is_ascii_alphabetic()
            {
                places.network_roots.push(PathBuf::from(format!("{c}:\\")));
            }
        }
    }
}

#[cfg(target_os = "macos")]
fn gather(places: &mut Places) {
    let Some(home) = std::env::var_os("HOME").map(PathBuf::from) else {
        return;
    };
    if !home.is_absolute() {
        return;
    }
    let library = home.join("Library");
    // File Provider clouds: ~/Library/CloudStorage/<Client-account>.
    let storage = library.join("CloudStorage");
    if let Ok(entries) = std::fs::read_dir(&storage) {
        for entry in entries.flatten().take(MAX_ENTRIES) {
            let name = entry.file_name().to_string_lossy().into_owned();
            places
                .cloud_roots
                .push((entry.path(), Cloud::from_client(&name)));
        }
    }
    places.cloud_roots.push((storage, Cloud::Other));
    // iCloud Drive, and Desktop and Documents when iCloud keeps them.
    let mobile = library.join("Mobile Documents");
    let drive = mobile.join("com~apple~CloudDocs");
    for folder in ["Desktop", "Documents"] {
        if drive.join(folder).is_dir() {
            places.cloud_roots.push((home.join(folder), Cloud::ICloud));
        }
    }
    places.cloud_roots.push((mobile, Cloud::ICloud));
}

#[cfg(not(any(windows, target_os = "macos")))]
fn gather(_places: &mut Places) {}

/// A listed path when it is sound: absolute, without junk, not too long.
#[cfg_attr(not(windows), allow(dead_code))]
fn bounded(raw: &str) -> Option<PathBuf> {
    let raw = raw.trim_end_matches('\0').trim();
    (!raw.is_empty() && raw.len() <= 1024 && !raw.chars().any(char::is_control))
        .then(|| PathBuf::from(raw))
        .filter(|p| p.is_absolute())
}
