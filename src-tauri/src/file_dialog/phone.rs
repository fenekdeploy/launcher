//! A phone's file picks and saves, through the app's own Kotlin side
//! (`to.fenek.launcher.files.FilesPlugin`). No capability names the plugin, so only the core
//! reaches it.

use crate::stay::PhoneSide as _;
use std::path::{Path, PathBuf};
use std::sync::OnceLock;

use serde::Deserialize;
use tauri::Wry;
use tauri::plugin::{Builder, PluginHandle, TauriPlugin};

use super::{FileProblem, Filter, clean_name, media_type_of, media_types};

static FILES: OnceLock<PluginHandle<Wry>> = OnceLock::new();

/// The Kotlin side.
pub fn plugin() -> TauriPlugin<Wry> {
    Builder::<Wry>::new("phone-files")
        .setup(|_app, api| {
            let handle = api.register_android_plugin("to.fenek.launcher.files", "FilesPlugin")?;
            let _ = FILES.set(handle);
            Ok(())
        })
        .build()
}

fn files() -> Result<&'static PluginHandle<Wry>, FileProblem> {
    FILES.get().ok_or(FileProblem::Failed)
}

/// The Kotlin side's answer: a path, Cancel, or one of the problems by its word.
#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct Answer {
    #[serde(default)]
    path: Option<String>,
    #[serde(default)]
    name: Option<String>,
    #[serde(default)]
    document: Option<u32>,
    #[serde(default)]
    problem: Option<String>,
}

fn problem(word: &str) -> FileProblem {
    match word {
        "too_large" => FileProblem::TooLarge,
        "no_space" => FileProblem::NoSpace,
        "unreadable" => FileProblem::Unreadable,
        _ => FileProblem::Failed,
    }
}

/// The copy's path, only when it is a file in the cache's `picked` folder.
fn own_copy(path: &str) -> Option<PathBuf> {
    let path = PathBuf::from(path);
    let parent = path.parent()?;
    let picked = parent.parent()?;
    (path.is_absolute()
        && !path
            .components()
            .any(|c| matches!(c, std::path::Component::ParentDir))
        && picked.file_name()? == "picked"
        && path.is_file())
    .then_some(path)
}

/// The system's dialog for one file; the path of its copy in the cache.
pub fn pick(title: &str, filter: Filter, limit: u64) -> Result<Option<PathBuf>, FileProblem> {
    let answer: Answer = files()?
        .ask(
            "pick",
            serde_json::json!({
                "title": title,
                "types": media_types(filter),
                "limit": limit,
            }),
        )
        .map_err(|_| FileProblem::Failed)?;
    if let Some(word) = answer.problem {
        return Err(problem(&word));
    }
    match answer.path {
        None => Ok(None),
        Some(path) => own_copy(&path).map(Some).ok_or(FileProblem::Failed),
    }
}

/// A document the player made in the system's save dialog, by the Kotlin side's own
/// number for it: the core never sees its address.
#[derive(Debug)]
pub struct Document(u32);

impl Document {
    /// Copies the written file into the document; the cache's file goes either way.
    pub fn fill(self, path: &Path) -> Result<(), FileProblem> {
        let me = self;
        let answer: Result<Answer, _> = FILES.get().ok_or(FileProblem::Failed).and_then(|files| {
            files
                .ask(
                    "fill",
                    serde_json::json!({ "document": me.0, "path": path.to_string_lossy() }),
                )
                .map_err(|_| FileProblem::Failed)
        });
        let _ = std::fs::remove_file(path);
        match answer?.problem {
            Some(word) => Err(problem(&word)),
            None => Ok(()),
        }
    }

    /// The save did not finish: the empty document and the cache's file go.
    pub fn forget(self, path: &Path) {
        let me = self;
        let _ = std::fs::remove_file(path);
        if let Some(files) = FILES.get() {
            let _ =
                files.ask::<serde_json::Value>("forget", serde_json::json!({ "document": me.0 }));
        }
    }
}

/// The system's save dialog for `file_name`: the document, where to write the file
/// first, and the name the player gave it.
pub fn save(
    title: &str,
    file_name: &str,
    filter: Filter,
) -> Result<Option<(Document, PathBuf, String)>, FileProblem> {
    let _ = filter;
    let file_name = clean_name(file_name);
    let answer: Answer = files()?
        .ask(
            "save",
            serde_json::json!({
                "title": title,
                "name": file_name,
                "type": media_type_of(&file_name),
            }),
        )
        .map_err(|_| FileProblem::Failed)?;
    if let Some(word) = answer.problem {
        return Err(problem(&word));
    }
    let (Some(document), Some(path)) = (answer.document, answer.path) else {
        return Ok(None);
    };
    let document = Document(document);
    let path = PathBuf::from(path);
    let fine = path.is_absolute()
        && !path.exists()
        && path
            .parent()
            .and_then(Path::parent)
            .and_then(Path::file_name)
            .is_some_and(|n| n == "saving");
    if !fine {
        document.forget(&path);
        return Err(FileProblem::Failed);
    }
    let name = clean_name(answer.name.as_deref().unwrap_or(&file_name));
    Ok(Some((document, path, name)))
}

/// Where the core writes a file to share, in the cache's `share` folder, and its name.
pub fn share_place(file_name: &str) -> Result<(PathBuf, String), FileProblem> {
    let answer: Answer = files()?
        .ask(
            "place",
            serde_json::json!({ "name": clean_name(file_name) }),
        )
        .map_err(|_| FileProblem::Failed)?;
    if let Some(word) = answer.problem {
        return Err(problem(&word));
    }
    let path = PathBuf::from(answer.path.ok_or(FileProblem::Failed)?);
    let fine = path.is_absolute()
        && path
            .parent()
            .and_then(Path::parent)
            .and_then(Path::file_name)
            .is_some_and(|n| n == "share");
    if !fine {
        return Err(FileProblem::Failed);
    }
    let name = clean_name(answer.name.as_deref().unwrap_or(file_name));
    Ok((path, name))
}

/// Android's share sheet for a file written at a [`share_place`].
pub fn share(path: &Path) -> Result<(), FileProblem> {
    let name = path
        .file_name()
        .map(|n| n.to_string_lossy().into_owned())
        .unwrap_or_default();
    let answer: Answer = files()?
        .ask(
            "share",
            serde_json::json!({ "path": path.to_string_lossy(), "type": media_type_of(&name) }),
        )
        .map_err(|_| FileProblem::Failed)?;
    match answer.problem {
        Some(word) => Err(problem(&word)),
        None => Ok(()),
    }
}

/// Android's share sheet for a few words.
pub fn share_text(text: &str) -> Result<(), FileProblem> {
    let _: Answer = files()?
        .ask("shareText", serde_json::json!({ "text": text }))
        .map_err(|_| FileProblem::Failed)?;
    Ok(())
}

/// What putting a screenshot in the Gallery came to.
pub enum ToGallery {
    Saved,
    /// Android 8 and 9: share it instead.
    Share,
}

/// A screenshot of the app's own storage into the phone's Gallery (Android 10 and newer).
pub fn gallery(path: &Path, name: &str) -> Result<ToGallery, FileProblem> {
    #[derive(Deserialize)]
    struct GalleryAnswer {
        #[serde(default)]
        saved: bool,
        #[serde(default)]
        share: bool,
        #[serde(default)]
        problem: Option<String>,
    }
    let answer: GalleryAnswer = files()?
        .ask(
            "gallery",
            serde_json::json!({ "path": path.to_string_lossy(), "name": clean_name(name) }),
        )
        .map_err(|_| FileProblem::Failed)?;
    if let Some(word) = answer.problem {
        return Err(problem(&word));
    }
    if answer.share {
        Ok(ToGallery::Share)
    } else if answer.saved {
        Ok(ToGallery::Saved)
    } else {
        Err(FileProblem::Failed)
    }
}

/// The file another app opened in the launcher last, once: its copy in the cache's
/// `opened` folder, or why it could not be copied.
pub fn opened() -> Option<Result<PathBuf, FileProblem>> {
    let answer: Answer = files().ok()?.ask("opened", serde_json::json!({})).ok()?;
    if let Some(word) = answer.problem {
        return Some(Err(problem(&word)));
    }
    let path = PathBuf::from(answer.path?);
    let fine = path.is_absolute()
        && !path
            .components()
            .any(|c| matches!(c, std::path::Component::ParentDir))
        && path
            .parent()
            .and_then(Path::parent)
            .and_then(Path::file_name)
            .is_some_and(|n| n == "opened")
        && path.is_file();
    Some(if fine {
        Ok(path)
    } else {
        Err(FileProblem::Failed)
    })
}

/// Outcome of asking Android to open an exposed game or world folder via SAF.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum FolderOpenStatus {
    /// Android's file manager opened the folder directly.
    Opened,
    /// The SAF DocumentsProvider is active, but the device's firmware refused to
    /// launch the file manager directly: the UI should show the guided fallback sheet.
    Fallback,
}

/// Opens an exposed game or world folder in Android's file manager through
/// `LauncherDocumentsProvider`.
pub fn open_folder(path: &Path) -> Result<FolderOpenStatus, FileProblem> {
    #[derive(Deserialize)]
    struct OpenFolderAnswer {
        #[serde(default)]
        status: Option<String>,
    }
    let answer: OpenFolderAnswer = files()?
        .ask(
            "openFolder",
            serde_json::json!({ "path": path.to_string_lossy() }),
        )
        .map_err(|_| FileProblem::Failed)?;
    match answer.status.as_deref() {
        Some("opened") => Ok(FolderOpenStatus::Opened),
        Some("fallback") => Ok(FolderOpenStatus::Fallback),
        _ => Err(FileProblem::Failed),
    }
}

/// Asks Android to make `bytes` free on the launcher's storage by clearing other apps'
/// caches it may clear. The free bytes after, or `None` when Android said nothing.
pub fn make_room(bytes: u64) -> Option<u64> {
    #[derive(Deserialize)]
    struct Room {
        #[serde(default)]
        free: Option<u64>,
    }
    let answer: Room = files()
        .ok()?
        .ask("allocate", serde_json::json!({ "bytes": bytes }))
        .ok()?;
    answer.free
}

/// Android's own "Free up space" screen. True when a screen opened.
pub fn open_storage() -> bool {
    #[derive(Deserialize)]
    struct Opened {
        #[serde(default)]
        opened: bool,
    }
    files()
        .ok()
        .and_then(|f| f.ask::<Opened>("storage", serde_json::json!({})).ok())
        .is_some_and(|a| a.opened)
}
