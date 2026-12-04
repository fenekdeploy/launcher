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
//!
//! - `--prepare-folder=<folder>` (at most two) with `--grant=<SID>`: only the
//!   installer itself starts this, elevated, to make folders an administrator must
//!   make and give the player the right to change them (`admin`). Nothing else goes
//!   with them.
//!
//! There is no switch that turns the statistics on.

use crate::admin::{self, Prepare};

/// Longest value of a switch: a long Windows path.
const MAX_VALUE: usize = 1024;
/// More arguments than switches exist is not a command line of ours.
const MAX_ARGS: usize = 16;

/// Read-only updating splash shown while NSIS silently replaces the launcher on Windows.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Updating {
    pub pid: u32,
    pub version: String,
    /// `Some(true)` = dark, `Some(false)` = light, `None` = system theme.
    pub dark: Option<bool>,
}

/// Plain version text accepted by `--version` on the updating splash.
fn valid_version(v: &str) -> bool {
    (1..=40).contains(&v.len())
        && v.bytes().next().is_some_and(|b| b.is_ascii_digit())
        && v.bytes()
            .all(|b| b.is_ascii_alphanumeric() || b".+-".contains(&b))
        && !v.contains("..")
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
    /// The elevated run that makes folders for the player.
    pub prepare: Option<Prepare>,
    /// Branded updating splash shown while NSIS installs an update silently.
    pub updating: Option<Updating>,
    /// The creator's code from this program's file name, never from the
    /// command line (`creator`).
    pub creator: Option<String>,
    /// A short link's code from this program's file name (`creator`).
    pub link: Option<String>,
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
            prepare: None,
            updating: None,
            creator: None,
            link: None,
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
        others |= !matches!(name, "--prepare-folder" | "--grant");
        match name {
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
            "--dir" => out.dir = Some(text()?),
            "--data-dir" => out.data_dir = Some(text()?),
            "--lang" => {
                let tag = text()?;
                out.language = Some(
                    crate::ui::text::Lang::from_tag(&tag)
                        .map(crate::ui::text::Lang::tag)
                        .ok_or_else(|| ArgsError(format!("Unknown language: {tag}.")))?,
                );
            }
            _ => return Err(ArgsError(format!("Unknown argument: {name}."))),
        }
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
        || updating_dark.is_some();
    if !out.shortcuts {
        out.desktop_icon = false;
    }
    if out.portable && out.data_dir.is_some() {
        return Err(ArgsError(
            "--portable keeps the data beside the program: it takes no --data-dir.".into(),
        ));
    }
    let install_only = out.dir.is_some()
        || out.data_dir.is_some()
        || out.portable
        || out.autostart
        || out.no_stats
        || !out.desktop_icon
        || !out.shortcuts
        || out.run;
    if any_updating {
        if !updating_flag || out.uninstall || out.silent || install_only {
            return Err(ArgsError(
                "--updating takes only --pid, --version, --lang and --theme.".into(),
            ));
        }
        let (Some(pid), Some(version)) = (updating_pid, updating_version) else {
            return Err(ArgsError("--updating needs --pid and --version.".into()));
        };
        out.updating = Some(Updating {
            pid,
            version,
            dark: updating_dark,
        });
        return Ok(out);
    }
    if out.uninstall && install_only {
        return Err(ArgsError(
            "--uninstall takes only --silent and --lang.".into(),
        ));
    }
    Ok(out)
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
    fn uninstall_takes_only_silent_and_language() {
        let a = args(&["--uninstall", "--silent", "--lang=ru"]).unwrap();
        assert!(a.uninstall && a.silent);
        assert_eq!(a.language, Some("ru"));
        for bad in [
            &["--uninstall", r"--dir=D:\x"][..],
            &["--uninstall", "--no-stats"],
            &["--uninstall", "--run"],
            &["--uninstall", "--no-shortcuts"],
            &["--uninstall", "--portable"],
            &["--uninstall", "--autostart"],
            &["--uninstall=yes"],
        ] {
            assert!(args(bad).is_err(), "{bad:?}");
        }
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
    fn updating_mode_takes_pid_version_and_optional_lang_and_theme() {
        let a = args(&[
            "--updating",
            "--pid=4242",
            "--version=1.2.3-beta.1",
            "--lang=ru",
            "--theme=dark",
        ])
        .unwrap();
        assert_eq!(
            a.updating,
            Some(Updating {
                pid: 4242,
                version: "1.2.3-beta.1".into(),
                dark: Some(true),
            })
        );
        assert_eq!(a.language, Some("ru"));
        for bad in [
            &["--updating"][..],
            &["--updating", "--pid=0", "--version=1.0.0"],
            &["--updating", "--pid=42", "--version=../1.0"],
            &["--updating", "--pid=42", "--version=1.0.0", "--theme=blue"],
            &["--updating", "--pid=42", "--version=1.0.0", "--uninstall"],
            &["--updating", "--pid=42", "--version=1.0.0", "--silent"],
            &["--pid=42", "--version=1.0.0"],
        ] {
            assert!(args(bad).is_err(), "{bad:?}");
        }
    }
}
