//! "Stop game" with a save.
//!
//! Stop first asks the game to close, as its window's close button would
//! (`lifecycle::close`): the game leaves its world and saves it. The launcher then waits
//! while the game keeps writing; only when it has been quiet for [`QUIET_LIMIT`] does it
//! ask the player whether to stop it without saving. A large world can take longer to
//! save than that, so its saving lines give it [`SAVING_LIMIT`] instead.

use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Mutex, PoisonError};
use std::time::{Duration, Instant};

use serde::{Deserialize, Serialize};

/// Quiet time after which the player is asked.
pub const QUIET_LIMIT: Duration = Duration::from_secs(20);
/// Quiet time after a saving line: writing a large world's region files prints nothing.
pub const SAVING_LIMIT: Duration = Duration::from_secs(120);
/// How often the launcher looks whether a stopping game has gone quiet.
pub const WATCH_EVERY: Duration = Duration::from_millis(250);

/// Lines a game prints while it saves its world on the way out, in every version from
/// 1.3 on.
const SAVING_MARKERS: &[&str] = &["Saving chunks", "Saving worlds", "Stopping server"];

/// What the player chose (`stop_game`, `console_stop_game`).
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum StopHow {
    /// Ask the game to close and save.
    Save,
    /// End it at once (after the question, or the old Stop).
    #[default]
    Now,
    /// Keep waiting for a game that is closing.
    Wait,
}

/// What a stop request did.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum StopAnswer {
    /// The game was asked to close and saves its world.
    Saving,
    /// It cannot close with a save here: ask the player before stopping it at once.
    Ask,
    /// It is being ended at once.
    Stopped,
    /// No such game runs.
    None,
}

/// Whether a game catches SIGTERM and saves its world: from 1.3, which added the
/// shutdown thread that stops the built-in server. `minecraft` is the installation's
/// game version; a version the launcher does not recognise is taken as a newer one (if
/// it does not save, the player is asked after [`QUIET_LIMIT`]).
pub fn saves_on_signal(minecraft: &str) -> bool {
    const OLD_PREFIXES: &[&str] = &["rd-", "c0.", "in-", "inf-", "a1.", "b1."];
    if OLD_PREFIXES.iter().any(|p| minecraft.starts_with(p)) {
        return false;
    }
    let mut parts = minecraft.split(['.', '-', '_', ' ']);
    match (parts.next(), parts.next()) {
        (Some("1"), Some(minor)) => minor.parse::<u32>().map_or(true, |minor| minor >= 3),
        _ => true,
    }
}

/// Whether a game line says that the world is being saved.
pub fn is_saving_line(text: &str) -> bool {
    SAVING_MARKERS.iter().any(|m| text.contains(m))
}

/// A running game's output clock, fed by its line sink.
#[derive(Debug)]
pub struct StopClock {
    /// When the game last printed a line, and whether that line was a saving one.
    last: Mutex<(Instant, bool)>,
    /// The game window is up (`logs::shows_game_window`): before it there is nothing
    /// to save and Stop ends the game at once.
    window: AtomicBool,
    /// When the player asked it to close, or chose to wait again.
    from: Mutex<Option<Instant>>,
    /// See [`saves_on_signal`].
    pub signal_saves: bool,
}

impl StopClock {
    pub fn new(now: Instant, signal_saves: bool) -> Self {
        Self {
            last: Mutex::new((now, false)),
            window: AtomicBool::new(false),
            from: Mutex::new(None),
            signal_saves,
        }
    }

    /// The game printed `text` at `now`.
    pub fn line(&self, text: &str, now: Instant, window: bool) {
        *self.last.lock().unwrap_or_else(PoisonError::into_inner) = (now, is_saving_line(text));
        if window {
            self.window.store(true, Ordering::SeqCst);
        }
    }

    pub fn window_up(&self) -> bool {
        self.window.load(Ordering::SeqCst)
    }

    /// The player asked it to close, or to wait again, at `now`.
    pub fn start(&self, now: Instant) {
        *self.from.lock().unwrap_or_else(PoisonError::into_inner) = Some(now);
    }

    /// Whether the game has been quiet too long since it was asked to close.
    pub fn overdue(&self, now: Instant) -> bool {
        let Some(from) = *self.from.lock().unwrap_or_else(PoisonError::into_inner) else {
            return false;
        };
        let (last, saving) = *self.last.lock().unwrap_or_else(PoisonError::into_inner);
        overdue(now, from, last, saving)
    }
}

/// See [`StopClock::overdue`]: quiet counts from the later of the request and the last
/// line.
pub fn overdue(now: Instant, from: Instant, last: Instant, saving: bool) -> bool {
    let quiet_since = from.max(last);
    let limit = if saving && last >= from {
        SAVING_LIMIT
    } else {
        QUIET_LIMIT
    };
    now.saturating_duration_since(quiet_since) >= limit
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn games_from_1_3_save_on_a_signal() {
        for old in [
            "rd-132211",
            "c0.30_01c",
            "in-20100223",
            "inf-20100618",
            "a1.0.4",
            "a1.2.6",
            "b1.7.3",
            "1.0",
            "1.1",
            "1.2.5",
            "1.2",
        ] {
            assert!(!saves_on_signal(old), "{old}");
        }
        for new in [
            "1.3",
            "1.3.1",
            "1.5.2",
            "1.6.4",
            "1.7.10",
            "1.8.9",
            "1.12.2",
            "1.13.2",
            "1.16.5",
            "1.20.1",
            "1.21.11",
            "26.1",
            "26.3",
            "13w16a",
            "25w14craftmine",
            "",
        ] {
            assert!(saves_on_signal(new), "{new}");
        }
    }

    #[test]
    fn saving_lines_of_every_era_are_seen() {
        for line in [
            "[Server thread/INFO]: Saving chunks for level 'New World'/overworld",
            "[Server thread/INFO] net.minecraft.server.MinecraftServer: Saving worlds",
            "[Server thread/INFO]: Stopping server",
            "2013-07-01 12:00:00 [INFO] [Minecraft-Server] Saving chunks for level 'World'/Overworld",
        ] {
            assert!(is_saving_line(line), "{line}");
        }
        assert!(!is_saving_line(
            "[Render thread/INFO]: Sound engine started"
        ));
    }

    #[test]
    fn quiet_counts_from_the_request_or_the_last_line() {
        let t0 = Instant::now();
        let s = Duration::from_secs;
        // Lines from before the request do not shorten the wait.
        assert!(!overdue(t0 + s(19), t0, t0 - s(60), false));
        assert!(overdue(t0 + s(20), t0, t0 - s(60), false));
        // A line after the request starts the count again.
        assert!(!overdue(t0 + s(30), t0, t0 + s(15), false));
        assert!(overdue(t0 + s(35), t0, t0 + s(15), false));
        // A saving line after the request gives the save longer.
        assert!(!overdue(t0 + s(100), t0, t0 + s(5), true));
        assert!(overdue(t0 + s(125), t0, t0 + s(5), true));
        // A saving line from before the request does not.
        assert!(overdue(t0 + s(20), t0, t0 - s(1), true));
    }

    #[test]
    fn the_clock_waits_only_once_asked() {
        let t0 = Instant::now();
        let clock = StopClock::new(t0, true);
        assert!(!clock.overdue(t0 + Duration::from_secs(600)));
        assert!(!clock.window_up());
        clock.line("Sound engine started", t0, true);
        assert!(clock.window_up());
        clock.start(t0 + Duration::from_secs(1));
        assert!(!clock.overdue(t0 + Duration::from_secs(20)));
        assert!(clock.overdue(t0 + Duration::from_secs(21)));
        // "Wait" starts the count again.
        clock.start(t0 + Duration::from_secs(21));
        assert!(!clock.overdue(t0 + Duration::from_secs(40)));
    }
}
