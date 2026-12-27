//! Commands of the catalog's favourites: the folders, their cards
//! with what fits an installation, and putting a folder's fitting versions
//! into an installation at once.

use std::collections::HashSet;
use std::sync::Arc;

use serde::{Deserialize, Serialize};
use tauri::{AppHandle, Manager, Runtime};

use super::{MoodWork, blocking, installed_now, mods, mood_work_with_phase};
use crate::error::{LauncherError, LauncherResult};
use crate::mods::content;
use crate::mods::fav_import::FavCollection;
use crate::mods::fav_new::{self, FavPairs};
use crate::mods::fav_waits::{self, FavReady};
use crate::mods::favs::{self, FavCards, FavOp, FavPick, FavsView, MAX_INSTALL, MAX_OPS};
use crate::state::AppState;
use crate::state::dto::{CreateInstancePayload, InstanceSummary, MutationRequest};
use crate::stats::FavStep;
use crate::storage::paths::{DataRoot, InstanceId};

fn root_of(state: &AppState) -> LauncherResult<DataRoot> {
    state
        .data_root()
        .ok_or_else(|| LauncherError::internal("The launcher’s data folder isn’t ready yet."))
}

/// The launcher account signed in, by its id.
fn account_of(state: &AppState) -> Option<String> {
    state.accounts_file().launcher_account.map(|a| a.id)
}

/// What the core says when the folders changed by themselves (a sync after
/// a change came back): the view, as `mods_favs` answers it.
pub const FAVS_EVENT: &str = "mods://favs";

fn load_now(root: &DataRoot) -> favs::Stored {
    favs::load(root)
}

/// Loads the folders, applies the changes and keeps them, and answers what
/// the interface shows. With `sync`, the copy and the account are brought
/// together first; after a change they are brought together behind the
/// answer, and `mods://favs` says what came of it. Offline or signed out,
/// the copy stays and its changes wait.
async fn settle<R: Runtime>(
    app: &AppHandle<R>,
    ops: Vec<FavOp>,
    sync: bool,
) -> LauncherResult<FavsView> {
    let mods = mods(app);
    let turn = mods.favs.lock().await;
    let state = app.state::<AppState>();
    let root = root_of(&state)?;
    let account = account_of(&state);
    let mut stored = load_now(&root);
    if !ops.is_empty() {
        favs::change(&mut stored, &ops);
        favs::save(&root, &stored)?;
    }
    let reachable = crate::mods::online(&state).is_ok();
    if let (true, true, Some(account)) = (sync, reachable, account.as_deref()) {
        let _ = favs::sync(&mods.client, app, &root, &mut stored, account).await;
    } else if let (false, true, Some(account)) = (ops.is_empty(), reachable, account.clone()) {
        drop(turn);
        let app = app.clone();
        tauri::async_runtime::spawn(async move {
            use tauri::Emitter;
            let mods = super::mods(&app);
            let _turn = mods.favs.lock().await;
            let mut stored = load_now(&root);
            if stored.pending.is_empty() {
                return;
            }
            if favs::sync(&mods.client, &app, &root, &mut stored, &account)
                .await
                .is_ok()
            {
                let _ = app.emit(FAVS_EVENT, favs::view(&stored, true));
            }
        });
    }
    Ok(favs::view(&stored, account.is_some()))
}

/// The folders; with `sync`, brought together with the account first.
#[tauri::command]
pub async fn mods_favs<R: Runtime>(app: AppHandle<R>, sync: bool) -> LauncherResult<FavsView> {
    let view = settle(&app, Vec::new(), sync).await?;
    if sync {
        // The catalog's refresh: what is waited for is asked along when due.
        crate::mods::fav_waits::refresh(&app);
    }
    Ok(view)
}

/// The versions waited for that came out (stage 4). With `fresh` the
/// catalog is asked now; else they are as last asked, less what was hidden
/// from the feed, and a round starts in the background when one is due (its
/// answer comes as `favs://waits`).
#[tauri::command]
pub async fn mods_fav_waits<R: Runtime>(
    app: AppHandle<R>,
    fresh: bool,
) -> LauncherResult<Vec<FavReady>> {
    if fresh {
        return fav_waits::check_now(&app).await;
    }
    let shown = blocking(app.clone(), |state| Ok(fav_waits::shown(&root_of(state)?))).await?;
    fav_waits::refresh(&app);
    Ok(shown)
}

/// Hides versions that came out from the feed until newer ones come.
#[tauri::command]
pub async fn mods_fav_waits_hide<R: Runtime>(
    app: AppHandle<R>,
    versions: Vec<String>,
) -> LauncherResult<()> {
    if versions.is_empty()
        || versions.len() > favs::MAX_WAITS
        || !versions.iter().all(|v| crate::mods::our_id(v))
    {
        return Err(LauncherError::invalid_input(
            "These versions can’t be hidden.",
        ));
    }
    blocking(app, move |state| {
        fav_waits::hide(&root_of(state)?, &versions);
        Ok(())
    })
    .await
}

/// What a public Modrinth collection holds of the catalog, by its link.
#[tauri::command]
pub async fn mods_fav_collection<R: Runtime>(
    app: AppHandle<R>,
    link: String,
) -> LauncherResult<FavCollection> {
    let state = app.state::<AppState>();
    crate::mods::online(&state)?;
    let found = mods(&app).client.fav_collection(&link).await?;
    crate::stats::fav(&state, FavStep::Collection);
    Ok(found)
}

/// Changes the folders (up to 100 operations), here at once and in the
/// account when it can be reached.
#[tauri::command]
pub async fn mods_favs_change<R: Runtime>(
    app: AppHandle<R>,
    ops: Vec<FavOp>,
) -> LauncherResult<FavsView> {
    let bad = || LauncherError::invalid_input("This change to your favourites can’t be made.");
    if ops.is_empty() || ops.len() > MAX_OPS {
        return Err(bad());
    }
    let ops = ops
        .into_iter()
        .map(FavOp::checked)
        .collect::<Option<Vec<_>>>()
        .ok_or_else(bad)?;
    let before: HashSet<String> = {
        let state = app.state::<AppState>();
        root_of(&state).map_or_else(
            |_| HashSet::new(),
            |root| {
                load_now(&root)
                    .favs
                    .folders
                    .into_iter()
                    .map(|f| f.id)
                    .collect()
            },
        )
    };
    let steps = steps_of(&ops, &before);
    let view = settle(&app, ops, false).await?;
    let state = app.state::<AppState>();
    for step in steps {
        crate::stats::fav(&state, step);
    }
    Ok(view)
}

/// What a change counts: once each of a project saved, a folder made,
/// a friend's folder followed, a version waited for and an order changed;
/// nothing of what they are.
fn steps_of(ops: &[FavOp], folders: &HashSet<String>) -> Vec<FavStep> {
    let mut steps = Vec::new();
    let mut once = |step| {
        if !steps.contains(&step) {
            steps.push(step);
        }
    };
    for op in ops {
        match op {
            FavOp::Add { .. } => once(FavStep::Saved),
            FavOp::Folder { id, .. } if !folders.contains(id) => once(FavStep::Folder),
            FavOp::Follow { .. } => once(FavStep::Followed),
            FavOp::Wait { .. } => once(FavStep::Waited),
            FavOp::Order { .. } => once(FavStep::Reordered),
            _ => {}
        }
    }
    steps
}

/// Shares one of the account's folders by a code (stage 3), or changes
/// whether its notes show; answers the folders with the code in them.
#[tauri::command]
pub async fn mods_fav_share<R: Runtime>(
    app: AppHandle<R>,
    folder: String,
    notes: bool,
) -> LauncherResult<FavsView> {
    let state = app.state::<AppState>();
    crate::mods::online(&state)?;
    // Changes waiting go first, so the folder is in the account.
    settle(&app, Vec::new(), true).await?;
    mods(&app)
        .client
        .fav_code(&app, &folder.to_ascii_lowercase(), notes)
        .await?;
    crate::stats::fav(&state, FavStep::Shared);
    settle(&app, Vec::new(), true).await
}

/// Takes a folder's code back: friends following it see it gone.
#[tauri::command]
pub async fn mods_fav_unshare<R: Runtime>(
    app: AppHandle<R>,
    code: String,
) -> LauncherResult<FavsView> {
    let state = app.state::<AppState>();
    crate::mods::online(&state)?;
    mods(&app).client.drop_fav_code(&app, &code).await?;
    settle(&app, Vec::new(), true).await
}

/// The folder a code leads to, as a friend sees it.
#[tauri::command]
pub async fn mods_fav_shared<R: Runtime>(
    app: AppHandle<R>,
    code: String,
) -> LauncherResult<favs::FavShared> {
    let state = app.state::<AppState>();
    crate::mods::online(&state)?;
    mods(&app).client.fav_shared(&code).await
}

/// The cards of a folder's projects; with an installation, the version of
/// each that fits it and whether the launcher put it in already.
#[tauri::command]
pub async fn mods_fav_cards<R: Runtime>(
    app: AppHandle<R>,
    projects: Vec<String>,
    instance_id: Option<InstanceId>,
) -> LauncherResult<FavCards> {
    if projects.len() > favs::MAX_CARDS {
        return Err(LauncherError::invalid_input("Too many projects at once."));
    }
    let state = app.state::<AppState>();
    crate::mods::online(&state)?;
    let place = match instance_id {
        Some(id) => Some(content::instance_of(&state, id)?),
        None => None,
    };
    let target = place
        .as_ref()
        .map(|(_, instance)| content::Target::of(instance));
    let mut cards = mods(&app)
        .client
        .fav_cards(&projects, target.as_ref())
        .await?;
    // A player's project the parent hid is not offered from a folder either.
    if crate::mods::players_hidden() {
        cards
            .cards
            .retain(|card| !card.hit.sources.iter().any(|s| s == "own"));
    }
    if let (Some(id), Some((root, _))) = (instance_id, place) {
        let installed = installed_now(&root, id).await?;
        favs::mark_installed(&mut cards, &installed);
    }
    Ok(cards)
}

/// The best game versions and loaders for a new installation from a folder's
/// projects (stage 5).
#[tauri::command]
pub async fn mods_fav_pairs<R: Runtime>(
    app: AppHandle<R>,
    projects: Vec<String>,
) -> LauncherResult<FavPairs> {
    if projects.is_empty() || projects.len() > favs::MAX_ITEMS {
        return Err(LauncherError::invalid_input(
            "This folder can’t be turned into an installation.",
        ));
    }
    let state = app.state::<AppState>();
    crate::mods::online(&state)?;
    mods(&app).client.fav_pairs(&projects).await
}

#[derive(Debug, Clone, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct FavInstancePayload {
    pub display_name: String,
    pub game: String,
    /// Empty for the game without a loader.
    pub loader: String,
    /// The projects it will take, for its memory.
    pub count: u32,
    /// Made to become a pack ("Make a pack from the folder").
    #[serde(default)]
    pub pack: bool,
}

/// A new installation for a folder (stage 5): the game version and
/// loader the player picked of the best pairs, the loader at the version the
/// new-installation form would pick. Its files come with `mods_fav_install`.
#[tauri::command]
pub async fn mods_create_fav_instance<R: Runtime>(
    app: AppHandle<R>,
    request: MutationRequest<FavInstancePayload>,
) -> LauncherResult<InstanceSummary> {
    crate::state::ledger::validate_request_id(&request.request_id)?;
    let payload = request.payload;
    let bad = || LauncherError::invalid_input("This installation can’t be made from that folder.");
    if !fav_new::release_ok(&payload.game) || payload.count as usize > favs::MAX_ITEMS {
        return Err(bad());
    }
    let kind = fav_new::loader_of(&payload.loader).ok_or_else(bad)?;
    let loader = match kind {
        None => None,
        Some(kind) => {
            crate::mods::online(&app.state::<AppState>())?;
            let versions = app
                .state::<super::Sources>()
                .get()?
                .loader_versions(kind, &payload.game)
                .await?;
            Some(super::preferred_loader(kind, &versions)?)
        }
    };
    let create = MutationRequest {
        request_id: request.request_id,
        payload: CreateInstancePayload {
            liteloader: false,
            display_name: payload.display_name,
            version_id: payload.game,
            loader,
        },
    };
    let mods_count = payload.count;
    let made = blocking(app.clone(), move |state| {
        state.create_instance_with(create, mods_count)
    })
    .await;
    if made.is_ok() {
        let step = if payload.pack {
            FavStep::Pack
        } else {
            FavStep::NewInstallation
        };
        crate::stats::fav(&app.state::<AppState>(), step);
    }
    made
}

/// Refuses picks with a player's project the parent hid, however the folder
/// came: its cards leave them out, and a pick is checked again with the catalog.
async fn refuse_hidden_picks(
    client: &crate::mods::Client,
    picks: &[crate::mods::mood::MoodPick],
) -> LauncherResult<()> {
    if !crate::mods::players_hidden() {
        return Ok(());
    }
    let ids: Vec<String> = picks.iter().map(|p| p.project_id.clone()).collect();
    let cards = client.fav_cards(&ids, None).await?;
    crate::mods::refuse_hidden_player(
        cards
            .cards
            .iter()
            .flat_map(|card| card.hit.sources.iter().map(String::as_str)),
    )
}

fn picks_of(picks: Vec<FavPick>) -> LauncherResult<Vec<crate::mods::mood::MoodPick>> {
    let bad = || LauncherError::invalid_input("These versions can’t be installed.");
    if picks.is_empty() || picks.len() > MAX_INSTALL {
        return Err(bad());
    }
    let mut seen = HashSet::new();
    picks
        .into_iter()
        .map(|p| {
            (crate::mods::our_id(&p.project_id)
                && crate::mods::our_id(&p.version_id)
                && seen.insert(p.project_id.clone()))
            .then(|| crate::mods::mood::MoodPick {
                project_id: p.project_id,
                version_id: p.version_id,
                title: favs::text(&p.title, 128),
            })
            .ok_or_else(bad)
        })
        .collect()
}

/// A file a plan adds.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct FavPlanItem {
    pub project_id: String,
    pub title: String,
    pub kind: String,
    pub icon: Option<String>,
    pub number: String,
    pub size: u64,
    /// For a dependency: the chosen project that needs it.
    pub needed_by: Option<String>,
}

/// A chosen version that will not go in, and why: `there` (in already),
/// `missing` (something it needs has no fitting version), `incompatible`,
/// `name_taken`, `held` or `failed` (the catalog could not answer).
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct FavRefused {
    pub title: String,
    pub reason: String,
}

/// What putting a folder's versions in would do.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct FavPlan {
    pub items: Vec<FavPlanItem>,
    pub needed: Vec<FavPlanItem>,
    pub refused: Vec<FavRefused>,
    pub total_bytes: u64,
    pub approval: Option<crate::state::dto::ApprovalRequest>,
}

#[derive(Debug, Clone, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct FavInstallPayload {
    pub instance_id: InstanceId,
    pub picks: Vec<FavPick>,
}

/// What putting each chosen version in would add, as one plan: each is
/// planned as a single install is, and the files they share counted once.
#[tauri::command]
pub async fn mods_fav_plan<R: Runtime>(
    app: AppHandle<R>,
    payload: FavInstallPayload,
) -> LauncherResult<FavPlan> {
    let picks = picks_of(payload.picks)?;
    let id = payload.instance_id;
    let state = app.state::<AppState>();
    crate::mods::online(&state)?;
    let (root, instance) = content::instance_of(&state, id)?;
    let target = content::Target::of(&instance);
    let mods = mods(&app);
    refuse_hidden_picks(&mods.client, &picks).await?;
    let (files, local) = {
        let (mods, root) = (Arc::clone(&mods), root.clone());
        tauri::async_runtime::spawn_blocking(move || {
            (
                mods.content.unknown_files(&root, id),
                mods.content.local_jars(&root, id),
            )
        })
        .await
        .map_err(|_| LauncherError::internal("A file operation stopped unexpectedly."))?
    };
    let identified = content::identify(&mods.client, &files).await?;
    let mut lock = content::load_lock(&root, id);
    content::follow_joins(&mods.client, &mut lock).await;
    let game = root.game_dir(id);
    let chosen: HashSet<&str> = picks.iter().map(|p| p.project_id.as_str()).collect();
    let mut plan = FavPlan {
        items: Vec::new(),
        needed: Vec::new(),
        refused: Vec::new(),
        total_bytes: 0,
        approval: None,
    };
    let mut counted = HashSet::new();
    for pick in &picks {
        let wanted = |version| content::Wanted {
            version,
            world: None,
            replaces: None,
        };
        let mut one = match content::checked_plan(
            &mods.client,
            &game,
            &target,
            &lock,
            &wanted(&pick.version_id),
            &identified,
            &local,
        )
        .await
        {
            Ok(one) => one,
            Err(_) => {
                plan.refused.push(FavRefused {
                    title: pick.title.clone(),
                    reason: "failed".to_owned(),
                });
                continue;
            }
        };
        if !one.ready()
            && let Some(instead) = one.instead.as_ref().map(|i| i.version_id.clone())
            && let Ok(again) = content::checked_plan(
                &mods.client,
                &game,
                &target,
                &lock,
                &wanted(&instead),
                &identified,
                &local,
            )
            .await
        {
            one = again;
        }
        if !one.ready() {
            let reason = one
                .conflicts
                .first()
                .map_or("missing", |c| c.reason.as_str())
                .to_owned();
            plan.refused.push(FavRefused {
                title: pick.title.clone(),
                reason,
            });
            continue;
        }
        let mine = one.items.iter().find(|i| i.project_id == pick.project_id);
        if mine.is_none_or(|i| i.present) && one.items.iter().all(|i| i.present) {
            plan.refused.push(FavRefused {
                title: pick.title.clone(),
                reason: "there".to_owned(),
            });
            continue;
        }
        for item in one.items.iter().filter(|i| !i.present) {
            if !counted.insert(item.project_id.clone()) {
                continue;
            }
            plan.total_bytes = plan.total_bytes.saturating_add(item.size);
            let row = FavPlanItem {
                project_id: item.project_id.clone(),
                title: item.title.clone(),
                kind: item.kind.clone(),
                icon: item.icon.clone(),
                number: item.number.clone(),
                size: item.size,
                needed_by: None,
            };
            if item.project_id == pick.project_id || chosen.contains(item.project_id.as_str()) {
                plan.items.push(row);
            } else {
                plan.needed.push(FavPlanItem {
                    needed_by: Some(pick.title.clone()),
                    ..row
                });
            }
        }
    }
    // A metered connection: the plan says why it asks first.
    let settings = state.settings();
    let month_bytes = crate::traffic::month_total(&root);
    plan.approval = crate::traffic::caution(
        settings.metered,
        settings.metered_warn_mib,
        settings.monthly_limit_mib,
        month_bytes,
        plan.total_bytes,
    )
    .map(|reason| crate::state::dto::ApprovalRequest {
        bytes: plan.total_bytes,
        files: (plan.items.len() + plan.needed.len()) as u64,
        reason,
        month_bytes,
        monthly_limit_mib: settings.monthly_limit_mib,
    });
    Ok(plan)
}

/// What putting the versions in did.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct FavReport {
    pub added: u32,
    pub skipped: Vec<crate::mods::mood::MoodSkipped>,
    /// The files put in, for "Take out what went in".
    pub paths: Vec<String>,
}

/// Puts the chosen versions in, one after another with what each needs, as
/// an installation by mood is filled: a job of the content queue, with
/// progress on `mods://progress` for each file and the job's counts for the
/// whole. One that cannot go in is skipped with its reason.
pub(crate) async fn fav_install<R: Runtime>(
    app: &AppHandle<R>,
    id: InstanceId,
    picks: Vec<FavPick>,
    cancel: &crate::download::CancelToken,
    phase: &crate::install::service::PhaseCallback<'_>,
) -> LauncherResult<FavReport> {
    let picks = picks_of(picks)?;
    let mods = mods(app);
    let claim = mods.content.claim_with_cancel(id, cancel.clone())?;
    let state = app.state::<AppState>();
    state.activity().ensure_instance_idle(id)?;
    crate::mods::online(&state)?;
    let (root, instance) = content::instance_of(&state, id)?;
    let target = content::Target::of(&instance);
    refuse_hidden_picks(&mods.client, &picks).await?;
    let result = mood_work_with_phase(
        app,
        &mods,
        &root,
        id,
        &target,
        MoodWork::Put(&picks),
        &claim.cancel,
        Some(phase),
    )
    .await;
    drop(claim);
    let report = result?;
    if report.added > 0 {
        crate::stats::fav(&state, FavStep::Installed);
    }
    Ok(FavReport {
        added: report.added,
        skipped: report.skipped,
        paths: report.paths,
    })
}

#[derive(Debug, Clone, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct FavUndoPayload {
    /// The finished job of "Downloads" whose files come out.
    pub id: String,
    #[serde(default)]
    pub without_copy: bool,
}

/// Takes out what a folder's job put in ("Take out what went in", from its row in
/// "Downloads"): only files the job kept and the launcher's lock knows, kept first
/// as any removal is. The row then says how many came out.
#[tauri::command]
pub async fn mods_fav_undo<R: Runtime>(
    app: AppHandle<R>,
    request: MutationRequest<FavUndoPayload>,
) -> LauncherResult<usize> {
    crate::state::ledger::validate_request_id(&request.request_id)?;
    let payload = request.payload;
    let state = app.state::<AppState>();
    let nothing = || LauncherError::invalid_input("Nothing is waiting to be taken out.");
    let job = state
        .content_job(&payload.id)
        .filter(|j| j.kind == "fav_install" && j.state == "done" && j.undone.is_none())
        .ok_or_else(nothing)?;
    let id: InstanceId = job.instance_id.parse().map_err(|_| nothing())?;
    let mods = mods(&app);
    let _claim = mods.content.claim(id)?;
    let kept = job.paths.clone();
    let without_copy = payload.without_copy;
    let count = blocking(app.clone(), move |state| {
        let (root, _) = content::instance_of(state, id)?;
        let lock = content::load_lock(&root, id);
        let known: HashSet<&str> = lock.items.iter().map(|e| e.path.as_str()).collect();
        let mut seen = HashSet::new();
        let paths: Vec<String> = kept
            .into_iter()
            .filter(|p| known.contains(p.as_str()) && seen.insert(p.clone()))
            .collect();
        if paths.is_empty() {
            return Ok(0);
        }
        super::keep_before_change(state, id, &paths, without_copy)?;
        for path in &paths {
            content::remove(&root, id, path)?;
        }
        Ok(paths.len())
    })
    .await?;
    if let Some(mut view) = state.content_job(&payload.id) {
        view.paths.clear();
        view.undone = Some(u64::try_from(count).unwrap_or(u64::MAX));
        state.upsert_content_job(view);
    }
    Ok(count)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_change_counts_each_step_once_and_a_rename_not_at_all() {
        let add = |project: &str| FavOp::Add {
            folder: "f1".into(),
            project: project.into(),
        };
        let folder = |id: &str| FavOp::Folder {
            id: id.into(),
            name: "x".into(),
            about: String::new(),
        };
        let had: HashSet<String> = ["f1".to_owned()].into();
        assert_eq!(
            steps_of(&[add("a"), add("b"), folder("f1")], &had),
            [FavStep::Saved]
        );
        assert_eq!(
            steps_of(&[folder("f2"), add("a")], &had),
            [FavStep::Folder, FavStep::Saved]
        );
        let order = FavOp::Order {
            folder: "f1".into(),
            projects: vec!["a".into()],
        };
        assert_eq!(steps_of(&[order], &had), [FavStep::Reordered]);
        let unwait = FavOp::Unwait {
            project: "a".into(),
            game: "1.21.1".into(),
            loader: String::new(),
        };
        assert!(steps_of(&[unwait], &had).is_empty());
    }
}
