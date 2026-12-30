//! Windows without WebView2: the launcher's window is a page, so a launcher that
//! finds none can show nothing. Tauri then says so in its own box, in one language, and the
//! launcher stays without a window. Instead the uninstaller beside it, which draws its own
//! window, puts WebView2 back and opens the launcher again (`crates/setup`, `--mend`).
//!
//! WebView2 comes with Windows 11 and with our installer; programs that "clean" Windows
//! take it away.

use std::path::Path;
use std::process::{Command, Stdio};
use std::time::Duration;

use crate::leave::UNINSTALLER;

/// Looks before one is believed gone: WebView2 updates itself, and none may be there for a
/// moment.
const LOOKS: u32 = 3;
const BETWEEN: Duration = Duration::from_millis(500);

/// Whether `look` finds nothing each time.
fn gone(mut look: impl FnMut() -> bool, between: Duration) -> bool {
    (0..LOOKS).all(|i| {
        if i > 0 {
            std::thread::sleep(between);
        }
        !look()
    })
}

/// The uninstaller in `dir`, told to put WebView2 back. `None` when it is not there.
fn mending(dir: &Path) -> Option<Command> {
    let exe = dir.join(UNINSTALLER);
    if !exe.is_file() {
        return None;
    }
    let mut command = Command::new(exe);
    command
        .args(["--uninstall", "--mend=webview"])
        .current_dir(dir)
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::null());
    Some(command)
}

/// Before the app starts: `true` when it cannot, and what the player sees is on its way.
/// A start with Windows ends without a word: the player's own start mends.
pub fn handed_over() -> bool {
    if !gone(|| tauri::webview_version().is_ok(), BETWEEN) {
        return false;
    }
    if crate::autostart::in_background(std::env::args()) {
        return true;
    }
    let started = std::env::current_exe()
        .ok()
        .and_then(|exe| mending(exe.parent()?))
        .is_some_and(|mut command| command.spawn().is_ok());
    if !started {
        let language = crate::system_locale::initial_language();
        let language = language.as_ref().map_or("en", |l| l.as_str());
        fatal_alert::show(
            "Fenek Launcher",
            crate::i18n::t(language, "journal.noWebview"),
        );
    }
    true
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn one_that_comes_back_in_a_moment_is_not_gone() {
        let mut looks = 0;
        let mut second = || {
            looks += 1;
            looks == 2
        };
        assert!(!gone(&mut second, Duration::ZERO));
        assert_eq!(looks, 2);
        assert!(gone(|| false, Duration::ZERO));
    }

    #[test]
    fn only_the_uninstaller_beside_the_launcher_is_started() {
        let dir = tempfile::tempdir().unwrap();
        assert!(mending(dir.path()).is_none());
        std::fs::write(dir.path().join(UNINSTALLER), "MZ").unwrap();
        let command = mending(dir.path()).unwrap();
        assert_eq!(command.get_program(), dir.path().join(UNINSTALLER));
        let args: Vec<_> = command.get_args().collect();
        assert_eq!(args, ["--uninstall", "--mend=webview"]);
    }
}
