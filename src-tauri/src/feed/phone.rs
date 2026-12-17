//! The feed's player on a phone, through the app's own Kotlin side
//! (`to.fenek.launcher.player.PlayerPlugin`).
//!
//! A computer plays videos and streams in a window of its own ([`super::player`]). A
//! phone has one window: a second one of the window library took the launcher's own
//! screen, which had no way back and stayed empty after the app was swiped away. So the
//! play page opens in `PlayerActivity`, a screen of the app's own that back closes.

use std::sync::OnceLock;

use tauri::Wry;
use tauri::plugin::{Builder, PluginHandle, TauriPlugin};

use crate::stay::PhoneSide as _;

static PLAYER: OnceLock<PluginHandle<Wry>> = OnceLock::new();

/// The Kotlin side. No capability names it, so only the core reaches it.
pub fn plugin() -> TauriPlugin<Wry> {
    Builder::<Wry>::new("player")
        .setup(|_app, api| {
            let handle = api.register_android_plugin("to.fenek.launcher.player", "PlayerPlugin")?;
            let _ = PLAYER.set(handle);
            Ok(())
        })
        .build()
}

/// Opens the play page `url` (checked by the caller, and again by the Kotlin side) in
/// the player's screen; `back` names its back button. False when Android did not open it.
pub fn play(url: &url::Url, title: &str, back: &str) -> bool {
    PLAYER.get().is_some_and(|player| {
        player
            .ask::<serde_json::Value>(
                "play",
                serde_json::json!({ "url": url.as_str(), "title": title, "back": back }),
            )
            .is_ok()
    })
}
