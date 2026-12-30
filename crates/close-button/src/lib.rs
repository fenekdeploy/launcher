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

/// Whether process `root_pid` or any of its descendants currently shows a real
/// visible top-level window (unowned, non-tool, non-minimized, at least 100×100
/// client pixels). Works across Windows sandbox user boundaries because
/// `CreateToolhelp32Snapshot` and `EnumWindows` do not need cross-user process handles.
/// Returns `false` on non-Windows platforms.
pub fn has_visible_window_in_tree(root_pid: u32) -> bool {
    imp::has_visible_window_in_tree(root_pid)
}

/// Whether Windows is ending this session (shutdown, restart, sign-out): a program started
/// now is ended with it, at any moment. `false` on other systems.
pub fn session_ending() -> bool {
    imp::session_ending()
}

#[cfg(windows)]
mod imp {
    use windows::Win32::Foundation::{CloseHandle, HANDLE, HWND, LPARAM, RECT, WPARAM};
    use windows::Win32::System::Diagnostics::ToolHelp::{
        CreateToolhelp32Snapshot, PROCESSENTRY32W, Process32FirstW, Process32NextW,
        TH32CS_SNAPPROCESS,
    };
    use windows::Win32::UI::WindowsAndMessaging::{
        EnumWindows, GW_OWNER, GWL_EXSTYLE, GetClientRect, GetSystemMetrics, GetWindow,
        GetWindowLongW, GetWindowThreadProcessId, IsWindowVisible, PostMessageW, SC_CLOSE,
        SM_SHUTTINGDOWN, WM_SYSCOMMAND, WS_EX_TOOLWINDOW,
    };
    use windows::core::BOOL;

    /// Smallest client width and height counted as a real game window (filters out
    /// hidden 0×0 / 1×1 GLFW, OpenGL, AWT, IME helper windows and minimized windows).
    const MIN_CLIENT_PX: i32 = 100;
    /// Cap on how many processes we walk in one subtree.
    const MAX_TREE_PIDS: usize = 256;

    /// Owned kernel handle, closed on drop.
    struct Snapshot(HANDLE);

    impl Drop for Snapshot {
        #[allow(unsafe_code)]
        fn drop(&mut self) {
            // SAFETY: `Snapshot` owns the handle returned by `CreateToolhelp32Snapshot`
            // and closes it exactly once on drop.
            let _ = unsafe { CloseHandle(self.0) };
        }
    }

    /// What one close-button enumeration looks for and found.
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

    /// Collects `root_pid` and its live descendants via `TH32CS_SNAPPROCESS`.
    #[allow(unsafe_code)]
    fn subtree_pids(root_pid: u32) -> Vec<u32> {
        let mut pids = vec![root_pid];
        // SAFETY: process snapshot takes no pointer and returns a valid handle or error.
        let Ok(handle) = (unsafe { CreateToolhelp32Snapshot(TH32CS_SNAPPROCESS, 0) }) else {
            return pids;
        };
        let snapshot = Snapshot(handle);
        let Ok(dw_size) = u32::try_from(std::mem::size_of::<PROCESSENTRY32W>()) else {
            return pids;
        };
        let mut entry = PROCESSENTRY32W {
            dwSize: dw_size,
            ..PROCESSENTRY32W::default()
        };
        let mut edges: Vec<(u32, u32)> = Vec::new();
        // SAFETY: `entry` has its `dwSize` set and stays alive for the call.
        let mut next = unsafe { Process32FirstW(snapshot.0, &raw mut entry) };
        while next.is_ok() {
            if entry.th32ProcessID != 0 {
                edges.push((entry.th32ParentProcessID, entry.th32ProcessID));
            }
            // SAFETY: same as `Process32FirstW`.
            next = unsafe { Process32NextW(snapshot.0, &raw mut entry) };
        }
        let mut index = 0;
        while index < pids.len() && pids.len() < MAX_TREE_PIDS {
            let parent = pids[index];
            for &(ppid, pid) in &edges {
                if ppid == parent && !pids.contains(&pid) {
                    pids.push(pid);
                    if pids.len() >= MAX_TREE_PIDS {
                        break;
                    }
                }
            }
            index += 1;
        }
        pids
    }

    struct VisibleSearch<'a> {
        pids: &'a [u32],
        found: bool,
    }

    #[allow(unsafe_code)]
    unsafe extern "system" fn visit_visible(window: HWND, data: LPARAM) -> BOOL {
        // SAFETY: `data` points to `VisibleSearch` on `has_visible_window_in_tree`'s stack
        // for the synchronous duration of `EnumWindows`.
        let search = unsafe { &mut *(data.0 as *mut VisibleSearch<'_>) };
        let mut pid = 0u32;
        // SAFETY: plain query on a live HWND from `EnumWindows` with a live stack `pid`.
        unsafe { GetWindowThreadProcessId(window, Some(&raw mut pid)) };
        if !search.pids.contains(&pid) {
            return BOOL(1);
        }
        // SAFETY: plain read-only window queries on the enumerated HWND.
        if !unsafe { IsWindowVisible(window) }.as_bool() {
            return BOOL(1);
        }
        // SAFETY: `GetWindow(GW_OWNER)` returns `Ok(owner)` if owned, `Err` if unowned.
        if unsafe { GetWindow(window, GW_OWNER) }.is_ok() {
            return BOOL(1);
        }
        // SAFETY: plain read-only extended style query on the enumerated HWND.
        let ex_style = unsafe { GetWindowLongW(window, GWL_EXSTYLE) } as u32;
        if (ex_style & WS_EX_TOOLWINDOW.0) != 0 {
            return BOOL(1);
        }
        let mut rect = RECT::default();
        // SAFETY: `rect` is a valid stack `RECT` written by `GetClientRect`.
        if unsafe { GetClientRect(window, &raw mut rect) }.is_ok()
            && rect.right - rect.left >= MIN_CLIENT_PX
            && rect.bottom - rect.top >= MIN_CLIENT_PX
        {
            search.found = true;
            return BOOL(0);
        }
        BOOL(1)
    }

    #[allow(unsafe_code)]
    pub fn has_visible_window_in_tree(root_pid: u32) -> bool {
        if root_pid == 0 {
            return false;
        }
        let pids = subtree_pids(root_pid);
        let mut search = VisibleSearch {
            pids: &pids,
            found: false,
        };
        // SAFETY: `search` and `pids` outlive the synchronous `EnumWindows` call.
        let _ = unsafe { EnumWindows(Some(visit_visible), LPARAM((&raw mut search) as isize)) };
        search.found
    }

    #[allow(unsafe_code)]
    pub fn session_ending() -> bool {
        // SAFETY: a plain query without pointers.
        unsafe { GetSystemMetrics(SM_SHUTTINGDOWN) != 0 }
    }
}

/// Elsewhere the launcher asks with a signal (`lifecycle::close`).
#[cfg(not(windows))]
mod imp {
    pub fn press(_pid: u32) -> bool {
        false
    }

    pub fn has_visible_window_in_tree(_root_pid: u32) -> bool {
        false
    }

    pub fn session_ending() -> bool {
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

    /// The tests run in a session that stays.
    #[test]
    fn the_session_is_not_ending() {
        assert!(!super::session_ending());
    }

    /// A test runner process without a GUI window, and PID 0, report no visible window.
    #[test]
    fn process_without_gui_window_reports_false() {
        assert!(!super::has_visible_window_in_tree(0));
        assert!(!super::has_visible_window_in_tree(std::process::id()));
    }
}
