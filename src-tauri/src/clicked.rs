//! A click on one of the launcher's system notifications brings the launcher
//! to the front on what it told about: a chat, the friend requests or a
//! world that opened. The notification carries its target in its `open`
//! extra; the interface takes it with `notification_clicked`, so a window
//! made anew by the click finds it too.
//!
//! Windows reports a click only while the toast is on screen, not once it
//! moved to the Action Center.

use std::sync::{Mutex, PoisonError};

use serde::{Deserialize, Serialize};
use tauri::{AppHandle, Emitter, Manager, Runtime};

use crate::lifecycle::{LifecycleController, MAIN_WINDOW};

/// Tells the main window that a click left a target to take.
pub const EVENT: &str = "notification://clicked";
/// The notification extra that holds the target.
pub const KEY: &str = "open";

/// What a clicked notification opens.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", tag = "kind", content = "id")]
pub enum Target {
    /// A chat, by its room.
    Chat(String),
    /// The friend requests.
    Requests,
    /// The list of friends, after one came by the invite link.
    Friends,
    /// The chats (the tray's «Chats»).
    Chats,
    /// A room of worlds with friends.
    World(String),
    /// A catalog project the player sent from the website: `<section>/<slug>`.
    Project(String),
    /// The feed, where a pack a friend updated shows.
    Feed,
    /// The "Minecraft" tab of the friends.
    Minecraft,
    /// The "My reviews" tab, after a developer replied to a review.
    Reviews,
    /// The window after the last crash, asked for in the console.
    Crash,
    /// The same, on the mod the game needs.
    CrashInstall,
}

impl Target {
    /// The IDs the services make: short, letters, digits and hyphens only.
    fn valid(&self) -> bool {
        let id = match self {
            Self::Project(id) => return Self::project(id).is_some(),
            Self::Chat(id) | Self::World(id) => id,
            Self::Requests
            | Self::Friends
            | Self::Chats
            | Self::Feed
            | Self::Minecraft
            | Self::Reviews
            | Self::Crash
            | Self::CrashInstall => return true,
        };
        (1..=64).contains(&id.len()) && id.bytes().all(|b| b.is_ascii_alphanumeric() || b == b'-')
    }

    /// The target as a notification extra.
    pub fn extra(&self) -> serde_json::Value {
        serde_json::to_value(self).unwrap_or(serde_json::Value::Null)
    }

    /// The project a `Project` target names.
    fn project(id: &str) -> Option<crate::site_link::SiteLink> {
        let (section, slug) = id.split_once('/')?;
        crate::site_link::of_section(section, slug)
    }

    /// The target a notification's extra names, when it is one of ours.
    pub fn from_extra(value: &serde_json::Value) -> Option<Self> {
        serde_json::from_value::<Self>(value.clone())
            .ok()
            .filter(Self::valid)
    }
}

/// The target of the last click, until the interface takes it.
#[derive(Debug, Default)]
pub struct Clicked(Mutex<Option<Target>>);

impl Clicked {
    pub fn put(&self, target: Target) {
        *self.0.lock().unwrap_or_else(PoisonError::into_inner) = Some(target);
    }

    pub fn take(&self) -> Option<Target> {
        self.0.lock().unwrap_or_else(PoisonError::into_inner).take()
    }
}

/// Brings the main window to the front on `target`.
pub fn open<R: Runtime>(app: &AppHandle<R>, target: Target) {
    if let Some(clicked) = app.try_state::<Clicked>() {
        clicked.put(target);
    }
    app.state::<LifecycleController>().show_main_window(app);
    let _ = app.emit_to(MAIN_WINDOW, EVENT, ());
}

/// Listens for clicks on the launcher's notifications from now on.
pub fn listen<R: Runtime>(app: &AppHandle<R>) {
    use tauri_plugin_notification::NotificationExt as _;
    app.manage(Clicked::default());
    let handle = app.clone();
    let _ = app.notification().on_action(move |performed| {
        if performed.action_id() != "tap" {
            return;
        }
        let target = performed
            .notification()
            .and_then(|n| n.extra().get(KEY))
            .and_then(Target::from_extra);
        // A project opens as a link from the website does (it shows the window).
        if let Some(Target::Project(id)) = &target {
            crate::site_link::arrive(&handle, Target::project(id));
            return;
        }
        match target {
            Some(target) => open(&handle, target),
            None => handle
                .state::<LifecycleController>()
                .show_main_window(&handle),
        }
    });
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn a_target_goes_through_the_extra_and_back() {
        for target in [
            Target::Chat("0b6f2c1e-5d4a-4f3b-9c2d-1e0f9a8b7c6d".into()),
            Target::Requests,
            Target::Friends,
            Target::Chats,
            Target::World("7f1d3b8e-2c4a-4f7e-9b1a-0c2d3e4f5a6b".into()),
            Target::Project("world/sky_block-2".into()),
            Target::Feed,
            Target::Minecraft,
            Target::Reviews,
            Target::Crash,
            Target::CrashInstall,
        ] {
            assert_eq!(Target::from_extra(&target.extra()), Some(target));
        }
        assert_eq!(Target::Reviews.extra(), json!({ "kind": "reviews" }));
        assert_eq!(
            Target::CrashInstall.extra(),
            json!({ "kind": "crashInstall" })
        );
        assert_eq!(Target::Requests.extra(), json!({ "kind": "requests" }));
        assert_eq!(
            Target::Chat("a-1".into()).extra(),
            json!({ "kind": "chat", "id": "a-1" })
        );
    }

    #[test]
    fn junk_in_the_extra_opens_nothing() {
        for junk in [
            json!(null),
            json!("chat"),
            json!({ "kind": "chat" }),
            json!({ "kind": "chat", "id": "" }),
            json!({ "kind": "chat", "id": "../../etc" }),
            json!({ "kind": "chat", "id": "<script>" }),
            json!({ "kind": "world", "id": "x".repeat(65) }),
            json!({ "kind": "world", "id": 5 }),
            json!({ "kind": "settings", "id": "a" }),
            json!({ "kind": "project", "id": "map/sky" }),
            json!({ "kind": "project", "id": "mod" }),
            json!({ "kind": "project", "id": "mod/Sodium" }),
            json!({ "kind": "project", "id": "mod/a/b" }),
            json!({ "kind": "project", "id": "mod/../x" }),
        ] {
            assert_eq!(Target::from_extra(&junk), None, "{junk}");
        }
    }

    #[test]
    fn a_click_is_taken_once() {
        let clicked = Clicked::default();
        assert_eq!(clicked.take(), None);
        clicked.put(Target::Requests);
        clicked.put(Target::Chat("a".into()));
        assert_eq!(clicked.take(), Some(Target::Chat("a".into())));
        assert_eq!(clicked.take(), None);
    }
}
