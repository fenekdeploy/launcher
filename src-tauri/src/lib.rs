//! Rust core of the launcher. It owns all privileged work: networking, credentials,
//! disk access and child processes. The webview only renders state and sends typed
//! requests through `commands`.
//!
//! Module layout follows.

pub mod account_sync;
pub mod achievements;
pub mod advancements;
pub mod app_menu;
pub mod app_place;
pub mod appearance;
pub mod auth;
pub mod autostart;
pub mod backup;
pub mod bisect;
pub mod broken_drivers;
pub mod catalog;
pub mod clicked;
pub mod clipboard;
pub mod commands;
pub mod compat;
pub mod connectivity;
pub mod console;
pub mod data_place;
pub mod diagnostics;
pub mod discord;
pub mod download;
pub mod dropped;
pub mod duplicate;
pub mod duty;
pub mod earn;
pub mod error;
pub mod external;
pub mod feed;
pub mod fenek;
pub mod file_dialog;
pub mod filming;
pub mod frames;
pub mod friends;
pub mod gallery;
pub mod game_licenses;
pub mod game_settings;
pub mod gamepad;
pub mod gpu;
pub mod graphics;
pub mod guard;
pub mod help_guide;
pub mod i18n;
pub mod icons;
pub mod install;
pub mod instance_link;
pub mod jar_mods;
pub mod journal;
#[cfg(all(debug_assertions, target_os = "android"))]
mod lab_ticks;
#[cfg(any(test, all(debug_assertions, target_os = "android")))]
mod lab_tunnel;
pub mod launch;
pub mod launcher_account;
pub mod leave;
pub mod lifecycle;
pub mod loader;
pub mod location;
pub mod log_share;
pub mod mc_friends;
pub mod mc_skin;
pub mod mirror;
pub mod mod_keys;
pub mod mods;
pub mod monitor;
pub mod net;
pub mod nick;
pub mod opened;
pub mod parental;
pub mod pc_driver;
pub mod pc_fps;
pub mod phone_engine;
pub mod phone_fps;
pub mod phone_mesa;
pub mod phone_mod_libraries;
pub mod phone_natives;
pub mod phone_pace;
pub mod phone_resolution;
pub mod phone_shaders;
pub mod phone_vulkan;
pub mod phone_webview;
pub mod play_history;
pub mod public_mirror;
pub mod quests;
pub mod reports;
pub mod reset;
pub mod retina;
pub mod reviews;
pub mod routes;
pub mod rtx;
pub mod runtime;
pub mod sandbox;
pub mod secrets;
pub mod server_status;
pub mod setup_choices;
pub mod shelf;
pub mod shortcut;
pub mod shots;
pub mod signed_data;
pub mod site_link;
pub mod skins;
pub mod skins_create;
pub mod skins_ease;
pub mod skins_import;
pub mod skins_mod;
pub mod smooth;
pub mod smooth_plan;
pub mod space;
pub mod start_tips;
pub mod state;
pub mod stats;
#[cfg(target_os = "android")]
pub mod stay;
pub mod steam;
pub mod steps;
pub mod still_blocks;
pub mod storage;
pub mod switches;
pub mod sync;
pub mod system_locale;
#[cfg(all(test, unix))]
mod test_script;
pub mod touch_import;
pub mod touch_layout;
pub mod traffic;
pub mod transfer;
pub mod tray;
pub mod tunnel;
pub mod uninstall_ask;
pub mod uninstall_help;
pub mod update;
pub mod validation;
pub mod voice;
pub mod watchdog;
pub mod webkit_env;
#[cfg(any(windows, test))]
pub mod webview_gone;
pub mod worlds;

use std::path::PathBuf;
use std::sync::Arc;

use tauri::{Emitter, Manager, RunEvent};

use auth::service::{AccountHost, AuthService};
use error::{ErrorCode, LauncherError, LauncherResult};
use lifecycle::{ExitDecision, LifecycleController, RunHandles};
use state::dto::AuthStatus;
use state::dto::BackendEvent;
use state::{AppState, EventSink};
use storage::models::{AccountsFile, OperationKind};
use storage::paths::DataRoot;
use validation::MemoryPolicy;

/// Debug builds may relocate DATA_ROOT for tests and demonstrations. Release builds
/// ignore this variable; they choose the folder as described in [`location`].
pub const DEV_DATA_ROOT_ENV: &str = "LAUNCHER_DATA_ROOT";

/// The player's last advancement or quest done in `run_id`, in their Discord
/// status for a while; the caller checked they chose so.
fn show_advancement(handle: &tauri::AppHandle, run_id: &str, title: &str) {
    let state = handle.state::<AppState>();
    let presence = Arc::clone(&handle.state::<Arc<discord::Presence>>());
    presence.advancement_made(run_id, title);
    presence.refresh(&state);
    // The line goes once its time is over.
    let handle = handle.clone();
    std::thread::spawn(move || {
        std::thread::sleep(discord::ADVANCEMENT_SHOWN + std::time::Duration::from_secs(1));
        let state = handle.state::<AppState>();
        handle.state::<Arc<discord::Presence>>().refresh(&state);
    });
}

/// Shows a clickable OS notification when background review polling finds new replies,
/// respecting `chat_notifications`, Do Not Disturb, and window focus (if the launcher is
/// already in front, the in-app banner and menu badge notify the player instead).
fn notify_review_replies<R: tauri::Runtime>(
    app: &tauri::AppHandle<R>,
    outcome: &reviews::PollOutcome,
) {
    use tauri_plugin_notification::NotificationExt as _;
    let settings = app.state::<AppState>().settings();
    if !settings.chat_notifications {
        return;
    }
    if app
        .state::<Arc<friends::Friends>>()
        .view()
        .status
        .as_deref()
        == Some("dnd")
    {
        return;
    }
    if lifecycle::main_window_in_front(app) || !lifecycle::can_notify() {
        return;
    }
    let Some(newest) = outcome.fresh_replies.first() else {
        return;
    };
    let count = u64::try_from(outcome.unseen.max(outcome.fresh_replies.len())).unwrap_or(1);
    let title = i18n::fmt(
        settings.language.as_str(),
        "nav.newAnswers",
        &[("count", i18n::Arg::Number(count))],
    );
    let title = if title.is_empty() {
        "Fenek Launcher".to_owned()
    } else {
        title
    };
    let body: String = newest
        .reply
        .chars()
        .map(|c| if c.is_control() { ' ' } else { c })
        .take(160)
        .collect::<String>()
        .trim()
        .to_owned();
    let _ = app
        .notification()
        .builder()
        .title(title)
        .body(body)
        .extra(clicked::KEY, clicked::Target::Reviews.extra())
        .show();
}

struct TauriSink(tauri::AppHandle);

impl EventSink for TauriSink {
    fn emit(&self, event: &BackendEvent) {
        // Delivery to a webview is best-effort; the snapshot stays authoritative.
        let _ = self.0.emit(event.name(), event.payload());
    }
}

/// Gives the install service access to the managed application state.
struct TauriStateAccess(tauri::AppHandle);

impl install::service::StateAccess for TauriStateAccess {
    fn app_state(&self) -> &AppState {
        self.0.state::<AppState>().inner()
    }

    fn prepare_instance<'a>(
        &'a self,
        ctx: install::service::PrepareContext<'a>,
    ) -> install::service::BoxFuture<
        'a,
        error::LauncherResult<Option<install::service::PreparedInstance>>,
    > {
        Box::pin(commands::run_pending_setup(&self.0, ctx))
    }

    fn look_at_connection(&self) -> install::service::BoxFuture<'_, ()> {
        Box::pin(async {
            if let Some(monitor) = self.0.try_state::<Arc<connectivity::Monitor>>() {
                monitor.look(self.app_state()).await;
            }
        })
    }

    /// A job that finished in the background brings back one window with its
    /// result, unless the user chose cancel-and-quit.
    fn operation_finished(&self) {
        // A failed download may mean the connection is gone: check it now.
        if let Some(monitor) = self.0.try_state::<Arc<connectivity::Monitor>>() {
            monitor.check_soon();
        }
        let controller = self.0.state::<LifecycleController>();
        if !controller.quit_intended()
            && self.0.get_webview_window(lifecycle::MAIN_WINDOW).is_none()
        {
            controller.show_main_window(&self.0);
        }
    }

    fn launch_after_install(&self, instance_id: storage::paths::InstanceId) {
        let app = self.0.clone();
        tauri::async_runtime::spawn(async move {
            let Some(launcher_state) = app.try_state::<commands::Launcher>() else {
                return;
            };
            let Ok(launcher) = launcher_state.get() else {
                return;
            };
            let state = app.state::<AppState>();
            if let Some(root) = state.data_root() {
                if let Some(mods_state) = app.try_state::<Arc<mods::Mods>>() {
                    // As Play checks: mods still being put in, a friend's file being
                    // checked, a file the catalog blocks.
                    let checked = match mods_state.content.ensure_idle(instance_id) {
                        Ok(()) => {
                            mods::held::check_before_launch(
                                &mods_state.client,
                                &root,
                                instance_id,
                                parental::shared().has_pin(),
                            )
                            .await
                        }
                        Err(err) => Err(err),
                    };
                    let checked = match checked {
                        Ok(()) => {
                            commands::harmful_before_launch(&state, mods_state.inner(), instance_id)
                                .await
                        }
                        Err(err) => Err(err),
                    };
                    if let Err(err) = checked {
                        state
                            .console()
                            .warn(format!("Auto-launch after update skipped: {}", err.message));
                        return;
                    }
                } else if parental::shared().has_pin()
                    && mods::held::in_installation(&root, instance_id)
                {
                    let err = mods::held::parental_waits();
                    state
                        .console()
                        .warn(format!("Auto-launch after update skipped: {}", err.message));
                    return;
                }
            }
            let mode = launcher.mode_for(instance_id);
            let req = uuid::Uuid::new_v4().to_string();
            if let Err(err) = launcher
                .launch_from(&req, instance_id, mode, None, None, None)
                .await
            {
                state
                    .console()
                    .warn(format!("Auto-launch after update skipped: {}", err.message));
            }
        });
    }
}

/// Drives the main window around game runs exactly like the lifecycle harness.
struct TauriLaunchHost(tauri::AppHandle);

impl install::service::StateAccess for TauriLaunchHost {
    fn app_state(&self) -> &AppState {
        self.0.state::<AppState>().inner()
    }
}

/// Computes and sends the current running game's legacy playing text and structured
/// rich presence activity (with opt-in public server sharing) to the friends service.
pub(crate) fn refresh_friends_presence<R: tauri::Runtime>(handle: &tauri::AppHandle<R>) {
    let Some(friends_state) = handle.try_state::<Arc<friends::Friends>>() else {
        return;
    };
    let friends = Arc::clone(&friends_state);
    let state = handle.state::<AppState>();
    let payload = state
        .current_run()
        .filter(|r| {
            r.probe.is_none()
                && !matches!(
                    r.state,
                    state::dto::RunState::Exited
                        | state::dto::RunState::Failed
                        | state::dto::RunState::Cancelled
                        | state::dto::RunState::Stopped
                )
        })
        .and_then(|run| {
            let instance = state.instance(run.instance_id?)?;
            let playing = friends::playing_text(&instance);
            let server = state
                .settings()
                .friends_share_server
                .then_some(run.server.as_deref())
                .flatten();
            let activity = friends::playing_activity(&instance, server);
            Some((playing, activity))
        });
    let app = handle.clone();
    tauri::async_runtime::spawn(async move {
        match payload {
            Some((playing, activity)) => {
                friends
                    .set_playing(&app, Some(playing), Some(activity))
                    .await;
            }
            None => {
                friends.set_playing(&app, None, None).await;
            }
        }
    });
}

impl launch::service::LaunchHost for TauriLaunchHost {
    fn open_for_game(&self, request: &sandbox::links::Request) {
        use tauri_plugin_opener::OpenerExt;
        // A failure is the system's: the game goes on either way.
        let _ = match request {
            sandbox::links::Request::Link(url) => self
                .0
                .opener()
                .open_url(url.as_str(), None::<&str>)
                .map_err(|_| ()),
            // Never a link, only revealed on macOS (the folder may be a bundle the game
            // wrote) and only by the file manager on Linux.
            sandbox::links::Request::Folder(path) => commands::show_folder(&self.0, path, true)
                .map(|_| ())
                .map_err(|_| ()),
        };
    }
    fn store_handle(&self, run_id: &str, supervised: lifecycle::child::Supervised) {
        self.0.state::<RunHandles>().set(run_id, supervised);
    }
    fn clear_handle(&self, run_id: &str) {
        self.0.state::<RunHandles>().clear(run_id);
    }
    fn kill(&self, run_id: &str) -> bool {
        self.0.state::<RunHandles>().kill(run_id)
    }
    fn ask_to_close(&self, run_id: &str) -> Option<bool> {
        self.0.state::<RunHandles>().ask_to_close(run_id)
    }
    fn searching(&self, instance: storage::paths::InstanceId) -> bool {
        self.0.state::<Arc<bisect::Bisect>>().running(instance)
    }
    fn run_started(&self, run_id: &str) {
        let state = self.0.state::<AppState>();
        // A crash search's run is no game of the player's: the launcher
        // stays as it is and nobody is told.
        if state
            .current_run()
            .is_some_and(|r| r.run_id == run_id && r.probe.is_some())
        {
            return;
        }
        // "Open the console when the game starts": the console opens beside the
        // game without taking the focus from it.
        #[cfg(desktop)]
        if state
            .current_run()
            .filter(|r| r.run_id == run_id)
            .and_then(|r| r.instance_id)
            .and_then(|id| state.instance(id))
            .is_some_and(|instance| instance.open_console)
        {
            self.0
                .state::<LifecycleController>()
                .show_console_window(&self.0, false);
        }
        // Friends see what the player plays while the game runs (with opt-in server presence).
        refresh_friends_presence(&self.0);
        // The player's Discord status shows the game.
        self.0.state::<Arc<discord::Presence>>().refresh(&state);
        // The first game of a launcher installed by a creator's code
        //
        {
            let handle = self.0.clone();
            tauri::async_runtime::spawn(async move {
                let earn = Arc::clone(&handle.state::<Arc<earn::Earn>>());
                let accounts =
                    Arc::clone(&handle.state::<Arc<launcher_account::LauncherAccount>>());
                earn.tell_arrival(&handle.state::<AppState>(), &*accounts, earn::Arrival::Play)
                    .await;
            });
        }
        // On a phone the activity and its WebView stay behind the game's screen, and
        // Android keeps or ends them itself: a window taken down here leaves the page
        // running without its way back, so commands get no answer
        // The launcher stays as it is there.
        if cfg!(mobile) {
            return;
        }
        let labymod = state
            .current_run()
            .filter(|r| r.run_id == run_id)
            .and_then(|r| r.instance_id)
            .and_then(|id| state.instance(id))
            .and_then(|instance| instance.loader)
            .is_some_and(|loader| loader.kind == loader::LoaderKind::LabyMod);
        let after_window = match state.during_game_mode() {
            storage::models::DuringGameMode::UnloadAndReturn => AfterWindow::Unload,
            storage::models::DuringGameMode::KeepOpen => return,
            // LabyMod is watched to its end: what it started ends with it,
            // which needs the launcher, so it only steps aside. So is every game under
            // the parental control: its time is counted when it ends.
            storage::models::DuringGameMode::CloseLauncher
                if !labymod && !crate::parental::shared().has_pin() =>
            {
                AfterWindow::Close
            }
            storage::models::DuringGameMode::CloseLauncher => AfterWindow::Unload,
        };
        let controller = self.0.state::<LifecycleController>();
        match after_window {
            AfterWindow::Unload => controller.arm_unload(run_id),
            AfterWindow::Close => controller.begin_window_wait(run_id),
        }
        wait_for_game_window(self.0.clone(), run_id.to_owned(), after_window);
    }
    fn game_window_opened(&self, run_id: &str) {
        self.0
            .state::<LifecycleController>()
            .notify_window_opened(run_id);
    }
    fn process_exited(&self, run_id: &str) {
        self.0.state::<LifecycleController>().disarm_unload(run_id);
    }
    fn server_joined(&self, _run_id: &str) {
        let state = self.0.state::<AppState>();
        self.0.state::<Arc<discord::Presence>>().refresh(&state);
        refresh_friends_presence(&self.0);
    }
    fn advancement_made(&self, run_id: &str, title: &str) {
        show_advancement(&self.0, run_id, title);
    }
    fn run_finished(&self, run_id: &str) {
        self.0
            .state::<LifecycleController>()
            .restore_after_run(&self.0, run_id);
        let state = self.0.state::<AppState>();
        self.0.state::<Arc<discord::Presence>>().refresh(&state);
        let handle = self.0.clone();
        tauri::async_runtime::spawn(async move {
            let friends = Arc::clone(&handle.state::<Arc<friends::Friends>>());
            friends.set_playing(&handle, None, None).await;
        });
        // Back up the worlds the session changed, if switched on; a crash
        // search's run opened none.
        let instance = self
            .0
            .state::<AppState>()
            .snapshot()
            .last_run
            .filter(|r| r.run_id == run_id && r.probe.is_none())
            .and_then(|r| r.instance_id);
        if let Some(instance) = instance {
            let handle = self.0.clone();
            // A crashed game's copies are kept apart from the good ones.
            let crashed = self
                .0
                .state::<AppState>()
                .snapshot()
                .last_run
                .is_some_and(|r| r.run_id == run_id && r.diagnosis.is_some());
            std::thread::spawn(move || {
                backup::after_play(&handle.state::<AppState>(), instance, crashed);
            });
            // The check of "Smooth play"'s last step, and its next step.
            let handle = self.0.clone();
            tauri::async_runtime::spawn(async move {
                if commands::smooth_after_game(handle.clone(), instance, crashed)
                    .await
                    .is_err()
                {
                    handle
                        .state::<AppState>()
                        .console()
                        .warn("Smooth play: the next step waits for the next game");
                }
            });
            // The game ran well: the feed's card goes; "Put back as it was" stays a week.
            let state = self.0.state::<AppState>();
            let ran_well = state
                .snapshot()
                .last_run
                .is_some_and(|r| r.run_id == run_id && r.exit_code == Some(0));
            if ran_well && let Some(root) = state.data_root() {
                crate::mods::content::rollback::ran_well(&root, instance);
            }
            // Started by a Steam tile: the game ended well, so once nothing else
            // runs the launcher closes and Steam sees the game end. After a crash it stays
            // with the reason. The tile's mark goes with its game either way.
            let tile = instance_link::close_after_game();
            if ran_well && tile {
                let handle = self.0.clone();
                std::thread::spawn(move || {
                    // The world's backup started above finishes first; past five minutes
                    // of other work the launcher stays.
                    for _ in 0..150 {
                        std::thread::sleep(std::time::Duration::from_secs(2));
                        if !handle.state::<AppState>().activity().is_busy() {
                            handle.state::<LifecycleController>().set_quit_intent();
                            handle.exit(0);
                            return;
                        }
                    }
                });
            }
        }
    }
}

/// What the launcher does once the game window is on screen.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum AfterWindow {
    /// Default mode: destroy the webview while keeping supervision running.
    Unload,
    /// "Close the launcher after the game opens": quit once the window is up (or
    /// unload only while in a voice call, then quit when the call ends).
    Close,
}

/// Longest wait for the game window before the launcher unloads or closes anyway.
const WINDOW_WAIT_LIMIT: std::time::Duration = std::time::Duration::from_secs(60);
/// How often Windows checks for a visible top-level window in the game's process tree.
const WINDOW_POLL_INTERVAL: std::time::Duration = std::time::Duration::from_millis(250);
/// Brief settle time after the game window appears so it paints and takes focus before
/// the launcher window disappears.
const WINDOW_SETTLE_DELAY: std::time::Duration = std::time::Duration::from_millis(400);

/// Waits until the game shows a visible window (OS window check on Windows, live log
/// marker on all desktop platforms, or [`WINDOW_WAIT_LIMIT`] fallback), waits briefly
/// so the transition has no blank desktop gap, then unloads the main window or exits.
/// A game that exits first wakes the waiter immediately and keeps the launcher open.
fn wait_for_game_window(handle: tauri::AppHandle, run_id: String, action: AfterWindow) {
    std::thread::spawn(move || {
        let started = std::time::Instant::now();
        let still_running = || {
            handle
                .state::<AppState>()
                .current_run()
                .is_some_and(|r| r.run_id == run_id && r.state == state::dto::RunState::Running)
        };
        let mut window_up = false;
        while still_running() {
            if cfg!(windows)
                && handle
                    .state::<RunHandles>()
                    .pid(&run_id)
                    .is_some_and(lifecycle::close::has_visible_window_in_tree)
            {
                handle
                    .state::<AppState>()
                    .update_run(&run_id, |run| run.window_opened = true);
                window_up = true;
                break;
            }
            if started.elapsed() >= WINDOW_WAIT_LIMIT {
                break;
            }
            let remaining = WINDOW_WAIT_LIMIT.saturating_sub(started.elapsed());
            let step = WINDOW_POLL_INTERVAL.min(remaining);
            match handle
                .state::<LifecycleController>()
                .wait_window_event(&run_id, step)
            {
                lifecycle::WindowWaitStatus::Opened => {
                    window_up = true;
                    break;
                }
                lifecycle::WindowWaitStatus::Ended => return,
                lifecycle::WindowWaitStatus::Timeout => {}
            }
        }
        if !still_running() {
            return;
        }
        if window_up {
            // Respect the survival floor so an instant post-log crash does not flicker the
            // launcher window, and give the game window a moment to render its first frame.
            let min_wait = lifecycle::SURVIVAL_INTERVAL.saturating_sub(started.elapsed());
            let settle = WINDOW_SETTLE_DELAY.max(min_wait);
            if !handle
                .state::<LifecycleController>()
                .wait_while_active(&run_id, settle)
                || !still_running()
            {
                return;
            }
        }
        match action {
            AfterWindow::Unload => {
                handle
                    .state::<LifecycleController>()
                    .unload_main_window(&handle, run_id);
            }
            AfterWindow::Close => {
                // A call, a room this computer hosts or plays in, or a world
                // opened for friends ends with the launcher: it only steps aside.
                let in_call = || {
                    if handle.state::<Arc<worlds::app::Worlds>>().busy() {
                        return true;
                    }
                    let voice = Arc::clone(&handle.state::<Arc<voice::call::Voice>>());
                    tauri::async_runtime::block_on(voice.room()).is_some()
                };
                let mut window_gone = false;
                loop {
                    if !still_running() {
                        return;
                    }
                    if in_call() {
                        if !window_gone {
                            window_gone = true;
                            let controller = handle.state::<LifecycleController>();
                            controller.arm_unload(&run_id);
                            controller.unload_main_window(&handle, run_id.clone());
                        }
                        if !handle
                            .state::<LifecycleController>()
                            .wait_while_active(&run_id, std::time::Duration::from_millis(500))
                        {
                            return;
                        }
                        continue;
                    }
                    handle
                        .state::<AppState>()
                        .console()
                        .info("The game is running; the launcher closes as set in Settings");
                    handle.state::<LifecycleController>().set_quit_intent();
                    handle.exit(0);
                    return;
                }
            }
        }
    });
}

struct TauriAccountHost(tauri::AppHandle);

impl AccountHost for TauriAccountHost {
    fn auth_status(&self) -> AuthStatus {
        self.0.state::<AppState>().auth_status()
    }
    fn set_auth_status(&self, status: AuthStatus) {
        self.0.state::<AppState>().set_auth_status(status);
        tray::nudge_stay();
    }
    fn accounts_file(&self) -> AccountsFile {
        self.0.state::<AppState>().accounts_file()
    }
    fn update_accounts_file(
        &self,
        change: Box<dyn FnOnce(&mut AccountsFile) + Send + '_>,
    ) -> LauncherResult<()> {
        self.0.state::<AppState>().update_accounts_file(change)
    }
    fn launch_owns_account(&self) -> bool {
        self.0
            .state::<AppState>()
            .activity()
            .current()
            .is_some_and(|a| a.kind == OperationKind::Launch)
    }
    fn sign_in_failed(&self, code: crate::error::ErrorCode) {
        stats::note(
            &self.0.state::<AppState>(),
            &stats::Note::Error {
                section: stats::Section::Account,
                code,
            },
        );
        if let Some(root) = self.0.state::<AppState>().data_root() {
            uninstall_help::keep_sign_in_problem(&root, code);
        }
    }
    fn language(&self) -> String {
        self.0
            .state::<AppState>()
            .settings()
            .language
            .as_str()
            .to_owned()
    }
    fn bring_to_front(&self) {
        #[cfg(not(target_os = "android"))]
        if let Some(main) = self.0.get_webview_window("main") {
            let _ = main.unminimize();
            let _ = main.set_focus();
        }
    }
}

fn create_auth_service(
    handle: &tauri::AppHandle,
) -> Result<AuthService, Box<dyn std::error::Error>> {
    let http = auth::http::AuthHttp::production(&handle.package_info().version.to_string())
        .map_err(|e| e.message)?;
    let opener_handle = handle.clone();
    Ok(AuthService::new(
        http,
        auth::client_id::build_time_client_id(),
        Arc::new(TauriAccountHost(handle.clone())),
        Box::new(move |url: &str| {
            use tauri_plugin_opener::OpenerExt;
            let url = external::check_allowed(url)?;
            tray::ensure_stay_now_blocking(&opener_handle);
            opener_handle
                .opener()
                .open_url(url.as_str(), None::<&str>)
                .map_err(|_| LauncherError::internal("Couldn’t open your browser."))
        }),
        auth::vault::system_store(),
    ))
}

fn resolve_data_root(app: &tauri::AppHandle) -> LauncherResult<DataRoot> {
    if cfg!(debug_assertions)
        && let Some(path) = std::env::var_os(DEV_DATA_ROOT_ENV)
    {
        return DataRoot::new(PathBuf::from(path));
    }
    let location = app.state::<commands::Location>();
    let current = location.current()?;
    location::prepare(&current, &current.path)?;
    DataRoot::new(current.path)
}

/// Where the data folder is and how it was chosen.
fn resolve_location(app: &tauri::AppHandle) -> LauncherResult<location::DataLocation> {
    let unavailable = || {
        LauncherError::new(
            ErrorCode::UnsupportedDataPath,
            "The operating system didn’t provide an app data folder for this user.",
        )
    };
    let default = app.path().app_local_data_dir().map_err(|_| unavailable())?;
    let config = app.path().app_config_dir().map_err(|_| unavailable())?;
    let found = location::resolve(
        location::launcher_folder().as_deref(),
        &config,
        default.clone(),
    );
    Ok(location::settle(found, &default))
}

/// Creates state and services; any failure stops the launcher before a window opens.
/// The main screen's scale, for "Full screen sharpness" on Windows: the screen
/// GLFW and SDL open a full-screen game on.
fn note_screen_scale<R: tauri::Runtime>(app: &tauri::AppHandle<R>) {
    if let Ok(Some(monitor)) = app.primary_monitor() {
        retina::note_screen_scale(monitor.scale_factor());
    }
}

fn setup(app: &mut tauri::App) -> Result<(), Box<dyn std::error::Error>> {
    // The full test's own build on macOS and Linux (lifecycle/fulltest.rs).
    #[cfg(all(not(windows), desktop, feature = "fulltest"))]
    lifecycle::fulltest::bridge::start(app.handle());
    // Before anything asks over HTTPS.
    #[cfg(target_os = "android")]
    let tls = android_tls::init();
    let handle = app.handle().clone();
    app.manage(
        commands::Location::new(resolve_location(&handle))
            .with_config_dir(handle.path().app_config_dir().ok()),
    );
    let data_root = resolve_data_root(&handle);
    // A new version that did not start goes back to the one before,
    // before its settings are read.
    let going_back = data_root
        .as_ref()
        .ok()
        .and_then(|root| update::at_start(&handle, root.path()));
    let state = AppState::initialize(
        data_root,
        app.package_info().version.to_string(),
        MemoryPolicy::detect(),
        Box::new(TauriSink(handle)),
    );
    // On a clean first start (no settings.json yet), preselect the OS's
    // preferred language so the welcome screen, RTL direction, and native
    // texts open in the user's language on Android, macOS, Linux, and Windows.
    // Explicit installer choices below still win on Windows.
    let first_start = state.settings_is_new();
    if first_start && let Some(language) = system_locale::initial_language() {
        state.apply_initial_language(language);
    }
    // What the Windows installer chose, before the window's first look
    // and before the statistics start.
    let choices_dir = setup_choices::folder(app.handle());
    let mut came_by = None;
    let installer_turned_stats_off = choices_dir
        .as_deref()
        .and_then(|dir| {
            let choices = setup_choices::read(dir)?;
            let applied = setup_choices::apply(&state, &choices);
            came_by = choices.invite;
            // Kept when the settings could not be saved: applied again next start.
            if applied.saved {
                match &came_by {
                    Some(code) => setup_choices::keep_invite(dir, code),
                    None => setup_choices::done(dir),
                }
            }
            Some(applied.stats_turned_off)
        })
        .unwrap_or(false);
    // Debug builds only: Firebase Test Lab (`LabPlay.kt`) leaves `files/lab-play`
    // alongside `install-choices.json`; keep statistics off even if config dir differs.
    #[cfg(debug_assertions)]
    let installer_turned_stats_off = installer_turned_stats_off
        || (commands::lab_play::is_pending(app.handle())
            && setup_choices::apply(
                &state,
                &setup_choices::Choices {
                    stats_off: true,
                    ..Default::default()
                },
            )
            .stats_turned_off);
    // The same for an AppImage by a friend's invite, at its first start alone: the
    // name stays.
    #[cfg(target_os = "linux")]
    if first_start {
        came_by = app_menu::own_appimage()
            .as_deref()
            .and_then(std::path::Path::file_name)
            .and_then(|name| setup_choices::invite_in_name(&name.to_string_lossy()));
        if let (Some(dir), Some(code)) = (&choices_dir, &came_by) {
            setup_choices::keep_invite(dir, code);
        }
    }
    // An AppImage keeps the name it was downloaded with: a creator's link put
    // their code in it.
    #[cfg(target_os = "linux")]
    if let Some(code) = app_menu::own_appimage()
        .as_deref()
        .and_then(std::path::Path::file_name)
        .and_then(|name| setup_choices::link_in_name(&name.to_string_lossy()))
    {
        let _ = state.edit_settings(|settings| {
            if settings.link_code.is_none() {
                settings.link_code = Some(code);
            }
        });
    }
    // A phone's APK from a short link's visit carries the link's code inside
    //
    #[cfg(target_os = "android")]
    if state.settings().link_code.is_none()
        && let Some(code) = std::fs::read_to_string("/proc/self/maps")
            .ok()
            .and_then(|maps| setup_choices::link_in_apk(&maps, &app.config().identifier))
    {
        let _ = state.edit_settings(|settings| {
            if settings.link_code.is_none() {
                settings.link_code = Some(code);
            }
        });
    }
    #[cfg(target_os = "linux")]
    if let Some(code) = app_menu::own_appimage()
        .as_deref()
        .and_then(std::path::Path::file_name)
        .and_then(|name| earn::creator_in_name(&name.to_string_lossy()))
    {
        let _ = state.edit_settings(|settings| {
            if settings.creator_code.is_none() {
                settings.creator_code = Some(code);
            }
        });
    }
    let version = app.package_info().version.to_string();
    journal::set_alert(state.settings().language.as_str(), &app.package_info().name);
    journal::set_stats(state.settings().stats);
    // The launcher's own log and failure records.
    // Counted once the statistics are up (below); an event before them is lost.
    let mut failed_install = None;
    if let Some(root) = state.data_root() {
        // Parental control's rules and lock.
        crate::parental::shared().load(&root);
        // The uninstaller's note that this folder was kept: the launcher is back.
        let _ = std::fs::remove_file(root.path().join(leave::KEPT_NOTE));
        let logs = root.logs_dir();
        if journal::begin(&logs, &version).is_some() {
            state
                .console()
                .warn("The launcher did not close normally last time; a record was kept");
        }
        state.console().attach_file(journal::LogFile::open(&logs));
        let warn_handle = app.handle().clone();
        console::set_warn_hook(move |line| {
            // A warning may come from another thread before the app state is managed.
            if let Some(state) = warn_handle.try_state::<AppState>() {
                state.console().warn(line);
            }
        });
        // Signs of life for the next start, and a launcher that stops answering.
        watchdog::start(app.handle().clone());
        #[cfg(all(debug_assertions, target_os = "android"))]
        lab_ticks::start(app.handle().clone(), logs.clone());
        #[cfg(all(debug_assertions, target_os = "android"))]
        lab_tunnel::start(logs.clone(), version.clone());
        // Whether installations offer zink here (stage 8): the phone's chip and
        // model come from the app's Kotlin side, so they are asked once off the main thread.
        #[cfg(target_os = "android")]
        std::thread::spawn(phone_mesa::remember_phone);
        #[cfg(target_os = "android")]
        if let Err(problem) = &tls {
            state.console().warn(problem);
        }
        if let Some(note) = going_back {
            state.console().warn(note.line);
            failed_install = note.why_not;
        }
        state.console().info(format!(
            "Launcher {version} started ({} {})",
            std::env::consts::OS,
            std::env::consts::ARCH
        ));
    }
    let metadata = match state.data_root() {
        Some(root) => Some(Arc::new(
            catalog::source::MetadataService::new(
                net::PublicClient::new(
                    net::SourcePolicy::MojangMetadata,
                    &app.package_info().version.to_string(),
                )
                .map_err(|e| e.message)?,
                root,
            )
            // The versions Mojang's list does not have, from our update
            // server.
            .with_extra(
                Box::new(
                    net::PublicClient::new(net::SourcePolicy::ExtraVersions, &version)
                        .map_err(|e| e.message)?,
                ),
                update::public_key(),
            ),
        )),
        None => None,
    };
    let source: Option<Arc<install::service::LiveSource>> = match &metadata {
        Some(metadata) => Some(Arc::new(
            install::service::LiveSource::new(Arc::clone(metadata), &version)
                .map_err(|e| e.message)?,
        )),
        None => None,
    };
    let installer = match &source {
        Some(source) => Some(Arc::new(install::service::InstallService::new(
            Arc::new(TauriStateAccess(app.handle().clone())),
            Arc::clone(source) as Arc<dyn install::service::PlanSource>,
            download::transport::HttpTransport::public(&version).map_err(|e| e.message)?,
            download::ExecutorConfig::patient(),
        ))),
        None => None,
    };
    // Links from the website wait here for the interface.
    app.manage(site_link::SiteLinks::default());
    if let Some(code) = came_by {
        app.state::<site_link::SiteLinks>().came_by(code);
    }
    app.manage(gallery::game::GameShots::default());
    app.manage(opened::Opened::default());
    app.manage(commands::Metadata(metadata.clone()));
    app.manage(commands::Sources(source.clone()));
    let queue = installer.clone();
    app.manage(commands::Installer(installer));
    // Counted traffic is written every few seconds.
    if let Some(root) = state.data_root() {
        tauri::async_runtime::spawn(async move {
            loop {
                tokio::time::sleep(std::time::Duration::from_secs(5)).await;
                let root = root.clone();
                let _ = tauri::async_runtime::spawn_blocking(move || traffic::flush(&root)).await;
            }
        });
    }
    // Backups of worlds deleted from an installation's page go after a week.
    if let Some(root) = state.data_root() {
        commands::saves::prune_later(root);
    }
    app.manage(state);
    // A WebView too old for the page leaves it white: a native screen says what to update.
    #[cfg(target_os = "android")]
    if app.state::<AppState>().data_root().is_some() {
        let handle = app.handle().clone();
        std::thread::spawn(move || phone_webview::check(handle));
    }
    // The tray icon, then the main window once the settings give its first look
    // (lifecycle::look). A start with the system opens only the tray.
    tray::start(app.handle());
    tray::watch_empty_world(app.handle());
    duty::watch(app.handle());
    worlds::rejoin::watch(app.handle());
    // A start from a website link shows the window with the link's page, and
    // honours none of its other arguments.
    let args: Vec<String> = std::env::args().collect();
    let tray_restart = app.state::<AppState>().data_root().is_some_and(|root| {
        update::staged::take_start_in_tray(
            root.path(),
            app.package_info().version.to_string().as_str(),
        )
    });
    // A restart the player asked for passes `--background` on from a start with the
    // system; its window shows.
    let shown_restart = app
        .state::<AppState>()
        .data_root()
        .is_some_and(|root| update::staged::take_start_shown(root.path()));
    let want_background =
        tray_restart || (!shown_restart && autostart::in_background(args.iter().cloned()));
    // A restart after an update carries the first start's arguments (Tauri starts the
    // new version with them): a link, a shortcut or a Steam tile did its work then, and
    // a tile's game must not start again.
    let args = if tray_restart || shown_restart {
        args[..args.len().min(1)].to_vec()
    } else {
        args
    };
    // A link refused, or an installation gone since its shortcut was made, still opens
    // the window: the launcher never runs on unseen.
    let open_anyway = |arrived: bool| {
        if !arrived {
            app.state::<LifecycleController>()
                .show_main_window(app.handle());
        }
    };
    if site_link::from_link(&args) {
        open_anyway(site_link::arrive(app.handle(), site_link::in_args(&args)));
    } else if let Some(play) = site_link::play_in_args(&args) {
        // A shortcut to play a server with its build.
        open_anyway(site_link::arrive(app.handle(), Some(play)));
    } else if let Some(start) = site_link::instance_in_args(&args) {
        // An installation's shortcut or Steam tile: from a tile the launcher
        // closes after the game, once the tile's installation is there to start.
        let steam = start.from == Some(instance_link::From::Steam.word());
        let arrived = site_link::arrive(app.handle(), Some(start));
        if steam && arrived {
            instance_link::mark_started_by_steam();
        }
        open_anyway(arrived);
    } else if let Some(tile) = site_link::launcher_tile_in_args(&args) {
        // The launcher's own Steam tile: the big screen.
        open_anyway(site_link::arrive(app.handle(), Some(tile)));
    } else if let Some(help) = site_link::help_in_args(&args) {
        // What the player answered in the uninstaller.
        open_anyway(site_link::arrive(app.handle(), Some(help)));
    } else if tray::available() && want_background {
        app.state::<AppState>().console().info(if tray_restart {
            "Restarted into the tray after installing a launcher update"
        } else {
            "Started with the system: only the tray icon is shown"
        });
        update::Updates::started_in_background(app.handle());
    } else {
        if want_background {
            app.state::<AppState>().console().warn(
                "Started in the background, but the tray icon could not be made: the window opens",
            );
        }
        app.state::<LifecycleController>()
            .show_main_window(app.handle());
    }
    // A launcher moved since points its start with the system at its new place; one
    // run from where it does not belong (a disk image, a quarantined copy) leaves the
    // start of the installed one alone.
    // Inside Flatpak the Background portal keeps the start itself: asking it again on
    // every start could ask the player again.
    if app.state::<AppState>().settings().start_with_system && !app_menu::is_flatpak() {
        tauri::async_runtime::spawn_blocking(|| {
            if app_place::place().is_none() {
                let _ = autostart::set(true);
            }
        });
    }
    // Downloads fall back to the mirror; its hosts show in the interface.
    {
        let routing = mirror::shared();
        let settings = app.state::<AppState>().settings();
        routing.set_mode(settings.download_source);
        public_mirror::shared().set_enabled(settings.public_mirrors);
        if let Some(root) = app.state::<AppState>().data_root() {
            public_mirror::load_country(&root);
        }
        let handle = app.handle().clone();
        let shown = std::sync::Mutex::new(Vec::<String>::new());
        let named = std::sync::atomic::AtomicBool::new(false);
        routing.on_change(move || {
            let state = handle.state::<AppState>();
            let now = mirror::shared().mirrored();
            let mut before = shown
                .lock()
                .unwrap_or_else(std::sync::PoisonError::into_inner);
            for host in now.iter().filter(|h| !before.contains(h)) {
                state.console().warn(format!(
                    "{host} is down or slower than the mirror; its downloads come from the mirror ({})",
                    mirror::MIRROR_HOST
                ));
            }
            for host in before.iter().filter(|h| !now.contains(h)) {
                state.console().info(format!("{host} is used again"));
            }
            *before = now;
            drop(before);
            // A public mirror serves files: said once each time it starts.
            let public = public_mirror::shared().in_use();
            if public && !named.swap(true, std::sync::atomic::Ordering::Relaxed) {
                state.console().info(format!(
                    "Some game files come from a public mirror ({})",
                    public_mirror::HOST
                ));
            } else if !public {
                named.store(false, std::sync::atomic::Ordering::Relaxed);
            }
            state.announce_runs();
        });
    }
    // Downloads go quieter while the game runs; «Downloads» says so. A
    // change may come while the app state is locked, so it is told later.
    {
        let handle = app.handle().clone();
        download::quiet::shared().on_change(move || {
            let handle = handle.clone();
            tauri::async_runtime::spawn(async move {
                handle.state::<AppState>().announce_runs();
            });
        });
    }
    // Anonymous statistics without IDs: a ping a day and the server
    // ads' counts, unless the player turned them off. Before the update
    // check below notes this version: a launcher that never ran before gets
    // its install week.
    {
        let stats = Arc::new(stats::Stats::new(Box::new(
            stats::Http::new(&version).map_err(|e| e.message)?,
        )));
        stats.init(&app.state::<AppState>());
        // Turned off in the installer: nothing from before is sent.
        if installer_turned_stats_off {
            stats.forget(&app.state::<AppState>());
            reports::forget_stats(&app.state::<AppState>());
        }
        stats::set_global(&stats);
        if let Some(word) = failed_install {
            update::count_failed_install(&app.state::<AppState>(), word);
        }
        // A start on SteamOS counts; nothing of the computer goes with it.
        {
            let handle = app.handle().clone();
            std::thread::spawn(move || {
                if steam::steamos() {
                    stats::deck(&handle.state::<AppState>(), stats::DeckStep::SteamOs);
                }
            });
        }
        // Achievements count some of the same words, on this computer only.
        let handle = app.handle().clone();
        achievements::start(
            app.state::<AppState>().data_root(),
            Box::new(move || {
                let _ = handle.emit(achievements::CHANGED, ());
            }),
        );
        app.manage(Arc::clone(&stats));
        let handle = app.handle().clone();
        tauri::async_runtime::spawn(async move {
            // Send today's ping shortly after startup (and pre-solve its PoW even if
            // offline) so quick exits and early crashes are still counted.
            tokio::time::sleep(std::time::Duration::from_secs(3)).await;
            stats.send_ping(&handle.state::<AppState>()).await;
            // Let the rest of the start settle before sending heavier usage/ad batches.
            tokio::time::sleep(std::time::Duration::from_secs(42)).await;
            loop {
                // Not while a game with "Smooth play" runs.
                handle.state::<AppState>().wait_until_loud().await;
                stats.send(&handle.state::<AppState>()).await;
                tokio::time::sleep(stats::EVERY).await;
            }
        });
    }
    // Launcher updates: notice a new version, then look for the next.
    {
        let updates = Arc::new(update::Updates::default());
        app.manage(Arc::clone(&updates));
        update::Updates::after_start(&app.state::<AppState>());
        let handle = app.handle().clone();
        tauri::async_runtime::spawn(async move {
            // Let the start settle (network check, catalog) first; a phone with a
            // downloaded update offers it almost at once.
            tokio::time::sleep(update::Updates::first_wait(&handle.state::<AppState>())).await;
            loop {
                handle.state::<AppState>().wait_until_loud().await;
                updates.look(&handle).await;
                update::refresh_skins_mod(&handle.state::<AppState>(), false).await;
                updates.rest().await;
            }
        });
    }
    // The ways to our servers: the kept list and choice at once, then
    // a newer list and a measurement of every way each hour, when the
    // network comes back and when the way in use keeps failing.
    {
        update::load_routes(&app.state::<AppState>());
        // Settings shows the way in use and why.
        let shown = app.handle().clone();
        routes::on_change(move || shown.state::<AppState>().announce_runs());
        let handle = app.handle().clone();
        tauri::async_runtime::spawn(async move {
            let mut measured: Option<std::time::Instant> = handle
                .state::<AppState>()
                .data_root()
                .filter(routes::probe::recently_measured)
                .map(|_| std::time::Instant::now());
            let initial_wait = if measured.is_some() {
                std::time::Duration::from_secs(20)
            } else {
                std::time::Duration::from_secs(3)
            };
            routes::probe::wait_or_timeout(initial_wait).await;
            let mut refreshed = false;
            let mut was_online = true;
            // The signed lists are asked in a task of their own, one at a time.
            let lists_running = Arc::new(std::sync::atomic::AtomicBool::new(false));
            loop {
                let state = handle.state::<AppState>();
                state.wait_until_loud().await;
                let online = !state.offline();
                let failing = routes::probe::failing();
                let reconnected = !was_online;
                let probe_due = measured.is_none_or(|t| t.elapsed() >= routes::probe::AGAIN_AFTER)
                    || failing
                    || routes::probe::asked()
                    || reconnected;
                let due = !refreshed || probe_due;
                was_online = online;
                if online && due {
                    if failing {
                        stats::route(&state, stats::RouteStep::Failing);
                    }
                    if probe_due {
                        update::measure_ways(&state).await;
                        measured = Some(std::time::Instant::now());
                    }
                    if !lists_running.swap(true, std::sync::atomic::Ordering::AcqRel) {
                        let lists = handle.clone();
                        let running = Arc::clone(&lists_running);
                        tauri::async_runtime::spawn(async move {
                            update::refresh_lists(
                                &lists.state::<AppState>(),
                                probe_due,
                                reconnected,
                            )
                            .await;
                            running.store(false, std::sync::atomic::Ordering::Release);
                        });
                    }
                    refreshed = true;
                }
                routes::probe::wait_or_timeout(std::time::Duration::from_secs(60)).await;
            }
        });
    }
    // Crash reports the player sends, and statistics they allowed.
    // After AppState is managed: the task below reads it at once.
    let reports = Arc::new(reports::Reports::new(Box::new(
        reports::HttpPoster::new(&version).map_err(|e| e.message)?,
    )));
    app.manage(Arc::clone(&reports));
    // Game log links.
    app.manage(Arc::new(log_share::LogShares::new()));
    {
        let handle = app.handle().clone();
        tauri::async_runtime::spawn(async move {
            // Failures of earlier sessions count once in the statistics; quiet ends
            // (OS restarts, normal Android background/swipe kills) are not launcher crashes.
            if let Some(root) = handle.state::<AppState>().data_root() {
                let state = handle.state::<AppState>();
                let logs = root.logs_dir();
                // Off: no earlier failure counts, now or once they are back on.
                if !state.settings().stats {
                    journal::settle_uncounted(&logs);
                }
                let mut counted = Vec::new();
                for failure in journal::failures(&logs).into_iter().filter(|f| !f.counted) {
                    if failure.quiet {
                        let _ = journal::update(&logs, &failure.id, |f| f.counted = true);
                        continue;
                    }
                    reports::count(
                        &state,
                        reports::Event {
                            source: "launcher".to_owned(),
                            kind: console::name(&failure.kind),
                            signature: failure.signature(),
                            launcher_version: failure.version.clone(),
                            os: failure.os.clone(),
                            game_version: String::new(),
                            loader: String::new(),
                            loader_version: String::new(),
                            analyzer_version: 0,
                            exit_code: None,
                        },
                    );
                    counted.push(failure.id.clone());
                }
                // Marked counted only once the counts are on disk: a launcher that ends
                // again before its next send, or could not write them, counts them at
                // the next start.
                if !counted.is_empty() && stats::keep(&state) {
                    for id in &counted {
                        let _ = journal::update(&logs, id, |f| f.counted = true);
                    }
                }
            }
            // Reports left from earlier sessions go soon after start.
            tokio::time::sleep(std::time::Duration::from_secs(20)).await;
            loop {
                handle.state::<AppState>().wait_until_loud().await;
                reports.flush(&handle.state::<AppState>()).await;
                reports.wait(std::time::Duration::from_secs(600)).await;
            }
        });
    }
    // The start page feed: asked only when the interface shows it,
    // and the favourite channels looked at when the player wants to be told
    // they went live.
    {
        let feed = Arc::new(feed::FeedService::new(&version).map_err(|e| e.message)?);
        app.manage(Arc::clone(&feed));
        tauri::async_runtime::spawn(feed::live::watch(app.handle().clone(), feed));
        tauri::async_runtime::spawn(feed::reminders::watch(app.handle().clone()));
    }
    // Server ads in the feed: asked only when the feed shows.
    app.manage(Arc::new(
        feed::ads::ServerAds::new(&version).map_err(|e| e.message)?,
    ));
    // The catalog of servers players add: asked only when it opens.
    app.manage(Arc::new(
        monitor::Monitor::new(&version).map_err(|e| e.message)?,
    ));
    // What players write to it, with the launcher account's token.
    app.manage(Arc::new(
        monitor::write::Writes::new(&version).map_err(|e| e.message)?,
    ));
    // The launcher account: check the saved sign-in once the start settles.
    let launcher_account = Arc::new(launcher_account::LauncherAccount::new(
        &version,
        auth::vault::system_store(),
    )?);
    app.manage(Arc::clone(&launcher_account));
    // The creator program: asked when the rail needs it.
    let earn = Arc::new(earn::Earn::new(Box::new(earn::Http::new(&version)?)));
    app.manage(Arc::clone(&earn));
    // A launcher installed by a creator's code tells of its install once the
    // start settles ( only while the statistics are on).
    {
        let handle = app.handle().clone();
        let accounts = Arc::clone(&launcher_account);
        tauri::async_runtime::spawn(async move {
            tokio::time::sleep(std::time::Duration::from_secs(20)).await;
            handle.state::<AppState>().wait_until_loud().await;
            earn.tell_arrival(
                &handle.state::<AppState>(),
                &*accounts,
                earn::Arrival::Install,
            )
            .await;
        });
    }
    // Reviews to the developers: sent only when the player presses
    // Send; those that could not go yet wait in the outbox. When the player has
    // an open review (`sent` or `read`), poll for replies every 30 min, and for a
    // second reply to one answered lately every 6 hours (zero network calls when
    // there is neither), and push updates to the UI / OS.
    {
        let reviews = Arc::new(reviews::Reviews::new(Box::new(reviews::Http::new(
            &version,
        )?)));
        app.manage(Arc::clone(&reviews));
        let accounts = Arc::clone(&launcher_account);
        let handle = app.handle().clone();
        tauri::async_runtime::spawn(async move {
            tokio::time::sleep(std::time::Duration::from_secs(30)).await;
            loop {
                handle.state::<AppState>().wait_until_loud().await;
                let state = handle.state::<AppState>();
                reviews.flush(&state, &*accounts).await;
                if let Some(outcome) = reviews.poll_answers(&state, &*accounts).await {
                    let _ = handle.emit_to(
                        lifecycle::MAIN_WINDOW,
                        reviews::UNSEEN_EVENT,
                        outcome.unseen,
                    );
                    if !outcome.fresh_replies.is_empty() {
                        notify_review_replies(&handle, &outcome);
                        let ids: Vec<i64> = outcome.fresh_replies.iter().map(|r| r.id).collect();
                        let _ = reviews.mark_notified(&state, &ids).await;
                    }
                }
                reviews.wait(std::time::Duration::from_secs(600)).await;
            }
        });
    }
    {
        let handle = app.handle().clone();
        tauri::async_runtime::spawn(async move {
            tokio::time::sleep(std::time::Duration::from_secs(5)).await;
            launcher_account.check(&handle.state::<AppState>()).await;
        });
    }
    // The mods catalog: search, projects and installing content.
    app.manage(Arc::new(mods::Mods::new(&version)?));
    app.manage(Arc::new(bisect::Bisect::default()));
    app.manage(Arc::new(transfer::app::Transfers::default()));
    // A computer listens at home for the phones it remembers, and a phone
    // takes the worlds that waited for the home network (stage 7).
    tauri::async_runtime::spawn(transfer::home_app::start_if_paired(app.handle().clone()));
    tauri::async_runtime::spawn(transfer::home_app::homeward(app.handle().clone()));
    // While a crash search is unfinished, only it changes that installation's
    // mods: its record on disk says so, even after a restart.
    {
        let handle = app.handle().clone();
        app.state::<Arc<mods::Mods>>()
            .content
            .set_searching(Box::new(move |id| {
                handle
                    .state::<AppState>()
                    .data_root()
                    .is_some_and(|root| bisect::unfinished(&root.instance_dir(id)))
            }));
    }
    // The running game in the player's Discord status.
    app.manage(discord::Presence::start());
    // A quest the player finished in a room this computer hosts, as an
    // advancement is shown, while their game runs.
    let handle = app.handle().clone();
    discord::on_quest_done(Box::new(move |title| {
        let state = handle.state::<AppState>();
        if !state.settings().discord_advancement {
            return;
        }
        if let Some(run) = state.current_run() {
            show_advancement(&handle, &run.run_id, title);
        }
    }));
    // Voice calls with friends: the call and the microphone check.
    app.manage(Arc::new(voice::call::Voice::default()));
    // Sync between the player's devices: off until the player turns it on.
    {
        let sync =
            Arc::new(account_sync::service::AccountSync::new(&version).map_err(|e| e.message)?);
        app.manage(Arc::clone(&sync));
        let handle = app.handle().clone();
        tauri::async_runtime::spawn(async move {
            tokio::time::sleep(std::time::Duration::from_secs(10)).await;
            sync.run(handle).await;
        });
    }
    // Friends and chats of the launcher account: one live connection.
    {
        let friends = Arc::new(friends::Friends::new(&version)?);
        app.manage(Arc::clone(&friends));
        let handle = app.handle().clone();
        tauri::async_runtime::spawn(async move {
            tokio::time::sleep(std::time::Duration::from_secs(6)).await;
            friends.run(handle).await;
        });
        // Screenshots to friends: the outbox served while any shot waits,
        // shots whose sender was away tried again.
        let shots = Arc::new(shots::service::Shots::default());
        app.manage(Arc::clone(&shots));
        let handle = app.handle().clone();
        tauri::async_runtime::spawn(async move {
            tokio::time::sleep(std::time::Duration::from_secs(15)).await;
            loop {
                shots.tick(&handle).await;
                tokio::time::sleep(std::time::Duration::from_secs(30)).await;
            }
        });
    }
    // The launcher account's skin and cape.
    app.manage(Arc::new(skins::Skins::new(&version)?));
    // Worlds with friends: hosting a room or being a guest in one.
    {
        let handle = app.handle().clone();
        let emit = Box::new(move |view: &worlds::app::WorldsView| {
            let _ = handle.emit(worlds::app::STATE_EVENT, view);
        });
        app.manage(Arc::new(worlds::app::Worlds::new(
            &version,
            app.state::<AppState>().data_root(),
            metadata.clone(),
            source.clone(),
            Arc::new(worlds::app::AccountToken(app.handle().clone())),
            emit,
        )?));
        // A click on a notification opens what it told about.
        clicked::listen(app.handle());
        // Told when a watched room's world opens.
        let worlds = Arc::clone(&app.state::<Arc<worlds::app::Worlds>>());
        tauri::async_runtime::spawn(worlds::watch::watch(
            app.handle().clone(),
            Arc::clone(&worlds),
        ));
        // The player's own game opened for friends follows the game.
        tauri::async_runtime::spawn(worlds::solo::watch(app.handle().clone(), worlds));
        // [Copy] and [To a friend] under the game's screenshot line ("Screenshot to a friend").
        tauri::async_runtime::spawn(gallery::game::watch(app.handle().clone()));
    }
    let auth = Arc::new(create_auth_service(app.handle())?);
    app.manage(Arc::clone(&auth));
    // Minecraft's own friends on the "Minecraft" tab: asks nothing until the
    // tab is opened.
    {
        let friends = Arc::new(mc_friends::McFriends::new(
            mc_friends::api::Api::production(&version)?,
            Arc::new(commands::mc_friends::TauriHost(app.handle().clone())),
        ));
        app.manage(Arc::clone(&friends));
        tauri::async_runtime::spawn(friends.run());
    }
    // The skin and cape in Minecraft itself: asks only when the Skins section does.
    app.manage(Arc::new(mc_skin::McSkin::new(
        mc_skin::api::Api::production(&version)?,
        Arc::new(commands::mc_skin::TauriHost(app.handle().clone())),
    )));
    // The nick in Minecraft: asks only when the nick window does.
    app.manage(Arc::new(nick::Nick::new(
        nick::api::Api::production(&version)?,
        Box::new(commands::nick::TauriHost(app.handle().clone())),
    )));
    // Fenek Skins' jars come from GitHub, never through the mirror.
    let skins_mod =
        download::transport::HttpTransport::origin_only(net::SourcePolicy::SkinsMod, &version)
            .map_err(|e| e.message)?;
    // Mesa for zink on a phone (stage 8): from the update server only, never mirrored.
    let phone_mesa =
        download::transport::HttpTransport::origin_only(net::SourcePolicy::PhoneMesa, &version)
            .map_err(|e| e.message)?;
    // Native patches for a phone's game: from the update server only, never mirrored.
    let phone_natives =
        download::transport::HttpTransport::origin_only(net::SourcePolicy::PhoneNatives, &version)
            .map_err(|e| e.message)?;
    let launcher = source.map(|source| {
        Arc::new(
            launch::service::LaunchService::new(
                Arc::new(TauriLaunchHost(app.handle().clone())),
                source as Arc<dyn install::service::PlanSource>,
                Arc::new(Arc::clone(&auth)),
                &version,
            )
            .with_skins_mod(skins_mod)
            .with_phone_mesa(phone_mesa)
            .with_phone_natives(phone_natives),
        )
    });
    // A game that outlived a previous launcher keeps everything blocked
    // until it exits.
    if let Some(launcher) = &launcher {
        launcher.watch_survivor();
    }
    // So does a world server, until it exits. Its tunnel ended with
    // the previous core, so no guest can reach it: it is asked to save and
    // stop through its RCON, never killed.
    if let Some(root) = app.state::<AppState>().data_root()
        && let Some(survivor) =
            worlds::host::watch_survivor(&root, app.state::<AppState>().activity())
    {
        let _ = std::thread::Builder::new()
            .name("world-survivor-stop".into())
            .spawn(move || worlds::host::stop_survivor(&survivor));
    }
    parental::clock::watch(app.handle().clone(), launcher.clone());
    app.manage(commands::Launcher(launcher));
    // Finish a pending sign-out or refresh the saved account in the background.
    let reconnect_auth = Arc::clone(&auth);
    tauri::async_runtime::spawn(async move { auth.restore().await });
    // Whether the internet can be reached; when it returns, accounts are checked
    // again and queued downloads resume.
    let monitor = Arc::new(
        connectivity::Monitor::new(connectivity::https_probe(
            net::PublicClient::new(net::SourcePolicy::MojangMetadata, &version)
                .map_err(|e| e.message)?,
            net::PublicClient::new(net::SourcePolicy::Routes, &version).map_err(|e| e.message)?,
        ))
        .at_the_door(),
    );
    app.manage(Arc::clone(&monitor));
    let handle = app.handle().clone();
    tauri::async_runtime::spawn(async move {
        loop {
            let state = handle.state::<AppState>();
            if monitor.check(&state).await {
                let auth = Arc::clone(&reconnect_auth);
                tauri::async_runtime::spawn(async move { auth.restore().await });
                if let Some(friends) = handle.try_state::<Arc<friends::Friends>>() {
                    friends.wake();
                }
                if let Some(updates) = handle.try_state::<Arc<update::Updates>>() {
                    updates.network_back();
                }
                account_sync::service::wake();
                if let Some(stats) = handle.try_state::<Arc<stats::Stats>>() {
                    let stats = Arc::clone(&stats);
                    let app_handle = handle.clone();
                    tauri::async_runtime::spawn(async move {
                        stats.send_ping(&app_handle.state::<AppState>()).await;
                    });
                }
            }
            monitor.next(state.network()).await;
        }
    });
    // Queued installs and repairs start as soon as nothing else runs.
    // Last in setup, once everything an install asks for is managed: this runs on other
    // threads, and a release build ends on a panic there.
    if let Some(queue) = queue {
        tauri::async_runtime::spawn(async move {
            let left = Arc::clone(&queue);
            let _ =
                tauri::async_runtime::spawn_blocking(move || left.repair_replaced_javas()).await;
            loop {
                tokio::time::sleep(std::time::Duration::from_millis(500)).await;
                queue.start_queued();
            }
        });
    }
    Ok(())
}

/// Answers a `gallery:` request with a screenshot or its thumbnail.
fn gallery_response<R: tauri::Runtime>(
    app: &tauri::AppHandle<R>,
    path: &str,
) -> tauri::http::Response<Vec<u8>> {
    use tauri::http::{Response, StatusCode, header};
    let status = |code: StatusCode| {
        let mut response = Response::new(Vec::new());
        *response.status_mut() = code;
        response
    };
    let Some((size, id, file)) = gallery::parse_request(path) else {
        return status(StatusCode::BAD_REQUEST);
    };
    let Some(state) = app.try_state::<AppState>() else {
        return status(StatusCode::SERVICE_UNAVAILABLE);
    };
    match gallery::serve(&state, size, id, &file) {
        Ok(bytes) => Response::builder()
            .header(header::CONTENT_TYPE, "image/png")
            // The page adds the file's time to the address, so a changed file
            // gets a new address.
            .header(header::CACHE_CONTROL, "private, max-age=3600")
            .body(bytes)
            .unwrap_or_else(|_| status(StatusCode::INTERNAL_SERVER_ERROR)),
        Err(_) => status(StatusCode::NOT_FOUND),
    }
}

/// Answers a `feed:` request with one of the feed's pictures: only
/// names the feed uses, fetched from feed.lapi.sh and kept on disk.
async fn feed_response<R: tauri::Runtime>(
    app: &tauri::AppHandle<R>,
    method: &tauri::http::Method,
    path: &str,
) -> tauri::http::Response<Vec<u8>> {
    use tauri::http::{Method, Response, StatusCode, header};
    let status = |code: StatusCode| {
        let mut response = Response::new(Vec::new());
        *response.status_mut() = code;
        response
    };
    if method != Method::GET {
        return status(StatusCode::METHOD_NOT_ALLOWED);
    }
    let Some((kind, name)) = feed::parse_picture_request(path) else {
        return status(StatusCode::BAD_REQUEST);
    };
    let (Some(state), Some(service)) = (
        app.try_state::<AppState>(),
        app.try_state::<Arc<feed::FeedService>>(),
    ) else {
        return status(StatusCode::SERVICE_UNAVAILABLE);
    };
    let service = Arc::clone(&service);
    let root = state.data_root();
    let enabled = state.settings().feed.enabled;
    let Some(root) = root.filter(|_| enabled) else {
        return status(StatusCode::NOT_FOUND);
    };
    match service.picture(&root, kind, &name).await {
        Some(bytes) => Response::builder()
            .header(header::CONTENT_TYPE, "image/jpeg")
            .header(header::X_CONTENT_TYPE_OPTIONS, "nosniff")
            .header(header::CACHE_CONTROL, "private, max-age=3600")
            .body(bytes)
            .unwrap_or_else(|_| status(StatusCode::INTERNAL_SERVER_ERROR)),
        None => status(StatusCode::NOT_FOUND),
    }
}

/// Freezes `Object.prototype` in the launcher's own pages, before any of
/// their scripts run. Tauri's `freezePrototype` setting is off instead: it froze
/// the prototype in every frame of every window, and WebView2 runs it in
/// cross-origin frames too, so the player window's embedded YouTube and Twitch
/// players broke and stayed black.
pub const FREEZE_PROTOTYPE_SCRIPT: &str = "(function () {
  var l = window.location;
  if (l.protocol === 'tauri:' || l.hostname === 'tauri.localhost'
      || (l.protocol === 'http:' && l.hostname === 'localhost')) {
    Object.freeze(Object.prototype);
  }
})();";

/// The app's context, with its folders in one on a computer.
fn context() -> tauri::Context<tauri::Wry> {
    #[allow(unused_mut)]
    let mut context = tauri::generate_context!();
    #[cfg(desktop)]
    {
        context.config_mut().app.app_directories_override = Some(location::app_folders());
    }
    // The full test's build on macOS and Linux is a launcher of its own beside the
    // machine's: its single instance (a D-Bus name, a socket in /tmp) never meets theirs,
    // so neither hands its start over to the other.
    #[cfg(all(not(windows), desktop, feature = "fulltest"))]
    {
        context.config_mut().identifier = crate::auth::vault::SERVICE.to_owned();
    }
    context
}

/// Builds and runs the Tauri application. On Android this is the app's entry
///
#[cfg_attr(mobile, tauri::mobile_entry_point)]
pub fn run() {
    stats::mark_start();
    #[cfg(unix)]
    storage::raise_open_files();
    // A panic before the data folder is known is kept too.
    journal::begin_early(env!("CARGO_PKG_VERSION"));
    journal::install_panic_hook();
    // Without WebView2 no window can open: put back from beside the launcher.
    #[cfg(windows)]
    if update::staged::waits_for_its_update() {
        return;
    }
    #[cfg(windows)]
    if webview_gone::handed_over() {
        return;
    }
    let app = tauri::Builder::default();
    // Must be the first plugin: a second launch hands over to the running
    // supervisor and exits before any state or window is created. The DATA_ROOT
    // lock still protects storage if this notification cannot be delivered.
    // A phone starts an app once by itself.
    #[cfg(desktop)]
    let app = app.plugin(tauri_plugin_single_instance::init(|app, args, _cwd| {
        // A link from the website opens its page; its start's other
        // arguments are not the player's.
        if site_link::from_link(&args) {
            site_link::arrive(app, site_link::in_args(&args));
            return;
        }
        if let Some(play) = site_link::play_in_args(&args) {
            site_link::arrive(app, Some(play));
            return;
        }
        if let Some(start) = site_link::instance_in_args(&args) {
            site_link::arrive(app, Some(start));
            return;
        }
        if let Some(tile) = site_link::launcher_tile_in_args(&args) {
            site_link::arrive(app, Some(tile));
            return;
        }
        if let Some(help) = site_link::help_in_args(&args) {
            site_link::arrive(app, Some(help));
            return;
        }
        // A start with the system while the launcher already runs opens nothing.
        if !autostart::in_background(args) {
            app.state::<LifecycleController>().show_main_window(app);
        }
    }));
    // The game screen on a phone: only the core reaches it.
    #[cfg(target_os = "android")]
    let app = app.plugin(launch::android::plugin());
    // The launcher account on a phone (stage 6): its pages and the credential
    // store; only the core reaches it.
    #[cfg(target_os = "android")]
    let app = app.plugin(auth::phone::plugin());
    // The launcher kept while out of sight on a phone (stage 6, `tray::start`);
    // only the core reaches it.
    #[cfg(target_os = "android")]
    let app = app.plugin(stay::plugin());
    // The microphone for calls on a phone, asked right before a call opens it
    // only the core reaches it.
    #[cfg(target_os = "android")]
    let app = app.plugin(voice::phone::plugin());
    // Updates on a phone go to Android's installer (stage 8); only the core
    // reaches it.
    #[cfg(target_os = "android")]
    let app = app.plugin(update::phone::plugin());
    // File picks and saves on a phone, through a copy in the app's cache
    // (`file_dialog`); only the core reaches it.
    #[cfg(target_os = "android")]
    let app = app.plugin(file_dialog::phone::plugin());
    // The feed's player on a phone: a screen of the app's own; only the core
    // reaches it.
    #[cfg(target_os = "android")]
    let app = app.plugin(feed::phone::plugin());
    #[cfg(target_os = "android")]
    let app = app.plugin(friends::push::plugin());
    // Moving over from another phone launcher (`mods::import::phone`): its folder,
    // read once the player allows it; only the core reaches it.
    #[cfg(target_os = "android")]
    let app = app.plugin(file_dialog::phone_move::plugin());
    let app = app
        .plugin(
            tauri::plugin::Builder::<tauri::Wry>::new("own-pages")
                .js_init_script_on_all_frames(FREEZE_PROTOTYPE_SCRIPT)
                .build(),
        )
        // Links open through each window's own handlers (the player window's
        // on_new_window, the commands). The plugin's click script would call
        // IPC that the player window may not use, so its links did nothing.
        .plugin(
            tauri_plugin_opener::Builder::new()
                .open_js_links_on_click(false)
                .build(),
        )
        .plugin(tauri_plugin_dialog::init())
        .plugin(tauri_plugin_notification::init())
        // Updates; the key is given per check, so a build without it
        // never looks.
        .plugin(tauri_plugin_updater::Builder::new().build())
        .register_asynchronous_uri_scheme_protocol(gallery::PROTOCOL, |ctx, request, responder| {
            let app = ctx.app_handle().clone();
            let path = request.uri().path().to_owned();
            tauri::async_runtime::spawn_blocking(move || {
                responder.respond(gallery_response(&app, &path));
            });
        })
        .register_asynchronous_uri_scheme_protocol(feed::PROTOCOL, |ctx, request, responder| {
            let app = ctx.app_handle().clone();
            let method = request.method().clone();
            let path = request.uri().path().to_owned();
            tauri::async_runtime::spawn(async move {
                responder.respond(feed_response(&app, &method, &path).await);
            });
        })
        .manage(LifecycleController::new())
        .manage(RunHandles::default())
        .manage(dropped::Dropped::default())
        .setup(|app| {
            note_screen_scale(app.handle());
            if let Err(error) = setup(app) {
                // A readable message and exit code instead of a panic. The known
                // cause is a system without CA certificates, so HTTPS cannot work.
                eprintln!("The launcher cannot start: {error}");
                std::process::exit(1);
            }
            Ok(())
        })
        .on_window_event(|window, event| {
            // The main window and the console open where the player left them.
            let controller = window.app_handle().state::<LifecycleController>();
            match event {
                tauri::WindowEvent::Moved(_) | tauri::WindowEvent::Resized(_) => {
                    controller.window_moved(window);
                }
                tauri::WindowEvent::Destroyed => {
                    controller.window_closed(window.app_handle(), window.label());
                }
                _ => {}
            }
            if window.label() == lifecycle::CONSOLE_WINDOW {
                return;
            }
            if window.label() != lifecycle::MAIN_WINDOW {
                return;
            }
            match event {
                // "Full screen sharpness" follows the main screen's scale.
                tauri::WindowEvent::ScaleFactorChanged { .. } => {
                    note_screen_scale(window.app_handle())
                }
                tauri::WindowEvent::CloseRequested { api, .. } => {
                    let app = window.app_handle();
                    let controller = app.state::<LifecycleController>();
                    if controller.quit_intended() {
                        return;
                    }
                    // Settings not saved yet: the window asks in place, and
                    // closes again once they are saved or given up.
                    if controller.unsaved() {
                        api.prevent_close();
                        let _ = window.emit(lifecycle::UNSAVED_CLOSE_EVENT, ());
                        return;
                    }
                    let state = app.state::<AppState>();
                    let settings = state.settings();
                    let activity = state.activity();
                    match lifecycle::close_decision(
                        settings.close_window,
                        tray::available(),
                        settings.ask_when_hosting,
                        activity.hosting().is_some(),
                        activity.current().is_some(),
                    ) {
                        lifecycle::CloseDecision::Ask { hosting } => {
                            api.prevent_close();
                            let _ = window.emit(
                                lifecycle::CLOSE_REQUESTED_EVENT,
                                serde_json::json!({ "hosting": hosting }),
                            );
                        }
                        lifecycle::CloseDecision::Keep => {
                            controller.main_window_closed(app, true);
                            let updates = Arc::clone(app.state::<Arc<update::Updates>>().inner());
                            if updates.is_ready() {
                                let handle = app.clone();
                                tauri::async_runtime::spawn_blocking(move || {
                                    let _ = updates.install_for_tray_restart(&handle);
                                });
                            }
                        }
                        lifecycle::CloseDecision::Close => {
                            controller.main_window_closed(app, false)
                        }
                    }
                }
                // The paths stay in the core.
                tauri::WindowEvent::DragDrop(drop) => dropped::on_drag_drop(window, drop),
                _ => {}
            }
        })
        .invoke_handler(handlers())
        .build(context())
        .expect("error while building the Tauri application");

    app.run(|handle, event| match event {
        // A restart after an update (`AppHandle::restart`) always goes through, even
        // in the tray: held, the old version would go on over a replaced bundle and
        // a later Quit would start the new one hidden (find-bugs P3).
        RunEvent::ExitRequested {
            code: Some(tauri::RESTART_EXIT_CODE),
            ..
        } => {}
        RunEvent::ExitRequested { api, .. } => {
            let controller = handle.state::<LifecycleController>();
            let supervising = handle.state::<AppState>().activity().is_busy();
            // The window closed into the tray: the launcher stays.
            // With the window still there this is an application Quit.
            let in_tray = tray::available()
                && handle.state::<AppState>().settings().close_window
                    == storage::models::CloseWindow::Tray
                && handle.get_webview_window(lifecycle::MAIN_WINDOW).is_none();
            if lifecycle::exit_decision(controller.quit_intended(), supervising || in_tray)
                == ExitDecision::Prevent
            {
                api.prevent_exit();
                // With a window still present this was not "last window closed" but
                // an application Quit (menu, Cmd+Q). Ask the user instead of silently
                // ignoring it. Without a window, supervision simply continues and
                // reopening the app restores the UI.
                if supervising && handle.get_webview_window(lifecycle::MAIN_WINDOW).is_some() {
                    controller.show_main_window(handle);
                    let hosting = handle.state::<AppState>().activity().hosting().is_some();
                    let _ = handle.emit(
                        lifecycle::QUIT_REQUESTED_EVENT,
                        serde_json::json!({ "hosting": hosting }),
                    );
                }
            }
        }
        // A website link: macOS hands it over as an Apple event.
        #[cfg(target_os = "macos")]
        RunEvent::Opened { urls } => {
            if let Some(url) = urls.last() {
                site_link::arrive(handle, site_link::parse(url.as_str()));
            }
        }
        #[cfg(target_os = "macos")]
        RunEvent::Reopen { .. } => {
            handle
                .state::<LifecycleController>()
                .show_main_window(handle);
        }
        // Back to the launcher on a phone: a launcher update goes on or is checked again.
        #[cfg(mobile)]
        RunEvent::WindowEvent {
            event: tauri::WindowEvent::Resumed,
            ..
        } => {
            handle.state::<Arc<update::Updates>>().resumed(handle);
        }
        // Going to the background on a phone: Android may end the process without
        // running `RunEvent::Exit`, so seal what was counted and try to send it now.
        #[cfg(mobile)]
        RunEvent::WindowEvent {
            event: tauri::WindowEvent::Focused(false),
            ..
        } => {
            let stats = Arc::clone(&handle.state::<Arc<stats::Stats>>());
            stats.seal(&handle.state::<AppState>());
            let app_handle = handle.clone();
            tauri::async_runtime::spawn(async move {
                stats.send(&app_handle.state::<AppState>()).await;
            });
        }
        // Write the last counted traffic before the process ends.
        RunEvent::Exit => {
            // The main window's place, if the launcher ends with it open.
            handle
                .state::<LifecycleController>()
                .window_closed(handle, lifecycle::MAIN_WINDOW);
            // A hosted world saves and its room's session ends; the
            // watch of a world kept open stops first, so no restart races it.
            tauri::async_runtime::block_on(duty::quit(handle));
            let worlds = Arc::clone(&handle.state::<Arc<worlds::app::Worlds>>());
            tauri::async_runtime::block_on(worlds.shutdown());
            // The ad counts of this session go now if they can, else at the
            // next start.
            let stats = Arc::clone(&handle.state::<Arc<stats::Stats>>());
            stats.seal(&handle.state::<AppState>());
            tauri::async_runtime::block_on(async {
                let state = handle.state::<AppState>();
                let _ = tokio::time::timeout(std::time::Duration::from_secs(2), stats.send(&state))
                    .await;
            });
            if let Some(root) = handle.state::<AppState>().data_root() {
                traffic::flush(&root);
                handle.state::<AppState>().console().info("Launcher closed");
                journal::end(&root.logs_dir());
            }
            // Last: on Windows the update's installer takes over from here.
            let updates = handle.state::<Arc<update::Updates>>();
            updates.at_exit(&handle.state::<AppState>());
            updates.install_on_close(&handle.state::<AppState>());
            // An install that failed here was counted after the counts above were kept.
            stats.seal(&handle.state::<AppState>());
            #[cfg(target_os = "android")]
            launch::android::end_own_process();
        }
        _ => {}
    });
}

/// Every command; the lifecycle test ones only in debug builds. A synchronous
/// command runs inside the handler on the main thread: the watchdog is told which
/// one, so a hang names it (an async one only starts there).
fn handlers<R: tauri::Runtime>() -> impl Fn(tauri::ipc::Invoke<R>) -> bool + Send + Sync + 'static {
    let all = every_command();
    move |invoke| {
        let _busy = watchdog::busy(watchdog::Work::command(invoke.message.command()));
        all(invoke)
    }
}

fn every_command<R: tauri::Runtime>()
-> impl Fn(tauri::ipc::Invoke<R>) -> bool + Send + Sync + 'static {
    tauri::generate_handler![
        commands::get_app_info,
        commands::game_licenses,
        commands::site_link_take,
        commands::game_invite_take,
        commands::game_shot_take,
        commands::get_app_snapshot,
        commands::create_instance,
        commands::update_instance_settings,
        commands::make_instances_shared,
        commands::world_targets,
        commands::world_advancements,
        commands::world_advancements_move,
        commands::world_quests,
        commands::worlds_room_quests,
        commands::worlds_room_quests_kept,
        commands::worlds_share_quests,
        commands::world_copy,
        commands::transfer::transfer_give_start,
        commands::transfer::transfer_give_answer,
        commands::transfer::transfer_give_stop,
        commands::transfer::transfer_take_open,
        commands::transfer::transfer_take,
        commands::transfer::transfer_take_stop,
        commands::transfer::transfer_back_answer,
        commands::transfer::transfer_phones,
        commands::transfer::transfer_forget,
        commands::transfer::transfer_home_state,
        commands::transfer::transfer_stop_waiting,
        commands::transfer::transfer_update_open,
        commands::transfer::transfer_update,
        commands::transfer::transfer_back_worlds,
        commands::transfer::transfer_give_back,
        commands::saves::instance_saves,
        commands::saves::save_details,
        commands::saves::save_duplicate,
        commands::saves::save_rename,
        commands::saves::save_set_icon,
        commands::saves::save_export,
        commands::saves::save_import_zip,
        commands::saves::save_delete,
        commands::saves::save_undelete,
        commands::saves::save_datapacks,
        commands::saves::save_set_datapack,
        commands::saves::save_set_rules,
        commands::set_instance_notes,
        commands::set_instance_icon,
        commands::set_instance_shelf,
        commands::set_instance_labels,
        commands::set_group_collapsed,
        commands::instance_icon_extras,
        commands::rename_instance,
        commands::set_app_settings,
        commands::show_main_window,
        commands::window_to_background,
        commands::set_unsaved_settings,
        commands::close_main_window,
        commands::settings_defaults,
        commands::open_console,
        commands::get_data_location,
        commands::move_data_location,
        commands::get_data_place,
        commands::assess_data_folder,
        commands::keep_data_place,
        commands::move_data_to_safety,
        commands::free_old_data,
        commands::space::space_view,
        commands::space::space_free,
        commands::space::space_hint,
        commands::space::space_sweep,
        commands::space::space_move_to_disk,
        commands::space::space_empty_bin,
        commands::space::space_open_system,
        commands::space::space_continued,
        commands::space::space_install_size,
        commands::pick_data_folder,
        commands::check_java,
        commands::set_instance_java,
        commands::use_launcher_java,
        commands::phone_javas,
        commands::phone_java_choice,
        commands::remove_phone_java,
        commands::advanced_launch,
        commands::set_advanced_launch,
        commands::confirm_advanced_launch,
        commands::smooth_on,
        commands::smooth_told,
        commands::rtx::rtx_check,
        commands::rtx::rtx_set_up,
        commands::rtx::rtx_reports,
        commands::rtx::rtx_switch,
        commands::smooth_off,
        commands::smooth_need,
        commands::driver_offer,
        commands::broken_driver_before_launch,
        commands::open_driver_page,
        commands::gamepad_on,
        commands::gamepad_off,
        commands::game_servers,
        commands::game_server_status,
        commands::edit_game_servers,
        commands::instance_servers,
        commands::edit_instance_servers,
        commands::keys::key_conflicts,
        commands::keys::key_set,
        commands::keys::key_fine,
        commands::keys::key_conflicts_shown,
        commands::touch::touch_layout,
        commands::touch::set_touch_layout,
        commands::touch::put_touch_layout,
        commands::touch::undo_touch_layout,
        commands::touch::touch_code,
        commands::touch::save_touch_layout,
        commands::touch::load_touch_layout,
        commands::touch::read_touch_code,
        commands::touch::touch_pictures,
        commands::touch::arrange_touch_layout,
        commands::open_touch_help,
        commands::set_instance_loader,
        commands::pick_java_file,
        commands::list_backups,
        commands::create_backup,
        commands::restore_backup,
        commands::delete_backup,
        commands::inspect_instance,
        commands::instance_duplicate_preview,
        commands::instance_duplicate,
        commands::delete_instance,
        commands::reset_preview,
        commands::reset_launcher,
        commands::leave_preview,
        commands::leave_computer,
        commands::leave_quit,
        commands::recommend_memory,
        commands::list_screenshots,
        commands::delete_screenshot,
        commands::copy_screenshot,
        commands::share_screenshot,
        commands::screenshot_to_gallery,
        commands::opened::phone_opened_file,
        commands::opened::phone_opened_drop,
        commands::opened::phone_opened_add,
        commands::opened::phone_opened_skin,
        commands::opened::phone_pick_game_file,
        commands::open_screenshot,
        commands::read_console,
        commands::console_stop_game,
        commands::read_console_steps,
        commands::console_cancel_task,
        commands::console_open_crash,
        commands::request_quit,
        commands::begin_login,
        commands::begin_phone_login,
        commands::cancel_login,
        commands::sign_out,
        commands::verify_account,
        commands::add_notoken_profile,
        commands::remove_notoken_profile,
        commands::set_default_profile,
        commands::set_instance_profile,
        commands::open_external,
        commands::restart_launcher,
        commands::open_crash_help,
        commands::open_error_help,
        commands::help_error_codes,
        commands::site_languages,
        commands::game_languages,
        commands::list_supported_versions,
        commands::preview_install_plan,
        commands::list_loader_game_versions,
        commands::list_loader_versions,
        commands::install_instance,
        commands::repair_instance,
        commands::cancel_operation,
        commands::answer_download,
        commands::check_network,
        commands::get_traffic,
        commands::reset_traffic,
        commands::launch_game,
        commands::phone_game_cover,
        commands::stop_game,
        commands::open_instance_folder,
        commands::instance_jar_mods,
        commands::instance_jar_mods_add,
        commands::instance_jar_mods_move,
        commands::instance_jar_mods_remove,
        commands::export_diagnostics,
        commands::report_frontend_error,
        commands::window_alive,
        commands::note_shown_error,
        commands::list_launcher_failures,
        commands::dismiss_launcher_failure,
        commands::preview_crash_report,
        commands::preview_log_share,
        commands::create_log_share,
        commands::list_log_shares,
        commands::delete_log_share,
        commands::open_log_share,
        commands::send_crash_report,
        commands::send_explanation_feedback,
        commands::crash_solution,
        commands::crash_ask,
        commands::stats_sent,
        commands::stats_tab,
        commands::stats_crash_changes,
        commands::stats_pad_mode,
        commands::stats_pad_part,
        commands::instance_shortcut,
        commands::steam_state,
        commands::steam_add,
        commands::steam_remove,
        commands::steam_fix,
        commands::steam_offer,
        commands::stats_links,
        commands::stats_invite,
        commands::stats_fenek,
        commands::set_instance_guard,
        commands::reviews_logs,
        commands::reviews_text_file,
        commands::reviews_screenshot,
        commands::reviews_send,
        commands::reviews_mine,
        commands::reviews_hint,
        commands::reviews_hints_seen,
        commands::reviews_seen,
        commands::reviews_delete,
        commands::earn_view,
        commands::earn_join,
        commands::earn_add_video,
        commands::earn_recheck,
        commands::earn_open_video,
        commands::earn_payout,
        commands::earn_cancel_payout,
        commands::earn_open_tx,
        commands::check_for_update,
        commands::download_update,
        commands::update_space,
        commands::restart_to_update,
        commands::dismiss_whats_new,
        commands::faster_downloads,
        commands::open_update_page,
        commands::interface_ready,
        commands::app_place,
        commands::move_to_applications,
        commands::app_menu,
        commands::add_to_app_menu,
        commands::decline_app_menu,
        commands::launcher_account_open,
        commands::launcher_account_cancel,
        commands::launcher_account_phone_begin,
        commands::launcher_account_phone_cancel,
        commands::launcher_account_computer_look,
        commands::launcher_account_computer_decide,
        commands::phone_link_code,
        commands::transfer::phone_take_link,
        commands::launcher_account_sign_out,
        commands::launcher_account_set_nick,
        commands::launcher_account_resend_confirmation,
        commands::launcher_account_email,
        commands::launcher_account_set_email,
        commands::launcher_account_recheck,
        commands::account_safety,
        commands::account_safety_adult_email,
        commands::account_safety_remove_adult,
        commands::account_safety_new_code,
        commands::account_safety_save_code,
        commands::account_safety_forget_device,
        commands::account_safety_stop_recovery,
        commands::account_safety_open_security,
        commands::friends_state,
        commands::account_sync::sync_state,
        commands::account_sync::sync_turn_on,
        commands::account_sync::sync_turn_off,
        commands::account_sync::sync_now,
        commands::account_sync::sync_set_parts,
        commands::account_sync::sync_forget_device,
        commands::account_sync::sync_erase,
        commands::account_sync::sync_cloud_connect,
        commands::account_sync::sync_cloud_reopen,
        commands::account_sync::sync_cloud_cancel,
        commands::account_sync::sync_cloud_disconnect,
        commands::account_sync::sync_cloud_move,
        commands::account_sync::sync_world_keep_here,
        commands::account_sync::sync_world_bring,
        commands::mc_friends::mc_friends_state,
        commands::mc_friends::mc_friends_open,
        commands::mc_friends::mc_friends_choose,
        commands::mc_friends::mc_friends_act,
        commands::mc_friends::mc_friends_set_prefs,
        commands::mc_friends::mc_friends_play_together,
        commands::mc_skin::mc_skin_state,
        commands::mc_skin::mc_skin_wear,
        commands::mc_skin::mc_skin_restore,
        commands::mc_skin::mc_skin_cape,
        commands::mc_skin::mc_skin_seen,
        commands::achievements::achievements_check,
        commands::achievements::achievements_view,
        commands::achievements::achievements_picture,
        commands::achievements::achievements_seen,
        commands::achievements::achievements_show,
        commands::nick::nick_view,
        commands::nick::nick_check,
        commands::nick::nick_suggest,
        commands::nick::nick_create,
        commands::nick::nick_change,
        commands::nick::nick_recheck,
        commands::friends_request,
        commands::friends_invite,
        commands::friends_invite_look,
        commands::friends_invite_join,
        commands::friends_invite_send,
        commands::friends_act,
        commands::friends_open_direct,
        commands::friends_send_pack,
        commands::friends_react,
        commands::friends_send_emote,
        commands::friends_set_room_mute,
        commands::friends_edit,
        commands::friends_delete,
        commands::friends_create_group,
        commands::friends_change_room,
        commands::friends_messages,
        commands::friends_send,
        commands::friends_read,
        commands::friends_report,
        commands::fenek_status,
        commands::fenek_ask,
        commands::fenek_report,
        commands::fenek_suggest,
        commands::fenek_replies_seen,
        commands::fenek_open_help,
        commands::fenek_show_way,
        commands::voice_devices,
        commands::voice_state,
        commands::voice_calls,
        commands::voice_join,
        commands::shot_send,
        commands::shot_fetch,
        commands::shot_picture,
        commands::shot_save,
        commands::shot_copy,
        commands::shot_report,
        commands::voice_leave,
        commands::voice_set,
        commands::voice_hold,
        commands::voice_peer_volume,
        commands::voice_test,
        commands::friends_set_visible,
        commands::friends_set_status,
        commands::friends_decline_all,
        commands::friends_report_request,
        commands::launcher_account_export,
        commands::mods_search,
        commands::mods_categories,
        commands::mods_similar,
        commands::mods_review,
        commands::mods_collections,
        commands::mods_versions_page,
        commands::mods_project,
        commands::mods_versions,
        commands::mods_version,
        commands::mods_fetch_version,
        commands::mods_imports,
        commands::mods_import,
        commands::mods_import_state,
        commands::mods_choose,
        commands::mods_plan,
        commands::mods_check,
        commands::mods_folder_check,
        commands::mods_world_plan,
        commands::mods_import_pick,
        commands::mods_import_dropped,
        commands::content_drop::mods_content_drop,
        commands::safety::mods_safety_confirm,
        commands::safety::mods_safety_before_launch,
        commands::safety::mods_safety_resolve_prelaunch,
        commands::mods_import_places,
        commands::mods_import_place,
        commands::mods_import_phone,
        commands::dropped_files,
        commands::mods_import_check,
        commands::mods_import_report,
        commands::mods_import_close,
        commands::mods_pack,
        commands::mods_moods,
        commands::mods_mood_plan,
        commands::mods_mood_news,
        commands::mods_mood_decline,
        commands::mods_enqueue_pack_install,
        commands::mods_retry_pack_without_copy,
        commands::mods_queue_preparing_pack,
        commands::mods_cancel_preparing_pack,
        commands::content_queue::mods_enqueue_content,
        commands::content_queue::mods_cancel_content,
        commands::content_queue::mods_retry_content_without_copy,
        commands::mods_enqueue_mood_install,
        commands::filming::filming_worlds,
        commands::filming::filming_picture,
        commands::filming::filming_create,
        commands::mods_enqueue_import,
        commands::mods_export_pack,
        commands::mods_publish_check,
        commands::mods_share_looks,
        commands::mods_share,
        commands::mods_shared,
        commands::mods_pack_newest,
        commands::mods_pack_items,
        commands::mods_pin,
        commands::mods_pin_many,
        commands::mods_pack_code,
        commands::mods_pack_due,
        commands::mods_pack_changes,
        commands::mods_pack_answer,
        commands::mods_share_changes,
        commands::mods_share_members,
        commands::mods_share_member_remove,
        commands::mods_share_history,
        commands::mods_share_restore,
        commands::mods_versions_changes,
        commands::mods_share_authors,
        commands::mods_share_author_add,
        commands::mods_share_author_remove,
        commands::mods_shares,
        commands::mods_mine,
        commands::mods_unshare,
        commands::favs::mods_favs,
        commands::favs::mods_favs_change,
        commands::favs::mods_fav_cards,
        commands::favs::mods_fav_plan,
        commands::favs::mods_fav_undo,
        commands::favs::mods_fav_share,
        commands::favs::mods_fav_unshare,
        commands::favs::mods_fav_shared,
        commands::favs::mods_fav_waits,
        commands::favs::mods_fav_waits_hide,
        commands::favs::mods_fav_collection,
        commands::favs::mods_fav_pairs,
        commands::favs::mods_create_fav_instance,
        commands::mods_publish_icon,
        commands::mods_own_file_draft,
        commands::mods_own_file_share,
        commands::mods_install_shared,
        commands::mods_publish,
        commands::mods_pack_hidden,
        commands::mods_report,
        commands::mods_cancel,
        commands::mods_content,
        commands::mods_find_installed,
        commands::mods_fix,
        commands::mods_harmful,
        commands::mods_identify,
        commands::mods_updates,
        commands::mods_set_enabled,
        commands::mods_set_enabled_many,
        commands::bisect_status,
        commands::bisect_offer,
        commands::bisect_start,
        commands::bisect_resume,
        commands::bisect_put_back,
        commands::bisect_stop,
        commands::bisect_answer,
        commands::bisect_dismiss,
        commands::mods_needed_by,
        commands::mods_needed_by_many,
        commands::mods_links,
        commands::mods_remove,
        commands::mods_remove_many,
        commands::mods_open_link,
        commands::skins_mine,
        commands::skins_texture,
        commands::skins_decor_catalog,
        commands::skins_decor_preview,
        commands::skins_decor_model,
        commands::skins_decor_texture,
        commands::skins_decor_mine,
        commands::skins_decor_wear,
        commands::skins_heads,
        commands::skins_by_nick,
        commands::skins_microsoft_heads,
        commands::skins_wardrobe,
        commands::skins_keep,
        commands::skins_wardrobe_change,
        commands::skins_catalog,
        commands::skins_catalog_mine,
        commands::skins_catalog_report,
        commands::skins_pick,
        commands::skins_take,
        commands::skins_create_random,
        commands::skins_create_similar,
        commands::skins_create_draw,
        commands::skins_create_finish,
        commands::skins_create_choices,
        commands::skins_create_take,
        commands::skins_create_cape_random,
        commands::skins_create_cape_similar,
        commands::skins_create_cape_for_skin,
        commands::skins_create_cape_draw,
        commands::skins_create_cape_choices,
        commands::skins_create_cape_take,
        commands::skins_create_state,
        commands::skins_create_ask,
        commands::skins_create_result,
        commands::skins_upload,
        commands::skins_remove,
        commands::skins_report,
        commands::skins_save_picture,
        commands::skins_save_texture,
        commands::feed_get,
        commands::feed_server_ads,
        commands::monitor_page,
        commands::monitor_categories,
        commands::monitor_server,
        commands::monitor_build_instance,
        commands::monitor_build_facts,
        commands::monitor_check,
        commands::monitor_claim,
        commands::monitor_verify,
        commands::monitor_submit,
        commands::monitor_mine,
        commands::monitor_edit,
        commands::monitor_banner_pick,
        commands::monitor_banner_remove,
        commands::monitor_save_qr,
        commands::monitor_link_key,
        commands::monitor_link_key_drop,
        commands::monitor_link_mod_save,
        commands::monitor_link_mod_upload,
        commands::monitor_builds_save,
        commands::monitor_build_picture_pick,
        commands::monitor_build_picture_remove,
        commands::monitor_remove,
        commands::monitor_set_alerts,
        commands::monitor_delete_alerts,
        commands::monitor_test_alerts,
        commands::monitor_vote,
        commands::feed_server_ad_event,
        commands::monitor_server_shown,
        commands::monitor_build_step,
        commands::monitor_build_shortcut,
        commands::feed_page,
        commands::feed_note,
        commands::feed_play,
        commands::feed_open_link,
        commands::feed_open_our_link,
        commands::feed_channels,
        commands::feed_add_channel,
        commands::feed_remove_channel,
        commands::feed_own_videos,
        commands::feed_streamers,
        commands::feed_add_streamer,
        commands::feed_remove_streamer,
        commands::feed_own_streams,
        commands::feed_marks,
        commands::feed_mod_updates,
        commands::feed_hide_mod_updates,
        commands::feed_world_backups,
        commands::feed_week,
        commands::instance_playtime,
        commands::parental_set_pin,
        commands::parental_unlock,
        commands::parental_lock,
        commands::parental_set_rules,
        commands::parental_more_time,
        commands::parental_off,
        commands::feed_outages,
        commands::feed_reminders,
        commands::feed_remind,
        commands::mods_keep_old,
        commands::mods_restore_old,
        commands::mods_kept_at,
        commands::mods_restore_point,
        commands::feed_mark,
        commands::feed_favorites,
        commands::feed_watched,
        commands::worlds_state,
        commands::worlds_connection,
        commands::worlds_versions,
        commands::worlds_local,
        commands::worlds_rooms,
        commands::worlds_room,
        commands::worlds_activity,
        commands::worlds_create,
        commands::worlds_waiting_drop,
        commands::worlds_pass_mods,
        commands::worlds_mod_sources,
        commands::worlds_watched,
        commands::worlds_watch,
        commands::worlds_accept_eula,
        commands::worlds_moderate,
        commands::worlds_leave_room,
        commands::worlds_update_room,
        commands::worlds_delete_room,
        commands::worlds_change_settings,
        commands::worlds_set_commands,
        commands::worlds_console,
        commands::worlds_console_send,
        commands::worlds_open_folder,
        commands::worlds_open_deleted,
        commands::worlds_invite,
        commands::worlds_preview,
        commands::worlds_redeem,
        commands::worlds_host,
        commands::worlds_stop_hosting,
        commands::worlds_solo_open,
        commands::worlds_solo_close,
        commands::worlds_handoff_start,
        commands::worlds_handoff_accept,
        commands::worlds_handoff_cancel,
        commands::worlds_handoff_state,
        commands::phone_wanted_screen,
        commands::phone_back_to_game,
        commands::worlds_join,
        commands::worlds_wake_join,
        commands::worlds_wake_cancel,
        commands::worlds_disconnect,
        commands::worlds_cancel,
        commands::worlds_instance,
        commands::worlds_prepared,
        commands::worlds_set_icon,
        commands::notification_clicked,
        commands::tray_asked,
        commands::worlds_play,
        commands::worlds_devices,
        commands::worlds_revoke_device,
        commands::worlds_importable,
        commands::worlds_map,
        commands::worlds_import,
        commands::worlds_world_mods,
        commands::worlds_backups,
        commands::worlds_back_up,
        commands::worlds_restore,
        commands::worlds_server_mod,
        commands::worlds_update_preview,
        commands::worlds_update,
        commands::worlds_export,
        commands::server_pack_preview,
        commands::server_pack_export,
        commands::server_pack_cancel,
        commands::install_rosetta,
        commands::open_software_update,
        commands::safari_version,
        #[cfg(debug_assertions)]
        commands::start_lifecycle_test,
        #[cfg(debug_assertions)]
        commands::stop_lifecycle_test,
        #[cfg(debug_assertions)]
        commands::lab_launcher_sign_in,
        #[cfg(debug_assertions)]
        commands::lab_play::lab_play_take,
        #[cfg(debug_assertions)]
        commands::lab_play::lab_play_say,
        #[cfg(debug_assertions)]
        commands::lab_play::lab_play_world,
        #[cfg(debug_assertions)]
        commands::lab_play::lab_play_end,
    ]
}
