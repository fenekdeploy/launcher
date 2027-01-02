//! The launcher's own Windows installer.
//!
//! It wraps the NSIS package that Tauri builds: the package still installs the
//! files, the uninstaller and the entry in Windows' app list, and the launcher still
//! updates itself through it. The installer adds the checks, the two folders and the
//! player's choices, in its own window (`win`, laid out in `ui`), or without one with
//! `--silent` (see `args`).
//!
//! Exit codes: 0 installed, 1 bad command line, 2 the folders cannot be used,
//! 3 Windows older than 10, 4 the package failed, 5 this build has no package,
//! 6 the choices could not be written, 7 the window could not open, 8 Microsoft
//! WebView2 could not be downloaded or installed, 10 the player closed the window
//! before installing (or removing), 13 a newer launcher is installed (`--silent`; the
//! window offers to open it), 14 another installer is already running. Before Windows
//! 10 the window says so, and the code is 3.
//!
//! The elevated run the window starts for a folder in Program Files (`admin`): 0
//! made, 1 bad command line or SID, 2 a folder it does not make, 9 its permissions
//! could not be set.
//!
//! `--check-webview` (`win::check_webview`): 0 the WebView2 installer passes, 2 no
//! file came, 3 the check refuses the file, 8 no room for it.
//!
//! With `--uninstall` it removes the launcher instead (`remove`, `uninstall`): 0
//! removed, 1 bad command line, 2 the folders cannot be found, 7 the window could not
//! open, 10 the player closed the window, 11 `launcher.exe` could not be removed,
//! 12 no launcher in this program's folder, 14 another installer is already running,
//! 15 the game the launcher started still runs (`--silent`: nothing was removed).
#![cfg_attr(windows, windows_subsystem = "windows")]
// Off Windows only the tests use the install code.
#![cfg_attr(not(windows), allow(dead_code))]

mod admin;
mod args;
mod choices;
#[cfg(windows)]
mod compat;
mod creator;
#[cfg(windows)]
mod elevate;
#[cfg(windows)]
mod engine;
mod fonts;
mod found;
mod health;
mod help;
#[cfg(test)]
mod imports;
mod log;
mod look;
mod moved;
mod nsis;
mod outcome;
mod payload;
mod place;
mod plan;
mod reason;
mod remove;
mod repair;
mod report;
#[cfg(windows)]
mod sys;
mod ui;
#[cfg(windows)]
mod uninstall;
mod version;
mod webview;
#[cfg(windows)]
mod win;
mod winpath;

use std::process::ExitCode;

#[cfg(windows)]
fn run(args: &args::Args) -> u8 {
    // The elevated run the window started for folders only an administrator makes.
    // It writes no log: the log is in the player's own temporary folder, and an
    // administrator's run must not write a file there that anyone could have swapped
    // for a link. The window logs its exit code.
    if let Some(prepare) = &args.prepare {
        return elevate::prepare(prepare);
    }
    if let Some(updating) = &args.updating {
        return win::updating::run(args, updating);
    }
    // The daily check of Microsoft's WebView2 download: no log, no statistics.
    if let Some(which) = args.check_webview {
        return win::check_webview(which.arm64, which.mirror);
    }
    log::line(&format!(
        "start version={} silent={} uninstall={}",
        version::OURS,
        args.silent,
        args.uninstall
    ));
    let code = run_inner(args);
    log::line(&format!("exit code={code}"));
    code
}

#[cfg(windows)]
fn run_inner(args: &args::Args) -> u8 {
    // Windows before 10: the window says why, when it can open on this Windows.
    let major = sys::windows_major();
    if major.is_none_or(|m| m < 10) {
        log::line(&format!("old_windows major={major:?}"));
        if args.silent {
            return 3;
        }
        if win::run(args) == 7 {
            let lang = args
                .language
                .and_then(ui::text::Lang::from_tag)
                .unwrap_or_else(win::shell::system_lang);
            let words = lang.words();
            sys::message(
                words.caption,
                &format!("{}\n\n{}", words.old_title, words.old_note),
            );
        }
        return 3;
    }
    if !args.silent {
        return win::run(args);
    }
    // One installer at a time, with a window or without.
    let Some(_held) = win::hold_silent() else {
        log::line("already_running silent");
        return 14;
    };
    if args.uninstall {
        return uninstall::silent();
    }
    let Some(env) = engine::environment() else {
        log::line("env missing");
        return 2;
    };
    // A newer launcher is never replaced by an older one.
    if env.installed_dir.is_some()
        && version::standing(sys::installed_version().as_deref(), version::OURS)
            == version::Standing::Newer
    {
        return 13;
    }
    let plan = match plan::plan(args, &env, &engine::Disk) {
        Ok(plan) => plan,
        Err(_) => return 2,
    };
    // Without a window nobody is asked for an administrator: run it as one instead.
    if !plan.admin.is_empty() {
        return 2;
    }
    match engine::install(&plan) {
        Ok(()) => 0,
        Err(engine::Failure::NoPackage) => 5,
        Err(engine::Failure::Folder(_)) => 2,
        Err(engine::Failure::Package(_)) => 4,
        Err(engine::Failure::Choices(_)) => 6,
    }
}

#[cfg(not(windows))]
fn run(_args: &args::Args) -> u8 {
    eprintln!("This installer runs on Windows.");
    7
}

/// Whether this program is the uninstaller the NSIS package put beside the launcher.
fn named_uninstaller() -> bool {
    std::env::current_exe()
        .ok()
        .and_then(|e| e.file_name().map(|n| n.to_string_lossy().to_lowercase()))
        .is_some_and(|n| n == "launcher-uninstall.exe")
}

fn main() -> ExitCode {
    let list: Vec<String> = std::env::args().skip(1).collect();
    // The NSIS package's installer runs the app list's uninstaller with its own
    // switches when it reinstalls: those go to the NSIS uninstaller as they came.
    #[cfg(windows)]
    if list.first().is_some_and(|a| a == "--uninstall") && remove::nsis_style(&list[1..]) {
        return ExitCode::from(uninstall::pass_to_nsis());
    }
    match args::parse(list) {
        Ok(mut args) => {
            // The uninstaller is this program without the package inside: opened by
            // itself (a double click in the folder), it removes.
            if args.updating.is_none() {
                args.uninstall |= payload::PACKAGE.is_empty() && named_uninstaller();
            }
            // Refused as `--uninstall` with them would be, before anything is done.
            if args::uninstall_only(&args).is_err() {
                return ExitCode::from(1);
            }
            // A creator's link named the file.
            args.creator = creator::of_this_program();
            args.link = creator::link_of_this_program();
            args.invite = creator::invite_of_this_program();
            args.look = look::of_this_program();
            ExitCode::from(run(&args))
        }
        Err(_) => ExitCode::from(1),
    }
}
