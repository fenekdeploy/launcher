//! "Duplicate" an installation: a second, independent installation
//! beside it with the same version, loader, mods and settings, and its worlds
//! and screenshots when the player ticks them.
//!
//! - The duplicate is built in `instances/.copying-<id>` and becomes
//!   `instances/<id>` in one rename, so a stop, an error or a crash never
//!   leaves half an installation in the list. What a crash leaves is removed
//!   at the next start.
//! - The game folder is copied file by file. Catalog files in `mods/`,
//!   `resourcepacks/` and `shaderpacks/` are hard links (the game only reads
//!   them, and an update puts a new file in place instead of writing into the
//!   old one), so they take no room; where the disk cannot link they are
//!   copied. Symbolic links are never followed nor copied, the walk is bounded
//!   in files and depth, and nothing is written outside the new folder.
//! - Beside the game folder only the installation's own settings files come
//!   along. Its runs, logs, crash reports, mod rollbacks, unfinished crash
//!   search, publish and import records stay with the original.
//! - The record gets a new id and creation time, and leaves out what belongs
//!   to the original's history or links: last game, its results and frames, a
//!   room of worlds with friends, a catalog server's build, a pack published
//! by the player and a pack followed by a friend's code.

use std::fs;
use std::io::{Read, Write};
use std::path::{Path, PathBuf};
use std::time::{Duration, Instant};

use chrono::Utc;
use serde::{Deserialize, Serialize};

use crate::download::CancelToken;
use crate::error::{ErrorCode, LauncherError, LauncherResult};
use crate::state::AppState;
use crate::state::dto::InstanceSummary;
use crate::storage::models::{InstallLock, InstanceFile, OperationKind};
use crate::storage::paths::{DataRoot, InstanceId};

/// Folders of duplicates being built; what one left behind goes at the next start.
pub const STAGING_PREFIX: &str = ".copying-";
/// Most files a duplicate copies, and how deep its folders go.
const MAX_FILES: u64 = 500_000;
const MAX_DEPTH: usize = 48;
/// Files above this size are copied in pieces, so Stop works inside them.
const PIECE_ABOVE: u64 = 64 * 1024 * 1024;
const PIECE: usize = 1024 * 1024;
/// How often progress is told.
const TELL_EVERY: Duration = Duration::from_millis(200);

/// Files beside `game/` that belong to the installation's settings.
const OWN_FILES: &[&str] = &[
    crate::icons::PICTURE_FILE,
    "mood.json",
    "game-servers.json",
    "game-settings.json",
    "gamepad-settings.json",
    "gamepad.own",
    "options.own.txt",
    "keys.json",
];
/// Folders of the game folder never copied: they say what happened in the
/// original, not what it is.
const SKIPPED_GAME_FOLDERS: &[&str] = &["logs", "crash-reports", "debug"];
/// Folders whose catalog files are linked.
pub(crate) const LINKED_FOLDERS: &[&str] = &["mods", "resourcepacks", "shaderpacks"];
/// Names of unfinished downloads and moves.
const INCOMING: &str = ".incoming-";

/// What the dialog shows before the player duplicates.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct DuplicatePreview {
    pub worlds: u64,
    pub world_bytes: u64,
    pub screenshots: u64,
    pub screenshot_bytes: u64,
    /// Bytes copied whatever is ticked: settings, configs and the player's own files.
    pub other_bytes: u64,
    /// Bytes of catalog files that are linked instead of copied.
    pub linked_bytes: u64,
    /// Free bytes on the disk of the launcher's data, when known.
    pub free_bytes: Option<u64>,
}

/// What comes along besides the installation itself, and whether the duplicate
/// is selected once made ("First on a duplicate" keeps the original selected while
/// it updates the duplicate).
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct Choice {
    pub worlds: bool,
    pub screenshots: bool,
    pub select: bool,
}

/// Progress of a duplicate, as `instances://duplicate`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Progress {
    pub instance_id: String,
    /// `copying`, `done`, `cancelled` or `failed`.
    pub phase: &'static str,
    pub bytes: u64,
    pub total_bytes: u64,
    pub files: u64,
    pub total_files: u64,
}

/// The event that carries [`Progress`].
pub const PROGRESS_EVENT: &str = "instances://duplicate";

/// How one file goes into the duplicate.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Way {
    Link,
    Copy,
}

/// One entry of the plan, relative to the game folder.
#[derive(Debug, Clone)]
struct Entry {
    relative: PathBuf,
    dir: bool,
    size: u64,
    way: Way,
    part: Part,
}

/// Which line of the dialog a file counts in.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Part {
    World,
    Screenshot,
    Other,
}

/// The files of a game folder, in walking order (a folder before its files).
#[derive(Debug, Default)]
struct Plan {
    entries: Vec<Entry>,
    /// Symbolic links and names that are not text, left out.
    skipped: u64,
}

impl Plan {
    fn files(&self) -> u64 {
        self.entries.iter().filter(|e| !e.dir).count() as u64
    }

    /// Bytes that are written (linked files take none). Sizes the game set (a sparse
    /// file near the largest size) never wrap the sum below what the disk must hold: it
    /// stops at `u64::MAX`, which no free space check passes.
    fn bytes(&self) -> u64 {
        self.entries
            .iter()
            .filter(|e| !e.dir && e.way == Way::Copy)
            .try_fold(0u64, |sum, e| sum.checked_add(e.size))
            .unwrap_or(u64::MAX)
    }
}

fn too_many() -> LauncherError {
    LauncherError::invalid_input("This installation has too many files to duplicate.")
}

/// The catalog files of an installation, relative to its game folder, as its
/// `content.lock.json` names them: these are linked.
fn catalog_files(root: &DataRoot, id: InstanceId) -> std::collections::HashSet<String> {
    let lock = crate::mods::content::load_lock(root, id);
    let items = lock.items.iter().map(|i| i.path.as_str());
    let pack = lock
        .pack
        .iter()
        .flat_map(|p| p.files.iter())
        .map(|e| e.path.as_str());
    items
        .chain(pack)
        .filter(|p| crate::mods::depot::shareable(p))
        .flat_map(|p| [p.to_owned(), format!("{p}.disabled")])
        .collect()
}

/// Whether a top-level folder of the game folder is left out.
fn left_out(name: &str, choice: Choice) -> bool {
    SKIPPED_GAME_FOLDERS.contains(&name)
        || (name == "saves" && !choice.worlds)
        || (name == "screenshots" && !choice.screenshots)
}

/// Walks the game folder: every file and folder, never through a link.
fn plan(
    game: &Path,
    linked: &std::collections::HashSet<String>,
    choice: Choice,
) -> LauncherResult<Plan> {
    let mut plan = Plan::default();
    let mut stack: Vec<(PathBuf, usize)> = vec![(PathBuf::new(), 0)];
    while let Some((relative, depth)) = stack.pop() {
        let dir = game.join(&relative);
        let entries = match fs::read_dir(&dir) {
            Ok(entries) => entries,
            Err(e) if e.kind() == std::io::ErrorKind::NotFound && depth == 0 => return Ok(plan),
            Err(e) => {
                return Err(LauncherError::from_io(
                    &e,
                    "Reading the installation's folder",
                ));
            }
        };
        let mut found: Vec<_> = entries.filter_map(Result::ok).collect();
        // A stable order, so progress and tests see the same walk.
        found.sort_by_key(fs::DirEntry::file_name);
        for entry in found {
            let Some(name) = entry.file_name().to_str().map(str::to_owned) else {
                plan.skipped += 1;
                continue;
            };
            if name.starts_with(INCOMING) || name.starts_with(".tmp") {
                continue;
            }
            if depth == 0 && left_out(&name, choice) {
                continue;
            }
            // `DirEntry::file_type` does not follow links.
            let Ok(kind) = entry.file_type() else {
                plan.skipped += 1;
                continue;
            };
            let path = relative.join(&name);
            let top = path
                .components()
                .next()
                .and_then(|c| c.as_os_str().to_str())
                .unwrap_or_default()
                .to_owned();
            let part = match top.as_str() {
                "saves" => Part::World,
                "screenshots" => Part::Screenshot,
                _ => Part::Other,
            };
            if kind.is_dir() {
                if depth + 1 > MAX_DEPTH {
                    return Err(LauncherError::invalid_input(
                        "This installation’s folders are nested too deep to duplicate.",
                    ));
                }
                plan.entries.push(Entry {
                    relative: path.clone(),
                    dir: true,
                    size: 0,
                    way: Way::Copy,
                    part,
                });
                stack.push((path, depth + 1));
            } else if kind.is_file() {
                let size = entry.metadata().map_or(0, |m| m.len());
                let slashed = path
                    .components()
                    .filter_map(|c| c.as_os_str().to_str())
                    .collect::<Vec<_>>()
                    .join("/");
                // Where the sandbox cannot keep a game from writing a linked file,
                // everything is copied (`sandbox::LINKS_SHARED`).
                let way = if crate::sandbox::LINKS_SHARED
                    && depth == 1
                    && LINKED_FOLDERS.contains(&top.as_str())
                    && linked.contains(&slashed)
                {
                    Way::Link
                } else {
                    Way::Copy
                };
                plan.entries.push(Entry {
                    relative: path,
                    dir: false,
                    size,
                    way,
                    part,
                });
            } else {
                // A symbolic link, a junction or anything else that is not a
                // plain file or folder.
                plan.skipped += 1;
            }
            if plan.entries.len() as u64 > MAX_FILES {
                return Err(too_many());
            }
        }
    }
    Ok(plan)
}

/// What duplicating an installation takes, for the dialog.
pub fn preview(state: &AppState, id: InstanceId) -> LauncherResult<DuplicatePreview> {
    let root = state.require_data_root()?;
    state.require_instance(id)?;
    let everything = Choice {
        worlds: true,
        screenshots: true,
        select: false,
    };
    let plan = plan(&root.game_dir(id), &catalog_files(&root, id), everything)?;
    let mut found = DuplicatePreview {
        free_bytes: crate::download::available_space(&root.instances_dir())
            .or_else(|| crate::download::available_space(root.path())),
        ..DuplicatePreview::default()
    };
    for entry in &plan.entries {
        match (entry.part, entry.dir, entry.way) {
            // A world is a folder with a `level.dat` right inside `saves`.
            (Part::World, true, _) if entry.relative.components().count() == 2 => {
                if root
                    .game_dir(id)
                    .join(&entry.relative)
                    .join("level.dat")
                    .is_file()
                {
                    found.worlds += 1;
                }
            }
            (_, true, _) => {}
            (Part::World, false, _) => {
                found.world_bytes = found.world_bytes.saturating_add(entry.size);
            }
            (Part::Screenshot, false, _) => {
                found.screenshots += 1;
                found.screenshot_bytes = found.screenshot_bytes.saturating_add(entry.size);
            }
            (Part::Other, false, Way::Link) => {
                found.linked_bytes = found.linked_bytes.saturating_add(entry.size);
            }
            (Part::Other, false, Way::Copy) => {
                found.other_bytes = found.other_bytes.saturating_add(entry.size);
            }
        }
    }
    found.other_bytes = found
        .other_bytes
        .saturating_add(own_bytes(&root.instance_dir(id)));
    Ok(found)
}

/// Bytes of the settings files beside the game folder.
fn own_bytes(dir: &Path) -> u64 {
    OWN_FILES
        .iter()
        .chain(["content.lock.json", "install.lock.json"].iter())
        .filter_map(|name| fs::symlink_metadata(dir.join(name)).ok())
        .filter(fs::Metadata::is_file)
        .fold(0u64, |sum, m| sum.saturating_add(m.len()))
}

/// The new installation's record, from the original's.
fn record(original: &InstanceFile, id: InstanceId, name: String) -> InstanceFile {
    let mut copy = original.clone();
    copy.id = id;
    copy.display_name = name;
    copy.created_at = Utc::now();
    copy.last_played_at = None;
    // The original's hours stay its own: a copy never counts them twice.
    copy.played_seconds = 0;
    copy.last_result = None;
    copy.frames = None;
    copy.world_room = None;
    copy.server_build = None;
    copy
}

/// Whether the name `path` is the open file `file`, not a link or another file.
fn same_file(file: &fs::File, path: &Path) -> bool {
    let (Ok(opened), Ok(named)) = (file.metadata(), fs::symlink_metadata(path)) else {
        return false;
    };
    #[cfg(unix)]
    {
        use std::os::unix::fs::MetadataExt;
        opened.dev() == named.dev() && opened.ino() == named.ino() && named.is_file()
    }
    #[cfg(not(unix))]
    {
        named.is_file() && opened.len() == named.len()
    }
}

/// Copies one file, in pieces when it is large, checking Stop between them.
fn copy_file(
    source: fs::File,
    to: &Path,
    size: u64,
    cancel: &CancelToken,
    done: &mut dyn FnMut(u64),
) -> LauncherResult<()> {
    let mut source = source.take(size);
    let mut target = fs::OpenOptions::new()
        .write(true)
        .create_new(true)
        .open(to)
        .map_err(|e| LauncherError::from_io(&e, "Copying a file of the installation"))?;
    if size <= PIECE_ABOVE {
        // The system's own copy between the two files where it has one.
        std::io::copy(&mut source, &mut target)
            .map_err(|e| LauncherError::from_io(&e, "Copying a file of the installation"))?;
        done(size);
        return Ok(());
    }
    let mut buffer = vec![0u8; PIECE];
    loop {
        if cancel.is_cancelled() {
            return Err(cancelled());
        }
        let read = source
            .read(&mut buffer)
            .map_err(|e| LauncherError::from_io(&e, "Reading a file of the installation"))?;
        if read == 0 {
            break;
        }
        target
            .write_all(&buffer[..read])
            .map_err(|e| LauncherError::from_io(&e, "Copying a file of the installation"))?;
        done(read as u64);
    }
    target
        .flush()
        .map_err(|e| LauncherError::from_io(&e, "Copying a file of the installation"))
}

fn cancelled() -> LauncherError {
    LauncherError::new(ErrorCode::OperationCancelled, "Duplicating stopped.")
}

/// Builds the duplicate's folder at `staging`: the game folder by the plan, the
/// settings files, the install lock and the content lock for the new id.
fn build(
    root: &DataRoot,
    original: &InstanceFile,
    copy: &InstanceFile,
    staging: &Path,
    plan: &Plan,
    cancel: &CancelToken,
    tell: &mut dyn FnMut(u64, u64),
) -> LauncherResult<()> {
    let from_dir = root.instance_dir(original.id);
    let game_from = root.game_dir(original.id);
    let game_to = staging.join("game");
    fs::create_dir_all(&game_to)
        .map_err(|e| LauncherError::from_io(&e, "Creating the installation folder"))?;
    let (mut bytes, mut files) = (0u64, 0u64);
    let mut last = Instant::now();
    for entry in &plan.entries {
        if cancel.is_cancelled() {
            return Err(cancelled());
        }
        let to = game_to.join(&entry.relative);
        // The plan holds only normal names, but nothing goes outside the new folder.
        if !crate::storage::paths::is_within(&game_to, &to) {
            return Err(LauncherError::invalid_input(
                "One of the file names in this installation isn’t allowed.",
            ));
        }
        if entry.dir {
            fs::create_dir_all(&to)
                .map_err(|e| LauncherError::from_io(&e, "Creating the installation folder"))?;
            continue;
        }
        let from = game_from.join(&entry.relative);
        // Changed into a link since the walk, on the way or itself: left out, and what
        // is copied is the file opened, never more of it than the walk saw.
        // A file that can't be read stops the copy: never a copy short of it.
        let source = match crate::storage::plain::open(&game_from, &entry.relative) {
            Ok(Some(source)) => source,
            Ok(None) => continue,
            Err(e) if crate::storage::plain::not_plain(&e) => continue,
            Err(e) => {
                return Err(LauncherError::from_io(
                    &e,
                    "Reading a file of the installation",
                ));
            }
        };
        // `link` makes a name for whatever is there by then: kept only when that is
        // the very file opened.
        let linked = entry.way == Way::Link
            && fs::hard_link(&from, &to).is_ok()
            && (same_file(&source, &to) || {
                let _ = fs::remove_file(&to);
                false
            });
        if !linked {
            let mut add = |n: u64| {
                bytes += n;
                if last.elapsed() >= TELL_EVERY {
                    last = Instant::now();
                    tell(bytes, files);
                }
            };
            copy_file(source, &to, entry.size, cancel, &mut add)?;
        }
        files += 1;
        if last.elapsed() >= TELL_EVERY {
            last = Instant::now();
            tell(bytes, files);
        }
    }
    let copy_own = |from: &Path, to: &Path| {
        fs::copy(from, to)
            .map(|_| ())
            .map_err(|e| LauncherError::from_io(&e, "Copying the installation's settings"))
    };
    for name in OWN_FILES {
        let from = from_dir.join(name);
        match fs::symlink_metadata(&from) {
            Ok(meta) if meta.is_file() => copy_own(&from, &staging.join(name))?,
            // A folder of plain files (`gamepad.own`): its files, never a link.
            Ok(meta) if meta.is_dir() => {
                let to = staging.join(name);
                fs::create_dir_all(&to).map_err(|e| {
                    LauncherError::from_io(&e, "Copying the installation's settings")
                })?;
                for entry in fs::read_dir(&from).into_iter().flatten().flatten() {
                    if entry.file_type().is_ok_and(|t| t.is_file()) {
                        copy_own(&entry.path(), &to.join(entry.file_name()))?;
                    }
                }
            }
            _ => {}
        }
    }
    // The player's own jar mods, each checked by its name's sum on start.
    if !copy.jar_mods.is_empty() {
        let jar_to = staging.join(crate::jar_mods::FOLDER);
        fs::create_dir_all(&jar_to)
            .map_err(|e| LauncherError::from_io(&e, "Copying the jar mods"))?;
        for item in &copy.jar_mods {
            let from = crate::jar_mods::file_path(root, original.id, &item.sha1);
            if fs::symlink_metadata(&from).is_ok_and(|m| m.is_file()) {
                fs::copy(&from, jar_to.join(format!("{}.jar", item.sha1.as_str())))
                    .map_err(|e| LauncherError::from_io(&e, "Copying the jar mods"))?;
            }
        }
    }
    // The catalog's record: what the player published and the friend's code
    // stay with the original.
    let mut content = crate::mods::content::load_lock(root, original.id);
    content.published = None;
    if let Some(pack) = content.pack.as_mut() {
        pack.share = None;
        pack.auto_update = false;
        pack.declined = None;
        pack.unfollowed = false;
        pack.listed = None;
    }
    if from_dir.join("content.lock.json").is_file() {
        crate::storage::document::save(&staging.join("content.lock.json"), &content, None)
            .map_err(|e| LauncherError::from_io(&e, "Saving the list of installed content"))?;
    }
    // The install lock names its installation: the duplicate's names the new one,
    // so it is ready to play without a new install.
    let lock_path = root.install_lock(original.id);
    if let Ok(crate::storage::document::Loaded::Valid(mut lock)) =
        crate::storage::document::load_limited::<InstallLock>(
            &lock_path,
            None,
            crate::storage::document::MAX_LARGE_DOCUMENT_BYTES,
        )
        && lock.instance_id == original.id
    {
        lock.instance_id = copy.id;
        crate::storage::document::save(&staging.join("install.lock.json"), &lock, None)
            .map_err(|e| LauncherError::from_io(&e, "Saving the installation"))?;
    }
    crate::storage::document::save(&staging.join("instance.json"), copy, None)
        .map_err(|e| LauncherError::from_io(&e, "Saving the installation"))?;
    tell(bytes, files);
    Ok(())
}

/// Duplicates an installation under the activity permit: the new installation,
/// selected when the choice says so. The caller holds the original's content claim, whose token stops it.
pub fn run(
    state: &AppState,
    original_id: InstanceId,
    name: &str,
    choice: Choice,
    cancel: &CancelToken,
    emit: &dyn Fn(Progress),
) -> LauncherResult<InstanceSummary> {
    let name = crate::validation::validate_display_name(name)?;
    let root = state.require_data_root()?;
    let original = state.require_instance(original_id)?;
    let operation = uuid::Uuid::new_v4().to_string();
    let permit =
        state
            .activity()
            .try_acquire(OperationKind::Duplicate, Some(original_id), operation)?;
    state.announce_runs();
    let console = state.console();
    let tell = |phase, bytes, total_bytes, files, total_files| {
        emit(Progress {
            instance_id: original_id.to_string(),
            phase,
            bytes,
            total_bytes,
            files,
            total_files,
        });
    };
    let result = (|| {
        let plan = plan(
            &root.game_dir(original_id),
            &catalog_files(&root, original_id),
            choice,
        )?;
        let (total_bytes, total_files) = (plan.bytes(), plan.files());
        crate::worlds::safety::ensure_space(&root.instances_dir(), total_bytes)?;
        console.info(format!(
            "Duplicating \"{}\": {} files, {}{}",
            original.display_name,
            total_files,
            crate::state::mib(total_bytes),
            if choice.worlds { ", with worlds" } else { "" }
        ));
        if plan.skipped > 0 {
            console.warn(format!(
                "{} symbolic links or unreadable names are not duplicated",
                plan.skipped
            ));
        }
        tell("copying", 0, total_bytes, 0, total_files);
        let id = InstanceId::generate();
        let copy = record(&original, id, name);
        let staging = root.instances_dir().join(format!("{STAGING_PREFIX}{id}"));
        let built = build(
            &root,
            &original,
            &copy,
            &staging,
            &plan,
            cancel,
            &mut |bytes, files| {
                tell("copying", bytes, total_bytes, files, total_files);
            },
        )
        .and_then(|()| {
            if cancel.is_cancelled() {
                Err(cancelled())
            } else {
                state.add_duplicate(copy, &staging, choice.select)
            }
        });
        if built.is_err() {
            let _ = fs::remove_dir_all(&staging);
        }
        built.map(|summary| (summary, total_bytes, total_files))
    })();
    drop(permit);
    state.announce_runs();
    match &result {
        Ok((summary, bytes, files)) => {
            console.info(format!(
                "Duplicated \"{}\" as \"{}\"",
                original.display_name, summary.display_name
            ));
            tell("done", *bytes, *bytes, *files, *files);
            use crate::stats::{DuplicateStep, duplicate};
            duplicate(
                state,
                if choice.select {
                    DuplicateStep::Made
                } else {
                    DuplicateStep::FirstUpdate
                },
            );
            if choice.worlds {
                duplicate(state, DuplicateStep::Worlds);
            }
            if choice.screenshots {
                duplicate(state, DuplicateStep::Screenshots);
            }
        }
        Err(error) if error.code == ErrorCode::OperationCancelled => {
            console.info("Duplicating was stopped; nothing was kept");
            tell("cancelled", 0, 0, 0, 0);
            crate::stats::duplicate(state, crate::stats::DuplicateStep::Stopped);
        }
        Err(error) => {
            console.warn(format!("Duplicating failed: {}", error.message));
            tell("failed", 0, 0, 0, 0);
        }
    }
    result.map(|(summary, _, _)| summary)
}

#[cfg(test)]
mod tests;
