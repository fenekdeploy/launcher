//! The launcher's tray icon (Windows' notification area, macOS' menu bar, the
//! Linux desktop's tray),. With it, closing the main window can
//! keep the launcher running: chats, friend requests and opened worlds still
//! come, and a world open to friends shows there.
//!
//! The menu: «Open the launcher», «Chats», the world open to friends and
//! «Close the world» while there is one, «Quit». A click on the icon opens the
//! launcher (macOS shows the menu, as its menu bar does).
//!
//! On Linux the icon needs the desktop's AppIndicator library, loaded when the
//! icon is made; a system without it gets no icon, and closing the window
//! there ends the launcher as before.

// Phones have no tray: only `start` and the empty-world watch are
// used there.
#![cfg_attr(mobile, allow(dead_code, unused_imports))]

use std::path::{Path, PathBuf};
use std::sync::OnceLock;
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::Duration;

#[cfg(desktop)]
use tauri::menu::{Menu, MenuItem, PredefinedMenuItem};
#[cfg(desktop)]
use tauri::tray::{MouseButton, MouseButtonState, TrayIconBuilder, TrayIconEvent};
use tauri::{AppHandle, Emitter, Manager, Runtime};

use crate::clicked::{Clicked, EVENT, Target};
use crate::lifecycle::{
    LifecycleController, MAIN_WINDOW, QUIT_REQUESTED_EVENT, queue_on_main_thread,
};
use crate::state::AppState;

/// The tray icon's id.
const ID: &str = "launcher";
/// The name the tray shows.
pub(crate) const NAME: &str = "Fenek Launcher";
/// The longest world name the menu shows.
const MAX_NAME: usize = 48;

/// Whether the icon was made.
static SHOWN: AtomicBool = AtomicBool::new(false);
/// What the menu last showed, so it is made again only when that changes.
static SHOWING: OnceLock<std::sync::Mutex<String>> = OnceLock::new();

/// Whether this launcher shows its tray icon now.
pub fn available() -> bool {
    SHOWN.load(Ordering::SeqCst)
}

/// What the menu says, in the launcher's language.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
struct Words {
    open: &'static str,
    chats: &'static str,
    close_world: &'static str,
    quit: &'static str,
}

fn words(language: &str) -> Words {
    Words {
        open: crate::i18n::t(language, "tray.open"),
        chats: crate::i18n::t(language, "tray.chats"),
        close_world: crate::i18n::t(language, "tray.closeWorld"),
        quit: crate::i18n::t(language, "tray.quit"),
    }
}

/// The line about the world open to friends: its name and who plays, or
/// that it sleeps.
fn world_line(language: &str, open: &Open) -> String {
    let name = short(&open.name);
    if open.sleeping {
        return crate::i18n::fmt(
            language,
            "tray.worldSleeping",
            &[("name", crate::i18n::Arg::Text(&name))],
        );
    }
    crate::i18n::fmt(
        language,
        "tray.worldOpen",
        &[
            ("name", crate::i18n::Arg::Text(&name)),
            ("players", crate::i18n::Arg::Number(open.players as u64)),
        ],
    )
}

/// A world's name on one line, without control characters, cut to fit a menu.
pub(crate) fn short(name: &str) -> String {
    let clean: String = name
        .chars()
        .map(|c| if c.is_control() { ' ' } else { c })
        // Direction marks could turn the menu's words around.
        .filter(|c| !matches!(c, '\u{200e}' | '\u{200f}' | '\u{202a}'..='\u{202e}' | '\u{2066}'..='\u{2069}'))
        .collect();
    let clean = clean.trim();
    if clean.chars().count() <= MAX_NAME {
        return clean.to_owned();
    }
    let mut cut: String = clean.chars().take(MAX_NAME - 1).collect();
    cut.push('…');
    cut
}

/// The world open to friends from this computer, for the menu.
#[derive(Debug, Clone, PartialEq, Eq)]
struct Open {
    name: String,
    players: usize,
    /// A world kept open asleep, stood by for.
    sleeping: bool,
}

/// The open world's name, read from its file once per world.
static NAMED: OnceLock<std::sync::Mutex<Option<(crate::storage::paths::WorldId, String)>>> =
    OnceLock::new();

fn open_world<R: Runtime>(app: &AppHandle<R>) -> Option<Open> {
    let worlds = app.try_state::<std::sync::Arc<crate::worlds::app::Worlds>>()?;
    let Some(hosting) = worlds.view().hosting else {
        let standing = app
            .try_state::<std::sync::Arc<crate::duty::DutyState>>()?
            .standing()?;
        return Some(Open {
            name: standing.name,
            players: 0,
            sleeping: true,
        });
    };
    let mut named = NAMED
        .get_or_init(Default::default)
        .lock()
        .unwrap_or_else(std::sync::PoisonError::into_inner);
    let name = match named.as_ref() {
        Some((id, name)) if *id == hosting.world => name.clone(),
        _ => {
            let name = worlds
                .local()
                .ok()
                .and_then(|local| local.into_iter().find(|w| w.id == hosting.world))
                .map(|w| w.name)
                .unwrap_or_default();
            *named = Some((hosting.world, name.clone()));
            name
        }
    };
    Some(Open {
        name,
        players: hosting.players.len(),
        sleeping: false,
    })
}

/// On Windows, the icon's own frame for the notification area at the screen's scale
/// (16 px at 100 %, 20 at 125 % …): the default window icon is the larger taskbar one,
/// which Windows shrinks coarsely. On macOS, the one-color silhouette of the menu bar,
/// which macOS turns black or white to suit the bar, as it does its own items
/// (`scripts/app-icon.mjs` writes it). Elsewhere the default icon is used.
#[cfg(desktop)]
fn small_icon<R: Runtime>(app: &AppHandle<R>) -> Option<tauri::image::Image<'static>> {
    #[cfg(windows)]
    {
        let scale = app
            .primary_monitor()
            .ok()
            .flatten()
            .map_or(1.0, |m| m.scale_factor());
        let side = (16.0 * scale).round().clamp(16.0, 64.0) as u32;
        tauri::image::Image::from_icon_resource(
            tauri::utils::platform::WINDOWS_APP_ICON_RESOURCE_ID,
            side,
            side,
        )
        .ok()
    }
    #[cfg(target_os = "macos")]
    {
        let _ = app;
        Some(tauri::include_image!("icons/menu-bar.png"))
    }
    #[cfg(not(any(windows, target_os = "macos")))]
    {
        let _ = app;
        None
    }
}

/// Makes the tray icon, once, when the system can show one.
#[cfg(desktop)]
pub fn start<R: Runtime>(app: &AppHandle<R>) {
    if available() || !can_show() {
        return;
    }
    let Some(icon) = small_icon(app).or_else(|| app.default_window_icon().cloned()) else {
        return;
    };
    let language = app.state::<AppState>().settings().language;
    let Ok(menu) = menu(app, language.as_str(), None, None) else {
        return;
    };
    let mut builder = TrayIconBuilder::with_id(ID);
    if cfg!(target_os = "linux") {
        // On Linux the icon goes to the panel as a file. Without a folder of its
        // own the library would write it under /tmp, where another user of the
        // computer could have put a link to one of the player's files.
        let Some(folder) = icon_folder(app) else {
            return;
        };
        builder = builder.temp_dir_path(folder);
    }
    // On macOS the silhouette is a template: the system colors it for a light or dark bar.
    let builder = if cfg!(target_os = "macos") {
        builder.icon_templated(icon)
    } else {
        builder.icon(icon)
    };
    let built = builder
        .tooltip(NAME)
        .menu(&menu)
        // macOS opens a menu bar item's menu on a click; elsewhere a click opens
        // the launcher and the menu is on the right button.
        .show_menu_on_left_click(cfg!(target_os = "macos"))
        .on_menu_event(|app, event| on_menu(app, event.id.as_ref()))
        .on_tray_icon_event(|tray, event| {
            if let TrayIconEvent::Click {
                button: MouseButton::Left,
                button_state: MouseButtonState::Up,
                ..
            } = event
            {
                let app = tray.app_handle();
                app.state::<LifecycleController>().show_main_window(app);
            }
        })
        .build(app);
    if built.is_err() {
        return;
    }
    SHOWN.store(true, Ordering::SeqCst);
    // The menu follows the open world and the language.
    let handle = app.clone();
    tauri::async_runtime::spawn(async move {
        loop {
            tokio::time::sleep(Duration::from_secs(3)).await;
            refresh(&handle);
        }
    });
}

/// Wakes the phone's background service loop immediately when a voice call starts or ends,
/// so the microphone foreground service type is attached while the app is still in front.
pub fn note_call(in_call: bool) {
    #[cfg(target_os = "android")]
    {
        static WAS_IN_CALL: AtomicBool = AtomicBool::new(false);
        if WAS_IN_CALL.swap(in_call, Ordering::SeqCst) != in_call {
            stay_nudge().notify_one();
        }
    }
    #[cfg(not(target_os = "android"))]
    let _ = in_call;
}

/// Wakes the phone's background service loop immediately so `StayService` can
/// start before the launcher yields the foreground to an external browser for
/// OAuth sign-in, and stop promptly once sign-in finishes.
pub fn nudge_stay() {
    #[cfg(target_os = "android")]
    stay_nudge().notify_one();
}

/// Ensures Android's foreground service reflects the current keep state before
/// returning, so yielding the foreground to an external browser for OAuth does
/// not race ahead of `startForegroundService`.
pub async fn ensure_stay_now<R: Runtime>(app: &AppHandle<R>) {
    #[cfg(target_os = "android")]
    {
        let handle = app.clone();
        let _ = tauri::async_runtime::spawn_blocking(move || {
            sync_stay_blocking(&handle);
        })
        .await;
    }
    #[cfg(not(target_os = "android"))]
    let _ = app;
}

/// Blocking counterpart of [`ensure_stay_now`] for synchronous browser-opener
/// callbacks running off the UI thread.
pub fn ensure_stay_now_blocking<R: Runtime>(app: &AppHandle<R>) {
    #[cfg(target_os = "android")]
    {
        let handle = app.clone();
        if let Ok(join) = std::thread::Builder::new()
            .name("stay-sync".to_owned())
            .spawn(move || {
                sync_stay_blocking(&handle);
            })
        {
            let _ = join.join();
        }
    }
    #[cfg(not(target_os = "android"))]
    let _ = app;
}

#[cfg(target_os = "android")]
fn stay_nudge() -> &'static tokio::sync::Notify {
    static NUDGE: OnceLock<tokio::sync::Notify> = OnceLock::new();
    NUDGE.get_or_init(tokio::sync::Notify::new)
}

#[cfg(target_os = "android")]
type StayShown = (Option<String>, bool);

#[cfg(target_os = "android")]
fn stay_shown() -> &'static std::sync::Mutex<Option<StayShown>> {
    static SHOWN_STATE: OnceLock<std::sync::Mutex<Option<StayShown>>> = OnceLock::new();
    SHOWN_STATE.get_or_init(|| std::sync::Mutex::new(None))
}

/// Synchronizes `StayService` with the current `keeping()` state; returns
/// whether anything currently keeps the launcher alive.
#[cfg(target_os = "android")]
fn sync_stay_blocking<R: Runtime>(handle: &AppHandle<R>) -> bool {
    let mut shown = stay_shown()
        .lock()
        .unwrap_or_else(std::sync::PoisonError::into_inner);
    let language = handle.state::<AppState>().settings().language;
    let in_call = voice_in_call(handle);
    let line = keeping(handle, in_call).map(|keep| keep_line(language.as_str(), &keep));
    let has_keep = line.is_some();
    let next = (line.clone(), has_keep && in_call);
    // A call whose microphone type Android refused (the launcher was out of sight) asks
    // again on every tick, until the launcher is in front and Android gives it.
    let microphone_missing = next.1 && crate::stay::microphone_missing();
    if shown.as_ref() != Some(&next) || microphone_missing {
        let ok = crate::stay::tell(line.as_deref(), channel_name(language.as_str()), next.1);
        // Refused (nothing of the app's in front): asked again next time.
        if ok {
            *shown = Some(next);
        }
    }
    has_keep
}

/// Phones have no tray: a phone keeps the launcher with the notification of a
/// foreground service instead (stage 6, [`crate::stay`]), told every few seconds (and
/// immediately when a voice call starts or ends) what keeps it, and only when that changed.
#[cfg(mobile)]
pub fn start<R: Runtime>(app: &AppHandle<R>) {
    #[cfg(target_os = "android")]
    {
        let handle = app.clone();
        tauri::async_runtime::spawn(async move {
            // Since when the launcher has neither a screen nor anything that keeps it.
            let mut alone: Option<std::time::Instant> = None;
            let nudge = stay_nudge();
            loop {
                let tick_handle = handle.clone();
                let has_keep =
                    tauri::async_runtime::spawn_blocking(move || sync_stay_blocking(&tick_handle))
                        .await
                        .unwrap_or(true);
                // The screen went while the game played and the game has ended: the
                // service cannot be told to end without a screen, so the launcher ends
                // as it does when its screen closes with nothing running, and the
                // service's notification goes with its process.
                if crate::stay::screen_here() || has_keep {
                    alone = None;
                } else if left_alone(alone.get_or_insert_with(std::time::Instant::now).elapsed()) {
                    handle
                        .state::<AppState>()
                        .console()
                        .info("Launcher: no screen and nothing left to keep it, closing");
                    handle.state::<LifecycleController>().set_quit_intent();
                    handle.exit(0);
                    return;
                }
                tokio::select! {
                    _ = tokio::time::sleep(Duration::from_secs(3)) => {}
                    _ = nudge.notified() => {}
                }
            }
        });
    }
    #[cfg(not(target_os = "android"))]
    let _ = app;
}

/// How long a phone's launcher waits without a screen and with nothing to keep it before
/// it ends: Android brings the launcher's screen back by itself right after the game's.
#[cfg_attr(not(target_os = "android"), allow(dead_code))]
const ALONE_WAIT: Duration = Duration::from_secs(15);

/// Whether a phone's launcher, `alone` this long, ends.
#[cfg_attr(not(target_os = "android"), allow(dead_code))]
fn left_alone(alone: Duration) -> bool {
    alone >= ALONE_WAIT
}

/// What keeps the launcher on a phone while it is out of sight.
#[cfg_attr(not(target_os = "android"), allow(dead_code))]
#[derive(Debug, Clone, PartialEq, Eq)]
enum Keep {
    /// A world open to friends from here, or kept open asleep.
    World(Open),
    /// The game plays: the launcher supervises it, and friends see it.
    Game,
    /// An installation, a repair, a backup or a move goes on.
    Work,
    /// Waiting for an in-browser OAuth redirect on localhost: prevents Android's
    /// cached app freezer from pausing the loopback listener while the player
    /// completes Microsoft or cloud sign-in in the browser.
    SignIn,
    /// The player sits in a voice call with friends. Being signed in alone keeps
    /// nothing: a process kept for nothing but that showed a notification
    /// for ever and outlived its screen.
    Friends,
}

/// Pure choice of what keeps the launcher, the most telling first.
#[cfg_attr(not(target_os = "android"), allow(dead_code))]
fn keep_of(
    open: Option<Open>,
    current: Option<crate::storage::models::OperationKind>,
    hosting: bool,
    signing_in: bool,
    in_call: bool,
) -> Option<Keep> {
    use crate::storage::models::OperationKind;
    if let Some(open) = open {
        return Some(Keep::World(open));
    }
    match current {
        Some(OperationKind::Launch) => return Some(Keep::Game),
        Some(_) => return Some(Keep::Work),
        None if hosting => return Some(Keep::Work),
        None => {}
    }
    if signing_in {
        return Some(Keep::SignIn);
    }
    in_call.then_some(Keep::Friends)
}

#[cfg_attr(not(target_os = "android"), allow(dead_code))]
fn voice_in_call<R: Runtime>(app: &AppHandle<R>) -> bool {
    app.try_state::<std::sync::Arc<crate::voice::call::Voice>>()
        .is_some_and(|voice| voice.state().room.is_some())
}

#[cfg_attr(not(target_os = "android"), allow(dead_code))]
fn keeping<R: Runtime>(app: &AppHandle<R>, in_call: bool) -> Option<Keep> {
    let state = app.state::<AppState>();
    let activity = state.activity();
    let signing_in = state.auth_status().login_state == crate::state::dto::AccountState::SigningIn
        || state.launcher_account_signing_in()
        || app
            .try_state::<std::sync::Arc<crate::account_sync::service::AccountSync>>()
            .is_some_and(|sync| sync.is_connecting());
    keep_of(
        open_world(app),
        activity.current().map(|current| current.kind),
        activity.hosting().is_some(),
        signing_in,
        in_call,
    )
}

/// The notification's line for `keep`, in the launcher's language.
#[cfg_attr(not(target_os = "android"), allow(dead_code))]
fn keep_line(language: &str, keep: &Keep) -> String {
    match keep {
        Keep::World(open) => world_line(language, open),
        Keep::Game => crate::i18n::t(language, "tray.keepGame").to_owned(),
        Keep::Work => crate::i18n::t(language, "tray.keepWork").to_owned(),
        Keep::SignIn => crate::i18n::t(language, "tray.keepSignIn").to_owned(),
        Keep::Friends => crate::i18n::t(language, "tray.keepFriends").to_owned(),
    }
}

/// The name of the notification's channel in the system's settings.
#[cfg_attr(not(target_os = "android"), allow(dead_code))]
fn channel_name(language: &str) -> &'static str {
    crate::i18n::t(language, "tray.channelName")
}

/// Pending launcher update shown in the desktop tray menu.
#[cfg(desktop)]
#[derive(Debug, Clone, PartialEq, Eq)]
struct PendingUpdate {
    version: String,
    ready: bool,
}

#[cfg(desktop)]
fn pending_update<R: Runtime>(app: &AppHandle<R>) -> Option<PendingUpdate> {
    let view = app.state::<AppState>().update();
    let version = view.version?;
    match view.phase {
        crate::update::Phase::Ready => Some(PendingUpdate {
            version,
            ready: true,
        }),
        crate::update::Phase::Available | crate::update::Phase::Notice => Some(PendingUpdate {
            version,
            ready: false,
        }),
        _ => None,
    }
}

#[cfg(desktop)]
fn update_line(language: &str, update: &PendingUpdate) -> String {
    let key = if update.ready {
        "tray.updateReady"
    } else {
        "tray.updateAvailable"
    };
    crate::i18n::fmt(
        language,
        key,
        &[("version", crate::i18n::Arg::Text(&update.version))],
    )
}

/// Makes the menu again when what it shows changed.
#[cfg(desktop)]
fn refresh<R: Runtime>(app: &AppHandle<R>) {
    let language = app.state::<AppState>().settings().language;
    let open = open_world(app);
    let update = pending_update(app);
    let key = format!("{}\n{open:?}\n{update:?}", language.as_str());
    {
        let mut showing = SHOWING
            .get_or_init(Default::default)
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner);
        if *showing == key {
            return;
        }
        showing.clone_from(&key);
    }
    let handle = app.clone();
    queue_on_main_thread(app, move || {
        let Some(tray) = handle.tray_by_id(ID) else {
            return;
        };
        if let Ok(menu) = menu(&handle, language.as_str(), open.as_ref(), update.as_ref()) {
            let _ = tray.set_menu(Some(menu));
        }
        let mut lines = vec![NAME.to_owned()];
        if let Some(open) = &open {
            lines.push(world_line(language.as_str(), open));
        }
        if let Some(update) = &update {
            lines.push(update_line(language.as_str(), update));
        }
        let _ = tray.set_tooltip(Some(lines.join("\n")));
    });
}

#[cfg(desktop)]
fn menu<R: Runtime>(
    app: &AppHandle<R>,
    language: &str,
    open: Option<&Open>,
    update: Option<&PendingUpdate>,
) -> tauri::Result<Menu<R>> {
    let w = words(language);
    let menu = Menu::new(app)?;
    menu.append(&MenuItem::with_id(app, "open", w.open, true, None::<&str>)?)?;
    menu.append(&MenuItem::with_id(
        app,
        "chats",
        w.chats,
        true,
        None::<&str>,
    )?)?;
    if let Some(update) = update {
        menu.append(&PredefinedMenuItem::separator(app)?)?;
        let line = update_line(language, update);
        menu.append(&MenuItem::with_id(app, "update", line, true, None::<&str>)?)?;
    }
    if let Some(open) = open {
        menu.append(&PredefinedMenuItem::separator(app)?)?;
        let line = world_line(language, open);
        menu.append(&MenuItem::with_id(app, "world", line, false, None::<&str>)?)?;
        if !open.sleeping {
            menu.append(&MenuItem::with_id(
                app,
                "close_world",
                w.close_world,
                true,
                None::<&str>,
            )?)?;
        }
    }
    menu.append(&PredefinedMenuItem::separator(app)?)?;
    menu.append(&MenuItem::with_id(app, "quit", w.quit, true, None::<&str>)?)?;
    Ok(menu)
}

#[cfg(desktop)]
fn on_menu<R: Runtime>(app: &AppHandle<R>, id: &str) {
    let controller = app.state::<LifecycleController>();
    match id {
        "open" => controller.show_main_window(app),
        "chats" => {
            app.state::<Clicked>().put(Target::Chats);
            controller.show_main_window(app);
            let _ = app.emit_to(MAIN_WINDOW, EVENT, ());
        }
        "update" => {
            // Installing reads and checks the package: off the main thread, so the
            // window and the hang watch keep going (find-bugs P8). The window opens
            // only when there is nothing ready or the install could not start.
            // Settings changed and not saved yet are never lost to a restart: the
            // window opens, and its Restart now asks about them first.
            if let Some(updates) = app
                .try_state::<std::sync::Arc<crate::update::Updates>>()
                .map(|u| std::sync::Arc::clone(&u))
                && updates.is_ready()
                && !controller.unsaved()
            {
                let handle = app.clone();
                tauri::async_runtime::spawn_blocking(move || {
                    if updates.restart_now(&handle).is_err() {
                        handle
                            .state::<LifecycleController>()
                            .show_main_window(&handle);
                    }
                });
                return;
            }
            // A window made anew takes the request as its page starts.
            controller.ask_from_tray(crate::lifecycle::TrayAsk::Update);
            controller.show_main_window(app);
            let _ = app.emit_to(MAIN_WINDOW, "launcher://open-update", ());
        }
        "close_world" => {
            if let Some(worlds) = app.try_state::<std::sync::Arc<crate::worlds::app::Worlds>>() {
                let worlds = std::sync::Arc::clone(&worlds);
                tauri::async_runtime::spawn(async move { worlds.stop_hosting().await });
            }
        }
        "quit" => quit(app),
        _ => {}
    }
}

/// «Quit» from the tray: as the launcher's own Quit. With a game, a job or a
/// world running, the window opens and asks what to do with it; with settings not
/// saved yet, the window asks about them first.
fn quit<R: Runtime>(app: &AppHandle<R>) {
    let controller = app.state::<LifecycleController>();
    let state = app.state::<AppState>();
    let activity = state.activity();
    if !activity.is_busy() {
        // Changes not saved are held only by a window that is there.
        if controller.unsaved() && app.get_webview_window(MAIN_WINDOW).is_some() {
            controller.show_main_window(app);
            let _ = app.emit_to(
                MAIN_WINDOW,
                crate::lifecycle::UNSAVED_CLOSE_EVENT,
                serde_json::json!({ "quit": true }),
            );
            return;
        }
        controller.set_quit_intent();
        app.exit(0);
        return;
    }
    let hosting = activity.hosting().is_some();
    // A window made anew takes the question as its page starts.
    controller.ask_from_tray(crate::lifecycle::TrayAsk::Quit { hosting });
    controller.show_main_window(app);
    let _ = app.emit(
        QUIT_REQUESTED_EVENT,
        serde_json::json!({ "hosting": hosting }),
    );
}

/// How long a world open to friends may stay empty while the launcher's window
/// is closed, before it saves and closes by itself.
pub const EMPTY_FOR: Duration = Duration::from_secs(30 * 60);

/// What the empty world watch does at one look.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Empty {
    /// Nothing to watch: the window is there, the world has players or none is open.
    Watching(Option<std::time::Instant>),
    /// The world was empty long enough: close it.
    Close,
}

/// The empty world watch, pure: `since` is when the world was first seen empty
/// with the window closed.
fn look_empty(
    since: Option<std::time::Instant>,
    now: std::time::Instant,
    open_and_empty: bool,
    window: bool,
) -> Empty {
    if !open_and_empty || window {
        return Empty::Watching(None);
    }
    let since = since.unwrap_or(now);
    if now.duration_since(since) >= EMPTY_FOR {
        Empty::Close
    } else {
        Empty::Watching(Some(since))
    }
}

/// Closes a world open to friends that stayed empty for [`EMPTY_FOR`] while
/// the launcher's window was closed, and says so in a notification; never a
/// world kept open.
pub fn watch_empty_world<R: Runtime>(app: &AppHandle<R>) {
    let handle = app.clone();
    tauri::async_runtime::spawn(async move {
        let mut since = None;
        loop {
            tokio::time::sleep(Duration::from_secs(30)).await;
            let Some(worlds) = handle
                .try_state::<std::sync::Arc<crate::worlds::app::Worlds>>()
                .map(|w| std::sync::Arc::clone(&w))
            else {
                continue;
            };
            let hosting = worlds.view().hosting;
            // A world kept open is never closed for being empty.
            let kept_open = worlds.duty_look().is_some_and(|l| l.keep_open);
            let empty = !kept_open
                && hosting.as_ref().is_some_and(|h| {
                    h.phase == crate::worlds::host::Phase::Ready && h.players.is_empty()
                });
            let window = handle.get_webview_window(MAIN_WINDOW).is_some();
            match look_empty(since, std::time::Instant::now(), empty, window) {
                Empty::Watching(next) => since = next,
                Empty::Close => {
                    since = None;
                    let named = open_world(&handle).map(|o| o.name).unwrap_or_default();
                    let room = hosting.map(|h| h.room).unwrap_or_default();
                    worlds.stop_hosting().await;
                    tell_closed(&handle, &named, &room);
                    end_when_left_alone(&handle);
                }
            }
        }
    });
}

/// Whether a launcher with no window ends once the world it kept open is closed: with
/// no tray to stay in, or when closing the window should have ended it.
fn ends_without_world(tray: bool, close: crate::storage::models::CloseWindow) -> bool {
    !tray || close == crate::storage::models::CloseWindow::Quit
}

/// After the empty world closed: a launcher with no window, no run and nowhere to stay
/// ends, as closing its window would have done without the world.
fn end_when_left_alone<R: Runtime>(app: &AppHandle<R>) {
    let state = app.state::<AppState>();
    if app.get_webview_window(MAIN_WINDOW).is_some()
        || state.activity().is_busy()
        || !ends_without_world(available(), state.settings().close_window)
    {
        return;
    }
    app.state::<LifecycleController>().set_quit_intent();
    app.exit(0);
}

fn tell_closed<R: Runtime>(app: &AppHandle<R>, name: &str, room: &str) {
    let language = app.state::<AppState>().settings().language;
    tell_world(app, room, closed_words(language.as_str(), name));
}

/// A notification about the world of `room`; a click opens its room.
pub(crate) fn tell_world<R: Runtime>(app: &AppHandle<R>, room: &str, body: String) {
    use tauri_plugin_notification::NotificationExt as _;
    if !crate::lifecycle::can_notify() {
        return;
    }
    let mut note = app.notification().builder().title(NAME).body(body);
    let target = Target::World(room.to_owned());
    if Target::from_extra(&target.extra()).is_some() {
        note = note.extra(crate::clicked::KEY, target.extra());
    }
    let _ = note.show();
}

fn closed_words(language: &str, name: &str) -> String {
    let name = short(name);
    crate::i18n::fmt(
        language,
        "tray.worldClosedIdle",
        &[("name", crate::i18n::Arg::Text(&name))],
    )
}

/// The launcher's own folder for the icon's file, for the player only.
fn icon_folder<R: Runtime>(app: &AppHandle<R>) -> Option<PathBuf> {
    let folder = app.state::<AppState>().data_root()?.tray_icon_dir();
    private_folder(&folder).then_some(folder)
}

/// Makes the folder if needed and keeps it for the player alone; a link or a
/// file in its place is refused.
#[cfg(unix)]
fn private_folder(folder: &Path) -> bool {
    use std::os::unix::fs::{DirBuilderExt as _, PermissionsExt as _};
    if std::fs::DirBuilder::new()
        .recursive(true)
        .mode(0o700)
        .create(folder)
        .is_err()
    {
        return false;
    }
    match std::fs::symlink_metadata(folder) {
        Ok(meta) if meta.is_dir() => {
            std::fs::set_permissions(folder, std::fs::Permissions::from_mode(0o700)).is_ok()
        }
        _ => false,
    }
}

#[cfg(not(unix))]
fn private_folder(_folder: &Path) -> bool {
    true
}

/// Whether this system can show the icon: always on Windows and macOS; on
/// Linux when the AppIndicator library is there to load (without it the
/// library's loader would end the launcher).
fn can_show() -> bool {
    if !cfg!(target_os = "linux") {
        return true;
    }
    let mut folders: Vec<PathBuf> = Vec::new();
    if let Some(paths) = std::env::var_os("LD_LIBRARY_PATH") {
        folders.extend(std::env::split_paths(&paths).filter(|p| p.is_absolute()));
    }
    if let Some(appdir) = std::env::var_os("APPDIR").map(PathBuf::from)
        && appdir.is_absolute()
    {
        folders.push(appdir.join("usr/lib"));
    }
    folders.extend(SYSTEM_FOLDERS.iter().map(PathBuf::from));
    folders.extend(configured_folders(Path::new("/etc/ld.so.conf.d")));
    folders
        .iter()
        .any(|folder| LIBRARIES.iter().any(|name| loadable(&folder.join(name))))
}

/// Whether a library file is one this build could load: a file whose ELF
/// header says the same word size, byte order and machine as this program.
/// A library for another machine would end the launcher when loaded.
fn loadable(path: &Path) -> bool {
    use std::io::Read as _;
    let Ok(file) = std::fs::File::open(path) else {
        return false;
    };
    if !file.metadata().is_ok_and(|meta| meta.is_file()) {
        return false;
    }
    let mut header = [0_u8; 20];
    if file.take(20).read_exact(&mut header).is_err() {
        return false;
    }
    elf_fits(&header)
}

/// The ELF machine numbers of the builds the launcher ships.
fn elf_fits(header: &[u8; 20]) -> bool {
    let machine = if cfg!(target_endian = "little") {
        u16::from_le_bytes([header[18], header[19]])
    } else {
        u16::from_be_bytes([header[18], header[19]])
    };
    let class = if cfg!(target_pointer_width = "64") {
        2
    } else {
        1
    };
    let order = if cfg!(target_endian = "little") { 1 } else { 2 };
    let ours = match std::env::consts::ARCH {
        "x86_64" => Some(62),
        "aarch64" => Some(183),
        "x86" => Some(3),
        "arm" => Some(40),
        "riscv64" => Some(243),
        _ => None,
    };
    header[..4] == *b"\x7fELF"
        && header[4] == class
        && header[5] == order
        && ours.is_none_or(|ours| machine == ours)
}

/// The files the AppIndicator loader opens, in its order.
const LIBRARIES: [&str; 2] = ["libayatana-appindicator3.so.1", "libappindicator3.so.1"];

/// Where distributions keep their libraries.
const SYSTEM_FOLDERS: [&str; 10] = [
    "/usr/lib",
    "/usr/lib64",
    "/lib",
    "/lib64",
    "/usr/local/lib",
    "/usr/lib/x86_64-linux-gnu",
    "/usr/lib/aarch64-linux-gnu",
    "/lib/x86_64-linux-gnu",
    "/lib/aarch64-linux-gnu",
    "/usr/lib/arm-linux-gnueabihf",
];

/// The folders the system's loader is told about in `ld.so.conf.d`: absolute
/// paths, one per line; includes and comments are skipped. Bounded.
fn configured_folders(dir: &Path) -> Vec<PathBuf> {
    let Ok(entries) = std::fs::read_dir(dir) else {
        return Vec::new();
    };
    let mut folders = Vec::new();
    for entry in entries.flatten().take(64) {
        let path = entry.path();
        if path.extension().and_then(|e| e.to_str()) != Some("conf") {
            continue;
        }
        let Ok(meta) = entry.metadata() else { continue };
        if !meta.is_file() || meta.len() > 16 * 1024 {
            continue;
        }
        let Ok(text) = std::fs::read_to_string(&path) else {
            continue;
        };
        folders.extend(
            text.lines()
                .map(str::trim)
                .filter(|line| line.starts_with('/'))
                .take(64)
                .map(PathBuf::from),
        );
    }
    folders
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn with_nowhere_to_stay_the_launcher_ends_after_the_empty_world() {
        use crate::storage::models::CloseWindow;
        for close in CloseWindow::ALL {
            assert!(ends_without_world(false, close), "{close:?} with no tray");
        }
        assert!(ends_without_world(true, CloseWindow::Quit));
        assert!(!ends_without_world(true, CloseWindow::Tray));
        assert!(!ends_without_world(true, CloseWindow::Ask));
    }

    #[test]
    fn a_phone_alone_waits_for_its_screen_before_it_ends() {
        assert!(!left_alone(Duration::ZERO));
        assert!(!left_alone(ALONE_WAIT - Duration::from_millis(1)));
        assert!(left_alone(ALONE_WAIT));
    }

    #[test]
    fn a_phone_is_kept_for_the_most_telling_reason() {
        use crate::storage::models::OperationKind;
        let open = Open {
            name: "Дом".to_owned(),
            players: 2,
            sleeping: false,
        };
        assert_eq!(
            keep_of(
                Some(open.clone()),
                Some(OperationKind::Launch),
                true,
                true,
                true
            ),
            Some(Keep::World(open))
        );
        assert_eq!(
            keep_of(None, Some(OperationKind::Launch), false, true, false),
            Some(Keep::Game)
        );
        for work in [
            OperationKind::Install,
            OperationKind::Backup,
            OperationKind::Relocate,
        ] {
            assert_eq!(
                keep_of(None, Some(work), false, true, false),
                Some(Keep::Work)
            );
        }
        assert_eq!(keep_of(None, None, true, true, false), Some(Keep::Work));
        // An in-browser OAuth sign-in keeps the launcher alive.
        assert_eq!(keep_of(None, None, false, true, false), Some(Keep::SignIn));
        // A voice call keeps it.
        assert_eq!(keep_of(None, None, false, false, true), Some(Keep::Friends));
        // Nothing going on keeps nothing, signed in or not.
        assert_eq!(keep_of(None, None, false, false, false), None);
    }

    #[test]
    fn the_phone_notification_speaks_the_launchers_language() {
        assert_eq!(keep_line("ru", &Keep::Game), "Игра запущена");
        assert_eq!(keep_line("en", &Keep::Friends), "Connected to friends");
        assert_eq!(keep_line("en", &Keep::SignIn), "Signing in");
        assert_eq!(keep_line("ar", &Keep::Work), "المشغّل يجهّز الملفات");
        // An unknown or broken language falls back to the source language.
        assert_eq!(keep_line("", &Keep::Game), "The game is running");
        assert_eq!(keep_line("zz-junk", &Keep::Game), "The game is running");
        let open = Open {
            name: "Дом\u{202e}\n".repeat(40),
            players: 1,
            sleeping: true,
        };
        let line = keep_line("ru", &Keep::World(open));
        assert!(line.starts_with("Мир «Дом"));
        assert!(!line.contains('\u{202e}') && !line.contains('\n'));
        assert!(line.chars().count() < 100);
        assert_eq!(channel_name("ru"), "Работа в фоне");
        assert_eq!(channel_name("x"), "In the background");
    }

    #[test]
    fn only_a_library_for_this_machine_counts() {
        let elf = |class: u8, order: u8, machine: u16| {
            let mut header = [0_u8; 20];
            header[..4].copy_from_slice(b"\x7fELF");
            header[4] = class;
            header[5] = order;
            header[18..20].copy_from_slice(&machine.to_le_bytes());
            header
        };
        let ours = match std::env::consts::ARCH {
            "x86_64" => 62,
            "aarch64" => 183,
            _ => return,
        };
        assert!(elf_fits(&elf(2, 1, ours)));
        assert!(!elf_fits(&elf(1, 1, ours)));
        assert!(!elf_fits(&elf(2, 2, ours)));
        assert!(!elf_fits(&elf(2, 1, if ours == 62 { 183 } else { 62 })));
        assert!(!elf_fits(&[0; 20]));
        let dir = tempfile::tempdir().unwrap();
        let junk = dir.path().join("libappindicator3.so.1");
        std::fs::write(&junk, b"not a library").unwrap();
        assert!(!loadable(&junk));
        assert!(!loadable(dir.path()));
        let real = dir.path().join("lib.so");
        std::fs::write(&real, elf(2, 1, ours)).unwrap();
        assert!(loadable(&real));
    }

    #[cfg(unix)]
    #[test]
    fn the_icon_folder_is_the_players_alone() {
        use std::os::unix::fs::PermissionsExt as _;
        let dir = tempfile::tempdir().unwrap();
        let folder = dir.path().join("cache").join("tray-icon");
        assert!(private_folder(&folder));
        let mode = std::fs::metadata(&folder).unwrap().permissions().mode();
        assert_eq!(mode & 0o777, 0o700);
        // A link put in its place is refused, not followed.
        let elsewhere = dir.path().join("elsewhere");
        std::fs::create_dir(&elsewhere).unwrap();
        let link = dir.path().join("link");
        std::os::unix::fs::symlink(&elsewhere, &link).unwrap();
        assert!(!private_folder(&link));
        let file = dir.path().join("file");
        std::fs::write(&file, b"").unwrap();
        assert!(!private_folder(&file));
    }

    #[test]
    fn the_menu_speaks_the_launchers_language() {
        assert_eq!(words("ru").quit, "Выход");
        assert_eq!(words("ar").open, "فتح المشغّل");
        assert_eq!(words("en").chats, "Chats");
        assert_eq!(words("zz"), words("en"));
        assert_eq!(words(""), words("en"));
        let open = |name: &str, players: usize, sleeping: bool| Open {
            name: name.to_owned(),
            players,
            sleeping,
        };
        assert_eq!(
            world_line("ru", &open("Деревня", 3, false)),
            "Мир «Деревня» открыт: в игре 3"
        );
        assert_eq!(
            world_line("en", &open("Base", 1, false)),
            "“Base” is open: 1 playing"
        );
        assert_eq!(
            world_line("ru", &open("Деревня", 0, true)),
            "Мир «Деревня» спит: друзья могут войти"
        );
    }

    #[test]
    fn a_world_name_fits_one_menu_line() {
        assert_eq!(short("  Our\nbase\t "), "Our base");
        let long = "x".repeat(200);
        let cut = short(&long);
        assert_eq!(cut.chars().count(), MAX_NAME);
        assert!(cut.ends_with('…'));
        assert_eq!(short("\u{202e}live\u{2066}"), "live");
    }

    #[test]
    fn an_empty_world_closes_after_half_an_hour_without_the_window() {
        let start = std::time::Instant::now();
        let at = |minutes: u64| start + Duration::from_secs(minutes * 60);
        // Seen empty with the window closed: the watch starts.
        assert_eq!(
            look_empty(None, at(0), true, false),
            Empty::Watching(Some(at(0)))
        );
        assert_eq!(
            look_empty(Some(at(0)), at(29), true, false),
            Empty::Watching(Some(at(0)))
        );
        assert_eq!(look_empty(Some(at(0)), at(30), true, false), Empty::Close);
        // A player who comes, or the window opened, starts it over.
        assert_eq!(
            look_empty(Some(at(0)), at(29), false, false),
            Empty::Watching(None)
        );
        assert_eq!(
            look_empty(Some(at(0)), at(29), true, true),
            Empty::Watching(None)
        );
        assert_eq!(
            look_empty(None, at(40), true, false),
            Empty::Watching(Some(at(40)))
        );
        assert!(closed_words("ru", "База").contains("«База»"));
    }

    #[test]
    fn the_loaders_folders_come_from_its_config() {
        let dir = tempfile::tempdir().unwrap();
        std::fs::write(
            dir.path().join("a.conf"),
            "# comment\n/opt/lib\ninclude other\nrelative/lib\n  /usr/lib/extra  \n",
        )
        .unwrap();
        std::fs::write(dir.path().join("b.txt"), "/not/read\n").unwrap();
        let mut found = configured_folders(dir.path());
        found.sort();
        assert_eq!(
            found,
            [PathBuf::from("/opt/lib"), PathBuf::from("/usr/lib/extra")]
        );
        assert!(configured_folders(&dir.path().join("missing")).is_empty());
    }
}
