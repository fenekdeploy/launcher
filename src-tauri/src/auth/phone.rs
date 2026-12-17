//! The launcher account on a phone (stage 6), through the app's own Kotlin side
//! (`to.fenek.launcher.account.AccountPlugin`).
//!
//! - [`pages`]: the account's pages on our server in a screen of the app's own
//!   (`AccountActivity`), where a computer opens a window of its own
//!   ([`crate::launcher_account`]).
//! - [`PhoneStore`]: each secret sealed with a key that stays in the Android Keystore. It
//!   stands where a computer's system vault ([`super::vault::KeyringStore`]) stands, so a
//!   sign-in outlives the app's process.

use crate::stay::PhoneSide as _;
use std::collections::HashMap;
use std::sync::{Mutex, OnceLock};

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
        .ask::<PagesEnd>(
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
        .ask::<HandoffEnd>(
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

/// Secrets the Kotlin side could not take yet: the launcher had no screen (its process
/// kept for a game after the player swiped it away) or the Keystore failed for a moment.
/// A refreshed sign-in must not be lost for that, nor make the core take the phone for
/// one without a vault (which forgets every saved account): it waits here, is read from
/// here, and is written at the next call or when the screen comes back. The secret it
/// replaces stays sealed on the disk until then, so a process that ends first keeps the
/// sign-in from before the refresh.
static WAITING: Mutex<Option<HashMap<String, SecretString>>> = Mutex::new(None);

fn waiting() -> std::sync::MutexGuard<'static, Option<HashMap<String, SecretString>>> {
    WAITING
        .lock()
        .unwrap_or_else(std::sync::PoisonError::into_inner)
}

fn seal(key: &str, secret: &SecretString) -> bool {
    plugin_handle().is_ok_and(|handle| {
        handle
            .ask::<serde_json::Value>(
                "put",
                serde_json::json!({ "key": key, "value": secret.expose() }),
            )
            .is_ok()
    })
}

/// Writes what waits, once the Kotlin side can take it again.
pub fn write_waiting() {
    let mut waiting = waiting();
    if let Some(map) = waiting.as_mut() {
        map.retain(|key, secret| !seal(key, secret));
    }
}

/// The Android Keystore, through the app's Kotlin side.
pub struct PhoneStore;

impl SecretStore for PhoneStore {
    fn put(&self, key: &str, secret: &SecretString) -> LauncherResult<()> {
        let mut waiting = waiting();
        if seal(key, secret) {
            // The Kotlin side takes secrets again: what waited goes with this one.
            if let Some(map) = waiting.as_mut() {
                map.remove(key);
                map.retain(|other, secret| !seal(other, secret));
            }
        } else {
            waiting
                .get_or_insert_with(HashMap::new)
                .insert(key.to_owned(), SecretString::new(secret.expose()));
        }
        Ok(())
    }

    fn get(&self, key: &str) -> LauncherResult<Option<SecretString>> {
        if let Some(secret) = waiting().as_ref().and_then(|map| map.get(key)) {
            return Ok(Some(SecretString::new(secret.expose())));
        }
        let kept = plugin_handle()?
            .ask::<Kept>("get", serde_json::json!({ "key": key }))
            .map_err(|_| unavailable())?;
        // The Kotlin side answers again: what waited is written now.
        write_waiting();
        Ok(kept.value.map(SecretString::new))
    }

    fn delete(&self, key: &str) -> LauncherResult<()> {
        if let Some(map) = waiting().as_mut() {
            map.remove(key);
        }
        plugin_handle()?
            .ask::<serde_json::Value>("delete", serde_json::json!({ "key": key }))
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
