//! What the Windows uninstaller sends with "Send logs so we can find the problem":
//! the launcher's own log, its newest failure, and the last game's output with the cause
//! the launcher found for it.
//!
//! The uninstaller runs the launcher once as `launcher.exe --uninstall-report` before it
//! removes the program: one line of JSON ([`Leaving`]) on standard output and nothing
//! else, before any window or plugin starts. The texts are the ones a crash report
//! holds, scrubbed the same way here on the computer ([`super::scrub`]); the uninstaller
//! keeps them in memory and sends them only when the player leaves the box ticked and
//! presses "Done". Nothing is written: the launcher may be open beside it.

use std::io::Write as _;
use std::path::Path;

use chrono::{DateTime, Utc};
use serde::Serialize;

use super::{File, GameInfo, Reports, Subject, memory_range, newest, scrub, webview_version};
use crate::error::LauncherResult;
use crate::state::AppState;
use crate::storage::paths::DataRoot;
use crate::validation::MemoryPolicy;

/// The only argument that asks for it (`crates/setup/src/report.rs` `LOGS_ARG`).
pub const ARG: &str = "--uninstall-report";
/// Lines of the launcher's log.
const LOG_LINES: usize = 400;
/// A failure of the launcher older than this says little about why it is removed.
const FAILURE_DAYS: i64 = 30;
/// The newest part of the game's output and of each other file, and all of them: the
/// uninstaller sends them as they are, with its window closed.
const MAX_OUTPUT: usize = 320 * 1024;
const MAX_FILE: usize = 96 * 1024;
const MAX_ALL: usize = 900 * 1024;

/// The answer, one line of JSON.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Leaving {
    /// The last game, when its installation is still there.
    pub game: Option<GameInfo>,
    /// The cause of its end, as the launcher explained it; empty for a game that closed
    /// by itself.
    pub crash: String,
    /// When that game started.
    pub played: Option<DateTime<Utc>>,
    /// The graphics card's maker, a fixed word (`pc_fps::card_here`).
    pub graphics: String,
    /// The computer's memory as a range of GiB.
    #[serde(rename = "memoryGiB")]
    pub memory_gib: String,
    pub webview: String,
    pub files: Vec<File>,
}

/// Collects it from the data folder behind `state`.
pub fn collect(state: &AppState, home: Option<&Path>, now: DateTime<Utc>) -> Leaving {
    let mut leaving = Leaving {
        graphics: crate::pc_fps::card_here(false).to_owned(),
        memory_gib: memory_range(state.physical_mib()).to_owned(),
        webview: webview_version().to_owned(),
        ..Leaving::default()
    };
    let Some(root) = state.data_root() else {
        return leaving;
    };
    if let Some((run, instance, at)) = crate::launch::fingerprint::last_run(&root) {
        let subject = Subject::Game {
            run_id: run.to_string(),
            instance_id: instance.to_string(),
        };
        if let Ok(report) = Reports::compose(state, &subject, home) {
            leaving.played = Some(at);
            leaving.game = report.game;
            // Without a cause the game simply ended.
            if report.kind != "unknown" || !report.signature.is_empty() {
                leaving.crash = report.kind;
            }
            leaving
                .files
                .extend(report.files.into_iter().filter(|f| !f.optional));
        }
    }
    let logs = root.logs_dir();
    let failed = crate::journal::failures(&logs)
        .into_iter()
        .next()
        .filter(|f| now.signed_duration_since(f.at).num_days() <= FAILURE_DAYS);
    if let Some(failure) = failed {
        let subject = Subject::Launcher {
            failure_id: failure.id,
        };
        if let Ok(report) = Reports::compose(state, &subject, home) {
            let own = report
                .files
                .into_iter()
                .filter(|f| f.name == "failure.json");
            leaving.files.extend(own);
        }
    }
    let log = crate::journal::tail(&logs.join(crate::journal::LOG_FILE), LOG_LINES).join("\n");
    let (log, _) = scrub::text(&log, &super::scrub_context(state, &root, home));
    if !log.trim().is_empty() {
        leaving.files.push(File {
            name: crate::journal::LOG_FILE.to_owned(),
            text: log,
            optional: false,
        });
    }
    leaving.files = bounded(std::mem::take(&mut leaving.files));
    leaving
}

/// The files within their bounds: the short ones that name the cause first, the game's
/// long output last, and none past [`MAX_ALL`].
fn bounded(mut files: Vec<File>) -> Vec<File> {
    const OUTPUT: &str = "output.log";
    files.sort_by_key(|f| f.name == OUTPUT);
    let mut room = MAX_ALL;
    for file in &mut files {
        let most = if file.name == OUTPUT {
            MAX_OUTPUT
        } else {
            MAX_FILE
        };
        file.text = newest(&file.text, most.min(room));
        room = room.saturating_sub(file.text.len());
    }
    files.retain(|f| !f.text.trim().is_empty());
    files
}

/// `launcher --uninstall-report`: writes the answer as one line and says to stop. `None`
/// for any other command line, which starts the launcher as usual.
pub fn from_command_line(args: &[String]) -> Option<i32> {
    match args {
        [_, arg] if arg == ARG => {}
        _ => return None,
    }
    let Ok(leaving) = here() else {
        return Some(1);
    };
    let line = serde_json::to_string(&leaving).unwrap_or_default();
    let _ = writeln!(std::io::stdout(), "{line}");
    Some(0)
}

fn here() -> LauncherResult<Leaving> {
    let state = observed()?;
    let home = dirs_home();
    Ok(collect(&state, home.as_deref(), Utc::now()))
}

/// The launcher's data folder on this computer, only read (`AppState::observe`).
pub(crate) fn observed() -> LauncherResult<AppState> {
    let data = crate::leave::system_places()
        .data
        .ok_or_else(crate::error::LauncherError::storage_unavailable)?;
    AppState::observe(
        DataRoot::new(data)?,
        env!("CARGO_PKG_VERSION"),
        MemoryPolicy::detect(),
    )
}

/// The player's home folder, as Tauri names it for the reports made in the window.
pub(crate) fn dirs_home() -> Option<std::path::PathBuf> {
    let name = if cfg!(windows) { "USERPROFILE" } else { "HOME" };
    std::env::var_os(name)
        .map(std::path::PathBuf::from)
        .filter(|p| p.is_absolute())
}
