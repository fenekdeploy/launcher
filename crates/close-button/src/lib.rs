//! Asks a process to close the way its window's close button does, on Windows.
//!
//! The close button sends a window `WM_SYSCOMMAND` with `SC_CLOSE`. Every game handles
//! that one: GLFW (1.13 on) lets it reach `DefWindowProc`, which turns it into
//! `WM_CLOSE`, and LWJGL 2 (up to 1.12.2) sets its close request on it. LWJGL 2 ignores
//! a bare `WM_CLOSE`, which is all that `taskkill` without `/F` sends, so a game before
//! 1.13 kept running when asked that way.
//!
//! [`press`] posts the message to the visible top-level windows of one process and
//! returns at once; it never waits for the window, so a hung game cannot hang the
//! caller. A process without a visible window gets nothing. The launcher's core forbids
//! unsafe code; this crate holds the Windows calls.

/// Posts the close button's message to every visible top-level window of process
/// `pid`. True when at least one window got it.
pub fn press(pid: u32) -> bool {
    imp::press(pid)
}

#[cfg(windows)]
mod imp {
    use windows::Win32::Foundation::{HWND, LPARAM, WPARAM};
    use windows::Win32::UI::WindowsAndMessaging::{
        EnumWindows, GetWindowThreadProcessId, IsWindowVisible, PostMessageW, SC_CLOSE,
        WM_SYSCOMMAND,
    };
    use windows::core::BOOL;

    /// What one enumeration looks for and found.
    struct Search {
        pid: u32,
        pressed: usize,
    }

    #[allow(unsafe_code)]
    unsafe extern "system" fn visit(window: HWND, data: LPARAM) -> BOOL {
        // SAFETY: `data` is the `Search` that `press` passes and keeps alive for the
        // whole enumeration, which runs on the calling thread.
        let search = unsafe { &mut *(data.0 as *mut Search) };
        let mut pid = 0u32;
        // SAFETY: plain queries about a window handle that EnumWindows gave; `pid` is a
        // live u32 on this stack frame.
        unsafe { GetWindowThreadProcessId(window, Some(&raw mut pid)) };
        // SAFETY: a plain query about the same handle.
        if pid == search.pid && unsafe { IsWindowVisible(window) }.as_bool() {
            // SAFETY: PostMessageW only queues the message and reads no memory of ours;
            // SC_CLOSE carries no pointer in its parameters.
            let posted = unsafe {
                PostMessageW(
                    Some(window),
                    WM_SYSCOMMAND,
                    WPARAM(SC_CLOSE as usize),
                    LPARAM(0),
                )
            };
            if posted.is_ok() {
                search.pressed += 1;
            }
        }
        // Goes on: a game may show more than one window (an early loading screen).
        BOOL(1)
    }

    #[allow(unsafe_code)]
    pub fn press(pid: u32) -> bool {
        if pid == 0 {
            return false;
        }
        let mut search = Search { pid, pressed: 0 };
        // SAFETY: `search` outlives the call; `visit` only reads and writes it.
        let _ = unsafe { EnumWindows(Some(visit), LPARAM((&raw mut search) as isize)) };
        search.pressed > 0
    }
}

/// Elsewhere the launcher asks with a signal (`lifecycle::close`).
#[cfg(not(windows))]
mod imp {
    pub fn press(_pid: u32) -> bool {
        false
    }
}

#[cfg(test)]
mod tests {
    /// A process without windows, and PID 0, get nothing.
    #[test]
    fn nothing_is_pressed_without_a_window() {
        assert!(!super::press(0));
        assert!(!super::press(std::process::id()));
    }
}
