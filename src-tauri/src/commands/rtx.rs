//! RTX Remix in one click: what this computer can run, setting an
//! installation up for it, and the player's choice about NVIDIA's reports.
//!
//! The page makes the installation as any other (1.21.1 with Fabric), then asks
//! [`rtx_set_up`] to make it RTX Remix's: Fabric API from the catalog, the record,
//! its own 2 GB of memory. Its install then downloads the pinned archive.

use serde::Serialize;
use tauri::{AppHandle, Manager, Runtime};

use super::{mods, run_blocking};
use crate::error::{ErrorCode, LauncherError, LauncherResult};
use crate::rtx::{self, CardCheck, Fit};
use crate::state::AppState;
use crate::state::dto::{
    InstanceSummary, MutationRequest, RtxReportsPayload, RtxSetUpPayload, RtxSwitchPayload,
};

/// One pinned release as the page offers it.
#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct RtxVersion {
    pub version: String,
    /// Its game and lowest Fabric Loader.
    pub game: String,
    pub fabric_loader: String,
    /// What the install downloads for the mod, bytes.
    pub download_bytes: u64,
    /// The jar is here already, verified.
    pub downloaded: bool,
    /// NVIDIA's resource pack and showcase world, bytes; null when the release has
    /// none.
    pub materials_bytes: Option<u64>,
    pub world_bytes: Option<u64>,
}

/// What the RTX Remix page shows before anything is made.
#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct RtxOffer {
    pub card: CardCheck,
    /// The pinned releases, newest first.
    pub versions: Vec<RtxVersion>,
    /// Free bytes on the disk of the launcher's data; null when unknown.
    pub free_bytes: Option<u64>,
}

fn no_release() -> LauncherError {
    LauncherError::internal("No RTX Remix release found.")
}

/// Whether this computer runs RTX Remix, from its cards' names and drivers.
#[tauri::command]
pub async fn rtx_check(state: tauri::State<'_, AppState>) -> LauncherResult<RtxOffer> {
    let release = rtx::release().ok_or_else(no_release)?;
    let root = state.data_root();
    run_blocking(move || RtxOffer {
        card: rtx::this_computer(release),
        versions: rtx::releases()
            .iter()
            .map(|r| RtxVersion {
                version: r.version.clone(),
                game: r.game.clone(),
                fabric_loader: r.fabric_loader.clone(),
                download_bytes: r.download().size,
                downloaded: root
                    .as_ref()
                    .is_some_and(|root| rtx::verified_jar(root, r).is_some()),
                materials_bytes: r.materials.as_ref().map(|m| m.size),
                world_bytes: r.world.as_ref().map(|(w, _)| w.size),
            })
            .collect(),
        free_bytes: root.as_ref().and_then(|root| {
            crate::download::available_space(&root.instances_dir())
                .or_else(|| crate::download::available_space(root.path()))
        }),
    })
    .await
}

/// The catalog's Fabric API, which the renderer needs, and the mod IDs that mean the
/// folder has it.
const FABRIC_API: &[&str] = &["fabric-api"];
const FABRIC_API_IDS: &[&str] = &["fabric-api", "fabric"];

/// Makes a new 1.21.1 Fabric installation RTX Remix's.
#[tauri::command]
pub async fn rtx_set_up<R: Runtime>(
    app: AppHandle<R>,
    request: MutationRequest<RtxSetUpPayload>,
) -> LauncherResult<InstanceSummary> {
    use crate::mods::content;
    crate::state::ledger::validate_request_id(&request.request_id)?;
    let payload = request.payload;
    let id = payload.instance_id;
    let release = match payload.version.as_deref() {
        Some(version) => rtx::release_of(version).ok_or_else(|| {
            LauncherError::invalid_input("This RTX Remix version isn’t available.")
        })?,
        None => rtx::release().ok_or_else(no_release)?,
    };
    let state = app.state::<AppState>();
    let card = run_blocking(move || rtx::this_computer(release)).await?;
    if matches!(card.fit, Fit::NotWindows | Fit::NoCard) {
        return Err(LauncherError::new(
            ErrorCode::UnsupportedPlatform,
            "RTX Remix needs Windows and a GeForce RTX 30 or newer.",
        ));
    }
    let mods = mods(&app);
    let claim = mods.content.claim(id)?;
    state.activity().ensure_instance_idle(id)?;
    let (root, instance) = content::instance_of(&state, id)?;
    if instance.rtx.is_some() {
        return Ok(InstanceSummary::new(&instance, false));
    }
    let fabric = instance
        .loader
        .as_ref()
        .is_some_and(|l| l.kind == crate::loader::LoaderKind::Fabric);
    if instance.version_id != release.game || !fabric {
        return Err(LauncherError::invalid_input(
            "RTX Remix runs on Minecraft 1.21.1 with Fabric.",
        ));
    }
    let local = {
        let (mods, root) = (std::sync::Arc::clone(&mods), root.clone());
        run_blocking(move || mods.content.local_jars(&root, id)).await?
    };
    let found = rtx::conflicts(&local);
    if !found.is_empty() {
        return Err(LauncherError::invalid_input(
            "Mods that change rendering don’t work with RTX Remix. Turn them off.",
        )
        .with_detail("mods", found.join(", ")));
    }
    let has_api = local.iter().any(|jar| {
        jar.manifests.iter().any(|m| {
            m.mods
                .iter()
                .any(|p| FABRIC_API_IDS.contains(&p.id.as_str()))
        })
    });
    if !has_api {
        crate::mods::online(&state)?;
        let files = {
            let (mods, root) = (std::sync::Arc::clone(&mods), root.clone());
            run_blocking(move || mods.content.unknown_files(&root, id)).await?
        };
        let identified = content::identify(&mods.client, &files).await?;
        match super::smooth_mod(&app, &root, id, FABRIC_API, &identified, &claim.cancel).await? {
            Ok(_) | Err("there") => {}
            Err(_) => {
                return Err(LauncherError::new(
                    ErrorCode::ServiceUnavailable,
                    "Fabric API for Minecraft 1.21.1 isn’t in the catalog right now. Try again later.",
                ));
            }
        }
    }
    let record = rtx::Record::new(release, payload.materials, payload.world);
    let result = state.set_rtx(id, Some(record), Some(rtx::HEAP_MIB));
    drop(claim);
    result
}

/// The player's choice about NVIDIA's usage data and crash reports; written for
/// the runtime before the next game.
#[tauri::command]
pub async fn rtx_reports(
    state: tauri::State<'_, AppState>,
    request: MutationRequest<RtxReportsPayload>,
) -> LauncherResult<InstanceSummary> {
    crate::state::ledger::validate_request_id(&request.request_id)?;
    let id = request.payload.instance_id;
    let instance = state.require_instance(id)?;
    let Some(mut record) = instance.rtx.clone() else {
        return Err(LauncherError::invalid_input(
            "This is not an RTX Remix installation.",
        ));
    };
    record.reports = request.payload.reports;
    state.set_rtx(id, Some(record), None)
}

/// Moves an RTX Remix installation to a pinned release, maybe another, with NVIDIA's
/// pack and world on or off; its install then fetches what that needs.
#[tauri::command]
pub async fn rtx_switch(
    state: tauri::State<'_, AppState>,
    request: MutationRequest<RtxSwitchPayload>,
) -> LauncherResult<InstanceSummary> {
    crate::state::ledger::validate_request_id(&request.request_id)?;
    let id = request.payload.instance_id;
    let release = rtx::release_of(&request.payload.version)
        .ok_or_else(|| LauncherError::invalid_input("This RTX Remix version isn’t available."))?;
    state.activity().ensure_instance_idle(id)?;
    let instance = state.require_instance(id)?;
    let Some(record) = instance.rtx.as_ref() else {
        return Err(LauncherError::invalid_input(
            "This is not an RTX Remix installation.",
        ));
    };
    if instance.version_id != release.game {
        return Err(LauncherError::invalid_input(
            "RTX Remix runs on Minecraft 1.21.1 with Fabric.",
        ));
    }
    let payload = request.payload;
    state.set_rtx(
        id,
        Some(record.moved_to(release, payload.materials, payload.world)),
        None,
    )
}
