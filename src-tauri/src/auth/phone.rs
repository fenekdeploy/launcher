//! The launcher account on a phone (stage 6), through the app's own Kotlin side
//! (`to.fenek.launcher.account.AccountPlugin`).
//!
//! - [`pages`]: the account's pages on our server in a screen of the app's own
//!   (`AccountActivity`), where a computer opens a window of its own
//!   ([`crate::launcher_account`]).
//! - [`PhoneStore`]: each secret sealed with a key that stays in the Android Keystore. It
//!   stands where a computer's system vault ([`super::vault::KeyringStore`]) stands, so a
//!   sign-in outlives the app's process.

use std::sync::OnceLock;

use serde::Deserialize;
use tauri::Wry;
use tauri::plugin::{Builder, PluginHandle, TauriPlugin};

use super::vault::SecretStore;
use crate::error::{ErrorCode, LauncherError, LauncherResult};
use crate::secrets::SecretString;

static ACCOUNT: OnceLock<PluginHandle<Wry>> = OnceLock::new();

/// The Kotlin side. No capability names it, so only the core reaches it.
pub fn plugin() -> TauriPlugin<Wry> {
    Builder::<Wry>::new("account")
        .setup(|_app, api| {
            let handle =
                api.register_android_plugin("to.fenek.launcher.account", "AccountPlugin")?;
            let _ = ACCOUNT.set(handle);
            Ok(())
        })
        .build()
}

fn unavailable() -> LauncherError {
    LauncherError::new(
        ErrorCode::SecretStoreUnavailable,
        "The system password store isn’t available, so you’ll only stay signed in until the end of this session.",
    )
}

fn plugin_handle() -> LauncherResult<&'static PluginHandle<Wry>> {
    ACCOUNT.get().ok_or_else(unavailable)
}

/// How the account's pages ended.
#[derive(Debug, Default, Deserialize)]
pub struct PagesEnd {
    /// `/app/done?code=…&state=…`: the pages finished. The caller checks it again.
    pub done: Option<String>,
    /// The account was deleted on the server's page.
    #[serde(default)]
    pub deleted: bool,
    /// Seamless browser handoff requested (`google` or `passkey`).
    pub handoff: Option<String>,
}

/// Opens `url` (on `origin`, our server) in the account screen and waits until it
/// closes: blocks, so it runs off the async threads. `ground` is the launcher's ground
/// colour for the first frame. `None` when the screen could not be opened.
pub fn pages(url: &str, origin: &str, ground: Option<[u8; 3]>) -> Option<PagesEnd> {
    let ground = ground.map_or(0, |[r, g, b]| {
        // An opaque ARGB colour, as Android takes it.
        i32::from_be_bytes([0xff, r, g, b])
    });
    ACCOUNT
        .get()?
        .run_mobile_plugin::<PagesEnd>(
            "pages",
            serde_json::json!({ "url": url, "origin": origin, "ground": ground }),
        )
        .ok()
}

#[derive(Debug, Default, Deserialize)]
struct HandoffEnd {
    done: Option<String>,
}

/// Opens `url` in the system browser and waits for the App Link return to `/app/done`.
pub fn handoff_browser(url: &str, origin: &str) -> Option<String> {
    ACCOUNT
        .get()?
        .run_mobile_plugin::<HandoffEnd>(
            "handoffBrowser",
            serde_json::json!({ "url": url, "origin": origin }),
        )
        .ok()
        .and_then(|end| end.done)
}

#[derive(Deserialize)]
struct Kept {
    value: Option<String>,
}

/// The Android Keystore, through the app's Kotlin side.
pub struct PhoneStore;

impl SecretStore for PhoneStore {
    fn put(&self, key: &str, secret: &SecretString) -> LauncherResult<()> {
        plugin_handle()?
            .run_mobile_plugin::<serde_json::Value>(
                "put",
                serde_json::json!({ "key": key, "value": secret.expose() }),
            )
            .map(drop)
            .map_err(|_| unavailable())
    }

    fn get(&self, key: &str) -> LauncherResult<Option<SecretString>> {
        let kept = plugin_handle()?
            .run_mobile_plugin::<Kept>("get", serde_json::json!({ "key": key }))
            .map_err(|_| unavailable())?;
        Ok(kept.value.map(SecretString::new))
    }

    fn delete(&self, key: &str) -> LauncherResult<()> {
        plugin_handle()?
            .run_mobile_plugin::<serde_json::Value>("delete", serde_json::json!({ "key": key }))
            .map(drop)
            .map_err(|_| {
                LauncherError::new(
                    ErrorCode::SecretStoreDeleteFailed,
                    "We couldn’t remove your saved sign-in from the system password store. Try signing out again.",
                )
            })
    }

    fn persistent(&self) -> bool {
        true
    }
}
