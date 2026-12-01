//! Commands of Settings → Sync.

use std::sync::Arc;

use tauri::{AppHandle, Manager, Runtime};

use crate::account_sync::service::{AccountSync, ConnectProblem, SyncView};
use crate::account_sync::{Problem, device_id_ok};

fn sync<R: Runtime>(app: &AppHandle<R>) -> Arc<AccountSync> {
    Arc::clone(&app.state::<Arc<AccountSync>>())
}

/// A refusal as the screen shows it: a fixed code, never the service's words.
fn said(problem: Problem) -> String {
    crate::account_sync::service::code(&problem).to_owned()
}

#[tauri::command]
pub fn sync_state<R: Runtime>(app: AppHandle<R>) -> SyncView {
    sync(&app).view()
}

#[tauri::command]
pub async fn sync_turn_on<R: Runtime>(app: AppHandle<R>) -> Result<SyncView, String> {
    sync(&app).turn_on(&app).await.map_err(said)
}

#[tauri::command]
pub fn sync_turn_off<R: Runtime>(app: AppHandle<R>) -> Result<SyncView, String> {
    sync(&app).turn_off(&app).map_err(said)
}

#[tauri::command]
pub fn sync_set_parts<R: Runtime>(
    app: AppHandle<R>,
    parts: crate::account_sync::round::Parts,
) -> Result<SyncView, String> {
    sync(&app).set_parts(&app, parts).map_err(said)
}

#[tauri::command]
pub fn sync_now<R: Runtime>(app: AppHandle<R>) {
    sync(&app).wake();
}

#[tauri::command]
pub async fn sync_forget_device<R: Runtime>(
    app: AppHandle<R>,
    device: String,
) -> Result<SyncView, String> {
    if !device_id_ok(&device) {
        return Err("refused".to_owned());
    }
    sync(&app).forget(&app, &device).await.map_err(said)
}

#[tauri::command]
pub async fn sync_erase<R: Runtime>(app: AppHandle<R>) -> Result<SyncView, String> {
    sync(&app).erase(&app).await.map_err(said)
}

/// The system browser, on allowed pages only.
fn opener<R: Runtime>(
    app: &AppHandle<R>,
) -> impl Fn(&str) -> crate::error::LauncherResult<()> + Send + Sync + use<R> {
    let app = app.clone();
    move |url: &str| {
        use tauri_plugin_opener::OpenerExt;
        let url = crate::external::check_allowed(url)?;
        app.opener()
            .open_url(url.as_str(), None::<&str>)
            .map_err(|_| crate::error::LauncherError::internal("Couldn’t open your browser."))
    }
}

/// Connects the cloud the worlds go to; ends once the player signed in in
/// the browser, cancelled, or the wait ran out.
#[tauri::command]
pub async fn sync_cloud_connect<R: Runtime>(
    app: AppHandle<R>,
    provider: String,
) -> Result<SyncView, String> {
    let open = opener(&app);
    sync(&app)
        .connect_cloud(&app, &provider, &open)
        .await
        .map_err(|p: ConnectProblem| p.code().to_owned())
}

/// Opens the waiting sign-in's page again.
#[tauri::command]
pub fn sync_cloud_reopen<R: Runtime>(app: AppHandle<R>) -> bool {
    sync(&app).reopen_cloud(&opener(&app))
}

#[tauri::command]
pub fn sync_cloud_cancel<R: Runtime>(app: AppHandle<R>) {
    sync(&app).cancel_cloud();
}

#[tauri::command]
pub async fn sync_cloud_disconnect<R: Runtime>(app: AppHandle<R>) -> Result<SyncView, String> {
    sync(&app)
        .disconnect_cloud(&app)
        .await
        .map_err(|p| p.code().to_owned())
}

/// Moves the account's worlds to the cloud connected here; ends once they all
/// went, or the old cloud's sign-in was cancelled.
#[tauri::command]
pub async fn sync_cloud_move<R: Runtime>(app: AppHandle<R>) -> Result<SyncView, String> {
    let open = opener(&app);
    sync(&app)
        .move_cloud(&app, &open)
        .await
        .map_err(|p: ConnectProblem| p.code().to_owned())
}

/// Keeps a world on this device only (`keep`), or lets it sync again.
#[tauri::command]
pub async fn sync_world_keep_here<R: Runtime>(
    app: AppHandle<R>,
    instance_id: crate::storage::paths::InstanceId,
    folder: String,
    keep: bool,
) -> Result<(), String> {
    if !crate::backup::store::valid_world_name(&folder) {
        return Err("refused".to_owned());
    }
    sync(&app)
        .keep_here(&app, instance_id, &folder, keep)
        .await
        .map_err(said)
}

/// Lets one of the account's worlds come to this device now.
#[tauri::command]
pub async fn sync_world_bring<R: Runtime>(
    app: AppHandle<R>,
    key: String,
) -> Result<SyncView, String> {
    if !crate::account_sync::world_key_ok(&key) {
        return Err("refused".to_owned());
    }
    sync(&app).bring_world(&app, &key).await.map_err(said)
}
