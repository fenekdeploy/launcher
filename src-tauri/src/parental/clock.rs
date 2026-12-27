//! The parental control's clock: while the launcher runs it looks every
//! twenty seconds whether the day's time or bedtime changed what the interface shows,
//! and ends the player's game when play closes for today.
//!
//! The game is first asked to close and save its world, as "Stop game" does.
//! A game that cannot be asked, or is still open after `HARD_STOP`, is ended.

use std::sync::Arc;
use std::time::{Duration, Instant};

use crate::launch::service::LaunchService;
use crate::launch::stop::StopAnswer;
use crate::state::AppState;
use crate::state::dto::{RunKind, RunState};
use tauri::{AppHandle, Manager, Runtime};

/// How often the clock looks.
const TICK: Duration = Duration::from_secs(20);
/// How long a game asked to close has before it is ended.
pub const HARD_STOP: Duration = Duration::from_secs(120);

/// What the clock decides for one look.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Step {
    /// Nothing to do.
    Wait,
    /// Ask the game to close and save.
    AskToClose,
    /// End the game now.
    End,
}

/// The decision: `closed` is whether play is closed now, `asked` when the game was
/// first asked to close, `answer` what asking answered.
pub fn step(
    closed: bool,
    asked: Option<Instant>,
    now: Instant,
    answer: Option<StopAnswer>,
) -> Step {
    if !closed {
        return Step::Wait;
    }
    match (asked, answer) {
        (None, _) => Step::AskToClose,
        (Some(_), Some(StopAnswer::Ask | StopAnswer::None)) => Step::End,
        (Some(at), _) if now.duration_since(at) >= HARD_STOP => Step::End,
        (Some(_), _) => Step::Wait,
    }
}

/// Whether the clock looks after this run: a game open or still closing.
fn watched(run: &crate::state::dto::RunSummary) -> bool {
    run.kind == RunKind::Game && matches!(run.state, RunState::Running | RunState::Stopping)
}

/// Starts the clock on its own thread.
pub fn watch<R: Runtime>(app: AppHandle<R>, launcher: Option<Arc<LaunchService>>) {
    let _ = std::thread::Builder::new()
        .name("parental-clock".into())
        .spawn(move || run(&app.state::<AppState>(), launcher.as_deref()));
}

fn run(state: &AppState, launcher: Option<&LaunchService>) {
    let mut shown = None;
    // The run asked to close: its id, when, and what asking answered.
    let mut asked: Option<(String, Instant, Option<StopAnswer>)> = None;
    loop {
        std::thread::sleep(TICK);
        // A crash search's run is asked to close and stopped as any game. A game
        // asked to close stays watched, and counted, until it is gone.
        let run = state.current_run().filter(watched);
        let start = crate::state::game_start(run.as_ref());
        if let Some(start) = start {
            super::shared().still_open(start);
        }
        let view = super::shared().view(start);
        let key = (
            view.on,
            view.left_minutes,
            view.closed.as_ref().map(|c| c.reason),
        );
        if shown != Some(key) {
            // Play closed for the day: once each time it closes.
            if shown.is_some_and(|(_, _, was)| was.is_none()) {
                use crate::stats::{ParentalStep, parental};
                match key.2 {
                    Some(super::ClosedReason::Limit) => parental(state, ParentalStep::ClosedLimit),
                    Some(super::ClosedReason::Bedtime) => {
                        parental(state, ParentalStep::ClosedBedtime);
                    }
                    None => {}
                }
            }
            shown = Some(key);
            state.announce_runs();
        }
        if run.as_ref().is_some_and(|r| r.state == RunState::Running) {
            // The minutes the game shows above the hotbar follow more time or a changed rule.
            super::game::follow(&view);
        }
        let (Some(run), Some(launcher)) = (run, launcher) else {
            asked = None;
            continue;
        };
        if asked.as_ref().is_some_and(|(id, ..)| *id != run.run_id) {
            asked = None;
        }
        let now = Instant::now();
        let before = asked.as_ref().map(|(_, at, answer)| (*at, *answer));
        match step(
            view.closed.is_some(),
            before.map(|b| b.0),
            now,
            before.and_then(|b| b.1),
        ) {
            Step::Wait => {}
            Step::AskToClose => {
                state
                    .console()
                    .info("Play time is over for today: asking the game to save and close");
                let answer = launcher.stop_saving(&run.run_id);
                asked = Some((run.run_id, now, Some(answer)));
            }
            Step::End => {
                state
                    .console()
                    .info("Play time is over for today: ending the game");
                launcher.stop(&run.run_id);
                crate::stats::parental(state, crate::stats::ParentalStep::GameEnded);
                asked = Some((run.run_id, now, Some(StopAnswer::Saving)));
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_closed_day_asks_first_and_ends_a_game_that_stays() {
        let t = Instant::now();
        assert_eq!(step(false, None, t, None), Step::Wait);
        assert_eq!(step(true, None, t, None), Step::AskToClose);
        let saving = Some(StopAnswer::Saving);
        assert_eq!(
            step(true, Some(t), t + Duration::from_secs(30), saving),
            Step::Wait
        );
        assert_eq!(step(true, Some(t), t + HARD_STOP, saving), Step::End);
        // A game that cannot be asked here is ended at the next look.
        assert_eq!(step(true, Some(t), t, Some(StopAnswer::Ask)), Step::End);
        assert_eq!(step(true, Some(t), t, Some(StopAnswer::None)), Step::End);
        // More time given while it closes: it is left alone.
        assert_eq!(step(false, Some(t), t + HARD_STOP, saving), Step::Wait);
    }

    #[test]
    fn a_game_asked_to_close_stays_watched_until_it_is_gone() {
        let mut run = crate::state::tests::game_run("run", chrono::Utc::now());
        assert!(!watched(&run));
        run.state = RunState::Running;
        assert!(watched(&run));
        run.state = RunState::Stopping;
        assert!(watched(&run));
        run.state = RunState::Exited;
        assert!(!watched(&run));
        run.state = RunState::Running;
        run.kind = RunKind::LifecycleTest;
        assert!(!watched(&run));
    }
}
