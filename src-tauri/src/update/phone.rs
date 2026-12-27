//! Launcher updates on a phone (stage 8), through the
//! app's own Kotlin side (`to.fenek.launcher.update.UpdatePlugin`).
//!
//! The check and the download are a computer's ([`super::Updates`]): the channel's
//! manifest `android-aarch64-apk.json` on upd.lapi.sh, and the APK checked against its
//! signature with the update key. A phone cannot put a new version in on its own: the
//! checked APK is kept in the data folder, and «Install» hands it to Android's package
//! installer, which asks the player and checks that it is signed with the same key as the
//! launcher on the phone. The kept APK outlives a restart: the next check that offers its
//! version again takes it instead of downloading it once more. Android never takes an older version over a newer one, so a
//! phone does not go back to the version before ([`super::rollback`] stays a computer's).

#![cfg_attr(not(target_os = "android"), allow(dead_code))]

use std::path::{Path, PathBuf};

/// The updater's target, and the manifest's name with the bundle (`release.rs`).
pub const TARGET: &str = "android-aarch64";
/// Where a checked APK waits, in the data folder (the update notes' folder).
const DIR: &str = "updates";
const PREFIX: &str = "launcher-";
const SUFFIX: &str = ".apk";

/// A version as it may name a file: a digit first, then letters, digits, `.`, `+`, `-`.
fn plain_version(version: &str) -> bool {
    (1..=40).contains(&version.len())
        && version.bytes().next().is_some_and(|b| b.is_ascii_digit())
        && version
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || b".+-".contains(&b))
        && !version.contains("..")
}

/// The checked APK of `version`: `updates/launcher-<version>.apk` in the data folder.
pub fn apk_path(root: &Path, version: &str) -> Option<PathBuf> {
    plain_version(version).then(|| root.join(DIR).join(format!("{PREFIX}{version}{SUFFIX}")))
}

/// Keeps the checked APK of `version`, written whole before it gets its name, and
/// removes any other one.
pub fn keep(root: &Path, version: &str, bytes: &[u8]) -> std::io::Result<PathBuf> {
    let path = apk_path(root, version)
        .ok_or_else(|| std::io::Error::new(std::io::ErrorKind::InvalidInput, "not a version"))?;
    forget(root);
    let dir = root.join(DIR);
    std::fs::create_dir_all(&dir)?;
    let part = path.with_extension("apk.part");
    {
        use std::io::Write as _;
        let mut file = std::fs::File::create(&part)?;
        file.write_all(bytes)?;
        // On disk before the rename, so a power cut never leaves a short APK by the
        // final name (as the desktop's staged package).
        file.sync_all()?;
    }
    std::fs::rename(&part, &path)?;
    Ok(path)
}

/// The version of the checked APK that waits, if one does.
pub fn kept(root: &Path) -> Option<String> {
    let entries = std::fs::read_dir(root.join(DIR)).ok()?;
    entries.flatten().find_map(|entry| {
        let name = entry.file_name();
        let version = name
            .to_str()?
            .strip_prefix(PREFIX)?
            .strip_suffix(SUFFIX)?
            .to_owned();
        (plain_version(&version) && entry.file_type().is_ok_and(|t| t.is_file())).then_some(version)
    })
}

/// At start: removes what a stopped download left and the APK of the version that now
/// runs, which is in. An APK of another version waits for the next check.
pub fn tidy(root: &Path, running: &str) {
    let Ok(entries) = std::fs::read_dir(root.join(DIR)) else {
        return;
    };
    let installed = format!("{PREFIX}{running}{SUFFIX}");
    for entry in entries.flatten() {
        let name = entry.file_name();
        let name = name.to_string_lossy();
        if name.starts_with(PREFIX)
            && (name.ends_with(".apk.part") || *name == installed)
            && entry.file_type().is_ok_and(|t| t.is_file())
        {
            let _ = std::fs::remove_file(entry.path());
        }
    }
}

/// Removes the APKs kept before: when the channel offers no version or another one, and
/// before another is kept.
pub fn forget(root: &Path) {
    let Ok(entries) = std::fs::read_dir(root.join(DIR)) else {
        return;
    };
    for entry in entries.flatten() {
        let name = entry.file_name();
        let name = name.to_string_lossy();
        if name.starts_with(PREFIX)
            && (name.ends_with(SUFFIX) || name.ends_with(".apk.part"))
            && entry.file_type().is_ok_and(|t| t.is_file())
        {
            let _ = std::fs::remove_file(entry.path());
        }
    }
}

#[cfg(target_os = "android")]
mod kotlin {
    use std::path::Path;
    use std::sync::OnceLock;

    use tauri::Wry;
    use tauri::plugin::{Builder, PluginHandle, TauriPlugin};

    use crate::stay::PhoneSide as _;

    static UPDATE: OnceLock<PluginHandle<Wry>> = OnceLock::new();

    /// The Kotlin side. No capability names it, so only the core reaches it.
    pub fn plugin() -> TauriPlugin<Wry> {
        Builder::<Wry>::new("phone-update")
            .setup(|_app, api| {
                let handle =
                    api.register_android_plugin("to.fenek.launcher.update", "UpdatePlugin")?;
                let _ = UPDATE.set(handle);
                Ok(())
            })
            .build()
    }

    /// What became of a press of «Install».
    #[derive(Debug, PartialEq, Eq)]
    pub enum Install {
        /// Android's installer has the APK and asks the player.
        Asked,
        /// The launcher may not install apps yet. With `ask`, Android's page for that is
        /// open; the install goes on when the player comes back with it allowed.
        NeedsPermission,
    }

    /// Hands the checked APK at `apk` to Android's package installer; `ask` opens
    /// Android's page for allowing installs when the launcher may not install yet. Blocks
    /// for the Kotlin side's answer: not on the main thread.
    pub fn install(apk: &Path, ask: bool) -> Result<Install, String> {
        #[derive(serde::Deserialize)]
        struct Answer {
            /// False when Android's page for allowing installs was opened instead.
            installing: bool,
        }
        let update = UPDATE.get().ok_or("the phone's installer is not there")?;
        let path = apk.to_str().ok_or("the APK's path is not text")?;
        let answer = update
            .ask::<Answer>("install", serde_json::json!({ "path": path, "ask": ask }))
            .map_err(|e| e.to_string())?;
        Ok(if answer.installing {
            Install::Asked
        } else {
            Install::NeedsPermission
        })
    }

    /// How Android's installer ended an update it refused since the last ask, once:
    /// `storage`, `blocked`, `conflict` or `install`; None while there is none.
    pub fn refused() -> Option<String> {
        #[derive(serde::Deserialize)]
        struct Answer {
            reason: Option<String>,
        }
        let update = UPDATE.get()?;
        update
            .ask::<Answer>("refused", serde_json::json!({}))
            .ok()
            .and_then(|answer| answer.reason)
    }

    /// The phone's connection is metered (mobile data, a hotspot): an update then
    /// downloads only on a press. False when Android does not answer.
    pub fn metered() -> bool {
        #[derive(serde::Deserialize)]
        struct Answer {
            metered: bool,
        }
        UPDATE.get().is_some_and(|update| {
            update
                .ask::<Answer>("metered", serde_json::json!({}))
                .is_ok_and(|answer| answer.metered)
        })
    }

    /// An app store put the launcher on this phone and brings its updates. Asked
    /// once Android's side is there; false when Android does not answer, so the launcher
    /// keeps updating itself.
    pub fn from_store() -> bool {
        #[derive(serde::Deserialize)]
        struct Answer {
            store: bool,
        }
        static STORE: OnceLock<bool> = OnceLock::new();
        if let Some(store) = STORE.get() {
            return *store;
        }
        let Some(update) = UPDATE.get() else {
            return false;
        };
        let store = update
            .ask::<Answer>("source", serde_json::json!({}))
            .is_ok_and(|answer| answer.store);
        *STORE.get_or_init(|| store)
    }
}

#[cfg(target_os = "android")]
pub use kotlin::{Install, from_store, install, metered, plugin, refused};

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn an_apk_is_named_by_a_plain_version_only() {
        let root = Path::new("/data/app");
        assert_eq!(
            apk_path(root, "1.4.0").as_deref(),
            Some(Path::new("/data/app/updates/launcher-1.4.0.apk"))
        );
        assert!(apk_path(root, "1.4.0-beta.2+7").is_some());
        for junk in [
            "",
            "v1.4.0",
            "../1",
            "1/../../x",
            "1..2",
            "1.4.0\0",
            "1 4",
            "1\\x",
            &"1".repeat(41),
        ] {
            assert!(apk_path(root, junk).is_none(), "{junk:?}");
        }
    }

    #[test]
    fn a_kept_apk_outlives_a_restart_until_its_version_runs() {
        let root = tempfile::tempdir().unwrap();
        assert_eq!(kept(root.path()), None);
        let apk = keep(root.path(), "1.5.0", b"two").unwrap();
        let part = root.path().join("updates/launcher-1.6.0.apk.part");
        std::fs::write(&part, b"half").unwrap();
        // A start of the old version: the APK still waits, the half download goes.
        tidy(root.path(), "1.4.0");
        assert!(apk.exists());
        assert!(!part.exists());
        assert_eq!(kept(root.path()).as_deref(), Some("1.5.0"));
        // The first start of the new version: it is in.
        tidy(root.path(), "1.5.0");
        assert!(!apk.exists());
        assert_eq!(kept(root.path()), None);
        // Nothing but a plain version's APK counts.
        std::fs::write(root.path().join("updates/launcher-..apk"), b"x").unwrap();
        std::fs::write(root.path().join("updates/notes-1.5.0.json"), b"{}").unwrap();
        assert_eq!(kept(root.path()), None);
    }

    #[test]
    fn a_kept_apk_replaces_the_one_before_and_goes_when_forgotten() {
        let root = tempfile::tempdir().unwrap();
        let first = keep(root.path(), "1.4.0", b"one").unwrap();
        let second = keep(root.path(), "1.5.0", b"two").unwrap();
        assert!(!first.exists());
        assert_eq!(std::fs::read(&second).unwrap(), b"two");
        // The update notes beside them stay.
        let notes = root.path().join("updates/notes-1.5.0.json");
        std::fs::write(&notes, b"{}").unwrap();
        forget(root.path());
        assert!(!second.exists());
        assert!(notes.exists());
        assert!(keep(root.path(), "../x", b"no").is_err());
    }
}
