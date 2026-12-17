//! Videos and streams of the feed: in the launcher's player window, or
//! in the system browser.
//!
//! The player window shows feed.lapi.sh's play page, which holds only the
//! provider's embedded player. The window has no capability (its own file
//! grants nothing, and no remote origin is named), so its pages cannot call
//! the launcher. It goes nowhere but the play pages and the embedded players
//! they hold; a link that would open another window opens in the browser
//! when the launcher may open it there, and nothing otherwise.

use tauri::{AppHandle, Manager, Runtime};
#[cfg(not(target_os = "android"))]
use tauri::{WebviewUrl, WebviewWindowBuilder};
use url::Url;

use super::model::{Lang, twitch_login, video_id};

/// The player window's label; `capabilities/player.json` grants it nothing.
pub const WINDOW: &str = "player";
const PLAY_HOST: &str = "feed.lapi.sh";
/// Runs in every frame of the player window and reports loads and errors
/// through the play page's title (the owner asked for the player's details in the
/// console).
#[cfg(not(target_os = "android"))]
const DEBUG_SCRIPT: &str = include_str!("player_debug.js");
/// A spinner over the play page until the player's frame has loaded.
#[cfg(not(target_os = "android"))]
const LOADING_SCRIPT: &str = include_str!("player_loading.js");
/// Titles that carry a debug line start with this; `DEBUG_SCRIPT` sets it.
#[cfg(not(target_os = "android"))]
const DEBUG_MARK: &str = "\u{2063}player\u{2063}";
/// Longest line the console takes from the player window.
const DEBUG_LINE: usize = 300;

/// What plays.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Target {
    /// A YouTube video by its id.
    Video(String),
    /// A Twitch stream by its channel's login.
    Stream(String),
}

impl Target {
    /// `yt` with a video id, or `twitch` with a login; anything else is `None`.
    pub fn parse(kind: &str, id: &str) -> Option<Self> {
        match kind {
            "yt" if video_id(id) => Some(Self::Video(id.to_owned())),
            "twitch" if twitch_login(id) => Some(Self::Stream(id.to_owned())),
            _ => None,
        }
    }

    /// The play page for the player window.
    pub fn player_url(&self, lang: Lang) -> Url {
        let path = match self {
            Self::Video(id) => format!("yt/{id}"),
            Self::Stream(login) => format!("twitch/{login}"),
        };
        let mut url = Url::parse(&format!("https://{PLAY_HOST}/play/{path}"))
            .unwrap_or_else(|_| unreachable_url());
        url.query_pairs_mut().append_pair("lang", lang.as_str());
        url
    }

    /// The provider's own page, for the browser.
    pub fn browser_url(&self) -> Url {
        let raw = match self {
            Self::Video(id) => format!("https://www.youtube.com/watch?v={id}"),
            Self::Stream(login) => format!("https://www.twitch.tv/{login}"),
        };
        Url::parse(&raw).unwrap_or_else(|_| unreachable_url())
    }
}

/// The ids are checked before an address is made, so this is never used.
fn unreachable_url() -> Url {
    Url::parse("about:blank").expect("about:blank is an address")
}

fn plain_https(url: &Url) -> bool {
    url.scheme() == "https"
        && url.port().is_none()
        && url.username().is_empty()
        && url.password().is_none()
}

/// Where the player window may go: the play pages, and the embedded players
/// they frame (on Linux and macOS a frame's navigation asks here too).
pub fn navigation_allowed(url: &Url) -> bool {
    if url.scheme() == "about" {
        return matches!(url.path(), "blank" | "srcdoc");
    }
    if !plain_https(url) {
        return false;
    }
    let path = url.path();
    match url.host_str() {
        Some(PLAY_HOST) => {
            let page = path
                .strip_prefix("/play/yt/")
                .map(video_id)
                .or_else(|| path.strip_prefix("/play/twitch/").map(twitch_login));
            page == Some(true)
        }
        Some("www.youtube-nocookie.com") => path.starts_with("/embed/"),
        Some("player.twitch.tv") => true,
        _ => false,
    }
}

/// Opens `url` in the system browser if it is a link the feed may open
/// (`model::link`, within `external::check_allowed`).
pub fn open_in_browser<R: Runtime>(app: &AppHandle<R>, url: &str) -> bool {
    use tauri_plugin_opener::OpenerExt;
    if !super::model::link(url) {
        return false;
    }
    match crate::external::check_allowed(url) {
        Ok(url) => app.opener().open_url(url.as_str(), None::<&str>).is_ok(),
        Err(_) => false,
    }
}

/// Opens one of our links to any site (`model::web_link`) in the
/// system browser: never in a window or webview of the launcher.
pub fn open_web_link<R: Runtime>(app: &AppHandle<R>, url: &str) -> bool {
    use tauri_plugin_opener::OpenerExt;
    if !super::model::web_link(url) {
        return false;
    }
    // The parsed form, as every browser reads it.
    url::Url::parse(url).is_ok_and(|url| app.opener().open_url(url.as_str(), None::<&str>).is_ok())
}

/// The address without its query, as the console shows it.
fn short(url: &Url) -> String {
    format!("{}{}", url.host_str().unwrap_or(url.scheme()), url.path())
}

/// One line about the player window in the launcher's console, without
/// control characters and bounded.
fn debug<R: Runtime>(app: &AppHandle<R>, line: &str) {
    if let Some(state) = app.try_state::<crate::state::AppState>() {
        let line: String = line
            .chars()
            .map(|c| if c.is_control() { ' ' } else { c })
            .take(DEBUG_LINE)
            .collect();
        state.console().info(format!("Player: {line}"));
    }
}

/// The player window's first size, in logical pixels.
#[cfg(not(target_os = "android"))]
const PLAYER_SIZE: (f64, f64) = (960.0, 600.0);

/// The launcher window's place and size in logical pixels: x, y, width,
/// height.
#[cfg(not(target_os = "android"))]
fn launcher_frame<R: Runtime>(app: &AppHandle<R>) -> Option<(f64, f64, f64, f64)> {
    let main = app.get_webview_window(crate::lifecycle::MAIN_WINDOW)?;
    if main.is_minimized().unwrap_or(false) {
        return None;
    }
    let scale = main.scale_factor().ok()?;
    let place = main.outer_position().ok()?.to_logical::<f64>(scale);
    let size = main.outer_size().ok()?.to_logical::<f64>(scale);
    Some((place.x, place.y, size.width, size.height))
}

/// Where a window of `size` stands over the middle of `frame` (x, y, width,
/// height); never above or before the frame's corner, so its title bar stays
/// in reach over a launcher smaller than it.
#[cfg(not(target_os = "android"))]
pub(crate) fn centred_over(frame: (f64, f64, f64, f64), size: (f64, f64)) -> (f64, f64) {
    let (x, y, width, height) = frame;
    (
        (x + (width - size.0) / 2.0).max(x).round(),
        (y + (height - size.1) / 2.0).max(y).round(),
    )
}

/// Shows `url` in the player window: the one window is reused, made on
/// first use. Always queued on the main thread, never inline (a window
/// built inline on the main thread opens empty on Windows).
pub fn show_player_window<R: Runtime>(app: &AppHandle<R>, url: Url, title: String) {
    if !navigation_allowed(&url) || url.host_str() != Some(PLAY_HOST) {
        return;
    }
    // A phone plays in a screen of the app's own (`super::phone`), never a second window.
    #[cfg(target_os = "android")]
    {
        let handle = app.clone();
        let language = app
            .try_state::<crate::state::AppState>()
            .map(|state| state.settings().language.as_str().to_owned())
            .unwrap_or_default();
        let back = crate::i18n::t(&language, "phoneEditor.back");
        // Off the async threads: the Kotlin side's answer is waited for.
        let _ = std::thread::Builder::new()
            .name("feed-player".to_owned())
            .spawn(move || {
                let opened = super::phone::play(&url, &title, back);
                let outcome = if opened { "opened" } else { "did not open" };
                debug(&handle, &format!("{outcome} {} on the phone", short(&url)));
            });
    }
    #[cfg(not(target_os = "android"))]
    show_window(app, url, title);
}

/// The player window of a computer (and of any phone but Android's).
#[cfg(not(target_os = "android"))]
fn show_window<R: Runtime>(app: &AppHandle<R>, url: Url, title: String) {
    let handle = app.clone();
    crate::lifecycle::queue_on_main_thread(app, move || {
        let engine = tauri::webview_version().unwrap_or_else(|_| "unknown".into());
        debug(
            &handle,
            &format!("opening {} (web engine {engine})", short(&url)),
        );
        if let Some(window) = handle.get_webview_window(WINDOW) {
            let _ = window.navigate(url);
            let _ = window.set_title(&title);
            #[cfg(desktop)]
            let _ = window.unminimize();
            let _ = window.show();
            let _ = window.set_focus();
            return;
        }
        let opener = handle.clone();
        let (loads, titles, navigations) = (handle.clone(), handle.clone(), handle.clone());
        let _opening = crate::watchdog::busy(crate::watchdog::Work::Window(WINDOW));
        let builder = WebviewWindowBuilder::new(&handle, WINDOW, WebviewUrl::External(url));
        // Over the middle of the launcher, else of the screen.
        let builder = match launcher_frame(&handle) {
            Some(frame) => {
                let (x, y) = centred_over(frame, PLAYER_SIZE);
                builder.position(x, y)
            }
            #[cfg(desktop)]
            None => builder.center(),
            // A phone's window is the whole screen.
            #[cfg(mobile)]
            None => builder,
        };
        let built = builder
            .title(&title)
            .inner_size(PLAYER_SIZE.0, PLAYER_SIZE.1)
            .min_inner_size(480.0, 300.0)
            // Nothing of the window's pages stays on the computer.
            .incognito(true)
            .disable_drag_drop_handler()
            .on_navigation(move |url| {
                let allowed = navigation_allowed(url);
                if !allowed {
                    debug(&navigations, &format!("blocked going to {}", short(url)));
                }
                allowed
            })
            .initialization_script_for_all_frames(DEBUG_SCRIPT)
            .initialization_script(LOADING_SCRIPT)
            // Black like the play page from the first frame, not white.
            .background_color(tauri::window::Color(0, 0, 0, 255))
            .on_page_load(move |_, payload| {
                let event = match payload.event() {
                    tauri::webview::PageLoadEvent::Started => "loading",
                    tauri::webview::PageLoadEvent::Finished => "loaded",
                };
                debug(&loads, &format!("{event} {}", short(payload.url())));
            })
            .on_document_title_changed(move |_, title| {
                if let Some(line) = title.strip_prefix(DEBUG_MARK) {
                    debug(&titles, line);
                }
            })
            // "Open in browser" and the players' own links: the browser, when
            // the launcher may open the address; never a new window here.
            .on_new_window(move |url, _| {
                let opened = open_in_browser(&opener, url.as_str());
                let outcome = if opened {
                    "opened in the browser"
                } else {
                    "refused"
                };
                debug(&opener, &format!("link to {}: {outcome}", short(&url)));
                tauri::webview::NewWindowResponse::Deny
            })
            .build();
        match built {
            Ok(window) => {
                let _ = window.set_focus();
            }
            Err(error) => {
                if let Some(state) = handle.try_state::<crate::state::AppState>() {
                    state
                        .console()
                        .warn(format!("Feed: the player window did not open: {error}"));
                }
            }
        }
    });
}
