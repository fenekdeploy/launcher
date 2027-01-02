//! Commands of the content queue (`mods::queue`): a dialog queues its work
//! and closes, one worker carries the jobs out in order, and "Downloads" shows
//! each with its progress, a cancel, and "Try again without a copy" where the copy
//! of the worlds failed.

use std::sync::Mutex;

use serde::{Deserialize, Serialize};
use tauri::{AppHandle, Emitter, Manager, Runtime};

use super::{
    ModsInstallPayload, install_mods, install_world, mods, mods_plan_for, mood_add, mood_update,
};
use crate::error::{ErrorCode, LauncherError, LauncherResult};
use crate::mods::content::Progress;
use crate::mods::queue::{Cancelled, ContentJob, ContentWork, UpdateStep};
use crate::state::AppState;
use crate::state::activity::ActivityRegistry;
use crate::state::dto::{ContentJobView, InstallState, MutationRequest};
use crate::storage::paths::InstanceId;

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct ModsEnqueueContentPayload {
    pub instance_id: InstanceId,
    /// What it adds or updates, as the player saw it.
    pub title: String,
    pub work: ContentWork,
}

/// Queues content work on an installation; the job's id. The installation must
/// exist and its game may not run now. While it is being installed or repaired the job
/// waits in "Downloads" (`give_way`); the work's own checks run when its turn comes.
#[tauri::command]
pub fn mods_enqueue_content<R: Runtime>(
    app: AppHandle<R>,
    request: MutationRequest<ModsEnqueueContentPayload>,
) -> LauncherResult<String> {
    crate::state::ledger::validate_request_id(&request.request_id)?;
    let payload = request.payload;
    let state = app.state::<AppState>();
    state.require_instance(payload.instance_id)?;
    state.activity().ensure_game_closed(payload.instance_id)?;
    let job = ContentJob {
        id: uuid::Uuid::new_v4().to_string(),
        instance_id: payload.instance_id,
        title: crate::mods::line(&payload.title, 256),
        work: payload.work,
        cancel: crate::download::CancelToken::new(),
    };
    enqueue(&app, job)
}

/// Queues work the launcher itself starts, such as a synced installation's mods;
/// its checks run when its turn comes.
pub(crate) fn enqueue_work<R: Runtime>(
    app: &AppHandle<R>,
    instance_id: InstanceId,
    title: &str,
    work: ContentWork,
) -> LauncherResult<String> {
    enqueue(
        app,
        ContentJob {
            id: uuid::Uuid::new_v4().to_string(),
            instance_id,
            title: crate::mods::line(title, 256),
            work,
            cancel: crate::download::CancelToken::new(),
        },
    )
}

/// Puts a job in the queue and in "Downloads", and starts the worker if none runs.
fn enqueue<R: Runtime>(app: &AppHandle<R>, job: ContentJob) -> LauncherResult<String> {
    let id = job.id.clone();
    let view = waiting_view(&job);
    let start = mods(app).queue.push(job)?;
    app.state::<AppState>().upsert_content_job(view);
    if start {
        let app = app.clone();
        tauri::async_runtime::spawn(async move { run_content_queue(&app).await });
    }
    Ok(id)
}

fn waiting_view(job: &ContentJob) -> ContentJobView {
    let total = match &job.work {
        ContentWork::UpdateAll { steps } => u64::try_from(steps.len()).unwrap_or(u64::MAX),
        ContentWork::FavInstall { picks } => u64::try_from(picks.len()).unwrap_or(u64::MAX),
        _ => 0,
    };
    ContentJobView {
        id: job.id.clone(),
        instance_id: job.instance_id.to_string(),
        kind: job.work.kind().to_owned(),
        title: job.title.clone(),
        state: "waiting".to_owned(),
        phase: None,
        bytes: 0,
        total_bytes: 0,
        done: 0,
        total,
        failed: 0,
        world: None,
        error: None,
        paths: Vec::new(),
        undone: None,
    }
}

#[derive(Debug, Clone, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct ModsContentJobPayload {
    pub id: String,
}

/// Stops a waiting or running job, or clears a finished one from "Downloads".
#[tauri::command]
pub fn mods_cancel_content<R: Runtime>(
    app: AppHandle<R>,
    request: MutationRequest<ModsContentJobPayload>,
) -> LauncherResult<bool> {
    crate::state::ledger::validate_request_id(&request.request_id)?;
    let id = &request.payload.id;
    let state = app.state::<AppState>();
    Ok(match mods(&app).queue.cancel(id) {
        // A running job says it was cancelled when it stops.
        Cancelled::Running => true,
        Cancelled::Waiting | Cancelled::Unknown => state.remove_content_job(id),
    })
}

/// A job that failed at copying the worlds goes again without the copy;
/// the new job's id.
#[tauri::command]
pub fn mods_retry_content_without_copy<R: Runtime>(
    app: AppHandle<R>,
    request: MutationRequest<ModsContentJobPayload>,
) -> LauncherResult<String> {
    crate::state::ledger::validate_request_id(&request.request_id)?;
    let id = &request.payload.id;
    let state = app.state::<AppState>();
    let job = retries()
        .lock()
        .unwrap_or_else(std::sync::PoisonError::into_inner)
        .remove(id);
    let (Some(view), Some(job)) = (state.content_job(id), job) else {
        return Err(LauncherError::invalid_input(
            "Nothing is waiting to be tried again.",
        ));
    };
    let Some(work) = job.work.without_copy().filter(|_| {
        view.error
            .as_ref()
            .is_some_and(crate::mods::content::rollback::is_copy_failure)
    }) else {
        return Err(LauncherError::invalid_input(
            "Nothing is waiting to be tried again.",
        ));
    };
    state.remove_content_job(id);
    enqueue(
        &app,
        ContentJob {
            id: uuid::Uuid::new_v4().to_string(),
            instance_id: job.instance_id,
            title: job.title,
            work,
            cancel: crate::download::CancelToken::new(),
        },
    )
}

/// Failed jobs kept for "Try again without a copy", by id.
fn retries() -> &'static Mutex<std::collections::HashMap<String, ContentJob>> {
    static RETRIES: std::sync::OnceLock<Mutex<std::collections::HashMap<String, ContentJob>>> =
        std::sync::OnceLock::new();
    RETRIES.get_or_init(Mutex::default)
}

/// The worker: carries the queued jobs out one by one until none waits.
async fn run_content_queue<R: Runtime>(app: &AppHandle<R>) {
    let mods = mods(app);
    while let Some(job) = mods.queue.next() {
        let id = job.id.clone();
        run_job(app, job).await;
        mods.queue.finish(&id);
    }
}

/// The view a job's progress writes into, published at most once per percent.
struct Live<'a, R: Runtime> {
    app: &'a AppHandle<R>,
    view: Mutex<ContentJobView>,
}

impl<R: Runtime> Live<'_, R> {
    fn change(&self, change: impl FnOnce(&mut ContentJobView)) {
        let mut view = self
            .view
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner);
        let before = view.clone();
        change(&mut view);
        let percent = |v: &ContentJobView| {
            v.bytes
                .saturating_mul(100)
                .checked_div(v.total_bytes)
                .unwrap_or(0)
        };
        let same = before.phase == view.phase
            && percent(&before) == percent(&view)
            && before.done == view.done
            && before.failed == view.failed
            && before.state == view.state;
        if !same {
            self.app
                .state::<AppState>()
                .upsert_content_job(view.clone());
        }
    }

    /// A content step's progress, also sent as `mods://progress` for the
    /// installation's own page.
    fn progress(&self, progress: Progress) {
        let phase = progress.phase;
        if matches!(phase, "fetching" | "downloading" | "unpacking") {
            self.change(|v| {
                v.phase = Some(phase.to_owned());
                v.bytes = progress.bytes;
                v.total_bytes = progress.total_bytes;
            });
        }
        let _ = self.app.emit(crate::mods::PROGRESS_EVENT, progress);
    }
}

/// How long a job waits between looks at the install queue.
const GIVE_WAY: std::time::Duration = std::time::Duration::from_secs(1);

/// A job waits while an install, a repair or another copy holds the installations:
/// its copy before the change takes the same permit and would fail
/// (find-bugs P7). A game that runs is not waited for; the copy says so then, and the
/// player can go on without it.
async fn give_way(
    activity: &ActivityRegistry,
    id: InstanceId,
    cancel: &crate::download::CancelToken,
) {
    let held = || {
        activity
            .current()
            .is_some_and(|a| a.kind != crate::storage::models::OperationKind::Launch)
            // Its own copy or transfer beside another installation's game.
            || (activity.ensure_instance_idle(id).is_err()
                && activity.ensure_game_closed(id).is_ok())
    };
    while !cancel.is_cancelled() && held() {
        tokio::select! {
            () = tokio::time::sleep(GIVE_WAY) => {}
            () = cancel.cancelled() => {}
        }
    }
}

async fn run_job<R: Runtime>(app: &AppHandle<R>, job: ContentJob) {
    let state = app.state::<AppState>();
    // The installation is busy until the job ends: a report's log says with what.
    let short: String = job.id.chars().take(8).collect();
    let said = format!("content job {short} ({})", job.work.kind());
    give_way(state.activity(), job.instance_id, &job.cancel).await;
    if job.cancel.is_cancelled() {
        state.console().info(format!("{said}: cancelled"));
        state.remove_content_job(&job.id);
        return;
    }
    state.console().info(format!("{said}: started"));
    let mut view = waiting_view(&job);
    view.state = "running".to_owned();
    state.upsert_content_job(view.clone());
    let live = Live {
        app,
        view: Mutex::new(view),
    };
    let emit = |p: Progress| live.progress(p);
    let id = job.instance_id;
    let result: LauncherResult<()> = match &job.work {
        ContentWork::Mods {
            version,
            world,
            replaces,
            without_copy,
        } => {
            let payload = ModsInstallPayload {
                instance_id: id,
                version: version.clone(),
                world: world.clone(),
                replaces: replaces.clone(),
                without_copy: *without_copy,
            };
            install_mods(app, &payload, &job.cancel, &emit)
                .await
                .map(|_| ())
        }
        ContentWork::World { version } => install_world(app, id, version, &job.cancel, &emit)
            .await
            .map(|world| live.change(|v| v.world = Some(world))),
        ContentWork::UpdateAll { steps } => update_all(app, id, steps, &job.cancel, &live).await,
        ContentWork::MoodUpdate { without_copy } => {
            let report = mood_update(app, id, *without_copy, &job.cancel, &mood_phase(&live)).await;
            report.map(|r| mood_counted(&live, &r))
        }
        ContentWork::MoodAdd {
            block,
            without_copy,
        } => {
            let report = mood_add(
                app,
                id,
                block,
                *without_copy,
                &job.cancel,
                &mood_phase(&live),
            )
            .await;
            report.map(|r| mood_counted(&live, &r))
        }
        ContentWork::FavInstall { picks } => {
            let report =
                super::favs::fav_install(app, id, picks.clone(), &job.cancel, &mood_phase(&live))
                    .await;
            report.map(|r| {
                let failed = r.skipped.iter().filter(|s| s.reason != "there").count();
                live.change(|v| {
                    v.done = u64::from(r.added);
                    v.failed = u64::try_from(failed).unwrap_or(u64::MAX);
                    v.paths = r.paths;
                });
            })
        }
    };
    let mut view = live
        .view
        .into_inner()
        .unwrap_or_else(std::sync::PoisonError::into_inner);
    view.phase = None;
    match &result {
        Ok(()) => state.console().info(format!("{said}: done")),
        Err(e) if e.code == ErrorCode::OperationCancelled => {
            state.console().info(format!("{said}: cancelled"));
        }
        Err(e) => state
            .console()
            .warn(format!("{said}: failed — {}", e.message)),
    }
    match result {
        Ok(()) => {
            view.state = "done".to_owned();
            state.upsert_content_job(view);
        }
        // A stopped job leaves "Downloads": the player asked for it.
        Err(e) if e.code == ErrorCode::OperationCancelled => {
            state.remove_content_job(&job.id);
        }
        Err(e) => {
            view.state = "failed".to_owned();
            view.error = Some(e);
            if job.work.without_copy().is_some() {
                let mut kept = retries()
                    .lock()
                    .unwrap_or_else(std::sync::PoisonError::into_inner);
                // Only the failed jobs "Downloads" still lists can be tried again.
                kept.retain(|id, _| state.content_job(id).is_some());
                kept.insert(job.id.clone(), job);
            }
            state.upsert_content_job(view);
        }
    }
}

/// A mood's work reports how many of its mods are in so far.
fn mood_phase<'a, R: Runtime>(
    live: &'a Live<'_, R>,
) -> impl Fn(InstallState, Option<(u64, u64)>) + Send + Sync + 'a {
    move |_, counts| {
        if let Some((done, total)) = counts {
            live.change(|v| {
                v.done = done;
                v.total = total;
            });
        }
    }
}

/// What a mood's work put in, and what it could not: a mod already there is not
/// counted as failed.
fn mood_counted<R: Runtime>(live: &Live<'_, R>, report: &crate::mods::mood::MoodReport) {
    let skipped = report
        .skipped
        .iter()
        .filter(|s| s.reason != "there")
        .count();
    live.change(|v| {
        v.done = u64::from(report.added);
        v.failed = u64::try_from(skipped).unwrap_or(u64::MAX);
    });
}

/// "Update all": each file planned and, when nothing is missing or in the way
/// and no metered question waits, updated; one that cannot go is counted and
/// left for the player to open. A cancel stops the whole job.
async fn update_all<R: Runtime>(
    app: &AppHandle<R>,
    id: InstanceId,
    steps: &[UpdateStep],
    cancel: &crate::download::CancelToken,
    live: &Live<'_, R>,
) -> LauncherResult<()> {
    let emit = |p: Progress| live.progress(p);
    let mut failed = 0_u64;
    for (index, step) in steps.iter().enumerate() {
        if cancel.is_cancelled() {
            return Err(LauncherError::new(
                ErrorCode::OperationCancelled,
                "The update was cancelled.",
            ));
        }
        let payload = ModsInstallPayload {
            instance_id: id,
            version: step.to_version_id.clone(),
            world: datapack_world(&step.path),
            replaces: Some(step.path.clone()),
            without_copy: false,
        };
        let ready = mods_plan_for(app, &payload)
            .await
            .is_ok_and(|(_, plan)| plan.ready() && plan.approval.is_none());
        let went = if ready {
            match install_mods(app, &payload, cancel, &emit).await {
                Ok(_) => true,
                Err(e) if e.code == ErrorCode::OperationCancelled => return Err(e),
                Err(_) => false,
            }
        } else {
            false
        };
        if !went {
            failed += 1;
        }
        let done = u64::try_from(index + 1).unwrap_or(u64::MAX);
        live.change(|v| {
            v.done = done;
            v.failed = failed;
        });
    }
    Ok(())
}

/// The world a data pack at `path` belongs to (`saves/<world>/datapacks/...`).
fn datapack_world(path: &str) -> Option<String> {
    let rest = path.strip_prefix("saves/")?;
    let (world, rest) = rest.split_once('/')?;
    rest.starts_with("datapacks/").then(|| world.to_owned())
}

#[cfg(test)]
mod tests {
    use std::time::Duration;

    use super::{ActivityRegistry, datapack_world, give_way};
    use crate::download::CancelToken;
    use crate::storage::models::OperationKind;
    use crate::storage::paths::InstanceId;

    /// Whether a job on `id` still waits after a look at the installations.
    async fn waits(activity: &ActivityRegistry, id: InstanceId) -> bool {
        let cancel = CancelToken::new();
        tokio::time::timeout(Duration::from_millis(50), give_way(activity, id, &cancel))
            .await
            .is_err()
    }

    #[tokio::test]
    async fn a_job_waits_for_the_install_and_goes_once_it_ends() {
        let activity = ActivityRegistry::new();
        let id = InstanceId::generate();
        let install = activity
            .try_acquire(OperationKind::Install, Some(id), "install")
            .unwrap();
        assert!(activity.ensure_game_closed(id).is_ok());
        assert!(waits(&activity, id).await);
        drop(install);
        assert!(!waits(&activity, id).await);
    }

    #[tokio::test]
    async fn a_job_waits_for_a_copy_beside_another_game_and_stops_when_cancelled() {
        let activity = ActivityRegistry::new();
        let id = InstanceId::generate();
        let _game = activity
            .try_acquire(OperationKind::Launch, Some(InstanceId::generate()), "run")
            .unwrap();
        assert!(!waits(&activity, id).await);
        let _copy = activity.hold_instance(OperationKind::Backup, id).unwrap();
        assert!(waits(&activity, id).await);
        let cancel = CancelToken::new();
        cancel.cancel();
        give_way(&activity, id, &cancel).await;
    }

    #[test]
    fn a_data_pack_names_its_world_and_other_files_none() {
        assert_eq!(
            datapack_world("saves/My World/datapacks/vanilla+.zip").as_deref(),
            Some("My World")
        );
        assert_eq!(datapack_world("mods/sodium.jar"), None);
        assert_eq!(datapack_world("saves/My World/region/r.0.0.mca"), None);
        assert_eq!(datapack_world("saves/"), None);
    }
}
