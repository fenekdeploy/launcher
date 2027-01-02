//! The installer's command line.
//!
//! Without arguments the installer opens its window. For administrators and tests:
//!
//! - `--silent`: no window; installs and exits with a code (see `main`).
//! - `--dir=<folder>`: where the program goes.
//! - `--data-dir=<folder>`: where games, mods and worlds go (first install only).
//! - `--portable`: games, mods and worlds go beside the program, in its
//!   `launcher-data` folder, and the whole folder can move to another computer
//! (`portable.txt`). Not with `--data-dir`.
//! - `--autostart`: the launcher starts with Windows, into the tray; off
//!   unless asked.
//! - `--no-stats`: the anonymous statistics are off from the first start.
//! - `--no-desktop-icon`: no icon on the desktop.
//! - `--no-shortcuts`: neither the desktop icon nor the Start menu entry.
//! - `--lang=<tag>`: the installer's and the launcher's language.
//! - `--run`: opens the launcher after a silent install.
//! - `--uninstall`: removes the launcher instead (the app list runs
//!   `launcher-uninstall.exe --uninstall`); with `--silent` without a window, and the
//!   games, mods and worlds always stay. Only `--silent` and `--lang` go with it.
//! - `--mend=<webview|restarted>`: the uninstaller's window mends the launcher at once
//! and opens it, and does not offer to remove it. `webview`: started by a
//!   launcher that found no WebView2; `restarted`: its own start after the restart the
//!   player asked for. Only with `--uninstall` and a window.
//!
//! - `--prepare-folder=<folder>` (at most two) with `--grant=<SID>`: only the
//!   installer itself starts this, elevated, to make folders an administrator must
//!   make and give the player the right to change them (`admin`). Nothing else goes
//!   with them.
//! - `--check-webview=<x64|arm64|mirror-x64|mirror-arm64>`: downloads the WebView2
//!   installer for that processor from Microsoft (or our mirror) and runs the window's
//!   own check on it, nothing installed; the daily check of the downloads
//!   (`webview2-check.yml`) starts it. Nothing else goes with it.
//!
//! There is no switch that turns the statistics on.

use crate::admin::{self, Prepare};

/// Longest value of a switch: a long Windows path.
const MAX_VALUE: usize = 1024;
/// More arguments than switches exist is not a command line of ours.
const MAX_ARGS: usize = 16;

/// The updating splash on Windows: it runs the verified update package silently once
/// the launcher (`pid`) has closed, and shows the Workbench card until the updated
/// launcher opens.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Updating {
    pub pid: u32,
    pub version: String,
    /// The package the launcher verified and wrote: `<temp>\fenek-update-<pid>.exe`.
    pub package: String,
    /// The launcher that handed the update over, started again if the package fails;
    /// passed because its process may be gone before the card can ask for its path.
    pub launcher: Option<String>,
    /// `Some(true)` = dark, `Some(false)` = light, `None` = system theme.
    pub dark: Option<bool>,
    /// The launcher closed and nobody waits for it (`--behind`): no card unless the
    /// player opens the launcher meanwhile.
    pub behind: Option<Behind>,
}

/// What a launcher updated behind its closed window does next.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Behind {
    /// It was closed: it stays closed.
    Closed,
    /// It was in the tray: it goes back there.
    Tray,
}

/// Who asked the uninstaller to mend the launcher at once (`--mend`).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Mend {
    /// The launcher, which found no WebView2 to open its window with.
    Webview,
    /// The uninstaller itself, before Windows was restarted for it.
    Restarted,
}

/// One WebView2 download the daily check looks at (`--check-webview`).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct WebviewCheck {
    pub arm64: bool,
    /// Our mirror's copy instead of Microsoft's own link.
    pub mirror: bool,
}

/// Plain version text accepted by `--version` on the updating splash.
fn valid_version(v: &str) -> bool {
    (1..=40).contains(&v.len())
        && v.bytes().next().is_some_and(|b| b.is_ascii_digit())
        && v.bytes()
            .all(|b| b.is_ascii_alphanumeric() || b".+-".contains(&b))
        && !v.contains("..")
}

/// The package's name as the launcher writes it: `fenek-update-<pid>.exe`, in a
/// folder given by a plain absolute path (`C:\...`), with no `..` in it. The splash
/// also checks that the folder is the temporary folder before it runs the package.
fn valid_package(path: &str, pid: u32) -> bool {
    let name = path.rsplit('\\').next().unwrap_or_default();
    plain_absolute(path) && name.eq_ignore_ascii_case(&format!("fenek-update-{pid}.exe"))
}

/// A plain absolute path (`C:\...`, no `/`, no `.` or `..`) ending in the launcher's
/// program name.
fn valid_launcher(path: &str) -> bool {
    plain_absolute(path)
        && path
            .rsplit('\\')
            .next()
            .is_some_and(|name| name.eq_ignore_ascii_case(crate::plan::LAUNCHER_EXE))
}

fn plain_absolute(path: &str) -> bool {
    let bytes = path.as_bytes();
    bytes.len() > 3
        && bytes[0].is_ascii_alphabetic()
        && bytes[1] == b':'
        && bytes[2] == b'\\'
        && !path.contains('/')
        && !path.split('\\').any(|part| part == ".." || part == ".")
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Args {
    pub silent: bool,
    pub dir: Option<String>,
    pub data_dir: Option<String>,
    /// The data beside the program.
    pub portable: bool,
    /// Start with Windows, into the tray.
    pub autostart: bool,
    pub no_stats: bool,
    pub desktop_icon: bool,
    pub shortcuts: bool,
    pub language: Option<&'static str>,
    pub run: bool,
    pub uninstall: bool,
    /// Mend the launcher at once instead of looking at it first.
    pub mend: Option<Mend>,
    /// The elevated run that makes folders for the player.
    pub prepare: Option<Prepare>,
    /// Branded updating splash that runs the update package silently.
    pub updating: Option<Updating>,
    /// `--check-webview`: which WebView2 download to check.
    pub check_webview: Option<WebviewCheck>,
    /// The creator's code from this program's file name, never from the
    /// command line (`creator`).
    pub creator: Option<String>,
    /// A short link's code from this program's file name (`creator`).
    pub link: Option<String>,
    /// A friend's invite from this program's file name (`creator`).
    pub invite: Option<String>,
    /// The game look from this program's file name (`look`), never from the command
    /// line.
    pub look: Option<crate::look::Look>,
}

impl Default for Args {
    fn default() -> Self {
        Self {
            silent: false,
            dir: None,
            data_dir: None,
            portable: false,
            autostart: false,
            no_stats: false,
            desktop_icon: true,
            shortcuts: true,
            language: None,
            run: false,
            uninstall: false,
            mend: None,
            prepare: None,
            updating: None,
            check_webview: None,
            creator: None,
            link: None,
            invite: None,
            look: None,
        }
    }
}

/// Why a command line was refused; said in the source language, for administrators.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ArgsError(pub String);

/// Reads the arguments after the program's name.
pub fn parse<I: IntoIterator<Item = String>>(args: I) -> Result<Args, ArgsError> {
    let mut out = Args::default();
    let mut folders: Vec<String> = Vec::new();
    let mut grant: Option<String> = None;
    let mut others = false;
    let mut updating_flag = false;
    let mut updating_pid: Option<u32> = None;
    let mut updating_version: Option<String> = None;
    let mut updating_dark: Option<bool> = None;
    let mut updating_package: Option<String> = None;
    let mut updating_launcher: Option<String> = None;
    let mut updating_behind: Option<Behind> = None;
    let mut unknown_lang: Option<String> = None;
    for (count, arg) in args.into_iter().enumerate() {
        if count >= MAX_ARGS {
            return Err(ArgsError("Too many arguments.".into()));
        }
        let (name, value) = match arg.split_once('=') {
            Some((name, value)) => (name, Some(value)),
            None => (arg.as_str(), None),
        };
        if value.is_some_and(|v| v.len() > MAX_VALUE || v.chars().any(char::is_control)) {
            return Err(ArgsError(format!(
                "The value of {name} is not a usable value."
            )));
        }
        let flag = |set: &mut bool, to: bool| match value {
            None => {
                *set = to;
                Ok(())
            }
            Some(_) => Err(ArgsError(format!("{name} takes no value."))),
        };
        let text = || match value {
            Some(v) if !v.trim().is_empty() => Ok(v.trim().to_owned()),
            _ => Err(ArgsError(format!("{name} needs a value: {name}=..."))),
        };
        others |= !matches!(name, "--prepare-folder" | "--grant" | "--check-webview");
        match name {
            "--check-webview" => {
                let (arm64, mirror) = match text()?.as_str() {
                    "x64" => (false, false),
                    "arm64" => (true, false),
                    "mirror-x64" => (false, true),
                    "mirror-arm64" => (true, true),
                    _ => {
                        return Err(ArgsError(
                            "--check-webview must be x64, arm64, mirror-x64 or mirror-arm64."
                                .into(),
                        ));
                    }
                };
                if out
                    .check_webview
                    .replace(WebviewCheck { arm64, mirror })
                    .is_some()
                {
                    return Err(ArgsError("--check-webview goes once.".into()));
                }
            }
            "--prepare-folder" => {
                if folders.len() >= admin::MAX_FOLDERS {
                    return Err(ArgsError("Too many folders to prepare.".into()));
                }
                folders.push(text()?);
            }
            "--grant" => {
                let sid = text()?;
                if grant.is_some() || !admin::valid_sid(&sid) {
                    return Err(ArgsError("--grant needs one SID: --grant=S-1-5-….".into()));
                }
                grant = Some(sid);
            }
            "--updating" => flag(&mut updating_flag, true)?,
            "--pid" => {
                let raw = text()?;
                let pid: u32 = raw
                    .parse()
                    .ok()
                    .filter(|&p| p > 0)
                    .ok_or_else(|| ArgsError("--pid needs a positive process id.".into()))?;
                updating_pid = Some(pid);
            }
            "--version" => {
                let version = text()?;
                if !valid_version(&version) {
                    return Err(ArgsError("--version is not a valid version.".into()));
                }
                updating_version = Some(version);
            }
            "--package" => updating_package = Some(text()?),
            "--theme" => {
                let theme = text()?;
                updating_dark = match theme.as_str() {
                    "dark" => Some(true),
                    "light" => Some(false),
                    _ => return Err(ArgsError("--theme must be light or dark.".into())),
                };
            }
            "--silent" => flag(&mut out.silent, true)?,
            "--no-stats" => flag(&mut out.no_stats, true)?,
            "--portable" => flag(&mut out.portable, true)?,
            "--autostart" => flag(&mut out.autostart, true)?,
            "--no-desktop-icon" => flag(&mut out.desktop_icon, false)?,
            "--no-shortcuts" => flag(&mut out.shortcuts, false)?,
            "--run" => flag(&mut out.run, true)?,
            "--uninstall" => flag(&mut out.uninstall, true)?,
            "--mend" => {
                out.mend = Some(match text()?.as_str() {
                    "webview" => Mend::Webview,
                    "restarted" => Mend::Restarted,
                    _ => {
                        return Err(ArgsError("--mend must be webview or restarted.".into()));
                    }
                });
            }
            "--dir" => out.dir = Some(text()?),
            "--data-dir" => out.data_dir = Some(text()?),
            "--lang" => {
                let tag = text()?;
                // The launcher's language may be one the installer has no words for
                // (`pt-BR`, `es-419`): the updating card then speaks the system's, as
                // refusing it would drop the update (checked below for the rest).
                match crate::ui::text::Lang::from_tag(&tag) {
                    Some(lang) => out.language = Some(lang.tag()),
                    None => unknown_lang = Some(tag),
                }
            }
            "--launcher" => updating_launcher = Some(text()?),
            "--behind" => {
                updating_behind = Some(match text()?.as_str() {
                    "closed" => Behind::Closed,
                    "tray" => Behind::Tray,
                    _ => return Err(ArgsError("--behind must be closed or tray.".into())),
                });
            }
            _ => return Err(ArgsError(format!("Unknown argument: {name}."))),
        }
    }
    if out.check_webview.is_some() {
        if others || !folders.is_empty() || grant.is_some() {
            return Err(ArgsError("--check-webview goes alone.".into()));
        }
        return Ok(out);
    }
    if !folders.is_empty() || grant.is_some() {
        let (Some(grant), false, false) = (grant, folders.is_empty(), others) else {
            return Err(ArgsError(
                "--prepare-folder and --grant go together and alone.".into(),
            ));
        };
        out.prepare = Some(Prepare { grant, folders });
        return Ok(out);
    }
    let any_updating = updating_flag
        || updating_pid.is_some()
        || updating_version.is_some()
        || updating_dark.is_some()
        || updating_package.is_some()
        || updating_launcher.is_some()
        || updating_behind.is_some();
    if let Some(tag) = unknown_lang
        && !any_updating
    {
        return Err(ArgsError(format!("Unknown language: {tag}.")));
    }
    if !out.shortcuts {
        out.desktop_icon = false;
    }
    if out.portable && out.data_dir.is_some() {
        return Err(ArgsError(
            "--portable keeps the data beside the program: it takes no --data-dir.".into(),
        ));
    }
    let install_only = install_only(&out);
    if any_updating {
        if !updating_flag || out.uninstall || out.mend.is_some() || out.silent || install_only {
            return Err(ArgsError(
                "--updating takes only --pid, --version, --package, --launcher, --lang, --theme and --behind."
                    .into(),
            ));
        }
        let (Some(pid), Some(version), Some(package)) =
            (updating_pid, updating_version, updating_package)
        else {
            return Err(ArgsError(
                "--updating needs --pid, --version and --package.".into(),
            ));
        };
        if !valid_package(&package, pid) {
            return Err(ArgsError(
                "--package is not the launcher's update package.".into(),
            ));
        }
        if updating_launcher
            .as_deref()
            .is_some_and(|path| !valid_launcher(path))
        {
            return Err(ArgsError(
                "--launcher is not the launcher's program.".into(),
            ));
        }
        out.updating = Some(Updating {
            pid,
            version,
            package,
            launcher: updating_launcher,
            dark: updating_dark,
            behind: updating_behind,
        });
        return Ok(out);
    }
    uninstall_only(&out)?;
    Ok(out)
}

/// Whether the command line asks for something only an install does.
fn install_only(out: &Args) -> bool {
    out.dir.is_some()
        || out.data_dir.is_some()
        || out.portable
        || out.autostart
        || out.no_stats
        || !out.desktop_icon
        || !out.shortcuts
        || out.run
}

/// A removal takes no install's switches: checked again once the mode is known (the
/// uninstaller beside the launcher removes without `--uninstall`).
pub fn uninstall_only(out: &Args) -> Result<(), ArgsError> {
    if out.uninstall && install_only(out) {
        return Err(ArgsError(
            "--uninstall takes only --silent and --lang.".into(),
        ));
    }
    if out.mend.is_some() && (!out.uninstall || out.silent) {
        return Err(ArgsError(
            "--mend goes with --uninstall and a window.".into(),
        ));
    }
    Ok(())
}

/// The longest command Windows runs from `RunOnce`.
const MAX_RUN_ONCE: usize = 260;

/// What Windows runs once after the restart: the uninstaller at `exe`, mending in the
/// window's language. `None` for a path it could not run whole.
pub fn after_restart(exe: &str, lang: &str) -> Option<String> {
    let command = format!("\"{exe}\" --uninstall --mend=restarted --lang={lang}");
    let fits = command.encode_utf16().count() <= MAX_RUN_ONCE;
    (fits && !exe.contains('"')).then_some(command)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn args(list: &[&str]) -> Result<Args, ArgsError> {
        parse(list.iter().map(|s| (*s).to_owned()))
    }

    #[test]
    fn no_arguments_is_the_window_with_defaults() {
        let a = args(&[]).unwrap();
        assert_eq!(a, Args::default());
        assert!(a.desktop_icon && a.shortcuts && !a.no_stats && !a.silent);
    }

    #[test]
    fn reads_every_switch() {
        let a = args(&[
            "--silent",
            r"--dir=D:\Apps\Launcher",
            r"--data-dir=D:\Games\Fenek",
            "--no-stats",
            "--no-desktop-icon",
            "--lang=ar",
            "--run",
        ])
        .unwrap();
        assert!(a.silent && a.no_stats && a.run && !a.desktop_icon && a.shortcuts);
        assert_eq!(a.dir.as_deref(), Some(r"D:\Apps\Launcher"));
        assert_eq!(a.data_dir.as_deref(), Some(r"D:\Games\Fenek"));
        assert_eq!(a.language, Some("ar"));
    }

    #[test]
    fn portable_keeps_the_data_beside_the_program() {
        let a = args(&["--silent", "--portable", r"--dir=E:\Launcher"]).unwrap();
        assert!(a.portable && a.data_dir.is_none());
        assert!(args(&["--portable", r"--data-dir=D:\Games"]).is_err());
        assert!(args(&["--portable=yes"]).is_err());
    }

    #[test]
    fn autostart_is_off_unless_asked() {
        assert!(!args(&[]).unwrap().autostart);
        assert!(args(&["--silent", "--autostart"]).unwrap().autostart);
        assert!(args(&["--autostart=no"]).is_err());
    }

    #[test]
    fn no_shortcuts_means_no_desktop_icon_either() {
        let a = args(&["--no-shortcuts"]).unwrap();
        assert!(!a.shortcuts && !a.desktop_icon);
    }

    #[test]
    fn the_restart_comes_back_to_the_mending() {
        let exe = r"C:\Users\Alex Fox\AppData\Local\Fenek Launcher\launcher-uninstall.exe";
        let command = after_restart(exe, "pt-BR").unwrap();
        let rest = command.strip_prefix(&format!("\"{exe}\" ")).unwrap();
        let back = args(&rest.split(' ').collect::<Vec<_>>()).unwrap();
        assert!(back.uninstall && back.mend == Some(Mend::Restarted) && !back.silent);
        assert!(after_restart(r#"C:\a" /x "b.exe"#, "en").is_none());
        assert!(after_restart(&format!(r"C:\{}.exe", "a".repeat(260)), "en").is_none());
    }

    #[test]
    fn uninstall_takes_only_silent_and_language() {
        let a = args(&["--uninstall", "--silent", "--lang=ru"]).unwrap();
        assert!(a.uninstall && a.silent);
        assert_eq!(a.language, Some("ru"));
        // A language the installer has no words for: the card speaks the system's.
        let a = args(&[
            "--updating",
            "--pid=42",
            "--version=1.0.0",
            r"--package=C:\Temp\fenek-update-42.exe",
            "--lang=es-419",
        ])
        .unwrap();
        assert_eq!(a.language, None);
        assert!(a.updating.is_some_and(|u| u.launcher.is_none()));
        assert!(args(&["--lang=es-419"]).is_err());
        for bad in [
            &["--uninstall", r"--dir=D:\x"][..],
            &["--uninstall", "--no-stats"],
            &["--uninstall", "--run"],
            &["--uninstall", "--no-shortcuts"],
            &["--uninstall", "--portable"],
            &["--uninstall", "--autostart"],
            &["--uninstall=yes"],
            &["--mend=webview"],
            &["--uninstall", "--mend=webview", "--silent"],
            &["--uninstall", "--mend"],
            &["--uninstall", "--mend=1"],
        ] {
            assert!(args(bad).is_err(), "{bad:?}");
        }
        // The uninstaller by its name: the same switches refused once the mode is set.
        let mut named = args(&["--silent", r"--dir=D:\x"]).unwrap();
        named.uninstall = true;
        assert!(uninstall_only(&named).is_err());
        let mut named = args(&["--silent", "--lang=ru"]).unwrap();
        named.uninstall = true;
        assert!(uninstall_only(&named).is_ok());
    }

    #[test]
    fn refuses_junk() {
        for bad in [
            &["--stats"][..],
            &["--silent=yes"],
            &["--dir"],
            &["--dir="],
            &["--dir=   "],
            &["--lang=xx"],
            &["--lang=../ru"],
            &["/S"],
            &["--dir=C:\\a\nb"],
        ] {
            assert!(args(bad).is_err(), "{bad:?}");
        }
        let long = format!("--dir=C:\\{}", "a".repeat(MAX_VALUE));
        assert!(args(&[long.as_str()]).is_err());
        let many = vec!["--silent"; MAX_ARGS + 1];
        assert!(args(&many).is_err());
    }

    #[test]
    fn the_webview_check_takes_one_processor_alone() {
        let check = |a: &str| args(&[a]).unwrap().check_webview.unwrap();
        let w = |arm64, mirror| WebviewCheck { arm64, mirror };
        assert_eq!(check("--check-webview=x64"), w(false, false));
        assert_eq!(check("--check-webview=arm64"), w(true, false));
        assert_eq!(check("--check-webview=mirror-x64"), w(false, true));
        assert_eq!(check("--check-webview=mirror-arm64"), w(true, true));
        assert_eq!(args(&[]).unwrap().check_webview, None);
        for bad in [
            &["--check-webview"][..],
            &["--check-webview="],
            &["--check-webview=x86"],
            &["--check-webview=X64"],
            &["--check-webview=mirror"],
            &["--check-webview=mirror"],
            &["--check-webview=x64", "--check-webview=arm64"],
            &["--check-webview=x64", "--silent"],
            &["--silent", "--check-webview=x64"],
            &["--check-webview=x64", "--lang=ru"],
            &[
                "--check-webview=x64",
                "--prepare-folder=C:\\x",
                "--grant=S-1-5-21-1",
            ],
        ] {
            assert!(args(bad).is_err(), "{bad:?}");
        }
    }

    #[test]
    fn the_elevated_run_takes_folders_and_a_sid_alone() {
        let a = args(&[
            r"--prepare-folder=C:\Program Files\Fenek Launcher",
            r"--prepare-folder=D:\Games",
            "--grant=S-1-5-21-1-2-3-1001",
        ])
        .unwrap();
        let p = a.prepare.unwrap();
        assert_eq!(p.grant, "S-1-5-21-1-2-3-1001");
        assert_eq!(p.folders.len(), 2);
        for bad in [
            &["--prepare-folder=C:\\x"][..],
            &["--grant=S-1-5-21-1-2-3-1001"],
            &["--prepare-folder=C:\\x", "--grant=S-1-5-21-1", "--silent"],
            &["--silent", "--prepare-folder=C:\\x", "--grant=S-1-5-21-1"],
            &[
                "--prepare-folder=C:\\x",
                "--grant=S-1-5-21-1",
                "--grant=S-1-5-21-2",
            ],
            &["--prepare-folder=C:\\x", "--grant=everyone"],
            &["--prepare-folder=", "--grant=S-1-5-21-1"],
            &[
                "--prepare-folder=C:\\a",
                "--prepare-folder=C:\\b",
                "--prepare-folder=C:\\c",
                "--grant=S-1-5-21-1",
            ],
        ] {
            assert!(args(bad).is_err(), "{bad:?}");
        }
    }

    #[test]
    fn updating_mode_takes_pid_version_package_and_optional_lang_and_theme() {
        let a = args(&[
            "--updating",
            "--pid=4242",
            "--version=1.2.3-beta.1",
            r"--package=C:\Users\Kid\AppData\Local\Temp\fenek-update-4242.exe",
            r"--launcher=C:\Games\Fenek\launcher.exe",
            "--lang=ru",
            "--theme=dark",
        ])
        .unwrap();
        assert_eq!(
            a.updating,
            Some(Updating {
                pid: 4242,
                version: "1.2.3-beta.1".into(),
                package: r"C:\Users\Kid\AppData\Local\Temp\fenek-update-4242.exe".into(),
                launcher: Some(r"C:\Games\Fenek\launcher.exe".into()),
                dark: Some(true),
                behind: None,
            })
        );
        assert_eq!(a.language, Some("ru"));
        let pkg = r"--package=C:\Temp\fenek-update-42.exe";
        for (word, behind) in [
            ("--behind=closed", Some(Behind::Closed)),
            ("--behind=tray", Some(Behind::Tray)),
        ] {
            let a = args(&["--updating", "--pid=42", "--version=1.0.0", pkg, word]).unwrap();
            assert_eq!(a.updating.unwrap().behind, behind);
        }
        assert!(
            args(&[
                "--updating",
                "--pid=42",
                "--version=1.0.0",
                pkg,
                "--behind=x"
            ])
            .is_err()
        );
        assert!(args(&["--behind=tray"]).is_err());
        for bad in [
            &["--updating"][..],
            &["--updating", "--pid=42", "--version=1.0.0"],
            &["--updating", "--pid=0", "--version=1.0.0", pkg],
            &["--updating", "--pid=42", "--version=../1.0", pkg],
            &[
                "--updating",
                "--pid=42",
                "--version=1.0.0",
                pkg,
                "--theme=blue",
            ],
            &[
                "--updating",
                "--pid=42",
                "--version=1.0.0",
                pkg,
                "--uninstall",
            ],
            &["--updating", "--pid=42", "--version=1.0.0", pkg, "--silent"],
            &["--pid=42", "--version=1.0.0", pkg],
            &[pkg],
            // Another process's package, another name, a relative path, a way out.
            &["--updating", "--pid=43", "--version=1.0.0", pkg],
            &[
                "--updating",
                "--pid=42",
                "--version=1.0.0",
                r"--package=C:\Temp\evil.exe",
            ],
            &[
                "--updating",
                "--pid=42",
                "--version=1.0.0",
                r"--package=fenek-update-42.exe",
            ],
            &[
                "--updating",
                "--pid=42",
                "--version=1.0.0",
                r"--package=C:\Temp\..\fenek-update-42.exe",
            ],
            &[
                "--updating",
                "--pid=42",
                "--version=1.0.0",
                r"--package=\\host\share\fenek-update-42.exe",
            ],
            &[
                "--updating",
                "--pid=42",
                "--version=1.0.0",
                r"--package=C:/Temp/fenek-update-42.exe",
            ],
            &[
                "--updating",
                "--pid=42",
                "--version=1.0.0",
                pkg,
                r"--launcher=C:\Temp\evil.exe",
            ],
            &[
                "--updating",
                "--pid=42",
                "--version=1.0.0",
                pkg,
                r"--launcher=launcher.exe",
            ],
            &[
                "--updating",
                "--pid=42",
                "--version=1.0.0",
                pkg,
                r"--launcher=C:\a\..\launcher.exe",
            ],
            &[r"--launcher=C:\Games\launcher.exe"],
        ] {
            assert!(args(bad).is_err(), "{bad:?}");
        }
    }
}
