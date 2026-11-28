//! Moving over from another phone launcher, through the app's own Kotlin side
//! (`to.fenek.launcher.files.MovePlugin`); what it copies is read in
//! [`crate::mods::import::phone`]. No capability names the plugin, so only the core
//! reaches it.

use std::path::PathBuf;
use std::sync::OnceLock;

use serde::Deserialize;
use tauri::Wry;
use tauri::plugin::{Builder, PluginHandle, TauriPlugin};

use super::FileProblem;
use crate::mods::import::phone::{Counted, LAUNCHERS, Mirror};

static MOVE: OnceLock<PluginHandle<Wry>> = OnceLock::new();

/// The Kotlin side.
pub fn plugin() -> TauriPlugin<Wry> {
    Builder::<Wry>::new("phone-move")
        .setup(|_app, api| {
            let handle = api.register_android_plugin("to.fenek.launcher.files", "MovePlugin")?;
            let _ = MOVE.set(handle);
            Ok(())
        })
        .build()
}

fn kotlin() -> Result<&'static PluginHandle<Wry>, FileProblem> {
    MOVE.get().ok_or(FileProblem::Failed)
}

fn problem(word: &str) -> FileProblem {
    match word {
        "no_space" => FileProblem::NoSpace,
        "unreadable" => FileProblem::Unreadable,
        _ => FileProblem::Failed,
    }
}

/// The phone launchers installed here, by our word for each, in our order.
pub fn launchers() -> Vec<&'static str> {
    #[derive(Deserialize)]
    struct Answer {
        #[serde(default)]
        launchers: Vec<String>,
    }
    let Ok(handle) = kotlin() else {
        return Vec::new();
    };
    let answer: Answer = match handle.run_mobile_plugin("launchers", serde_json::json!({})) {
        Ok(answer) => answer,
        Err(_) => return Vec::new(),
    };
    LAUNCHERS
        .into_iter()
        .filter(|l| answer.launchers.iter().any(|w| w == l))
        .collect()
}

/// What the folder window and the first pass came to.
pub enum Read {
    /// The copy, its game folder and the phone's free space.
    Copied {
        mirror: Mirror,
        game: PathBuf,
        free: u64,
    },
    /// Cancel, or another folder than the launcher's.
    Wrong,
}

/// The system's folder window on `launcher`'s folder, then the first pass.
pub fn read(launcher: &'static str) -> Result<Read, FileProblem> {
    #[derive(Deserialize)]
    struct Item {
        path: String,
        bytes: u64,
        files: u64,
    }
    #[derive(Deserialize)]
    struct Answer {
        #[serde(default)]
        game: Option<String>,
        #[serde(default)]
        deferred: Vec<Item>,
        #[serde(default)]
        free: u64,
        #[serde(default)]
        wrong: bool,
        #[serde(default)]
        problem: Option<String>,
    }
    let answer: Answer = kotlin()?
        .run_mobile_plugin("read", serde_json::json!({ "launcher": launcher }))
        .map_err(|_| FileProblem::Failed)?;
    if let Some(word) = answer.problem {
        return Err(problem(&word));
    }
    let Some(game) = answer.game.filter(|_| !answer.wrong) else {
        return Ok(Read::Wrong);
    };
    let game = PathBuf::from(game);
    let counted = answer
        .deferred
        .into_iter()
        .map(|i| Counted {
            path: PathBuf::from(i.path),
            bytes: i.bytes,
            files: i.files,
        })
        .collect();
    let mirror = Mirror::new(&game, counted).ok_or(FileProblem::Failed)?;
    Ok(Read::Copied {
        mirror,
        game,
        free: answer.free,
    })
}

/// The second pass for one build: its counted folders.
pub fn fill(paths: &[PathBuf]) -> Result<(), FileProblem> {
    #[derive(Deserialize)]
    struct Answer {
        #[serde(default)]
        problem: Option<String>,
    }
    if paths.is_empty() {
        return Ok(());
    }
    let paths: Vec<String> = paths
        .iter()
        .map(|p| p.to_string_lossy().into_owned())
        .collect();
    let answer: Answer = kotlin()?
        .run_mobile_plugin("fill", serde_json::json!({ "paths": paths }))
        .map_err(|_| FileProblem::Failed)?;
    match answer.problem {
        Some(word) => Err(problem(&word)),
        None => Ok(()),
    }
}

/// The move is over: the Kotlin side drops the copy and what it counted.
pub fn forget() {
    if let Ok(handle) = kotlin() {
        let _ = handle.run_mobile_plugin::<serde_json::Value>("forget", serde_json::json!({}));
    }
}
