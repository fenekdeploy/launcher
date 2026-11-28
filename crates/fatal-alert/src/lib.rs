//! The system's own message box for the moment the launcher stops on an internal
//! error: with `panic = "abort"` the process ends right after, and without a
//! word the player sees the launcher just vanish.
//!
//! - Windows: `MessageBoxW` with an error icon, on top of other windows.
//! - macOS: `/usr/bin/osascript` showing an alert; the texts go as its arguments,
//!   never into the script.
//! - Linux: `/usr/bin/zenity`, else `/usr/bin/kdialog`, when either is installed.
//!
//! It blocks until the player closes it, and it never fails: without a way to show
//! it, nothing is shown. Programs run with fixed arguments and no shell. The
//! launcher's core forbids unsafe code; this crate holds the one Windows call.

/// The longest text shown; a panic's message can be long.
const MAX_CHARS: usize = 1200;

/// Shows `title` and `text` and waits until the player closes the box.
pub fn show(title: &str, text: &str) {
    let title = clean(title, 80);
    let text = clean(text, MAX_CHARS);
    imp::show(&title, &text);
}

/// Without control characters other than line breaks, and bounded.
fn clean(text: &str, max: usize) -> String {
    text.chars()
        .map(|c| if c.is_control() && c != '\n' { ' ' } else { c })
        .take(max)
        .collect()
}

#[cfg(windows)]
mod imp {
    use windows::Win32::UI::WindowsAndMessaging::{
        MB_ICONERROR, MB_OK, MB_SETFOREGROUND, MB_TOPMOST, MessageBoxW,
    };
    use windows::core::PCWSTR;

    fn wide(text: &str) -> Vec<u16> {
        text.encode_utf16().chain(std::iter::once(0)).collect()
    }

    #[allow(unsafe_code)]
    pub fn show(title: &str, text: &str) {
        let title = wide(title);
        let text = wide(text);
        // SAFETY: both buffers end with a zero and live until the call returns; no
        // owner window is passed, so the box belongs to no window that may be gone.
        unsafe {
            MessageBoxW(
                None,
                PCWSTR(text.as_ptr()),
                PCWSTR(title.as_ptr()),
                MB_OK | MB_ICONERROR | MB_TOPMOST | MB_SETFOREGROUND,
            );
        }
    }
}

#[cfg(target_os = "macos")]
mod imp {
    use std::process::{Command, Stdio};

    /// The texts are read from the arguments, so nothing in them is AppleScript. No
    /// buttons named: the system's own OK, in the language of the Mac.
    const SCRIPT: &str = "on run argv\n\
        display alert (item 1 of argv) message (item 2 of argv) as critical\n\
        end run";

    pub fn show(title: &str, text: &str) {
        let _ = Command::new("/usr/bin/osascript")
            .args(["-e", SCRIPT, "--", title, text])
            .stdin(Stdio::null())
            .stdout(Stdio::null())
            .stderr(Stdio::null())
            .status();
    }
}

#[cfg(all(unix, not(target_os = "macos"), not(target_os = "android")))]
mod imp {
    use std::path::Path;
    use std::process::{Command, Stdio};

    pub fn show(title: &str, text: &str) {
        let shown = |program: &str, args: &[&str]| {
            Path::new(program).is_file()
                && Command::new(program)
                    .args(args)
                    .stdin(Stdio::null())
                    .stdout(Stdio::null())
                    .stderr(Stdio::null())
                    .status()
                    .is_ok()
        };
        // Zenity reads Pango markup unless told not to.
        if shown(
            "/usr/bin/zenity",
            &["--error", "--no-markup", "--title", title, "--text", text],
        ) {
            return;
        }
        let _ = shown("/usr/bin/kdialog", &["--title", title, "--error", text]);
    }
}

/// Android shows its own notice when an app stops.
#[cfg(any(target_os = "android", not(any(unix, windows))))]
mod imp {
    pub fn show(_title: &str, _text: &str) {}
}

#[cfg(test)]
mod tests {
    use super::clean;

    #[test]
    fn texts_lose_control_characters_and_stay_bounded() {
        assert_eq!(clean("a\u{1b}[31mb\nc\r", 100), "a [31mb\nc ");
        assert_eq!(clean(&"x".repeat(5000), 1200).chars().count(), 1200);
    }
}
