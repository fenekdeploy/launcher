//! Whether a screen reader is on. The launcher skips Minecraft's first-start
//! accessibility screen only when the system says for sure that none is: any error,
//! missing program or unclear answer is `None`, and `None` means "show the screen".
//!
//! - Windows: `SystemParametersInfoW(SPI_GETSCREENREADER)`, which NVDA and JAWS set.
//!   Narrator does not: the launcher looks for its process as well
//!   (`launch/onboarding.rs`).
//! - macOS: `NSWorkspace.isVoiceOverEnabled`, a public call that needs no permission.
//! - Linux: GNOME's `screen-reader-enabled` (Orca) through `/usr/bin/gsettings`, with
//!   fixed arguments, no shell and a 2-second limit; only the exact `false` counts.
//!   Unknown in Flatpak, which does not show the session's setting.
//!
//! The launcher's core forbids unsafe code; this crate holds the one Windows call. The
//! answer is never logged or sent anywhere: it is about the player's health.

/// `Some(true)`: a screen reader is on; `Some(false)`: the system says for sure that
/// none is; `None`: unknown.
pub fn active() -> Option<bool> {
    imp::active()
}

#[cfg(windows)]
mod imp {
    use windows::Win32::UI::WindowsAndMessaging::{
        SPI_GETSCREENREADER, SYSTEM_PARAMETERS_INFO_UPDATE_FLAGS, SystemParametersInfoW,
    };
    use windows::core::BOOL;

    #[allow(unsafe_code)]
    pub fn active() -> Option<bool> {
        let mut on = BOOL(0);
        // SAFETY: SPI_GETSCREENREADER writes one BOOL to the pointer it is given; `on`
        // is a live, aligned BOOL on this stack frame for the whole call.
        let asked = unsafe {
            SystemParametersInfoW(
                SPI_GETSCREENREADER,
                0,
                Some((&raw mut on).cast()),
                SYSTEM_PARAMETERS_INFO_UPDATE_FLAGS(0),
            )
        };
        asked.ok().map(|()| on.as_bool())
    }
}

#[cfg(target_os = "macos")]
mod imp {
    pub fn active() -> Option<bool> {
        Some(objc2_app_kit::NSWorkspace::sharedWorkspace().isVoiceOverEnabled())
    }
}

#[cfg(all(unix, not(target_os = "macos"), not(target_os = "android")))]
mod imp {
    use std::io::Read;
    use std::process::{Command, Stdio};
    use std::time::{Duration, Instant};

    const GSETTINGS: &str = "/usr/bin/gsettings";
    const LIMIT: Duration = Duration::from_secs(2);

    pub fn active() -> Option<bool> {
        // Inside Flatpak the setting read is the sandbox's own, always its default.
        if std::env::var_os("FLATPAK_ID").is_some()
            || std::path::Path::new("/.flatpak-info").exists()
        {
            return None;
        }
        let mut child = Command::new(GSETTINGS)
            .args([
                "get",
                "org.gnome.desktop.a11y.applications",
                "screen-reader-enabled",
            ])
            .stdin(Stdio::null())
            .stdout(Stdio::piped())
            .stderr(Stdio::null())
            .spawn()
            .ok()?;
        let started = Instant::now();
        let status = loop {
            match child.try_wait() {
                Ok(Some(status)) => break status,
                Ok(None) if started.elapsed() < LIMIT => {
                    std::thread::sleep(Duration::from_millis(20));
                }
                _ => {
                    let _ = child.kill();
                    let _ = child.wait();
                    return None;
                }
            }
        };
        let mut out = String::new();
        child
            .stdout
            .take()?
            .take(64)
            .read_to_string(&mut out)
            .ok()?;
        super::answer(status.success(), &out)
    }
}

#[cfg(not(any(windows, unix)))]
mod imp {
    pub fn active() -> Option<bool> {
        None
    }
}

#[cfg(target_os = "android")]
mod imp {
    pub fn active() -> Option<bool> {
        None
    }
}

/// gsettings' answer: only exactly `true` or `false` is one.
#[cfg_attr(
    not(all(unix, not(target_os = "macos"), not(target_os = "android"))),
    allow(dead_code)
)]
fn answer(success: bool, out: &str) -> Option<bool> {
    match (success, out.trim_end_matches('\n')) {
        (true, "false") => Some(false),
        (true, "true") => Some(true),
        _ => None,
    }
}

#[cfg(test)]
mod tests {
    use super::answer;

    #[test]
    fn only_an_exact_answer_counts() {
        assert_eq!(answer(true, "false\n"), Some(false));
        assert_eq!(answer(true, "true\n"), Some(true));
        for junk in ["", "False", " false", "false\nfalse", "No such schema", "0"] {
            assert_eq!(answer(true, junk), None, "{junk}");
        }
        assert_eq!(answer(false, "false\n"), None);
    }
}
