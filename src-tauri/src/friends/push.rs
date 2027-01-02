//! Pushes for a closed launcher on a phone: a friend wrote or called,
//! came by the invite link, or brought a reward.
//!
//! A phone's launcher no longer stays in the background just because the player is
//! signed in ([`crate::tray`]), so once it is closed it does not hear the live
//! connection. While signed in and connected, the core asks the app's Kotlin side
//! (`to.fenek.launcher.push.PushPlugin`) for the phone's Firebase token and gives it to
//! the friends service (`POST /v1/push`), which pushes only one word: `chat`, `call`,
//! `joined` or `reward`.
//! The phone writes the notification itself, in the words given here in the launcher's
//! language, and only when the player keeps chat notifications on. Turning them off
//! takes the token back; signing out drops it on the phone, so the service's next push
//! to it finds it gone.

use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Mutex, OnceLock};

use serde::Deserialize;
use serde_json::json;
use tauri::plugin::{Builder, PluginHandle, TauriPlugin};
use tauri::{AppHandle, Manager as _, Runtime, Wry};

use super::Friends;
use crate::state::AppState;
use crate::stay::PhoneSide as _;

static PUSH: OnceLock<PluginHandle<Wry>> = OnceLock::new();
/// The account and token the friends service keeps for this phone, as far as we know.
static GIVEN: Mutex<Option<(String, String)>> = Mutex::new(None);
/// Whether the phone dropped its token since the last sign-out.
static DROPPED: AtomicBool = AtomicBool::new(false);
/// Whether this process asked Android for notifications already.
static ASKED: AtomicBool = AtomicBool::new(false);

/// The Kotlin side. No capability names it, so only the core reaches it.
pub fn plugin() -> TauriPlugin<Wry> {
    Builder::<Wry>::new("push")
        .setup(|_app, api| {
            let handle = api.register_android_plugin("to.fenek.launcher.push", "PushPlugin")?;
            let _ = PUSH.set(handle);
            Ok(())
        })
        .build()
}

#[derive(Deserialize)]
struct Token {
    token: Option<String>,
}

fn given() -> std::sync::MutexGuard<'static, Option<(String, String)>> {
    GIVEN
        .lock()
        .unwrap_or_else(std::sync::PoisonError::into_inner)
}

/// Brings the friends service's token for this phone in line with the account and the
/// player's choice; called each time the live connection is made.
pub(super) async fn follow<R: Runtime>(friends: &Friends, app: &AppHandle<R>) {
    let Some(handle) = PUSH.get().cloned() else {
        return;
    };
    let Some(me) = friends.me() else {
        return;
    };
    DROPPED.store(false, Ordering::SeqCst);
    let settings = app.state::<AppState>().settings();
    let on = settings.chat_notifications;
    let language = settings.language.clone();
    let words = json!({
        "on": on,
        "chat": crate::i18n::t(language.as_str(), "friends.pushMessage"),
        "call": crate::i18n::t(language.as_str(), "friends.pushCall"),
        "joined": crate::i18n::t(language.as_str(), "friends.pushJoined"),
        "reward": crate::i18n::t(language.as_str(), "friends.pushReward"),
        "channel": crate::i18n::t(language.as_str(), "friends.pushChannel"),
    });
    let token = tokio::task::spawn_blocking(move || {
        let _ = handle.ask::<serde_json::Value>("words", words);
        if !on {
            return None;
        }
        handle
            .ask::<Token>("token", json!({}))
            .ok()
            .and_then(|answer| answer.token)
    })
    .await
    .ok()
    .flatten()
    .filter(|token| {
        (20..=512).contains(&token.len())
            && token
                .bytes()
                .all(|b| b.is_ascii_alphanumeric() || matches!(b, b':' | b'_' | b'-'))
    });
    let known = given().clone();
    if on {
        let Some(token) = token else { return };
        if known.as_ref() == Some(&(me.clone(), token.clone())) {
            return;
        }
        let body = json!({ "token": token });
        if friends
            .call(app, reqwest::Method::POST, "/v1/push", Some(body))
            .await
            .is_ok()
        {
            *given() = Some((me, token));
        }
    } else {
        if let Some((account, token)) = known
            && account == me
        {
            let body = json!({ "token": token });
            if friends
                .call(app, reqwest::Method::DELETE, "/v1/push", Some(body))
                .await
                .is_ok()
            {
                *given() = None;
            }
        }
        // A token given before this start is not known here: the phone drops it, so the
        // service's next push to it finds it gone and forgets it (find-bugs 2026-12-16 M-3).
        forget();
    }
}

/// The player turned chat notifications on or off: the service's token follows now,
/// not at the next connection.
pub fn settings_changed<R: Runtime>(app: &AppHandle<R>) {
    let Some(friends) = app.try_state::<std::sync::Arc<Friends>>() else {
        return;
    };
    let friends = std::sync::Arc::clone(&friends);
    let app = app.clone();
    tauri::async_runtime::spawn(async move {
        if friends.me().is_some() {
            follow(&friends, &app).await;
        }
    });
}

/// Asks the phone to drop its Firebase token, when it has one.
fn forget() {
    let Some(handle) = PUSH.get().cloned() else {
        return;
    };
    tauri::async_runtime::spawn_blocking(move || {
        let _ = handle.ask::<serde_json::Value>("forget", json!({}));
    });
}

/// The player has a friend: the moment Android's own "Allow notifications?" makes sense
/// not the first start. The Kotlin side asks once ever, and only while
/// the launcher's screen is in front.
pub(super) fn ask(chat_notifications: bool) {
    if !chat_notifications || ASKED.swap(true, Ordering::SeqCst) {
        return;
    }
    let Some(handle) = PUSH.get().cloned() else {
        return;
    };
    tauri::async_runtime::spawn_blocking(move || {
        let _ = handle.ask::<serde_json::Value>("ask", json!({}));
    });
}

/// Signed out: the phone drops its token (once), so no push for the old account
/// reaches it.
pub(super) fn drop_token() {
    if DROPPED.swap(true, Ordering::SeqCst) {
        return;
    }
    *given() = None;
    forget();
}
