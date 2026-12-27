//! Remind me: a system notification 10 minutes before an event of
//! the feed starts, while the launcher runs. The events the player asked for
//! are kept on this computer, in `feed-reminders.json`, by the feed's own
//! title and start: the interface names only the event's id.

use std::time::Duration;

use serde::{Deserialize, Serialize};
use serde_json::Value;
use tauri::{AppHandle, Manager, Runtime};

use super::model::{self, Event};
use super::{FeedProblem, FeedResult, FeedService, read_small};
use crate::state::AppState;
use crate::storage::atomic;
use crate::storage::paths::DataRoot;

/// Events reminded of at once, at most.
pub const MAX: usize = 20;
/// How long before an event starts its notification comes.
pub const BEFORE_MINUTES: i64 = 10;
/// How often the reminders are looked at.
pub const EVERY: Duration = Duration::from_secs(30);
const MAX_FILE: u64 = 32 * 1024;
const MAX_TITLE: usize = 300;

/// An event the player asked to be reminded of.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Reminder {
    pub id: String,
    pub title: String,
    /// `YYYY-MM-DDTHH:MM:SSZ`.
    pub starts: String,
}

fn starts_at(reminder: &Reminder) -> Option<chrono::DateTime<chrono::Utc>> {
    chrono::DateTime::parse_from_rfc3339(&reminder.starts)
        .ok()
        .map(|t| t.with_timezone(&chrono::Utc))
}

/// The reminders kept: each event once, sound ids, titles and times only, at
/// most [`MAX`].
pub fn list(root: &DataRoot) -> Vec<Reminder> {
    let Some(value) = read_small(&root.feed_reminders(), MAX_FILE)
        .and_then(|bytes| serde_json::from_slice::<Value>(&bytes).ok())
    else {
        return Vec::new();
    };
    let mut out: Vec<Reminder> = Vec::new();
    for item in value
        .get("events")
        .and_then(Value::as_array)
        .into_iter()
        .flatten()
        .take(MAX)
    {
        let Ok(reminder) = serde_json::from_value::<Reminder>(item.clone()) else {
            continue;
        };
        let title = model::clean_text(&reminder.title, MAX_TITLE);
        if !model::editorial_id(&reminder.id)
            || starts_at(&reminder).is_none()
            || title.is_none()
            || out.iter().any(|r| r.id == reminder.id)
        {
            continue;
        }
        out.push(Reminder {
            title: title.unwrap_or_default(),
            ..reminder
        });
    }
    out
}

fn write(root: &DataRoot, reminders: &[Reminder]) -> FeedResult<()> {
    let bytes = serde_json::to_vec(&serde_json::json!({ "events": reminders }))
        .map_err(|_| FeedProblem::Server)?;
    atomic::write(&root.feed_reminders(), &bytes).map_err(|_| FeedProblem::Unavailable)
}

/// Turns the reminder of `event` on or off; the ids reminded of after.
pub fn set(root: &DataRoot, event: &Event, on: bool) -> FeedResult<Vec<String>> {
    let mut reminders = list(root);
    reminders.retain(|r| r.id != event.id);
    if on {
        if reminders.len() >= MAX {
            return Err(FeedProblem::BadInput);
        }
        reminders.push(Reminder {
            id: event.id.clone(),
            title: event.title.clone(),
            starts: event.starts.clone(),
        });
    }
    write(root, &reminders)?;
    Ok(reminders.into_iter().map(|r| r.id).collect())
}

/// Splits the reminders at `now`: those to tell now (their event starts
/// within 10 minutes), and those still to wait. An event already started is
/// dropped untold.
pub fn due(
    reminders: Vec<Reminder>,
    now: chrono::DateTime<chrono::Utc>,
) -> (Vec<Reminder>, Vec<Reminder>) {
    let mut tell = Vec::new();
    let mut wait = Vec::new();
    for reminder in reminders {
        let Some(starts) = starts_at(&reminder) else {
            continue;
        };
        if now >= starts {
            continue;
        }
        if starts - chrono::Duration::minutes(BEFORE_MINUTES) <= now {
            tell.push(reminder);
        } else {
            wait.push(reminder);
        }
    }
    (tell, wait)
}

/// "Starts in N min" in the launcher's language (the notification is made
/// here, without the interface).
pub fn starts_in(language: &str, minutes: i64) -> String {
    let minutes = minutes.to_string();
    crate::i18n::fmt(
        language,
        "feed.startsIn",
        &[("minutes", crate::i18n::Arg::Text(&minutes))],
    )
}

/// Looks at the reminders every [`EVERY`] for as long as the launcher runs.
pub async fn watch<R: Runtime>(app: AppHandle<R>) {
    loop {
        tokio::time::sleep(EVERY).await;
        look(&app);
    }
}

/// Takes the reminders to tell now out of the file, with those that started: told or
/// started, they go, so none is told twice.
fn take_due(root: &DataRoot, now: chrono::DateTime<chrono::Utc>) -> Vec<Reminder> {
    let kept = list(root);
    let count = kept.len();
    let (tell, wait) = due(kept, now);
    if wait.len() != count {
        let _ = write(root, &wait);
    }
    tell
}

fn look<R: Runtime>(app: &AppHandle<R>) {
    let state = app.state::<AppState>();
    let settings = state.settings();
    if !settings.feed.enabled {
        return;
    }
    let Some(root) = state.data_root() else {
        return;
    };
    let now = chrono::Utc::now();
    let tell = take_due(&root, now);
    use tauri_plugin_notification::NotificationExt as _;
    if !crate::lifecycle::can_notify() {
        return;
    }
    for reminder in tell {
        let minutes = starts_at(&reminder)
            .map_or(BEFORE_MINUTES, |starts| (starts - now).num_minutes() + 1)
            .clamp(1, BEFORE_MINUTES);
        let _ = app
            .notification()
            .builder()
            .title(crate::friends::notification_text(&reminder.title, 80))
            .body(starts_in(settings.language.as_str(), minutes))
            .show();
    }
}

impl FeedService {
    /// An event of the feed as the service sent it, from the feeds in memory
    /// or the copy on disk.
    pub fn event(&self, root: &DataRoot, lang: model::Lang, id: &str) -> Option<Event> {
        let found = crate::sync::lock(&self.fresh)
            .values()
            .flat_map(|(_, feed)| feed.events.iter())
            .find(|e| e.id == id)
            .cloned();
        found.or_else(|| {
            super::cached_feed(root, lang)?
                .events
                .into_iter()
                .find(|e| e.id == id)
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn at(s: &str) -> chrono::DateTime<chrono::Utc> {
        s.parse().unwrap()
    }

    fn reminder(id: &str, starts: &str) -> Reminder {
        Reminder {
            id: id.into(),
            title: "Minecraft Live".into(),
            starts: starts.into(),
        }
    }

    #[test]
    fn told_ten_minutes_before_and_never_after_the_start() {
        let list = vec![
            reminder("later", "2026-11-01T13:00:00Z"),
            reminder("soon", "2026-11-01T12:09:00Z"),
            reminder("now", "2026-11-01T12:00:00Z"),
            reminder("gone", "2026-11-01T11:00:00Z"),
        ];
        let (tell, wait) = due(list, at("2026-11-01T12:00:00Z"));
        assert_eq!(
            tell.iter().map(|r| r.id.as_str()).collect::<Vec<_>>(),
            ["soon"]
        );
        assert_eq!(
            wait.iter().map(|r| r.id.as_str()).collect::<Vec<_>>(),
            ["later"]
        );
    }

    #[test]
    fn a_told_reminder_leaves_the_file() {
        let dir = tempfile::tempdir().unwrap();
        let root = DataRoot::new(dir.path().to_path_buf()).unwrap();
        let both = [
            reminder("later", "2026-11-01T13:00:00Z"),
            reminder("soon", "2026-11-01T12:09:00Z"),
        ];
        write(&root, &both).unwrap();
        let now = at("2026-11-01T12:00:00Z");
        assert_eq!(take_due(&root, now)[0].id, "soon");
        assert!(take_due(&root, now).is_empty());
        assert_eq!(list(&root)[0].id, "later");
    }

    #[test]
    fn the_file_is_read_with_care() {
        let dir = tempfile::tempdir().unwrap();
        let root = DataRoot::new(dir.path().to_path_buf()).unwrap();
        assert!(list(&root).is_empty());
        let mut events = vec![
            serde_json::json!({"id": "live-2027", "title": "Live\u{202E}", "starts": "2027-03-20T17:00:00Z"}),
            serde_json::json!({"id": "live-2027", "title": "Again", "starts": "2027-03-20T17:00:00Z"}),
            serde_json::json!({"id": "../x", "title": "T", "starts": "2027-03-20T17:00:00Z"}),
            serde_json::json!({"id": "bad-time", "title": "T", "starts": "soon"}),
            serde_json::json!({"id": "no-title", "title": " ", "starts": "2027-03-20T17:00:00Z"}),
            serde_json::json!(7),
        ];
        for n in 0..40 {
            events.push(serde_json::json!({"id": format!("e{n}"), "title": "T", "starts": "2027-03-20T17:00:00Z"}));
        }
        std::fs::write(
            root.feed_reminders(),
            serde_json::to_vec(&serde_json::json!({ "events": events })).unwrap(),
        )
        .unwrap();
        let read = list(&root);
        assert!(read.len() <= MAX);
        assert_eq!(read[0].id, "live-2027");
        assert_eq!(read[0].title, "Live");
        assert!(read.iter().all(|r| r.id != "../x" && r.id != "bad-time"));
        std::fs::write(root.feed_reminders(), "not json").unwrap();
        assert!(list(&root).is_empty());
    }

    #[test]
    fn set_turns_on_and_off_and_is_bounded() {
        let dir = tempfile::tempdir().unwrap();
        let root = DataRoot::new(dir.path().to_path_buf()).unwrap();
        let event = |id: &str| Event {
            id: id.into(),
            kind: model::EventKind::Live,
            title: "Minecraft Live".into(),
            starts: "2027-03-20T17:00:00Z".into(),
            ends: "2027-03-20T18:00:00Z".into(),
            url: None,
            text: None,
            image: None,
        };
        assert_eq!(set(&root, &event("a"), true).unwrap(), ["a"]);
        assert_eq!(set(&root, &event("a"), true).unwrap(), ["a"]);
        assert_eq!(set(&root, &event("b"), true).unwrap(), ["a", "b"]);
        assert_eq!(set(&root, &event("a"), false).unwrap(), ["b"]);
        for n in 0..MAX - 1 {
            set(&root, &event(&format!("e{n}")), true).unwrap();
        }
        assert!(set(&root, &event("one-more"), true).is_err());
        assert_eq!(list(&root).len(), MAX);
    }

    #[test]
    fn the_words_follow_the_language() {
        assert_eq!(starts_in("ru", 10), "Начнётся через 10 мин");
        assert_eq!(starts_in("en-US", 3), "Starts in 3 min");
        assert!(starts_in("ar", 5).contains('5'));
    }
}
