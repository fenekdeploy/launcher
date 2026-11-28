//! The microphone on a phone, through the app's own Kotlin side
//! (`to.fenek.launcher.voice.VoicePlugin`).
//!
//! Android lets an app record only once the player allows it. A call or the microphone
//! check asks right before it opens the microphone ([`super::device::open`]); Android
//! shows its question, or answers at once when the player already allowed or refused it
//! for good. Refused, the call says so (`microphone_denied`) and nothing is recorded.

use std::sync::OnceLock;

use tauri::Wry;
use tauri::plugin::{Builder, PluginHandle, TauriPlugin};

static VOICE: OnceLock<PluginHandle<Wry>> = OnceLock::new();

/// The Kotlin side. No capability names it, so only the core reaches it.
pub fn plugin() -> TauriPlugin<Wry> {
    Builder::<Wry>::new("voice")
        .setup(|_app, api| {
            let handle = api.register_android_plugin("to.fenek.launcher.voice", "VoicePlugin")?;
            let _ = VOICE.set(handle);
            Ok(())
        })
        .build()
}

/// Whether the player lets the launcher use the microphone, asking when Android has not
/// been told yet. Blocks until the player answers; false when the Kotlin side does not.
pub fn microphone_allowed() -> bool {
    #[derive(serde::Deserialize)]
    struct Answer {
        allowed: bool,
    }
    VOICE
        .get()
        .and_then(|voice| {
            voice
                .run_mobile_plugin::<Answer>("microphone", serde_json::json!({}))
                .ok()
        })
        .is_some_and(|answer| answer.allowed)
}
