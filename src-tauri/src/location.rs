//! Where the launcher keeps its data.
//!
//! In order of precedence:
//!
//! 1. **Portable mode:** a file named [`PORTABLE_MARKER`] next to the launcher
//!    (next to the `.app` on macOS, next to the AppImage on Linux) keeps all data in
//!    [`PORTABLE_DATA_DIR`] beside it, so the folder can move to another computer.
//! 2. **Chosen folder:** [`POINTER_FILE`] in the per-user configuration directory
//!    names a folder the user picked in Settings.
//! 3. **Default:** the per-user application data directory, or, when its path
//!    isn't plain letters Java surely takes (a user folder with other letters or a `!`),
//!    the player's own folder under ProgramData ([`default_folder`]).
//!
//! Moving to another folder copies the data while nothing else runs, then records
//! the new folder; the launcher uses it from its next start. The old folder is
//! kept until the user deletes it.

use std::fs;
use std::path::{Path, PathBuf};

use serde::{Deserialize, Serialize};

use crate::error::{ErrorCode, LauncherError, LauncherResult};
use crate::storage::atomic;
use crate::storage::document::SCHEMA_VERSION;
use crate::storage::paths::DataRoot;

/// File next to the launcher that turns on portable mode.
pub const PORTABLE_MARKER: &str = "portable.txt";
/// Data folder of portable mode, beside the marker.
pub const PORTABLE_DATA_DIR: &str = "launcher-data";
/// Names the chosen data folder; lives in the per-user configuration directory.
pub const POINTER_FILE: &str = "data-location.json";
/// The launcher's one folder on a computer, under the system's per-user local
/// data folder: `%LOCALAPPDATA%\FenekData`, `~/Library/Application Support/FenekData`,
/// `~/.local/share/FenekData`. Tauri's app folders all point here ([`app_folders`]), so it
/// holds the default data, the pointer, the installer's choices, logs and the window's
/// cache; the Windows installer names it too (`crates/setup`, `OWN_FOLDER`).
pub const OWN_FOLDER: &str = "FenekData";
/// Our folder inside one of the player's own; the Windows installer makes the same one
/// (`crates/setup`, `SUBFOLDER`).
const DATA_SUBFOLDER: &str = "FenekLauncher";

/// Tauri's app folders, set to [`OWN_FOLDER`] on a computer: config, data and local data
/// are the folder itself, the cache and logs its `caches` and `logs`. A phone keeps the
/// app's own folders.
pub fn app_folders() -> tauri::utils::config::AppDirectoriesOverride {
    #[cfg(all(desktop, feature = "fulltest"))]
    if let Some(home) = crate::lifecycle::fulltest::home() {
        return tauri::utils::config::AppDirectoriesOverride::Root(home);
    }
    tauri::utils::config::AppDirectoriesOverride::Root(PathBuf::from("$LOCALDATA").join(OWN_FOLDER))
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum LocationMode {
    Default,
    Custom,
    Portable,
}

/// The data folder in use and how it was chosen.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct DataLocation {
    pub mode: LocationMode,
    pub path: PathBuf,
    /// The default folder.
    pub default_path: PathBuf,
    /// The default folder is the player's own one under ProgramData, because Java can't
    /// take the per-user folder's path ([`default_folder`]).
    pub default_for_java: bool,
    /// Where portable mode keeps its data (beside the launcher), if known.
    pub portable_path: Option<PathBuf>,
    /// A move recorded this session; the launcher uses it from its next start.
    pub pending_path: Option<PathBuf>,
    /// The pending folder already held launcher data, which is used as it is.
    #[serde(default)]
    pub pending_reused: bool,
}

/// What a new data folder holds.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum TargetState {
    /// Empty or missing: the data is copied there.
    Empty,
    /// Launcher data from before: the launcher switches to it without copying.
    LauncherData,
}

pub(crate) use data_place::holds_launcher_data;

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
struct Pointer {
    schema_version: u64,
    path: PathBuf,
}

/// The folder that holds the launcher and, in portable mode, its marker.
pub fn launcher_folder() -> Option<PathBuf> {
    // An AppImage runs from a temporary mount; the image file itself is the
    // launcher the user sees.
    if let Some(image) = std::env::var_os("APPIMAGE") {
        return PathBuf::from(image).parent().map(Path::to_path_buf);
    }
    let exe = std::env::current_exe().ok()?;
    let dir = exe.parent()?;
    // macOS: Name.app/Contents/MacOS/launcher → the folder holding Name.app.
    if dir.ends_with("Contents/MacOS")
        && let Some(bundle) = dir.parent().and_then(Path::parent)
        && bundle.extension().is_some_and(|e| e == "app")
    {
        return bundle.parent().map(Path::to_path_buf);
    }
    Some(dir.to_path_buf())
}

/// The default data folder: `per_user`, or, when its path isn't plain letters, the
/// player's own folder under ProgramData (`data_place::default_place`, Windows), which
/// the installer picks the same way; and whether it is that one.
pub fn default_folder(per_user: PathBuf) -> (PathBuf, bool) {
    #[cfg(windows)]
    if let Some(place) = std::env::var_os("ProgramData")
        .map(PathBuf::from)
        .and_then(|data| data_place::default_place(&data, &per_user))
    {
        return (place, true);
    }
    (per_user, false)
}

/// The fresh folder beside the default one, `<default>-<n>`, that "Move to a safe place"
/// takes when the default holds data from before.
pub fn beside_default(default: &Path) -> impl Iterator<Item = PathBuf> + '_ {
    let name = default
        .file_name()
        .map(|n| n.to_string_lossy().into_owned())
        .unwrap_or_else(|| "launcher".to_owned());
    default.parent().into_iter().flat_map(move |parent| {
        (2..=9).map({
            let name = name.clone();
            move |n| parent.join(format!("{name}-{n}"))
        })
    })
}

/// Whether `path` is a folder the launcher itself picked under ProgramData: the default
/// one, or one [`beside_default`].
fn picked_for_java(location: &DataLocation, path: &Path) -> bool {
    location.default_for_java
        && (path == location.default_path
            || beside_default(&location.default_path).any(|p| p == path))
}

/// Makes a folder the launcher picked under ProgramData the player's alone before it is used or
/// copied to ([`default_folder`]; Windows): another account of the computer may write in
/// ProgramData, so the folder is refused when another account made it, and closed to
/// every other account otherwise.
pub fn prepare(location: &DataLocation, path: &Path) -> LauncherResult<()> {
    if !picked_for_java(location, path) {
        return Ok(());
    }
    #[cfg(windows)]
    if let Err(code) = game_sandbox::windows::own_folder(path) {
        // A folder beside the default that launchers before 1.2.9 moved the data to has
        // no mark: it is this player's and closed by now, and their games stay.
        let from_before = code == 16
            && path == location.path
            && path != location.default_path
            && holds_launcher_data(path);
        if !from_before {
            return Err(LauncherError::new(
                ErrorCode::UnsupportedDataPath,
                "The launcher’s data folder isn’t available.",
            )
            .with_detail("code", code.to_string()));
        }
    }
    Ok(())
}

/// Whether [`prepare`]'s refusal (`own_folder`'s code) means the place under ProgramData
/// was never this player's: it couldn't be made (a computer that forbids it), can't be
/// opened, is a link, belongs to another account or holds things from before it was
/// closed. Anything else may be a passing failure of a folder with the player's data.
#[cfg(any(windows, test))]
fn never_ours(code: u32) -> bool {
    matches!(code, 10 | 11 | 12 | 14 | 16)
}

/// The location the launcher opens with: when the default place under ProgramData can't
/// be had, the per-user folder after all, so the launcher still opens. Games start from
/// there where Java takes its path; where it doesn't, the launch says why.
pub fn settle(location: DataLocation, per_user: &Path) -> DataLocation {
    #[cfg(windows)]
    if location.mode == LocationMode::Default
        && location.default_for_java
        && let Err(code) = game_sandbox::windows::own_folder(&location.path)
        && never_ours(code)
        && !holds_launcher_data(&location.path)
    {
        return back_to(location, per_user);
    }
    #[cfg(not(windows))]
    let _ = per_user;
    location
}

/// `location` with the per-user folder as its default and its data.
#[cfg(any(windows, test))]
fn back_to(location: DataLocation, per_user: &Path) -> DataLocation {
    DataLocation {
        path: per_user.to_path_buf(),
        default_path: per_user.to_path_buf(),
        default_for_java: false,
        ..location
    }
}

/// Resolves the data folder. `config_dir` holds the pointer file; `per_user` is the
/// per-user data directory, the default unless Java can't take it ([`default_folder`]).
pub fn resolve(launcher_dir: Option<&Path>, config_dir: &Path, per_user: PathBuf) -> DataLocation {
    let (default, default_for_java) = default_folder(per_user);
    let portable_path = launcher_dir.map(|d| d.join(PORTABLE_DATA_DIR));
    if let Some(dir) = launcher_dir
        && dir.join(PORTABLE_MARKER).is_file()
    {
        return DataLocation {
            mode: LocationMode::Portable,
            path: dir.join(PORTABLE_DATA_DIR),
            default_path: default,
            default_for_java,
            portable_path,
            pending_path: None,
            pending_reused: false,
        };
    }
    let chosen = fs::read(config_dir.join(POINTER_FILE))
        .ok()
        .and_then(|bytes| serde_json::from_slice::<Pointer>(&bytes).ok())
        .map(|p| p.path)
        .filter(|p| p.is_absolute());
    match chosen {
        Some(path) => DataLocation {
            mode: LocationMode::Custom,
            path,
            default_path: default,
            default_for_java,
            portable_path,
            pending_path: None,
            pending_reused: false,
        },
        None => DataLocation {
            mode: LocationMode::Default,
            path: default.clone(),
            default_path: default,
            default_for_java,
            portable_path,
            pending_path: None,
            pending_reused: false,
        },
    }
}

/// Whether a folder can receive a copy: missing, or empty (on Windows, but for the mark
/// [`prepare`] leaves in the default folder under ProgramData).
fn is_empty_or_missing(path: &Path) -> LauncherResult<bool> {
    #[cfg(windows)]
    let mark = |e: &fs::DirEntry| e.file_name() == game_sandbox::windows::OWN_FOLDER_MARK;
    #[cfg(not(windows))]
    let mark = |_: &fs::DirEntry| false;
    match fs::read_dir(path) {
        Ok(entries) => Ok(entries.filter_map(Result::ok).all(|e| mark(&e))),
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok(true),
        Err(e) => Err(LauncherError::from_io(&e, "Reading the new data folder")),
    }
}

/// Whether `path` is one of the player's own folders (`personal`), or holds one: it is
/// never the data folder itself for a new choice, and never erased whole.
pub fn holds_personal(path: &Path, personal: &[PathBuf]) -> bool {
    let real = |p: &Path| fs::canonicalize(p).unwrap_or_else(|_| p.to_path_buf());
    let path = real(path);
    personal.iter().any(|p| real(p).starts_with(&path))
}

/// Where the data goes when the player chose `target`: a folder of ours inside one of
/// their own folders (Documents, the desktop), as the Windows installer does, so that
/// removing the launcher later never takes their files. Launcher data already there is
/// used where it is.
pub fn apart_from_personal(target: PathBuf, personal: &[PathBuf]) -> PathBuf {
    if holds_personal(&target, personal) && !holds_launcher_data(&target) {
        target.join(DATA_SUBFOLDER)
    } else {
        target
    }
}

/// Checks a requested new data folder against the current one.
pub fn check_target(current: &Path, target: &Path) -> LauncherResult<(DataRoot, TargetState)> {
    if !target.is_absolute() {
        return Err(LauncherError::invalid_input("Enter a full folder path."));
    }
    let root = DataRoot::new(target.to_path_buf())?;
    if data_place::java_path_problem(target).is_some() {
        return Err(LauncherError::new(
            ErrorCode::UnsupportedPathEncoding,
            "Java can’t read this folder’s path, so games wouldn’t start from it. Choose a folder whose path has only Latin letters and digits, without “!”.",
        ));
    }
    let same = |a: &Path, b: &Path| {
        fs::canonicalize(a)
            .ok()
            .zip(fs::canonicalize(b).ok())
            .is_some_and(|(a, b)| a == b)
            || a == b
    };
    if same(current, target) {
        return Err(LauncherError::invalid_input(
            "The launcher already uses this folder.",
        ));
    }
    let current_real = fs::canonicalize(current).unwrap_or_else(|_| current.to_path_buf());
    let target_real = target
        .ancestors()
        .find_map(|a| fs::canonicalize(a).ok().map(|real| (a, real)))
        .map(|(a, real)| real.join(target.strip_prefix(a).unwrap_or(Path::new(""))))
        .unwrap_or_else(|| target.to_path_buf());
    if target_real.starts_with(&current_real) || current_real.starts_with(&target_real) {
        return Err(LauncherError::invalid_input(
            "The new folder can’t be inside the current data folder or contain it.",
        ));
    }
    // The launcher's own folder keeps the pointer, logs and the window's cache
    // after its data moved out and was freed: the data is copied back into it.
    let own_without_data = target.join(POINTER_FILE).is_file() && !holds_launcher_data(target);
    if own_without_data || is_empty_or_missing(target)? {
        Ok((root, TargetState::Empty))
    } else if holds_launcher_data(target) {
        Ok((root, TargetState::LauncherData))
    } else {
        Err(LauncherError::invalid_input(
            "Choose an empty folder, a folder that doesn’t exist yet, or one that already has launcher data in it.",
        ))
    }
}

/// Top-level entries of a data folder that are not copied: the single-instance
/// lock, job-owned download staging, and the record of an older folder a move left
/// (it is the folder being copied's own, never the copy's). In the launcher's own
/// folder on Windows also WebView2's profile, which stays there whatever the data
/// folder is: WebView2 holds files in it while the window is open, so copying them
/// failed every move out of the default folder. The pointer belongs to that folder too.
const NOT_COPIED: &[&str] = &[
    "locks",
    "downloads",
    crate::data_place::MOVED_FROM_FILE,
    "EBWebView",
    POINTER_FILE,
];

/// Copies one file, waiting a moment while another program holds it.
fn copy_file(from: &Path, to: &Path) -> LauncherResult<u64> {
    let started = std::time::Instant::now();
    let mut tries = 0;
    loop {
        match fs::copy(from, to) {
            Ok(bytes) => return Ok(bytes),
            Err(error) => match atomic::busy_pause(&error, started, tries) {
                Some(pause) => {
                    std::thread::sleep(pause);
                    tries += 1;
                }
                None => {
                    // The log then says which file it was and what the system answered.
                    let name = from.file_name().unwrap_or_default().to_string_lossy();
                    let failed = LauncherError::from_io(&error, "Copying launcher data")
                        .with_detail("file", name.into_owned());
                    return Err(match error.raw_os_error() {
                        Some(code) => failed.with_detail("osCode", code.to_string()),
                        None => failed,
                    });
                }
            },
        }
    }
}

/// Copies a data folder. Symbolic links are refused everywhere except internal
/// relative links inside `runtimes/` created when extracting managed Java runtimes.
pub fn copy_tree(from: &Path, to: &Path, progress: &dyn Fn(u64, u64)) -> LauncherResult<()> {
    let mut files = 0u64;
    let mut bytes = 0u64;
    copy_dir(from, to, true, None, &mut files, &mut bytes, progress)
}

/// [`copy_tree`] into a target that [`check_target`] found empty or the launcher's own
/// folder: when the copy fails, only what it made goes. The own folder's pointer,
/// logs and window profile from before stay, so the next start still finds the data
/// where it is (a target that did not exist goes whole).
pub fn copy_or_undo(from: &Path, to: &Path, progress: &dyn Fn(u64, u64)) -> LauncherResult<Made> {
    let made = Made::before(to);
    copy_tree(from, to, progress).inspect_err(|_| made.undo())?;
    Ok(made)
}

/// What [`copy_or_undo`] made in its target, to take back also when a later step of the
/// move fails: a full copy left behind would be taken for launcher data next time.
pub struct Made {
    to: PathBuf,
    existed: bool,
    before: std::collections::HashSet<std::ffi::OsString>,
}

impl Made {
    fn before(to: &Path) -> Self {
        Self {
            to: to.to_path_buf(),
            existed: to.is_dir(),
            before: fs::read_dir(to)
                .map(|entries| entries.flatten().map(|e| e.file_name()).collect())
                .unwrap_or_default(),
        }
    }

    /// Removes what the copy made; what was there before stays.
    pub fn undo(&self) {
        if !self.existed {
            let _ = fs::remove_dir_all(&self.to);
            return;
        }
        for entry in fs::read_dir(&self.to).into_iter().flatten().flatten() {
            if self.before.contains(&entry.file_name()) {
                continue;
            }
            let path = entry.path();
            let _ = match entry.file_type() {
                Ok(kind) if kind.is_dir() => fs::remove_dir_all(&path),
                _ => fs::remove_file(&path),
            };
        }
    }
}

#[cfg(unix)]
fn runtime_link_stays_inside(runtimes_root: &Path, link_path: &Path, target: &Path) -> bool {
    use std::path::Component;
    if target.is_absolute() {
        return false;
    }
    let Ok(rel_parent) = link_path
        .parent()
        .unwrap_or(runtimes_root)
        .strip_prefix(runtimes_root)
    else {
        return false;
    };
    let mut depth = 0usize;
    for comp in rel_parent.components() {
        match comp {
            Component::Normal(_) => depth += 1,
            Component::CurDir => {}
            _ => return false,
        }
    }
    for comp in target.components() {
        match comp {
            Component::Normal(_) => depth += 1,
            Component::CurDir => {}
            Component::ParentDir => {
                if depth == 0 {
                    return false;
                }
                depth -= 1;
            }
            Component::RootDir | Component::Prefix(_) => return false,
        }
    }
    true
}

#[cfg_attr(not(unix), allow(clippy::only_used_in_recursion))]
fn copy_dir(
    from: &Path,
    to: &Path,
    top: bool,
    runtimes_root: Option<&Path>,
    files: &mut u64,
    bytes: &mut u64,
    progress: &dyn Fn(u64, u64),
) -> LauncherResult<()> {
    fs::create_dir_all(to)
        .map_err(|e| LauncherError::from_io(&e, "Creating the new data folder"))?;
    for entry in
        fs::read_dir(from).map_err(|e| LauncherError::from_io(&e, "Reading the data folder"))?
    {
        let entry = entry.map_err(|e| LauncherError::from_io(&e, "Reading the data folder"))?;
        let name = entry.file_name();
        if top && NOT_COPIED.iter().any(|n| name == *n) {
            continue;
        }
        let kind = entry
            .file_type()
            .map_err(|e| LauncherError::from_io(&e, "Reading the data folder"))?;
        let src = entry.path();
        let target = to.join(&name);
        if kind.is_symlink() {
            #[cfg(unix)]
            if let Some(root) = runtimes_root {
                let link_target = fs::read_link(&src)
                    .map_err(|e| LauncherError::from_io(&e, "Reading the data folder"))?;
                if runtime_link_stays_inside(root, &src, &link_target) {
                    std::os::unix::fs::symlink(&link_target, &target)
                        .map_err(|e| LauncherError::from_io(&e, "Copying launcher data"))?;
                    *files += 1;
                    if files.is_multiple_of(500) {
                        progress(*files, *bytes);
                    }
                    continue;
                }
            }
            return Err(LauncherError::new(
                ErrorCode::UnsafeArchive,
                "The data folder contains a symbolic link, so the data wasn’t copied.",
            ));
        } else if kind.is_dir() {
            let child_runtimes = if top && name == "runtimes" {
                Some(src.as_path())
            } else {
                runtimes_root
            };
            copy_dir(&src, &target, false, child_runtimes, files, bytes, progress)?;
        } else {
            *bytes += copy_file(&src, &target)?;
            *files += 1;
            if files.is_multiple_of(500) {
                progress(*files, *bytes);
            }
        }
    }
    if top {
        progress(*files, *bytes);
    }
    Ok(())
}

/// Records the chosen folder for the next start; `None` returns to the default.
pub fn write_pointer(config_dir: &Path, path: Option<&Path>) -> LauncherResult<()> {
    let file = config_dir.join(POINTER_FILE);
    match path {
        None => match fs::remove_file(&file) {
            Err(e) if e.kind() != std::io::ErrorKind::NotFound => {
                Err(LauncherError::from_io(&e, "Saving the data folder choice"))
            }
            _ => Ok(()),
        },
        Some(path) => {
            fs::create_dir_all(config_dir)
                .map_err(|e| LauncherError::from_io(&e, "Saving the data folder choice"))?;
            let bytes = serde_json::to_vec_pretty(&Pointer {
                schema_version: SCHEMA_VERSION,
                path: path.to_path_buf(),
            })
            .map_err(|_| LauncherError::internal("Couldn’t save your data folder choice."))?;
            atomic::write(&file, &bytes)
                .map_err(|e| LauncherError::from_io(&e, "Saving the data folder choice"))
        }
    }
}

/// Turns on portable mode next to the launcher.
pub fn write_marker(launcher_dir: &Path, language: &str) -> LauncherResult<()> {
    fs::write(
        launcher_dir.join(PORTABLE_MARKER),
        crate::i18n::t(language, "files.portableMarker"),
    )
    .map_err(|e| LauncherError::from_io(&e, "Turning portable mode on"))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn portable_marker_wins_then_the_pointer_then_the_default() {
        let dir = tempfile::tempdir().unwrap();
        let (app, config) = (dir.path().join("app"), dir.path().join("config"));
        fs::create_dir_all(&app).unwrap();
        let default = dir.path().join("default");
        let found = resolve(Some(&app), &config, default.clone());
        assert_eq!(found.mode, LocationMode::Default);
        assert_eq!(found.path, default);

        let chosen = dir.path().join("games");
        write_pointer(&config, Some(&chosen)).unwrap();
        let found = resolve(Some(&app), &config, default.clone());
        assert_eq!((found.mode, found.path), (LocationMode::Custom, chosen));

        write_marker(&app, "en").unwrap();
        let found = resolve(Some(&app), &config, default.clone());
        assert_eq!(found.mode, LocationMode::Portable);
        assert_eq!(found.path, app.join(PORTABLE_DATA_DIR));

        fs::remove_file(app.join(PORTABLE_MARKER)).unwrap();
        write_pointer(&config, None).unwrap();
        assert_eq!(
            resolve(Some(&app), &config, default).mode,
            LocationMode::Default
        );
    }

    #[test]
    fn a_folder_java_cannot_read_is_refused_and_a_plain_default_stays() {
        let dir = tempfile::tempdir().unwrap();
        let err = check_target(&dir.path().join("now"), &dir.path().join("games!")).unwrap_err();
        assert_eq!(err.code, ErrorCode::UnsupportedPathEncoding);
        let plain = dir.path().join("FenekData");
        assert_eq!(default_folder(plain.clone()), (plain, false));
        // Only Windows has a place of its own for it; elsewhere the default stays.
        #[cfg(not(windows))]
        {
            let odd = dir.path().join("a!b");
            assert_eq!(default_folder(odd.clone()), (odd, false));
        }
    }

    #[test]
    fn a_place_that_was_never_ours_gives_way_to_the_per_user_folder() {
        assert!([10, 11, 12, 14, 16].into_iter().all(never_ours));
        // The player's own folder that failed for a moment is never left for an empty one.
        assert!(![1, 13, 15, 17].into_iter().any(never_ours));
        let dir = tempfile::tempdir().unwrap();
        let per_user = dir.path().join("per-user");
        let mut place = resolve(None, dir.path(), dir.path().join("place"));
        place.default_for_java = true;
        let back = back_to(place, &per_user);
        assert_eq!((&back.path, &back.default_path), (&per_user, &per_user));
        assert!(!back.default_for_java);
        assert_eq!(back.mode, LocationMode::Default);
    }

    /// A real folder another file stands in for: the launcher still gets a folder.
    #[cfg(windows)]
    #[test]
    fn a_place_that_cannot_be_made_is_settled() {
        let dir = tempfile::tempdir().unwrap();
        let mut place = resolve(None, dir.path(), dir.path().join("place"));
        place.default_for_java = true;
        fs::write(&place.path, b"a file").unwrap();
        let per_user = dir.path().join("per-user");
        assert_eq!(settle(place, &per_user).path, per_user);
    }

    #[test]
    fn a_relative_or_broken_pointer_means_the_default() {
        let dir = tempfile::tempdir().unwrap();
        fs::write(
            dir.path().join(POINTER_FILE),
            r#"{"schemaVersion":1,"path":"rel"}"#,
        )
        .unwrap();
        assert_eq!(
            resolve(None, dir.path(), dir.path().join("d")).mode,
            LocationMode::Default
        );
        fs::write(dir.path().join(POINTER_FILE), "garbage").unwrap();
        assert_eq!(
            resolve(None, dir.path(), dir.path().join("d")).mode,
            LocationMode::Default
        );
    }

    #[test]
    fn every_folder_picked_under_programdata_is_made_the_players() {
        let default = PathBuf::from("/data/FenekData-0123456789abcdef");
        let mut location = resolve(None, Path::new("/none"), default.clone());
        let beside: Vec<_> = beside_default(&default).collect();
        assert_eq!(beside.len(), 8);
        assert_eq!(beside[0], Path::new("/data/FenekData-0123456789abcdef-2"));
        location.default_for_java = true;
        assert!(picked_for_java(&location, &default));
        assert!(beside.iter().all(|p| picked_for_java(&location, p)));
        // A folder the player chose is theirs to share.
        assert!(!picked_for_java(&location, Path::new("/data/Games")));
        location.default_for_java = false;
        assert!(!picked_for_java(&location, &default) && !picked_for_java(&location, &beside[0]));
    }

    #[test]
    fn a_players_own_folder_gets_ours_inside() {
        let dir = tempfile::tempdir().unwrap();
        let home = dir.path().join("home");
        let documents = home.join("Documents");
        fs::create_dir_all(&documents).unwrap();
        let personal = [home.clone(), documents.clone(), home.join("Music")];
        let apart = |p: &Path| apart_from_personal(p.to_path_buf(), &personal);
        assert_eq!(apart(&documents), documents.join(DATA_SUBFOLDER));
        assert_eq!(apart(&home), home.join(DATA_SUBFOLDER));
        assert_eq!(apart(dir.path()), dir.path().join(DATA_SUBFOLDER));
        // A folder inside one is the player's choice as it is.
        assert_eq!(apart(&documents.join("Games")), documents.join("Games"));
        #[cfg(unix)]
        {
            let link = dir.path().join("link");
            std::os::unix::fs::symlink(&documents, &link).unwrap();
            assert_eq!(apart(&link), link.join(DATA_SUBFOLDER));
        }
        // Launcher data already there is switched to, not hidden behind a new folder.
        fs::create_dir_all(documents.join("instances")).unwrap();
        fs::write(documents.join("settings.json"), "{}").unwrap();
        assert_eq!(apart(&documents), documents);
    }

    #[test]
    fn targets_must_be_new_empty_and_apart() {
        let dir = tempfile::tempdir().unwrap();
        let current = dir.path().join("data");
        fs::create_dir_all(current.join("instances")).unwrap();
        assert!(check_target(&current, &current).is_err());
        assert!(check_target(&current, &current.join("instances").join("x")).is_err());
        assert!(check_target(&current.join("instances"), &current).is_err());
        assert!(check_target(&current, Path::new("relative")).is_err());
        let busy = dir.path().join("busy");
        fs::create_dir_all(&busy).unwrap();
        fs::write(busy.join("f"), "x").unwrap();
        assert!(check_target(&current, &busy).is_err());
        let state = |p: &Path| check_target(&current, p).unwrap().1;
        assert_eq!(state(&dir.path().join("new")), TargetState::Empty);
        let empty = dir.path().join("empty");
        fs::create_dir_all(&empty).unwrap();
        assert_eq!(state(&empty), TargetState::Empty);
        let earlier = dir.path().join("earlier");
        fs::create_dir_all(earlier.join("instances")).unwrap();
        fs::write(earlier.join("settings.json"), "{}").unwrap();
        assert_eq!(state(&earlier), TargetState::LauncherData);
    }

    #[test]
    fn copies_data_but_not_locks_or_staging() {
        let dir = tempfile::tempdir().unwrap();
        let (from, to) = (dir.path().join("from"), dir.path().join("to"));
        for (path, text) in [
            ("settings.json", "{}"),
            ("instances/a/instance.json", "{}"),
            ("shared/maven/x/y.jar", "jar"),
            ("locks/supervisor.lock", "lock"),
            ("downloads/job/part", "partial"),
            (crate::data_place::MOVED_FROM_FILE, r#"{"path":"/old"}"#),
            ("EBWebView/Default/Network/Cookies", "held by the window"),
            (POINTER_FILE, "{}"),
        ] {
            let file = from.join(path);
            fs::create_dir_all(file.parent().unwrap()).unwrap();
            fs::write(file, text).unwrap();
        }
        let seen = std::cell::Cell::new((0, 0));
        copy_tree(&from, &to, &|files, bytes| seen.set((files, bytes))).unwrap();
        assert_eq!(
            fs::read_to_string(to.join("shared/maven/x/y.jar")).unwrap(),
            "jar"
        );
        assert!(to.join("instances/a/instance.json").is_file());
        assert!(!to.join("locks").exists());
        assert!(!to.join("downloads").exists());
        assert!(!to.join("EBWebView").exists());
        assert!(!to.join(POINTER_FILE).exists());
        // The old folder's record of an even older copy is not the new folder's.
        assert!(!to.join(crate::data_place::MOVED_FROM_FILE).exists());
        assert_eq!(seen.get(), (3, 7));
        assert!(
            from.join("settings.json").is_file(),
            "the old folder is kept"
        );
    }

    #[cfg(unix)]
    #[test]
    fn a_symbolic_link_stops_the_copy() {
        let dir = tempfile::tempdir().unwrap();
        let (from, to) = (dir.path().join("from"), dir.path().join("to"));
        fs::create_dir_all(from.join("instances")).unwrap();
        std::os::unix::fs::symlink("/etc", from.join("instances").join("elsewhere")).unwrap();
        assert_eq!(
            copy_tree(&from, &to, &|_, _| {}).unwrap_err().code,
            ErrorCode::UnsafeArchive
        );
    }

    /// The window's profile in the default folder is held open by WebView2 while the
    /// launcher runs; the data beside it still moves, and a held data file is named.
    #[cfg(windows)]
    #[test]
    fn the_windows_held_profile_does_not_stop_the_copy() {
        use std::os::windows::fs::OpenOptionsExt;
        let dir = tempfile::tempdir().unwrap();
        let (from, to) = (dir.path().join("from"), dir.path().join("to"));
        fs::create_dir_all(from.join("EBWebView")).unwrap();
        fs::write(from.join("EBWebView/Cookies"), "x").unwrap();
        fs::write(from.join("settings.json"), "{}").unwrap();
        let hold = |path: &str| {
            fs::OpenOptions::new()
                .read(true)
                .share_mode(0)
                .open(from.join(path))
                .unwrap()
        };
        let _profile = hold("EBWebView/Cookies");
        copy_tree(&from, &to, &|_, _| {}).unwrap();
        assert!(to.join("settings.json").is_file());
        let _data = hold("settings.json");
        let refused = copy_tree(&from, &dir.path().join("again"), &|_, _| {}).unwrap_err();
        let details = refused.safe_details.unwrap();
        assert_eq!(details["file"].to_string(), "settings.json");
        assert_eq!(details["osCode"].to_string(), "32");
    }

    /// A failed copy back into the launcher's own folder keeps its pointer and logs:
    /// the next start still finds the data where it stayed.
    #[cfg(unix)]
    #[test]
    fn a_failed_copy_into_the_own_folder_keeps_what_was_there() {
        let dir = tempfile::tempdir().unwrap();
        let (from, own) = (dir.path().join("from"), dir.path().join("own"));
        fs::create_dir_all(from.join("instances/a")).unwrap();
        fs::write(from.join("settings.json"), "{}").unwrap();
        fs::write(from.join("instances/a/instance.json"), "{}").unwrap();
        std::os::unix::fs::symlink("/etc", from.join("instances").join("elsewhere")).unwrap();
        fs::create_dir_all(own.join("logs")).unwrap();
        fs::write(own.join(POINTER_FILE), "{}").unwrap();
        fs::write(own.join("logs/launcher.log"), "log").unwrap();
        assert!(copy_or_undo(&from, &own, &|_, _| {}).is_err());
        assert!(own.join(POINTER_FILE).is_file());
        assert!(own.join("logs/launcher.log").is_file());
        assert!(!own.join("instances").exists());
        assert!(!own.join("settings.json").exists());
        // A target that did not exist leaves nothing behind.
        let fresh = dir.path().join("fresh");
        assert!(copy_or_undo(&from, &fresh, &|_, _| {}).is_err());
        assert!(!fresh.exists());
    }

    /// A copy whose move fails later (the pointer not written) is taken back, so a try
    /// again copies afresh instead of switching to it.
    #[test]
    fn a_copy_taken_back_leaves_the_target_as_it_was() {
        let dir = tempfile::tempdir().unwrap();
        let (from, own) = (dir.path().join("from"), dir.path().join("own"));
        fs::create_dir_all(from.join("instances/a")).unwrap();
        fs::write(from.join("settings.json"), "{}").unwrap();
        fs::create_dir_all(own.join("logs")).unwrap();
        fs::write(own.join(POINTER_FILE), "{}").unwrap();
        let made = copy_or_undo(&from, &own, &|_, _| {}).unwrap();
        assert!(own.join("settings.json").is_file());
        made.undo();
        assert!(own.join(POINTER_FILE).is_file());
        assert!(own.join("logs").is_dir());
        assert!(!own.join("settings.json").exists());
        assert!(!own.join("instances").exists());
        let fresh = dir.path().join("fresh");
        copy_or_undo(&from, &fresh, &|_, _| {}).unwrap().undo();
        assert!(!fresh.exists());
    }

    #[cfg(unix)]
    #[test]
    fn internal_runtime_symlinks_copy_while_escaping_ones_fail() {
        let dir = tempfile::tempdir().unwrap();
        let (from, to) = (dir.path().join("from"), dir.path().join("to"));
        let lib = from.join("runtimes/jdk21/Contents/Home/lib");
        let macos = from.join("runtimes/jdk21/Contents/MacOS");
        fs::create_dir_all(&lib).unwrap();
        fs::create_dir_all(&macos).unwrap();
        fs::write(lib.join("libjli.dylib"), "dylib").unwrap();
        std::os::unix::fs::symlink("../Home/lib/libjli.dylib", macos.join("libjli.dylib")).unwrap();

        copy_tree(&from, &to, &|_, _| {}).unwrap();
        let copied_link = to.join("runtimes/jdk21/Contents/MacOS/libjli.dylib");
        assert!(
            fs::symlink_metadata(&copied_link)
                .unwrap()
                .file_type()
                .is_symlink()
        );
        assert_eq!(
            fs::read_link(&copied_link).unwrap(),
            Path::new("../Home/lib/libjli.dylib")
        );
        assert_eq!(fs::read_to_string(&copied_link).unwrap(), "dylib");

        // An escaping symlink inside runtimes/ is still refused.
        let escape_to = dir.path().join("to_escape");
        std::os::unix::fs::symlink(
            "../../../../outside",
            from.join("runtimes/jdk21/Contents/MacOS/escape"),
        )
        .unwrap();
        assert_eq!(
            copy_tree(&from, &escape_to, &|_, _| {}).unwrap_err().code,
            ErrorCode::UnsafeArchive
        );
    }
}
