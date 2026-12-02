//! «Start with the system»:
//! the launcher starts when the player signs in to the computer, into the tray
//! without its window (`--background`), so chats and worlds come from the start.
//!
//! - Windows: a value in the player's own `Run` key.
//! - macOS: a launch agent in `~/Library/LaunchAgents`.
//! - Linux: a desktop entry in the autostart folder (`$XDG_CONFIG_HOME/autostart`,
//!   else `~/.config/autostart`); an AppImage starts its own file.
//!
//! Nothing here needs more rights than the player's. Only entries marked as
//! ours are replaced or removed; a path a desktop entry or the registry would
//! read as anything but a path is never written.

use std::path::{Path, PathBuf};

/// The argument a start with the system gets: no window, only the tray.
pub const BACKGROUND: &str = "--background";
/// The Windows `Run` value's name.
#[cfg(windows)]
const RUN_VALUE: &str = "FenekLauncher";
/// The launch agent's and desktop entry's file names.
#[cfg_attr(not(target_os = "macos"), allow(dead_code))]
const AGENT: &str = "to.fenek.launcher.autostart.plist";
#[cfg_attr(any(windows, target_os = "macos"), allow(dead_code))]
const ENTRY: &str = "launcher-autostart.desktop";
/// The line that marks a desktop entry as ours.
const MARK: &str = "X-Launcher-Autostart=true";
/// The plist key that marks a launch agent as ours.
const AGENT_LABEL: &str = "to.fenek.launcher.autostart";
/// Entries longer than this are not read back.
#[cfg_attr(windows, allow(dead_code))]
const MAX_ENTRY: u64 = 64 * 1024;

/// Whether this start came from the system's sign-in.
pub fn in_background(args: impl IntoIterator<Item = String>) -> bool {
    args.into_iter().skip(1).any(|arg| arg == BACKGROUND)
}

/// The program the system starts: the AppImage the player sees, else this
/// executable.
pub(crate) fn program() -> Option<PathBuf> {
    if cfg!(target_os = "linux")
        && let Some(image) = std::env::var_os("APPIMAGE").map(PathBuf::from)
        && image.is_absolute()
    {
        return Some(image);
    }
    std::env::current_exe().ok()
}

/// Turns the start with the system on or off. On again rewrites the entry, so
/// a launcher moved since points at its new place.
pub fn set(on: bool) -> std::io::Result<()> {
    let program = program().ok_or_else(|| std::io::Error::other("no program path"))?;
    set_for(on, &program)
}

/// Takes our start with the system away when the launcher leaves this computer;
/// whether there was one of ours. A start of that name that is not ours stays.
pub fn remove_for(program: &Path) -> bool {
    let was = present();
    set_for(false, program).is_ok() && was && !present()
}

/// Whether our start with the system is there.
#[cfg(windows)]
fn present() -> bool {
    windows_registry::CURRENT_USER
        .open(r"Software\Microsoft\Windows\CurrentVersion\Run")
        .and_then(|key| key.get_string(RUN_VALUE))
        .is_ok_and(|value| value.ends_with(BACKGROUND))
}

#[cfg(target_os = "macos")]
fn present() -> bool {
    home()
        .map(|home| home.join("Library/LaunchAgents").join(AGENT))
        .and_then(|path| read_small(&path))
        .is_some_and(|text| text.contains(AGENT_LABEL))
}

#[cfg(all(unix, not(target_os = "macos")))]
fn present() -> bool {
    std::env::var_os("XDG_CONFIG_HOME")
        .map(PathBuf::from)
        .filter(|p| p.is_absolute())
        .or_else(|| home().map(|home| home.join(".config")))
        .map(|config| config.join("autostart").join(ENTRY))
        .and_then(|path| read_small(&path))
        .is_some_and(|text| text.contains(MARK))
}

#[cfg(windows)]
fn set_for(on: bool, program: &Path) -> std::io::Result<()> {
    const RUN: &str = r"Software\Microsoft\Windows\CurrentVersion\Run";
    let key = windows_registry::CURRENT_USER
        .create(RUN)
        .map_err(std::io::Error::other)?;
    if on {
        let command = run_command(program).ok_or_else(|| std::io::Error::other("not plain"))?;
        key.set_string(RUN_VALUE, &command)
            .map_err(std::io::Error::other)
    } else {
        // Only ours: a value of that name that does not start this launcher stays.
        match key.get_string(RUN_VALUE) {
            Ok(value) if value.ends_with(BACKGROUND) => {
                key.remove_value(RUN_VALUE).map_err(std::io::Error::other)
            }
            _ => Ok(()),
        }
    }
}

#[cfg(target_os = "macos")]
fn set_for(on: bool, program: &Path) -> std::io::Result<()> {
    let home = home().ok_or_else(|| std::io::Error::other("no home"))?;
    let path = home.join("Library/LaunchAgents").join(AGENT);
    if on {
        let agent = launch_agent(program).ok_or_else(|| std::io::Error::other("not plain"))?;
        write_entry(&path, &agent, AGENT_LABEL)
    } else {
        remove_ours(&path, AGENT_LABEL)
    }
}

#[cfg(all(unix, not(target_os = "macos")))]
fn set_for(on: bool, program: &Path) -> std::io::Result<()> {
    let config = std::env::var_os("XDG_CONFIG_HOME")
        .map(PathBuf::from)
        .filter(|p| p.is_absolute())
        .or_else(|| home().map(|home| home.join(".config")))
        .ok_or_else(|| std::io::Error::other("no config folder"))?;
    let path = config.join("autostart").join(ENTRY);
    if on {
        let entry = desktop_entry(program).ok_or_else(|| std::io::Error::other("not plain"))?;
        write_entry(&path, &entry, MARK)
    } else {
        remove_ours(&path, MARK)
    }
}

#[cfg(unix)]
fn home() -> Option<PathBuf> {
    std::env::var_os("HOME")
        .map(PathBuf::from)
        .filter(|p| p.is_absolute())
}

/// Writes an entry whole, unless a file of that name that is not ours is there.
#[cfg(unix)]
fn write_entry(path: &Path, text: &str, mark: &str) -> std::io::Result<()> {
    if let Some(old) = read_small(path)
        && !old.contains(mark)
    {
        return Err(std::io::Error::other("not ours"));
    }
    if let Some(parent) = path.parent() {
        std::fs::create_dir_all(parent)?;
    }
    let temporary = path.with_extension("tmp");
    std::fs::write(&temporary, text)?;
    std::fs::rename(&temporary, path)
}

#[cfg(unix)]
fn remove_ours(path: &Path, mark: &str) -> std::io::Result<()> {
    match read_small(path) {
        Some(old) if old.contains(mark) => std::fs::remove_file(path),
        _ => Ok(()),
    }
}

#[cfg(unix)]
fn read_small(path: &Path) -> Option<String> {
    use std::io::Read as _;
    let file = std::fs::File::open(path).ok()?;
    if !file.metadata().ok()?.is_file() {
        return Some(String::new());
    }
    let mut text = String::new();
    file.take(MAX_ENTRY).read_to_string(&mut text).ok()?;
    Some(text)
}

/// A path written as it is: absolute, UTF-8, bounded, and nothing a desktop
/// entry, a plist or the registry would read as quoting, an escape or a new
/// line.
#[cfg_attr(windows, allow(dead_code))]
fn plain(path: &Path) -> Option<&str> {
    let text = path.to_str()?;
    let fine = path.is_absolute()
        && text.len() <= 1024
        && !text.chars().any(|c| {
            c.is_control() || matches!(c, '"' | '\'' | '`' | '$' | '\\' | '%' | '<' | '>' | '&')
        });
    fine.then_some(text)
}

/// On Windows a path has backslashes: only quotes and control characters are refused.
fn windows_plain(text: &str) -> bool {
    Path::new(text).is_absolute()
        && text.len() <= 1024
        && !text.chars().any(|c| c.is_control() || c == '"' || c == '%')
}

/// The Windows `Run` value: the program in quotes, then the argument.
#[cfg_attr(not(windows), allow(dead_code))]
fn run_command(program: &Path) -> Option<String> {
    let text = program.to_str()?;
    windows_plain(text).then(|| format!("\"{text}\" {BACKGROUND}"))
}

#[cfg_attr(not(target_os = "macos"), allow(dead_code))]
fn launch_agent(program: &Path) -> Option<String> {
    let program = plain(program)?;
    Some(format!(
        r#"<?xml version="1.0" encoding="UTF-8"?>
<!DOCTYPE plist PUBLIC "-//Apple//DTD PLIST 1.0//EN" "http://www.apple.com/DTDs/PropertyList-1.0.dtd">
<plist version="1.0">
<dict>
  <key>Label</key>
  <string>{AGENT_LABEL}</string>
  <key>ProgramArguments</key>
  <array>
    <string>{program}</string>
    <string>{BACKGROUND}</string>
  </array>
  <key>RunAtLoad</key>
  <true/>
  <key>ProcessType</key>
  <string>Interactive</string>
</dict>
</plist>
"#
    ))
}

#[cfg_attr(any(windows, target_os = "macos"), allow(dead_code))]
fn desktop_entry(program: &Path) -> Option<String> {
    desktop_entry_for(program, crate::app_menu::flatpak_id().as_deref())
}

#[cfg_attr(any(windows, target_os = "macos"), allow(dead_code))]
fn desktop_entry_for(program: &Path, flatpak: Option<&str>) -> Option<String> {
    if let Some(id) = flatpak.and_then(crate::app_menu::valid_flatpak_id) {
        return Some(format!(
            "[Desktop Entry]\nType=Application\nName=Fenek Launcher\nExec=/usr/bin/flatpak run {id} {BACKGROUND}\nTryExec=/usr/bin/flatpak\nTerminal=false\nNoDisplay=true\nX-GNOME-Autostart-enabled=true\n{MARK}\n"
        ));
    }
    let program = plain(program)?;
    Some(format!(
        "[Desktop Entry]\nType=Application\nName=Fenek Launcher\nExec={program} {BACKGROUND}\nTryExec={program}\nTerminal=false\nNoDisplay=true\nX-GNOME-Autostart-enabled=true\n{MARK}\n"
    ))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_the_systems_start_runs_in_the_background() {
        let args = |list: &[&str]| list.iter().map(|s| (*s).to_owned()).collect::<Vec<_>>();
        assert!(in_background(args(&["launcher", "--background"])));
        assert!(!in_background(args(&["launcher"])));
        // The program's own name is not an argument.
        assert!(!in_background(args(&["--background"])));
        assert!(!in_background(args(&["launcher", "--background=1"])));
    }

    #[cfg(unix)]
    #[test]
    fn entries_start_the_program_in_the_background() {
        let entry = desktop_entry(Path::new("/home/a/Apps/Launcher.AppImage")).unwrap();
        assert!(entry.contains("Exec=/home/a/Apps/Launcher.AppImage --background\n"));
        assert!(entry.contains(MARK));
        let agent = launch_agent(Path::new(
            "/Applications/Launcher.app/Contents/MacOS/launcher",
        ))
        .unwrap();
        assert!(
            agent.contains("<string>/Applications/Launcher.app/Contents/MacOS/launcher</string>")
        );
        assert!(agent.contains("<string>--background</string>"));
        assert!(agent.contains(AGENT_LABEL));
    }

    #[cfg(unix)]
    #[test]
    fn a_path_that_could_say_more_is_never_written() {
        for junk in [
            "relative/launcher",
            "/home/a/$HOME/launcher",
            "/home/a/x\"y",
            "/home/a/x\nExec=evil",
            "/home/a/%u",
            "/home/a/</string><string>evil",
            "/home/a/a&b",
            "/home/a/back\\slash",
        ] {
            assert!(desktop_entry(Path::new(junk)).is_none(), "{junk}");
            assert!(launch_agent(Path::new(junk)).is_none(), "{junk}");
        }
        let long = format!("/{}", "a".repeat(1100));
        assert!(desktop_entry(Path::new(&long)).is_none());
    }

    #[cfg(unix)]
    #[test]
    fn only_our_entry_is_replaced_or_removed() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("autostart").join(ENTRY);
        write_entry(&path, &format!("ours\n{MARK}\n"), MARK).unwrap();
        write_entry(&path, &format!("again\n{MARK}\n"), MARK).unwrap();
        assert!(std::fs::read_to_string(&path).unwrap().starts_with("again"));
        remove_ours(&path, MARK).unwrap();
        assert!(!path.exists());
        std::fs::write(&path, "someone else's\n").unwrap();
        assert!(write_entry(&path, &format!("ours\n{MARK}\n"), MARK).is_err());
        remove_ours(&path, MARK).unwrap();
        assert_eq!(std::fs::read_to_string(&path).unwrap(), "someone else's\n");
        // Nothing there is fine both ways.
        remove_ours(&dir.path().join("none"), MARK).unwrap();
    }

    #[test]
    fn the_windows_value_quotes_the_program() {
        if cfg!(windows) {
            assert_eq!(
                run_command(Path::new(r"C:\Program Files\Launcher\launcher.exe")).as_deref(),
                Some(r#""C:\Program Files\Launcher\launcher.exe" --background"#)
            );
            assert!(run_command(Path::new(r#"C:\a"b\launcher.exe"#)).is_none());
            assert!(run_command(Path::new(r"C:\%TEMP%\launcher.exe")).is_none());
        }
        assert!(run_command(Path::new("relative.exe")).is_none());
    }

    #[cfg(unix)]
    #[test]
    fn flatpak_autostart_uses_flatpak_run() {
        let entry = desktop_entry_for(
            Path::new("/app/bin/fenek-launcher"),
            Some("to.fenek.launcher"),
        )
        .unwrap();
        assert!(entry.contains("Exec=/usr/bin/flatpak run to.fenek.launcher --background\n"));
        assert!(entry.contains("TryExec=/usr/bin/flatpak\n"));
    }
}
