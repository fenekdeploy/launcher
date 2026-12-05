//! The launcher kept on a phone while it is out of sight (stage 6), through the
//! app's own Kotlin side (`to.fenek.launcher.stay.StayPlugin`).
//!
//! A computer keeps the launcher in its tray ([`crate::tray`]). Android ends the process of
//! an app that shows nothing, so a phone keeps it with a foreground service and the
//! notification Android shows for it. [`crate::tray`] decides when, and the words, in the
//! launcher's language.
//!
//! The kept process can outlive the launcher's screen: Android ends an activity that is
//! out of sight (the player clears the recent apps while the game plays, or the phone
//! wants its memory) and leaves the process to the service. Every call to the Kotlin side
//! goes through that screen, and the window library stops the whole process when there is
//! none ("no available activity"). So the Kotlin side tells when the screen goes and
//! comes back ([`screen_here`]), and every such call asks first ([`PhoneSide::ask`]).

use std::sync::OnceLock;
use std::sync::atomic::{AtomicBool, Ordering};

use serde::Serialize;
use serde::de::DeserializeOwned;
use tauri::plugin::mobile::PluginInvokeError;
use tauri::plugin::{Builder, PluginHandle, TauriPlugin};
use tauri::{Runtime, Wry};

static STAY: OnceLock<PluginHandle<Wry>> = OnceLock::new();

/// The launcher's screen is there: true from the start, when the screen made this
/// process, then as `MainActivity` tells through `StayPlugin` ([`follow_screen`]).
static SCREEN: AtomicBool = AtomicBool::new(true);

/// Whether the launcher has a screen now. Without one nothing of the Kotlin side can be
/// asked, and neither can a plugin of Tauri's own (a notification).
pub fn screen_here() -> bool {
    SCREEN.load(Ordering::SeqCst)
}

/// The app's Kotlin side, asked only while the launcher has a screen.
pub trait PhoneSide {
    /// `run_mobile_plugin`, refused as an unreachable web view while there is no screen
    /// instead of ending the process. Every caller already takes a refusal: Android
    /// may not answer for other reasons too.
    fn ask<T: DeserializeOwned>(
        &self,
        command: &str,
        payload: impl Serialize,
    ) -> Result<T, PluginInvokeError>;
}

impl<R: Runtime> PhoneSide for PluginHandle<R> {
    fn ask<T: DeserializeOwned>(
        &self,
        command: &str,
        payload: impl Serialize,
    ) -> Result<T, PluginInvokeError> {
        if !screen_here() {
            return Err(PluginInvokeError::UnreachableWebview);
        }
        self.run_mobile_plugin(command, payload)
    }
}

/// What `StayPlugin` sends when the screen goes or comes back.
#[derive(serde::Deserialize)]
struct Told {
    here: bool,
}

/// Gives the Kotlin side the channel it tells the screen's coming and going through.
/// The channel's call comes straight from Android's own thread, before the window
/// library forgets the screen. Off the main thread: the answer comes on it.
fn follow_screen(stay: PluginHandle<Wry>) {
    let channel = tauri::ipc::Channel::<serde_json::Value>::new(|body| {
        if let tauri::ipc::InvokeResponseBody::Json(text) = body
            && let Ok(told) = serde_json::from_str::<Told>(&text)
        {
            SCREEN.store(told.here, Ordering::SeqCst);
        }
        Ok(())
    });
    let _ = std::thread::Builder::new()
        .name("stay-screen".to_owned())
        .spawn(move || {
            let _ =
                stay.ask::<serde_json::Value>("screen", serde_json::json!({ "channel": channel }));
        });
}

/// The Kotlin side. No capability names it, so only the core reaches it.
pub fn plugin() -> TauriPlugin<Wry> {
    Builder::<Wry>::new("stay")
        .setup(|_app, api| {
            let handle = api.register_android_plugin("to.fenek.launcher.stay", "StayPlugin")?;
            follow_screen(handle.clone());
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
        stay.ask::<serde_json::Value>(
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
        .and_then(|stay| stay.ask::<Front>("front", serde_json::json!({})).ok())
        .is_some_and(|answer| answer.front)
}
