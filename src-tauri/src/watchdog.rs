//! Notices when the launcher stops answering (stage 2) and keeps the session's
//! sign of life (`journal::heartbeat`).
//!
//! A thread of its own asks the main thread to answer every few seconds, through
//! the same queue windows use (`lifecycle::queue_on_main_thread`). Silent for
//! [`MAIN_SILENT`], the main thread is recorded as hung (`journal::hang_began`),
//! and the record gets how long it lasted when it answers again; if it never does,
//! the next start finds the hang in the session and adds that the launcher was
//! ended.
//!
//! The window says it is alive every few seconds (`window_alive`) with whether its
//! page is visible. A window shown for [`WINDOW_SILENT`] whose visible page said
//! nothing that long froze or lost its page process: that is recorded and the page
//! is reloaded, at most once in [`RELOAD_GAP`]. A hidden page's timers are slowed by
//! the engine, so only a page that last said it was visible is judged.
//!
//! The thread's own sleep tells when the computer slept: a gap much longer than a
//! step starts the counting again, so waking up is never a hang.
//!
//! The main thread says what long work it runs ([`busy`]): a synchronous command
//! (`lib.rs` wraps every invoke) or the build of a window. A hang's record names
//! that work, so its group tells which command or window held the launcher, and a
//! command that holds the main thread for seconds is written to the log even when
//! it stays under the hang's limit. Starting (until the main thread first answers)
//! and opening a window wait on the system's web engine, which a slow computer or a
//! virtual machine without a graphics card makes slow: they have the longer
//! [`SLOW_SILENT`] (a VM's start of 0.1.0 was recorded as a plain hang).

use std::sync::{Arc, Mutex, OnceLock, PoisonError};
use std::thread::ThreadId;
use std::time::{Duration, Instant};

use tauri::{AppHandle, Manager, Runtime};

use crate::lifecycle::MAIN_WINDOW;

const STEP: Duration = Duration::from_secs(5);
/// A main thread silent this long is hung.
const MAIN_SILENT: Duration = Duration::from_secs(20);
/// A main thread starting or opening a window is hung only after this long.
const SLOW_SILENT: Duration = Duration::from_secs(60);
/// A command holding the main thread this long is written to the log.
const SLOW_COMMAND: Duration = Duration::from_secs(2);
/// A start whose first answer took this long is written to the log.
const SLOW_START: Duration = Duration::from_secs(10);
/// A shown window's visible page silent this long is hung.
const WINDOW_SILENT: Duration = Duration::from_secs(45);
/// A hung page is reloaded at most this often.
const RELOAD_GAP: Duration = Duration::from_secs(10 * 60);
/// Steps between signs of life written to the session.
const HEARTBEAT_STEPS: u32 = 6;

/// The window's last word: when, and whether its page was visible.
static WINDOW_SAID: Mutex<Option<(Instant, bool)>> = Mutex::new(None);

fn lock<T>(mutex: &Mutex<T>) -> std::sync::MutexGuard<'_, T> {
    mutex.lock().unwrap_or_else(PoisonError::into_inner)
}

/// Long work the main thread runs.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Work {
    /// A synchronous command, by its name.
    Command(String),
    /// The build of a window, by its label.
    Window(&'static str),
}

impl Work {
    /// The command's name kept to the characters command names use, so the
    /// record's group never holds anything else.
    pub fn command(name: &str) -> Self {
        let clean = name.len() <= 64
            && !name.is_empty()
            && name
                .bytes()
                .all(|b| b.is_ascii_alphanumeric() || matches!(b, b'_' | b'-' | b':' | b'|'));
        Self::Command(if clean {
            name.to_owned()
        } else {
            "other".to_owned()
        })
    }

    /// The part of the hang's group that names it.
    fn place(&self) -> String {
        match self {
            Self::Command(name) => format!("command:{name}"),
            Self::Window(label) => format!("window_open:{label}"),
        }
    }

    /// In a sentence of the record.
    fn words(&self) -> String {
        match self {
            Self::Command(name) => format!("the command {name}"),
            Self::Window(label) => format!("the build of the {label} window"),
        }
    }

    /// Waits on the web engine: allowed the longer limit.
    fn slow(&self) -> bool {
        matches!(self, Self::Window(_))
    }
}

/// The main thread, known once the watch starts (from `setup`, on it).
static MAIN_THREAD: OnceLock<ThreadId> = OnceLock::new();
/// What the main thread runs now, and since when.
static DOING: Mutex<Option<(Work, Instant)>> = Mutex::new(None);

/// Marks long work of the main thread until the guard is dropped; nothing on
/// another thread, where it holds nothing up.
pub fn busy(work: Work) -> Busy {
    if MAIN_THREAD.get() != Some(&std::thread::current().id()) {
        return Busy { before: None };
    }
    let before = lock(&DOING).replace((work, Instant::now()));
    Busy {
        before: Some(before),
    }
}

/// Ends a [`busy`] mark, giving back the work it covered.
pub struct Busy {
    /// `None` off the main thread; else what ran before.
    before: Option<Option<(Work, Instant)>>,
}

impl Drop for Busy {
    fn drop(&mut self) {
        let Some(before) = self.before.take() else {
            return;
        };
        let ended = std::mem::replace(&mut *lock(&DOING), before);
        if let Some((Work::Command(name), since)) = ended {
            let held = since.elapsed();
            if held >= SLOW_COMMAND {
                log_warn(format!(
                    "The command {name} held the launcher's main thread for {:.1} s",
                    held.as_secs_f32()
                ));
            }
        }
    }
}

/// Written to the launcher's log, once the journal has one.
fn log_warn(text: String) {
    if let Some(app) = APP.get() {
        app(text);
    }
}

/// Writes a warning to the launcher's console (set by [`start`]).
static APP: OnceLock<Box<dyn Fn(String) + Send + Sync>> = OnceLock::new();

/// The limit for a main thread silent while it runs `work` (`None`: nothing
/// marked), and whether it has answered since the start.
fn main_limit(answered: bool, work: Option<&Work>) -> Duration {
    if !answered || work.is_some_and(Work::slow) {
        SLOW_SILENT
    } else {
        MAIN_SILENT
    }
}

/// The hang's group place and its sentence: what the main thread was doing.
fn main_doing(answered: bool, doing: Option<&(Work, Instant)>, now: Instant) -> (String, String) {
    match doing {
        Some((work, since)) => (
            format!("main:{}", work.place()),
            format!(
                ", while it ran {} (for {} s)",
                work.words(),
                now.saturating_duration_since(*since).as_secs()
            ),
        ),
        None if !answered => (
            "main:start".to_owned(),
            ", before it first answered after the launcher started".to_owned(),
        ),
        None => ("main".to_owned(), String::new()),
    }
}

/// The window is alive; `visible` is its page's visibility.
pub fn window_alive(visible: bool) {
    *lock(&WINDOW_SAID) = Some((Instant::now(), visible));
}

/// What the main thread saw on its last answer.
#[derive(Clone, Copy)]
struct Answer {
    at: Instant,
    /// Since when the main window has been shown without a break.
    shown_since: Option<Instant>,
    /// It answered at least once since the start.
    answered: bool,
}

/// A hang being recorded.
struct Hang {
    id: String,
    since: Instant,
}

/// What one step decides about the window.
#[derive(Debug, PartialEq, Eq)]
enum Window {
    Fine,
    Hung(Duration),
}

/// Whether a shown window's page has been silent too long.
fn judge_window(
    now: Instant,
    shown_since: Option<Instant>,
    said: Option<(Instant, bool)>,
) -> Window {
    let (Some(shown_since), Some((said_at, visible))) = (shown_since, said) else {
        return Window::Fine;
    };
    let silent = now.saturating_duration_since(said_at);
    let shown = now.saturating_duration_since(shown_since);
    if visible && silent >= WINDOW_SILENT && shown >= WINDOW_SILENT {
        Window::Hung(silent)
    } else {
        Window::Fine
    }
}

/// Starts the watch; it lasts as long as the launcher.
pub fn start<R: Runtime>(app: AppHandle<R>) {
    let _ = MAIN_THREAD.set(std::thread::current().id());
    let console = app.clone();
    let _ = APP.set(Box::new(move |text| {
        if let Some(state) = console.try_state::<crate::state::AppState>() {
            state.console().warn(text);
        }
    }));
    let _ = std::thread::Builder::new()
        .name("launcher-watchdog".into())
        .spawn(move || watch(&app));
}

fn watch<R: Runtime>(app: &AppHandle<R>) {
    let answer = Arc::new(Mutex::new(Answer {
        at: Instant::now(),
        shown_since: None,
        answered: false,
    }));
    let started = Instant::now();
    let mut answered = false;
    let mut last_step = Instant::now();
    let mut steps = 0u32;
    let mut main_hang: Option<Hang> = None;
    let mut window_hang: Option<Hang> = None;
    let mut reloaded: Option<Instant> = None;
    crate::journal::heartbeat();
    loop {
        std::thread::sleep(STEP);
        let now = Instant::now();
        // The computer slept: nothing answered because nothing ran.
        if now.saturating_duration_since(last_step) > STEP * 3 {
            lock(&answer).at = now;
            if let Some((at, _)) = lock(&WINDOW_SAID).as_mut() {
                *at = now;
            }
            lock(&answer).shown_since = None;
        }
        last_step = now;
        steps = steps.wrapping_add(1);
        if steps.is_multiple_of(HEARTBEAT_STEPS) {
            crate::journal::heartbeat();
            // The message box of a panic speaks the language chosen since.
            if let Some(state) = app.try_state::<crate::state::AppState>() {
                crate::journal::set_alert(
                    state.settings().language.as_str(),
                    &app.package_info().name,
                );
            }
        }

        // Asks the main thread; its answer also says whether the window is shown.
        let asked = Arc::clone(&answer);
        let handle = app.clone();
        crate::lifecycle::queue_on_main_thread(app, move || {
            let shown = handle.get_webview_window(MAIN_WINDOW).is_some_and(|w| {
                w.is_visible().unwrap_or(false) && !w.is_minimized().unwrap_or(true)
            });
            let mut answer = lock(&asked);
            let at = Instant::now();
            answer.shown_since = if shown {
                answer.shown_since.or(Some(at))
            } else {
                None
            };
            answer.at = at;
            answer.answered = true;
        });

        let seen = *lock(&answer);
        if !answered && seen.answered {
            answered = true;
            let took = seen.at.saturating_duration_since(started);
            if took >= SLOW_START {
                log_warn(format!(
                    "The launcher's main thread first answered {} s after the start",
                    took.as_secs()
                ));
            }
        }
        let silent = now.saturating_duration_since(seen.at);
        let doing = lock(&DOING).clone();
        let limit = main_limit(answered, doing.as_ref().map(|(work, _)| work));
        match &main_hang {
            None if silent >= limit => {
                let (place, words) = main_doing(answered, doing.as_ref(), now);
                log_warn(format!(
                    "The launcher's main thread has not answered for {} s{words}",
                    silent.as_secs()
                ));
                main_hang = crate::journal::hang_began("main", silent, &place, &words)
                    .map(|id| Hang { id, since: seen.at });
            }
            Some(hang) if silent < STEP * 2 => {
                let lasted = seen.at.saturating_duration_since(hang.since);
                crate::journal::hang_ended(&hang.id, lasted, "");
                main_hang = None;
            }
            _ => {}
        }
        // The window's page needs the main thread to be judged fairly.
        if main_hang.is_some() {
            continue;
        }
        let said = *lock(&WINDOW_SAID);
        match (judge_window(now, seen.shown_since, said), &window_hang) {
            (Window::Hung(silent), None) => {
                window_hang =
                    crate::journal::hang_began("window", silent, "window", "").map(|id| Hang {
                        id,
                        since: said.map_or(now, |(at, _)| at),
                    });
                if reloaded.is_none_or(|at| now.saturating_duration_since(at) >= RELOAD_GAP)
                    && let Some(window) = app.get_webview_window(MAIN_WINDOW)
                {
                    reloaded = Some(now);
                    let _ = window.reload();
                }
            }
            (Window::Fine, Some(hang)) => {
                if let Some((at, _)) = said
                    && at > hang.since
                {
                    let how = if reloaded.is_some_and(|r| r >= hang.since) {
                        ", once its page was reloaded"
                    } else {
                        ""
                    };
                    crate::journal::hang_ended(
                        &hang.id,
                        at.saturating_duration_since(hang.since),
                        how,
                    );
                }
                window_hang = None;
            }
            _ => {}
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn starting_and_opening_a_window_wait_longer_than_a_command() {
        let command = Work::command("list_instances");
        let window = Work::Window("main");
        assert_eq!(main_limit(false, None), SLOW_SILENT);
        assert_eq!(main_limit(true, None), MAIN_SILENT);
        assert_eq!(main_limit(true, Some(&command)), MAIN_SILENT);
        assert_eq!(main_limit(true, Some(&window)), SLOW_SILENT);
        assert_eq!(main_limit(false, Some(&command)), SLOW_SILENT);
    }

    #[test]
    fn a_hang_names_what_the_main_thread_ran() {
        let start = Instant::now();
        let now = start + Duration::from_secs(25);
        let command = (Work::command("plugin:dialog|open"), start);
        assert_eq!(
            main_doing(true, Some(&command), now),
            (
                "main:command:plugin:dialog|open".to_owned(),
                ", while it ran the command plugin:dialog|open (for 25 s)".to_owned()
            )
        );
        let window = (Work::Window("console"), start + Duration::from_secs(5));
        assert_eq!(
            main_doing(true, Some(&window), now).0,
            "main:window_open:console"
        );
        assert_eq!(main_doing(false, None, now).0, "main:start");
        assert_eq!(
            main_doing(true, None, now),
            ("main".to_owned(), String::new())
        );
    }

    #[test]
    fn only_command_names_reach_a_record() {
        assert_eq!(
            Work::command("get_app_info"),
            Work::Command("get_app_info".into())
        );
        for junk in [
            "",
            "a b",
            "x/../y",
            "<script>",
            "nick@host",
            &"a".repeat(65),
        ] {
            assert_eq!(Work::command(junk), Work::Command("other".into()), "{junk}");
        }
    }

    #[test]
    fn busy_marks_only_the_main_thread_and_gives_back_what_ran_before() {
        let _ = MAIN_THREAD.set(std::thread::current().id());
        if MAIN_THREAD.get() != Some(&std::thread::current().id()) {
            return;
        }
        {
            let _outer = busy(Work::command("outer"));
            {
                let _inner = busy(Work::Window("main"));
                assert_eq!(
                    lock(&DOING).as_ref().map(|d| d.0.clone()),
                    Some(Work::Window("main"))
                );
            }
            assert_eq!(
                lock(&DOING).as_ref().map(|d| d.0.clone()),
                Some(Work::command("outer"))
            );
            std::thread::spawn(|| drop(busy(Work::command("elsewhere"))))
                .join()
                .unwrap();
            assert_eq!(
                lock(&DOING).as_ref().map(|d| d.0.clone()),
                Some(Work::command("outer"))
            );
        }
        assert!(lock(&DOING).is_none());
    }

    #[test]
    fn only_a_shown_visible_page_silent_too_long_is_hung() {
        let start = Instant::now();
        let at = |s: u64| start + Duration::from_secs(s);
        // Shown for a minute, the page said it was visible 50 s ago.
        assert_eq!(
            judge_window(at(60), Some(at(0)), Some((at(10), true))),
            Window::Hung(Duration::from_secs(50))
        );
        // Its last word was that it is hidden: the engine slows it down.
        assert_eq!(
            judge_window(at(60), Some(at(0)), Some((at(10), false))),
            Window::Fine
        );
        // Shown again only just now: its timers wake up first.
        assert_eq!(
            judge_window(at(60), Some(at(40)), Some((at(0), true))),
            Window::Fine
        );
        // Not shown, or never heard from: nothing to judge.
        assert_eq!(
            judge_window(at(60), None, Some((at(0), true))),
            Window::Fine
        );
        assert_eq!(judge_window(at(60), Some(at(0)), None), Window::Fine);
        // Spoke recently.
        assert_eq!(
            judge_window(at(60), Some(at(0)), Some((at(30), true))),
            Window::Fine
        );
    }
}
