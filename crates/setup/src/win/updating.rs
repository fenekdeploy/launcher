//! Compact Workbench updating splash shown on Windows after the player clicks
//! "Restart now", and the one process that installs the update.
//!
//! The launcher verifies the package, writes it to `%TEMP%\fenek-update-<pid>.exe`,
//! starts this splash and exits. The splash waits for the old launcher (`pid`) to
//! end, runs the package itself with no window (`/S /UPDATE /R`, as the updater
//! did), and closes the moment the updated launcher opens a visible window (or
//! [`MAX_WAIT`] after the package ended). A package that fails or cannot start
//! brings the old launcher back, which counts the failed install.
//!
//! The package installs where the registry says the launcher is, so it runs only for
//! that very launcher. A copy elsewhere (moved, or portable) is updated in its own
//! folder instead, without the package's installer ([`crate::moved`]).

use std::os::windows::process::CommandExt;
use std::path::{Path, PathBuf};
use std::process::{Child, Command};
use std::sync::{Arc, OnceLock};
use std::time::{Duration, Instant};

use windows::Win32::Foundation::{HWND, LPARAM, LRESULT, RECT, WPARAM};
use windows::Win32::Graphics::Gdi::{BeginPaint, EndPaint, InvalidateRect, PAINTSTRUCT};
use windows::Win32::System::Com::{COINIT_APARTMENTTHREADED, CoInitializeEx};
use windows::Win32::System::LibraryLoader::GetModuleHandleW;
use windows::Win32::UI::WindowsAndMessaging::{
    CS_HREDRAW, CS_VREDRAW, CreateWindowExW, DefWindowProcW, DestroyIcon, DestroyWindow,
    DispatchMessageW, GWLP_USERDATA, GetClientRect, GetMessageW, GetSystemMetrics,
    GetWindowLongPtrW, HICON, ICON_BIG, ICON_SMALL, IDC_ARROW, KillTimer, LoadCursorW, MSG,
    PostMessageW, PostQuitMessage, RegisterClassExW, SM_CXSCREEN, SM_CYSCREEN, SW_SHOW,
    SWP_NOACTIVATE, SWP_NOZORDER, SendMessageW, SetTimer, SetWindowLongPtrW, SetWindowPos,
    ShowWindow, TranslateMessage, WM_APP, WM_CLOSE, WM_DESTROY, WM_DPICHANGED, WM_NCDESTROY,
    WM_PAINT, WM_SETICON, WM_SETTINGCHANGE, WM_SIZE, WM_TIMER, WNDCLASSEXW, WS_CAPTION,
    WS_EX_APPWINDOW, WS_MINIMIZEBOX, WS_OVERLAPPED, WS_SYSMENU,
};
use windows::core::{HSTRING, PCWSTR, w};

use super::render::Renderer;
use super::shell::{self, Taskbar};
use crate::args::{Args, Updating};
use crate::compat;
use crate::plan::LAUNCHER_EXE;
use crate::sys;
use crate::ui::layout::{self, UPDATING_HEIGHT, UPDATING_WIDTH};
use crate::ui::text::Lang;
use crate::ui::theme::{self, Theme};

const CLASS: PCWSTR = w!("FenekLauncherUpdating");
const TIMER: usize = 1;
const FRAME_MS: u32 = 50;
/// Hard cap after the package ended, so the splash can never linger if the updated
/// launcher exits or starts in tray.
const MAX_WAIT: Duration = Duration::from_secs(45);
/// Longest a package may run with the card shown; past it the card goes and the
/// splash waits for the package with no window.
const MAX_INSTALL: Duration = Duration::from_secs(10 * 60);
/// `CREATE_NO_WINDOW`: the package is silent and gets no console either.
const NO_WINDOW: u32 = 0x0800_0000;
/// If the old launcher PID is somehow still alive after this long, start watching for the new one anyway.
const OLD_PID_GRACE: Duration = Duration::from_secs(8);

struct Splash {
    hwnd: HWND,
    renderer: Renderer,
    taskbar: Taskbar,
    lang: Lang,
    theme_override: Option<bool>,
    theme: &'static Theme,
    version: String,
    old_pid: u32,
    old_exited: bool,
    target_exe: Option<PathBuf>,
    /// When the package ended, set by the install thread.
    done: Arc<OnceLock<Instant>>,
    started: Instant,
    last_check: Instant,
    icons: (Option<HICON>, Option<HICON>),
}

/// Whether `path` is the package the launcher wrote: a plain file (not a link to another
/// program) right in the temporary folder. Only such a file is run, and only such a file
/// is removed afterwards.
fn our_package(path: &Path) -> bool {
    let Some(folder) = path.parent().and_then(|f| f.canonicalize().ok()) else {
        return false;
    };
    let Ok(temp) = std::env::temp_dir().canonicalize() else {
        return false;
    };
    let plain_file = std::fs::symlink_metadata(path).is_ok_and(|m| m.file_type().is_file());
    folder == temp && plain_file
}

/// Whether the launcher `exe` is the one installed, in the folder the registry names.
pub(super) fn registered_here(exe: &Path) -> bool {
    let real = |p: &Path| p.canonicalize().ok();
    let (Some(folder), Some(installed)) = (
        exe.parent().and_then(real),
        sys::installed_dir().and_then(|d| real(Path::new(&d))),
    ) else {
        return false;
    };
    let text = |p: &Path| p.to_string_lossy().into_owned();
    crate::winpath::same(
        text(&folder).trim_start_matches(r"\\?\"),
        text(&installed).trim_start_matches(r"\\?\"),
    )
}

/// Starts the package silently; the caller has checked it with [`our_package`].
fn start_package(path: &Path) -> Option<Child> {
    Command::new(path)
        .args(["/S", "/UPDATE", "/R"])
        .creation_flags(NO_WINDOW)
        .spawn()
        .ok()
}

/// Updates the copy `exe` in its own folder and opens it; `true` once the new launcher
/// runs. One that ends with a failure before its window shows gets its old programs
/// back, and the caller opens the old one.
fn update_in_place(package: &Path, exe: &Path, old_pid: u32) -> bool {
    let Ok(exe) = exe.canonicalize() else {
        return false;
    };
    let swapped = match crate::moved::update(package, &exe) {
        Ok(swapped) => swapped,
        Err(e) => {
            crate::log::line(&format!("updating in_place failed {e}"));
            return false;
        }
    };
    let mut command = Command::new(&exe);
    if let Some(dir) = exe.parent() {
        command.current_dir(dir);
    }
    let Ok(mut child) = command.spawn() else {
        let back = swapped.undo().is_ok();
        crate::log::line(&format!("updating in_place start failed back={back}"));
        return false;
    };
    let start = Instant::now();
    while start.elapsed() < MAX_WAIT {
        if sys::other_launcher_window_open(&exe, old_pid) {
            crate::log::line("updating in_place opened");
            swapped.finish();
            return true;
        }
        match child.try_wait() {
            Ok(Some(status)) if !status.success() => {
                let back = swapped.undo().is_ok();
                crate::log::line(&format!("updating in_place exited back={back}"));
                return false;
            }
            // Ended well with no window: it handed over to a launcher already open.
            Ok(Some(_)) => {
                swapped.finish();
                return true;
            }
            _ => {}
        }
        std::thread::sleep(Duration::from_millis(200));
    }
    // Still starting (or in the tray): it stays; the old programs go at the next update.
    crate::log::line("updating in_place no window yet");
    true
}

/// Brings the launcher that was there back when the update did not go in.
fn reopen(target: Option<&Path>) {
    if let Some(exe) = target {
        let mut command = Command::new(exe);
        if let Some(dir) = exe.parent() {
            command.current_dir(dir);
        }
        let _ = command.spawn();
    }
}

fn scale(dip: f32, dpi: u32) -> i32 {
    (dip * dpi as f32 / 96.0).round() as i32
}

impl Splash {
    fn resolve_theme(override_dark: Option<bool>) -> &'static Theme {
        theme::theme(override_dark.unwrap_or_else(shell::dark_mode))
    }

    fn paint(&mut self) {
        let mut rc = RECT::default();
        // SAFETY: `self.hwnd` is our live window.
        let _ = unsafe { GetClientRect(self.hwnd, &mut rc) };
        let size = (
            u32::try_from(rc.right - rc.left).unwrap_or(1).max(1),
            u32::try_from(rc.bottom - rc.top).unwrap_or(1).max(1),
        );
        let dpi = compat::window_dpi(self.hwnd).max(96);
        // Smooth 1.6-second sweep across the Minecraft-block bar.
        let phase = (self.started.elapsed().as_secs_f32() / 1.6).fract();
        let items = layout::updating_items(self.theme, self.lang, &self.version, phase);
        let drawn = self
            .renderer
            .draw(self.hwnd, size, dpi, self.theme, &items, None);
        if drawn.recreate {
            // SAFETY: requests one fresh paint after render target loss.
            let _ = unsafe { InvalidateRect(Some(self.hwnd), None, false) };
        }
    }

    fn tick(&mut self) {
        // SAFETY: invalidates our own window for smooth animation.
        let _ = unsafe { InvalidateRect(Some(self.hwnd), None, false) };

        let too_long = match self.done.get() {
            Some(at) => at.elapsed() >= MAX_WAIT,
            None => self.started.elapsed() >= MAX_INSTALL,
        };
        if too_long {
            self.close();
            return;
        }
        if self.last_check.elapsed() < Duration::from_millis(200) {
            return;
        }
        self.last_check = Instant::now();

        if !self.old_exited
            && (!sys::pid_alive(self.old_pid) || self.started.elapsed() >= OLD_PID_GRACE)
        {
            self.old_exited = true;
        }
        if self.old_exited
            && let Some(exe) = &self.target_exe
            && sys::other_launcher_window_open(exe, self.old_pid)
        {
            self.close();
        }
    }

    /// Asks for the window to go once this message is handled: `DestroyWindow` here
    /// would run `WM_NCDESTROY`, which frees this splash, while it is still borrowed.
    fn close(&self) {
        // SAFETY: posts a message to our own window.
        let _ = unsafe { PostMessageW(Some(self.hwnd), WM_QUIT_SPLASH, WPARAM(0), LPARAM(0)) };
    }
}

impl Drop for Splash {
    fn drop(&mut self) {
        // SAFETY: icons were created by LoadImageW for this window.
        unsafe {
            if let Some(icon) = self.icons.0 {
                let _ = DestroyIcon(icon);
            }
            if let Some(icon) = self.icons.1 {
                let _ = DestroyIcon(icon);
            }
        }
    }
}

/// Destroys the window once the message that asked for it is done.
const WM_QUIT_SPLASH: u32 = WM_APP + 1;

unsafe extern "system" fn wndproc(hwnd: HWND, msg: u32, wparam: WPARAM, lparam: LPARAM) -> LRESULT {
    // SAFETY: pointer installed with SetWindowLongPtrW during `run` and reclaimed at WM_NCDESTROY.
    let ptr = unsafe { GetWindowLongPtrW(hwnd, GWLP_USERDATA) } as *mut Splash;
    if ptr.is_null() {
        return unsafe { DefWindowProcW(hwnd, msg, wparam, lparam) };
    }
    // Each arm borrows the splash only for its own work, never across a call that may
    // send this window another message (`SetWindowPos`, `DestroyWindow`).
    // SAFETY: the pointer is live until WM_NCDESTROY, and no other borrow is held.
    let splash = || unsafe { &mut *ptr };
    match msg {
        WM_PAINT => {
            let mut ps = PAINTSTRUCT::default();
            // SAFETY: standard BeginPaint/EndPaint pair for our window.
            unsafe {
                let _ = BeginPaint(hwnd, &mut ps);
                splash().paint();
                let _ = EndPaint(hwnd, &ps);
            }
            LRESULT(0)
        }
        WM_TIMER if wparam.0 == TIMER => {
            splash().tick();
            LRESULT(0)
        }
        WM_SIZE => {
            let w = u32::from((lparam.0 & 0xffff) as u16).max(1);
            let h = u32::from(((lparam.0 >> 16) & 0xffff) as u16).max(1);
            let dpi = compat::window_dpi(hwnd).max(96);
            splash().renderer.resize(w, h, dpi);
            LRESULT(0)
        }
        WM_DPICHANGED => {
            let dpi = u32::from((wparam.0 & 0xffff) as u16).max(96);
            // SAFETY: lparam points to Windows' suggested RECT on WM_DPICHANGED.
            let suggested = unsafe { *(lparam.0 as *const RECT) };
            let _ = unsafe {
                SetWindowPos(
                    hwnd,
                    None,
                    suggested.left,
                    suggested.top,
                    suggested.right - suggested.left,
                    suggested.bottom - suggested.top,
                    SWP_NOZORDER | SWP_NOACTIVATE,
                )
            };
            splash().renderer.resize(
                u32::try_from(suggested.right - suggested.left)
                    .unwrap_or(1)
                    .max(1),
                u32::try_from(suggested.bottom - suggested.top)
                    .unwrap_or(1)
                    .max(1),
                dpi,
            );
            LRESULT(0)
        }
        WM_SETTINGCHANGE if splash().theme_override.is_none() => {
            let theme = Splash::resolve_theme(None);
            splash().theme = theme;
            shell::title_bar(hwnd, theme.dark, theme.bg, theme.border);
            let _ = unsafe { InvalidateRect(Some(hwnd), None, false) };
            LRESULT(0)
        }
        WM_CLOSE | WM_QUIT_SPLASH => {
            // SAFETY: destroys our own window on its owning UI thread, with no borrow
            // of the splash held.
            let _ = unsafe { DestroyWindow(hwnd) };
            LRESULT(0)
        }
        WM_DESTROY => {
            // SAFETY: stops timer and quits this splash message loop.
            unsafe {
                let _ = KillTimer(Some(hwnd), TIMER);
                PostQuitMessage(0);
            }
            LRESULT(0)
        }
        WM_NCDESTROY => {
            // SAFETY: transfers ownership back to Box and clears GWLP_USERDATA.
            unsafe {
                SetWindowLongPtrW(hwnd, GWLP_USERDATA, 0);
                drop(Box::from_raw(ptr));
            }
            LRESULT(0)
        }
        _ => unsafe { DefWindowProcW(hwnd, msg, wparam, lparam) },
    }
}

/// Installs the update under the branded Workbench card, which stays until the
/// updated launcher opens. The install runs on its own thread, so it goes on, and the
/// package is removed, even when the card cannot open or is closed.
pub fn run(args: &Args, updating: &Updating) -> u8 {
    // The launcher said where it is; else ask its process (it may be gone already),
    // then the install's own entry.
    let target_exe = updating
        .launcher
        .as_ref()
        .map(PathBuf::from)
        .filter(|exe| exe.is_file())
        .or_else(|| sys::process_image(updating.pid).map(PathBuf::from))
        .or_else(|| sys::installed_dir().map(|dir| PathBuf::from(dir).join(LAUNCHER_EXE)));
    let done = Arc::new(OnceLock::new());
    let worker = {
        let (pid, package) = (updating.pid, PathBuf::from(&updating.package));
        let (target, done) = (target_exe.clone(), Arc::clone(&done));
        std::thread::spawn(move || install(pid, &package, target.as_deref(), &done))
    };
    show(args, updating, target_exe, done);
    let _ = worker.join();
    0
}

/// Waits for the old launcher to end, runs the package and removes it; brings the old
/// launcher back when the package fails or cannot start.
fn install(pid: u32, package: &Path, target: Option<&Path>, done: &OnceLock<Instant>) {
    let start = Instant::now();
    while sys::pid_alive(pid) && start.elapsed() < OLD_PID_GRACE {
        std::thread::sleep(Duration::from_millis(100));
    }
    // A path that fails the check is neither run nor removed: it is not the launcher's.
    let ours = our_package(package);
    // The package installs where the registry says the launcher is: run only for that
    // very launcher. A copy elsewhere (a portable one, moved), or one with no install
    // recorded, is updated in its own folder.
    let here = target.is_some_and(registered_here);
    crate::log::line(&format!("updating registered_here={here}"));
    let installed = match target {
        _ if !ours => false,
        _ if here => start_package(package)
            .and_then(|mut child| child.wait().ok())
            .is_some_and(|status| status.success()),
        Some(exe) => update_in_place(package, exe, pid),
        None => false,
    };
    if ours {
        let _ = std::fs::remove_file(package);
    }
    if !installed {
        reopen(target);
    }
    let _ = done.set(Instant::now());
}

/// The card itself, until the updated launcher opens or [`MAX_WAIT`] after the install.
fn show(
    args: &Args,
    updating: &Updating,
    target_exe: Option<PathBuf>,
    done: Arc<OnceLock<Instant>>,
) {
    let lang = args
        .language
        .and_then(Lang::from_tag)
        .unwrap_or_else(shell::system_lang);
    let theme = Splash::resolve_theme(updating.dark);

    // SAFETY: standard Win32 initialization on this process's single UI thread.
    unsafe {
        compat::dpi_awareness();
        let _ = CoInitializeEx(None, COINIT_APARTMENTTHREADED);
        let Ok(mut renderer) = Renderer::new() else {
            return;
        };
        renderer.rtl = lang.rtl();
        renderer.own_font = lang.own_font();

        let Ok(instance) = GetModuleHandleW(None) else {
            return;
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

        let style = WS_OVERLAPPED | WS_CAPTION | WS_SYSMENU | WS_MINIMIZEBOX;
        let dpi = compat::system_dpi().max(96);
        let mut rc = RECT {
            left: 0,
            top: 0,
            right: scale(UPDATING_WIDTH, dpi),
            bottom: scale(UPDATING_HEIGHT, dpi),
        };
        compat::adjust_rect(&mut rc, style, WS_EX_APPWINDOW, dpi);
        let (w, h) = (rc.right - rc.left, rc.bottom - rc.top);
        let x = (GetSystemMetrics(SM_CXSCREEN) - w) / 2;
        let y = (GetSystemMetrics(SM_CYSCREEN) - h) / 2;

        let title = HSTRING::from(lang.words().working_update);
        let Ok(hwnd) = CreateWindowExW(
            WS_EX_APPWINDOW,
            CLASS,
            &title,
            style,
            x,
            y,
            w,
            h,
            None,
            None,
            Some(instance.into()),
            None,
        ) else {
            return;
        };

        let big = shell::app_icon(32);
        let small = shell::app_icon(16);
        if let Some(icon) = big {
            SendMessageW(
                hwnd,
                WM_SETICON,
                Some(WPARAM(ICON_BIG as usize)),
                Some(LPARAM(icon.0 as isize)),
            );
        }
        if let Some(icon) = small {
            SendMessageW(
                hwnd,
                WM_SETICON,
                Some(WPARAM(ICON_SMALL as usize)),
                Some(LPARAM(icon.0 as isize)),
            );
        }
        shell::title_bar(hwnd, theme.dark, theme.bg, theme.border);

        let taskbar = Taskbar::new();
        let now = Instant::now();
        let splash = Box::new(Splash {
            hwnd,
            renderer,
            taskbar,
            lang,
            theme_override: updating.dark,
            theme,
            version: updating.version.clone(),
            old_pid: updating.pid,
            old_exited: false,
            target_exe,
            done,
            started: now,
            last_check: now,
            icons: (big, small),
        });
        let raw = Box::into_raw(splash);
        SetWindowLongPtrW(hwnd, GWLP_USERDATA, raw as isize);

        let _ = ShowWindow(hwnd, SW_SHOW);
        (*raw).taskbar.show(hwnd, Some(None));
        let _ = SetTimer(Some(hwnd), TIMER, FRAME_MS, None);

        let mut msg = MSG::default();
        while GetMessageW(&mut msg, None, 0, 0).as_bool() {
            let _ = TranslateMessage(&msg);
            DispatchMessageW(&msg);
        }
    }
}
