//! "Not enough space": the window's facts and its four ways to make room —
//! clear what no installation uses, move the data to another disk, empty the Recycle
//! Bin with Windows' own question, open the system's own cleaning.

use serde::{Deserialize, Serialize};
use tauri::{AppHandle, Runtime, State};

use super::run_blocking;
use super::{EmptyPayload, Location};
use crate::error::{ErrorCode, LauncherError, LauncherResult};
use crate::space::{self, SpaceView, Swept};
use crate::state::AppState;
use crate::state::dto::MutationRequest;
use crate::stats::Area;

fn data_root(state: &AppState) -> LauncherResult<crate::storage::paths::DataRoot> {
    state
        .data_root()
        .ok_or_else(|| LauncherError::internal("The data folder isn’t ready yet."))
}

/// What the window shows.
#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct SpaceAnswer {
    #[serde(flatten)]
    pub view: SpaceView,
    /// The Recycle Bin's bytes on Windows; null elsewhere or when Windows did not say.
    pub bin: Option<u64>,
    /// Whether this system has its own cleaning to open.
    pub system: bool,
}

/// Whether this system has a cleaning screen the launcher can open.
const SYSTEM_CLEANING: bool = cfg!(any(
    target_os = "windows",
    target_os = "macos",
    target_os = "android"
));

/// The window's facts: free space, what "Clear" frees, other disks, the bin. `opened` is
/// true the first time a window asks, for the statistics.
#[tauri::command]
pub async fn space_view(state: State<'_, AppState>, opened: bool) -> LauncherResult<SpaceAnswer> {
    if opened {
        crate::stats::event(&state, Area::DataPlace, "space_opened");
    }
    let root = data_root(&state)?;
    run_blocking(move || SpaceAnswer {
        view: space::view(&root),
        bin: bin_size(),
        system: SYSTEM_CLEANING,
    })
    .await
}

/// Free bytes on the data folder's disk: the window asks every few seconds while an
/// install waits for room.
#[tauri::command]
pub async fn space_free(state: State<'_, AppState>) -> LauncherResult<Option<u64>> {
    let root = data_root(&state)?;
    run_blocking(move || space::free(&root)).await
}

/// The home screen's word on a nearly full disk: a roomier disk to move the
/// data to, or a warning; null while there is room.
#[tauri::command]
pub async fn space_hint(state: State<'_, AppState>) -> LauncherResult<Option<space::SpaceHint>> {
    let root = data_root(&state)?;
    run_blocking(move || space::hint(&root)).await
}

#[cfg(windows)]
fn bin_size() -> Option<u64> {
    recycle_bin::size().filter(|&bytes| bytes > 0)
}

#[cfg(not(windows))]
fn bin_size() -> Option<u64> {
    None
}

#[derive(Debug, Clone, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct SweepPayload {
    /// The bytes the install needs. On a phone, Android is asked to make this much free
    /// as well, from other apps' caches.
    #[serde(default)]
    pub need: Option<u64>,
}

/// "Clear": removes what no installation uses, under the main permit, which no world
/// server may run beside (no install, game, backup or server runs meanwhile). The bytes
/// freed.
#[tauri::command]
pub async fn space_sweep(
    state: State<'_, AppState>,
    request: MutationRequest<SweepPayload>,
) -> LauncherResult<Swept> {
    crate::state::ledger::validate_request_id(&request.request_id)?;
    let operation_id = uuid::Uuid::new_v4().to_string();
    let permit = state.activity().try_acquire(
        crate::storage::models::OperationKind::Relocate,
        None,
        operation_id,
    )?;
    let root = data_root(&state)?;
    let swept = run_blocking(move || space::sweep(&root, false)).await?;
    drop(permit);
    #[cfg(target_os = "android")]
    if let Some(need) = request.payload.need.filter(|&n| n > 0) {
        let _ = run_blocking(move || crate::file_dialog::phone::make_room(need)).await;
    }
    #[cfg(not(target_os = "android"))]
    let _ = request.payload.need;
    state.console().info(format!(
        "Cleared {} unused files ({} MiB)",
        swept.files,
        swept.bytes / (1024 * 1024)
    ));
    crate::stats::event(&state, Area::DataPlace, "space_cleared");
    Ok(swept)
}

#[derive(Debug, Clone, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct MoveToDiskPayload {
    /// One of the window's disks, by its mount (`D:\`): checked against this computer's
    /// disks again, never used as a path as it came.
    pub mount: String,
}

/// "Move": copies the data to another disk, records that the old copy goes at the next
/// start, and restarts the launcher to use it.
#[tauri::command]
pub async fn space_move_to_disk<R: Runtime>(
    app: AppHandle<R>,
    state: State<'_, AppState>,
    location: State<'_, Location>,
    request: MutationRequest<MoveToDiskPayload>,
) -> LauncherResult<()> {
    crate::state::ledger::validate_request_id(&request.request_id)?;
    move_to_disk(&app, &state, &location, &request.payload.mount).await
}

#[cfg(desktop)]
async fn move_to_disk<R: Runtime>(
    app: &AppHandle<R>,
    state: &AppState,
    location: &Location,
    mount: &str,
) -> LauncherResult<()> {
    use crate::location as loc;
    if mount.len() > 1024 {
        return Err(LauncherError::invalid_input(
            "Choose one of the disks shown.",
        ));
    }
    let current = location.current()?;
    if current.pending_path.is_some() {
        return Err(LauncherError::invalid_input(
            "The data folder was already moved. Restart the launcher to use it.",
        ));
    }
    let config_dir = location
        .config_dir
        .clone()
        .ok_or_else(|| LauncherError::internal("Couldn’t find the system settings folder."))?;
    // The launcher's own name for its folder, never the default's own one, which under
    // ProgramData carries a number (`location::default_folder`).
    let name = std::ffi::OsString::from(loc::OWN_FOLDER);
    let root = data_root(state)?;
    let (base, mount_owned) = (name.clone(), mount.to_owned());
    let first = run_blocking(move || space::target_on(&root, &mount_owned, &base))
        .await?
        .ok_or_else(|| LauncherError::invalid_input("Choose one of the disks shown."))?;
    // The folder itself, or a fresh one beside it when it holds other data.
    let fresh = |p: &std::path::Path| {
        matches!(
            loc::check_target(&current.path, p),
            Ok((_, loc::TargetState::Empty))
        )
    };
    let target = std::iter::once(first.clone())
        .chain((2..=9).map(|n| {
            let mut named = name.clone();
            named.push(format!("-{n}"));
            first.with_file_name(named)
        }))
        .find(|p| fresh(p))
        .ok_or_else(|| {
            LauncherError::invalid_input("Couldn’t find a free folder for the launcher’s data.")
        })?;
    let from = current.path.clone();
    let total = run_blocking(move || crate::data_place::tree_size(&from))
        .await
        .unwrap_or(0);
    let probe = target.clone();
    let room = run_blocking(move || {
        std::fs::create_dir_all(&probe)
            .ok()
            .and_then(|()| crate::download::available_space(&probe))
    })
    .await?;
    let need = total.saturating_add(256 * 1024 * 1024);
    if room.is_none_or(|free| free < need) {
        let _ = std::fs::remove_dir(&target);
        return Err(LauncherError::templated(
            ErrorCode::DiskFull,
            "There isn’t enough free space to move this. You need {mib} MiB.",
            crate::error::params([("mib", (need / (1024 * 1024)).into())]),
        ));
    }
    let old = current.path.clone();
    let launcher_dir = loc::launcher_folder();
    match super::relocate(
        app,
        state,
        location,
        current,
        config_dir,
        launcher_dir,
        super::LocationTarget::Custom,
        target.clone(),
        Some(total),
    )
    .await
    {
        Ok(_) => {
            // Without it the old copy only waits for "Free" on the home screen.
            let _ = crate::data_place::record_moved_from(&target, &old, None, true);
            crate::stats::event(state, Area::DataPlace, "space_moved");
            state
                .console()
                .info("Launcher data moved to another disk; restarting to use it");
            crate::update::staged::mark_start_shown(&target);
            app.restart();
        }
        Err(error) => {
            crate::stats::event(state, Area::DataPlace, "move_failed");
            Err(error)
        }
    }
}

#[cfg(mobile)]
async fn move_to_disk<R: Runtime>(
    _app: &AppHandle<R>,
    _state: &AppState,
    _location: &Location,
    _mount: &str,
) -> LauncherResult<()> {
    Err(LauncherError::new(
        ErrorCode::UnsupportedPlatform,
        "A phone keeps the launcher’s data in its own storage.",
    ))
}

/// "Empty": the Recycle Bin, after Windows' own question. True when it was emptied.
#[tauri::command]
pub async fn space_empty_bin<R: Runtime>(
    app: AppHandle<R>,
    state: State<'_, AppState>,
    request: MutationRequest<EmptyPayload>,
) -> LauncherResult<bool> {
    crate::state::ledger::validate_request_id(&request.request_id)?;
    let emptied = empty_bin(&app).await?;
    if emptied {
        crate::stats::event(&state, Area::DataPlace, "space_bin");
    }
    Ok(emptied)
}

#[cfg(windows)]
async fn empty_bin<R: Runtime>(app: &AppHandle<R>) -> LauncherResult<bool> {
    use tauri::Manager;
    let owner = app
        .get_webview_window("main")
        .and_then(|w| w.hwnd().ok())
        .map_or(0, |h| h.0 as isize);
    run_blocking(move || recycle_bin::empty(owner) == recycle_bin::Emptied::Done).await
}

#[cfg(not(windows))]
async fn empty_bin<R: Runtime>(_app: &AppHandle<R>) -> LauncherResult<bool> {
    Err(LauncherError::new(
        ErrorCode::UnsupportedPlatform,
        "Only Windows lets the launcher empty its bin.",
    ))
}

/// The system's own cleaning: Windows' Storage settings, the Mac's Storage, Android's
/// "Free up space".
#[tauri::command]
pub async fn space_open_system<R: Runtime>(
    app: AppHandle<R>,
    state: State<'_, AppState>,
) -> LauncherResult<()> {
    let opened = open_system(&app).await;
    if opened {
        crate::stats::event(&state, Area::DataPlace, "space_system");
        Ok(())
    } else {
        Err(LauncherError::new(
            ErrorCode::UnsupportedPlatform,
            "Couldn’t open the system’s storage settings.",
        ))
    }
}

#[cfg(target_os = "android")]
async fn open_system<R: Runtime>(_app: &AppHandle<R>) -> bool {
    run_blocking(crate::file_dialog::phone::open_storage)
        .await
        .unwrap_or(false)
}

#[cfg(not(target_os = "android"))]
async fn open_system<R: Runtime>(app: &AppHandle<R>) -> bool {
    use tauri_plugin_opener::OpenerExt;
    // macOS 11 and 12 have System Preferences, which has no storage page: their own
    // Storage Management app shows it. System Settings (13 and later) has the page.
    const STORAGE_APP: &str = "/System/Library/CoreServices/Applications/Storage Management.app";
    if cfg!(target_os = "macos")
        && !std::path::Path::new("/System/Applications/System Settings.app").exists()
        && std::path::Path::new(STORAGE_APP).exists()
    {
        return app.opener().open_path(STORAGE_APP, None::<&str>).is_ok();
    }
    let page = if cfg!(windows) {
        "ms-settings:storagesense"
    } else if cfg!(target_os = "macos") {
        "x-apple.systempreferences:com.apple.settings.Storage"
    } else {
        return false;
    };
    app.opener().open_url(page, None::<&str>).is_ok()
}

/// The install went on by itself once there was room (counted only).
#[tauri::command(async)]
pub fn space_continued(state: State<'_, AppState>) {
    crate::stats::event(&state, Area::DataPlace, "space_continued");
}

/// About how much installing an installation would add, and what is free now:
/// the line under a not yet installed installation. `None` when the plan can't be read
/// (offline with nothing cached): the line is then left out.
#[tauri::command]
pub async fn space_install_size(
    state: State<'_, AppState>,
    installer: State<'_, super::Installer>,
    instance_id: crate::storage::paths::InstanceId,
) -> LauncherResult<InstallSize> {
    let installer = installer.get()?;
    let bytes = installer.size_estimate(instance_id).await.ok();
    let need = bytes.map(|b| b.saturating_add(installer.disk_reserve()));
    let root = data_root(&state)?;
    let free = run_blocking(move || space::free(&root)).await?;
    Ok(InstallSize { bytes, need, free })
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct InstallSize {
    /// What the installation adds to the disk.
    pub bytes: Option<u64>,
    /// What the download asks to be free: the files and the room kept besides them.
    pub need: Option<u64>,
    pub free: Option<u64>,
}
