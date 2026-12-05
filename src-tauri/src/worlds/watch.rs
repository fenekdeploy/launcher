//! "Tell me when the world opens": a member asks to be told when a room's
//! world opens. While any room is watched, the launcher reads the account's
//! rooms every [`EVERY`] and shows a system notification for each watched
//! world that opened since the last look. The first look only learns what is
//! open; a room the account left is no longer watched. A lost answer keeps
//! what was learned (only signing out forgets it), and a room watched from
//! nothing watched is told at the next look, so no opening slips between.

use std::collections::HashMap;
use std::sync::Arc;
use std::time::Duration;

use tauri::{AppHandle, Manager, Runtime};

use super::app::Worlds;
use super::service::Room;
use crate::error::{LauncherError, LauncherResult};
use crate::state::AppState;

/// Rooms watched at most: more than an account is in.
pub const MAX_WATCHED: usize = 50;
/// How often the rooms are read while one is watched: often enough that a
/// short session is seen open.
const EVERY: Duration = Duration::from_secs(30);
/// Notifications shown at once at most.
const MAX_TOLD: usize = 3;

/// Whether each watched room was open at the last look.
#[derive(Debug, Default)]
pub struct Seen {
    open: Option<HashMap<String, bool>>,
}

impl Seen {
    /// The watched rooms that opened since the last look; none at the first.
    pub fn newly_open<'a>(&mut self, rooms: &'a [Room], watched: &[String]) -> Vec<&'a Room> {
        let now: HashMap<String, bool> = rooms
            .iter()
            .filter(|r| watched.contains(&r.id))
            .map(|r| (r.id.clone(), r.hosting))
            .collect();
        let found = match &self.open {
            None => Vec::new(),
            Some(before) => rooms
                .iter()
                .filter(|r| r.hosting && watched.contains(&r.id))
                .filter(|r| before.get(&r.id) != Some(&true))
                .collect(),
        };
        self.open = Some(now);
        found
    }

    pub fn forget(&mut self) {
        self.open = None;
    }

    /// Nothing is watched. A room watched from now on was closed when its
    /// switch went on (the switch shows on a closed world), so the next look
    /// tells its opening instead of only learning it.
    pub fn none_watched(&mut self) {
        self.open = Some(HashMap::new());
    }
}

/// A room's ID as the service makes them: a lowercase hyphenated UUID.
fn room_id(text: &str) -> LauncherResult<&str> {
    let canonical = uuid::Uuid::parse_str(text)
        .ok()
        .is_some_and(|u| u.hyphenated().to_string() == text);
    if canonical {
        Ok(text)
    } else {
        Err(LauncherError::invalid_input("The room ID isn’t valid."))
    }
}

/// The watched rooms with `room` on or off, within [`MAX_WATCHED`].
pub fn with_watch(watched: &[String], room: &str, on: bool) -> LauncherResult<Vec<String>> {
    let room = room_id(room)?;
    let mut next: Vec<String> = watched.iter().filter(|r| *r != room).cloned().collect();
    if on {
        if next.len() >= MAX_WATCHED {
            return Err(LauncherError::invalid_input(
                "Too many worlds are already being watched.",
            ));
        }
        next.push(room.to_owned());
    }
    Ok(next)
}

/// "The world is open" in the launcher's language (the notification is made
/// here, without the interface).
pub fn open_words(language: &str) -> &'static str {
    crate::i18n::t(language, "worlds.open")
}

/// Backoff ceiling after consecutive network/server errors while watching rooms.
const MAX_BACKOFF: Duration = Duration::from_secs(300);

fn backoff_for(failures: u32) -> Duration {
    if failures == 0 {
        return EVERY;
    }
    let shift = failures.min(4);
    Duration::from_secs((EVERY.as_secs().saturating_mul(1u64 << shift)).min(MAX_BACKOFF.as_secs()))
}

enum LookOutcome {
    Ok,
    Error,
}

/// Looks at the watched rooms every [`EVERY`] for as long as the launcher runs,
/// backing off up to [`MAX_BACKOFF`] on consecutive errors.
pub async fn watch<R: Runtime>(app: AppHandle<R>, worlds: Arc<Worlds>) {
    let mut seen = Seen::default();
    let mut failures: u32 = 0;
    loop {
        match look(&app, &worlds, &mut seen).await {
            LookOutcome::Ok => failures = 0,
            LookOutcome::Error => failures = failures.saturating_add(1),
        }
        tokio::time::sleep(backoff_for(failures)).await;
    }
}

async fn look<R: Runtime>(app: &AppHandle<R>, worlds: &Worlds, seen: &mut Seen) -> LookOutcome {
    let state = app.state::<AppState>();
    let settings = state.settings();
    if settings.worlds_watch.is_empty() {
        seen.none_watched();
        return LookOutcome::Ok;
    }
    if state.accounts_file().launcher_account.is_none() {
        seen.forget();
        return LookOutcome::Ok;
    }
    if state.network() == crate::state::dto::NetworkStatus::Offline || state.quiet() {
        return LookOutcome::Ok;
    }
    // Signed out: the next answer is a first look. Offline or a lost answer:
    // what was learned stays, so an opening meanwhile is told at the next one.
    let rooms = match worlds.client.rooms().await {
        Ok(rooms) => rooms,
        Err(super::service::Problem::SignedOut) => {
            seen.forget();
            return LookOutcome::Ok;
        }
        Err(_) => return LookOutcome::Error,
    };
    // A room left or deleted is no longer watched.
    let kept: Vec<String> = settings
        .worlds_watch
        .iter()
        .filter(|id| rooms.iter().any(|r| &r.id == *id))
        .cloned()
        .collect();
    if kept.len() != settings.worlds_watch.len() {
        let _ = state.edit_settings(|s| s.worlds_watch.retain(|id| kept.contains(id)));
    }
    let opened = seen.newly_open(&rooms, &kept);
    if opened.is_empty() || !crate::lifecycle::can_notify() {
        return LookOutcome::Ok;
    }
    use tauri_plugin_notification::NotificationExt as _;
    let words = open_words(settings.language.as_str());
    for room in opened.into_iter().take(MAX_TOLD) {
        let _ = app
            .notification()
            .builder()
            .title(format!(
                "{words}: {}",
                crate::friends::notification_text(&room.name, 64)
            ))
            .body(crate::friends::notification_text(&room.owner_nick, 32))
            .extra(
                crate::clicked::KEY,
                crate::clicked::Target::World(room.id.clone()).extra(),
            )
            .show();
    }
    LookOutcome::Ok
}

#[cfg(test)]
mod tests {
    use super::*;

    const A: &str = "0b6f2c1e-5d4a-4f3b-9c2d-1e0f9a8b7c6d";
    const B: &str = "7f1d3b8e-2c4a-4f7e-9b1a-0c2d3e4f5a6b";

    fn room(id: &str, hosting: bool) -> Room {
        serde_json::from_value(serde_json::json!({
            "id": id,
            "name": "Island",
            "minecraft": "1.21.1",
            "revision": 1,
            "owner": B,
            "ownerNick": "Kira",
            "role": "member",
            "members": 2,
            "hosting": hosting,
            "online": 0,
            "maxPlayers": 8,
            "created": 1,
            "updated": 1
        }))
        .unwrap()
    }

    fn ids(rooms: Vec<&Room>) -> Vec<&str> {
        rooms.iter().map(|r| r.id.as_str()).collect()
    }

    #[test]
    fn a_watched_world_is_told_when_it_opens_and_not_at_the_first_look() {
        let watched = vec![A.to_owned()];
        let mut seen = Seen::default();
        // Open already at the first look: nothing is told.
        assert!(seen.newly_open(&[room(A, true)], &watched).is_empty());
        assert!(seen.newly_open(&[room(A, true)], &watched).is_empty());
        assert!(seen.newly_open(&[room(A, false)], &watched).is_empty());
        let rooms = [room(A, true), room(B, true)];
        assert_eq!(
            ids(seen.newly_open(&rooms, &watched)),
            [A],
            "B is not watched"
        );
        assert!(seen.newly_open(&rooms, &watched).is_empty(), "told once");
        // Forgotten (signed out), the next look is a first one again.
        seen.forget();
        assert!(seen.newly_open(&[room(A, false)], &watched).is_empty());
        assert_eq!(ids(seen.newly_open(&[room(A, true)], &watched)), [A]);
    }

    #[test]
    fn a_room_watched_from_nothing_watched_is_told_at_the_next_look() {
        let mut seen = Seen::default();
        seen.none_watched();
        // Switched on while closed, opened before the first look with it.
        assert_eq!(ids(seen.newly_open(&[room(A, true)], &[A.to_owned()])), [A]);
        assert!(
            seen.newly_open(&[room(A, true)], &[A.to_owned()])
                .is_empty()
        );
    }

    #[test]
    fn the_watch_list_takes_room_ids_only_and_stays_bounded() {
        let one = with_watch(&[], A, true).unwrap();
        assert_eq!(one, [A]);
        assert_eq!(with_watch(&one, A, true).unwrap(), [A], "no duplicates");
        assert!(with_watch(&one, A, false).unwrap().is_empty());
        for bad in [
            "",
            "x",
            "../etc",
            &A.to_uppercase(),
            &A.replace('-', ""),
            "0b6f2c1e",
        ] {
            assert!(with_watch(&one, bad, true).is_err(), "{bad}");
        }
        let full: Vec<String> = (0..MAX_WATCHED)
            .map(|i| format!("00000000-0000-4000-8000-{i:012}"))
            .collect();
        assert!(with_watch(&full, A, true).is_err());
        assert_eq!(
            with_watch(&full, &full[0], true).unwrap().len(),
            MAX_WATCHED
        );
        assert_eq!(with_watch(&full, A, false).unwrap().len(), MAX_WATCHED);
    }

    #[test]
    fn the_words_follow_the_language() {
        assert_eq!(open_words("ru-RU"), "Мир открыт");
        assert_eq!(open_words("ar"), "العالم مفتوح");
        assert_eq!(open_words("zz"), "The world is open");
        assert_eq!(open_words(""), "The world is open");
    }

    #[test]
    fn watch_backoff_scales_and_caps() {
        assert_eq!(backoff_for(0), Duration::from_secs(30));
        assert_eq!(backoff_for(1), Duration::from_secs(60));
        assert_eq!(backoff_for(2), Duration::from_secs(120));
        assert_eq!(backoff_for(3), Duration::from_secs(240));
        assert_eq!(backoff_for(4), Duration::from_secs(300));
        assert_eq!(backoff_for(10), Duration::from_secs(300));
    }
}
