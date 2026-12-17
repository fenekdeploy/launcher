//! WebKitGTK's settings that must be in the environment before the first window: the
//! DMA-BUF renderer draws an empty window, or ends the launcher with "Error 71
//! (Protocol error) dispatching to Wayland display", on Wayland with NVIDIA's own
//! driver. The core forbids unsafe code, so it cannot set a variable for itself: the
//! launcher starts itself again in place (`exec`, the same process) with the variable
//! set, once, before anything else runs.

/// WebKitGTK's switch for its DMA-BUF renderer.
pub const DMABUF_OFF: &str = "WEBKIT_DISABLE_DMABUF_RENDERER";

/// Whether this start needs the DMA-BUF renderer off: a Wayland session (GTK's default
/// backend there) with NVIDIA's own driver loaded, and the player has not chosen
/// either way.
pub fn needs_dmabuf_off(
    var: impl Fn(&str) -> Option<std::ffi::OsString>,
    nvidia_loaded: bool,
) -> bool {
    let wayland = var("WAYLAND_DISPLAY").is_some_and(|v| !v.is_empty())
        && var("GDK_BACKEND").is_none_or(|v| !v.to_string_lossy().starts_with("x11"));
    wayland && nvidia_loaded && var(DMABUF_OFF).is_none()
}

/// Starts the launcher again in place with the DMA-BUF renderer off when it needs it;
/// returns only when it does not, or when starting again failed (the launcher then
/// goes on as it is).
pub fn prepare() {
    #[cfg(target_os = "linux")]
    {
        use std::os::unix::process::CommandExt;
        let nvidia = std::path::Path::new("/sys/module/nvidia").is_dir();
        if !needs_dmabuf_off(|name| std::env::var_os(name), nvidia) {
            return;
        }
        let Ok(exe) = std::env::current_exe() else {
            return;
        };
        let mut args = std::env::args_os();
        let mut command = std::process::Command::new(exe);
        if let Some(first) = args.next() {
            command.arg0(first);
        }
        // Only returns on failure.
        let _ = command.args(args).env(DMABUF_OFF, "1").exec();
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::ffi::OsString;

    fn vars(list: &'static [(&'static str, &'static str)]) -> impl Fn(&str) -> Option<OsString> {
        move |name| {
            list.iter()
                .find(|(n, _)| *n == name)
                .map(|(_, v)| OsString::from(v))
        }
    }

    #[test]
    fn only_wayland_with_nvidia_and_no_choice_turns_it_off() {
        assert!(needs_dmabuf_off(
            vars(&[("WAYLAND_DISPLAY", "wayland-0")]),
            true
        ));
        assert!(!needs_dmabuf_off(
            vars(&[("WAYLAND_DISPLAY", "wayland-0")]),
            false
        ));
        assert!(!needs_dmabuf_off(vars(&[("DISPLAY", ":0")]), true));
        assert!(!needs_dmabuf_off(
            vars(&[("WAYLAND_DISPLAY", "wayland-0"), ("GDK_BACKEND", "x11")]),
            true
        ));
        // The player's own choice, either way, stays; so does our own second start.
        assert!(!needs_dmabuf_off(
            vars(&[("WAYLAND_DISPLAY", "wayland-0"), (DMABUF_OFF, "0")]),
            true
        ));
        assert!(!needs_dmabuf_off(
            vars(&[("WAYLAND_DISPLAY", "wayland-0"), (DMABUF_OFF, "1")]),
            true
        ));
    }
}
