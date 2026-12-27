//! Window recreation, single-instance reopen and shutdown policy
//!
//!
//! The Rust supervisor outlives the webview. While an owned run or job needs
//! supervision, closing or destroying the last window must not end the process;
//! an explicit Quit is the only path that may stop supervision. All window
//! operations run on the main event loop and are serialized there.

pub mod child;
pub mod close;
pub mod look;
pub mod window_place;

/// How long a child must survive before the main window is unloaded. A survival
/// interval only gates the unload; it does not mean the game reached its menu.
pub const SURVIVAL_INTERVAL: std::time::Duration = std::time::Duration::from_millis(1500);

#[cfg(debug_assertions)]
pub mod harness;

#[cfg(feature = "fulltest")]
pub mod fulltest;

use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::{Condvar, Mutex, PoisonError};
use std::time::Duration;

use tauri::{AppHandle, Manager, Runtime, WebviewUrl, WebviewWindowBuilder};

/// Label of the single launcher window. Capabilities are bound to this label, so a
/// recreated window receives exactly the same permissions.
pub const MAIN_WINDOW: &str = "main";

/// Whether a system notification can be shown now. A phone shows one through the
/// launcher's screen, and the kept process may have none
/// (`crate::stay::screen_here`): asking then would end the process, so it is skipped.
pub fn can_notify() -> bool {
    #[cfg(target_os = "android")]
    {
        crate::stay::screen_here()
    }
    #[cfg(not(target_os = "android"))]
    true
}

/// Whether the player looks at the launcher now: its main window focused and not
/// minimised. A phone's window never says it is focused, so there the app's own
/// screens being in front counts (`crate::stay::in_front`).
pub fn main_window_in_front<R: Runtime>(app: &AppHandle<R>) -> bool {
    #[cfg(target_os = "android")]
    {
        let _ = app;
        crate::stay::in_front()
    }
    #[cfg(not(target_os = "android"))]
    app.get_webview_window(MAIN_WINDOW)
        .is_some_and(|w| w.is_focused().unwrap_or(false) && !w.is_minimized().unwrap_or(true))
}

/// Runs `task` on the main thread as a queued event, never inline.
///
/// `run_on_main_thread` runs the task at once when called on the main thread,
/// for example from a synchronous command, a window event or another plugin's
/// callback. Creating a window there makes WebView2 wait inside its own callback,
/// and the new window stays empty on Windows (Tauri's known issue for window
/// creation in synchronous commands and event handlers). Handing the task over
/// from another thread always queues it.
pub(crate) fn queue_on_main_thread<R: Runtime>(
    app: &AppHandle<R>,
    task: impl FnOnce() + Send + 'static,
) {
    let handle = app.clone();
    let _ = std::thread::Builder::new()
        .name("window-request".into())
        .spawn(move || {
            let _ = handle.run_on_main_thread(task);
        });
}

/// Label of the console window. Its capability grants only reading the
/// console journal.
pub const CONSOLE_WINDOW: &str = "console";

/// Event asking the UI to show the Quit choice (an OS or menu Quit arrived while a
/// run needs supervision).
pub const QUIT_REQUESTED_EVENT: &str = "quit_requested";

/// What to do with an exit request.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ExitDecision {
    Allow,
    Prevent,
}

/// Pure exit policy. Quit intent is explicit state, never inferred from the exit
/// code: closing the last window and some OS quit paths look identical otherwise.
pub fn exit_decision(explicit_quit: bool, supervision_required: bool) -> ExitDecision {
    if explicit_quit || !supervision_required {
        ExitDecision::Allow
    } else {
        ExitDecision::Prevent
    }
}

/// Asks the main window what closing it should do (`CloseDialog`).
pub const CLOSE_REQUESTED_EVENT: &str = "close_requested";

/// Asks the main window whether to save settings it has not saved: closing
/// the window would drop them. The window asks in place and closes again after.
pub const UNSAVED_CLOSE_EVENT: &str = "unsaved_close";

/// What closing the main window does.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum CloseDecision {
    /// The window stays and asks: the first close, or a world open to friends.
    Ask { hosting: bool },
    /// The window closes; the launcher keeps running (tray or supervision).
    Keep,
    /// The window closes and the launcher ends.
    Close,
}

/// Pure close policy. A world open to friends asks unless the
/// player chose to keep it open; a game or a job keeps the launcher as before;
/// without a tray icon nothing can stay in the background unseen, so idle
/// closes end the launcher.
pub fn close_decision(
    close: crate::storage::models::CloseWindow,
    tray: bool,
    ask_when_hosting: bool,
    hosting: bool,
    running: bool,
) -> CloseDecision {
    use crate::storage::models::CloseWindow;
    if hosting && ask_when_hosting {
        return CloseDecision::Ask { hosting: true };
    }
    if hosting || running {
        return CloseDecision::Keep;
    }
    if !tray {
        return CloseDecision::Close;
    }
    match close {
        CloseWindow::Ask => CloseDecision::Ask { hosting: false },
        CloseWindow::Tray => CloseDecision::Keep,
        CloseWindow::Quit => CloseDecision::Close,
    }
}

/// Holds the handle of the one supervised run so Stop and Quit can reach exactly
/// that process. Never used to find or kill unrelated processes.
#[derive(Default)]
pub struct RunHandles {
    active: Mutex<Option<(String, child::Supervised)>>,
}

impl RunHandles {
    pub fn set(&self, run_id: &str, supervised: child::Supervised) {
        *self.active.lock().unwrap_or_else(PoisonError::into_inner) =
            Some((run_id.to_owned(), supervised));
    }

    pub fn clear(&self, run_id: &str) {
        let mut active = self.active.lock().unwrap_or_else(PoisonError::into_inner);
        if active.as_ref().is_some_and(|(id, _)| id == run_id) {
            *active = None;
        }
    }

    /// Requests termination of `run_id` only.
    pub fn kill(&self, run_id: &str) -> bool {
        let active = self.active.lock().unwrap_or_else(PoisonError::into_inner);
        match active.as_ref() {
            Some((id, supervised)) if id == run_id => supervised.kill(),
            _ => false,
        }
    }

    /// Asks `run_id` only to close and save; `None` without its handle.
    pub fn ask_to_close(&self, run_id: &str) -> Option<bool> {
        let closing = {
            let active = self.active.lock().unwrap_or_else(PoisonError::into_inner);
            match active.as_ref() {
                Some((id, supervised)) if id == run_id => supervised.ask_to_close(),
                _ => None,
            }
        };
        // Waited for without the lock: Stop stays free meanwhile.
        closing?.answer()
    }

    /// Root PID of `run_id` while its handle is active.
    pub fn pid(&self, run_id: &str) -> Option<u32> {
        let active = self.active.lock().unwrap_or_else(PoisonError::into_inner);
        match active.as_ref() {
            Some((id, supervised)) if id == run_id => Some(supervised.pid()),
            _ => None,
        }
    }
}

/// Where a window's place is kept: in the data folder, when there is one.
fn place_file<R: Runtime>(app: &AppHandle<R>, label: &str) -> Option<std::path::PathBuf> {
    let root = app.try_state::<crate::state::AppState>()?.data_root()?;
    window_place::path(root.path(), label)
}

/// The place `label` was left in, while it is still on a monitor.
fn kept_place<R: Runtime>(app: &AppHandle<R>, label: &str) -> Option<window_place::Place> {
    place_file(app, label)
        .and_then(|file| window_place::read(&file))
        .filter(|place| place.reachable(&monitors(app)))
}

/// The main window's first size, in logical pixels, for a screen whose free area (without
/// the taskbar or the Dock) is `work_width` × `work_height` (1100 × 720
/// looked small). Most of the screen, but no larger than a page reads well; never under
/// 1100 × 720 where that fits, and never past the screen; never under the window's
/// smallest size (820 × 560 in `tauri.conf.json`).
#[cfg_attr(not(desktop), allow(dead_code))]
fn main_size(work_width: f64, work_height: f64) -> (f64, f64) {
    const SMALLEST: (f64, f64) = (820.0, 560.0);
    const USUAL: (f64, f64) = (1100.0, 720.0);
    const LARGEST: (f64, f64) = (1600.0, 1000.0);
    if !(work_width.is_finite() && work_height.is_finite()) {
        return USUAL;
    }
    let side = |work: f64, share: f64, usual: f64, largest: f64, smallest: f64| {
        (work * share)
            .clamp(usual, largest)
            .min(work - 32.0)
            .max(smallest)
            .round()
    };
    (
        side(work_width, 0.8, USUAL.0, LARGEST.0, SMALLEST.0),
        side(work_height, 0.85, USUAL.1, LARGEST.1, SMALLEST.1),
    )
}

/// The monitors' areas in logical pixels.
fn monitors<R: Runtime>(app: &AppHandle<R>) -> Vec<(f64, f64, f64, f64)> {
    app.available_monitors()
        .unwrap_or_default()
        .iter()
        .map(|m| {
            let scale = m.scale_factor();
            let corner = m.position().to_logical::<f64>(scale);
            let size = m.size().to_logical::<f64>(scale);
            (corner.x, corner.y, size.width, size.height)
        })
        .collect()
}

/// Outcome of waiting for a running game's window signal.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum WindowWaitStatus {
    /// The game reported its window is opening.
    Opened,
    /// The run ended or was superseded by a newer run.
    Ended,
    /// Neither happened before the wait interval elapsed.
    Timeout,
}

#[derive(Debug)]
struct WindowWaitEntry {
    run_id: String,
    opened: bool,
    ended: bool,
}

/// What the tray asks the main window to show.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum TrayAsk {
    /// The update dialog.
    Update,
    /// The question about quitting while a game, a job or a world runs.
    Quit { hosting: bool },
}

#[derive(Debug, Default)]
struct TrayAsked {
    update: bool,
    quit: Option<bool>,
}

/// Tracks UI presence and the explicit quit intent.
#[derive(Debug, Default)]
pub struct LifecycleController {
    quit_intent: AtomicBool,
    /// The settings screen holds changes not saved yet.
    unsaved: AtomicBool,
    /// What the tray asked the main window to show, until the page takes it: a window
    /// made anew hears no event sent before its page listens.
    tray_asked: Mutex<TrayAsked>,
    /// Identifier of the run whose start may unload the window. Cleared when the run
    /// ends so a delayed unload can never act after restoration.
    unload_owner: Mutex<Option<String>>,
    /// Signals when the active game opens its window or exits, waking window-hide
    /// waiters without polling files on disk.
    window_wait: (Mutex<Option<WindowWaitEntry>>, Condvar),
    window_operations: AtomicU64,
    /// Where the console window stands now, kept when it closes.
    console_place: Mutex<Option<window_place::Place>>,
    /// Where the main window stands now, kept when it closes or the launcher ends.
    main_place: Mutex<Option<window_place::Place>>,
}

impl LifecycleController {
    pub fn new() -> Self {
        Self::default()
    }

    /// Records a deliberate quit (menu, tray or confirmed Quit command).
    pub fn set_quit_intent(&self) {
        self.quit_intent.store(true, Ordering::SeqCst);
    }

    pub fn quit_intended(&self) -> bool {
        self.quit_intent.load(Ordering::SeqCst)
    }

    /// The interface says whether its settings hold changes not saved yet.
    pub fn set_unsaved(&self, unsaved: bool) {
        self.unsaved.store(unsaved, Ordering::SeqCst);
    }

    /// Closing the main window asks first: it would drop changes not saved.
    pub fn unsaved(&self) -> bool {
        self.unsaved.load(Ordering::SeqCst)
    }

    /// Keeps what the tray asked the main window for, until its page takes it.
    pub fn ask_from_tray(&self, ask: TrayAsk) {
        let mut asked = self
            .tray_asked
            .lock()
            .unwrap_or_else(PoisonError::into_inner);
        match ask {
            TrayAsk::Update => asked.update = true,
            TrayAsk::Quit { hosting } => asked.quit = Some(hosting),
        }
    }

    /// Takes the tray's update question: whether it waits.
    pub fn take_tray_update(&self) -> bool {
        std::mem::take(
            &mut self
                .tray_asked
                .lock()
                .unwrap_or_else(PoisonError::into_inner)
                .update,
        )
    }

    /// Takes the tray's quit question: whether a world open to friends goes with it.
    pub fn take_tray_quit(&self) -> Option<bool> {
        self.tray_asked
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .quit
            .take()
    }

    /// Prepares the window-wait slot for `run_id`, preserving any early open/exit
    /// signal that arrived before `run_started`.
    pub fn begin_window_wait(&self, run_id: &str) {
        let mut entry = self
            .window_wait
            .0
            .lock()
            .unwrap_or_else(PoisonError::into_inner);
        if entry.as_ref().is_none_or(|e| e.run_id != run_id) {
            *entry = Some(WindowWaitEntry {
                run_id: run_id.to_owned(),
                opened: false,
                ended: false,
            });
            self.window_wait.1.notify_all();
        }
    }

    /// Marks `run_id` as allowed to unload the window once it survives startup.
    pub fn arm_unload(&self, run_id: &str) {
        *self
            .unload_owner
            .lock()
            .unwrap_or_else(PoisonError::into_inner) = Some(run_id.into());
        self.begin_window_wait(run_id);
    }

    /// Records that `run_id` opened its graphical window and wakes any waiter.
    pub fn notify_window_opened(&self, run_id: &str) {
        let mut entry = self
            .window_wait
            .0
            .lock()
            .unwrap_or_else(PoisonError::into_inner);
        match entry.as_mut() {
            Some(existing) if existing.run_id == run_id => existing.opened = true,
            _ => {
                *entry = Some(WindowWaitEntry {
                    run_id: run_id.to_owned(),
                    opened: true,
                    ended: false,
                });
            }
        }
        self.window_wait.1.notify_all();
    }

    /// Waits up to `timeout` for `run_id` to either open its window or exit.
    pub fn wait_window_event(&self, run_id: &str, timeout: Duration) -> WindowWaitStatus {
        let classify = |entry: &Option<WindowWaitEntry>| match entry.as_ref() {
            Some(e) if e.run_id == run_id && e.ended => WindowWaitStatus::Ended,
            Some(e) if e.run_id == run_id && e.opened => WindowWaitStatus::Opened,
            Some(e) if e.run_id == run_id => WindowWaitStatus::Timeout,
            _ => WindowWaitStatus::Ended,
        };
        let guard = self
            .window_wait
            .0
            .lock()
            .unwrap_or_else(PoisonError::into_inner);
        let status = classify(&guard);
        if status != WindowWaitStatus::Timeout || timeout.is_zero() {
            return status;
        }
        let (guard, _) = self
            .window_wait
            .1
            .wait_timeout(guard, timeout)
            .unwrap_or_else(PoisonError::into_inner);
        classify(&guard)
    }

    /// Waits `duration` unless `run_id` exits or is superseded earlier.
    /// Returns `true` if `run_id` is still active when the duration finishes.
    pub fn wait_while_active(&self, run_id: &str, duration: Duration) -> bool {
        if duration.is_zero() {
            let guard = self
                .window_wait
                .0
                .lock()
                .unwrap_or_else(PoisonError::into_inner);
            return guard
                .as_ref()
                .is_some_and(|e| e.run_id == run_id && !e.ended);
        }
        let deadline = std::time::Instant::now() + duration;
        let mut guard = self
            .window_wait
            .0
            .lock()
            .unwrap_or_else(PoisonError::into_inner);
        loop {
            if !guard
                .as_ref()
                .is_some_and(|e| e.run_id == run_id && !e.ended)
            {
                return false;
            }
            let remaining = deadline.saturating_duration_since(std::time::Instant::now());
            if remaining.is_zero() {
                return true;
            }
            let (next, _) = self
                .window_wait
                .1
                .wait_timeout(guard, remaining)
                .unwrap_or_else(PoisonError::into_inner);
            guard = next;
        }
    }

    /// Invalidates any pending unload for `run_id`. Returns true if it was armed.
    pub fn disarm_unload(&self, run_id: &str) -> bool {
        {
            let mut entry = self
                .window_wait
                .0
                .lock()
                .unwrap_or_else(PoisonError::into_inner);
            match entry.as_mut() {
                Some(existing) if existing.run_id == run_id => existing.ended = true,
                None => {
                    *entry = Some(WindowWaitEntry {
                        run_id: run_id.to_owned(),
                        opened: false,
                        ended: true,
                    });
                }
                Some(_) => {}
            }
            self.window_wait.1.notify_all();
        }
        let mut owner = self
            .unload_owner
            .lock()
            .unwrap_or_else(PoisonError::into_inner);
        if owner.as_deref() == Some(run_id) {
            *owner = None;
            true
        } else {
            false
        }
    }

    fn unload_armed_for(&self, run_id: &str) -> bool {
        self.unload_owner
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .as_deref()
            == Some(run_id)
    }

    /// Number of window create/destroy operations performed (diagnostics).
    pub fn window_operations(&self) -> u64 {
        self.window_operations.load(Ordering::SeqCst)
    }

    /// Shows the existing main window or creates exactly one new one.
    pub fn show_main_window<R: Runtime>(&self, app: &AppHandle<R>) {
        let handle = app.clone();
        queue_on_main_thread(app, move || {
            let controller = handle.state::<LifecycleController>();
            if let Some(window) = handle.get_webview_window(MAIN_WINDOW) {
                #[cfg(desktop)]
                let _ = window.unminimize();
                let _ = window.show();
                let _ = window.set_focus();
                return;
            }
            let Some(config) = handle
                .config()
                .app
                .windows
                .iter()
                .find(|w| w.label == MAIN_WINDOW)
                .cloned()
            else {
                return;
            };
            let Ok(builder) = WebviewWindowBuilder::from_config(&handle, &config) else {
                return;
            };
            // The interface's ground and theme from the first frame (look.rs).
            let look = match handle.try_state::<crate::state::AppState>() {
                Some(state) => {
                    let settings = state.settings();
                    look::first_look(
                        settings.theme,
                        settings.language.as_str(),
                        look::system_dark(),
                    )
                }
                None => look::first_look(Default::default(), "en", look::system_dark()),
            };
            let dev = cfg!(debug_assertions)
                .then(|| handle.config().build.dev_url.clone())
                .flatten();
            let mut builder = builder
                .initialization_script(look.script)
                .theme(look.window)
                // The window holds every command and the app's events: it
                // shows our pages only. Links go out through the commands,
                // never by the page navigating away (a catalog author's link).
                .on_navigation(move |url| {
                    let ok = own_page(url, dev.as_ref());
                    if !ok {
                        eprintln!(
                            "main window: refused {}://{}",
                            url.scheme(),
                            url.host_str().unwrap_or_default()
                        );
                    }
                    ok
                })
                .on_new_window(|_, _| tauri::webview::NewWindowResponse::Deny);
            if let Some(ground) = look.ground {
                builder = builder.background_color(ground);
            }
            // Where the player left it; the first time sized to the screen, centered.
            #[cfg(desktop)]
            if let Some(place) = kept_place(&handle, MAIN_WINDOW) {
                builder = builder
                    .inner_size(place.width, place.height)
                    .position(place.x, place.y)
                    .maximized(place.maximized);
            } else if let Ok(Some(monitor)) = handle.primary_monitor() {
                let scale = monitor.scale_factor();
                let work = monitor.work_area().size.to_logical::<f64>(scale);
                let (width, height) = main_size(work.width, work.height);
                builder = builder.inner_size(width, height).center();
            }
            #[cfg(all(windows, feature = "fulltest"))]
            if let Some((arguments, folder)) = fulltest::browser_arguments() {
                builder = builder
                    .additional_browser_args(&arguments)
                    .data_directory(folder);
            }
            #[cfg(all(not(windows), desktop, feature = "fulltest"))]
            if let Some(script) = fulltest::bridge::script() {
                builder = builder.initialization_script(script);
            }
            let opening = crate::watchdog::busy(crate::watchdog::Work::Window(MAIN_WINDOW));
            let built = builder.build();
            drop(opening);
            if let Ok(window) = built {
                controller.window_operations.fetch_add(1, Ordering::SeqCst);
                let _ = window.set_focus();
            }
        });
    }

    /// Shows the console window, creating it on first use, where the player left it
    /// It loads the same packaged UI, which renders the console for this
    /// window label. `focus` is false when the game's start opens it: the game's window
    /// comes first.
    pub fn show_console_window<R: Runtime>(&self, app: &AppHandle<R>, focus: bool) {
        let handle = app.clone();
        queue_on_main_thread(app, move || {
            if let Some(window) = handle.get_webview_window(CONSOLE_WINDOW) {
                if focus {
                    #[cfg(desktop)]
                    let _ = window.unminimize();
                    let _ = window.show();
                    let _ = window.set_focus();
                }
                return;
            }
            let language = handle
                .try_state::<crate::state::AppState>()
                .map(|s| s.settings().language)
                .unwrap_or_default();
            let place = kept_place(&handle, CONSOLE_WINDOW);
            // A phone sets nothing more on it.
            #[cfg_attr(not(desktop), allow(unused_mut))]
            let mut builder = WebviewWindowBuilder::new(
                &handle,
                CONSOLE_WINDOW,
                WebviewUrl::App("index.html".into()),
            )
            .title(crate::i18n::t(language.as_str(), "dialogs.consoleTitle"))
            .inner_size(980.0, 620.0)
            .min_inner_size(window_place::MIN_WIDTH, window_place::MIN_HEIGHT);
            // A phone has no console window; the builder there cannot hold the focus back.
            #[cfg(desktop)]
            {
                builder = builder.focused(focus);
                if let Some(place) = place {
                    builder = builder
                        .inner_size(place.width, place.height)
                        .position(place.x, place.y)
                        .maximized(place.maximized);
                }
            }
            #[cfg(not(desktop))]
            let _ = place;
            let opening = crate::watchdog::busy(crate::watchdog::Work::Window(CONSOLE_WINDOW));
            let built = builder.build();
            drop(opening);
            if let Ok(window) = built
                && focus
            {
                let _ = window.set_focus();
            }
        });
    }

    /// The main or console window moved, changed size or was maximized: its place is
    /// kept for when it closes. Minimized, nothing changes; maximized, the place
    /// it had before stays, marked maximized.
    pub fn window_moved<R: Runtime>(&self, window: &tauri::Window<R>) {
        let Some(kept) = self.place_of(window.label()) else {
            return;
        };
        if window.is_minimized().unwrap_or(true) {
            return;
        }
        let mut kept = kept.lock().unwrap_or_else(PoisonError::into_inner);
        if window.is_maximized().unwrap_or(false) {
            if let Some(place) = kept.as_mut() {
                place.maximized = true;
            }
            return;
        }
        let Ok(scale) = window.scale_factor() else {
            return;
        };
        let (Ok(corner), Ok(size)) = (window.outer_position(), window.inner_size()) else {
            return;
        };
        let corner = corner.to_logical::<f64>(scale);
        let size = size.to_logical::<f64>(scale);
        let place = window_place::Place {
            x: corner.x,
            y: corner.y,
            width: size.width,
            height: size.height,
            maximized: false,
        }
        .checked();
        if place.is_some() {
            *kept = place;
        }
    }

    /// The main or console window closed, or the launcher ends: its last place is
    /// written for the next one.
    pub fn window_closed<R: Runtime>(&self, app: &AppHandle<R>, label: &str) {
        let Some(kept) = self.place_of(label) else {
            return;
        };
        let place = *kept.lock().unwrap_or_else(PoisonError::into_inner);
        if let (Some(place), Some(file)) = (place, place_file(app, label)) {
            window_place::write(&file, place);
        }
    }

    fn place_of(&self, label: &str) -> Option<&Mutex<Option<window_place::Place>>> {
        match label {
            MAIN_WINDOW => Some(&self.main_place),
            CONSOLE_WINDOW => Some(&self.console_place),
            _ => None,
        }
    }

    /// The user closed the main window. Without a run to supervise the launcher
    /// is ending, so the console closes too instead of keeping the process alive.
    pub fn main_window_closed<R: Runtime>(&self, app: &AppHandle<R>, supervising: bool) {
        if supervising || self.quit_intended() {
            return;
        }
        if let Some(console) = app.get_webview_window(CONSOLE_WINDOW) {
            let _ = console.destroy();
        }
        // A sign-in window left open would keep the launcher running.
        if let Some(account) = app.get_webview_window(crate::launcher_account::WINDOW) {
            let _ = account.destroy();
        }
        // So would the feed's player window.
        if let Some(player) = app.get_webview_window(crate::feed::player::WINDOW) {
            let _ = player.destroy();
        }
    }

    /// Destroys the main window if `run_id` still owns the unload. Runs on the main
    /// thread, where it is ordered with any restoration request.
    pub fn unload_main_window<R: Runtime>(&self, app: &AppHandle<R>, run_id: String) {
        let handle = app.clone();
        let _ = app.run_on_main_thread(move || {
            let controller = handle.state::<LifecycleController>();
            if !controller.unload_armed_for(&run_id) {
                return;
            }
            if let Some(window) = handle.get_webview_window(MAIN_WINDOW)
                && window.destroy().is_ok()
            {
                // Its page held the changes not saved; the next one holds none.
                controller.set_unsaved(false);
                controller.window_operations.fetch_add(1, Ordering::SeqCst);
            }
        });
    }

    /// Destroys the main window unconditionally (the user chose to keep the
    /// launcher in the background). Supervision continues.
    pub fn close_main_window<R: Runtime>(&self, app: &AppHandle<R>) {
        let handle = app.clone();
        let _ = app.run_on_main_thread(move || {
            if let Some(window) = handle.get_webview_window(MAIN_WINDOW)
                && window.destroy().is_ok()
            {
                let controller = handle.state::<LifecycleController>();
                controller.set_unsaved(false);
                controller.window_operations.fetch_add(1, Ordering::SeqCst);
            }
        });
    }

    /// Called when a supervised run ends: cancels any pending unload and ensures one
    /// window shows the result.
    pub fn restore_after_run<R: Runtime>(&self, app: &AppHandle<R>, run_id: &str) {
        self.disarm_unload(run_id);
        self.show_main_window(app);
    }
}

/// Whether the main window may show this address: the packaged pages
/// (`tauri://localhost`, or `http(s)://tauri.localhost` on Windows), a blank
/// page, and in a debug build the dev server.
fn own_page(url: &tauri::Url, dev: Option<&tauri::Url>) -> bool {
    match (url.scheme(), url.host_str()) {
        ("tauri", Some("localhost")) | ("http" | "https", Some("tauri.localhost")) => {
            url.port().is_none()
        }
        ("about", _) => url.as_str() == "about:blank",
        _ => dev.is_some_and(|dev| url.origin() == dev.origin()),
    }
}

#[cfg(test)]
mod tests {
    #[test]
    fn the_main_window_opens_sized_to_the_screen() {
        use super::main_size;
        // A 1080p screen at 100 % and 125 %, a laptop's 1366 × 768, a 1440p screen.
        assert_eq!(main_size(1920.0, 1040.0), (1536.0, 884.0));
        assert_eq!(main_size(1536.0, 824.0), (1229.0, 720.0));
        assert_eq!(main_size(1366.0, 728.0), (1100.0, 696.0));
        assert_eq!(main_size(2560.0, 1400.0), (1600.0, 1000.0));
        // A screen smaller than the window's smallest size keeps that size.
        assert_eq!(main_size(800.0, 500.0), (820.0, 560.0));
        assert_eq!(main_size(f64::NAN, 900.0), (1100.0, 720.0));
    }

    use super::*;

    #[test]
    fn what_the_tray_asked_waits_for_the_page_and_is_taken_once() {
        let controller = LifecycleController::new();
        assert!(!controller.take_tray_update());
        assert_eq!(controller.take_tray_quit(), None);
        controller.ask_from_tray(TrayAsk::Update);
        controller.ask_from_tray(TrayAsk::Quit { hosting: true });
        assert_eq!(controller.take_tray_quit(), Some(true));
        assert_eq!(controller.take_tray_quit(), None);
        assert!(controller.take_tray_update());
        assert!(!controller.take_tray_update());
    }

    #[test]
    fn unsaved_settings_are_told_and_taken_back() {
        let controller = LifecycleController::new();
        assert!(!controller.unsaved(), "nothing waits at the start");
        controller.set_unsaved(true);
        assert!(controller.unsaved());
        controller.set_unsaved(false);
        assert!(!controller.unsaved());
    }

    #[test]
    fn the_main_window_shows_our_pages_only() {
        let url = |s: &str| tauri::Url::parse(s).unwrap();
        let dev = url("http://localhost:1420");
        for ours in [
            "tauri://localhost/index.html",
            "http://tauri.localhost/",
            "https://tauri.localhost/#/mods",
            "about:blank",
        ] {
            assert!(own_page(&url(ours), None), "{ours}");
        }
        assert!(own_page(&url("http://localhost:1420/x"), Some(&dev)));
        for theirs in [
            "https://example.com/",
            "https://tauri.localhost.example.com/",
            "http://tauri.localhost:8080/",
            "tauri://elsewhere/",
            "http://localhost:1420/",
            "javascript:alert(1)",
            "file:///etc/passwd",
            "about:srcdoc",
        ] {
            assert!(!own_page(&url(theirs), None), "{theirs}");
        }
        assert!(!own_page(&url("http://localhost:1421/"), Some(&dev)));
    }

    #[test]
    fn close_policy() {
        use crate::storage::models::CloseWindow::{Ask, Quit, Tray};
        let ask = |hosting| CloseDecision::Ask { hosting };
        // close, tray, ask_when_hosting, hosting, running
        assert_eq!(close_decision(Ask, true, true, false, false), ask(false));
        assert_eq!(
            close_decision(Tray, true, true, false, false),
            CloseDecision::Keep
        );
        assert_eq!(
            close_decision(Quit, true, true, false, false),
            CloseDecision::Close
        );
        // A world open to friends asks every time until remembered.
        for close in [Ask, Tray, Quit] {
            for tray in [true, false] {
                assert_eq!(close_decision(close, tray, true, true, false), ask(true));
                assert_eq!(
                    close_decision(close, tray, false, true, false),
                    CloseDecision::Keep
                );
                // A game keeps the launcher, and never asks the first question.
                assert_eq!(
                    close_decision(close, tray, true, false, true),
                    CloseDecision::Keep
                );
            }
        }
        // Without a tray icon an idle close ends the launcher.
        for close in [Ask, Tray, Quit] {
            assert_eq!(
                close_decision(close, false, true, false, false),
                CloseDecision::Close
            );
        }
    }

    #[test]
    fn exit_policy() {
        assert_eq!(exit_decision(false, false), ExitDecision::Allow);
        assert_eq!(exit_decision(false, true), ExitDecision::Prevent);
        assert_eq!(exit_decision(true, true), ExitDecision::Allow);
        assert_eq!(exit_decision(true, false), ExitDecision::Allow);
    }

    #[test]
    fn delayed_unload_is_invalidated_by_run_end() {
        let controller = LifecycleController::new();
        controller.arm_unload("run-1");
        assert!(controller.unload_armed_for("run-1"));
        assert!(controller.disarm_unload("run-1"));
        assert!(!controller.unload_armed_for("run-1"));
        assert!(!controller.disarm_unload("run-1"));
    }

    #[test]
    fn a_new_run_does_not_inherit_an_old_unload() {
        let controller = LifecycleController::new();
        controller.arm_unload("run-1");
        controller.arm_unload("run-2");
        assert!(!controller.unload_armed_for("run-1"));
        assert!(!controller.disarm_unload("run-1"));
        assert!(controller.unload_armed_for("run-2"));
    }

    #[test]
    fn quit_intent_is_sticky() {
        let controller = LifecycleController::new();
        assert!(!controller.quit_intended());
        controller.set_quit_intent();
        assert!(controller.quit_intended());
    }

    #[test]
    fn window_wait_preserves_early_open_and_wakes_on_open_or_exit() {
        let controller = LifecycleController::new();
        // Open signal arriving before arm_unload is preserved.
        controller.notify_window_opened("run-1");
        controller.arm_unload("run-1");
        assert_eq!(
            controller.wait_window_event("run-1", Duration::from_millis(5)),
            WindowWaitStatus::Opened
        );
        // Exit wakes wait_window_event and wait_while_active immediately.
        controller.arm_unload("run-2");
        assert_eq!(
            controller.wait_window_event("run-2", Duration::from_millis(1)),
            WindowWaitStatus::Timeout
        );
        controller.disarm_unload("run-2");
        assert_eq!(
            controller.wait_window_event("run-2", Duration::from_secs(5)),
            WindowWaitStatus::Ended
        );
        assert!(!controller.wait_while_active("run-2", Duration::from_secs(5)));
        // A newer run supersedes an older waiter.
        controller.arm_unload("run-3");
        controller.arm_unload("run-4");
        assert_eq!(
            controller.wait_window_event("run-3", Duration::from_secs(5)),
            WindowWaitStatus::Ended
        );
        assert!(controller.wait_while_active("run-4", Duration::from_millis(5)));
    }
}
