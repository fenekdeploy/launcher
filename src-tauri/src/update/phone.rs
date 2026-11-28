//! Launcher updates on a phone (stage 8), through the
//! app's own Kotlin side (`to.fenek.launcher.update.UpdatePlugin`).
//!
//! The check and the download are a computer's ([`super::Updates`]): the channel's
//! manifest `android-aarch64-apk.json` on upd.lapi.sh, and the APK checked against its
//! signature with the update key. A phone cannot put a new version in on its own: the
//! checked APK is kept in the data folder, and «Install» hands it to Android's package
//! installer, which asks the player and checks that it is signed with the same key as the
//! launcher on the phone. Android never takes an older version over a newer one, so a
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
    std::fs::write(&part, bytes)?;
    std::fs::rename(&part, &path)?;
    Ok(path)
}

/// Removes the APKs kept before: at every start (the one that started is in, or the
/// download is made again), and before another is kept.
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
        /// The launcher may not install apps yet: Android's page for that is open, and
        /// the next press goes on.
        NeedsPermission,
    }

    /// Hands the checked APK at `apk` to Android's package installer. Blocks for the
    /// Kotlin side's answer: not on the main thread.
    pub fn install(apk: &Path) -> Result<Install, String> {
        #[derive(serde::Deserialize)]
        struct Answer {
            /// False when Android's page for allowing installs was opened instead.
            installing: bool,
        }
        let update = UPDATE.get().ok_or("the phone's installer is not there")?;
        let path = apk.to_str().ok_or("the APK's path is not text")?;
        let answer = update
            .run_mobile_plugin::<Answer>("install", serde_json::json!({ "path": path }))
            .map_err(|e| e.to_string())?;
        Ok(if answer.installing {
            Install::Asked
        } else {
            Install::NeedsPermission
        })
    }
}

#[cfg(target_os = "android")]
pub use kotlin::{Install, install, plugin};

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
    fn a_kept_apk_replaces_the_one_before_and_goes_at_the_next_start() {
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
