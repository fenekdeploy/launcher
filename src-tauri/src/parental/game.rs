//! The parental control in the game: the run's files the skins mod reads.
//!
//! `parental` holds `{"endsAt": <Unix time in ms>}`, when play ends by the device's
//! clock (0: no end today), so the mod shows the minutes left above the hotbar and closes
//! the game itself. The clock ([`super::clock`]) writes it again when the end moves (more
//! time, a changed rule), not as each minute passes. `chat-guard` holds the safe chat's
//! word lists ([`crate::signed_data::chat_guard`]). Neither holds anything about the player.

use std::io;
use std::path::PathBuf;
use std::sync::{Mutex, MutexGuard, PoisonError};

use super::ParentalView;

/// The end is written again only when it moves more than this: the view counts whole
/// minutes, so its end moves a little with every look.
const MOVE_MS: i64 = 90_000;

/// The open game's file and the end written to it.
struct Open {
    file: PathBuf,
    written: i64,
}

static OPEN: Mutex<Option<Open>> = Mutex::new(None);

fn open() -> MutexGuard<'static, Option<Open>> {
    OPEN.lock().unwrap_or_else(PoisonError::into_inner)
}

fn now_ms() -> i64 {
    chrono::Utc::now().timestamp_millis()
}

/// When play ends for a game that looks at `now_ms`: 0 with no end today, now when it is
/// already closed (or the end `written` before, when that has passed).
pub fn ends_at(view: &ParentalView, now_ms: i64, written: i64) -> i64 {
    if !view.on {
        return 0;
    }
    if view.closed.is_some() {
        return if written > 0 && written <= now_ms {
            written
        } else {
            now_ms
        };
    }
    view.left_minutes.map_or(0, |minutes| {
        let ms = i64::try_from(minutes)
            .unwrap_or(i64::MAX)
            .saturating_mul(60_000);
        now_ms.saturating_add(ms)
    })
}

/// Whether the end moved enough to be written again.
pub fn moved(written: i64, end: i64) -> bool {
    (written == 0) != (end == 0) || (written - end).abs() > MOVE_MS
}

/// The file's text.
pub fn text(end: i64) -> String {
    format!("{{\"endsAt\":{}}}", end.max(0))
}

/// A game starts: its file gets the end as it is now, and the clock follows it.
pub fn start(file: PathBuf, view: &ParentalView) -> io::Result<()> {
    let end = ends_at(view, now_ms(), 0);
    // Whole, as the mod reads the file every two seconds: through a temporary file
    // opened new, so a link the game left in its run folder is never followed.
    crate::storage::atomic::write(&file, text(end).as_bytes())?;
    *open() = Some(Open { file, written: end });
    Ok(())
}

/// The clock looked: the open game's file follows the view.
pub fn follow(view: &ParentalView) {
    let mut open = open();
    let Some(game) = open.as_mut() else {
        return;
    };
    let end = ends_at(view, now_ms(), game.written);
    if moved(game.written, end)
        && crate::storage::atomic::write(&game.file, text(end).as_bytes()).is_ok()
    {
        game.written = end;
    }
}
