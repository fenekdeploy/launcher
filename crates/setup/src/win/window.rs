//! The installer's window: one Win32 window drawn with Direct2D, three screens
//! and a few states, keyboard and mouse. It is the installer's own process, not the
//! launcher's: no WebView here, so its folder dialogs run inside its own messages.

use std::cell::{Cell, RefCell};
use std::ops::{Deref, DerefMut};
use std::path::Path;
use std::time::{Duration, Instant};

use windows::Win32::Foundation::{
    CloseHandle, ERROR_ALREADY_EXISTS, GetLastError, HANDLE, HWND, LPARAM, LRESULT, POINT, RECT,
    WPARAM,
};
use windows::Win32::Graphics::Gdi::{
    BeginPaint, EndPaint, GetMonitorInfoW, InvalidateRect, MONITOR_DEFAULTTONEAREST, MONITORINFO,
    MonitorFromWindow, PAINTSTRUCT, ScreenToClient,
};
use windows::Win32::System::Com::{COINIT_APARTMENTTHREADED, CoInitializeEx};
use windows::Win32::System::LibraryLoader::GetModuleHandleW;
use windows::Win32::System::Threading::CreateMutexW;
use windows::Win32::UI::Input::KeyboardAndMouse::{
    GetKeyState, ReleaseCapture, SetCapture, TME_LEAVE, TRACKMOUSEEVENT, TrackMouseEvent, VK_DOWN,
    VK_END, VK_ESCAPE, VK_HOME, VK_LEFT, VK_NEXT, VK_PRIOR, VK_RETURN, VK_RIGHT, VK_SHIFT,
    VK_SPACE, VK_TAB, VK_UP,
};
use windows::Win32::UI::WindowsAndMessaging::{
    CS_HREDRAW, CS_VREDRAW, CreateWindowExW, DefWindowProcW, DestroyIcon, DestroyWindow,
    DispatchMessageW, FindWindowW, GWLP_USERDATA, GetCaretBlinkTime, GetClientRect, GetCursorPos,
    GetMessageW, GetSystemMetrics, GetWindowLongPtrW, GetWindowRect, HICON, HTCLIENT, ICON_BIG,
    ICON_SMALL, IDC_ARROW, IDC_HAND, IDC_IBEAM, IsIconic, IsWindowVisible, KillTimer, LoadCursorW,
    MSG, PostMessageW, PostQuitMessage, RegisterClassExW, SM_CXSCREEN, SM_CYSCREEN,
    SMTO_ABORTIFHUNG, SMTO_BLOCK, SW_MINIMIZE, SW_RESTORE, SW_SHOW, SWP_NOACTIVATE, SWP_NOZORDER,
    SendMessageTimeoutW, SendMessageW, SetCursor, SetForegroundWindow, SetTimer, SetWindowLongPtrW,
    SetWindowPos, SetWindowTextW, ShowWindow, TranslateMessage, WINDOW_STYLE, WM_APP,
    WM_CANCELMODE, WM_CAPTURECHANGED, WM_CHAR, WM_CLOSE, WM_DESTROY, WM_DPICHANGED,
    WM_ENTERSIZEMOVE, WM_EXITSIZEMOVE, WM_GETOBJECT, WM_KEYDOWN, WM_LBUTTONDOWN, WM_LBUTTONUP,
    WM_MOUSEMOVE, WM_MOUSEWHEEL, WM_MOVE, WM_NCDESTROY, WM_NULL, WM_PAINT, WM_SETCURSOR,
    WM_SETICON, WM_SETTINGCHANGE, WM_SIZE, WM_TIMER, WNDCLASSEXW, WS_CAPTION, WS_EX_APPWINDOW,
    WS_MINIMIZEBOX, WS_OVERLAPPED, WS_SYSMENU,
};
use windows::core::{HSTRING, PCWSTR, w};

use super::ask::Asker;
use super::mend::{self, Checker, Mender};
use super::render::{Drawn, Renderer, Target};
use super::scan::Scanner;
use super::shell::{self, Taskbar};
use super::trust;
use super::uia;
use super::unwork::{self, Counter, Remover};
use super::work::{self, Stage, Worker};
use crate::admin::{Access, Prepare};
use crate::args::{Args, Mend};
use crate::compat;
use crate::elevate;
use crate::engine::{self, Disk};
use crate::found::Bases;
use crate::health::Trouble;
use crate::help::{self, Look, Topic};
use crate::log;
use crate::outcome::{self, Admin, Ended, Kind, Outcome, Step, Webview};
use crate::place;
use crate::plan::{self, Env, FolderState, Folders, Plan};
use crate::reason::{self, End};
use crate::remove;
use crate::report;
use crate::sys;
use crate::ui::layout::{
    self, Folder, Help, Leads, MendPhase, Model, Phase, Present, Progress, Removal, Scanned,
    Screen, SpaceNote,
};
use crate::ui::picker::{self, Picker};
use crate::ui::text::Lang;
use crate::ui::theme;
use crate::ui::{Action, Item, Rect, access};
use crate::uninstall::{self, Target as Launcher};
use crate::version;
use crate::webview;
use crate::winpath;

const CLASS: PCWSTR = w!("FenekLauncherSetup");
const TIMER: usize = 1;
/// The language list's search field's caret blinks with this one.
const CARET_TIMER: usize = 2;
/// Watches the "Tell us" report: a failure stops the main timer, and the report is sent
/// from the failure screen.
const REPORT_TIMER: usize = 3;
/// Posted to close the window once the current message is done.
const WM_QUIT_WINDOW: u32 = WM_APP + 1;
/// In Win32_UI_Controls, which is not otherwise needed.
const WM_MOUSELEAVE: u32 = 0x02a3;

/// Our pages; they come with the site.
const TERMS_URL: &str = "https://fenek.to/terms";
const PRIVACY_URL: &str = "https://fenek.to/privacy";
const STATS_URL: &str = "https://fenek.to/privacy#stats";
/// "Help translate" under the language list: the site's page for writing to us.
const HELP_URL: &str = "https://fenek.to/contact/";
/// Our Discord, for a player who sent a report and wants to talk.
const DISCORD_URL: &str = "https://fenek.to/ds";
/// How our files are checked.
const SAFETY_URL: &str = "https://fenek.to/safe/";
/// Microsoft's own page for a new password.
const PASSWORD_URL: &str = "https://account.live.com/password/reset";

/// How long the window waits for the look at the launcher before it shows itself: a
/// quick one goes unseen, with no screen flashing by.
const CHECK_FIRST: Duration = Duration::from_millis(500);

/// Exit codes of the window (the silent ones are in `main`).
const CLOSED: u8 = 10;
const ALREADY_RUNNING: u8 = 14;

/// A menu or dialog with a message loop of its own: it runs while no part of the
/// window's state is borrowed, since its messages come back to the window.
#[derive(Debug, Clone)]
enum Modal {
    /// The data folder (`true`) or the program's.
    Folder(bool),
    /// UAC prompt for folders only an administrator can create.
    Elevate(Plan),
}

struct App {
    hwnd: HWND,
    env: Env,
    base: Args,
    model: Model,
    /// The player picked a language here: it goes to the launcher.
    lang_chosen: bool,
    data_chosen: Option<String>,
    program_chosen: Option<String>,
    /// This computer's cloud and network folders, read once; none on an
    /// update, whose data stays where it is (the launcher offers the move).
    places: Option<data_place::Places>,
    renderer: Renderer,
    /// The scale the window was last sized for: drawing, the mouse and the screen
    /// reader all use it, so they agree until the window is sized again.
    dpi: u32,
    /// A drag of the window is under way (between WM_ENTERSIZEMOVE and WM_EXITSIZEMOVE).
    moving: bool,
    painted: bool,
    recreate_tries: u8,
    items: Vec<Item>,
    targets: Vec<Target>,
    focus: Option<usize>,
    /// The focus goes to this at the next paint, which knows where it is drawn.
    want_focus: Option<Action>,
    /// The focus ring shows only after a key was used, as `:focus-visible`.
    keyboard: bool,
    /// The language list's thumb is being dragged: the press's distance below its top.
    drag: Option<f32>,
    /// The first half of a letter typed as two UTF-16 units.
    high_surrogate: Option<u16>,
    /// The caret's blink timer runs.
    caret_on: bool,
    worker: Option<Worker>,
    plan: Option<Plan>,
    started: Instant,
    taskbar: Taskbar,
    exit: u8,
    pending: Option<Modal>,
    /// The uninstaller's launcher, its count and its removal.
    target: Option<Launcher>,
    counter: Option<Counter>,
    remover: Option<Remover>,
    /// The look at the launcher itself, and its mending.
    checker: Option<Checker>,
    /// The window came forward for a mending without a connection.
    came_back: bool,
    mender: Option<Mender>,
    /// The mender opens the launcher at what the help named.
    leading: bool,
    /// Fenek, while he reads the last game's log.
    asker: Option<Asker>,
    /// The look at the launcher's file at VirusTotal, and the file's hash after it.
    scanner: Option<Scanner>,
    scanned: String,
    /// A mending stopped for the question, on its last step.
    stopping: Option<std::thread::JoinHandle<()>>,
    game_checked: Instant,
    /// The removed launcher's logs, for "Send logs" (`uninstall::last_logs`).
    last_logs: String,
    /// "Tell us" on a failure, on its way.
    reporter: Option<unwork::Reporter>,
    /// The installed launcher's folder, watched for its window and its game.
    installed: Option<String>,
    /// This run, for the statistics' record of how it went.
    run: Run,
}

/// What the statistics' record says of this run: kept as it goes, and
/// sent once when the window has closed.
#[derive(Debug, Default)]
struct Run {
    /// The first press of "Install".
    first: Option<Instant>,
    /// The launcher's settings and unread choices allowed statistics before
    /// anything was installed.
    allowed: bool,
    tries: u32,
    admin: Admin,
    webview: Webview,
}

/// What one run says of itself, without the player's name or ID.
enum Record {
    Install(Outcome),
    /// The uninstaller's.
    End(End),
}

thread_local! {
    /// The record to send once the window is gone: the window's App is dropped with it.
    static RECORD: RefCell<Option<Record>> = const { RefCell::new(None) };
    /// The program's folder to clean up once this program ends, after the removal:
    /// set when the window closes, done after the last answer has gone, so the cleanup
    /// never runs while this program still waits and holds its own file.
    static CLEAN_UP: RefCell<Option<String>> = const { RefCell::new(None) };
}

/// Where a run stopped by its failure.
fn step_of(f: layout::Failure) -> Step {
    match f {
        layout::Failure::Download(_) => Step::Download,
        layout::Failure::DownloadDisk => Step::DownloadDisk,
        layout::Failure::Signature => Step::Signature,
        layout::Failure::WebView(_) => Step::Webview,
        layout::Failure::Folder => Step::Folder,
        layout::Failure::Package(_) | layout::Failure::Remove(_) => Step::Package,
        layout::Failure::NoPackage | layout::Failure::NotInstalled => Step::NoPackage,
        layout::Failure::Choices => Step::Choices,
    }
}

/// Where a stopped run was.
fn step_at(phase: Phase) -> Step {
    match phase {
        Phase::Download => Step::Download,
        Phase::WebView => Step::Webview,
        Phase::Files => Step::Files,
    }
}

/// What the look at the launcher said, by the screen it led to (`reason::End::found`).
fn looked(screen: Screen) -> Option<Option<Trouble>> {
    match screen {
        Screen::Remove | Screen::Help(Help::Crash { first: true }) => Some(None),
        Screen::Broken(trouble) => Some(Some(trouble)),
        _ => None,
    }
}

/// Keeps the uninstaller's record up to the screen that comes up; the last end counts.
fn note_end(screen: Screen) {
    RECORD.with(|r| {
        let mut record = r.borrow_mut();
        let Some(Record::End(end)) = record.as_mut() else {
            return;
        };
        match screen {
            Screen::Remove | Screen::Broken(_) | Screen::Help(_) => {
                end.found = end.found.or(looked(screen))
            }
            Screen::Removed => end.ended = reason::Ended::Removed,
            Screen::Failed(_) => end.ended = reason::Ended::Failed,
            Screen::Mended => end.ended = reason::Ended::Mended,
            Screen::Opening => end.ended = reason::Ended::Helped,
            Screen::Stuck(..) => end.ended = reason::Ended::Stuck,
            _ => {}
        }
    });
}

/// Sends the record, if any, waiting at most `limit`: the window is gone already and
/// the launcher open, so a slow network only keeps this hidden process a little.
fn send_record(limit: Duration) {
    let Some(record) = RECORD.with(|r| r.borrow_mut().take()) else {
        return;
    };
    let batch = crate::reason::batch_id(crate::reason::random_bits());
    let sending = std::thread::spawn(move || {
        let path = match &record {
            Record::Install(_) => outcome::PATH,
            Record::End(_) => reason::PATH,
        };
        unwork::post(path, &batch, &|day, nonce| match &record {
            Record::Install(o) => outcome::body(&batch, day, nonce, o),
            Record::End(end) => reason::end_body(&batch, day, nonce, end),
        })
    });
    let until = Instant::now() + limit;
    while !sending.is_finished() && Instant::now() < until {
        std::thread::sleep(Duration::from_millis(50));
    }
}

/// The plan once its folders are made: none asks for an administrator any more.
fn plan_after(plan: &Plan) -> Plan {
    Plan {
        admin: Vec::new(),
        ..plan.clone()
    }
}

/// Where the games go when `default` is on a nearly full drive, and what the fast
/// path says: a roomier inner drive's own folder, if one suits (no cloud or network
/// place, made without an administrator, nothing else in it), else a warning.
fn roomier_place(
    default: &str,
    places: Option<&data_place::Places>,
) -> (Option<String>, Option<SpaceNote>) {
    let Some(home) = shell::free_space(default).filter(|(_, free)| *free < plan::LOW_SPACE) else {
        return (None, None);
    };
    let folder = |letter: char| winpath::join(&format!("{letter}:"), plan::SUBFOLDER);
    let suits = |&(letter, _): &(char, u64)| {
        let dir = folder(letter);
        places.is_none_or(|p| place::risk(&dir, p).is_none())
            && matches!(Disk.state(&dir), FolderState::Missing | FolderState::Empty)
            && Disk.access(&dir) == Access::Own
    };
    let others: Vec<(char, u64)> = shell::inner_drives().into_iter().filter(suits).collect();
    match plan::roomier_drive(home, &others) {
        Some(to) => (
            Some(folder(to.0)),
            Some(SpaceNote::Roomier { from: home, to }),
        ),
        None => (
            None,
            Some(SpaceNote::Low {
                drive: home.0,
                free: home.1,
            }),
        ),
    }
}

/// Whether the launcher in `dir` runs now.
fn launcher_open(dir: &str) -> bool {
    sys::running(&std::path::Path::new(dir).join(plan::LAUNCHER_EXE))
}

/// The window's style, for its frame's size.
const STYLE: WINDOW_STYLE =
    WINDOW_STYLE(WS_OVERLAPPED.0 | WS_CAPTION.0 | WS_SYSMENU.0 | WS_MINIMIZEBOX.0);

/// The scale the window draws at: its monitor's, smaller when the window would not
/// fit the monitor's work area (`layout::fitted_dpi`).
fn dpi_of(hwnd: HWND) -> u32 {
    let dpi = compat::window_dpi(hwnd);
    match work_area(hwnd) {
        Some(work) => {
            let frame = frame_size(dpi);
            layout::fitted_dpi(dpi, (work.right - work.left, work.bottom - work.top), frame)
        }
        None => dpi,
    }
}

/// The work area of the monitor the window is on (the screen without the taskbar).
fn work_area(hwnd: HWND) -> Option<RECT> {
    // SAFETY: a plain query about our own window's monitor into a value of ours.
    unsafe {
        let monitor = MonitorFromWindow(hwnd, MONITOR_DEFAULTTONEAREST);
        let mut info = MONITORINFO {
            cbSize: std::mem::size_of::<MONITORINFO>() as u32,
            ..Default::default()
        };
        GetMonitorInfoW(monitor, &mut info)
            .as_bool()
            .then_some(info.rcWork)
            .filter(|r| r.right > r.left && r.bottom > r.top)
    }
}

/// The frame's width and height around the client area, at the monitor's scale.
fn frame_size(dpi: u32) -> (i32, i32) {
    let mut rc = RECT::default();
    compat::adjust_rect(&mut rc, STYLE, WS_EX_APPWINDOW, dpi);
    (rc.right - rc.left, rc.bottom - rc.top)
}

/// Sizes the window for the scale it draws at and keeps it inside the work area:
/// at `at`'s top left corner when given (Windows's suggestion on a new monitor),
/// otherwise centered.
fn fit_window(hwnd: HWND, at: Option<(i32, i32)>) {
    let dpi = dpi_of(hwnd);
    let (fw, fh) = frame_size(compat::window_dpi(hwnd));
    let (w, h) = (
        scale(layout::WIDTH, dpi) + fw,
        scale(layout::HEIGHT, dpi) + fh,
    );
    let Some(work) = work_area(hwnd) else {
        return;
    };
    let (x, y) = match at {
        Some(p) => p,
        None => (
            work.left + (work.right - work.left - w) / 2,
            work.top + (work.bottom - work.top - h) / 2,
        ),
    };
    let x = x.min(work.right - w).max(work.left);
    let y = y.min(work.bottom - h).max(work.top);
    // SAFETY: our own window.
    unsafe {
        let _ = SetWindowPos(hwnd, None, x, y, w, h, SWP_NOZORDER | SWP_NOACTIVATE);
    }
    log::line(&format!("window_fit dpi={dpi} w={w} h={h}"));
}

fn scale(v: f32, dpi: u32) -> i32 {
    (v * dpi as f32 / 96.0).round() as i32
}

/// `secs` since 1970 as the player's clock and `lang` say it.
fn when(secs: i64, lang: Lang) -> Option<help::When> {
    shell::when(secs, now()?, lang.tag())
}

fn now() -> Option<i64> {
    let since = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH);
    i64::try_from(since.ok()?.as_secs()).ok()
}

/// Takes in what the launcher said of its last game and sign-in.
fn know(model: &mut Model, look: Look) {
    model.known.look = look;
    say_when(model);
}

/// The help's dates in the window's language.
fn say_when(model: &mut Model) {
    let lang = model.lang;
    let game = model.known.look.game.as_ref();
    model.known.played = game.and_then(|g| when(g.at, lang));
    if let Screen::Help(Help::Virus(Scanned::Verdict(v))) = model.screen {
        model.known.checked = when(v.checked, lang);
    }
}

/// What the uninstaller opens with once the launcher was looked at: where the question
/// would come, a crash it can fix comes first, unless a game runs.
fn first_screen(model: &Model) -> Screen {
    let runs = model.removal.as_ref().is_some_and(|r| r.game);
    let look = &model.known.look;
    let cure = !runs && now().is_some_and(|now| look.opens_with_cure(now));
    if model.screen == Screen::Remove && cure {
        Screen::Help(Help::Crash { first: true })
    } else {
        model.screen
    }
}

impl App {
    fn new(args: &Args, env: Env, target: Option<Launcher>) -> Option<Self> {
        // The launcher itself is looked at while the window is made, unless it is known
        // to need mending.
        let mends = args.mend.is_some() && target.as_ref().is_some_and(Launcher::installed);
        let checker = target
            .as_ref()
            .filter(|t| t.installed() && !mends)
            .map(|t| Checker::start(t.program.clone()));
        let lang = resolved_lang(args);
        let dark = shell::dark_mode();
        let update = env.installed_dir.is_some();
        let installed = env
            .installed_dir
            .as_deref()
            .and_then(|d| winpath::normalize(d).ok());
        let present = installed
            .as_deref()
            .map(|dir| {
                let raw = sys::installed_version();
                Present {
                    version: version::shown(raw.as_deref()),
                    standing: version::standing(raw.as_deref(), version::OURS),
                    open: launcher_open(dir),
                    game: uninstall::game_running(&uninstall::data_of(&env, dir)),
                    waiting: false,
                }
            })
            .unwrap_or_default();
        let program_path = installed
            .clone()
            .unwrap_or_else(|| env.default_program_dir());
        // Portable: beside the program. An installed launcher's games are where it
        // keeps them now (portable, its pointer or the default folder).
        let portable = args.portable && !update;
        // Where the games already are, when an earlier launcher left them (its
        // pointer or its data in the default folder): a new install keeps them there.
        let kept_data = installed.is_none()
            && !portable
            && (Disk.exists(&remove::pointer_file(&env))
                || Disk.state(&env.default_data_dir()) == FolderState::LauncherData);
        let mut data_path = match &installed {
            Some(dir) => uninstall::data_of(&env, dir),
            None if portable => winpath::join(&program_path, remove::PORTABLE_DATA),
            None => uninstall::data_of(&env, &program_path),
        };
        let places = (!update).then(place::of_this_computer);
        // A fresh install on a nearly full drive: the games go on a roomier one, or
        // the fast path says how little room there is. Not when games are kept from
        // before: they stay where they are.
        let mut data_chosen = args.data_dir.clone();
        let mut space = None;
        if installed.is_none() && !portable && data_chosen.is_none() && !kept_data {
            let (roomier, note) = roomier_place(&data_path, places.as_ref());
            if let Some(dir) = roomier {
                data_path.clone_from(&dir);
                data_chosen = Some(dir);
            }
            space = note;
        }
        let data_risk = places.as_ref().and_then(|p| place::risk(&data_path, p));
        let model = Model {
            lang,
            theme: theme::theme(dark),
            screen: Screen::Main,
            update,
            present,
            webview_missing: sys::webview2_version().is_none(),
            data: Folder {
                free: shell::free_space(&data_path),
                path: data_path,
                problem: None,
                admin: false,
                risk: data_risk,
            },
            program: Folder {
                free: shell::free_space(&program_path),
                path: program_path,
                problem: None,
                admin: false,
                risk: None,
            },
            stats: !args.no_stats,
            desktop: args.desktop_icon,
            portable,
            autostart: args.autostart && !update,
            progress: Progress::default(),
            hover: None,
            pressed: None,
            removal: None,
            known: layout::Known::default(),
            picker: None,
            space,
            told: layout::Told::Idle,
            // An update keeps its usual words: the look is for a first install.
            look: args.look.clone().filter(|_| !update),
        };
        let mut model = model;
        let mut counter = None;
        if let Some(t) = &target {
            let erasable = t.data_erasable();
            model.removal = Some(Removal {
                data: t.shown_data().to_owned(),
                erasable,
                game: uninstall::game_running(t.shown_data()),
                only_mend: args.mend.is_some(),
                // Ticked in sight, and sent only by "Done". A player who turned the
                // launcher's statistics off ticks it themselves.
                logs: t.asks,
                ..Removal::default()
            });
            model.screen = match checker.as_ref().map(|c| c.result_within(CHECK_FIRST)) {
                None if mends => Screen::Mending(MendPhase::Find),
                None => Screen::Failed(layout::Failure::NotInstalled),
                Some(None) => Screen::Checking,
                Some(Some(Some(trouble))) => Screen::Broken(trouble),
                Some(Some(None)) => Screen::Remove,
            };
            let exe = Path::new(&t.program).join(crate::plan::LAUNCHER_EXE);
            model.known.version = trust::version_text(&exe, "ProductVersion").unwrap_or_default();
            if let Some(look) = checker.as_ref().and_then(Checker::take_look) {
                know(&mut model, look);
            }
            model.screen = first_screen(&model);
            // Counted only while the launcher's statistics are on.
            // A launcher that called for WebView2 is no uninstall.
            if t.asks && t.installed() && args.mend != Some(Mend::Webview) {
                let end = End {
                    ended: reason::Ended::Kept,
                    found: looked(model.screen),
                    version: t.version.clone(),
                    reason: None,
                    erased: false,
                };
                RECORD.with(|r| *r.borrow_mut() = Some(Record::End(end)));
            }
            if erasable {
                counter = Some(Counter::start(t.data.clone()));
            }
        }
        // Windows before 10: the window says so and nothing else.
        let old = sys::windows_major().is_none_or(|major| major < 10);
        if old {
            model.screen = Screen::OldWindows(sys::old_windows_name());
            RECORD.with(|r| *r.borrow_mut() = None);
        }
        let not_installed = model.screen == Screen::Failed(layout::Failure::NotInstalled);
        let renderer = match Renderer::new() {
            Ok(renderer) => {
                log::line("renderer ok");
                renderer
            }
            Err(e) => {
                log::line(&format!("renderer err=0x{:08x}", e.code().0 as u32));
                return None;
            }
        };
        let mut app = Self {
            hwnd: HWND::default(),
            env,
            base: args.clone(),
            model,
            lang_chosen: args.language.is_some(),
            data_chosen,
            program_chosen: args.dir.clone(),
            places,
            renderer,
            dpi: 96,
            moving: false,
            painted: false,
            recreate_tries: 0,
            items: Vec::new(),
            targets: Vec::new(),
            focus: None,
            want_focus: None,
            keyboard: false,
            drag: None,
            high_surrogate: None,
            caret_on: false,
            worker: None,
            plan: None,
            started: Instant::now(),
            taskbar: Taskbar::new(),
            exit: if old {
                3
            } else if not_installed {
                12
            } else {
                CLOSED
            },
            installed,
            pending: None,
            target,
            counter,
            remover: None,
            checker,
            came_back: false,
            mender: None,
            leading: false,
            asker: None,
            scanner: None,
            scanned: String::new(),
            stopping: None,
            game_checked: Instant::now(),
            last_logs: String::new(),
            reporter: None,
            run: Run::default(),
        };
        // The folders shown are the ones the install will use (a `--dir` or
        // `--data-dir` given, a kept pointer), with their free space.
        if app.target.is_none() && app.model.screen == Screen::Main {
            app.show_planned();
        }
        Some(app)
    }

    /// Shows the folders the plan uses now, when it can be made.
    fn show_planned(&mut self) {
        let Ok(plan) = plan::plan(&self.args(), &self.env, &Disk) else {
            return;
        };
        let program = &mut self.model.program;
        if !winpath::same(&program.path, &plan.program_dir) {
            program.free = shell::free_space(&plan.program_dir);
            program.path = plan.program_dir.clone();
        }
        if let Some(d) = plan.data_dir.as_ref().filter(|_| !self.model.portable)
            && !winpath::same(&self.model.data.path, d)
        {
            self.model.data.free = shell::free_space(d);
            self.model.data.path = d.clone();
        }
        self.show_admin(&plan);
    }

    /// Sizes the window again for its monitor (at `at`, else where it is), and draws
    /// at the new scale.
    fn refit(&mut self, at: Option<(i32, i32)>) {
        let at = at.or_else(|| {
            let mut rc = RECT::default();
            // SAFETY: our own window's rectangle into a value of ours.
            unsafe { GetWindowRect(self.hwnd, &mut rc) }
                .is_ok()
                .then_some((rc.left, rc.top))
        });
        fit_window(self.hwnd, at);
        let (w, h) = self.client_size();
        self.dpi = dpi_of(self.hwnd);
        self.renderer.resize(w, h, self.dpi);
        self.apply_theme();
        self.relayout();
    }

    /// [`Self::refit`] when the window's monitor now asks for another scale.
    fn refit_if_moved(&mut self) {
        if dpi_of(self.hwnd) != self.dpi {
            self.refit(None);
        }
    }

    fn relayout(&mut self) {
        self.renderer.rtl = self.model.lang.rtl();
        self.renderer.own_font = self.model.lang.own_font();
        self.items = layout::build(&self.model, &self.renderer);
        self.invalidate();
    }

    fn invalidate(&self) {
        // SAFETY: our own window.
        unsafe {
            let _ = InvalidateRect(Some(self.hwnd), None, false);
        }
    }

    fn client_size(&self) -> (u32, u32) {
        let mut rc = RECT::default();
        // SAFETY: writes the client rectangle of our window.
        let _ = unsafe { GetClientRect(self.hwnd, &mut rc) };
        (
            (rc.right - rc.left).max(1) as u32,
            (rc.bottom - rc.top).max(1) as u32,
        )
    }

    fn paint(&mut self) {
        let dpi = self.dpi;
        let focus = self
            .focus
            .filter(|_| self.keyboard)
            .and_then(|i| self.targets.get(i).copied());
        let size = self.client_size();
        let before = self
            .focus
            .and_then(|i| self.targets.get(i))
            .map(|t| t.action);
        let Drawn { targets, recreate } =
            self.renderer
                .draw(self.hwnd, size, dpi, self.model.theme, &self.items, focus);
        if !self.painted {
            self.painted = true;
            log::line("first_paint ok");
        }
        self.targets = targets;
        // The focus follows its control: one asked for, or in the scrolling language
        // list the one it was on, wherever it is drawn now.
        let wanted = self
            .want_focus
            .take()
            .or(before.filter(|_| self.model.picker.is_some()));
        if let Some(action) = wanted {
            let at = self.targets.iter().position(|t| t.action == action);
            if at != self.focus {
                self.focus = at;
                if self.keyboard {
                    self.invalidate();
                }
            }
        }
        if let Some(i) = self.focus
            && i >= self.targets.len()
        {
            self.focus = None;
        }
        // What a screen reader finds on this screen.
        let targets: Vec<_> = self.targets.iter().map(|t| (t.rect, t.action)).collect();
        let w = self.model.lang.words();
        let query = self.model.picker.as_ref().map_or("", |p| p.query.as_str());
        let nodes = access::nodes(
            &self.items,
            &targets,
            access::Context {
                language: w.language,
                chosen: self.model.removal.as_ref().and_then(|r| r.reason),
                lang: self.model.lang.index(),
                list: layout::language_panel(&self.model),
                search: (w.lang_search_label, query),
                note: {
                    let un = self.model.lang.un();
                    let r = self.model.removal.as_ref();
                    if self.model.screen == Screen::Help(Help::Tell) {
                        (un.help.tell_title, r.map_or("", |r| r.words.as_str()))
                    } else {
                        (un.why[0], r.map_or("", |r| r.note.as_str()))
                    }
                },
                logs_help: self.model.lang.un().logs_help[0],
            },
        );
        uia::update(self.hwnd, nodes, self.focus, dpi as f32 / 96.0);
        if recreate {
            // Bounded retry after a device loss (RDP reconnect, driver reset).
            if self.recreate_tries < 2 {
                self.recreate_tries += 1;
                self.invalidate();
            }
        } else {
            self.recreate_tries = 0;
        }
    }

    /// A screen reader pressed a node, or moved the focus to it.
    fn access(&mut self, msg: u32, wparam: WPARAM, lparam: LPARAM) {
        let Some(node) = uia::node_of(wparam, lparam) else {
            return;
        };
        self.focus = node.target;
        if msg == uia::WM_ACCESS_FOCUS {
            self.keyboard = true;
            self.invalidate();
        } else if let Some(action) = node.action {
            self.act(action);
        }
    }

    fn apply_theme(&mut self) {
        let t = self.model.theme;
        shell::title_bar(self.hwnd, t.dark, t.bg, t.border);
        // SAFETY: our own window and caption text.
        unsafe {
            let _ = SetWindowTextW(self.hwnd, &HSTRING::from(self.model.caption()));
        }
        // The title bar's and taskbar's sizes at the window's DPI (16 and 32 at 100 %),
        // so Windows picks a frame drawn for that size instead of stretching one.
        let dpi = dpi_of(self.hwnd);
        for (which, side) in [(ICON_BIG, 32), (ICON_SMALL, 16)] {
            let Some(icon) = shell::app_icon(side * dpi / 96) else {
                continue;
            };
            // SAFETY: the window keeps the icon; the one it replaces was made here
            // before and is no longer shown, so it is freed.
            unsafe {
                let old = SendMessageW(
                    self.hwnd,
                    WM_SETICON,
                    Some(WPARAM(which as usize)),
                    Some(LPARAM(icon.0 as isize)),
                );
                if old.0 != 0 {
                    let _ = DestroyIcon(HICON(old.0 as *mut std::ffi::c_void));
                }
            }
        }
    }

    /// The point under the mouse, in the layout's pixels.
    fn point(&self, lparam: LPARAM) -> (f32, f32) {
        let x = (lparam.0 & 0xffff) as i16 as f32;
        let y = ((lparam.0 >> 16) & 0xffff) as i16 as f32;
        let k = 96.0 / self.dpi as f32;
        (x * k, y * k)
    }

    fn hit(&self, x: f32, y: f32) -> Option<Action> {
        // Links and buttons sit on top of the boxes they are in: the last one wins.
        self.targets
            .iter()
            .rev()
            .find(|t| t.rect.contains(x, y))
            .map(|t| t.action)
    }

    fn set_hover(&mut self, hover: Option<Action>) {
        if self.model.hover != hover {
            self.model.hover = hover;
            self.relayout();
        }
    }

    /// A window minimized while it worked (its close or Esc minimizes it then) comes
    /// back when the work ends in something the player must read or answer.
    fn come_back(&self) {
        // SAFETY: our own window's handle, on its own thread.
        unsafe {
            if IsIconic(self.hwnd).as_bool() {
                let _ = ShowWindow(self.hwnd, SW_RESTORE);
            }
        }
    }

    fn args(&self) -> Args {
        Args {
            silent: false,
            dir: self.program_chosen.clone(),
            // Portable: the data goes beside the program, never elsewhere.
            data_dir: (!self.model.portable)
                .then(|| self.data_chosen.clone())
                .flatten(),
            portable: self.model.portable && !self.model.update,
            autostart: self.model.autostart && !self.model.update,
            no_stats: !self.model.stats,
            desktop_icon: self.model.desktop && self.base.shortcuts,
            shortcuts: self.base.shortcuts,
            language: self.lang_chosen.then(|| self.model.lang.tag()),
            run: true,
            uninstall: false,
            mend: None,
            prepare: None,
            updating: None,
            check_webview: None,
            creator: self.base.creator.clone(),
            link: self.base.link.clone(),
            invite: self.base.invite.clone(),
            look: self.base.look.clone(),
        }
    }

    /// Which folders carry Windows' shield.
    fn show_admin(&mut self, plan: &Plan) {
        let asks = |d: &str| plan.admin.iter().any(|a| winpath::same(a, d));
        self.model.data.admin = plan.data_dir.as_deref().is_some_and(asks);
        self.model.program.admin = plan
            .admin
            .iter()
            .any(|a| winpath::same(a, &plan.program_dir));
    }

    fn install(&mut self) {
        if self.pending.is_some() {
            return;
        }
        self.model.data.problem = None;
        self.model.program.problem = None;
        let plan = match plan::plan(&self.args(), &self.env, &Disk) {
            Ok(plan) => plan,
            Err(e) => {
                self.model.show_problem(e);
                self.focus = None;
                self.relayout();
                return;
            }
        };
        self.show_admin(&plan);
        if self.run.first.is_none() {
            self.run.first = Some(Instant::now());
            self.run.allowed = self.statistics_allowed(&plan);
        }
        // Folders only an administrator makes: Windows asks once outside the borrow
        // of App (`run_pending`), then the install goes on as the player.
        if !plan.admin.is_empty() {
            self.pending = Some(Modal::Elevate(plan));
            return;
        }
        self.start_install(plan);
    }

    fn finish_elevation(&mut self, plan: Plan, asked: Result<(), elevate::Elevation>) {
        match asked {
            Ok(()) => {
                if self.run.admin == Admin::None {
                    self.run.admin = Admin::Granted;
                }
                self.show_admin(&plan_after(&plan));
                self.start_install(plan);
            }
            Err(elevate::Elevation::Declined) => {
                self.run.admin = Admin::Declined;
                self.ended(Ended::AdminDeclined, None);
                let declined = Some(layout::Problem::AdminDeclined);
                if self.model.program.admin {
                    self.model.program.problem = declined;
                } else {
                    self.model.data.problem = declined;
                }
                self.model.screen = Screen::Settings;
                self.focus = None;
                self.relayout();
            }
            Err(elevate::Elevation::Failed) => {
                self.forget_report();
                self.ended(Ended::Failed(Step::Folder), None);
                self.model.screen = Screen::Failed(layout::Failure::Folder);
                self.focus = None;
                self.relayout();
            }
        }
    }

    fn start_install(&mut self, plan: Plan) {
        let fresh = work::is_fresh(&plan);
        let scan = (!self.model.update)
            .then(|| {
                Some(Bases {
                    appdata: self.env.appdata.clone().into(),
                    profile: sys::profile()?.into(),
                })
            })
            .flatten();
        self.worker = Some(Worker::start(plan.clone(), fresh, scan));
        self.forget_report();
        self.run.tries += 1;
        self.plan = Some(plan);
        self.started = Instant::now();
        self.model.progress = Progress {
            cancellable: fresh,
            ..Progress::default()
        };
        self.model.screen = Screen::Working;
        self.focus = None;
        // SAFETY: a timer on our own window.
        unsafe { SetTimer(Some(self.hwnd), TIMER, 50, None) };
        self.relayout();
    }

    /// Whether the launcher's settings (an earlier install's) and the choices it has
    /// not read yet leave statistics on.
    fn statistics_allowed(&self, plan: &Plan) -> bool {
        // Data on a network share: its settings are not read here, so nothing goes.
        if let Some(dir) = &self.installed
            && uninstall::network_of(&self.env, dir).is_some()
        {
            return false;
        }
        let data = match (&self.installed, &plan.data_dir) {
            (Some(dir), _) => uninstall::data_of(&self.env, dir),
            (None, Some(data)) => data.clone(),
            (None, None) => uninstall::data_of(&self.env, &plan.program_dir),
        };
        let saved = crate::reason::Saved::read(
            std::path::Path::new(&data),
            &crate::choices::places(&plan.program_dir, &self.env.config_dir()),
        );
        outcome::sends(true, &saved)
    }

    /// How this run ended so far: the record to send when the window closes, if
    /// statistics stay on.
    fn ended(&mut self, ended: Ended, code: Option<i64>) {
        let took = self.run.first.map_or(Duration::ZERO, |t| t.elapsed());
        let kind = if !self.model.update {
            Kind::Fresh
        } else if self.model.present.standing == version::Standing::Same {
            Kind::Reinstall
        } else {
            Kind::Update
        };
        let record = (self.model.stats && self.run.allowed).then(|| Outcome {
            ended,
            kind,
            webview: self.run.webview,
            admin: self.run.admin,
            windows: outcome::windows_word(sys::windows_major(), sys::windows_build()),
            arch: outcome::arch_word(sys::native_arm64()),
            took,
            tries: self.run.tries,
            version: version::OURS.to_owned(),
            code: matches!(ended, Ended::Failed(_) | Ended::NotOpened)
                .then_some(code)
                .flatten(),
            game_look: self.model.look.is_some(),
        });
        RECORD.with(|r| *r.borrow_mut() = record.map(Record::Install));
    }

    /// Whether the installed launcher's game runs right now (an update only).
    fn game_runs_now(&self) -> bool {
        self.model.update
            && self
                .installed
                .as_deref()
                .is_some_and(|dir| uninstall::game_running(&uninstall::data_of(&self.env, dir)))
    }

    /// Before an update: whether the launcher is open and its game runs, once a
    /// second; a wait for the game ends in the install.
    fn present_tick(&mut self) {
        let Some(dir) = self.installed.clone() else {
            return;
        };
        if self.game_checked.elapsed() < std::time::Duration::from_secs(1) {
            return;
        }
        self.game_checked = Instant::now();
        let open = launcher_open(&dir);
        let game = uninstall::game_running(&uninstall::data_of(&self.env, &dir));
        let p = &mut self.model.present;
        let changed = p.open != open || p.game != game;
        p.open = open;
        p.game = game;
        if p.waiting && !game {
            p.waiting = false;
            self.install();
        } else if changed {
            self.relayout();
        }
    }

    /// Starts the removal: at once, or once the running game ends.
    fn remove(&mut self) {
        if self.target.is_none() || self.model.removal.is_none() {
            return;
        }
        self.forget_report();
        self.asker = None;
        let (Some(target), Some(r)) = (self.target.clone(), self.model.removal.as_mut()) else {
            return;
        };
        if let Some(counter) = &self.counter {
            counter.stop();
        }
        self.remover = Some(Remover::start(
            target,
            r.everything,
            r.erasable,
            self.model.lang,
            self.stopping.take(),
        ));
        // The screen follows the removal's own word (`removal_tick`): a game started
        // since the last look keeps the question, and its "Cancel", on screen.
        r.waiting = r.game;
        self.started = Instant::now();
        self.focus = None;
        self.relayout();
    }

    /// Mends the launcher instead of removing it.
    fn mend(&mut self) {
        self.open_launcher(None);
    }

    /// Opens the launcher, mended first where it needs it; at `topic` when the help
    /// leads there.
    fn open_launcher(&mut self, topic: Option<Topic>) {
        let Some(target) = self.target.clone() else {
            return;
        };
        sys::forget_mend_after_restart();
        // The last try's report is about that try.
        self.reporter = None;
        self.stop_report_timer();
        self.model.told = layout::Told::Idle;
        self.came_back = false;
        self.scanner = None;
        self.asker = None;
        let about = match &self.model.known.reply {
            Some(help::Reply::Said(said)) => said.about.clone(),
            _ => String::new(),
        };
        let place = topic.map(|topic| (topic, about));
        self.mender = Some(Mender::start(target, self.base.mend, place));
        self.leading = topic.is_some();
        self.model.screen = if self.leading {
            Screen::Opening
        } else {
            Screen::Mending(MendPhase::Find)
        };
        self.model.progress.value = None;
        self.started = Instant::now();
        self.focus = None;
        self.relayout();
    }

    /// A screen of the uninstaller's help, or the question again.
    fn show_help(&mut self, screen: Screen) {
        self.scanner = match (screen, &self.target) {
            (Screen::Help(Help::Scan), Some(t)) => Some(Scanner::start(t.program.clone())),
            _ => None,
        };
        self.asker = match (screen, &self.target, &self.model.removal) {
            (Screen::Help(Help::Reading), Some(t), Some(r)) => {
                let words = if self.model.known.look.crashed() {
                    String::new()
                } else {
                    r.words.trim().to_owned()
                };
                Some(Asker::start(
                    t.program.clone(),
                    self.model.lang.tag(),
                    words,
                ))
            }
            _ => None,
        };
        self.model.screen = screen;
        self.started = Instant::now();
        self.focus = None;
        // Nothing else to do there: the field has the keys at once.
        self.want_focus = (screen == Screen::Help(Help::Tell)).then_some(Action::Words);
        self.relayout();
    }

    /// The question, from a screen that offered something else.
    fn ask_removal(&mut self) {
        self.scanner = None;
        self.asker = None;
        if let Some(mender) = self.mender.take() {
            self.stopping = mender.stop();
        }
        sys::forget_mend_after_restart();
        self.reporter = None;
        self.stop_report_timer();
        self.model.told = layout::Told::Idle;
        self.taskbar.show(self.hwnd, None);
        self.model.screen = Screen::Remove;
        self.focus = None;
        self.relayout();
    }

    /// "Restart": Windows restarts, and the mending goes on by itself once the player is
    /// back. When Windows does not agree, what is left is to tell us.
    fn restart(&mut self) {
        let Screen::Stuck(_, code) = self.model.screen else {
            return;
        };
        let command = self.target.as_ref().and_then(|t| {
            let exe = winpath::join(&t.program, crate::moved::UNINSTALLER);
            crate::args::after_restart(&exe, self.model.lang.tag())
        });
        let goes = command.is_some_and(|c| sys::mend_after_restart(&c)) && sys::restart_windows();
        log::line(&format!("mend restart={goes}"));
        if !goes {
            sys::forget_mend_after_restart();
            self.model.screen = Screen::Stuck(layout::Stuck::Still, code);
            self.focus = None;
            self.relayout();
        }
    }

    /// The screen after the look at the launcher or its mending, once there is news.
    fn mend_tick(&mut self) -> Screen {
        let screen = self.model.screen;
        if screen == Screen::Checking {
            let Some(found) = self.checker.as_ref().and_then(Checker::result) else {
                return screen;
            };
            self.model.screen = found.map_or(Screen::Remove, Screen::Broken);
            return first_screen(&self.model);
        }
        if screen == Screen::Help(Help::Scan) {
            let Some((scanned, sha256)) = self.scanner.as_ref().and_then(Scanner::result) else {
                return screen;
            };
            self.scanner = None;
            self.scanned = sha256;
            if let Scanned::Verdict(v) = scanned {
                self.model.known.checked = when(v.checked, self.model.lang);
            }
            return Screen::Help(Help::Virus(scanned));
        }
        if screen == Screen::Help(Help::Reading) {
            let Some(reply) = self.asker.as_ref().and_then(Asker::result) else {
                return screen;
            };
            self.asker = None;
            self.model.known.reply = Some(reply);
            return Screen::Help(Help::Told);
        }
        let Some(mender) = &self.mender else {
            return screen;
        };
        let stage = mender.stage();
        match stage {
            mend::Stage::Working(phase, value) => {
                self.model.progress.value = value;
                self.taskbar.show(self.hwnd, Some(value));
                Screen::Mending(phase)
            }
            mend::Stage::NoSpace(drive, missing) => {
                if !matches!(screen, Screen::NoSpace(..)) {
                    self.taskbar.error(self.hwnd);
                    self.come_back();
                }
                Screen::NoSpace(drive, missing)
            }
            // Brought forward once: each new try must not take the player from their work.
            mend::Stage::Offline(code) => {
                if !matches!(screen, Screen::Stuck(..)) {
                    self.taskbar.error(self.hwnd);
                    if !std::mem::replace(&mut self.came_back, true) {
                        self.come_back();
                    }
                }
                Screen::Stuck(layout::Stuck::Download, code)
            }
            mend::Stage::Opening => {
                self.taskbar.show(self.hwnd, None);
                self.opening_screen()
            }
            // The launcher's window is there: this one goes without a press.
            mend::Stage::Done => {
                self.mender = None;
                self.exit = 0;
                self.finish();
                let end = self.opening_screen();
                // Counted here: the screen may have been this one from the press on.
                note_end(end);
                end
            }
            mend::Stage::Stuck(stuck, code) => {
                self.mender = None;
                self.taskbar.error(self.hwnd);
                self.come_back();
                Screen::Stuck(stuck, code)
            }
            // It was stopped from the window, which shows another screen by then.
            mend::Stage::Canceled => {
                self.mender = None;
                screen
            }
        }
    }

    /// Said while the launcher opens, by why it does.
    fn opening_screen(&self) -> Screen {
        if self.leading {
            Screen::Opening
        } else {
            Screen::Mended
        }
    }

    /// Takes what the launcher said of its last game; the look may end after its limit.
    fn take_look(&mut self) -> bool {
        let Some(checker) = &self.checker else {
            return false;
        };
        // In this order: the word comes before the look ends.
        let works = checker.works();
        let look = checker.take_look();
        if !works && self.model.screen != Screen::Checking {
            self.checker = None;
        }
        let news = look.is_some();
        if let Some(look) = look {
            know(&mut self.model, look);
        }
        news
    }

    /// The uninstaller's timer: the look at the launcher, its mending, the count, the
    /// game, the removal.
    fn removal_tick(&mut self) {
        let Some(before) = self.model.removal.clone() else {
            return;
        };
        let mut r = before.clone();
        if r.scan.is_none() {
            r.scan = self.counter.as_ref().and_then(Counter::result);
        }
        if self.model.screen == Screen::Remove
            && self.game_checked.elapsed() >= std::time::Duration::from_secs(1)
        {
            self.game_checked = Instant::now();
            r.game = uninstall::game_running(&r.data);
        }
        let known = self.take_look();
        let shown = self.model.screen;
        let mut screen = self.mend_tick();
        if let Some(remover) = &self.remover {
            match remover.stage() {
                unwork::Stage::Starting => {}
                unwork::Stage::Waiting => {
                    r.game = true;
                    r.waiting = true;
                }
                unwork::Stage::Working(phase) => {
                    r.phase = phase;
                    r.waiting = false;
                    screen = Screen::Removing;
                    self.taskbar.show(self.hwnd, Some(None));
                }
                unwork::Stage::Done {
                    left,
                    accounts_left,
                    steam_open,
                    game_accounts,
                } => {
                    r.left = left;
                    r.accounts_left = accounts_left;
                    r.steam_open = steam_open;
                    r.game_accounts = game_accounts;
                    screen = Screen::Removed;
                    self.last_logs = remover.take_logs();
                    self.exit = 0;
                    self.remover = None;
                    self.taskbar.show(self.hwnd, None);
                }
                unwork::Stage::Failed(f) => {
                    let (failure, code) = match f {
                        uninstall::Failure::NotInstalled => (layout::Failure::NotInstalled, 12),
                        uninstall::Failure::Stayed(c) => (layout::Failure::Remove(c), 11),
                    };
                    r.waiting = false;
                    screen = Screen::Failed(failure);
                    self.exit = code;
                    self.remover = None;
                    self.taskbar.error(self.hwnd);
                    self.come_back();
                }
                unwork::Stage::Canceled => {
                    r.waiting = false;
                    self.remover = None;
                    // The count stopped when "Uninstall" was pressed: counted again,
                    // never shown half-done.
                    if r.erasable && r.scan.is_none() {
                        self.counter = Some(Counter::start(r.data.clone()));
                    }
                }
            }
        }
        self.model.progress.band = (self.started.elapsed().as_secs_f32() / 1.6).fract();
        // Drawn again only for news, or for the moving band while it works.
        let news = known || r != before || screen != shown;
        if screen != shown {
            self.focus = None;
            note_end(screen);
        }
        self.model.screen = screen;
        self.model.removal = Some(r);
        let works = matches!(
            screen,
            Screen::Removing
                | Screen::Checking
                | Screen::Mending(_)
                | Screen::Help(Help::Scan | Help::Reading)
        );
        if news || works {
            self.relayout();
        }
    }

    /// Takes the worker's news into the model.
    fn tick(&mut self) {
        self.report_tick();
        self.caret_timer();
        if self.model.removal.is_some() {
            self.removal_tick();
            return;
        }
        if self.worker.is_none() {
            self.present_tick();
            return;
        }
        let Some(worker) = &self.worker else { return };
        let s = worker.snapshot();
        let p = &mut self.model.progress;
        p.phase = s.phase;
        p.value = s.value;
        p.eta = s.eta;
        p.elapsed = s.phase_started.elapsed().as_secs();
        p.found = s.found;
        p.cancellable = s.cancellable;
        p.webview = s.webview;
        p.band = (self.started.elapsed().as_secs_f32() / 1.6).fract();
        // A try that put WebView2 in is not undone by a later one that found it.
        if s.source != Webview::Had {
            self.run.webview = s.source;
        }
        match s.stage {
            Stage::Package | Stage::Opening => {}
            Stage::Done => self.ended(Ended::Done, None),
            Stage::NotOpened => self.ended(Ended::NotOpened, s.code),
            Stage::Failed(f) => self.ended(Ended::Failed(step_of(f)), s.code),
            Stage::Canceled => self.ended(Ended::Canceled(step_at(s.phase)), None),
        }
        let show = match s.stage {
            Stage::Package => {
                // A green bar while downloading or copying, a running one while
                // Microsoft's installer works.
                self.taskbar.show(
                    self.hwnd,
                    Some(if s.phase == Phase::WebView {
                        None
                    } else {
                        s.value
                    }),
                );
                Screen::Working
            }
            Stage::Opening => Screen::Opening,
            Stage::Done => {
                self.exit = 0;
                self.finish();
                return;
            }
            Stage::NotOpened => {
                self.exit = 0;
                self.stop_timer();
                self.come_back();
                Screen::NotOpened
            }
            Stage::Failed(f) => {
                self.stop_timer();
                self.exit = match f {
                    layout::Failure::Folder => 2,
                    layout::Failure::Package(_) => 4,
                    layout::Failure::NoPackage => 5,
                    layout::Failure::Choices => 6,
                    layout::Failure::Download(_)
                    | layout::Failure::DownloadDisk
                    | layout::Failure::Signature
                    | layout::Failure::WebView(_) => 8,
                    layout::Failure::Remove(_) => 11,
                    layout::Failure::NotInstalled => 12,
                };
                self.taskbar.error(self.hwnd);
                self.come_back();
                self.model.screen = Screen::Failed(f);
                self.focus = None;
                self.relayout();
                return;
            }
            Stage::Canceled => {
                self.exit = CLOSED;
                self.finish();
                return;
            }
        };
        if show != Screen::Working {
            self.taskbar.show(self.hwnd, None);
        }
        if show != self.model.screen {
            self.focus = None;
        }
        self.model.screen = show;
        self.relayout();
    }

    /// The report of "Tell us", once the service answered.
    fn report_tick(&mut self) {
        let Some(result) = self.reporter.as_ref().and_then(unwork::Reporter::result) else {
            return;
        };
        self.reporter = None;
        self.stop_report_timer();
        self.model.told = match result {
            Some(id) => layout::Told::Sent(report::number(&id)),
            None => layout::Told::Failed,
        };
        self.relayout();
    }

    /// The facts every report carries.
    fn report_facts(&self) -> report::Facts {
        report::Facts {
            version: version::OURS.to_owned(),
            windows: sys::windows_build().map_or_else(|| "10".to_owned(), |b| format!("10.0.{b}")),
            arch: outcome::arch_word(sys::native_arm64()),
            locale: self.model.lang.tag(),
        }
    }

    /// "Tell us" on a failure screen: what failed and this run's short log.
    fn tell_us(&mut self) {
        let failure = match self.model.screen {
            Screen::Failed(failure) => Some(failure),
            Screen::Stuck(..) => None,
            _ => return,
        };
        if self.reporter.is_some()
            || !matches!(self.model.told, layout::Told::Idle | layout::Told::Failed)
        {
            return;
        }
        let log = report::log_tail(&crate::log::recent());
        let code = |c: Option<i32>| c.map(i64::from);
        let about = match failure {
            None => {
                let Screen::Stuck(_, code) = self.model.screen else {
                    return;
                };
                report::About::Mending {
                    code: code.to_string(),
                    log,
                }
            }
            Some(layout::Failure::Remove(c)) => report::About::Removal {
                code: c.map(|c| c.to_string()),
                log,
            },
            Some(layout::Failure::NotInstalled) => return,
            Some(f) => {
                let (step, c) = match f {
                    layout::Failure::Folder => ("folder", None),
                    layout::Failure::Package(c) => ("package", code(c)),
                    layout::Failure::NoPackage => ("no_package", None),
                    layout::Failure::Choices => ("choices", None),
                    layout::Failure::Download(_) => ("download", None),
                    layout::Failure::DownloadDisk => ("download_disk", None),
                    layout::Failure::Signature => ("signature", None),
                    layout::Failure::WebView(c) => ("webview", code(c)),
                    _ => ("other", None),
                };
                report::About::Install { step, code: c, log }
            }
        };
        crate::log::line("report_send");
        self.reporter = Some(unwork::Reporter::start(about, self.report_facts()));
        self.model.told = layout::Told::Sending;
        // SAFETY: a timer on our own window.
        unsafe { SetTimer(Some(self.hwnd), REPORT_TIMER, 100, None) };
        self.focus = None;
        self.relayout();
    }

    /// "Done" on the uninstaller's last screen: the reason goes with the run's
    /// record while the launcher's statistics are on, and the player's words and the logs
    /// as a report. The window does not wait for them (`unwork::wait_for_answers`).
    fn answer(&mut self) {
        let Some(r) = self.model.removal.as_ref() else {
            return;
        };
        let reason = r.reason.map(usize::from);
        let counted = RECORD.with(|record| match record.borrow_mut().as_mut() {
            Some(Record::End(end)) => {
                end.reason = reason;
                // What was erased indeed, not what was asked.
                end.erased = r.everything && !r.left && !r.accounts_left;
                true
            }
            _ => false,
        });
        let goodbye = report::Goodbye {
            reason,
            note: r.note.clone(),
            logs: r.logs.then(|| {
                let own = report::log_tail(&crate::log::recent());
                (own, report::leaving(&self.last_logs))
            }),
        };
        if goodbye.worth_sending(counted) {
            log::line("goodbye_send");
            let about = report::About::Goodbye(Box::new(goodbye));
            // Its answer is waited for by no screen.
            let _ = unwork::Reporter::start(about, self.report_facts());
        }
    }

    /// The uninstaller's field that takes the keys now: the focus is on it.
    fn typing(&self) -> Option<Action> {
        let field = match self.model.screen {
            Screen::Removed => Action::Note,
            Screen::Help(Help::Tell) => Action::Words,
            _ => return None,
        };
        let focused = self.focus.and_then(|i| self.targets.get(i));
        let there = self.model.picker.is_none() && focused.is_some_and(|t| t.action == field);
        there.then_some(field)
    }

    /// The caret's blink runs while a field takes the keys.
    fn caret_timer(&mut self) {
        let want = self.model.picker.is_some() || self.typing().is_some();
        if want == self.caret_on {
            return;
        }
        self.caret_on = want;
        // SAFETY: GetCaretBlinkTime only reads; the timer is our own window's.
        unsafe {
            if want {
                let blink = GetCaretBlinkTime();
                if blink > 0 && blink != u32::MAX {
                    SetTimer(Some(self.hwnd), CARET_TIMER, blink, None);
                }
            } else {
                let _ = KillTimer(Some(self.hwnd), CARET_TIMER);
            }
        }
        let note = self.typing().is_some();
        if let Some(r) = self.model.removal.as_mut() {
            r.typing = note;
            r.caret = note;
        }
    }

    /// A letter typed into the uninstaller's answer, as WM_CHAR gives it.
    fn note_char(&mut self, unit: u16) {
        let c = match unit {
            0xd800..=0xdbff => {
                self.high_surrogate = Some(unit);
                return;
            }
            0xdc00..=0xdfff => {
                let Some(high) = self.high_surrogate.take() else {
                    return;
                };
                char::decode_utf16([high, unit]).next().and_then(Result::ok)
            }
            _ => char::from_u32(u32::from(unit)),
        };
        self.high_surrogate = None;
        let pasted = (c == Some('\u{16}'))
            .then(|| shell::clipboard_text(self.hwnd, 4 * report::MAX_NOTE))
            .flatten();
        let field = self.typing();
        let (Some(field), Some(r)) = (field, self.model.removal.as_mut()) else {
            return;
        };
        let (text, most) = if field == Action::Words {
            (&mut r.words, help::MAX_WORDS)
        } else {
            (&mut r.note, report::MAX_NOTE)
        };
        let changed = match c {
            // Ctrl+V.
            Some('\u{16}') => pasted.is_some_and(|new| report::paste(text, most, &new)),
            // Backspace, and Ctrl+Backspace for the last word.
            Some('\u{8}') => text.pop().is_some(),
            Some('\u{7f}') => {
                let kept = text.trim_end().rfind(' ').map_or(0, |i| i + 1);
                let had = !text.is_empty();
                text.truncate(kept);
                had
            }
            Some(c) => report::type_char(text, most, c),
            None => false,
        };
        if changed {
            r.caret = true;
            self.want_focus = Some(field);
            self.relayout();
        }
    }

    /// A new try's failure may be told again: the last one's report is that try's.
    fn forget_report(&mut self) {
        self.reporter = None;
        self.model.told = layout::Told::Idle;
        self.stop_report_timer();
    }

    fn stop_report_timer(&mut self) {
        // SAFETY: our own window's timer.
        unsafe {
            let _ = KillTimer(Some(self.hwnd), REPORT_TIMER);
        }
    }

    fn stop_timer(&mut self) {
        // SAFETY: our own window's timer.
        unsafe {
            let _ = KillTimer(Some(self.hwnd), TIMER);
        }
    }

    /// Closes the window from its message loop, after the current message.
    fn finish(&mut self) {
        self.stop_timer();
        self.stop_report_timer();
        // Removed: this program and the program's folder go once it has ended.
        if self.model.screen == Screen::Removed
            && let Some(t) = &self.target
        {
            CLEAN_UP.with(|c| *c.borrow_mut() = Some(t.program.clone()));
        }
        // SAFETY: posts to our own window.
        unsafe {
            let _ = PostMessageW(Some(self.hwnd), WM_QUIT_WINDOW, WPARAM(0), LPARAM(0));
        }
    }

    /// Opens the language list, its search field with the keys, or closes it.
    fn toggle_list(&mut self) {
        if self.model.picker.is_some() {
            self.close_list();
            return;
        }
        self.model.picker = Some(Picker::open(self.model.lang));
        self.want_focus = Some(Action::LanguageSearch);
        self.caret_timer();
        self.relayout();
    }

    fn close_list(&mut self) {
        if self.model.picker.take().is_none() {
            return;
        }
        self.drag = None;
        self.caret_timer();
        self.want_focus = Some(Action::Language);
        self.relayout();
    }

    /// The list's thumb where it is drawn, a little wider to be caught.
    fn thumb(&self) -> Option<Rect> {
        let p = self.model.picker.as_ref()?;
        let t = picker::thumb(p.shown(self.model.lang).len(), p.scroll)?;
        let t = Rect::new(t.x - 6.0, t.y, t.w + 12.0, t.h);
        Some(if self.model.lang.rtl() {
            t.mirrored(layout::WIDTH)
        } else {
            t
        })
    }

    /// A key while the language list is open; `false` leaves it to the window.
    fn list_key(&mut self, vk: u16) -> bool {
        let ui = self.model.lang;
        let focused = self
            .focus
            .and_then(|i| self.targets.get(i))
            .map(|t| t.action);
        let Some(p) = self.model.picker.as_mut() else {
            return false;
        };
        let rows = (picker::GRID_MAX / picker::ROW).floor() as isize;
        let cols = picker::COLUMNS as isize;
        let ahead = if ui.rtl() { -1 } else { 1 };
        let moved = match vk {
            v if v == VK_ESCAPE.0 => {
                if p.query.is_empty() {
                    self.close_list();
                } else {
                    p.clear();
                    self.want_focus = Some(Action::LanguageSearch);
                    self.relayout();
                }
                return true;
            }
            v if v == VK_RETURN.0 || v == VK_SPACE.0 => {
                let pick = match focused {
                    Some(
                        a @ (Action::PickLanguage(_) | Action::HelpTranslate | Action::Language),
                    ) => Some(a),
                    // In the search field Space is a letter (WM_CHAR); Enter takes the
                    // highlighted language.
                    _ if v == VK_RETURN.0 => {
                        p.active_lang(ui).map(|l| Action::PickLanguage(l.index()))
                    }
                    _ => None,
                };
                if let Some(action) = pick {
                    self.act(action);
                }
                return true;
            }
            v if v == VK_RIGHT.0 => p.step(ui, ahead),
            v if v == VK_LEFT.0 => p.step(ui, -ahead),
            v if v == VK_DOWN.0 => p.step(ui, cols),
            v if v == VK_UP.0 => p.step(ui, -cols),
            v if v == VK_NEXT.0 => p.step(ui, cols * rows),
            v if v == VK_PRIOR.0 => p.step(ui, -cols * rows),
            v if v == VK_HOME.0 => p.jump(ui, false),
            v if v == VK_END.0 => p.jump(ui, true),
            _ => return false,
        };
        if let Some(lang) = moved {
            self.want_focus = Some(Action::PickLanguage(lang.index()));
            self.relayout();
        }
        true
    }

    /// A letter typed while the language list is open, as WM_CHAR gives it.
    fn list_char(&mut self, unit: u16) {
        let ui = self.model.lang;
        let Some(p) = self.model.picker.as_mut() else {
            return;
        };
        let c = match unit {
            0xd800..=0xdbff => {
                self.high_surrogate = Some(unit);
                return;
            }
            0xdc00..=0xdfff => {
                let Some(high) = self.high_surrogate.take() else {
                    return;
                };
                char::decode_utf16([high, unit]).next().and_then(Result::ok)
            }
            _ => char::from_u32(u32::from(unit)),
        };
        self.high_surrogate = None;
        let changed = match c {
            // Backspace, and Ctrl+Backspace for the whole search.
            Some('\u{8}') => p.erase(ui),
            Some('\u{7f}') => {
                let had = !p.query.is_empty();
                p.clear();
                had
            }
            Some(c) => p.type_char(ui, c),
            None => false,
        };
        if changed {
            self.want_focus = Some(Action::LanguageSearch);
            self.relayout();
        }
    }

    fn set_language(&mut self, lang: Lang) {
        self.model.lang = lang;
        self.lang_chosen = true;
        say_when(&mut self.model);
        if let Some(worker) = &self.worker {
            worker.set_language(lang);
        }
        self.apply_theme();
        self.relayout();
    }

    /// The folder picker's title and where it opens.
    fn folder_request(&self, data: bool) -> (&'static str, String) {
        let w = self.model.lang.words();
        if data {
            (w.pick_data, self.model.data.path.clone())
        } else {
            (w.pick_program, self.model.program.path.clone())
        }
    }

    /// The games' folder as the settings show it: the program's `launcher-data` while
    /// portable, else the one chosen or the default.
    fn show_data(&mut self) {
        let path = if self.model.portable {
            winpath::join(&self.model.program.path, remove::PORTABLE_DATA)
        } else {
            // With none chosen, where the launcher would keep them: a kept pointer's
            // folder, else the default one.
            self.data_chosen
                .clone()
                .unwrap_or_else(|| uninstall::data_of(&self.env, &self.model.program.path))
        };
        self.model.data.free = shell::free_space(&path);
        self.model.data.path = path;
        self.model.data.problem = None;
        self.model.data.admin = false;
    }

    /// Says now what the plan would refuse, and where the folders really go (a
    /// «Fenek Launcher» folder inside a shared one).
    fn check_plan(&mut self) {
        match plan::plan(&self.args(), &self.env, &Disk) {
            Ok(plan) => {
                if !winpath::same(&self.model.program.path, &plan.program_dir) {
                    self.model.program.free = shell::free_space(&plan.program_dir);
                }
                self.model.program.path = plan.program_dir.clone();
                if self.model.portable {
                    self.show_data();
                } else if let Some(d) = &plan.data_dir {
                    if !winpath::same(&self.model.data.path, d) {
                        self.model.data.free = shell::free_space(d);
                    }
                    self.model.data.path = d.clone();
                }
                self.show_admin(&plan);
            }
            Err(e) => self.model.show_problem(e),
        }
        // Where the games really go now: a cloud or network folder is warned about.
        self.model.data.risk = self
            .places
            .as_ref()
            .and_then(|p| place::risk(&self.model.data.path, p));
    }

    fn folder_picked(&mut self, data: bool, picked: &str) {
        let folder = if data {
            &mut self.model.data
        } else {
            &mut self.model.program
        };
        match winpath::normalize(picked) {
            Ok(path) => {
                folder.free = shell::free_space(&path);
                folder.path = path.clone();
                folder.problem = None;
                if data {
                    // The fast path's word on space was about the folder it chose.
                    self.model.space = None;
                    self.data_chosen = Some(path);
                } else {
                    self.program_chosen = Some(path);
                }
            }
            Err(problem) => folder.problem = Some(layout::Problem::Path(problem)),
        }
        self.check_plan();
        self.relayout();
    }

    fn act(&mut self, action: Action) {
        match action {
            Action::Retry if self.model.removal.is_some() => self.remove(),
            // A newer launcher is never replaced from here.
            Action::Install
                if self.model.update && self.model.present.standing == version::Standing::Newer => {
            }
            // An install already at work, or a button of a screen no longer shown
            // (two clicks queued before the window was drawn again): nothing more.
            Action::Install | Action::Retry
                if self.worker.as_ref().is_some_and(|w| !w.finished())
                    || self.pending.is_some()
                    || !matches!(
                        (action, self.model.screen),
                        (Action::Install, Screen::Main | Screen::Settings)
                            | (Action::Retry, Screen::Failed(_))
                    ) => {}
            // The launcher's game runs: the install waits for it to end, from every
            // way in (the main button, Settings, a retry), asked afresh each time.
            Action::Install | Action::Retry if self.game_runs_now() => {
                self.worker = None;
                self.model.present.game = true;
                self.model.present.waiting = true;
                self.model.screen = Screen::Main;
                self.focus = None;
                // The wait is watched on the timer, stopped after a failure.
                // SAFETY: a timer on our own window.
                unsafe { SetTimer(Some(self.hwnd), TIMER, 100, None) };
                self.relayout();
            }
            Action::Install | Action::Retry => {
                self.worker = None;
                self.install();
            }
            Action::OpenInstalled => {
                if let Some(dir) = self.installed.clone() {
                    self.model.screen = Screen::Opening;
                    self.relayout();
                    self.exit = if engine::open_installed(&dir) { 0 } else { 4 };
                    self.finish();
                }
            }
            // The question comes first where the launcher may be mended instead.
            Action::Remove if self.model.screen != Screen::Remove => self.ask_removal(),
            Action::Remove => {
                if self.remover.is_none() {
                    self.remove();
                }
            }
            Action::Mend => {
                if let Some(mender) = &self.mender {
                    mender.hurry();
                } else {
                    self.mend();
                }
            }
            Action::Restart => self.restart(),
            Action::FreeSpace => shell::open_storage(self.hwnd),
            Action::ToggleEverything => {
                if self.remover.is_none()
                    && let Some(r) = self.model.removal.as_mut()
                {
                    r.everything = !r.everything;
                    self.relayout();
                }
            }
            Action::OpenFolder => {
                if let Some(r) = &self.model.removal {
                    shell::open_folder(self.hwnd, &r.data);
                }
            }
            Action::Reason(i) => {
                if let Some(r) = self.model.removal.as_mut()
                    && usize::from(i) < crate::reason::REASONS.len()
                {
                    // Pressed again, it is taken back.
                    r.reason = (r.reason != Some(i)).then_some(i);
                    self.relayout();
                }
            }
            Action::ToggleLogs => {
                if let Some(r) = self.model.removal.as_mut() {
                    r.logs = !r.logs;
                    self.relayout();
                }
            }
            Action::LogsHelp => {
                if let Some(r) = self.model.removal.as_mut() {
                    r.help = !r.help;
                    self.relayout();
                }
            }
            Action::Done => {
                self.answer();
                self.finish();
            }
            Action::Settings => {
                self.model.screen = Screen::Settings;
                self.focus = None;
                self.relayout();
            }
            Action::Back if self.model.removal.is_some() => {
                if let Screen::Help(from) = self.model.screen {
                    self.show_help(layout::back(from, &self.model.known.look));
                }
            }
            Action::Tile(i) if self.remover.is_none() => {
                match layout::leads(i, &self.model.known.look) {
                    Some(Leads::To(screen)) => self.show_help(screen),
                    Some(Leads::Launcher(topic)) => self.open_launcher(Some(topic)),
                    None => {}
                }
            }
            Action::Tile(_) => {}
            Action::Help(topic) => self.open_launcher(Some(topic)),
            Action::NotBought => self.show_help(Screen::Help(Help::NotBought)),
            Action::Password => shell::open_url(self.hwnd, PASSWORD_URL),
            Action::VirusTotal => {
                shell::open_url(self.hwnd, &help::report_url(&self.scanned));
            }
            Action::Safety => shell::open_url(self.hwnd, SAFETY_URL),
            Action::Back => {
                self.model.screen = Screen::Main;
                self.focus = None;
                self.relayout();
            }
            Action::Language => self.toggle_list(),
            Action::LanguageSearch => {}
            Action::PickLanguage(i) => {
                if let Some(lang) = Lang::at(i) {
                    self.close_list();
                    self.set_language(lang);
                }
            }
            Action::HelpTranslate => shell::open_url(self.hwnd, HELP_URL),
            Action::Report => self.tell_us(),
            Action::Discord => shell::open_url(self.hwnd, DISCORD_URL),
            Action::Note | Action::Words => {
                self.want_focus = Some(action);
                self.relayout();
            }
            Action::AskFenek => {
                let help = self.model.screen;
                let r = self.model.removal.as_ref();
                let empty = r.is_none_or(|r| r.words.trim().is_empty());
                // Without a word there is nothing to look for: the field asks for one.
                if help == Screen::Help(Help::Tell) && empty {
                    self.want_focus = Some(Action::Words);
                    self.relayout();
                } else {
                    self.show_help(Screen::Help(Help::Reading));
                }
            }
            Action::ChangeData => self.pending = Some(Modal::Folder(true)),
            Action::ChangeProgram => self.pending = Some(Modal::Folder(false)),
            Action::ToggleStats => {
                self.model.stats = !self.model.stats;
                // Turned off after a try: nothing about it goes.
                if !self.model.stats {
                    RECORD.with(|r| *r.borrow_mut() = None);
                }
                self.relayout();
            }
            Action::ToggleDesktop => {
                self.model.desktop = !self.model.desktop;
                self.relayout();
            }
            Action::ToggleAutostart => {
                self.model.autostart = !self.model.autostart;
                self.relayout();
            }
            Action::TogglePortable => {
                self.model.portable = !self.model.portable;
                self.show_data();
                self.check_plan();
                self.relayout();
            }
            Action::Terms => shell::open_url(self.hwnd, TERMS_URL),
            Action::Privacy => shell::open_url(self.hwnd, PRIVACY_URL),
            Action::StatsInfo => shell::open_url(self.hwnd, STATS_URL),
            Action::Manual => shell::open_url(self.hwnd, webview::MANUAL),
            Action::Cancel if self.model.removal.is_some() => match &self.remover {
                // Stops waiting for the game; nothing was removed.
                Some(remover) if self.model.screen == Screen::Remove => remover.cancel(),
                Some(_) => {}
                None => self.finish(),
            },
            Action::Cancel if self.model.present.waiting => {
                self.model.present.waiting = false;
                self.focus = None;
                self.relayout();
            }
            // The second press of a double click on "Install".
            Action::Cancel if layout::cancel_too_soon(self.started.elapsed()) => {
                log::line("cancel too_soon");
            }
            Action::Cancel => {
                if let Some(worker) = &self.worker {
                    worker.cancel();
                }
            }
            Action::Minimize => {
                // SAFETY: our own window.
                unsafe {
                    let _ = ShowWindow(self.hwnd, SW_MINIMIZE);
                }
            }
            Action::Close => self.close(),
            Action::OpenAgain => {
                if let Some(plan) = self.plan.clone() {
                    self.model.screen = Screen::Opening;
                    self.relayout();
                    self.exit = if engine::open_installed(&plan.program_dir) {
                        0
                    } else {
                        4
                    };
                    self.finish();
                }
            }
        }
    }

    /// Closes the panel of "?"; whether it was open.
    fn close_help(&mut self) -> bool {
        let help = self.model.removal.as_mut().map(|r| &mut r.help);
        let open = help.is_some_and(std::mem::take);
        if open {
            self.relayout();
        }
        open
    }

    /// The window's close button: during the install it stops it if that is safe,
    /// otherwise the window only goes down to the taskbar.
    fn close(&mut self) {
        log::line(&format!("close screen={:?}", self.model.screen));
        match self.model.screen {
            // The work goes on; the window only goes down to the taskbar.
            Screen::Removing | Screen::Mending(_) => {
                self.act(Action::Minimize);
                return;
            }
            Screen::Remove if self.remover.is_some() => {
                self.act(Action::Cancel);
                return;
            }
            _ => {}
        }
        // The install goes on, as a removal does: a closed window or Esc is no answer to
        // "stop installing" (most runs that ended without a launcher were stopped this
        // early, in the first 30 seconds). Only the Cancel button stops it.
        if self.model.screen == Screen::Working {
            self.act(Action::Minimize);
            return;
        }
        if self.model.screen == Screen::Opening {
            return;
        }
        self.finish();
    }

    fn key(&mut self, vk: u16) {
        self.keyboard = true;
        if self.list_key(vk) {
            return;
        }
        let n = self.targets.len();
        if vk == VK_TAB.0 && n > 0 {
            // SAFETY: reads the Shift key's state.
            let back = unsafe { GetKeyState(i32::from(VK_SHIFT.0)) } < 0;
            self.focus = Some(match (self.focus, back) {
                (None, false) => 0,
                (None, true) => n - 1,
                (Some(i), false) => (i + 1) % n,
                (Some(i), true) => (i + n - 1) % n,
            });
            self.invalidate();
        } else if (vk == VK_RETURN.0 || vk == VK_SPACE.0) && self.typing().is_some() {
            // Typed into the answer field: its WM_CHAR adds the space; Enter adds nothing.
        } else if vk == VK_RETURN.0 || vk == VK_SPACE.0 {
            let focused = self
                .focus
                .and_then(|i| self.targets.get(i))
                .map(|t| t.action);
            match focused {
                Some(action) => self.act(action),
                None if vk == VK_RETURN.0
                    && matches!(self.model.screen, Screen::Main | Screen::Settings) =>
                {
                    // The main button: "Open" beside the same or a newer launcher.
                    let opens = self.model.update
                        && self.model.screen == Screen::Main
                        && self.model.present.standing != version::Standing::Older;
                    self.act(if opens {
                        Action::OpenInstalled
                    } else {
                        Action::Install
                    });
                }
                None => {}
            }
        } else if vk == VK_ESCAPE.0 {
            if self.close_help() {
                return;
            }
            match self.model.screen {
                Screen::Settings => self.act(Action::Back),
                Screen::Help(from) if from != (Help::Crash { first: true }) => {
                    self.act(Action::Back);
                }
                _ => self.close(),
            }
        }
    }
}

thread_local! {
    /// The App is lent out: a message sent while it is (a window's text, its size,
    /// the capture) gets Windows' own handling instead of a second loan.
    static LENT: Cell<bool> = const { Cell::new(false) };
}

/// The window's App, lent for one message.
struct Lent(*mut App);

impl Deref for Lent {
    type Target = App;
    fn deref(&self) -> &App {
        // SAFETY: `app` made this from the live App and lends it out only once.
        unsafe { &*self.0 }
    }
}

impl DerefMut for Lent {
    fn deref_mut(&mut self) -> &mut App {
        // SAFETY: as above.
        unsafe { &mut *self.0 }
    }
}

impl Drop for Lent {
    fn drop(&mut self) {
        LENT.with(|l| l.set(false));
    }
}

fn app(hwnd: HWND) -> Option<Lent> {
    if LENT.with(Cell::get) {
        return None;
    }
    // SAFETY: GWLP_USERDATA holds the App made in `run` until WM_NCDESTROY takes it
    // back; only this thread uses it, and only one loan at a time.
    let ptr = unsafe { GetWindowLongPtrW(hwnd, GWLP_USERDATA) } as *mut App;
    if ptr.is_null() {
        return None;
    }
    LENT.with(|l| l.set(true));
    Some(Lent(ptr))
}

enum Request {
    Folder(bool, &'static str, String),
    Elevate(Plan),
}

/// Runs what `act` asked for with nothing lent, then gives the answer to the window.
fn run_pending(hwnd: HWND) {
    let request = {
        let Some(mut app) = app(hwnd) else { return };
        let Some(modal) = app.pending.take() else {
            return;
        };
        match modal {
            Modal::Folder(data) => {
                let (title, start) = app.folder_request(data);
                Some(Request::Folder(data, title, start))
            }
            Modal::Elevate(plan) => Some(Request::Elevate(plan)),
        }
    };
    match request {
        Some(Request::Folder(data, title, start)) => {
            if let Some(picked) = shell::pick_folder(hwnd, title, &start)
                && let Some(mut app) = app(hwnd)
            {
                app.folder_picked(data, &picked);
            }
        }
        Some(Request::Elevate(plan)) => {
            let asked = elevate::user_sid()
                .ok_or(elevate::Elevation::Failed)
                .and_then(|grant| {
                    elevate::ask(
                        hwnd,
                        &Prepare {
                            grant,
                            folders: plan.admin.clone(),
                        },
                    )
                });
            if let Some(mut app) = app(hwnd) {
                app.finish_elevation(plan, asked);
            }
        }
        None => {}
    }
}

extern "system" fn wndproc(hwnd: HWND, msg: u32, wparam: WPARAM, lparam: LPARAM) -> LRESULT {
    // These run with no borrow of the App: WM_QUIT_WINDOW destroys the window,
    // WM_DESTROY ends the message loop even if re-entered, and WM_NCDESTROY drops App.
    if msg == WM_QUIT_WINDOW {
        // SAFETY: our own window.
        unsafe {
            let _ = DestroyWindow(hwnd);
        }
        return LRESULT(0);
    }
    // A screen reader's first question: answered without the App.
    if msg == WM_GETOBJECT
        && let Some(result) = uia::get_object(hwnd, wparam, lparam)
    {
        return result;
    }
    if msg == WM_DESTROY {
        let exit = app(hwnd).map_or(CLOSED, |app| app.exit);
        log::line(&format!("destroy exit={exit}"));
        // Release UIA with nothing borrowed: UiaDisconnectProvider may dispatch COM calls.
        uia::release(hwnd);
        // SAFETY: always ends this thread's message loop once the window is destroyed.
        unsafe { PostQuitMessage(i32::from(exit)) };
        return LRESULT(0);
    }
    if msg == WM_NCDESTROY {
        // SAFETY: the window is going: its App is dropped here, once, never while lent.
        // Because DefWindowProcW and modal calls always run with LENT == false, this is
        // never reached during an active borrow; guard anyway to prevent use-after-free.
        unsafe {
            if !LENT.with(Cell::get) {
                let ptr = SetWindowLongPtrW(hwnd, GWLP_USERDATA, 0) as *mut App;
                if !ptr.is_null() {
                    drop(Box::from_raw(ptr));
                }
            }
            return DefWindowProcW(hwnd, msg, wparam, lparam);
        }
    }
    let handled = {
        let Some(mut app) = app(hwnd) else {
            // SAFETY: Windows' own handling, before the App is there or while it is lent.
            return unsafe { DefWindowProcW(hwnd, msg, wparam, lparam) };
        };
        handle(&mut app, hwnd, msg, wparam, lparam)
    };
    let result = match handled {
        Some(result) => result,
        // SAFETY: Lent was dropped above, so DefWindowProcW's modal loops and re-entrant
        // messages (WM_NCLBUTTONDOWN -> WM_SYSCOMMAND -> WM_CLOSE, WM_PAINT while moving)
        // can borrow App normally.
        None => unsafe { DefWindowProcW(hwnd, msg, wparam, lparam) },
    };
    run_pending(hwnd);
    result
}

/// Handles messages owned by our window; returns `None` to let `DefWindowProcW` run
/// after the borrow of `App` is released.
fn handle(app: &mut App, hwnd: HWND, msg: u32, wparam: WPARAM, lparam: LPARAM) -> Option<LRESULT> {
    match msg {
        WM_PAINT => {
            let mut ps = PAINTSTRUCT::default();
            // SAFETY: Begin/EndPaint pair on our own window.
            unsafe {
                BeginPaint(hwnd, &mut ps);
                app.paint();
                let _ = EndPaint(hwnd, &ps);
            }
            Some(LRESULT(0))
        }
        WM_SIZE => {
            let (w, h) = (
                (lparam.0 & 0xffff) as u32,
                ((lparam.0 >> 16) & 0xffff) as u32,
            );
            app.dpi = dpi_of(hwnd);
            app.renderer.resize(w, h, app.dpi);
            Some(LRESULT(0))
        }
        WM_DPICHANGED => {
            // SAFETY: Windows passes the suggested rectangle in lparam.
            let at = unsafe {
                let rc = &*(lparam.0 as *const RECT);
                (rc.left, rc.top)
            };
            app.refit(Some(at));
            Some(LRESULT(0))
        }
        WM_ENTERSIZEMOVE => {
            app.moving = true;
            None
        }
        // Moved to a monitor of the same scale but another work area, the window's
        // fitted scale may change with no WM_DPICHANGED: it is sized again, once the
        // move ends (a drag) or at once (a move by keys or by Windows).
        WM_EXITSIZEMOVE => {
            app.moving = false;
            app.refit_if_moved();
            None
        }
        WM_MOVE if !app.moving => {
            app.refit_if_moved();
            None
        }
        WM_MOUSEMOVE => {
            let (x, y) = app.point(lparam);
            if let Some(grip) = app.drag {
                let ui = app.model.lang;
                if let Some(p) = app.model.picker.as_mut() {
                    p.drag_to(ui, y - grip);
                }
                app.relayout();
                return Some(LRESULT(0));
            }
            let mut track = TRACKMOUSEEVENT {
                cbSize: std::mem::size_of::<TRACKMOUSEEVENT>() as u32,
                dwFlags: TME_LEAVE,
                hwndTrack: hwnd,
                dwHoverTime: 0,
            };
            // SAFETY: asks for WM_MOUSELEAVE on our own window.
            let _ = unsafe { TrackMouseEvent(&mut track) };
            let hover = app.hit(x, y);
            app.set_hover(hover);
            Some(LRESULT(0))
        }
        WM_MOUSELEAVE => {
            app.set_hover(None);
            Some(LRESULT(0))
        }
        WM_SETCURSOR if (lparam.0 & 0xffff) as u32 == HTCLIENT => {
            let mut p = POINT::default();
            // SAFETY: cursor queries and a shared system cursor.
            unsafe {
                let _ = GetCursorPos(&mut p);
                let _ = ScreenToClient(hwnd, &mut p);
                let k = 96.0 / app.dpi as f32;
                let cursor = match app.hit(p.x as f32 * k, p.y as f32 * k) {
                    Some(Action::LanguageSearch) => IDC_IBEAM,
                    Some(_) => IDC_HAND,
                    None => IDC_ARROW,
                };
                let cursor = LoadCursorW(None, cursor).ok();
                SetCursor(cursor);
            }
            Some(LRESULT(1))
        }
        WM_LBUTTONDOWN => {
            let (x, y) = app.point(lparam);
            app.keyboard = false;
            if let Some(thumb) = app.thumb()
                && thumb.contains(x, y)
            {
                app.drag = Some(y - thumb.y);
                // SAFETY: our own window.
                unsafe { SetCapture(hwnd) };
                return Some(LRESULT(0));
            }
            // A press beside the open list closes it and does nothing else.
            if app.hit(x, y).is_none()
                && layout::language_panel(&app.model).is_some_and(|p| !p.contains(x, y))
            {
                app.close_list();
                return Some(LRESULT(0));
            }
            // The panel of "?" closes at any press; one that lands on nothing else does
            // only that. "?" itself closes it when it is let go.
            let hit = app.hit(x, y);
            if hit != Some(Action::LogsHelp) && app.close_help() && hit.is_none() {
                return Some(LRESULT(0));
            }
            app.model.pressed = hit;
            // SAFETY: our own window.
            unsafe { SetCapture(hwnd) };
            app.relayout();
            Some(LRESULT(0))
        }
        WM_LBUTTONUP => {
            // SAFETY: releases our own capture.
            let _ = unsafe { ReleaseCapture() };
            if app.drag.take().is_some() {
                return Some(LRESULT(0));
            }
            let (x, y) = app.point(lparam);
            let pressed = app.model.pressed.take();
            let hit = app.hit(x, y);
            app.relayout();
            if let Some(action) = pressed.filter(|p| Some(*p) == hit) {
                app.focus = app.targets.iter().position(|t| t.action == action);
                app.act(action);
            }
            Some(LRESULT(0))
        }
        WM_CAPTURECHANGED | WM_CANCELMODE => {
            app.drag = None;
            if app.model.pressed.take().is_some() {
                app.relayout();
            }
            None
        }
        WM_KEYDOWN => {
            app.key(wparam.0 as u16);
            Some(LRESULT(0))
        }
        WM_CHAR if app.model.picker.is_some() => {
            app.list_char(wparam.0 as u16);
            Some(LRESULT(0))
        }
        WM_CHAR if app.typing().is_some() => {
            app.note_char(wparam.0 as u16);
            Some(LRESULT(0))
        }
        WM_MOUSEWHEEL if app.model.picker.is_some() => {
            // One row a notch; a touchpad's smaller steps move it by their share.
            let delta = f32::from((wparam.0 >> 16) as u16 as i16);
            let ui = app.model.lang;
            if let Some(p) = app.model.picker.as_mut() {
                p.scroll_by(ui, -delta / 120.0 * picker::ROW);
            }
            app.relayout();
            Some(LRESULT(0))
        }
        WM_TIMER if wparam.0 == CARET_TIMER => {
            if let Some(p) = app.model.picker.as_mut() {
                p.caret = !p.caret;
                app.relayout();
            } else if app.typing().is_some()
                && let Some(r) = app.model.removal.as_mut()
            {
                r.caret = !r.caret;
                app.relayout();
            }
            Some(LRESULT(0))
        }
        WM_TIMER if wparam.0 == REPORT_TIMER => {
            app.report_tick();
            Some(LRESULT(0))
        }
        WM_TIMER if wparam.0 == TIMER => {
            app.tick();
            Some(LRESULT(0))
        }
        WM_SETTINGCHANGE => {
            let dark = shell::dark_mode();
            if dark != app.model.theme.dark {
                app.model.theme = theme::theme(dark);
                app.apply_theme();
                app.relayout();
            }
            None
        }
        WM_CLOSE => {
            app.close();
            Some(LRESULT(0))
        }
        uia::WM_ACCESS_PRESS | uia::WM_ACCESS_FOCUS => {
            app.access(msg, wparam, lparam);
            Some(LRESULT(0))
        }
        _ => None,
    }
}

/// Closes the single-instance mutex handle when dropped.
struct SingleInstance(Option<HANDLE>);

impl Drop for SingleInstance {
    fn drop(&mut self) {
        if let Some(handle) = self.0.take() {
            // SAFETY: a mutex handle we created in `run`.
            unsafe {
                let _ = CloseHandle(handle);
            }
        }
    }
}

enum Existing {
    Raised,
    Hung,
    NoWindow,
}

/// Looks briefly for the first installer's window and brings it forward if it answers.
fn raise_existing() -> Existing {
    let deadline = Instant::now() + Duration::from_millis(1500);
    let mut found = None;
    loop {
        // SAFETY: plain window lookup by our own class name.
        if let Ok(other) = unsafe { FindWindowW(CLASS, None) } {
            found = Some(other);
            if unsafe { IsWindowVisible(other) }.as_bool() {
                break;
            }
        }
        if Instant::now() >= deadline {
            break;
        }
        std::thread::sleep(Duration::from_millis(100));
    }
    let Some(other) = found else {
        return Existing::NoWindow;
    };
    // SAFETY: checks whether the other window pumps messages within 1 s, then raises it.
    unsafe {
        let mut out = 0usize;
        let alive = SendMessageTimeoutW(
            other,
            WM_NULL,
            WPARAM(0),
            LPARAM(0),
            SMTO_ABORTIFHUNG | SMTO_BLOCK,
            1000,
            Some(&mut out),
        );
        if alive.0 == 0 {
            return Existing::Hung;
        }
        if IsIconic(other).as_bool() {
            let _ = ShowWindow(other, SW_RESTORE);
        }
        let _ = SetForegroundWindow(other);
    }
    Existing::Raised
}

fn resolved_lang(args: &Args) -> Lang {
    args.language
        .and_then(Lang::from_tag)
        .unwrap_or_else(shell::system_lang)
}

fn handle_already_running(args: &Args) -> u8 {
    let words = resolved_lang(args).words();
    match raise_existing() {
        Existing::Raised => log::line("already_running raised"),
        Existing::Hung => {
            log::line("already_running hung");
            sys::message(words.caption, words.already_running_hung);
        }
        Existing::NoWindow => {
            log::line("already_running no_window");
            sys::message(words.caption, words.already_running_background);
        }
    }
    ALREADY_RUNNING
}

/// Held while a silent install or uninstall runs.
pub struct Held(#[allow(dead_code)] SingleInstance);

/// The one-installer lock for a run without a window: `None` while another installer
/// or uninstaller runs (the caller exits with 14).
pub fn hold_silent() -> Option<Held> {
    // SAFETY: a named mutex of our own, closed by SingleInstance.
    unsafe {
        match CreateMutexW(None, true, w!("Local\\to.fenek.launcher.setup")) {
            Ok(mutex) if GetLastError() == ERROR_ALREADY_EXISTS => {
                let _ = CloseHandle(mutex);
                None
            }
            Ok(mutex) => Some(Held(SingleInstance(Some(mutex)))),
            Err(e) if e.code().0 as u32 == 0x8007_0005 => None,
            Err(_) => Some(Held(SingleInstance(None))),
        }
    }
}

/// Opens the window and runs it until it closes; returns the exit code.
pub fn run(args: &Args) -> u8 {
    // SAFETY: process setup on the main thread before any window.
    let single = unsafe {
        compat::dpi_awareness();
        let _ = CoInitializeEx(None, COINIT_APARTMENTTHREADED);
        // One installer at a time: a second one brings the first forward.
        match CreateMutexW(None, true, w!("Local\\to.fenek.launcher.setup")) {
            Ok(mutex) => {
                if GetLastError() == ERROR_ALREADY_EXISTS {
                    let _ = CloseHandle(mutex);
                    return handle_already_running(args);
                }
                log::line("mutex ok");
                SingleInstance(Some(mutex))
            }
            Err(e) => {
                let code = e.code().0 as u32;
                log::line(&format!("mutex err=0x{code:08x}"));
                // ERROR_ACCESS_DENIED: an elevated installer in this session owns the mutex.
                if code == 0x8007_0005 {
                    return handle_already_running(args);
                }
                SingleInstance(None)
            }
        }
    };
    let Some(env) = engine::environment() else {
        log::line("env missing");
        return 2;
    };
    log::line("env ok");
    let target = if args.uninstall {
        match Launcher::find() {
            Some(t) => {
                log::line("uninstall_target ok");
                Some(t)
            }
            None => {
                log::line("uninstall_target missing");
                return 2;
            }
        }
    } else {
        None
    };
    let uninstalling = target.is_some();
    let Some(app) = App::new(args, env, target) else {
        let words = resolved_lang(args).words();
        sys::message(words.caption, words.direct2d_missing);
        return 7;
    };
    let installed_watch = app.installed.is_some() && app.model.screen == Screen::Main;
    let mut app = Box::new(app);
    // SAFETY: the window class and window are made and used on this thread only; the
    // App moves into the window's user data and is dropped at WM_NCDESTROY.
    let code = unsafe {
        let Ok(instance) = GetModuleHandleW(None) else {
            log::line("module_handle err");
            return 7;
        };
        let class = WNDCLASSEXW {
            cbSize: std::mem::size_of::<WNDCLASSEXW>() as u32,
            style: CS_HREDRAW | CS_VREDRAW,
            lpfnWndProc: Some(wndproc),
            hInstance: instance.into(),
            hCursor: LoadCursorW(None, IDC_ARROW).unwrap_or_default(),
            lpszClassName: CLASS,
            ..Default::default()
        };
        RegisterClassExW(&class);
        let style = STYLE;
        let dpi = compat::system_dpi().max(96);
        let mut rc = RECT {
            left: 0,
            top: 0,
            right: scale(layout::WIDTH, dpi),
            bottom: scale(layout::HEIGHT, dpi),
        };
        compat::adjust_rect(&mut rc, style, WS_EX_APPWINDOW, dpi);
        let (w, h) = (rc.right - rc.left, rc.bottom - rc.top);
        let (sw, sh) = (GetSystemMetrics(SM_CXSCREEN), GetSystemMetrics(SM_CYSCREEN));
        let words = app.model.lang.words();
        let caption = HSTRING::from(words.caption);
        let hwnd = match CreateWindowExW(
            WS_EX_APPWINDOW,
            CLASS,
            &caption,
            style,
            ((sw - w) / 2).max(0),
            ((sh - h) / 2).max(0),
            w,
            h,
            None,
            None,
            Some(instance.into()),
            None,
        ) {
            Ok(hwnd) => hwnd,
            Err(e) => {
                log::line(&format!("window_create err=0x{:08x}", e.code().0 as u32));
                sys::message(words.caption, words.window_open_failed);
                return 7;
            }
        };
        log::line("window_created");
        app.hwnd = hwnd;
        let ptr = Box::into_raw(app);
        SetWindowLongPtrW(hwnd, GWLP_USERDATA, ptr as isize);
        // The window may have opened on a monitor of another scale, or on a screen
        // too small for it at its scale.
        fit_window(hwnd, None);
        if let Some(mut app) = self::app(hwnd) {
            app.apply_theme();
            app.relayout();
            if matches!(app.model.screen, Screen::Mending(_)) {
                app.mend();
            }
        }
        let _ = ShowWindow(hwnd, SW_SHOW);
        let _ = SetForegroundWindow(hwnd);
        log::line("shown");
        // The uninstaller's count and the running game show without a click, and so
        // do an installed launcher's window and game before an update.
        if uninstalling || installed_watch {
            SetTimer(Some(hwnd), TIMER, 100, None);
        }

        let mut msg = MSG::default();
        let mut code = CLOSED;
        loop {
            let got = GetMessageW(&mut msg, None, 0, 0);
            if got.0 == 0 {
                code = u8::try_from(msg.wParam.0).unwrap_or(CLOSED);
                break;
            }
            if got.0 == -1 {
                log::line(&format!("get_message err={}", GetLastError().0));
                break;
            }
            let _ = TranslateMessage(&msg);
            DispatchMessageW(&msg);
        }
        log::line(&format!("loop_end code={code}"));
        // Another installer may start while the record goes.
        drop(single);
        code
    };
    // Both go at once; the logs take longer than the record on a slow network.
    let sending = std::thread::spawn(|| unwork::wait_for_answers(Duration::from_secs(45)));
    send_record(Duration::from_secs(20));
    let _ = sending.join();
    if let Some(program) = CLEAN_UP.with(|c| c.borrow_mut().take()) {
        uninstall::clean_up_later(&program);
    }
    code
}
