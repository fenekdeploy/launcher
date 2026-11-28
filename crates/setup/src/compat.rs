//! Windows functions newer than Windows 8.1, looked up while the installer runs
//!
//!
//! A function the program imports must exist when Windows loads it: one from
//! Windows 10 alone and Windows 8.1 refuses to start the installer with a system
//! error about an entry point, before it can say that it needs Windows 10. So these
//! are found by name here, each with what Windows 8.1 has instead, and the
//! `win10_functions_only_here` test (`imports.rs`) keeps them out of every other file.
#![allow(unsafe_code)]

use std::sync::OnceLock;

use windows::Win32::Foundation::{HANDLE, HWND, RECT};
use windows::Win32::Graphics::Gdi::{
    GetDC, GetDeviceCaps, LOGPIXELSX, MONITOR_DEFAULTTONEAREST, MonitorFromWindow, ReleaseDC,
};
use windows::Win32::System::LibraryLoader::{
    GetModuleHandleW, GetProcAddress, LOAD_LIBRARY_SEARCH_SYSTEM32, LoadLibraryExW,
};
use windows::Win32::UI::WindowsAndMessaging::{AdjustWindowRectEx, WINDOW_EX_STYLE, WINDOW_STYLE};
use windows::core::{BOOL, HRESULT, PCSTR, PCWSTR, s, w};

/// A function's address, looked up once.
struct Lookup {
    dll: PCWSTR,
    name: PCSTR,
    /// Loaded from System32 if it is not loaded yet (shcore.dll); user32 and kernel32
    /// always are.
    load: bool,
    found: OnceLock<Option<usize>>,
}

// SAFETY: the two pointers point to static strings made by `w!` and `s!`.
unsafe impl Sync for Lookup {}

impl Lookup {
    const fn new(dll: PCWSTR, name: PCSTR, load: bool) -> Self {
        Self {
            dll,
            name,
            load,
            found: OnceLock::new(),
        }
    }

    fn address(&self) -> Option<usize> {
        *self.found.get_or_init(|| {
            // SAFETY: static names; a module handle from Windows, never freed (the
            // installer keeps the DLL for its whole run).
            unsafe {
                let module = match GetModuleHandleW(self.dll) {
                    Ok(m) => m,
                    Err(_) if self.load => {
                        LoadLibraryExW(self.dll, None, LOAD_LIBRARY_SEARCH_SYSTEM32).ok()?
                    }
                    Err(_) => return None,
                };
                GetProcAddress(module, self.name).map(|f| f as usize)
            }
        })
    }
}

static SET_CONTEXT: Lookup =
    Lookup::new(w!("user32.dll"), s!("SetProcessDpiAwarenessContext"), false);
static SET_AWARENESS: Lookup = Lookup::new(w!("shcore.dll"), s!("SetProcessDpiAwareness"), true);
static SET_AWARE: Lookup = Lookup::new(w!("user32.dll"), s!("SetProcessDPIAware"), false);
static FOR_WINDOW: Lookup = Lookup::new(w!("user32.dll"), s!("GetDpiForWindow"), false);
static FOR_MONITOR: Lookup = Lookup::new(w!("shcore.dll"), s!("GetDpiForMonitor"), true);
static FOR_SYSTEM: Lookup = Lookup::new(w!("user32.dll"), s!("GetDpiForSystem"), false);
static ADJUST: Lookup = Lookup::new(w!("user32.dll"), s!("AdjustWindowRectExForDpi"), false);
static WOW64_2: Lookup = Lookup::new(w!("kernel32.dll"), s!("IsWow64Process2"), false);

/// Sharp on every monitor: per-monitor v2 on Windows 10 1703 and later, per-monitor
/// on Windows 8.1, the system's scale before.
pub fn dpi_awareness() {
    // SAFETY: each address is the named function, called with its documented
    // signature.
    unsafe {
        if let Some(f) = SET_CONTEXT.address() {
            let f: unsafe extern "system" fn(isize) -> BOOL = std::mem::transmute(f);
            // DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2
            if f(-4).as_bool() {
                return;
            }
        }
        if let Some(f) = SET_AWARENESS.address() {
            let f: unsafe extern "system" fn(i32) -> HRESULT = std::mem::transmute(f);
            // PROCESS_PER_MONITOR_DPI_AWARE
            if f(2).is_ok() {
                return;
            }
        }
        if let Some(f) = SET_AWARE.address() {
            let f: unsafe extern "system" fn() -> BOOL = std::mem::transmute(f);
            let _ = f();
        }
    }
}

/// The scale of the screen as a whole, in dots per inch.
pub fn system_dpi() -> u32 {
    // SAFETY: the named function with its signature; a screen DC released at once.
    let dpi = unsafe {
        match FOR_SYSTEM.address() {
            Some(f) => {
                let f: unsafe extern "system" fn() -> u32 = std::mem::transmute(f);
                f()
            }
            None => {
                let dc = GetDC(None);
                let dpi = GetDeviceCaps(Some(dc), LOGPIXELSX);
                ReleaseDC(None, dc);
                u32::try_from(dpi).unwrap_or(0)
            }
        }
    };
    if dpi == 0 { 96 } else { dpi }
}

/// The scale of the monitor a window is on, in dots per inch.
pub fn window_dpi(hwnd: HWND) -> u32 {
    // SAFETY: the named functions with their signatures, for our own window.
    let dpi = unsafe {
        if let Some(f) = FOR_WINDOW.address() {
            let f: unsafe extern "system" fn(HWND) -> u32 = std::mem::transmute(f);
            f(hwnd)
        } else if let Some(f) = FOR_MONITOR.address() {
            let f: unsafe extern "system" fn(isize, i32, *mut u32, *mut u32) -> HRESULT =
                std::mem::transmute(f);
            let monitor = MonitorFromWindow(hwnd, MONITOR_DEFAULTTONEAREST);
            let (mut x, mut y) = (0u32, 0u32);
            // MDT_EFFECTIVE_DPI
            if f(monitor.0 as isize, 0, &mut x, &mut y).is_ok() {
                x
            } else {
                0
            }
        } else {
            0
        }
    };
    if dpi == 0 { system_dpi() } else { dpi }
}

/// The window's outer size for a client size, at a scale.
pub fn adjust_rect(rc: &mut RECT, style: WINDOW_STYLE, ex: WINDOW_EX_STYLE, dpi: u32) {
    // SAFETY: the named function with its signature; `rc` outlives the call.
    unsafe {
        if let Some(f) = ADJUST.address() {
            let f: unsafe extern "system" fn(*mut RECT, u32, BOOL, u32, u32) -> BOOL =
                std::mem::transmute(f);
            if f(rc, style.0, BOOL(0), ex.0, dpi).as_bool() {
                return;
            }
        }
        let _ = AdjustWindowRectEx(rc, style, false, ex);
    }
}

/// The machine Windows itself runs on (`IMAGE_FILE_MACHINE_*`), when Windows can
/// say: Windows 10 1709 and later, so every Windows on arm64.
pub fn native_machine(process: HANDLE) -> Option<u16> {
    let f = WOW64_2.address()?;
    // SAFETY: the named function with its signature; two out values.
    unsafe {
        let f: unsafe extern "system" fn(HANDLE, *mut u16, *mut u16) -> BOOL =
            std::mem::transmute(f);
        let (mut ours, mut native) = (0u16, 0u16);
        f(process, &mut ours, &mut native)
            .as_bool()
            .then_some(native)
    }
}
