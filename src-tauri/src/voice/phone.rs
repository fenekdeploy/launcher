//! The microphone and call audio mode on a phone, through the
//! app's own Kotlin side (`to.fenek.launcher.voice.VoicePlugin`).
//!
//! Android lets an app record only once the player allows it. A call or the microphone
//! check asks right before it opens the microphone ([`super::device::open`]); Android
//! shows its question, or answers at once when the player already allowed or refused it
//! for good. Refused, the call says so (`microphone_denied`) and nothing is recorded.
//! Once allowed, the plugin switches Android into voice-communication mode (routing to
//! speakerphone unless a headset is connected) and attaches hardware acoustic echo
//! cancellation to the input audio session.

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

/// Enters Android voice-communication mode and routes playback to speakerphone
/// when no wired, USB, or Bluetooth headset is connected.
pub fn start_call_audio() {
    if let Some(voice) = VOICE.get() {
        let _ =
            voice.run_mobile_plugin::<serde_json::Value>("startCallAudio", serde_json::json!({}));
    }
}

/// Attaches Android's hardware `AcousticEchoCanceler` to the given input audio session ID.
pub fn attach_echo_canceler(session_id: i32) {
    if session_id <= 0 {
        return;
    }
    if let Some(voice) = VOICE.get() {
        let _ = voice.run_mobile_plugin::<serde_json::Value>(
            "attachEchoCanceler",
            serde_json::json!({ "sessionId": session_id }),
        );
    }
}

/// Releases the hardware echo canceller and restores Android's normal audio mode.
pub fn stop_call_audio() {
    if let Some(voice) = VOICE.get() {
        let _ =
            voice.run_mobile_plugin::<serde_json::Value>("stopCallAudio", serde_json::json!({}));
    }
}
