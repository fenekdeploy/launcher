//! Moving an installation from the computer to the phone by a QR code:
//! the computer's code and its answer, the phone's link and "Take".

use std::sync::Arc;

use tauri::{AppHandle, Emitter, Manager, Runtime};

use super::mods;
use crate::error::LauncherResult;
use crate::state::AppState;
use crate::state::dto::InstanceSummary;
use crate::storage::paths::InstanceId;
use crate::transfer::app::{
    GIVE_EVENT, GiveCode, GiveEvent, TAKE_EVENT, TakeEvent, TakeOffer, Transfers,
};
use crate::transfer::home_app::{BackWorld, HomeState, RememberedPhone, UpdateOffer};

fn transfers<R: Runtime>(app: &AppHandle<R>) -> Arc<Transfers> {
    Arc::clone(&app.state::<Arc<Transfers>>())
}

/// The worlds service, which lets a transfer's keys onto our relay when a
/// launcher account is signed in (stage 6).
fn worlds_client<R: Runtime>(
    app: &AppHandle<R>,
) -> Option<Arc<crate::worlds::service::WorldsClient>> {
    app.try_state::<Arc<crate::worlds::app::Worlds>>()
        .map(|w| Arc::clone(&w.client))
}

/// Sums the installation and shows a code for the phone; what happens next comes
/// as `transfer://give`. A code shown before ends.
#[tauri::command]
pub async fn transfer_give_start<R: Runtime>(
    app: AppHandle<R>,
    instance_id: InstanceId,
) -> LauncherResult<GiveCode> {
    let emitter = app.clone();
    let emit = Arc::new(move |event: GiveEvent| {
        if !matches!(event.phase, "waiting" | "asking" | "sending") {
            emitter
                .state::<AppState>()
                .console()
                .info(format!("Moving to a phone ended: {}", event.phase));
            if event.phase == "done" {
                crate::stats::transfer(
                    &emitter.state::<AppState>(),
                    crate::stats::TransferStep::Given,
                );
            }
        }
        let _ = emitter.emit(GIVE_EVENT, event);
    });
    // The phone that takes it remembers where this computer listens at home.
    let home = crate::transfer::home_app::ensure_home(&app).await;
    let state = app.state::<AppState>();
    transfers(&app)
        .start_giving(&state, instance_id, worlds_client(&app), home, emit)
        .await
}

/// The player's answer to "Give to the phone …?".
#[tauri::command]
pub fn transfer_give_answer<R: Runtime>(app: AppHandle<R>, give: bool) {
    transfers(&app).answer(give);
}

/// Closes the code; a transfer under way stops.
#[tauri::command]
pub fn transfer_give_stop<R: Runtime>(app: AppHandle<R>) {
    transfers(&app).stop_giving();
}

/// Connects to the computer of a link from the camera and waits for its "Give".
#[tauri::command]
pub async fn transfer_take_open<R: Runtime>(
    app: AppHandle<R>,
    link: String,
) -> LauncherResult<TakeOffer> {
    if link.len() > 512 {
        return Err(crate::error::LauncherError::invalid_input(
            "This code has expired. Show a new one on the computer.",
        ));
    }
    let state = app.state::<AppState>();
    let mods = mods(&app);
    let opened = transfers(&app)
        .open_link(&state, &mods, worlds_client(&app), &link)
        .await;
    if let Err(error) = &opened
        && error.code == crate::error::ErrorCode::NetworkError
    {
        crate::stats::transfer(&state, crate::stats::TransferStep::NoNetwork);
    }
    opened
}

/// Takes the installation with the chosen worlds; the bar comes as
/// `transfer://take`.
#[tauri::command]
pub async fn transfer_take<R: Runtime>(
    app: AppHandle<R>,
    worlds: Vec<String>,
) -> LauncherResult<InstanceSummary> {
    if worlds.len() > 1000 || worlds.iter().any(|w| w.len() > 255) {
        return Err(crate::error::LauncherError::invalid_input(
            "Choose the worlds again.",
        ));
    }
    let emitter = app.clone();
    let emit = Arc::new(move |event: TakeEvent| {
        let _ = emitter.emit(TAKE_EVENT, event);
    });
    let state = app.state::<AppState>();
    let mods = mods(&app);
    let taken = transfers(&app).take(&state, &mods, worlds, emit).await;
    crate::stats::transfer(
        &state,
        match &taken {
            Ok(_) => crate::stats::TransferStep::Taken,
            Err(e) if e.code == crate::error::ErrorCode::OperationCancelled => {
                crate::stats::TransferStep::Stopped
            }
            Err(_) => crate::stats::TransferStep::Failed,
        },
    );
    taken
}

/// Stops taking; what came stays for the next scan.
#[tauri::command]
pub fn transfer_take_stop<R: Runtime>(app: AppHandle<R>) {
    transfers(&app).stop_taking();
}

/// A computer's QR code this phone was opened with: what follows `#` in its
/// link, asked once; None on a computer and when there was none.
#[tauri::command]
pub async fn phone_take_link() -> Option<String> {
    crate::launch::wanted_take().await
}

/// The computer's player answers "Take the world from the phone?" (stage 7).
#[tauri::command]
pub fn transfer_back_answer<R: Runtime>(app: AppHandle<R>, give: bool) {
    transfers(&app).answer_back(give);
}

/// The phones this computer remembers for an installation, for "Forget".
#[tauri::command]
pub fn transfer_phones<R: Runtime>(
    app: AppHandle<R>,
    instance_id: InstanceId,
) -> Vec<RememberedPhone> {
    transfers(&app).remembered(&app.state::<AppState>(), instance_id)
}

/// "Forget": the phone needs a new code to take from this computer.
#[tauri::command]
pub fn transfer_forget<R: Runtime>(app: AppHandle<R>, phone: String) -> LauncherResult<()> {
    if phone.len() > 64 {
        return Err(crate::error::LauncherError::invalid_input(
            "The launcher doesn’t recognize this phone.",
        ));
    }
    transfers(&app).forget(&app.state::<AppState>(), &phone)
}

/// What the phone's page shows of an installation from a computer.
#[tauri::command]
pub fn transfer_home_state<R: Runtime>(app: AppHandle<R>, instance_id: InstanceId) -> HomeState {
    transfers(&app).home_state(&app.state::<AppState>(), instance_id)
}

/// "Don't wait": worlds that waited for the home network stay on the computer.
#[tauri::command]
pub fn transfer_stop_waiting<R: Runtime>(
    app: AppHandle<R>,
    instance_id: InstanceId,
) -> LauncherResult<()> {
    transfers(&app).stop_waiting(&app.state::<AppState>(), instance_id)
}

/// Finds the computer at home and says what "Update from the computer" brings.
#[tauri::command]
pub async fn transfer_update_open<R: Runtime>(
    app: AppHandle<R>,
    instance_id: InstanceId,
) -> LauncherResult<UpdateOffer> {
    let state = app.state::<AppState>();
    transfers(&app).update_open(&state, instance_id).await
}

/// Takes the update found; the bar comes as `transfer://take`.
#[tauri::command]
pub async fn transfer_update<R: Runtime>(app: AppHandle<R>) -> LauncherResult<InstanceSummary> {
    let emitter = app.clone();
    let emit = Arc::new(move |event: TakeEvent| {
        let _ = emitter.emit(TAKE_EVENT, event);
    });
    let state = app.state::<AppState>();
    let mods = mods(&app);
    transfers(&app).update(&state, &mods, emit).await
}

/// The phone's worlds of an installation with their sizes.
#[tauri::command]
pub async fn transfer_back_worlds<R: Runtime>(
    app: AppHandle<R>,
    instance_id: InstanceId,
) -> LauncherResult<Vec<BackWorld>> {
    let handle = app.clone();
    tauri::async_runtime::spawn_blocking(move || {
        Transfers::back_worlds(&handle.state::<AppState>(), instance_id)
    })
    .await
    .map_err(|_| crate::error::LauncherError::internal("A file operation stopped unexpectedly."))?
}

/// Gives a world back to the computer at home; the bar comes as `transfer://take`.
#[tauri::command]
pub async fn transfer_give_back<R: Runtime>(
    app: AppHandle<R>,
    instance_id: InstanceId,
    world: String,
) -> LauncherResult<()> {
    if !crate::transfer::pair::world_name(&world) {
        return Err(crate::error::LauncherError::invalid_input(
            "This world isn’t here.",
        ));
    }
    let emitter = app.clone();
    let emit = Arc::new(move |event: TakeEvent| {
        let _ = emitter.emit(TAKE_EVENT, event);
    });
    let state = app.state::<AppState>();
    transfers(&app)
        .give_back(&state, instance_id, world, emit)
        .await
}
