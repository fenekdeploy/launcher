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
use tauri::{AppHandle, Manager, Runtime, Wry};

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
///
/// A screen that comes back to a kept process is a new activity with no page in it: the
/// window library made the launcher's page for the old one and forgot it with it, so
/// the new screen showed only its dark green ground. The core makes the
/// main window again on it, as the tray does on a computer.
fn follow_screen(app: AppHandle<Wry>, stay: PluginHandle<Wry>) {
    let channel = tauri::ipc::Channel::<serde_json::Value>::new(move |body| {
        if let tauri::ipc::InvokeResponseBody::Json(text) = body
            && let Ok(told) = serde_json::from_str::<Told>(&text)
        {
            let was = SCREEN.swap(told.here, Ordering::SeqCst);
            if comes_back(was, told.here) {
                app.state::<crate::lifecycle::LifecycleController>()
                    .show_main_window(&app);
                // Off this callback: the Kotlin side answers on the thread this runs on.
                let _ = std::thread::Builder::new()
                    .name("stay-secrets".to_owned())
                    .spawn(crate::auth::phone::write_waiting);
                let _ = std::thread::Builder::new()
                    .name("phone-chip".to_owned())
                    .spawn(crate::phone_mesa::remember_phone);
            }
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

/// Whether the screen came back after it had gone: a turn of the phone keeps its screen
/// (no "gone" is told) and needs nothing.
fn comes_back(was: bool, here: bool) -> bool {
    here && !was
}

/// The Kotlin side. No capability names it, so only the core reaches it.
pub fn plugin() -> TauriPlugin<Wry> {
    Builder::<Wry>::new("stay")
        .setup(|app, api| {
            let handle = api.register_android_plugin("to.fenek.launcher.stay", "StayPlugin")?;
            follow_screen(app.clone(), handle.clone());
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
    front().is_some_and(|answer| answer.front)
}

/// Whether Android lets the app open another screen now: the launcher's own is still to be
/// seen. [`in_front`] says so for 0.7 s after it is gone.
pub fn visible() -> bool {
    front().is_some_and(|answer| answer.visible)
}

#[derive(serde::Deserialize)]
struct Front {
    front: bool,
    visible: bool,
}

fn front() -> Option<Front> {
    STAY.get()?.ask("front", serde_json::json!({})).ok()
}

/// Whether the service could hold the microphone's foreground type for a call and does
/// not (Android refuses it to an app out of sight). False when the Kotlin side does not
/// answer.
pub fn microphone_missing() -> bool {
    #[derive(serde::Deserialize)]
    struct Missing {
        missing: bool,
    }
    STAY.get()
        .and_then(|stay| {
            stay.ask::<Missing>("microphone", serde_json::json!({}))
                .ok()
        })
        .is_some_and(|answer| answer.missing)
}
