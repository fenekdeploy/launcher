//! A crash search in the launcher: the runner that starts the game, and
//! the start, resume and put-back the commands call.

use std::sync::Arc;
use std::time::{Duration, Instant};

use tauri::{AppHandle, Emitter, Manager, Runtime};

use super::ledger::Ledger;
use super::{Ask, Bisect, Crash, Dirs, End, Outcome, Runner, Seen, Start, Status, Turn, Why};
use crate::error::{ErrorCode, LauncherError, LauncherResult};
use crate::install::service::BoxFuture;
use crate::launch::service::LaunchService;
use crate::state::AppState;
use crate::state::dto::RunState;
use crate::storage::paths::InstanceId;

/// The event the interface follows a search by.
pub const EVENT: &str = "bisect_changed";
/// How often a run is looked at, and how long a busy launcher (another game,
/// an install) is waited for before a run.
const LOOK: Duration = Duration::from_millis(500);
const BUSY_WAIT: Duration = Duration::from_secs(30 * 60);
/// The part of the game's log read for its window.
const LOG_READ: u64 = 4 * 1024 * 1024;

fn notify<R: Runtime>(app: &AppHandle<R>, id: InstanceId, status: &Status) {
    let _ = app.emit(
        EVENT,
        serde_json::json!({ "instanceId": id, "status": status }),
    );
}

/// Starts the game for one run of a search and waits for its end.
pub struct GameRunner<R: Runtime> {
    pub launcher: Arc<LaunchService>,
    pub app: AppHandle<R>,
    pub instance: InstanceId,
}

fn shown_window(path: &std::path::Path) -> bool {
    use std::io::Read as _;
    let mut text = Vec::new();
    std::fs::File::open(path)
        .and_then(|f| f.take(LOG_READ).read_to_end(&mut text))
        .is_ok()
        && crate::launch::logs::shows_game_window(&String::from_utf8_lossy(&text))
}

impl<R: Runtime> Runner for GameRunner<R> {
    fn run<'a>(&'a self, turn: &'a Turn) -> BoxFuture<'a, LauncherResult<Seen>> {
        Box::pin(async move {
            let state = self.app.state::<AppState>();
            let mode = self.launcher.mode_for(self.instance);
            run_once(&self.launcher, &state, self.instance, mode, turn).await
        })
    }
}

/// One run of a search: starts the game as `mode` with the probe and waits for
/// its end, asking the player when nothing says whether the menu was shown.
/// The game test plays searches through it too.
pub async fn run_once(
    launcher: &LaunchService,
    state: &AppState,
    instance: InstanceId,
    mode: crate::launch::service::LaunchMode,
    turn: &Turn,
) -> LauncherResult<Seen> {
    let cancelled = || LauncherError::new(ErrorCode::OperationCancelled, "The search was stopped.");
    let waiting = Instant::now();
    let started = loop {
        if turn.stop.is_cancelled() {
            return Err(cancelled());
        }
        let request = uuid::Uuid::new_v4().to_string();
        let launched = match &turn.world {
            Some(world) => {
                launcher
                    .launch_world_probe_as(&request, instance, mode.clone(), world.seconds)
                    .await
            }
            None => {
                launcher
                    .launch_probe_as(&request, instance, mode.clone())
                    .await
            }
        };
        match launched {
            Ok(run) => break run,
            // Another game or an install: the search waits its turn.
            Err(e)
                if matches!(e.code, ErrorCode::AppBusy | ErrorCode::InstanceBusy)
                    && waiting.elapsed() < BUSY_WAIT =>
            {
                tokio::select! {
                    () = tokio::time::sleep(Duration::from_secs(5)) => {}
                    () = turn.stop.cancelled() => return Err(cancelled()),
                }
            }
            Err(e) => return Err(e),
        }
    };
    let run_id = started.run_id.clone();
    let armed = started.probe.is_some_and(|p| p.armed);
    let log = state.data_root().map(|root| {
        root.run_logs(uuid::Uuid::parse_str(&run_id).unwrap_or_default())
            .join("output.log")
    });
    let ran = Instant::now();
    let (mut asked, mut answered, mut stopping) = (false, None, false);
    let ended = loop {
        tokio::time::sleep(LOOK).await;
        if let Some(run) = state
            .snapshot()
            .last_run
            .filter(|r| r.run_id == run_id && r.ended_at.is_some())
        {
            break run;
        }
        if turn.stop.is_cancelled() && !stopping {
            stopping = true;
            launcher.stop(&run_id);
        }
        // The game's window is up and nothing will say when the menu is:
        // the player is asked. With the skins mod's word, only after the wait, and a
        // world is always played for its time first.
        let window = !armed && turn.world.is_none() && log.as_deref().is_some_and(shown_window);
        if !asked && !stopping && (window || ran.elapsed() > turn.wait) {
            asked = true;
            turn.ask.set(true);
        }
        if asked
            && answered.is_none()
            && let Some(opened) = turn.ask.take()
        {
            answered = Some(opened);
            turn.ask.set(false);
            stopping = true;
            launcher.stop(&run_id);
        }
    };
    turn.ask.set(false);
    if turn.stop.is_cancelled() {
        return Err(cancelled());
    }
    // A run that never started the game (a failed preflight) stops the search.
    if ended.state == RunState::Failed
        && ended.diagnosis.is_none()
        && let Some(error) = ended.error
        && ended.exit_code.is_none()
    {
        return Err(error);
    }
    Ok(Seen {
        menu: answered == Some(true) || ended.probe.is_some_and(|p| p.menu),
        crash: answered
            .is_none()
            .then(|| ended.diagnosis.as_ref().map(Crash::of))
            .flatten(),
    })
}

fn dirs(state: &AppState, id: InstanceId) -> LauncherResult<Dirs> {
    let root = state.require_data_root()?;
    Ok(Dirs {
        instance: root.instance_dir(id),
        game: root.game_dir(id),
    })
}

/// What the crash window offers: how many jars a search would look at, and
/// about how many runs and minutes it takes.
#[derive(Debug, Clone, Copy, PartialEq, Eq, serde::Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Offer {
    pub mods: u32,
    pub runs: u32,
    pub minutes: u32,
}

/// Whether a search can start for the crash of the run `run_id`, the
/// installation's last: a loader, at least [`super::MIN_MODS`] jars that can be
/// searched, and no search left unfinished. `None` when it cannot.
pub async fn offer<R: Runtime>(
    app: &AppHandle<R>,
    id: InstanceId,
    run_id: &str,
    world: Option<&str>,
) -> LauncherResult<Option<Offer>> {
    let state = app.state::<AppState>();
    let Some(instance) = state.instance(id) else {
        return Ok(None);
    };
    let Some(run) = state
        .snapshot()
        .last_run
        .filter(|r| r.run_id == run_id && r.instance_id == Some(id) && r.probe.is_none())
    else {
        return Ok(None);
    };
    if instance.loader.is_none() || run.diagnosis.is_none() {
        return Ok(None);
    }
    let dirs = dirs(&state, id)?;
    if super::unfinished(&dirs.instance) {
        return Ok(None);
    }
    let crash_seconds = run
        .duration_ms
        .map_or(60, |ms| u32::try_from(ms / 1000).unwrap_or(u32::MAX));
    let world = match world {
        Some(folder) => match playable(&instance, &dirs.game, folder, crash_seconds).await {
            Some(world) => Some(world),
            None => return Ok(None),
        },
        None => None,
    };
    let root = state.data_root();
    let lock = root
        .as_ref()
        .map(|root| crate::mods::content::load_lock(root, id))
        .unwrap_or_default();
    let target = crate::mods::content::Target::of(&instance);
    let loader = target.setup().map(|s| s.loader);
    let version = instance.version_id.clone();
    let game = dirs.game;
    let mods = tokio::task::spawn_blocking(move || {
        super::ledger::scan(&game, &lock, loader, &version).map(|s| s.files.len())
    })
    .await
    .ok()
    .flatten()
    .unwrap_or(0);
    if mods < super::MIN_MODS {
        return Ok(None);
    }
    let (runs, minutes) = match &world {
        Some(world) => super::estimate_world(mods, world),
        None => super::estimate(mods, crash_seconds),
    };
    Ok(Some(Offer {
        mods: u32::try_from(mods).unwrap_or(u32::MAX),
        runs,
        minutes,
    }))
}

/// The world to search in: a game that opens worlds, a skins mod that says when
/// one has played, and a world that is there and small enough to copy.
async fn playable(
    instance: &crate::storage::models::InstanceFile,
    game: &std::path::Path,
    folder: &str,
    crash_seconds: u32,
) -> Option<super::world::World> {
    let loader = instance.loader.as_ref().map(|l| l.kind);
    if !crate::skins_mod::probes_worlds(&instance.version_id, loader) {
        return None;
    }
    let world = super::world::World::new(folder, crash_seconds)?;
    let source = super::world::source(game, &world.folder)?;
    tokio::task::spawn_blocking(move || super::world::size(&source))
        .await
        .ok()
        .flatten()?;
    Some(world)
}

/// The status of an installation's search.
pub fn status<R: Runtime>(app: &AppHandle<R>, id: InstanceId) -> LauncherResult<Status> {
    let state = app.state::<AppState>();
    let dirs = dirs(&state, id)?;
    Ok(app.state::<Arc<Bisect>>().status(id, &dirs.instance))
}

/// Checks that nothing else works in the installation now.
fn idle<R: Runtime>(app: &AppHandle<R>, id: InstanceId) -> LauncherResult<()> {
    let state = app.state::<AppState>();
    state.activity().ensure_instance_idle(id)?;
    app.state::<Arc<crate::mods::Mods>>()
        .content
        .ensure_idle(id)?;
    if state
        .current_run()
        .is_some_and(|r| r.instance_id == Some(id))
    {
        return Err(LauncherError::new(
            ErrorCode::InstanceBusy,
            "The game for this installation is running.",
        ));
    }
    Ok(())
}

/// Starts a search for the crash of the run `run_id`, the installation's last.
pub async fn start<R: Runtime>(
    app: &AppHandle<R>,
    launcher: Arc<LaunchService>,
    id: InstanceId,
    run_id: &str,
    world: Option<&str>,
) -> LauncherResult<Status> {
    let state = app.state::<AppState>();
    let instance = state.require_instance(id)?;
    if instance.loader.is_none() {
        return Err(LauncherError::invalid_input(
            "You can only search mods in an installation with a mod loader.",
        ));
    }
    let run = state
        .snapshot()
        .last_run
        .filter(|r| r.run_id == run_id && r.instance_id == Some(id) && r.probe.is_none())
        .ok_or_else(|| {
            LauncherError::invalid_input("This crash is no longer from the last run.")
        })?;
    let diagnosis = run
        .diagnosis
        .ok_or_else(|| LauncherError::invalid_input("The game didn’t crash during this run."))?;
    let dirs = dirs(&state, id)?;
    let crash_seconds = run
        .duration_ms
        .map_or(60, |ms| u32::try_from(ms / 1000).unwrap_or(u32::MAX));
    let world = match world {
        Some(folder) => Some(
            playable(&instance, &dirs.game, folder, crash_seconds)
                .await
                .ok_or_else(|| LauncherError::invalid_input("You can’t search in this world."))?,
        ),
        None => None,
    };
    let bisect = Arc::clone(&app.state::<Arc<Bisect>>());
    match bisect.status(id, &dirs.instance) {
        Status::Unfinished { .. } | Status::Damaged => {
            return Err(LauncherError::new(
                ErrorCode::InstanceBusy,
                "A search in this installation isn’t finished. Continue it first, or put the files back as they were.",
            ));
        }
        Status::Reading | Status::Running { .. } => return Err(super::busy()),
        Status::Idle | Status::Done(_) => {}
    }
    idle(app, id)?;
    let (stop, ask) = bisect.begin(id)?;
    notify(app, id, &Status::Reading);
    let root = state.data_root();
    let lock = root
        .as_ref()
        .map(|root| crate::mods::content::load_lock(root, id))
        .unwrap_or_default();
    let target = crate::mods::content::Target::of(&instance);
    let meta_loader = target.setup().map(|s| s.loader);
    let (signature, kind) = (
        diagnosis.signature.clone(),
        crate::console::name(&diagnosis.kind),
    );
    let version = instance.version_id.clone();
    let crash_run = run.run_id.clone();
    let app = app.clone();
    tauri::async_runtime::spawn(async move {
        let mods = Arc::clone(&app.state::<Arc<crate::mods::Mods>>());
        let Ok(_claim) = mods.content.claim_for_search(id) else {
            finish(&app, id, &bisect, stopped(Why::Failed));
            return;
        };
        let game = dirs.game.clone();
        let prepared = tokio::task::spawn_blocking(move || {
            super::prepare(
                &game,
                &Start {
                    signature: &signature,
                    kind: &kind,
                    crash_seconds,
                    loader: meta_loader,
                    version: &version,
                    lock: &lock,
                    crash_run: Some(&crash_run),
                    world,
                },
            )
        })
        .await
        .ok()
        .flatten();
        let Some(ledger) = prepared else {
            finish(&app, id, &bisect, stopped(Why::Failed));
            return;
        };
        state_console(&app, "Crash search: started");
        run_search(&app, launcher, id, ledger, &dirs, (stop, ask), &bisect).await;
    });
    Ok(Status::Reading)
}

/// Goes on with a search a closed launcher left.
pub fn resume<R: Runtime>(
    app: &AppHandle<R>,
    launcher: Arc<LaunchService>,
    id: InstanceId,
) -> LauncherResult<Status> {
    let state = app.state::<AppState>();
    let dirs = dirs(&state, id)?;
    let bisect = Arc::clone(&app.state::<Arc<Bisect>>());
    if bisect.running(id) {
        return Err(super::busy());
    }
    let ledger = match Ledger::load(&dirs.instance) {
        Ok(Some(ledger)) => ledger,
        Ok(None) => {
            return Err(LauncherError::invalid_input(
                "There’s no unfinished search.",
            ));
        }
        Err(_) => return Err(damaged()),
    };
    idle(app, id)?;
    let (stop, ask) = bisect.begin(id)?;
    let app = app.clone();
    tauri::async_runtime::spawn(async move {
        let mods = Arc::clone(&app.state::<Arc<crate::mods::Mods>>());
        let Ok(_claim) = mods.content.claim_for_search(id) else {
            finish(&app, id, &bisect, stopped(Why::Failed));
            return;
        };
        state_console(&app, "Crash search: going on after a restart");
        run_search(&app, launcher, id, ledger, &dirs, (stop, ask), &bisect).await;
    });
    Ok(Status::Reading)
}

fn damaged() -> LauncherError {
    LauncherError::new(
        ErrorCode::InvalidInput,
        "The search record is damaged. Check the installation’s mods by hand.",
    )
}

/// Puts the files of a search a closed launcher left back, without going on.
pub async fn put_back<R: Runtime>(app: &AppHandle<R>, id: InstanceId) -> LauncherResult<Status> {
    let state = app.state::<AppState>();
    let dirs = dirs(&state, id)?;
    let bisect = Arc::clone(&app.state::<Arc<Bisect>>());
    if bisect.running(id) {
        return Err(super::busy());
    }
    let ledger = match Ledger::load(&dirs.instance) {
        Ok(Some(ledger)) => ledger,
        Ok(None) => return Ok(Status::Idle),
        Err(_) => return Err(damaged()),
    };
    idle(app, id)?;
    let mods = Arc::clone(&app.state::<Arc<crate::mods::Mods>>());
    let _claim = mods.content.claim_for_search(id)?;
    let (_stop, _ask) = bisect.begin(id)?;
    let restored = super::put_back(&ledger, &dirs).await;
    state_console(
        &app.clone(),
        if restored.is_clean() {
            "Crash search: files put back and checked"
        } else {
            "Crash search: files put back, some not as before"
        },
    );
    let outcome = Outcome {
        end: End::Stopped { why: Why::Player },
        runs: ledger.runs,
        restored,
        crash_run: ledger.crash_run.clone(),
    };
    remember(app, &outcome);
    let status = Status::Done(outcome);
    bisect.set(id, status.clone());
    notify(app, id, &status);
    Ok(status)
}

/// Stops a running search; its files come back as it ends.
pub fn stop<R: Runtime>(app: &AppHandle<R>, id: InstanceId) -> bool {
    app.state::<Arc<Bisect>>().stop(id)
}

/// The player's answer to "Did the game open?".
pub fn answer<R: Runtime>(app: &AppHandle<R>, id: InstanceId, opened: bool) -> bool {
    app.state::<Arc<Bisect>>().answer(id, opened)
}

/// Forgets a finished search's result, or a damaged record of one.
pub fn dismiss<R: Runtime>(app: &AppHandle<R>, id: InstanceId) -> LauncherResult<Status> {
    let state = app.state::<AppState>();
    let dirs = dirs(&state, id)?;
    let bisect = app.state::<Arc<Bisect>>();
    match bisect.status(id, &dirs.instance) {
        Status::Done(_) => bisect.dismiss(id),
        // A damaged record cannot say what to put back; it goes on request, kept
        // aside by the document store as a `.corrupt` copy.
        Status::Damaged => Ledger::remove(&dirs.instance),
        _ => {}
    }
    let status = bisect.status(id, &dirs.instance);
    notify(app, id, &status);
    Ok(status)
}

fn stopped(why: Why) -> Status {
    Status::Done(Outcome {
        end: End::Stopped { why },
        runs: 0,
        restored: super::ledger::Restored::default(),
        crash_run: None,
    })
}

fn finish<R: Runtime>(app: &AppHandle<R>, id: InstanceId, bisect: &Bisect, status: Status) {
    bisect.set(id, status.clone());
    notify(app, id, &status);
}

/// Fixed words only: nothing about the mods goes to the console or the logs.
fn state_console<R: Runtime>(app: &AppHandle<R>, words: &'static str) {
    app.state::<AppState>().console().info(words);
}

async fn run_search<R: Runtime>(
    app: &AppHandle<R>,
    launcher: Arc<LaunchService>,
    id: InstanceId,
    ledger: Ledger,
    dirs: &Dirs,
    (stop, ask): (crate::download::CancelToken, Arc<Ask>),
    bisect: &Arc<Bisect>,
) {
    {
        let (app, bisect) = (app.clone(), Arc::clone(bisect));
        ask.on_change(move |asking| {
            if let Some(status) = bisect.asking(id, asking) {
                notify(&app, id, &status);
            }
        });
    }
    let turn = Turn {
        wait: ledger.world.as_ref().map_or_else(
            || super::wait_for(ledger.wait_seconds),
            super::world::World::wait,
        ),
        stop,
        ask,
        world: ledger.world.clone(),
    };
    let runner = GameRunner {
        launcher,
        app: app.clone(),
        instance: id,
    };
    let report = {
        let (app, bisect) = (app.clone(), Arc::clone(bisect));
        move |status: Status| {
            bisect.set(id, status.clone());
            notify(&app, id, &status);
        }
    };
    let outcome = super::drive(ledger, dirs, &runner, &turn, &report).await;
    state_console(
        app,
        match outcome.end {
            End::Found { .. } => "Crash search: found",
            End::NotMods => "Crash search: the game crashes without mods",
            End::NotAgain => "Crash search: the crash did not come back",
            End::Stopped { .. } => "Crash search: stopped, files put back",
        },
    );
    remember(app, &outcome);
    finish(app, id, bisect, Status::Done(outcome));
}

/// Keeps the result beside the crash's run for its report, and counts the
/// end (off with the statistics).
fn remember<R: Runtime>(app: &AppHandle<R>, outcome: &Outcome) {
    let record = super::result::Record::of(outcome);
    let state = app.state::<AppState>();
    crate::stats::event(&state, crate::stats::Area::CrashSearch, record.stats_word());
    let run = outcome
        .crash_run
        .as_deref()
        .filter(|r| super::ledger::run_id(r))
        .and_then(|r| uuid::Uuid::parse_str(r).ok());
    if let (Some(run), Some(root)) = (run, state.data_root()) {
        record.save(&root.run_logs(run));
    }
}
