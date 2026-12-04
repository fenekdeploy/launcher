//! Asking a game to close as its window's close button would.
//!
//! The game then leaves its world and saves it, in every version: on Windows its
//! windows get the close button's own message (`close-button`); Linux and
//! macOS get SIGTERM, which games from 1.3 on catch with a shutdown thread that stops
//! the built-in server with a save (`launch::stop::saves_on_signal`). Only the
//! supervisor thread calls this, with the PID of the child it holds and has not reaped,
//! so the PID is that child's and nobody else's.

/// Sends the request; true when it reached the process.
pub fn ask(pid: u32) -> bool {
    imp::ask(pid)
}

/// Whether process `root_pid` or any of its descendants shows a visible top-level
/// window on Windows; `false` elsewhere.
pub fn has_visible_window_in_tree(root_pid: u32) -> bool {
    imp::has_visible_window_in_tree(root_pid)
}

#[cfg(all(unix, not(target_os = "android")))]
mod imp {
    pub fn ask(pid: u32) -> bool {
        let Some(pid) = i32::try_from(pid)
            .ok()
            .and_then(rustix::process::Pid::from_raw)
        else {
            return false;
        };
        rustix::process::kill_process(pid, rustix::process::Signal::TERM).is_ok()
    }

    pub fn has_visible_window_in_tree(_root_pid: u32) -> bool {
        false
    }
}

#[cfg(windows)]
mod imp {
    /// The close button's own message to the process's windows (`close-button`):
    /// games before 1.13 (LWJGL 2) ignore the bare close message that `taskkill`
    /// sends. It fails for a process without a window, which has nothing to save yet.
    pub fn ask(pid: u32) -> bool {
        close_button::press(pid)
    }

    pub fn has_visible_window_in_tree(root_pid: u32) -> bool {
        close_button::has_visible_window_in_tree(root_pid)
    }
}

/// A phone's game runs in the app's own process: it is not asked here.
#[cfg(not(any(windows, all(unix, not(target_os = "android")))))]
mod imp {
    pub fn ask(_pid: u32) -> bool {
        false
    }

    pub fn has_visible_window_in_tree(_root_pid: u32) -> bool {
        false
    }
}

#[cfg(all(test, unix, not(target_os = "android")))]
mod tests {
    use std::process::Command;

    /// A child that catches SIGTERM ends with its own code: the request reached it.
    #[test]
    fn the_request_reaches_the_child_that_catches_it() {
        let mut child = Command::new("sh")
            .args(["-c", "trap 'exit 7' TERM; while :; do sleep 0.05; done"])
            .spawn()
            .unwrap();
        // The trap is set before the loop starts.
        std::thread::sleep(std::time::Duration::from_millis(300));
        assert!(super::ask(child.id()));
        let status = child.wait().unwrap();
        assert_eq!(status.code(), Some(7));
    }
}
