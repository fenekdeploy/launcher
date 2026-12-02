//! The launcher kept on a phone while it is out of sight (stage 6), through the
//! app's own Kotlin side (`to.fenek.launcher.stay.StayPlugin`).
//!
//! A computer keeps the launcher in its tray ([`crate::tray`]). Android ends the process of
//! an app that shows nothing, so a phone keeps it with a foreground service and the
//! notification Android shows for it. [`crate::tray`] decides when, and the words, in the
//! launcher's language.

use std::sync::OnceLock;

use tauri::Wry;
use tauri::plugin::{Builder, PluginHandle, TauriPlugin};

static STAY: OnceLock<PluginHandle<Wry>> = OnceLock::new();

/// The Kotlin side. No capability names it, so only the core reaches it.
pub fn plugin() -> TauriPlugin<Wry> {
    Builder::<Wry>::new("stay")
        .setup(|_app, api| {
            let handle = api.register_android_plugin("to.fenek.launcher.stay", "StayPlugin")?;
            let _ = STAY.set(handle);
            Ok(())
        })
        .build()
}

/// Shows `line` in the service's notification (in the channel named `channel`), or ends
/// the service with `None`. With `microphone`, asks Android to include the microphone
/// foreground service type while a voice call is active. False when Android refused: no
/// screen of the app's was in front to start it from. Blocks for the Kotlin side's answer.
pub fn tell(line: Option<&str>, channel: &str, microphone: bool) -> bool {
    STAY.get().is_some_and(|stay| {
        stay.run_mobile_plugin::<serde_json::Value>(
            "stay",
            serde_json::json!({ "line": line, "channel": channel, "microphone": microphone }),
        )
        .is_ok()
    })
}

/// Whether one of the app's own screens is in front (Android's process lifecycle, as
/// `StayPlugin` follows it). False when the Kotlin side does not answer.
pub fn in_front() -> bool {
    #[derive(serde::Deserialize)]
    struct Front {
        front: bool,
    }
    STAY.get()
        .and_then(|stay| {
            stay.run_mobile_plugin::<Front>("front", serde_json::json!({}))
                .ok()
        })
        .is_some_and(|answer| answer.front)
}
