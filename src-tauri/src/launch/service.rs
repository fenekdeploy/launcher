//! `launch_game`: preflight, compile, spawn and supervise one Minecraft run
//!.
//!
//!
//! Preflight holds the global activity permit and checks the install lock, the
//! locked files (existence and size), the runtime tree and the locked metadata,
//! projects the selected asset index and then asks the account service for fresh
//! access. Any failure ends the run before a process exists; files that need
//! repair mark the installation `repair_required`. Cancellation is honoured up to
//! the spawn; afterwards only an explicit Stop ends the game. The permit is
//! released only after the game exited, output was drained and the run folder
//! was cleaned up.

use std::collections::{HashMap, HashSet, VecDeque};
use std::path::{Path, PathBuf};
use std::process::Command;
use std::sync::{Arc, Mutex, PoisonError};
use std::time::Instant;

use chrono::Utc;
use uuid::Uuid;

use super::argfile;
use super::compile::{self, LaunchIdentity, LaunchInputs};
use super::logs::{self, RunLog};
use super::redact::Redactor;
use crate::download::CancelToken;
use crate::download::transport::HttpTransport;
use crate::error::{ErrorCode, LauncherError, LauncherResult};
use crate::install::lock;
use crate::install::service::{BoxFuture, PlanSource, StateAccess};
use crate::lifecycle::child::{self, OutputLine, OutputTail, Stream, Supervised};
use crate::runtime::{self, Verification};
use crate::secrets::SecretString;
use crate::skins_mod;
use crate::state::dto::{RunKind, RunState, RunSummary};
use crate::storage::models::{
    InstallLock, InstallationHealth, LastResult, OperationKind, Outcome, ProfileRef,
};
use crate::storage::paths::{DataRoot, InstanceId, SafeName};
use crate::storage::reconcile::{self, LockState};

/// Everything preflight produced for the spawn.
struct Prepared {
    start: Start,
    secrets: Vec<String>,
    run_dir: PathBuf,
    java: PathBuf,
    /// A probe run whose skins mod writes when the menu is shown.
    armed: bool,
    /// The name the game plays under.
    player: String,
    /// The driver of compatibility mode when Mesa was had for this game.
    compat: Option<crate::compat::Driver>,
    /// Whether what the game starts ends with it (LabyMod).
    whole_tree: bool,
}

/// How the game starts.
enum Start {
    /// A `java` program; the main class and game arguments go to the entry class's stdin.
    /// The sandbox closes it in after the wrapper is put before it.
    Command(Command, Vec<u8>, crate::sandbox::Plan),
    /// The app's game process on a phone.
    #[cfg_attr(not(target_os = "android"), allow(dead_code))]
    Phone(super::phone::PhoneLaunch),
}

/// Lines of output kept in the run summary.
const SUMMARY_TAIL_LINES: usize = 40;
/// The run's file of the game's closed servers, one hash a line.
const CLOSED_SERVERS_FILE: &str = "closed-servers";
/// The run's list for LabyMod's guard.
const LABYMOD_GUARD_FILE: &str = "labymod-guard";

/// The guard's list for a LabyMod run: every class path jar the launcher verified, the
/// agents and LabyMod's pinned files.
pub(crate) fn labymod_guard_list(
    root: &DataRoot,
    plan: &crate::install::plan::GamePlan,
    game: &str,
    version: &str,
    game_dir: &Path,
    agents: &[PathBuf],
    parental: bool,
) -> LauncherResult<String> {
    use crate::loader::labymod;
    let build = labymod::build(game, version)?;
    let folder = game_dir.join(labymod::FOLDER);
    std::fs::create_dir_all(&folder)
        .map_err(|e| LauncherError::from_io(&e, "Preparing the LabyMod folder"))?;
    labymod::clear_other_assets(game_dir, &build);
    let jar = |entry: &str| {
        let mut path = root.path().to_path_buf();
        path.extend(entry.split('/'));
        path
    };
    let classpath: Vec<PathBuf> = plan.classpath.iter().map(|e| jar(e)).collect();
    let core_suffix = format!("/{}", build.core_path());
    let core = plan
        .classpath
        .iter()
        .find(|e| e.ends_with(&core_suffix))
        .map(|e| jar(e))
        .ok_or_else(|| {
            LauncherError::internal("LabyMod’s core is missing from the launch files.")
        })?;
    let laby = plan
        .classpath
        .iter()
        .filter(|e| {
            build
                .libraries
                .iter()
                .any(|l| e.ends_with(&format!("/{}", l.path)))
        })
        .map(|e| jar(e))
        .collect();
    let mut code = classpath;
    code.extend(agents.iter().cloned());
    labymod::guard_list(
        &labymod::GuardRun {
            build: &build,
            game,
            folder: &folder,
            core: &core,
            laby,
            code,
            parental,
        },
        &labymod::list(),
    )
}

/// The game test's own LabyMod builds of its bot and of the skins mod
/// (`tests/live_gametest.rs`), named as agents in the installation's Java options. Only a
/// build with the `live-test` feature lets them past LabyMod's guard: the launcher
/// players get never trusts an agent added there.
#[cfg(all(feature = "live-test", not(debug_assertions)))]
compile_error!("live-test is for the game test's debug harness only");

#[cfg(feature = "live-test")]
fn live_test_agents(jvm: &[String]) -> Vec<PathBuf> {
    const OURS: &[&str] = &["launchergametest-labymod-", "fenekskins-labymod-"];
    jvm.iter()
        .filter_map(|option| option.strip_prefix("-javaagent:"))
        .map(|rest| PathBuf::from(rest.split_once('=').map_or(rest, |(path, _)| path)))
        .filter(|path| {
            path.is_absolute()
                && path
                    .file_name()
                    .and_then(|name| name.to_str())
                    .is_some_and(|name| OURS.iter().any(|o| name.starts_with(o)))
        })
        .collect()
}

/// The main class of every version whose client accepts `--demo` (1.6 and later).
pub const NOTOKEN_MAIN_CLASS: &str = "net.minecraft.client.main.Main";
/// Main class of mod loaders started through Mojang's launchwrapper.
pub const LAUNCHWRAPPER_MAIN_CLASS: &str = "net.minecraft.launchwrapper.Launch";

/// Who a launch plays as.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum LaunchMode {
    /// A signed-in Microsoft account (its Minecraft profile ID), after a fresh
    /// access check.
    Account(String),
    /// A no-token profile: Minecraft's demo without an account.
    NoToken(super::notoken::NoTokenProfile),
    /// A guest (or the host) of a world with friends (ADAPTATION A2):
    /// the launcher account's nick and its offline UUID, the full game without
    /// `--demo`, straight into the world. Only the world flow makes it, and
    /// only for a computer with a Microsoft account that owns Minecraft.
    World(WorldPlay),
}

/// Where a world launch goes and as whom.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct WorldPlay {
    pub nick: crate::worlds::identity::Nick,
    /// The local port the game connects to.
    pub port: u16,
    /// The room, for "The world is restarting".
    pub room: String,
}

impl WorldPlay {
    pub fn identity(&self) -> LaunchIdentity {
        LaunchIdentity {
            player_name: self.nick.as_str().to_owned(),
            uuid: self.nick.offline_uuid().simple().to_string(),
            // The world's server runs in offline mode and never sees it; the
            // game only needs a value.
            access_token: SecretString::new("world-with-friends"),
            xuid: None,
            client_id: String::new(),
            notoken: false,
            offline: false,
        }
    }
}

pub fn world_play_allowed(state: &crate::state::AppState) -> LauncherResult<()> {
    if state.full_game_allowed() {
        return Ok(());
    }
    Err(LauncherError::new(
        ErrorCode::NoGameAccess,
        "To play worlds with friends, you need a Microsoft account that owns Minecraft. Sign in with it in the launcher once.",
    ))
}

/// Per-run inputs taken from the installation and the request.
/// What a run is for a crash search: none, one to the menu, or one that plays
/// the search's copy of a world for these seconds.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Probe {
    No,
    Menu,
    World(u32),
}

struct RunSettings {
    max_heap_mib: u32,
    resolution: crate::storage::models::Resolution,
    mode: LaunchMode,
    /// The user's own Java instead of the private runtime.
    custom_java: Option<PathBuf>,
    /// The user's JVM options, after the version's own.
    jvm_arguments: Vec<String>,
    /// The user's Minecraft arguments and fullscreen choice.
    game_arguments: Vec<String>,
    fullscreen: bool,
    /// Add Fenek Skins where a jar exists for the game.
    launcher_skins: bool,
    /// "Stop the broken thing" (variant C): the installation's guard is on.
    guard: bool,
    /// What the skins mod goes without after its own crash.
    skins_eased: Option<crate::skins_ease::Record>,
    /// The LiteLoader build kept in `mods/` next to Forge.
    liteloader: Option<String>,
    /// NVIDIA's RTX Remix.
    rtx: Option<crate::rtx::Record>,
    /// A run of a crash search.
    probe: bool,
    /// One that plays the search's copy of a world for these seconds.
    probe_world: Option<u32>,
    /// Compatibility mode.
    compat: crate::compat::Record,
    /// The game's resolution on a phone, percent of each side.
    phone_resolution: u8,
    /// Built-in OpenGL renderer choice on a phone (includes Zink on eligible Adreno phones).
    phone_renderer: super::phone::PhoneRendererChoice,
    /// The window at fewer pixels: without a Mac's Retina or Windows' scale
    /// (`crate::retina::in_launch`).
    retina_off: bool,
    /// The player's own jar mods.
    jar_mods: Vec<crate::jar_mods::OwnJarMod>,
    /// The mod sandbox.
    sandbox: crate::sandbox::Record,
}

/// Fresh account verification for a launch.
pub trait Authorizer: Send + Sync {
    fn authorize<'a>(
        &'a self,
        profile_id: &'a str,
    ) -> BoxFuture<'a, LauncherResult<LaunchIdentity>>;
}

impl Authorizer for Arc<crate::auth::service::AuthService> {
    fn authorize<'a>(
        &'a self,
        profile_id: &'a str,
    ) -> BoxFuture<'a, LauncherResult<LaunchIdentity>> {
        Box::pin(async move {
            let auth = self.verify_for_launch(profile_id).await?;
            Ok(LaunchIdentity {
                player_name: auth.profile.name,
                uuid: auth.profile.id,
                access_token: auth.access_token,
                xuid: auth.xuid,
                client_id: auth.client_id,
                notoken: false,
                offline: auth.offline,
            })
        })
    }
}

/// Window and process-handle hooks; the Tauri implementation drives the main
/// window exactly like the P03 lifecycle harness.
pub trait LaunchHost: StateAccess {
    fn store_handle(&self, run_id: &str, supervised: Supervised);
    fn clear_handle(&self, run_id: &str);
    fn kill(&self, run_id: &str) -> bool;
    /// Asks the game to close and save, as its window's close button would:
    /// `Some(true)` when asked, `Some(false)` when it cannot be asked, `None` without
    /// its handle.
    fn ask_to_close(&self, _run_id: &str) -> Option<bool> {
        None
    }
    /// Whether a crash search is turning this installation's mods on and off now.
    fn searching(&self, _instance: InstanceId) -> bool {
        false
    }
    /// The process is running; schedule the window unload if configured.
    fn run_started(&self, run_id: &str);
    /// The game's log reported its graphical window is opening (`logs::opens_game_window`).
    fn game_window_opened(&self, _run_id: &str) {}
    /// The process exited; a pending unload must not happen.
    fn process_exited(&self, run_id: &str);
    /// Output drained and cleanup done; make sure one window shows the result.
    fn run_finished(&self, run_id: &str);
    /// The game's log named the server it joins (`RunSummary::server`).
    fn server_joined(&self, _run_id: &str) {}
    /// The game's chat said the player made this advancement.
    fn advancement_made(&self, _run_id: &str, _title: &str) {}
    /// A game in the sandbox asked for a page or one of its folders; the request
    /// was already checked by `sandbox::links::allowed`.
    fn open_for_game(&self, _request: &crate::sandbox::links::Request) {}
}

pub struct LaunchService {
    host: Arc<dyn LaunchHost>,
    source: Arc<dyn PlanSource>,
    auth: Arc<dyn Authorizer>,
    launcher_version: String,
    pending: Mutex<Option<(String, CancelToken)>>,
    requests: Mutex<Requests>,
    /// Runs the user asked to stop; their end is "stopped", not a game error.
    stop_requested: Arc<Mutex<HashSet<String>>>,
    /// The output clock of each running game, for a stop with a save.
    clocks: Arc<Mutex<HashMap<String, Arc<super::stop::StopClock>>>>,
    /// The phone's game "Smoothest" started on Vulkan, by its run.
    phone_vulkan: Mutex<Option<(String, Arc<crate::phone_vulkan::Watch>)>>,
    force_argfile: bool,
    /// Downloads the skins mod's jars; without it only jars already
    /// in the managed folder are used.
    skins_mod: Option<HttpTransport>,
    /// Downloads Mesa for zink on a phone (stage 8), from the update server only.
    phone_mesa: Option<HttpTransport>,
    /// Downloads a phone game's native patches, from the update server only.
    phone_natives: Option<HttpTransport>,
}

/// Accepted request IDs (oldest first) and the instance and run they started.
type Requests = (VecDeque<String>, HashMap<String, (InstanceId, String)>);

fn lock_or<T>(mutex: &Mutex<T>) -> std::sync::MutexGuard<'_, T> {
    mutex.lock().unwrap_or_else(PoisonError::into_inner)
}

/// Why no game came, as a word of `stats::usage::LAUNCH_FAILS`: from the details the
/// failed step left.
fn launch_fail(error: &LauncherError) -> &'static str {
    use crate::error::SafeValue;
    let text = |key: &str| match error.safe_details.as_ref().and_then(|d| d.get(key)) {
        Some(SafeValue::Text(word)) => Some(word.as_str()),
        _ => None,
    };
    if text("advancedLaunch").is_some() {
        return "command";
    }
    match (text("step"), text("process")) {
        (Some("screen"), _) => "screen",
        (Some("away"), _) => "away",
        (Some("pid"), Some("none")) => "none",
        (Some("pid"), Some("started")) => "silent",
        (Some("pid"), _) => "unknown",
        _ if text("ioKind").is_some() => "java",
        _ => "other",
    }
}

fn repair_needed(what: &str) -> LauncherError {
    LauncherError::new(
        ErrorCode::RepairRequired,
        "Some game files are missing or damaged. Repair the installation before you play.",
    )
    .with_detail("check", what.to_owned())
}

/// A game may have put a link or a file in place of its own folder: the launcher
/// never writes through it, and the sandbox never opens where it leads.
fn plain_game_folder(game_dir: &Path) -> LauncherResult<()> {
    if std::fs::symlink_metadata(game_dir).is_ok_and(|m| !m.is_dir()) {
        return Err(LauncherError::new(
            ErrorCode::RepairRequired,
            "The installation’s game folder isn’t a folder. Remove whatever is in its place.",
        ));
    }
    Ok(())
}

/// Files a repair restored minutes ago are gone again: antivirus software
/// removing them (often Java, or a mod it misjudges) is the usual cause, and
/// another repair alone would only go round in a circle.
fn damaged_again(error: LauncherError, last: Option<&LastResult>) -> LauncherError {
    let repaired_recently = last.is_some_and(|r| {
        r.kind == OperationKind::Repair
            && r.outcome == Outcome::Succeeded
            && Utc::now().signed_duration_since(r.finished_at) < chrono::Duration::minutes(30)
    });
    if error.code != ErrorCode::RepairRequired || !repaired_recently {
        return error;
    }
    let mut again = LauncherError::new(
        ErrorCode::RepairRequired,
        "Some files the last repair restored are missing or damaged again. Your antivirus may be deleting them. Add the launcher’s data folder to your antivirus exceptions, then repair the installation again.",
    );
    again.safe_details = error.safe_details;
    again.with_detail("afterRepair", "yes")
}

impl LaunchService {
    pub fn new(
        host: Arc<dyn LaunchHost>,
        source: Arc<dyn PlanSource>,
        auth: Arc<dyn Authorizer>,
        launcher_version: &str,
    ) -> Self {
        Self {
            host,
            source,
            auth,
            launcher_version: launcher_version.to_owned(),
            pending: Mutex::default(),
            requests: Mutex::default(),
            stop_requested: Arc::default(),
            phone_vulkan: Mutex::default(),
            clocks: Arc::default(),
            force_argfile: false,
            skins_mod: None,
            phone_mesa: None,
            phone_natives: None,
        }
    }

    /// Downloads missing Fenek Skins jars through `transport`.
    pub fn with_skins_mod(mut self, transport: HttpTransport) -> Self {
        self.skins_mod = Some(transport);
        self
    }

    /// Downloads Mesa for zink through `transport` (stage 8); without it only a
    /// Mesa already unpacked and checked is used.
    pub fn with_phone_mesa(mut self, transport: HttpTransport) -> Self {
        self.phone_mesa = Some(transport);
        self
    }

    /// Downloads native patches for a phone's game through `transport`; without
    /// it only a patch already downloaded and checked is used.
    pub fn with_phone_natives(mut self, transport: HttpTransport) -> Self {
        self.phone_natives = Some(transport);
        self
    }

    /// Always pass JVM arguments through an argfile (tests and diagnostics).
    pub fn with_argfile(mut self) -> Self {
        self.force_argfile = true;
        self
    }

    fn known_run(
        &self,
        request_id: &str,
        instance_id: InstanceId,
    ) -> LauncherResult<Option<RunSummary>> {
        let requests = lock_or(&self.requests);
        let Some((instance, run_id)) = requests.1.get(request_id) else {
            return Ok(None);
        };
        if *instance != instance_id {
            return Err(LauncherError::new(
                ErrorCode::RequestIdConflict,
                "This request ID was already used for another request.",
            ));
        }
        let state = self.host.app_state();
        Ok(state
            .current_run()
            .filter(|r| r.run_id == *run_id)
            .or_else(|| state.snapshot().last_run.filter(|r| r.run_id == *run_id)))
    }

    fn remember(&self, request_id: &str, instance_id: InstanceId, run_id: &str) {
        let mut requests = lock_or(&self.requests);
        requests.0.push_back(request_id.to_owned());
        requests
            .1
            .insert(request_id.to_owned(), (instance_id, run_id.to_owned()));
        while requests.0.len() > 64 {
            if let Some(old) = requests.0.pop_front() {
                requests.1.remove(&old);
            }
        }
    }

    /// Cancels a launch that has not spawned Java yet. Returns `None` if
    /// `run_id` is not a pending launch.
    pub fn cancel_pending(&self, run_id: &str) -> Option<()> {
        let pending = lock_or(&self.pending);
        match pending.as_ref() {
            Some((id, token)) if id == run_id => {
                token.cancel();
                Some(())
            }
            _ => None,
        }
    }

    /// Requests termination of the owned game process of `run_id`, or of a game
    /// that survived a launcher restart (after re-checking its identity). A game
    /// that ran a while first gets a snapshot of its threads, so a frozen one can be
    /// reported (`hang`), and ends right after.
    pub fn stop(&self, run_id: &str) -> bool {
        lock_or(&self.stop_requested).insert(run_id.to_owned());
        let root = self.host.app_state().data_root();
        let record = root
            .as_ref()
            .and_then(super::orphan::read)
            .filter(|r| r.run_id == run_id)
            .filter(|r| {
                (Utc::now() - r.started_at)
                    .to_std()
                    .is_ok_and(|ran| ran >= super::hang::MIN_RUN)
            });
        if let (Some(root), Some(record)) = (root, record) {
            let host = Arc::clone(&self.host);
            let stop_requested = Arc::clone(&self.stop_requested);
            let logs = root.run_logs(Uuid::parse_str(run_id).unwrap_or_default());
            let spawned = std::thread::Builder::new()
                .name("game-stop".to_owned())
                .spawn(move || {
                    if super::hang::snapshot(&record, &logs) {
                        std::thread::sleep(super::hang::DUMP_WAIT);
                    }
                    end_run(host.as_ref(), &stop_requested, &root, &record.run_id);
                });
            if spawned.is_ok() {
                return true;
            }
        }
        match self.host.app_state().data_root() {
            Some(root) => end_run(self.host.as_ref(), &self.stop_requested, &root, run_id),
            None if self.host.kill(run_id) => true,
            None => {
                lock_or(&self.stop_requested).remove(run_id);
                false
            }
        }
    }

    /// "Stop game" with a save (`super::stop`): asks the player's game to
    /// close as its window's close button would, and watches it close. A game without a
    /// window yet is ended at once; one that cannot be asked here (before 1.3 on Linux
    /// and macOS, a phone, a game from before a launcher restart) is left to the player's
    /// answer to the old question.
    pub fn stop_saving(&self, run_id: &str) -> super::stop::StopAnswer {
        use super::stop::StopAnswer;
        let state = self.host.app_state();
        let Some(run) = state.current_run().filter(|r| r.run_id == run_id) else {
            return StopAnswer::None;
        };
        match run.state {
            RunState::Stopping => return StopAnswer::Saving,
            RunState::Running => {}
            _ => return StopAnswer::None,
        }
        if cfg!(target_os = "android") {
            return StopAnswer::Ask;
        }
        let Some(clock) = lock_or(&self.clocks).get(run_id).cloned() else {
            return StopAnswer::Ask;
        };
        if !clock.window_up() {
            return if self.stop(run_id) {
                StopAnswer::Stopped
            } else {
                StopAnswer::None
            };
        }
        if cfg!(unix) && !clock.signal_saves {
            return StopAnswer::Ask;
        }
        // Its end is the player's stop, not a crash, whatever its exit code.
        lock_or(&self.stop_requested).insert(run_id.to_owned());
        match self.host.ask_to_close(run_id) {
            Some(true) => {
                clock.start(Instant::now());
                state.update_run(run_id, |run| {
                    run.state = RunState::Stopping;
                    run.stop_overdue = false;
                });
                state
                    .console()
                    .info("Asked the game to close and save its world");
                let host = Arc::clone(&self.host);
                let id = run_id.to_owned();
                let _ = std::thread::Builder::new()
                    .name("game-closing".to_owned())
                    .spawn(move || watch_closing(host.as_ref(), &clock, &id));
                StopAnswer::Saving
            }
            // No window to close after all: nothing to save yet.
            Some(false) => {
                if self.stop(run_id) {
                    StopAnswer::Stopped
                } else {
                    StopAnswer::None
                }
            }
            None => {
                lock_or(&self.stop_requested).remove(run_id);
                StopAnswer::None
            }
        }
    }

    /// "Wait": the player keeps waiting for a game that is closing; the
    /// quiet time counts again from now.
    pub fn keep_waiting(&self, run_id: &str) -> bool {
        let state = self.host.app_state();
        if !state
            .current_run()
            .is_some_and(|r| r.run_id == run_id && r.state == RunState::Stopping)
        {
            return false;
        }
        let Some(clock) = lock_or(&self.clocks).get(run_id).cloned() else {
            return false;
        };
        clock.start(Instant::now());
        state.update_run(run_id, |run| run.stop_overdue = false);
        true
    }

    /// At startup: a game that outlived the previous supervisor holds the activity
    /// permit until it exits, so nothing can launch or change shared files.
    pub fn watch_survivor(&self) -> Option<String> {
        let state = self.host.app_state();
        let root = state.data_root()?;
        let record = super::orphan::survivor(&root)?;
        let permit = state
            .activity()
            .try_acquire(
                OperationKind::Launch,
                Some(record.instance_id),
                record.run_id.clone(),
            )
            .ok()?;
        state.begin_run(RunSummary {
            run_id: record.run_id.clone(),
            kind: RunKind::Game,
            instance_id: Some(record.instance_id),
            state: RunState::Running,
            started_at: record.started_at,
            ended_at: None,
            exit_code: None,
            duration_ms: None,
            drain_timed_out: false,
            output_tail: Vec::new(),
            output_lines_dropped: 0,
            error: Some(super::orphan::interrupted_error()),
            logging_degraded: false,
            signal: None,
            diagnosis: None,
            server: None,
            thread_snapshot: false,
            probe: None,
            running_command: false,
            stop_overdue: false,
            untrusted: false,
            graphics_retry: false,
            graphics_restarted: false,
            window_retry: false,
            window_restarted: false,
            mac_window_ahead: false,
            drew: None,
            window_opened: true,
            startup: None,
        });
        let host = Arc::clone(&self.host);
        let run_id = record.run_id.clone();
        // How long it had run by now; from here on the steady clock counts, so a device
        // clock moved while the game is open neither hides its time nor adds to it.
        let before = (Utc::now() - record.started_at)
            .num_seconds()
            .max(crate::parental::shared().ran(record.started_at.timestamp()));
        let since = std::time::Instant::now();
        std::thread::Builder::new()
            .name("survivor-watch".into())
            .spawn(move || {
                while super::orphan::is_alive(&record) {
                    std::thread::sleep(super::orphan::WATCH_INTERVAL);
                }
                let state = host.app_state();
                super::orphan::clear(&root, &record.run_id);
                // The launcher that started it is gone, so its time is written here:
                // the feed's week and the parental control's day count it.
                let ended = Utc::now().timestamp();
                let ran = i64::try_from(since.elapsed().as_secs()).unwrap_or(i64::MAX);
                let game = survivor_entry(&record, ended, before.saturating_add(ran));
                crate::parental::shared().played(&game);
                crate::play_history::add(&root, game, ended);
                crate::account_sync::service::wake();
                state.finish_run(&record.run_id, |run| {
                    run.state = RunState::Exited;
                    run.ended_at = Some(Utc::now());
                    run.error = Some(super::orphan::interrupted_error());
                });
                drop(permit);
                state.announce_runs();
                host.run_finished(&record.run_id);
            })
            .ok()?;
        Some(run_id)
    }

    /// Who plays `instance_id`: its own profile, else the default one, else the
    /// built-in player, offline in the full game like a profile without
    /// an account (owner, 2026-11-09: offline by default, the demo only when
    /// switched to it or while offline is not allowed).
    pub fn mode_for(&self, instance_id: InstanceId) -> LaunchMode {
        let state = self.host.app_state();
        // Offline in the full game only while a Microsoft account with play
        // access is signed in here; otherwise the demo.
        let allowed = state.full_game_allowed();
        let settings = state.settings();
        let built_in = || {
            LaunchMode::NoToken(
                super::notoken::NoTokenProfile::default()
                    .full_game(allowed && settings.notoken_offline),
            )
        };
        match state.profile_for(instance_id) {
            Some(ProfileRef::Microsoft { id }) => LaunchMode::Account(id),
            Some(ProfileRef::NoToken { id }) => state
                .notoken_name(&id)
                .and_then(|name| super::notoken::NoTokenProfile::new(&name).ok())
                .map(|p| LaunchMode::NoToken(p.full_game(allowed && settings.notoken_offline)))
                .unwrap_or_else(built_in),
            // The launcher account plays under its nick, without a Minecraft
            // token.
            Some(ProfileRef::Launcher { id }) => state
                .launcher_account_nick(&id)
                .and_then(|nick| super::notoken::NoTokenProfile::new(&nick).ok())
                .map(|p| {
                    LaunchMode::NoToken(p.full_game(allowed && settings.launcher_account_offline))
                })
                .unwrap_or_else(built_in),
            None => built_in(),
        }
    }

    /// Launches as the installation's profile.
    pub async fn launch(
        &self,
        request_id: &str,
        instance_id: InstanceId,
    ) -> LauncherResult<RunSummary> {
        self.launch_as(request_id, instance_id, self.mode_for(instance_id))
            .await
    }

    pub async fn launch_as(
        &self,
        request_id: &str,
        instance_id: InstanceId,
        mode: LaunchMode,
    ) -> LauncherResult<RunSummary> {
        self.launch_joining(request_id, instance_id, mode, None)
            .await
    }

    /// Launches, starting the game straight into `server` (`host:port`, from
    /// a friend's invite) when given.
    pub async fn launch_joining(
        &self,
        request_id: &str,
        instance_id: InstanceId,
        mode: LaunchMode,
        server: Option<&str>,
    ) -> LauncherResult<RunSummary> {
        self.launch_from(request_id, instance_id, mode, server, None, None)
            .await
    }

    /// The same, for the Play of a server ad: what the game does
    /// there is counted for the statistics.
    /// With `world`, a single-player world of its saves the game opens at once
    /// where quick play exists.
    pub async fn launch_from(
        &self,
        request_id: &str,
        instance_id: InstanceId,
        mode: LaunchMode,
        server: Option<&str>,
        ad: Option<Arc<crate::stats::AdRun>>,
        world: Option<&str>,
    ) -> LauncherResult<RunSummary> {
        // Which button asked, for a Play refused while a game runs.
        let from = if ad.is_some() {
            "ad"
        } else if server.is_some() {
            "server"
        } else if world.is_some() {
            "world"
        } else {
            "plain"
        };
        let result = self
            .start(request_id, instance_id, mode, server, ad, world, Probe::No)
            .await;
        // The code of an error the player sees, for the anonymous statistics.
        if let Err(error) = &result
            && error.code != ErrorCode::OperationCancelled
        {
            let state = self.host.app_state();
            crate::stats::note(
                state,
                &crate::stats::Note::Error {
                    section: crate::stats::Section::Launch,
                    code: error.code,
                },
            );
            // A Play while a game runs: which button asked, and on which system.
            if error.code == ErrorCode::GameAlreadyRunning {
                for (area, word) in [
                    (crate::stats::Area::LaunchBusy, from),
                    (
                        crate::stats::Area::LaunchBusyOs,
                        crate::stats::usage::this_os(),
                    ),
                ] {
                    crate::stats::note(state, &crate::stats::Note::Event { area, word });
                }
            }
            // A game that never came: why, and on which system.
            if error.code == ErrorCode::GameSpawnFailed {
                for (area, word) in [
                    (crate::stats::Area::LaunchFail, launch_fail(error)),
                    (
                        crate::stats::Area::LaunchFailOs,
                        crate::stats::usage::this_os(),
                    ),
                ] {
                    crate::stats::note(state, &crate::stats::Note::Event { area, word });
                }
            }
        }
        result
    }

    /// A run of "Find the culprit": as the installation's profile, to the
    /// menu only. No server, world or Quick Play, no Discord status, friends'
    /// status, backups after play or game statistics; the skins mod is told
    /// where to write that the menu was shown (`-Dfenekskins.probe`).
    pub async fn launch_probe(
        &self,
        request_id: &str,
        instance_id: InstanceId,
    ) -> LauncherResult<RunSummary> {
        self.launch_probe_as(request_id, instance_id, self.mode_for(instance_id))
            .await
    }

    /// [`Self::launch_probe`] as this player.
    pub async fn launch_probe_as(
        &self,
        request_id: &str,
        instance_id: InstanceId,
        mode: LaunchMode,
    ) -> LauncherResult<RunSummary> {
        self.start(request_id, instance_id, mode, None, None, None, Probe::Menu)
            .await
    }

    /// A run of "Find the culprit in this world": a crash search's run that opens
    /// the search's copy of the world and plays it for `seconds` of its ticks.
    pub async fn launch_world_probe_as(
        &self,
        request_id: &str,
        instance_id: InstanceId,
        mode: LaunchMode,
        seconds: u32,
    ) -> LauncherResult<RunSummary> {
        self.start(
            request_id,
            instance_id,
            mode,
            None,
            None,
            Some(crate::bisect::world::COPY),
            Probe::World(seconds),
        )
        .await
    }

    #[allow(clippy::too_many_arguments)]
    async fn start(
        &self,
        request_id: &str,
        instance_id: InstanceId,
        mode: LaunchMode,
        server: Option<&str>,
        ad: Option<Arc<crate::stats::AdRun>>,
        world: Option<&str>,
        probe: Probe,
    ) -> LauncherResult<RunSummary> {
        let probe_world = match probe {
            Probe::World(seconds) => Some(seconds),
            Probe::No | Probe::Menu => None,
        };
        let probe = probe != Probe::No;
        if world.is_some_and(|w| !crate::backup::store::valid_world_name(w) || w.len() > 255)
            || (world.is_some() && server.is_some())
        {
            return Err(LauncherError::invalid_input("This world name is invalid."));
        }
        let join = server
            .map(|text| {
                super::server::parse(text)
                    .ok_or_else(|| LauncherError::invalid_input("That isn’t a server address."))
            })
            .transpose()?;
        crate::state::ledger::validate_request_id(request_id)?;
        if let Some(run) = self.known_run(request_id, instance_id)? {
            return Ok(run);
        }
        // Play closed for today by the parental control, for every game this
        // starts: Play, a world, a server and each run of a crash search.
        if crate::parental::shared().view(None).closed.is_some() {
            return Err(LauncherError::invalid_input(
                "You’re out of play time for today.",
            ));
        }
        let state = self.host.app_state();
        let instance = state.require_instance(instance_id)?;
        match instance.health {
            InstallationHealth::Ready => {}
            InstallationHealth::NotInstalled => {
                return Err(LauncherError::new(
                    ErrorCode::RepairRequired,
                    "This installation isn’t installed yet. Install it first, then play.",
                ));
            }
            InstallationHealth::Unsupported => {
                return Err(LauncherError::new(
                    ErrorCode::UnsupportedSchema,
                    "This installation was created by a newer launcher.",
                ));
            }
            InstallationHealth::NeedsVerification | InstallationHealth::RepairRequired => {
                return Err(repair_needed("health"));
            }
        }
        let with_friends = matches!(mode, LaunchMode::World(_));
        if with_friends {
            world_play_allowed(state)?;
        }
        // Under the parental control the installation's own JVM options and Java
        // take part only once a parent saved them with the PIN.
        let own_java_waits = crate::parental::shared().java_waits(
            &instance_id.to_string(),
            &instance.jvm_arguments,
            instance.custom_java.as_ref().map(|j| j.path.as_path()),
        );
        if own_java_waits {
            state.console().warn(
                "Parental control: this installation's own Java options wait for the parent's PIN; the game starts without them",
            );
        }
        let own_options = if own_java_waits {
            ""
        } else {
            instance.jvm_arguments.as_str()
        };
        // Short collector pauses for every game.
        let jvm_arguments =
            crate::smooth::with_gc(runtime::custom::parse_jvm_arguments(own_options)?);
        // A world launch goes straight into its local listener and never
        // takes typed game arguments.
        let game_arguments = if let LaunchMode::World(play) = &mode {
            super::server::join_arguments(
                &instance.version_id,
                &super::server::Address::plain("127.0.0.1", play.port),
            )
        } else {
            let mut game_arguments =
                super::arguments::parse_game_arguments(&instance.game_arguments)?;
            // A crash search's run never joins a server or opens a world of the player's
            // one in a world opens only the search's copy. A start into
            // a server or a world goes there alone: the game takes one such option.
            if probe || join.is_some() || world.is_some() {
                game_arguments = super::server::without_joins(game_arguments);
            }
            if let Some(address) = &join {
                game_arguments.extend(super::server::join_arguments(&instance.version_id, address));
            }
            if let Some(world) = world.filter(|_| !probe || probe_world.is_some()) {
                game_arguments.extend(super::server::world_arguments(
                    &instance.version_id,
                    instance.loader.as_ref().map(|l| l.kind),
                    world,
                ));
            }
            game_arguments
        };
        let root = state.require_data_root()?;
        // "Advanced launch": only from this computer's own file, checked
        // again, and a new or changed command waits for the player's yes.
        let advanced = if cfg!(target_os = "android") {
            super::advanced::Checked::default()
        } else {
            super::advanced::for_launch(&root, instance_id, crate::parental::shared().has_pin())?
        };
        let run_uuid = Uuid::new_v4();
        let run_id = run_uuid.to_string();
        let permit = state.activity().try_acquire(
            OperationKind::Launch,
            Some(instance_id),
            run_id.clone(),
        )?;
        // A crash search left some mods off: they come back before this game.
        let instance_dir = root.instance_dir(instance_id);
        if !probe && crate::bisect::unfinished(&instance_dir) {
            if self.host.searching(instance_id) {
                return Err(crate::bisect::busy());
            }
            let dirs = crate::bisect::Dirs {
                instance: instance_dir,
                game: root.game_dir(instance_id),
            };
            tokio::task::spawn_blocking(move || crate::bisect::before_play(&dirs))
                .await
                .map_err(|_| LauncherError::internal("The launch stopped unexpectedly."))??;
            state
                .console()
                .info("Crash search: its mods are back on for this game");
        }
        self.remember(request_id, instance_id, &run_id);
        let cancel = CancelToken::new();
        *lock_or(&self.pending) = Some((run_id.clone(), cancel.clone()));
        // The start right after a phone's Vulkan crashed or stayed black.
        let last = state
            .last_run()
            .filter(|run| run.instance_id == Some(instance_id));
        let restarted = last.as_ref().is_some_and(|run| run.graphics_retry);
        let window_restarted = last.as_ref().is_some_and(|run| run.window_retry);
        state.begin_run(RunSummary {
            run_id: run_id.clone(),
            kind: RunKind::Game,
            instance_id: Some(instance_id),
            state: RunState::Preflight,
            started_at: Utc::now(),
            ended_at: None,
            exit_code: None,
            duration_ms: None,
            drain_timed_out: false,
            output_tail: Vec::new(),
            output_lines_dropped: 0,
            error: None,
            logging_degraded: false,
            signal: None,
            diagnosis: None,
            server: None,
            thread_snapshot: false,
            probe: probe.then(|| crate::state::dto::ProbeRun {
                world: probe_world.is_some(),
                ..crate::state::dto::ProbeRun::default()
            }),
            running_command: false,
            stop_overdue: false,
            untrusted: false,
            graphics_retry: false,
            graphics_restarted: restarted,
            window_retry: false,
            window_restarted,
            mac_window_ahead: false,
            drew: None,
            window_opened: false,
            startup: None,
        });
        state.console().info(match &mode {
            LaunchMode::NoToken(profile) if profile.is_full_game() => format!(
                "Launch offline (the full game, no account check) as {}: checking the installation",
                profile.name()
            ),
            LaunchMode::NoToken(profile) => format!(
                "Launch without a token (Minecraft demo) as {}: checking the installation",
                profile.name()
            ),
            LaunchMode::Account(_) => {
                "Launch with a Microsoft account: checking the installation and access".to_owned()
            }
            LaunchMode::World(_) => "Launch into a world with friends".to_owned(),
        });

        // The first game in an installation starts with the settings for this phone or
        // computer (stage 11), before the shared settings fill in the rest.
        {
            let threads = std::thread::available_parallelism().map_or(0, usize::from);
            let tier = crate::smooth::device_tier(state.physical_mib(), threads);
            let game = root.game_dir(instance_id);
            let has_screen = super::onboarding::applies(&instance.version_id);
            let skips_screen = state.settings().skip_accessibility_screen;
            let done = tokio::task::spawn_blocking(move || {
                let keep_screen = has_screen && !(skips_screen && screen_reader() == Some(false));
                crate::smooth::first_options(&game, tier, keep_screen)
            })
            .await;
            let word = match tier {
                crate::smooth::Tier::Light => "light",
                crate::smooth::Tier::Middle => "middle",
                crate::smooth::Tier::Strong => "strong",
            };
            match done {
                Ok(Ok(true)) => state
                    .console()
                    .info(format!("First settings: {word} for this device, written")),
                Ok(Ok(false)) => {}
                _ => state
                    .console()
                    .warn("First settings: options.txt was left as it is"),
            }
        }

        // Forge 1.14.4 to 1.20.1 gets its whole settings file before its first start
        // (`fml_toml::forge_settings`): its own one now and then ends the start.
        let old_forge = instance
            .loader
            .as_ref()
            .is_some_and(|loader| crate::worlds::fml_toml::forge_settings(loader).is_some());
        if let Some(loader) = instance.loader.clone().filter(|_| old_forge) {
            let game = root.game_dir(instance_id);
            let done = tokio::task::spawn_blocking(move || {
                crate::worlds::fml_toml::write_forge_settings(&game, &loader)
            })
            .await;
            match done {
                Ok(Ok(true)) => state
                    .console()
                    .info("Forge: its settings file written whole"),
                Ok(Ok(false)) => {}
                _ => state
                    .console()
                    .warn("Forge: its settings file was left as it is"),
            }
        }

        // NeoForge and Forge start without their own loading window on a phone
        // (stage 13, `phone::no_early_window`). Forge before 1.20.1 build 47.0.4 has no
        // such window, and a key it does not know would start the correction above.
        if crate::smooth::PHONE
            && instance
                .loader
                .as_ref()
                .is_some_and(crate::worlds::fml_toml::has_early_window)
        {
            let game = root.game_dir(instance_id);
            let done =
                tokio::task::spawn_blocking(move || super::phone::no_early_window(&game)).await;
            match done {
                Ok(Ok(true)) => state
                    .console()
                    .info("Phone: the loader's own loading window turned off"),
                Ok(Ok(false)) => {}
                _ => state
                    .console()
                    .warn("Phone: the loader's settings file was left as it is"),
            }
        }

        // The game's language: the launcher's, until the player picks another.
        // Settings from before it decide once from what the player had picked.
        let launcher_lang = super::game_language::launcher_code(&state.settings());
        let wanted_lang = {
            let (data_root, chosen, launcher) = (
                root.clone(),
                state.settings().game_settings.language(),
                launcher_lang.clone(),
            );
            let was = chosen.clone();
            let decided = tokio::task::spawn_blocking(move || {
                chosen.decided(
                    crate::game_settings::language::kept(&data_root).as_deref(),
                    launcher.as_deref(),
                )
            })
            .await
            .unwrap_or(was.clone());
            if decided != was {
                let stored = decided.stored().map(str::to_owned);
                let _ = state.edit_settings(|s| s.game_settings.lang = stored);
            }
            decided.wanted(launcher_lang.as_deref())
        };

        // Shared game settings, before the accessibility line below and
        // after what a modpack brought at install. Only fixed words are logged.
        let groups = state.settings().game_settings.groups();
        if !groups.is_empty() && shares_settings(&root, &instance) {
            let (data_root, version) = (root.clone(), instance.version_id.clone());
            let modifiers =
                crate::game_settings::keeps_modifiers(instance.loader.as_ref().map(|l| l.kind));
            let seed = crate::game_settings::seed_order(&root, instance_id, Utc::now().timestamp());
            let lang = wanted_lang.clone();
            let done = tokio::task::spawn_blocking(move || {
                let game =
                    crate::game_settings::data_version::of(&data_root, instance_id, &version);
                let has = |code: &str| {
                    crate::game_settings::language::version_has(&data_root, instance_id, code)
                };
                crate::game_settings::before_launch_in(
                    &data_root,
                    instance_id,
                    game,
                    &groups,
                    &seed,
                    modifiers,
                    lang.as_deref(),
                    &has,
                )
            })
            .await;
            if let Ok(Ok((_, chosen))) = &done {
                super::game_language::player_chose(state, chosen.clone(), launcher_lang.as_deref());
            }
            match done.map(|r| r.map(|(done, _)| done)) {
                Ok(Ok(crate::game_settings::Done::Seeded(from))) => {
                    let _ = state.edit_settings(|s| s.game_settings.from = Some(from));
                    state
                        .console()
                        .info("Shared game settings: taken from an installation and written");
                }
                Ok(Ok(crate::game_settings::Done::Written)) => {
                    state.console().info("Shared game settings: written");
                }
                Ok(Ok(crate::game_settings::Done::Left)) => {}
                _ => state
                    .console()
                    .warn("Shared game settings: options.txt was left as it is"),
            }
        } else if let Some(code) = wanted_lang {
            // Its own settings: only a brand-new options.txt gets the language.
            let (data_root, version) = (root.clone(), instance.version_id.clone());
            let done = tokio::task::spawn_blocking(move || {
                if !crate::game_settings::language::version_has(&data_root, instance_id, &code) {
                    return Ok(false);
                }
                let game =
                    crate::game_settings::data_version::of(&data_root, instance_id, &version);
                crate::game_settings::language::into_new_file(&data_root, instance_id, game, &code)
            })
            .await;
            match done {
                Ok(Ok(true)) => state
                    .console()
                    .info("Game language: written into a new options.txt"),
                Ok(Ok(false)) => {}
                _ => state
                    .console()
                    .warn("Game language: options.txt was left as it is"),
            }
        }

        // The controller mod's shared settings, on their own switch.
        let choice = state.settings().game_settings;
        if choice.on
            && choice.gamepad
            && shares_settings(&root, &instance)
            && let Some(record) = &instance.gamepad
        {
            let (data_root, part) = (root.clone(), record.part.clone());
            let done = tokio::task::spawn_blocking(move || {
                crate::game_settings::gamepad::before_launch(&data_root, instance_id, &part)
            })
            .await;
            if !matches!(done, Ok(Ok(_))) {
                state
                    .console()
                    .warn("Shared gamepad settings: the mod's files were left as they are");
            }
        }

        // The shared server list, on its own switch.
        if choice.on && choice.servers && shares_settings(&root, &instance) {
            let data_root = root.clone();
            let seed = crate::game_settings::seed_order(&root, instance_id, Utc::now().timestamp());
            let full = super::server::takes_params(&instance.version_id);
            let done = tokio::task::spawn_blocking(move || {
                crate::game_settings::servers::before_launch(&data_root, instance_id, &seed, full)
            })
            .await;
            if !matches!(done, Ok(Ok(_))) {
                state
                    .console()
                    .warn("Shared server list: servers.dat was left as it is");
            }
        } else {
            crate::game_settings::servers::forget_written(&root, instance_id);
        }

        // Minecraft's first-start accessibility screen, skipped only when no screen
        // reader is on. The answer is never logged.
        if state.settings().skip_accessibility_screen
            && super::onboarding::applies(&instance.version_id)
        {
            let game = root.game_dir(instance_id);
            let _ = tokio::task::spawn_blocking(move || {
                super::onboarding::skip_if_no_reader(&game, screen_reader)
            })
            .await;
        }
        // The tutorial's keyboard tips, on a phone only: they name keys it has not got and
        // sat over the touch controls. A step the game already wrote stays.
        if crate::smooth::PHONE {
            let game = root.game_dir(instance_id);
            let _ =
                tokio::task::spawn_blocking(move || super::onboarding::skip_tutorial(&game)).await;
        }
        // Compatibility mode before the installation's first game (stage 3):
        // on a Windows computer whose every display adapter is one known to lack the
        // OpenGL this game needs, the game starts in the mode rather than failing. Never
        // over the player's own choice, never for a crash search.
        let mut instance = instance;
        // The card's own driver came ("Install the driver"): the mode the check
        // turned on goes off again. The player's own choice stays as it is.
        if cfg!(windows)
            && crate::compat::OFFERED
            && !probe
            && instance.compat.on
            && instance.compat.by == crate::compat::By::Check
            && !instance.compat.chosen
        {
            let driver = tokio::task::spawn_blocking(|| {
                let adapters = crate::compat::card::adapters();
                !adapters.is_empty() && crate::compat::card::lack(&adapters).is_none()
            })
            .await
            .unwrap_or(false);
            if driver
                && state
                    .update_instance(instance_id, |i| {
                        if i.compat.by == crate::compat::By::Check && !i.compat.chosen {
                            i.compat = crate::compat::Record::default();
                        }
                    })
                    .is_ok()
            {
                instance.compat = crate::compat::Record::default();
                state
                    .console()
                    .info("Compatibility mode: off, the graphics card has its own driver now");
            }
        }
        if cfg!(windows)
            && crate::compat::OFFERED
            && !probe
            && instance.last_played_at.is_none()
            && !instance.compat.on
            && !instance.compat.chosen
            // RTX Remix draws through NVIDIA's runtime, never Mesa's.
            && instance.rtx.is_none()
        {
            let version = instance.version_id.clone();
            let wanted = tokio::task::spawn_blocking(move || {
                crate::compat::card::wants_mode(&crate::compat::card::adapters(), &version)
            })
            .await
            .unwrap_or(false);
            if wanted
                && state
                    .update_instance(instance_id, |i| {
                        if !i.compat.on && !i.compat.chosen {
                            i.compat = crate::compat::Record::checked();
                            // The installation's own from now: the shared switch, off,
                            // does not take it back.
                            if let Some(shared) = i.shared.as_mut() {
                                shared.compat = false;
                            }
                        }
                    })
                    .is_ok()
            {
                instance.compat = crate::compat::Record::checked();
                state
                    .console()
                    .info("Compatibility mode: on before the first game, for this graphics card");
                crate::stats::compat(state, crate::stats::CompatStep::OnCheck);
            }
        }
        // OpenGL or Vulkan for 26.2+: the argument only from the enum, and
        // never over the player's own `--graphicsBackend`. A phone always names one
        //
        let mut game_arguments = game_arguments;
        // Compatibility mode: Mesa draws through OpenGL only, so a game that
        // could pick Vulkan on a bad driver is told OpenGL.
        let compat_on = instance.compat.on && crate::compat::OFFERED && instance.rtx.is_none();
        if compat_on && instance.graphics.offered && !crate::graphics::typed(&game_arguments) {
            game_arguments.extend(crate::graphics::arguments(crate::graphics::Backend::Opengl));
            state.console().info("Graphics: opengl, compatibility mode");
        } else if (instance.graphics.offered || instance.graphics.phone)
            && !crate::graphics::typed(&game_arguments)
        {
            let game = root.game_dir(instance_id);
            let folder = tokio::task::spawn_blocking(move || crate::graphics::folder(&game))
                .await
                .unwrap_or_default();
            let decided = if crate::smooth::PHONE {
                // The phone's check, kept per system build: "Smoothest" decides by
                // it, and the settings offer Vulkan only where the driver can.
                let smoothest = instance.graphics.choice.is_game() && !folder.shaders;
                let (check_root, version) = (root.clone(), instance.version_id.clone());
                let check = tokio::task::spawn_blocking(move || {
                    crate::phone_vulkan::for_phone(&check_root, &version)
                })
                .await
                .unwrap_or(crate::phone_vulkan::PhoneCheck {
                    verdict: Err(crate::phone_vulkan::Refusal::Absent("unread")),
                    driver: None,
                    model: None,
                    android: 0,
                });
                let unfit = check.verdict.as_ref().is_err_and(|r| r.unfit());
                if unfit != instance.graphics.phone_unfit {
                    let _ = state.update_instance(instance_id, |i| i.graphics.phone_unfit = unfit);
                }
                if smoothest && let Err(refusal) = &check.verdict {
                    state
                        .console()
                        .info(format!("Graphics: Vulkan not picked, {}", refusal.words()));
                }
                let decided = crate::graphics::decide_on_phone(
                    instance.graphics.choice,
                    folder,
                    true,
                    check.verdict.is_ok(),
                );
                // The game is watched for the counts, and for "Smoothest" on Vulkan.
                *lock_or(&self.phone_vulkan) = Some((
                    run_id.clone(),
                    Arc::new(crate::phone_vulkan::Watch {
                        auto: matches!(decided, Some((_, crate::graphics::Why::PhoneVulkan))),
                        backend: decided.map(|(backend, _)| backend),
                        check: (!probe).then_some(check),
                        ..crate::phone_vulkan::Watch::default()
                    }),
                ));
                decided
            } else {
                crate::graphics::decide(
                    instance.graphics.choice,
                    instance.graphics.last,
                    instance.graphics.vulkan_crashed,
                    folder,
                    true,
                )
            };
            if let Some((backend, why)) = decided {
                game_arguments.extend(crate::graphics::arguments(backend));
                state
                    .console()
                    .info(format!("Graphics: {}, {}", backend.word(), why.words()));
            }
        }
        let drew = crate::graphics::named(&game_arguments);
        state.update_run(&run_id, |run| run.drew = drew);
        // What the game starts with, to compare after a crash; a crash search's
        // run is not a game the player started.
        if !probe {
            let (print_root, print_instance, heap) = (
                root.clone(),
                instance.clone(),
                state.heap_for_launch(&instance),
            );
            // In the run's logs, which the game cannot write.
            let logs_dir = root.run_logs(run_uuid);
            let launcher = state.app_version().to_owned();
            let _ = tokio::task::spawn_blocking(move || {
                super::fingerprint::before_launch(
                    &print_root,
                    &super::fingerprint::Setup {
                        launcher: &launcher,
                        instance: &print_instance,
                        heap_mib: heap,
                        placed: super::legacy::placed_names(&print_root, print_instance.id),
                    },
                    &logs_dir,
                );
            })
            .await;
        }
        let prepared = self
            .preflight(
                &root,
                instance_id,
                run_uuid,
                RunSettings {
                    max_heap_mib: state.heap_for_launch(&instance),
                    resolution: instance.resolution,
                    mode,
                    custom_java: instance
                        .custom_java
                        .as_ref()
                        .filter(|_| !own_java_waits)
                        .map(|j| j.path.clone()),
                    jvm_arguments,
                    game_arguments,
                    fullscreen: instance.fullscreen,
                    launcher_skins: instance.launcher_skins,
                    // A crash search looks for the crash: never with the guard.
                    guard: instance.guard && !probe,
                    skins_eased: instance.skins_eased.clone(),
                    liteloader: instance.liteloader.clone(),
                    rtx: instance.rtx.clone(),
                    probe,
                    probe_world,
                    // Never Mesa under RTX Remix.
                    compat: if instance.rtx.is_some() {
                        crate::compat::Record::default()
                    } else {
                        instance.compat
                    },
                    phone_resolution: crate::phone_resolution::for_launch(
                        instance.phone_resolution,
                        state.physical_mib(),
                    ),
                    phone_renderer: instance.effective_phone_renderer(),
                    retina_off: crate::retina::in_launch(&instance),
                    jar_mods: instance.jar_mods.clone(),
                    sandbox: instance.sandbox,
                },
                &cancel,
            )
            .await;
        let Prepared {
            start,
            secrets,
            run_dir,
            java,
            armed,
            player,
            compat: compat_used,
            whole_tree,
        } = match prepared {
            Ok(prepared) => prepared,
            Err(error) => {
                *lock_or(&self.pending) = None;
                let _ = std::fs::remove_dir_all(root.run_dir(instance_id, run_uuid));
                let error = damaged_again(error, instance.last_result.as_ref());
                if error.code == ErrorCode::RepairRequired {
                    let _ = state.update_instance(instance_id, |i| {
                        i.health = InstallationHealth::RepairRequired;
                    });
                }
                state.finish_run(&run_id, |run| {
                    run.state = if error.code == ErrorCode::OperationCancelled {
                        RunState::Cancelled
                    } else {
                        RunState::Failed
                    };
                    run.ended_at = Some(Utc::now());
                    run.error = Some(error.clone());
                });
                drop(permit);
                state.announce_runs();
                return Err(error);
            }
        };

        // The fast graphics card for this Java on Windows (every game since),
        //asked before the game starts since Windows reads it then.
        if cfg!(windows) {
            let (data, program) = (root.clone(), java.clone());
            let asked =
                tokio::task::spawn_blocking(move || crate::gpu::prefer_for(&data, &program)).await;
            match asked {
                Ok(Some(Ok(crate::gpu::Outcome::Set))) => state
                    .console()
                    .info("Graphics card: Windows starts this Java on the fast one"),
                Ok(Some(Ok(crate::gpu::Outcome::Theirs))) => state
                    .console()
                    .info("Graphics card: this Java keeps the one chosen in Windows"),
                Ok(Some(Ok(crate::gpu::Outcome::Skipped))) => state
                    .console()
                    .warn("Graphics card: no choice is kept for this Java, Windows decides"),
                Ok(Some(Err(_))) => state
                    .console()
                    .warn("Graphics card: the choice could not be written"),
                _ => {}
            }
        }

        // The player's command before the launch: a failure or a timeout
        // keeps the game from starting. A crash search's runs never run it.
        let facts = super::advanced::Facts {
            name: instance.display_name.clone(),
            id: instance_id,
            dir: root.instance_dir(instance_id),
            game_dir: root.game_dir(instance_id),
            java: java.clone(),
            version: instance.version_id.clone(),
        };
        let before = match &advanced.pre_launch {
            Some(words) if !probe => self.pre_launch(words.clone(), &facts, &run_id).await,
            _ => Ok(()),
        };
        // A phone opens the game's screen only for an app in front, and says nothing when
        // it does not: a player who left during the preparation gets the game on coming back.
        #[cfg(target_os = "android")]
        let before = match before {
            Ok(()) => super::android::in_front(&cancel, state.console()).await,
            failed => failed,
        };

        // Spawn boundary: serialized with cancellation.
        let spawned = before.and_then(|()| {
            let mut pending = lock_or(&self.pending);
            if cancel.is_cancelled() {
                Err(LauncherError::new(
                    ErrorCode::OperationCancelled,
                    "The launch was cancelled.",
                ))
            } else {
                *pending = None;
                self.spawn(
                    &root,
                    instance_id,
                    &run_id,
                    run_dir.clone(),
                    (start, &java, whole_tree),
                    &secrets,
                    permit,
                    ad.clone(),
                    (with_friends, probe, compat_used),
                    join.clone(),
                    &player,
                    (&advanced, &facts, instance.smooth.is_some()),
                )
                .inspect_err(|_| crate::sandbox::start_failed())
            }
        });
        match spawned {
            Ok(()) if probe => {
                state.update_run(&run_id, |run| {
                    if let Some(p) = run.probe.as_mut() {
                        p.armed = armed;
                    }
                });
            }
            Ok(()) => {
                if let Some(ad) = &ad {
                    ad.started(state, &instance.version_id);
                }
                let loader = instance
                    .loader
                    .as_ref()
                    .map(|l| crate::console::name(&l.kind));
                crate::stats::note(
                    state,
                    &crate::stats::Note::Started {
                        version: &instance.version_id,
                        loader: loader.as_deref(),
                    },
                );
                let modded = loader.is_some() && has_mods(&root.game_dir(instance_id));
                crate::stats::event(
                    state,
                    crate::stats::Area::Game,
                    if modded { "modded" } else { "plain" },
                );
                if let Some(pack) = crate::mods::content::catalog_pack(&root, instance_id) {
                    crate::stats::pack_game(state, &pack.version_id, crate::stats::PackGame::Run);
                }
                if instance.gamepad.is_some() {
                    crate::stats::event(state, crate::stats::Area::Gamepad, "played");
                }
                // A game in compatibility mode, by its driver.
                if let Some(driver) = compat_used {
                    crate::stats::compat(state, crate::stats::CompatStep::started(driver));
                } else {
                    // Else by its card's driver version, to find the bad ones.
                    for word in crate::pc_driver::here(None) {
                        crate::stats::event(state, crate::stats::Area::PcDriver, &word);
                    }
                }
                // A phone's game by its graphics chip's family only (stage 10), a
                // Chromebook's or an emulator's under a word of its own.
                if cfg!(target_os = "android") {
                    crate::stats::event(
                        state,
                        crate::stats::Area::PhoneGpu,
                        super::phone::run_word(),
                    );
                    // And by its resolution: "auto" or the player's own, and the
                    // percent.
                    let percent = crate::phone_resolution::for_launch(
                        instance.phone_resolution,
                        state.physical_mib(),
                    );
                    for word in crate::phone_resolution::words(instance.phone_resolution, percent) {
                        crate::stats::event(state, crate::stats::Area::PhoneResolution, word);
                    }
                }
            }
            Err(error) => {
                *lock_or(&self.pending) = None;
                let _ = std::fs::remove_dir_all(&run_dir);
                state.finish_run(&run_id, |run| {
                    run.state = if error.code == ErrorCode::OperationCancelled {
                        RunState::Cancelled
                    } else {
                        RunState::Failed
                    };
                    run.ended_at = Some(Utc::now());
                    run.error = Some(error.clone());
                });
                state.announce_runs();
                return Err(error);
            }
        }
        state
            .current_run()
            .filter(|r| r.run_id == run_id)
            .or_else(|| state.snapshot().last_run.filter(|r| r.run_id == run_id))
            .ok_or_else(|| LauncherError::internal("The game session disappeared."))
    }

    async fn preflight(
        &self,
        root: &DataRoot,
        instance_id: InstanceId,
        run: Uuid,
        settings: RunSettings,
        cancel: &CancelToken,
    ) -> LauncherResult<Prepared> {
        let cancelled =
            || LauncherError::new(ErrorCode::OperationCancelled, "The launch was cancelled.");
        let check_cancel = || {
            if cancel.is_cancelled() {
                Err(cancelled())
            } else {
                Ok(())
            }
        };
        let RunSettings {
            max_heap_mib,
            resolution,
            mode,
            custom_java,
            jvm_arguments,
            game_arguments,
            fullscreen,
            launcher_skins,
            guard,
            skins_eased,
            liteloader,
            rtx,
            probe,
            probe_world,
            compat,
            phone_resolution,
            phone_renderer,
            retina_off,
            jar_mods,
            sandbox,
        } = settings;
        // A friend's file still being checked: walled off without the network,
        // never where there is no sandbox (a phone), and never while parental controls are on.
        let held = crate::mods::held::in_installation(root, instance_id);
        if held && !crate::sandbox::OFFERED {
            return Err(crate::mods::held::not_walled());
        }
        if held && crate::parental::shared().has_pin() {
            return Err(crate::mods::held::parental_waits());
        }
        let sandbox = crate::mods::held::forced(sandbox, held);
        // Fresh access check (or the no-token profile); without it Java is never
        // started. It goes out while the files are checked.
        let mut identity: BoxFuture<'_, LauncherResult<LaunchIdentity>> = match &mode {
            LaunchMode::Account(profile_id) => self.auth.authorize(profile_id),
            LaunchMode::NoToken(profile) => {
                let identity = profile.identity();
                Box::pin(async move { Ok(identity) })
            }
            LaunchMode::World(play) => {
                let identity = play.identity();
                Box::pin(async move { Ok(identity) })
            }
        };
        let local = async {
            let lock = match reconcile::read_lock(&root.install_lock(instance_id))
                .map_err(|e| LauncherError::from_io(&e, "Reading the installation record"))?
            {
                LockState::Complete(lock) if lock.instance_id == instance_id => *lock,
                _ => return Err(repair_needed("lock")),
            };
            // A LabyMod build the list no longer pins: Repair moves the installation to
            // the newest pinned one (the install service's `move_on_from_unpinned_labymod`).
            if let Some(loader) = &lock.loader
                && loader.kind == crate::loader::LoaderKind::LabyMod
                && crate::loader::labymod::build(&lock.version_id, &loader.version)
                    .is_ok_and(|build| build.version != loader.version)
            {
                return Err(repair_needed("labymod"));
            }
            crate::runtime::rosetta::ensure_available(lock.os, lock.arch)?;
            if crate::runtime::rosetta::needed(lock.os, lock.arch) {
                self.host.app_state().console().info(
                    "Running Intel (x86_64) Java through Rosetta 2 for this Minecraft version",
                );
            }
            // Locked files, and what a loader installer produced: existence and size
            // (full hashes are Repair's job).
            let mut files = lock.artifacts.clone();
            if let Some(loader) = &lock.loader {
                files.extend(loader.generated.iter().cloned());
            }
            let files_root = root.clone();
            let missing = tokio::task::spawn_blocking(move || {
                files.iter().find_map(|a| {
                    let mut path = files_root.path().to_path_buf();
                    path.extend(a.path.split('/'));
                    match std::fs::metadata(&path) {
                        Ok(m) if m.is_file() && m.len() == a.size => None,
                        _ => Some(a.path.clone()),
                    }
                })
            })
            .await
            .map_err(|_| LauncherError::internal("A file check stopped unexpectedly."))?;
            if missing.is_some() {
                return Err(repair_needed("files"));
            }
            check_cancel()?;
            // A phone has only the app's own Java.
            let (java, java_major) = match custom_java {
                Some(path) if !cfg!(target_os = "android") => self.custom_java(path, &lock).await?,
                _ => (self.private_java(root, &lock).await?, lock.runtime.major),
            };
            check_cancel()?;
            let plan = self.locked_plan(&lock).await?;
            lock::project_asset_index(
                root,
                &SafeName::parse(&lock.asset_index.id)?,
                &lock.asset_index.sha1,
            )?;
            Ok((lock, java, java_major, plan))
        };
        let mut local = std::pin::pin!(local);
        // A problem with the files comes first: Repair is needed whatever the
        // account says. The account is asked before the files are read.
        let mut answered = None;
        let (lock, java, java_major, plan) = loop {
            tokio::select! {
                biased;
                () = cancel.cancelled() => return Err(cancelled()),
                identity = &mut identity, if answered.is_none() => answered = Some(identity),
                checked = &mut local => break checked?,
            }
        };
        check_cancel()?;
        let identity = match answered {
            Some(identity) => identity?,
            None => tokio::select! {
                identity = identity => identity?,
                () = cancel.cancelled() => return Err(cancelled()),
            },
        };
        check_cancel()?;
        let player = identity.player_name.clone();
        if identity.offline {
            self.host.app_state().console().warn(format!(
                "Offline: {} starts without the online account check; multiplayer and \
                 Realms need the connection",
                identity.player_name
            ));
        }
        // Only versions started through Minecraft's own main class know `--demo`;
        // older ones would run the full game, so a no-token identity cannot start them.
        // A mod loader hands the arguments on to that same class.
        let runs_the_tweaker = plan.loader.as_ref().is_some_and(|l| {
            matches!(
                l.kind,
                crate::loader::LoaderKind::Lwjgl3ify | crate::loader::LoaderKind::Cleanroom
            )
        });
        if identity.notoken && (plan.main_class == LAUNCHWRAPPER_MAIN_CLASS || runs_the_tweaker) {
            // Forge's launchwrapper tweaker (1.12.2) drops `--demo` and would
            // start the full game; lwjgl3ify and Cleanroom run the same tweaker.
            return Err(LauncherError::new(
                ErrorCode::NoTokenUnavailable,
                "This mod loader version cannot run the demo. Sign in with an account \
                 that owns Minecraft to play it.",
            ));
        }
        if identity.notoken && plan.game_main_class() != NOTOKEN_MAIN_CLASS {
            return Err(LauncherError::new(
                ErrorCode::NoTokenUnavailable,
                "This Minecraft version has no demo mode. Sign in with an account that \
                 owns Minecraft to play it.",
            ));
        }

        // On a phone the game runs in the app's game process, with the engine's LWJGL.
        let phone = runtime::app::is_app_java(&java);
        if phone
            && let Some(loader) = &plan.loader
            && loader.kind == crate::loader::LoaderKind::Cleanroom
            && !crate::loader::meta::cleanroom_on_phone(&loader.version)
        {
            // stage 6: before 0.5.16 Cleanroom brings LWJGL 3.3.6 in the game's profile.
            return Err(LauncherError::new(
                ErrorCode::UnsupportedPlatform,
                "Cleanroom versions before 0.5.16 don’t run on phones. Choose a newer Cleanroom for this installation.",
            )
            .with_detail("engine", "cleanroom".to_owned()));
        }
        if phone {
            let major = runtime::app::major_of(&java).unwrap_or(runtime::app::MAJOR);
            super::phone::supported(&plan.libraries, &plan.classpath, &plan.main_class, major)
                .map_err(|error| {
                    // The honest reason when the app has no Java 8 to choose yet.
                    let java8 = runtime::app::this_arch().is_some_and(|arch| {
                        runtime::app::listed(arch).iter().any(|e| e.major == 8)
                    });
                    let engine = error
                        .safe_details
                        .as_ref()
                        .and_then(|details| details.get("engine"));
                    if engine == Some(&crate::error::SafeValue::from("launchwrapper".to_owned()))
                        && !java8
                    {
                        LauncherError::new(
                            ErrorCode::UnsupportedPlatform,
                            "This installation starts through launchwrapper (Forge up to 1.12.2, \
                         LiteLoader), which needs Java 8 for the phone. This version \
                         of the app doesn’t have it yet. It will be added in an update.",
                        )
                        .with_detail("engine", "launchwrapper".to_owned())
                        .with_detail("java", major.to_string())
                    } else {
                        error
                    }
                })?;
        }
        let run_dir = root.run_dir(instance_id, run);
        let natives = run_dir.join("natives");
        let game_dir = root.game_dir(instance_id);
        plain_game_folder(&game_dir)?;
        let (assets_root, assets_plan, assets_game_dir) =
            (root.clone(), plan.clone(), game_dir.clone());
        let game_assets = tokio::task::spawn_blocking(move || {
            super::legacy::prepare_assets(&assets_root, &assets_plan, &assets_game_dir)
        })
        .await
        .map_err(|_| LauncherError::internal("Preparing assets stopped unexpectedly."))??;
        check_cancel()?;
        // What a loader checks in the game folder (FML's `lib/` before 1.6),
        // and the mods lwjgl3ify needs; the ones the launcher put there go
        // once the installation stops using them.
        let placed = root.placed_mods(instance_id);
        if !plan.game_files.is_empty() || std::fs::symlink_metadata(&placed).is_ok() {
            let (files_root, files, files_dir) =
                (root.clone(), plan.game_files.clone(), game_dir.clone());
            tokio::task::spawn_blocking(move || {
                super::legacy::place_game_files(&files_root, &files, &files_dir, &placed)
            })
            .await
            .map_err(|_| LauncherError::internal("A file check stopped unexpectedly."))??;
            check_cancel()?;
        }
        // GTNH Lib's dependency loader may ask only for the libraries laid out above
        // another one is named before the game starts, in plain words.
        let library_folder = format!("{}/", crate::loader::lwjgl3ify::LIBRARY_FOLDER);
        if plan
            .game_files
            .iter()
            .any(|f| f.name.starts_with(&library_folder))
        {
            let (check_dir, major) = (game_dir.clone(), lock.java_major);
            tokio::task::spawn_blocking(move || super::deploader::check(&check_dir, major))
                .await
                .map_err(|_| LauncherError::internal("A file check stopped unexpectedly."))??;
            check_cancel()?;
        }
        // Legacy Forge 1.7/1.8 mods (CodeChickenCore, ForgeMultipart, MrTJPCore,
        // bspkrsCore dependents, Thaumcraft 4/5) try to download runtime jars from
        // dead or redirected hosts at startup, corrupting jars or blocking in a
        // Swing dialog. Pre-fetch verified jars into `mods/<game_version>/`.
        if lock
            .loader
            .as_ref()
            .is_some_and(|l| l.kind == crate::loader::LoaderKind::Forge)
            && super::deploader::is_legacy_deploader_version(&lock.version_id)
        {
            let placed = tokio::select! {
                count = super::deploader::prepare_legacy_deps(
                    &game_dir,
                    &lock.version_id,
                    &self.launcher_version,
                ) => count,
                () = cancel.cancelled() => return Err(cancelled()),
            };
            if placed > 0 {
                self.host
                    .app_state()
                    .console()
                    .info(format!("{placed} legacy dependency jars prepared"));
            }
            check_cancel()?;
        }
        // The player's own jar mods: the jar the game plays is built with
        // them laid over it.
        let plan = if jar_mods.is_empty() {
            plan
        } else {
            let (own_root, mut own_plan) = (root.clone(), plan);
            let count = jar_mods.len();
            let plan = tokio::task::spawn_blocking(move || {
                crate::jar_mods::apply(&own_root, instance_id, &jar_mods, &mut own_plan)
                    .map(|()| own_plan)
            })
            .await
            .map_err(|_| {
                LauncherError::internal("Building the game jar stopped unexpectedly.")
            })??;
            self.host
                .app_state()
                .console()
                .info(format!("{count} jar mods laid over the game jar"));
            check_cancel()?;
            plan
        };
        // Fenek Skins: never stops the launch. The signed list kept
        // for the player's update channel may name a newer jar. On a phone too
        // (stage 7): a loader's jar in `mods/`, the vanilla game's Java agent through
        // `phone::prepare_with`, which lets in that one agent only.
        let loader_kind = lock.loader.as_ref().map(|l| l.kind);
        let parental_view = crate::parental::shared().view(None);
        let need_skins_list = launcher_skins || guard || probe_world.is_some() || parental_view.on;
        let listed = match crate::update::public_key() {
            Some(key) if need_skins_list => {
                let (list_root, key) = (root.clone(), key.to_owned());
                let channel = self.host.app_state().settings().update_channel;
                tokio::task::spawn_blocking(move || {
                    skins_mod::list::kept(&list_root, &key, channel)
                })
                .await
                .ok()
                .flatten()
            }
            _ => None,
        };
        // After a crash of our own: this game goes without what crashed, until the
        // installation gets another version of the mod or its other mods change.
        let eased = match skins_eased {
            Some(record) => {
                let coming = skins_mod::coming(listed.as_ref(), &lock.version_id, loader_kind);
                let mods = game_dir.join("mods");
                let mark = tokio::task::spawn_blocking(move || crate::skins_ease::mods_mark(&mods))
                    .await
                    .unwrap_or_default();
                if coming.is_none_or(|version| record.holds(&version, &mark)) {
                    Some(record.step)
                } else {
                    let _ = self
                        .host
                        .app_state()
                        .update_instance(instance_id, |i| i.skins_eased = None);
                    None
                }
            }
            None => None,
        };
        let without_mod = eased == Some(crate::skins_ease::Step::All);
        let (launcher_skins, guard) = (launcher_skins && !without_mod, guard && !without_mod);
        // The guard is a part of the mod: with it on, the mod is in the game even
        // when the installation's skins are off, and then draws none.
        let guard = guard && skins_mod::guards_with(listed.as_ref(), &lock.version_id, loader_kind);
        // A search in a world needs the mod's word that the world has played.
        let probe_world = probe_world.filter(|_| {
            skins_mod::probes_worlds_with(listed.as_ref(), &lock.version_id, loader_kind)
        });
        // The parental control in the game: the minutes left and the safe chat. With
        // it on, the mod is in the game even when the installation's skins are off.
        // A crash search's runs are games too: they get the time left and the
        // safe chat as well.
        let parental_here = parental_view.on
            && skins_mod::parental_in_game_with(listed.as_ref(), &lock.version_id, loader_kind);
        let safe_chat = parental_here && crate::parental::shared().safe_chat();
        let skins_here = launcher_skins || guard || probe_world.is_some() || parental_here;
        let skins = skins_mod::prepare(
            root,
            self.skins_mod.as_ref(),
            &skins_mod::Setup {
                game_version: &lock.version_id,
                loader: loader_kind,
                enabled: skins_here,
                game_dir: &game_dir,
                listed: listed.as_ref(),
            },
            cancel,
        )
        .await;
        check_cancel()?;
        // LiteLoader next to Forge: its pinned jar in `mods/`, where Forge
        // loads it; the launcher's own copy goes once it is turned off.
        let with_forge = lock
            .loader
            .as_ref()
            .filter(|l| l.kind == crate::loader::LoaderKind::Forge)
            .and(liteloader.as_deref())
            .map(|version| crate::loader::liteloader::build(&lock.version_id, version))
            .transpose()?;
        let mods_dir = game_dir.join("mods");
        if let Some(build) = with_forge {
            let client = crate::net::PublicClient::new(
                crate::net::SourcePolicy::ModLoaders,
                &self.launcher_version,
            )?;
            tokio::select! {
                placed = crate::loader::liteloader::sync_mods(root, &mods_dir, Some((&build, &client))) => placed?,
                () = cancel.cancelled() => return Err(cancelled()),
            }
            self.host
                .app_state()
                .console()
                .info(format!("LiteLoader {} added next to Forge", build.version));
        } else if mods_dir.is_dir() {
            crate::loader::liteloader::sync_mods(root, &mods_dir, None).await?;
        }
        check_cancel()?;
        // NVIDIA's RTX Remix: its pinned jar from the launcher's own files,
        // the runtime it unpacked checked, NVIDIA's reports as the player chose.
        let rtx_launch = match &rtx {
            Some(record) if !phone => {
                Some(crate::rtx::prepare(root, &game_dir, &java, record).await?)
            }
            _ => None,
        };
        let jvm_arguments: Vec<String> = rtx_launch
            .iter()
            .flat_map(|l| l.jvm.iter().cloned())
            .chain(
                (skins.active && eased.is_some()).then(|| crate::skins_ease::LOOKS_OFF.to_owned()),
            )
            .chain(jvm_arguments)
            .collect();
        check_cancel()?;
        // "Smooth play": the game's frames are counted on this computer, so
        // the installation page can show how it ran before and after. Never stops the launch.
        let frames_agent = if phone || probe {
            None
        } else {
            skins_mod::frames_agent(root, self.skins_mod.as_ref(), cancel).await
        };
        let frames_out = run_dir.join(crate::frames::FILE);
        check_cancel()?;
        // Compatibility mode: never stops the launch; without Mesa the game
        // starts as it would.
        let compat_driver = compat.driver;
        let compat = if compat.on && crate::compat::OFFERED && !phone {
            self.compat(root, lock.arch, compat_driver, cancel, probe)
                .await
        } else {
            None
        };
        check_cancel()?;
        let console = self.host.app_state().console();
        if let Some(problem) = skins.problem {
            console.warn(problem);
        } else if skins.active {
            console.info("Fenek Skins added to the game");
        }
        if eased.is_some() {
            console.info("Fenek Skins: eased after its own crash");
        }
        // Which version this game had, for a crash of its own.
        if let Some(version) = &skins.version {
            let logs = root.run_logs(run);
            let _ = std::fs::create_dir_all(&logs);
            let _ = std::fs::write(logs.join(crate::skins_ease::VERSION_FILE), version);
        }
        // Games before 1.6: the game folder set before the game starts, and for the
        // oldest the window's close said; Forge 1.7: its tweakers sorted for Java 8.
        // Without the jar the game starts as Mojang's launcher starts it.
        let legacy_tweaker = if super::legacy::legacy_tweaker(&plan).is_some() {
            let tweaker_root = root.clone();
            match tokio::task::spawn_blocking(move || {
                super::legacy::legacy_tweaker_jar(&tweaker_root)
            })
            .await
            {
                Ok(Ok(jar)) => Some(jar),
                _ => {
                    console.warn("The launcher's tweaker for old versions could not be written");
                    None
                }
            }
        } else {
            None
        };
        // "Invite friends": the folder the mod and the launcher share,
        // made before the game starts (the player's alone on Unix; on Windows its
        // request is written private). Never in a demo; without it the
        // mod keeps the feature off.
        let skins_share = if skins.active && !identity.notoken && !probe {
            let share_run = run_dir.clone();
            tokio::task::spawn_blocking(move || {
                crate::worlds::solo::channel::make_folder(&share_run)
            })
            .await
            .ok()
            .flatten()
        } else {
            None
        };
        // "The world is restarting": the mod hears from this folder when
        // to join the room's world again.
        if let (Some(share), LaunchMode::World(play)) = (skins_share.as_deref(), &mode) {
            crate::worlds::rejoin::register(share, &play.room, play.port);
        }
        // "Find the culprit": where the skins mod says that the menu was shown.
        let probe_out = run_dir.join(crate::bisect::PROBE_FILE);
        let armed = probe && skins.active && skins.capabilities.probe;
        // The touch controls' buttons by the player's state (stage 4), on a phone.
        let touch_out = run_dir.join(skins_mod::TOUCH_FILE);
        let touch = phone && skins.active && !probe && skins.capabilities.touch;
        let guard_out = run_dir.join(crate::guard::FILE);
        let guard = guard && skins.active && skins.capabilities.guard;
        let parental_out = run_dir.join(skins_mod::PARENTAL_FILE);
        let parental_here = parental_here && skins.active && skins.capabilities.parental;
        // The safe chat is only in our mod: under it a game without the mod does not
        // start, whatever its loader or version.
        if parental_view.on && crate::parental::shared().safe_chat() && !parental_here {
            return Err(LauncherError::new(
                ErrorCode::UnsupportedPlatform,
                "This game version isn’t available while safe chat is on, because it doesn’t have our mod that hides bad words and links.",
            ));
        }
        let chat_out = run_dir.join(skins_mod::CHAT_GUARD_FILE);
        let chat_lists = if parental_here && safe_chat {
            crate::signed_data::chat_guard::file()
        } else {
            None
        };
        // The game's closed servers: our signed list in the run's file, which the
        // compat agent points the game at. Without a signed list that holds, the game
        // reads Mojang's list as it would.
        let closed_out = run_dir.join(CLOSED_SERVERS_FILE);
        let closed_servers = match crate::signed_data::blocked_servers::file() {
            Some(list) => {
                crate::compat::closed_servers_option(root, &closed_out).map(|option| (option, list))
            }
            None => None,
        };
        // Java's write check in the Windows sandbox's Low game.
        let low_writes = crate::compat::low_writes_option(root, sandbox);
        // The certificates Java trusts: Mozilla's and the system's, so an
        // antivirus that looks into HTTPS leaves skins and server login working. On a
        // computer only; without the file the game starts with Java's own list.
        let trust_store = if phone {
            None
        } else {
            let trust_root = root.clone();
            let prepared =
                tokio::task::spawn_blocking(move || super::trust::prepare(&trust_root)).await;
            let state = self.host.app_state();
            match prepared {
                Ok(super::trust::Prepared::Ready { file, system }) => {
                    if !probe {
                        crate::stats::trust(state, crate::stats::TrustStep::Store);
                        if system > 0 {
                            crate::stats::trust(state, crate::stats::TrustStep::SystemRoots);
                        }
                    }
                    Some(file)
                }
                _ => {
                    console.warn(
                        "Java trust store not written: the game uses Java's own certificates",
                    );
                    if !probe {
                        crate::stats::trust(state, crate::stats::TrustStep::Failed);
                    }
                    None
                }
            }
        };
        // LabyMod: its guard in the compat agent keeps it to the files we pinned;
        // without the guard's list LabyMod does not start.
        let labymod_guard = match plan.loader.as_ref() {
            Some(loader) if loader.kind == crate::loader::LoaderKind::LabyMod && !phone => {
                // Under the parental control only where our mod was seen working in it
                // and is in this game now, so the time left and the safe chat are there
                //
                if parental_view.on
                    && !(skins_mod::labymod_under_parental_with(listed.as_ref(), &lock.version_id)
                        && parental_here)
                {
                    return Err(LauncherError::new(
                        ErrorCode::UnsupportedPlatform,
                        "LabyMod isn’t available for this game version while parental control is on.",
                    ));
                }
                let guard_out = run_dir.join(LABYMOD_GUARD_FILE);
                let (option, agent) =
                    crate::compat::labymod_option(root, &guard_out).ok_or_else(|| {
                        LauncherError::internal("Couldn’t save LabyMod’s protection.")
                    })?;
                let mut extra: Vec<PathBuf> = vec![agent];
                extra.extend(skins.agent.iter().cloned());
                extra.extend(frames_agent.iter().cloned());
                extra.extend(legacy_tweaker.iter().cloned());
                #[cfg(feature = "live-test")]
                extra.extend(live_test_agents(&jvm_arguments));
                let list = labymod_guard_list(
                    root,
                    &plan,
                    &lock.version_id,
                    &loader.version,
                    &game_dir,
                    &extra,
                    parental_view.on,
                )?;
                Some((option, guard_out, list))
            }
            _ => None,
        };
        let mut compat_jvm = compat.as_ref().map_or_else(Vec::new, |c| c.jvm.clone());
        // Low file numbers for the window of a large pack on Linux (`LowFiles.java`), before
        // the game opens its mods. LabyMod's guard takes no other agent of its kind.
        if !phone
            && labymod_guard.is_none()
            && plan.loader.is_some()
            && has_mods(&game_dir)
            && let Some(option) = crate::compat::low_files_option(root, &plan.libraries)
        {
            compat_jvm.push(option);
        }
        // An old game's window on a Mac. LabyMod's guard takes no other agent here either.
        if labymod_guard.is_none()
            && let Some(option) = crate::compat::main_thread_option(
                root,
                &plan.libraries,
                plan.jvm_arguments.iter().chain(&jvm_arguments),
            )
        {
            compat_jvm.push(option);
        }
        check_cancel()?;
        let compiled = compile::compile(&LaunchInputs {
            plan: &plan,
            root,
            game_dir: &game_dir,
            game_assets: &game_assets,
            natives_dir: &natives,
            max_heap_mib,
            resolution,
            identity: &identity,
            launcher_version: &self.launcher_version,
            extra_jvm_args: &jvm_arguments,
            java_major,
            extra_game_args: &game_arguments,
            fullscreen,
            compat_jvm: &compat_jvm,
            closed_servers: closed_servers.as_ref().map(|(option, _)| option.as_str()),
            low_writes: low_writes.as_deref(),
            labymod_guard: labymod_guard.as_ref().map(|(option, _, _)| option.as_str()),
            skins_agent: skins.agent.as_deref(),
            retina_off,
            frames_agent: frames_agent
                .as_deref()
                .map(|agent| (agent, frames_out.as_path())),
            skins_api: skins.active.then(skins_mod::mod_api).flatten(),
            skins_share: skins_share.as_deref(),
            skins_menu: crate::worlds::solo::menu_buttons(crate::worlds::solo::guest_limit(
                self.host.app_state(),
            )),
            trust_store: trust_store.as_deref(),
            legacy_tweaker: legacy_tweaker.as_deref(),
            probe: probe.then_some(probe_out.as_path()),
            probe_world: probe_world
                .filter(|_| armed && skins.capabilities.world_probe)
                .map(|seconds| super::compile::ProbeWorld {
                    seconds,
                    from_menu: !super::server::quick_play(&lock.version_id),
                }),
            touch: touch.then_some(touch_out.as_path()),
            guard: guard.then_some(guard_out.as_path()),
            parental: parental_here.then_some(parental_out.as_path()),
            chat_guard: chat_lists.as_ref().map(|_| chat_out.as_path()),
            skins_off: (guard || probe_world.is_some() || parental_here) && !launcher_skins,
        })?;
        let storage = |e: std::io::Error| LauncherError::from_io(&e, "Preparing the launch");
        std::fs::create_dir_all(&game_dir).map_err(storage)?;
        std::fs::create_dir_all(&natives).map_err(storage)?;
        for dir in &compiled.native_dirs {
            std::fs::create_dir_all(dir).map_err(storage)?;
        }
        if let Some((_, guard_out, list)) = &labymod_guard
            && crate::storage::atomic::write(guard_out, list.as_bytes()).is_err()
        {
            return Err(LauncherError::internal(
                "Couldn’t save LabyMod’s protection.",
            ));
        }
        if parental_here
            && crate::parental::game::start(parental_out.clone(), &parental_view).is_err()
        {
            console.warn("The play time file for the game was not written");
        }
        if let Some((_, list)) = &closed_servers
            && crate::storage::atomic::write(&closed_out, list.as_bytes()).is_err()
        {
            // The agent finds no file and leaves Mojang's list in place.
            console.warn("The closed servers file for the game was not written");
        }
        if let Some(lists) = &chat_lists
            && crate::storage::atomic::write(&chat_out, lists.as_bytes()).is_err()
        {
            console.warn("The safe chat file for the game was not written");
        }
        if !plan.natives.is_empty() && !phone {
            let (native_root, jars, dest) = (root.clone(), plan.natives.clone(), natives.clone());
            tokio::task::spawn_blocking(move || {
                super::legacy::extract_natives(&native_root, &jars, &dest)
            })
            .await
            .map_err(|_| {
                LauncherError::internal("Preparing native libraries stopped unexpectedly.")
            })??;
        }
        if cfg!(target_os = "macos") && super::phone::lwjgl2(&plan.libraries) {
            self.host
                .app_state()
                .update_run(&run.to_string(), |summary| summary.mac_window_ahead = true);
        }
        if phone {
            if super::phone::forge_splash(
                plan.loader.as_ref().map(|loader| loader.kind),
                &plan.main_class,
            ) && let Err(error) = super::phone::turn_off_forge_splash(&game_dir)
            {
                console.warn(format!(
                    "Forge's loading screen could not be turned off ({:?})",
                    error.kind()
                ));
            }
            if phone_renderer == super::phone::PhoneRendererChoice::Gl4es
                && phone_renderer.for_game(
                    Some(plan.runtime.major),
                    plan.loader.as_ref().map(|loader| loader.kind),
                ) != phone_renderer
            {
                console.warn(
                    "GL4ES gives OpenGL 2.1 and this game needs a newer one: using the automatic renderer",
                );
            }
            let base_renderer = super::phone::Renderer::resolve(
                phone_renderer,
                plan.runtime.major,
                plan.loader.as_ref().map(|loader| loader.kind),
            );
            let (mut launch, left_out) = super::phone::prepare_with(
                &compiled,
                &run_dir,
                &super::phone::lwjgl_paths(&plan.libraries),
                base_renderer,
                skins.agent.as_deref(),
                closed_servers.as_ref().map(|(option, _)| option.as_str()),
            )?;
            // A new world's spawn chunks on a phone that is not strong: its default lowered,
            // so a new world opens sooner (`phone_pace::spawn_chunks`). The rule's default stays
            // while there is a world made before the rule: the game would give it the lowered
            // one too. A game before the rule (up to 1.20.4) has one size for every world.
            let tier = crate::smooth::this_phone_tier(self.host.app_state().physical_mib());
            if let Some(radius) = crate::phone_pace::spawn_chunks(tier) {
                let worlds_dir = game_dir.clone();
                let only_new = tokio::task::spawn_blocking(move || {
                    crate::worlds::level_rules::every_world_has(&worlds_dir, "spawnChunkRadius")
                })
                .await
                .unwrap_or(false);
                if let Some(option) = crate::compat::spawn_chunks_option(root, radius, !only_new) {
                    launch.jvm.push(option);
                }
            }
            // Such a phone draws a frame before it has caught its world up all the way
            // (`phone_pace::catch_up`); the phone lab may ask for the game's own way.
            let catch_up = crate::phone_pace::catch_up(tier);
            #[cfg(debug_assertions)]
            let catch_up = catch_up.filter(|_| !crate::commands::lab_play::game_steps());
            if let Some(option) = catch_up.and_then(|ms| crate::compat::catch_up_option(root, ms)) {
                launch.jvm.push(option);
            }
            // Create's drawing library writes past its memory, which on a phone is Java's
            // too (`FlywheelLevel.java`), and its shaders for 1.16.5 end a game that draws
            // with gl4es (`FlywheelShaders.java`).
            if plan.loader.is_some()
                && has_mods(&game_dir)
                && let Some(option) = crate::compat::flywheel_option(root)
            {
                launch.jvm.push(option);
            }
            // The launcher's screen closes while the game plays on such a phone, leaving the
            // game its web view's memory (`phone_pace::leave_launcher`).
            launch.leave_launcher = crate::phone_pace::leave_launcher(tier);
            launch.lwjgl2 = super::phone::lwjgl2(&plan.libraries);
            launch.lwjgl_modules = super::phone::own_lwjgl(
                plan.loader.as_ref().map(|loader| loader.kind),
                &plan.libraries,
            );
            launch.applet = super::phone::applet(&plan.main_class, &plan.game_arguments);
            let mut launch = launch.on_java(&java, &root.runtimes_dir())?;
            // Java's class cache (`GameCds.kt`) takes no class of a signed jar: the game's
            // own jar goes without Mojang's signature where the cache is used.
            if launch.java >= 17 && launch.module_path.is_empty() {
                let mut classpath = std::mem::take(&mut launch.classpath);
                let clients = root.path().join("shared").join("clients");
                let (classpath, swapped) = tokio::task::spawn_blocking(move || {
                    let swapped = super::unsigned_client::swap(&mut classpath, &clients);
                    (classpath, swapped)
                })
                .await
                .map_err(|_| {
                    LauncherError::new(ErrorCode::GameSpawnFailed, "Preparing the launch")
                })?;
                launch.classpath = classpath;
                if swapped.is_err() {
                    console.warn("The game's jar could not be copied for the class cache");
                }
            }
            let settings = self.host.app_state().settings();
            let language = settings.language;
            launch.touch = Box::new(super::phone::TouchWords::for_language(language.as_str()));
            launch.links = super::phone::LinkWords::for_language(language.as_str());
            launch.dark = match settings.theme {
                crate::storage::models::Theme::Dark => Some(true),
                crate::storage::models::Theme::Light => Some(false),
                crate::storage::models::Theme::System => None,
            };
            launch.hosts = crate::worlds::solo::guest_limit(self.host.app_state()) > 0;
            launch.safe_links = parental_view.on && crate::parental::shared().safe_chat();
            launch.resolution = phone_resolution;
            // What the game screen shows while the game starts: the installation's name,
            // its facts and the picture the interface drew for it, if it is still a cover.
            let version = self.host.app_state().instance(instance_id).map(|file| {
                launch.title = super::phone::shown_text(&file.display_name);
                file.version_label()
            });
            launch.cover = crate::icons::cover(root, instance_id);
            // The screen's rate and steady frames: by the phone's tier, and the
            // parts the update server turned off for this phone.
            let device = super::phone::device();
            let model = phone_model();
            let this_phone = crate::phone_pace::Phone {
                model: model.as_deref(),
                gpu: device.as_ref().map_or("unknown", |d| d.gpu),
                android: device.as_ref().map_or(0, |d| d.android),
            };
            let tier = crate::smooth::this_phone_tier(self.host.app_state().physical_mib());
            launch.pace = crate::phone_pace::for_launch(tier, this_phone);
            // The driver's work on a thread of its own.
            launch.gl_thread = crate::phone_pace::gl_thread(tier, this_phone);
            // Texture updates the way the phone's driver is quick at; the pack
            // older launchers held animated blocks still with is taken out.
            launch.uploads = crate::phone_pace::uploads(this_phone);
            {
                let game = root.game_dir(instance_id);
                match tokio::task::spawn_blocking(move || crate::still_blocks::take_out(&game))
                    .await
                {
                    Ok(Ok(true)) => console.info("Animated blocks move again on this phone"),
                    Ok(Ok(false)) => {}
                    _ => console.warn("The old pack that held animated blocks still was left"),
                }
            }
            // Zink (stage 8): our Mesa, checked file by file before every game and
            // downloaded the first time; without it the game draws as it would.
            if phone_renderer.for_game(
                Some(plan.runtime.major),
                plan.loader.as_ref().map(|loader| loader.kind),
            ) == super::phone::PhoneRendererChoice::Zink
            {
                let list = crate::phone_mesa::list();
                match crate::phone_mesa::offered(&list, launch.java, this_phone) {
                    Ok(build) => {
                        match crate::phone_mesa::have(root, self.phone_mesa.as_ref(), build, cancel)
                            .await
                        {
                            Some(mesa) => {
                                launch = launch.with_zink(mesa, &root.runtimes_dir())?;
                                console.info("The game draws with zink");
                            }
                            None => console.warn(
                                "Mesa for zink could not be downloaded or checked: the game draws as usual",
                            ),
                        }
                    }
                    Err(refusal) => console.warn(format!(
                        "Zink is not offered for this game here ({}): the game draws as usual",
                        refusal.word()
                    )),
                }
                check_cancel()?;
            }
            // Native patches: libraries this game needs that this APK lacks,
            // checked file by file before every game and downloaded the first time;
            // without them the game starts as it would.
            let mut natives_in_use = Vec::new();
            if let Some((game, loader)) = self
                .host
                .app_state()
                .instance(instance_id)
                .map(|f| (f.version_id.clone(), f.loader.as_ref().map(|l| l.kind)))
            {
                let list = crate::phone_natives::list();
                if let Some(patch) = crate::phone_natives::for_game(
                    &list,
                    &game,
                    loader,
                    self.host.app_state().app_version(),
                ) {
                    match crate::phone_natives::have(root, self.phone_natives.as_ref(), patch, &[], cancel)
                        .await
                    {
                        Some(dir) => {
                            launch = launch.with_natives(dir, &root.runtimes_dir())?;
                            natives_in_use.push(crate::phone_natives::key(patch));
                            console.info(format!("Native patch {} added to the game", patch.id));
                        }
                        None => console.warn(format!(
                            "Native patch {} could not be downloaded or checked: the game starts without it",
                            patch.id
                        )),
                    }
                }
                check_cancel()?;
                // A fix of the engine, checked the same way; without it the game
                // runs on the APK's own.
                if let Some(fix) = crate::phone_engine::for_game(
                    &game,
                    loader,
                    launch.java,
                    self.host.app_state().app_version(),
                ) {
                    match crate::phone_natives::have(
                        root,
                        self.phone_natives.as_ref(),
                        &fix,
                        &natives_in_use,
                        cancel,
                    )
                    .await
                    {
                        Some(dir) => {
                            launch = launch.with_engine(dir, &root.runtimes_dir())?;
                            natives_in_use.push(crate::phone_natives::key(&fix));
                            console.info(format!("Engine fix {} added to the game", fix.id));
                        }
                        None => console.warn(format!(
                            "Engine fix {} could not be downloaded or checked: the game starts without it",
                            fix.id
                        )),
                    }
                    check_cancel()?;
                }
            }
            // Libraries that this game's mods carry only for computers: ours are
            // loaded in their place; without one its mod fails as it would.
            let libraries = crate::phone_mod_libraries::list();
            if plan.loader.is_some() && !libraries.is_empty() {
                let mods = game_dir.join("mods");
                let stop = cancel.clone();
                let needed = tokio::task::spawn_blocking(move || {
                    crate::phone_mod_libraries::needed(&mods, &libraries, &stop)
                })
                .await
                .unwrap_or_default();
                check_cancel()?;
                let version = self.host.app_state().app_version();
                let (newer, needed): (Vec<_>, Vec<_>) =
                    needed.into_iter().partition(|l| l.needs_newer(version));
                for library in newer {
                    console.warn(format!(
                        "A mod's library {} needs launcher {} or newer: update the launcher",
                        library.file.name,
                        library.since.unwrap_or_default()
                    ));
                }
                let ready = crate::phone_mod_libraries::have(
                    root,
                    self.phone_natives.as_ref(),
                    &needed,
                    &natives_in_use,
                    cancel,
                )
                .await;
                if !ready.swaps.is_empty() {
                    console.info("Libraries of mods built for the phone added to the game");
                }
                launch.mod_libraries = ready.swaps;
                launch.jvm.extend(ready.options);
                for name in ready.missing {
                    console.warn(format!(
                        "A mod's library could not be downloaded or checked: {name}"
                    ));
                }
                check_cancel()?;
            }
            // Buttons for the keys of this game's mods.
            let keys = crate::mod_keys::list();
            if plan.loader.is_some() && !keys.is_empty() {
                let mods = game_dir.join("mods");
                let (run, stop) = (run_dir.clone(), cancel.clone());
                let language = language.clone();
                launch.mod_keys = tokio::task::spawn_blocking(move || {
                    crate::mod_keys::buttons(&mods, &run, &keys, language.as_str(), &stop)
                })
                .await
                .unwrap_or_default();
                check_cancel()?;
            }
            // Tips about this phone and this game while it starts.
            launch.tips = crate::start_tips::for_launch(
                language.as_str(),
                crate::start_tips::Game {
                    tier: crate::smooth::this_phone_tier(self.host.app_state().physical_mib()),
                    mods: launch.mod_keys.len(),
                    hosts: launch.hosts,
                },
            );
            // After zink: the facts line says how the game draws.
            if let Some(version) = version {
                launch.facts = super::phone::start_facts(&version, &launch, phone_renderer);
            }
            if !left_out.is_empty() {
                console.warn(format!(
                    "Not passed to the game on a phone: {}",
                    left_out.join(", ")
                ));
            }
            return Ok(Prepared {
                start: Start::Phone(launch),
                secrets: compiled.secrets().to_vec(),
                run_dir,
                java,
                armed,
                player,
                compat: None,
                whole_tree: false,
            });
        }
        // Non-ASCII arguments must survive Java's native decoding.
        let check_java = java.clone();
        let args: Vec<String> = compiled
            .jvm_args
            .iter()
            .chain(compiled.game_args.iter())
            .filter(|a| !a.is_ascii())
            .filter(|a| !compiled.secrets().iter().any(|s| a.contains(s.as_str())))
            .cloned()
            .collect();
        tokio::task::spawn_blocking(move || {
            let refs: Vec<&str> = args.iter().map(String::as_str).collect();
            super::encoding::check(&check_java, &refs)
        })
        .await
        .map_err(|_| LauncherError::internal("An encoding check stopped unexpectedly."))??;
        check_cancel()?;
        let (mut command, _, input) = argfile::build_command(
            &java,
            &compiled,
            (&run_dir.join("jvm.args"), &run_dir.join("entry")),
            self.force_argfile,
        )?;
        if let Some(compat) = &compat {
            command.envs(compat.env.iter().map(|(k, v)| (*k, v.as_str())));
        }
        if let Some(rtx) = &rtx_launch {
            command.envs(rtx.env.iter().map(|(k, v)| (*k, v.as_str())));
        }
        // LabyMod's guard lets no library in that the launcher did not pin, the system's
        // Direct3D among them: the game (26.x, Vulkan on Windows) then shows its picture
        // through Vulkan alone. Its own switch keeps it from trying.
        if cfg!(windows) && labymod_guard.is_some() {
            command.env("RENDERPEARL_DISABLE_DXGI_PRESENT", "1");
        }
        // Java before 17 can't load a library from a path the system's code page lacks
        // (JDK-8195129), and LWJGL and JNA unpack theirs into the temporary folder: under
        // a user folder of such letters, the game takes this run's own one.
        if data_place::java_path_problem(&std::env::temp_dir()).is_some() {
            let temp = run_dir.join("tmp");
            if std::fs::create_dir_all(&temp).is_ok() {
                command.env("TEMP", &temp).env("TMP", &temp);
            }
        }
        // The mod sandbox: the game sees its own folders, Java and the shared
        // game files only: those its arguments name, the assets (`--assetsDir`) too.
        let named: Vec<String> = compiled
            .jvm_args
            .iter()
            .chain(&compiled.game_args)
            .cloned()
            .collect();
        let folders = crate::sandbox::Folders::for_game(
            &compiled.working_dir,
            &run_dir,
            &java,
            &named,
            &crate::sandbox::Roots::of(root),
        );
        let plan = crate::sandbox::Plan {
            record: sandbox,
            folders,
            held,
        };
        Ok(Prepared {
            start: Start::Command(command, input, plan),
            secrets: compiled.secrets().to_vec(),
            run_dir,
            java,
            armed,
            player,
            compat: compat.as_ref().map(|_| compat_driver),
            whole_tree: labymod_guard.is_some(),
        })
    }

    /// Runs the command before the launch and waits for it, at most
    /// [`super::advanced::PRE_LAUNCH_TIMEOUT`]; the run says it is running one.
    async fn pre_launch(
        &self,
        words: Vec<String>,
        facts: &super::advanced::Facts,
        run_id: &str,
    ) -> LauncherResult<()> {
        let state = self.host.app_state();
        state.update_run(run_id, |run| run.running_command = true);
        state.announce_runs();
        state
            .console()
            .info("Running the command before the launch");
        let (facts, out) = (facts.clone(), Arc::clone(&self.host));
        let ended = tokio::task::spawn_blocking(move || {
            super::advanced::run(
                &words,
                &facts,
                &[],
                Some(super::advanced::PRE_LAUNCH_TIMEOUT),
                move |line| out.app_state().console().info(format!("  {line}")),
            )
        })
        .await
        .unwrap_or_else(|_| super::advanced::Ended::NotStarted("Other".to_owned()));
        state.update_run(run_id, |run| run.running_command = false);
        state.announce_runs();
        super::advanced::pre_launch_result(state.console(), ended)
    }

    /// What compatibility mode gives this game, said in fixed words.
    async fn compat(
        &self,
        root: &DataRoot,
        arch: crate::storage::paths::TargetArch,
        driver: crate::compat::Driver,
        cancel: &CancelToken,
        probe: bool,
    ) -> Option<crate::compat::Prepared> {
        let console = self.host.app_state().console();
        let prepared = if cfg!(target_os = "windows") {
            crate::compat::prepare_windows(root, self.skins_mod.as_ref(), arch, driver, cancel)
                .await
        } else {
            let folders: Vec<&std::path::Path> = crate::compat::LINUX_VULKAN_FOLDERS
                .iter()
                .map(std::path::Path::new)
                .collect();
            let vulkan = crate::compat::linux_vulkan(&folders);
            Some(crate::compat::prepare_linux(root, driver, vulkan))
        };
        match &prepared {
            Some(p) => console.info(format!("Compatibility mode: {}", p.words)),
            None if !cancel.is_cancelled() => {
                console
                    .warn("Compatibility mode: Mesa could not be had; the game starts without it");
                if !probe {
                    crate::stats::compat(self.host.app_state(), crate::stats::CompatStep::Missing);
                }
            }
            None => {}
        }
        prepared
    }

    /// The installation's private runtime, after checking it is intact.
    async fn private_java(&self, root: &DataRoot, lock: &InstallLock) -> LauncherResult<PathBuf> {
        let package = lock::runtime_from_lock(lock)?;
        let verify_root = root.clone();
        let installed = match tokio::task::spawn_blocking(move || {
            runtime::verify_for_launch(&verify_root, &package)
        })
        .await
        .map_err(|_| LauncherError::internal("A Java check stopped unexpectedly."))??
        {
            Verification::Valid(installed) => *installed,
            damaged => {
                // The file tells an antivirus or a failing disk from an error of ours.
                let what = match damaged {
                    Verification::Invalid(path) => format!("{path} is missing or changed"),
                    _ => "its folder is missing".to_owned(),
                };
                let console = self.host.app_state().console();
                console.warn(format!("The game's Java is damaged: {what}"));
                return Err(repair_needed("runtime"));
            }
        };
        if installed.receipt.tree_receipt_sha256 != lock.runtime.tree_receipt_sha256 {
            return Err(repair_needed("runtime receipt"));
        }
        Ok(installed.java)
    }

    /// The user's own Java and its major: it must still start. Compatibility was
    /// accepted when it was chosen; a change since then is only reported.
    async fn custom_java(
        &self,
        path: PathBuf,
        lock: &InstallLock,
    ) -> LauncherResult<(PathBuf, u16)> {
        let (major, arch) = (lock.java_major, lock.arch);
        let game_folders = self.host.app_state().require_data_root()?.game_folders();
        let checked = tokio::task::spawn_blocking(move || {
            runtime::custom::check(&path, &game_folders, major, arch)
        })
        .await
        .map_err(|_| LauncherError::internal("A Java check stopped unexpectedly."))?
        .map_err(|e| {
            if matches!(
                e.code,
                ErrorCode::PermissionDenied | ErrorCode::UnsupportedPlatform
            ) {
                return e;
            }
            let mut error = LauncherError::new(
                ErrorCode::RuntimeUnavailable,
                "The Java chosen for this installation could not be started. Choose another \
                 one in the installation settings.",
            );
            error.safe_details = e.safe_details;
            error
        })?;
        let console = self.host.app_state().console();
        console.info(format!(
            "Your own Java {} ({}, {}) for a game built for Java {}",
            checked.java_version,
            checked.vendor.as_deref().unwrap_or("unknown vendor"),
            checked.arch,
            checked.required_major
        ));
        if !checked.issues.is_empty() {
            console.warn(format!(
                "This Java may not suit the game: {}",
                checked
                    .issues
                    .iter()
                    .map(|i| match i {
                        crate::storage::models::JavaIssue::Older => "older than required",
                        crate::storage::models::JavaIssue::Newer =>
                            "newer than the game was built for",
                        crate::storage::models::JavaIssue::Architecture =>
                            "another processor architecture",
                    })
                    .collect::<Vec<_>>()
                    .join(", ")
            ));
        }
        Ok((checked.path, checked.major))
    }

    /// The plan from the locked descriptor; must match the lock exactly.
    async fn locked_plan(
        &self,
        lock: &InstallLock,
    ) -> LauncherResult<crate::install::plan::GamePlan> {
        let plan = self.source.locked(lock).await?;
        let derived = lock::build_lock(
            &lock::FinalInstallPlan {
                instance_id: lock.instance_id,
                game: plan.clone(),
                runtime: lock::runtime_from_lock(lock)?,
            },
            lock.runtime.clone(),
        );
        if derived.artifacts != lock.artifacts || derived.classpath != lock.classpath {
            return Err(repair_needed("metadata"));
        }
        Ok(plan)
    }

    #[allow(clippy::too_many_arguments)]
    fn spawn(
        &self,
        root: &DataRoot,
        instance_id: InstanceId,
        run_id: &str,
        run_dir: PathBuf,
        (start, java, whole_tree): (Start, &std::path::Path, bool),
        secrets: &[String],
        permit: crate::state::activity::ActivityPermit,
        ad: Option<Arc<crate::stats::AdRun>>,
        (with_friends, probe, compat): (bool, bool, Option<crate::compat::Driver>),
        join: Option<super::server::Address>,
        player: &str,
        (advanced, facts, smooth): (&super::advanced::Checked, &super::advanced::Facts, bool),
    ) -> LauncherResult<()> {
        let state = self.host.app_state();
        // "Smoothest" on Vulkan on a phone: the game's words and frames, watched.
        let vulkan_watch = lock_or(&self.phone_vulkan)
            .as_ref()
            .filter(|(id, _)| id == run_id)
            .map(|(_, watch)| Arc::clone(watch));
        let (sink_watch, finish_watch) = (vulkan_watch.clone(), vulkan_watch);
        let (black_host, black_stops, black_run) = (
            Arc::clone(&self.host),
            Arc::clone(&self.stop_requested),
            run_id.to_owned(),
        );
        // The wrapper, GameMode, variables and priority, before the
        // console shows the command.
        let (mut closed, mut offline, mut stands_in) = (false, false, false);
        let (start, grouped) = match start {
            Start::Command(command, input, plan) => {
                let (command, grouped) =
                    super::advanced::apply(command, advanced, smooth, state.console())?;
                // Last, so a wrapper is closed in with the game.
                let (command, applied) = crate::sandbox::apply(command, plan.record, &plan.folders);
                if applied == crate::sandbox::Applied::Busy {
                    // Not started beside another installation's game in the sandbox.
                    state.console().info(applied.words());
                    return Err(LauncherError::new(
                        ErrorCode::GameAlreadyRunning,
                        "Another installation is already running in the sandbox. Close it first.",
                    ));
                }
                if plan.held && !crate::mods::held::walled(applied) {
                    // Never a held file outside the walls.
                    state.console().info(applied.words());
                    return Err(crate::mods::held::not_walled());
                }
                if applied == crate::sandbox::Applied::Refused {
                    // Never without the sandbox the player chose.
                    if let Some(why) = crate::sandbox::failure() {
                        state.console().warn(format!("Sandbox: {why}"));
                    }
                    state.console().info(applied.words());
                    return Err(LauncherError::new(
                        ErrorCode::RepairRequired,
                        "The sandbox couldn’t prepare this installation’s files, so the game can’t start.",
                    )
                    .with_detail("sandbox", "failed"));
                }
                if let Some(why) = crate::sandbox::failure().filter(|_| !applied.closed()) {
                    state.console().warn(format!(
                        "Sandbox: closing the game in failed ({why}); the game starts without"
                    ));
                } else if crate::sandbox::OFFERED {
                    state.console().info(applied.words());
                    if let Some(why) = crate::sandbox::failure() {
                        state.console().info(format!("Sandbox: {why}"));
                    }
                }
                if crate::sandbox::OFFERED {
                    crate::stats::sandbox(state, crate::stats::SandboxStep::of(applied));
                }
                closed = applied.closed();
                stands_in = applied.stands_in();
                offline = applied.offline();
                (Start::Command(command, input, plan), grouped)
            }
            phone => (phone, false),
        };
        let windows_flags = super::advanced::creation_flags(advanced, smooth);
        let post_exit = advanced
            .post_exit
            .clone()
            .filter(|_| !probe)
            .map(|words| (words, facts.clone()));
        // The worlds there now: those the game makes count in the play history.
        let worlds_before = crate::backup::worlds(&root.game_dir(instance_id));
        let logs_dir = root.run_logs(Uuid::parse_str(run_id).unwrap_or_default());
        logs::prune(
            &root.runs_dir(),
            Some(run_id),
            logs::MAX_RUNS,
            logs::MAX_TOTAL_BYTES,
        );
        let log = Arc::new(Mutex::new(RunLog::open(&logs_dir)));
        let tail = Arc::new(Mutex::new(OutputTail::default()));
        // A whole 26.4 address shows as its host and port: its code stays
        // out of the console, the run's log and a crash report.
        let hidden = join
            .as_ref()
            .map(|a| (a.full(), a.host_port()))
            .unwrap_or_default();
        let redactor = Redactor::new(secrets).swapping(&hidden.0, &hidden.1);
        // The command as the console shows it: secrets replaced, one argument per
        // line (the classpath alone can be several kilobytes).
        let console = state.console();
        console.info(format!("Java: {}", java.display()));
        // The main class and game arguments go to the entry class's standard
        // input; they are shown after the command's own.
        let args: Vec<String> = match &start {
            Start::Command(command, input, _) => {
                let mut parts: Vec<&[u8]> = input.split(|b| *b == 0).collect();
                parts.pop();
                command
                    .get_args()
                    .map(|a| a.to_string_lossy().into_owned())
                    .chain(
                        parts
                            .iter()
                            .map(|p| String::from_utf8_lossy(p).into_owned()),
                    )
                    .collect::<Vec<String>>()
            }
            Start::Phone(launch) => launch
                .jvm
                .iter()
                .cloned()
                .chain(["-cp".to_owned(), launch.classpath.join(":")])
                .chain(std::iter::once(launch.main.clone()))
                .chain(launch.args.iter().cloned())
                .collect::<Vec<String>>(),
        }
        .iter()
        .map(|a| redactor.redact(a))
        .collect();
        console.say(
            crate::console::Level::Info,
            format!("Arguments ({}):", args.len()),
            crate::console::Said::Arguments,
        );
        // An option and its value on one line: `--username Player`.
        let mut rest = args.iter().peekable();
        while let Some(arg) = rest.next() {
            match rest.peek() {
                Some(value) if arg.starts_with('-') && !value.starts_with('-') => {
                    console.info(format!("  {arg} {value}"));
                    rest.next();
                }
                _ => console.info(format!("  {arg}")),
            }
        }
        let (sink_log, sink_tail) = (Arc::clone(&log), Arc::clone(&tail));
        let console_host = Arc::clone(&self.host);
        let events = Arc::new(Mutex::new(crate::console::GameLines::default()));
        let (sink_events, finish_events) = (Arc::clone(&events), events);
        // A question on the console repeats forever on the game's empty input;
        // after a few the launcher ends the game and explains it.
        let asked = Arc::new(std::sync::atomic::AtomicBool::new(false));
        let (sink_asked, question_id) = (Arc::clone(&asked), run_id.to_owned());
        let (mut questions, mut ended) = (0u32, false);
        // Whether it came to its menu: a window that stopped responding before it was a
        // large pack still loading.
        let loaded = Arc::new(std::sync::atomic::AtomicBool::new(false));
        let (sink_loaded, mut menu) = (Arc::clone(&loaded), super::logs::Loaded::default());
        let server_run = run_id.to_owned();
        let (sink_ad, finish_ad) = (ad.clone(), ad);
        // How long a phone's game takes to its title screen (stage 10), once a run.
        let (sink_started, mut titled) = (Instant::now(), !cfg!(target_os = "android"));
        // Shaders the phone's own driver refuses: zink draws with ours.
        let mut shaders = match &start {
            Start::Phone(launch) if launch.renderer != super::phone::Renderer::Zink => state
                .instance(instance_id)
                .map(|i| (crate::phone_shaders::Watch::default(), i.version_id)),
            _ => None,
        };
        let (graphics_instance, mut graphics_seen) = (instance_id, false);
        let graphics_run = run_id.to_owned();
        // The game's window in compatibility mode, once a run.
        let mut compat_opened = compat.filter(|_| !probe);
        // The same for a catalog's modpack.
        let mut pack_opened = (!probe)
            .then(|| crate::mods::content::catalog_pack(root, instance_id))
            .flatten()
            .map(|pack| pack.version_id);
        let invite_game = root.game_dir(instance_id);
        let bare_output = state
            .instance(instance_id)
            .is_some_and(|i| super::server::prints_bare(&i.version_id));
        // The player's own advancements, for the Discord status; a probe
        // run is never shown.
        let mut advancements = (!probe).then(|| {
            let game_dir = root.game_dir(instance_id);
            let inputs = crate::advancements::inputs_for(root, instance_id, &game_dir, "en");
            crate::advancements::chat::Watch::new(player, inputs, &game_dir)
        });
        let advancement_run = run_id.to_owned();
        // When the game last wrote, for a stop with a save.
        let clock = Arc::new(super::stop::StopClock::new(
            Instant::now(),
            state
                .instance(instance_id)
                .is_none_or(|i| super::stop::saves_on_signal(&i.version_id)),
        ));
        let sink_clock = Arc::clone(&clock);
        // How far the world's own work fell behind, for "Smooth play".
        let behind = Arc::new(std::sync::atomic::AtomicU64::new(0));
        let (sink_behind, finish_behind) = (Arc::clone(&behind), behind);
        // Whether Java still did not trust a site, once a run; a phone and a
        // probe run are not counted.
        let mut untrusted_seen = probe || cfg!(target_os = "android");
        let untrusted_run = run_id.to_owned();
        let mut window_notified = false;
        let window_run = run_id.to_owned();
        let mut mac_window = cfg!(target_os = "macos").then(super::logs::MacWindow::default);
        // How the start goes until the window opens, compared with the
        // installation's last start; a crash search's run is not the player's start.
        let mut startup = (!probe).then(|| {
            let since_play = state
                .current_run()
                .filter(|run| run.run_id == run_id)
                .and_then(|run| {
                    Utc::now()
                        .signed_duration_since(run.started_at)
                        .to_std()
                        .ok()
                })
                .unwrap_or_default();
            super::startup::Watch::new(
                since_play,
                super::startup::before(root, instance_id),
                state.enabled_mod_count(instance_id),
            )
        });
        if let Some(watch) = &startup {
            let now = watch.now().clone();
            state.update_run(run_id, |run| run.startup = Some(now));
        }
        let (startup_root, startup_instance) = (root.clone(), instance_id);
        let sink = Box::new(move |line: OutputLine| {
            if !untrusted_seen && super::trust::is_pkix(&line.text) {
                untrusted_seen = true;
                let state = console_host.app_state();
                crate::stats::trust(state, crate::stats::TrustStep::Pkix);
                // The installation's page names the antivirus after the game.
                state.update_run(&untrusted_run, |run| run.untrusted = true);
            }
            if line.stream == Stream::Stdout
                && let Some(ms) = crate::worlds::output::behind_ms(&line.text)
            {
                sink_behind.fetch_add(
                    ms.min(crate::frames::MAX_BEHIND_LINE_MS),
                    std::sync::atomic::Ordering::Relaxed,
                );
            }
            if menu.line(&line.text) {
                sink_loaded.store(true, std::sync::atomic::Ordering::Relaxed);
            }
            if !window_notified && super::logs::opens_game_window(&line.text) {
                window_notified = true;
                if let Some(watch) = startup.take() {
                    super::startup::keep(
                        &startup_root,
                        startup_instance,
                        watch.opened(Instant::now()),
                    );
                }
                console_host
                    .app_state()
                    .update_run(&window_run, |run| run.window_opened = true);
                console_host.game_window_opened(&window_run);
            }
            if let Some(window) = &mut mac_window
                && window.opened_by(&line.text)
            {
                mac_window = None;
                console_host
                    .app_state()
                    .update_run(&window_run, |run| run.mac_window_ahead = false);
            }
            sink_clock.line(
                &line.text,
                Instant::now(),
                super::logs::shows_game_window(&line.text),
            );
            if let Some(driver) = compat_opened
                && super::logs::shows_game_window(&line.text)
            {
                compat_opened = None;
                crate::stats::compat(
                    console_host.app_state(),
                    crate::stats::CompatStep::opened(driver),
                );
            }
            if pack_opened.is_some()
                && super::logs::shows_game_window(&line.text)
                && let Some(pack) = pack_opened.take()
            {
                crate::stats::pack_game(
                    console_host.app_state(),
                    &pack,
                    crate::stats::PackGame::Menu,
                );
            }
            if !titled && super::logs::shows_game_window(&line.text) {
                titled = true;
                crate::stats::event(
                    console_host.app_state(),
                    crate::stats::Area::PhoneTitle,
                    crate::stats::phone_title_range(sink_started.elapsed().as_secs()),
                );
            }
            if let Some((watch, game)) = shaders.as_mut()
                && let Some(shader) = watch.line(&line.text)
                && let Some(phone) = super::phone::device()
                && let Some(word) =
                    crate::phone_shaders::key(phone.gpu, &phone.driver, game, &shader)
            {
                crate::stats::event(
                    console_host.app_state(),
                    crate::stats::Area::PhoneShader,
                    &word,
                );
            }
            // No frame 20 s after the game said Vulkan: a black screen. The game
            // is stopped and starts again on OpenGL where the launcher chose Vulkan
            // itself; a player's own choice only learns how it went.
            if let Some(watch) = sink_watch.as_ref()
                && watch.line(&line.text, crate::graphics::seen(&line.text))
            {
                let (watch, host, stops, id) = (
                    Arc::clone(watch),
                    Arc::clone(&black_host),
                    Arc::clone(&black_stops),
                    black_run.clone(),
                );
                let _ = std::thread::Builder::new()
                    .name("vulkan-black".to_owned())
                    .spawn(move || {
                        std::thread::sleep(std::time::Duration::from_secs(
                            crate::phone_vulkan::BLACK_SECONDS,
                        ));
                        let running = host
                            .app_state()
                            .current_run()
                            .is_some_and(|run| run.run_id == id);
                        if running && watch.stayed_black() && watch.auto {
                            host.app_state()
                                .console()
                                .warn("Graphics: no frame on Vulkan in 20 s, the game is stopped");
                            lock_or(&stops).insert(id.clone());
                            host.kill(&id);
                        }
                    });
            }
            // The backend the game runs on, once a run: only the word.
            if !graphics_seen && let Some(backend) = crate::graphics::seen(&line.text) {
                graphics_seen = true;
                let _ = console_host
                    .app_state()
                    .update_instance(graphics_instance, |i| i.graphics.last = Some(backend));
                console_host
                    .app_state()
                    .update_run(&graphics_run, |run| run.drew = Some(backend));
            }
            // The server the game joins, for inviting friends, with the
            // code it was joined with where the launcher is sure of it.
            if line.stream == Stream::Stdout
                && let Some(seen) = super::server::connecting_to(&line.text, bare_output)
            {
                let listed = crate::game_settings::servers::read(&invite_game)
                    .ok()
                    .flatten()
                    .unwrap_or_default();
                let server = super::server::invite_address(
                    &seen,
                    join.as_ref(),
                    listed.iter().map(|s| s.ip.as_str()),
                );
                console_host.app_state().update_run(&server_run, |run| {
                    run.server = Some(server);
                });
                console_host.server_joined(&server_run);
            }
            if line.stream == Stream::Stdout
                && line.text.contains("[CHAT] ")
                && console_host.app_state().settings().discord_advancement
                && let Some(title) = advancements.as_mut().and_then(|w| w.line(&line.text))
            {
                console_host.advancement_made(&advancement_run, &title);
            }
            // Whether a game started from an ad got onto its server:
            // fixed words only, nothing of the line is kept.
            if let Some(ad) = &sink_ad {
                ad.line(console_host.app_state(), &line.text);
            }
            if super::crash::is_console_question(&line.text) {
                questions += 1;
                if questions >= super::crash::CONSOLE_QUESTION_LIMIT && !ended {
                    sink_asked.store(true, std::sync::atomic::Ordering::SeqCst);
                    // Before its handle is stored the game cannot be ended yet;
                    // the next question tries again.
                    ended = console_host.kill(&question_id);
                }
                if questions > super::crash::CONSOLE_QUESTION_LIMIT {
                    return;
                }
            }
            let text = redactor.redact(&line.text);
            if let Some(now) = startup
                .as_mut()
                .and_then(|watch| watch.line(&text, Instant::now()))
            {
                console_host
                    .app_state()
                    .update_run(&window_run, |run| run.startup = Some(now));
            }
            let console = console_host.app_state().console();
            if line.stream == Stream::Stderr {
                console.game(true, &text);
                lock_or(&sink_log).write_line(&text);
                lock_or(&sink_tail).push(OutputLine {
                    stream: line.stream,
                    text,
                });
            } else if let Some((level, folded)) = lock_or(&sink_events).feed(&text) {
                console.game_event(level, &folded);
                for sub in folded.split('\n') {
                    lock_or(&sink_log).write_line(sub);
                    lock_or(&sink_tail).push(OutputLine {
                        stream: line.stream,
                        text: sub.to_owned(),
                    });
                }
            }
        });
        let exited_host = Arc::clone(&self.host);
        let exited_id = run_id.to_owned();
        let finish_host = Arc::clone(&self.host);
        let finish_id = run_id.to_owned();
        let finish_root = root.clone();
        let stop_requested = Arc::clone(&self.stop_requested);
        let finish_clocks = Arc::clone(&self.clocks);
        let crash_redactor = Redactor::new(secrets).swapping(&hidden.0, &hidden.1);
        let crash_logs = logs_dir.clone();
        // A phone's game leaves why Android ended it in its run (stage 10).
        let phone_run = cfg!(target_os = "android").then(|| run_dir.clone());
        let game_dir = root.game_dir(instance_id);
        let spawned_at = std::time::SystemTime::now();
        // Reports already in the game folder are earlier runs'.
        let files_before = super::crash::files::Before::of(&game_dir);
        // The links and folders the game in the sandbox asks for, while it runs.
        let game_running = Arc::new(std::sync::atomic::AtomicBool::new(true));
        if closed && cfg!(unix) {
            let (running, host) = (Arc::clone(&game_running), Arc::clone(&self.host));
            let (links_run, links_game) = (run_dir.clone(), root.game_dir(instance_id));
            let _ = std::thread::Builder::new()
                .name("game-links".into())
                .spawn(move || watch_links(&running, &*host, &links_run, &links_game, offline));
        }
        // Record the "played" newcomer step after 10 minutes of active play so an abrupt
        // exit (e.g. Android swiping the app away or LMK) still counts the session.
        let played_stop = if !probe && let Ok(rt) = tokio::runtime::Handle::try_current() {
            let (tx, rx) = tokio::sync::oneshot::channel::<()>();
            let running = Arc::clone(&game_running);
            let host = Arc::clone(&self.host);
            rt.spawn(async move {
                tokio::select! {
                    _ = rx => {}
                    _ = tokio::time::sleep(std::time::Duration::from_secs(
                        u64::from(crate::stats::usage::PLAYED_MINUTES) * 60,
                    )) => {
                        if running.load(std::sync::atomic::Ordering::Relaxed) {
                            crate::stats::played(host.app_state());
                        }
                    }
                }
            });
            Some(tx)
        } else {
            None
        };
        let exited_running = Arc::clone(&game_running);
        let on_process_exit = move || {
            exited_running.store(false, std::sync::atomic::Ordering::Relaxed);
            if let Some(tx) = played_stop {
                let _ = tx.send(());
            }
            exited_host.process_exited(&exited_id);
        };
        let on_exit = move |outcome: child::ChildOutcome| {
            lock_or(&finish_clocks).remove(&finish_id);
            // RTX Remix's crash dumps can hold the game's sign-in.
            crate::rtx::after_game(&game_dir);
            let state = finish_host.app_state();
            if let Some(ad) = &finish_ad {
                ad.ended(state);
            }
            if let Some((level, folded)) = lock_or(&finish_events).flush() {
                state.console().game_event(level, &folded);
                for sub in folded.split('\n') {
                    lock_or(&log).write_line(sub);
                    lock_or(&tail).push(OutputLine {
                        stream: Stream::Stdout,
                        text: sub.to_owned(),
                    });
                }
            }
            let lines: Vec<String> = lock_or(&tail).lines().map(|l| l.text.clone()).collect();
            let dropped = lock_or(&tail).dropped();
            let start = lines.len().saturating_sub(SUMMARY_TAIL_LINES);
            let degraded = lock_or(&log).degraded();
            // On a phone, a game swiped away or ended behind other apps is stopped too.
            let stopped = lock_or(&stop_requested).remove(&finish_id)
                || phone_run
                    .as_deref()
                    .and_then(super::phone::PhoneExit::read)
                    .is_some_and(|exit| exit.put_away());
            let exit = outcome.status.as_ref().ok().map(super::crash::ExitInfo::of);
            // The player's own Stop needs no explanation.
            let asked = asked.load(std::sync::atomic::Ordering::SeqCst);
            let loading = !loaded.load(std::sync::atomic::Ordering::Relaxed);
            // Which touch scheme and ready layout the phone's player played with
            // (stage 5): two known words the game screen left in its run.
            if let Some(run) = phone_run.as_deref() {
                for word in super::phone::touch_used(run) {
                    crate::stats::event(state, crate::stats::Area::Touch, word);
                }
                // And the screen's rate it had: known words only.
                for word in crate::phone_pace::words(run) {
                    crate::stats::event(state, crate::stats::Area::PhonePace, word);
                }
            }
            // A game stopped after it wrote a crash report crashed first: a server
            // that crashed under a client that stayed open.
            let crashed_first = stopped
                && super::crash::files::collect(
                    &game_dir,
                    spawned_at,
                    &files_before,
                    &lines,
                    &crash_redactor,
                )
                .crash_report
                .is_some();
            let diagnosis = exit.filter(|_| !stopped || crashed_first).and_then(|exit| {
                explain(
                    state,
                    instance_id,
                    (exit, asked, loading),
                    &lines,
                    (&game_dir, &crash_logs),
                    (spawned_at, &files_before),
                    &crash_redactor,
                    phone_run.as_deref(),
                    probe,
                )
            });
            // A game before 1.6 exits with code 1 when its window is closed.
            let window_closed = exit.is_some_and(|e| super::crash::closed_by_its_window(e, &lines));
            let (run_state, exit_code, error) = match &outcome.status {
                Ok(status) if stopped && diagnosis.is_none() => {
                    (RunState::Stopped, status.code(), None)
                }
                // A clean exit after a crash report: Forge's mod error screen.
                Ok(status) if (status.success() || window_closed) && diagnosis.is_none() => {
                    (RunState::Exited, status.code(), None)
                }
                Ok(status) => (
                    RunState::Failed,
                    status.code(),
                    Some(LauncherError::new(
                        ErrorCode::GameExitedWithError,
                        "The game exited with an error. The output below may explain why.",
                    )),
                ),
                Err(kind) => (
                    RunState::Failed,
                    None,
                    Some(
                        LauncherError::new(
                            ErrorCode::GameExitedWithError,
                            "Couldn’t wait for the game to finish.",
                        )
                        .with_detail("ioKind", kind.clone()),
                    ),
                ),
            };
            // "Smoothest" on Vulkan: a black screen, the game's own OpenGL or a
            // crash of the graphics soon after the start keeps this driver on OpenGL; after
            // a black screen or a crash the game starts once more by itself, with no crash
            // to explain.
            let vulkan_fallback = finish_watch.as_ref().filter(|w| w.auto).and_then(|watch| {
                let crashed = run_state == RunState::Failed
                    && outcome.duration < crate::phone_vulkan::EARLY
                    && crate::phone_vulkan::graphics_crash(diagnosis.as_ref().map(|d| d.kind));
                watch.outcome(crashed)
            });
            let (run_state, error, diagnosis, graphics_retry) = match vulkan_fallback {
                Some(why) => {
                    crate::phone_vulkan::failed(&finish_root.phone_vulkan(), why);
                    state.console().warn(format!(
                        "Graphics: Vulkan failed ({}), OpenGL on this driver from now on",
                        why.word()
                    ));
                    if why.retries() && !probe {
                        (RunState::Stopped, None, None, true)
                    } else {
                        (run_state, error, diagnosis, false)
                    }
                }
                None => (run_state, error, diagnosis, false),
            };
            // A Mac's game on LWJGL 2 that crashed in native code before its window
            // opened: macOS's window code under Rosetta, now and then. It starts once
            // more by itself; a second such crash says so plainly.
            let this_run = state.current_run().filter(|run| run.run_id == finish_id);
            let mut diagnosis = diagnosis;
            let mac_window = this_run.as_ref().is_some_and(|run| {
                mac_window_crash(run, run_state, diagnosis.as_ref().map(|d| d.kind))
            });
            if mac_window && let Some(d) = diagnosis.as_mut() {
                d.details
                    .insert("area".to_owned(), "macos_window".to_owned());
            }
            let window_retry =
                mac_window && !probe && this_run.as_ref().is_some_and(|run| !run.window_restarted);
            let (run_state, error, diagnosis) = if window_retry {
                state.console().warn(
                    "The game crashed before its window opened on macOS: starting it once more",
                );
                (RunState::Stopped, None, None)
            } else {
                (run_state, error, diagnosis)
            };
            // Anonymous statistics, unless the player turned them off
            //
            // A probe's crash is the crash searched for, already counted; a crash the
            // launcher answers by starting the game once more by itself is not the player's.
            if let Some(d) = diagnosis.as_ref().filter(|_| !probe) {
                // A crash inside the card's driver, by that driver's version.
                if d.kind == super::crash::CrashKind::GraphicsDriver
                    && let Some(vendor) = d.details.get("vendor")
                {
                    for word in crate::pc_driver::here(Some(vendor)) {
                        crate::stats::event(state, crate::stats::Area::PcDriver, &word);
                    }
                }
                if cfg!(target_os = "android") {
                    let gpu = super::phone::gpu_word();
                    crate::stats::event(
                        state,
                        crate::stats::Area::PhoneCrash,
                        super::phone::run_word(),
                    );
                    if let Some(word) = super::crash::phone_mod_crash_word(d, gpu) {
                        crate::stats::event(state, crate::stats::Area::PhoneModCrash, &word);
                    }
                }
                let instance = state.instance(instance_id);
                let loader = instance.as_ref().and_then(|i| i.loader.clone());
                // The cause by the game's version, so a version's crash alert names it.
                if let Some(word) = instance.as_ref().and_then(|i| {
                    crate::stats::crash_game_word(
                        &i.version_id,
                        loader
                            .as_ref()
                            .map(|l| crate::console::name(&l.kind))
                            .as_deref(),
                        &crate::console::name(&d.kind),
                    )
                }) {
                    crate::stats::event(state, crate::stats::Area::CrashGame, &word);
                }
                if let Some(pack) = crate::mods::content::catalog_pack(&finish_root, instance_id) {
                    let kind = crate::console::name(&d.kind);
                    crate::stats::pack_game(
                        state,
                        &pack.version_id,
                        crate::stats::PackGame::Crash(&kind),
                    );
                }
                crate::reports::count(
                    state,
                    crate::reports::Event {
                        source: "game".to_owned(),
                        kind: crate::console::name(&d.kind),
                        signature: d.signature.clone(),
                        launcher_version: state.app_version().to_owned(),
                        os: std::env::consts::OS.to_owned(),
                        game_version: instance.map(|i| i.version_id).unwrap_or_default(),
                        loader: loader
                            .as_ref()
                            .map(|l| crate::console::name(&l.kind))
                            .unwrap_or_default(),
                        loader_version: loader.map(|l| l.version).unwrap_or_default(),
                        analyzer_version: super::crash::ANALYZER_VERSION,
                        exit_code: exit.and_then(|e| e.code).map(i64::from),
                    },
                );
            }
            // How the run ended and how long it lasted, for the anonymous
            // statistics.
            if let Some(instance) = state.instance(instance_id).filter(|_| !probe) {
                let ending = match (&outcome.status, run_state) {
                    (_, RunState::Stopped) => crate::stats::Ending::Stopped,
                    (_, RunState::Exited) => crate::stats::Ending::Exit,
                    (Ok(_), _) => crate::stats::Ending::Crash,
                    (Err(_), _) => crate::stats::Ending::Failed,
                };
                let loader = instance
                    .loader
                    .as_ref()
                    .map(|l| crate::console::name(&l.kind));
                crate::stats::note(
                    state,
                    &crate::stats::Note::Ended {
                        version: &instance.version_id,
                        loader: loader.as_deref(),
                        ending,
                        minutes: u32::try_from(outcome.duration.as_secs() / 60).unwrap_or(u32::MAX),
                    },
                );
            }
            // What the player changed in the game goes to the other installations
            //
            if let Some(instance) = state.instance(instance_id)
                && shares_settings(&finish_root, &instance)
                && !probe
            {
                let groups = state.settings().game_settings.groups();
                if !groups.is_empty() {
                    let chosen = crate::game_settings::after_exit(
                        &finish_root,
                        instance_id,
                        &groups,
                        crate::game_settings::keeps_modifiers(
                            instance.loader.as_ref().map(|l| l.kind),
                        ),
                    );
                    let launcher = super::game_language::launcher_code(&state.settings());
                    super::game_language::player_chose(state, chosen, launcher.as_deref());
                }
            }
            if let Some(instance) = state.instance(instance_id)
                && shares_settings(&finish_root, &instance)
                && !probe
            {
                let choice = state.settings().game_settings;
                if choice.on && choice.servers {
                    crate::game_settings::servers::after_exit(
                        &finish_root,
                        instance_id,
                        super::server::takes_params(&instance.version_id),
                    );
                }
                if choice.on
                    && choice.gamepad
                    && let Some(record) = &instance.gamepad
                {
                    crate::game_settings::gamepad::after_exit(
                        &finish_root,
                        instance_id,
                        &record.part,
                    );
                }
            }
            // The percent this game ran at, for its frames: the one below is for the next.
            let ran_percent = state.instance(instance_id).map(|i| {
                crate::phone_resolution::for_launch(i.phone_resolution, state.physical_mib())
            });
            // A percent the player set in the game's "Controls" window (stage 6).
            if let Some(chosen) = phone_run
                .as_deref()
                .and_then(crate::phone_resolution::chosen_in_game)
            {
                state.keep_phone_resolution_from_game(instance_id, chosen);
            }
            // How the game ran, before its folder goes.
            let smooth = state
                .instance(instance_id)
                .is_some_and(|i| i.smooth.is_some());
            let slower_watch =
                finish_watch.as_ref().is_some_and(|w| w.auto) && vulkan_fallback.is_none();
            let mut slower = false;
            if let Some(mut sample) = crate::frames::read(&run_dir, smooth) {
                sample.behind = crate::frames::behind_per_minute(
                    finish_behind.load(std::sync::atomic::Ordering::Relaxed),
                    sample.seconds,
                );
                // On a phone, the percent of the screen it was drawn at.
                let physical_mib = state.physical_mib();
                // And how it ran there, for the anonymous counts: words of fixed
                // lists only, the heat and memory as the game screen left them.
                if cfg!(target_os = "android")
                    && !probe
                    && let Some(instance) = state.instance(instance_id)
                    && let Some(strain) = crate::phone_fps::read_strain(&run_dir)
                {
                    let game = crate::phone_fps::Game {
                        chip: super::phone::gpu_word(),
                        percent: ran_percent.unwrap_or_else(|| {
                            crate::phone_resolution::for_launch(
                                instance.phone_resolution,
                                physical_mib,
                            )
                        }),
                        version: &instance.version_id,
                        // The backend the game said it ran on.
                        vulkan: instance.graphics.last == Some(crate::graphics::Backend::Vulkan),
                        sample: &sample,
                        strain,
                        mods: instance.loader.is_some() && has_mods(&game_dir),
                    };
                    if let Some(word) = crate::phone_fps::key(&game) {
                        crate::stats::event(state, crate::stats::Area::PhoneFps, &word);
                    }
                }
                // And how it ran on a computer: the same kind of fixed words.
                if !crate::smooth::PHONE
                    && !probe
                    && let Some(instance) = state.instance(instance_id)
                {
                    let threads = std::thread::available_parallelism().map_or(0, usize::from);
                    let game = crate::pc_fps::Game {
                        tier: crate::smooth::device_tier(physical_mib, threads),
                        card: crate::pc_fps::card_here(instance.compat.on),
                        version: &instance.version_id,
                        vulkan: instance.graphics.last == Some(crate::graphics::Backend::Vulkan),
                        sample: &sample,
                        mods: instance.loader.is_some() && has_mods(&game_dir),
                        smooth,
                    };
                    if let Some(word) = crate::pc_fps::key(&game) {
                        crate::stats::event(state, crate::stats::Area::PcFps, &word);
                    }
                }
                let _ = state.update_instance(instance_id, |i| {
                    i.frames = Some(sample);
                    // A game toward the check of the last step.
                    if let Some(record) = i.smooth.as_mut() {
                        crate::smooth::counted(record, &sample);
                    }
                    i.frames_resolution = crate::smooth::PHONE.then(|| {
                        ran_percent.unwrap_or_else(|| {
                            crate::phone_resolution::for_launch(i.phone_resolution, physical_mib)
                        })
                    });
                    // Under the backend this game ran on, to compare the two.
                    if (i.graphics.offered || i.graphics.phone)
                        && let Some(backend) = i.graphics.last
                    {
                        i.graphics.counted(backend, sample);
                    }
                    // "Smoothest" on Vulkan 15 % slower than this game on OpenGL.
                    if slower_watch
                        && i.graphics.last == Some(crate::graphics::Backend::Vulkan)
                        && i.graphics
                            .opengl
                            .is_some_and(|gl| crate::phone_vulkan::slower(&sample, &gl))
                    {
                        slower = true;
                    }
                });
            }
            // How a phone's 26.2+ game went, for the anonymous counts.
            if let Some(watch) = finish_watch.as_ref()
                && let (Some(check), Some(backend)) = (&watch.check, watch.backend)
            {
                // A Vulkan the player chose is not switched back, but a game that refused
                // it or showed black still says so.
                let seen = (!watch.auto).then(|| watch.outcome(false)).flatten();
                let outcome = vulkan_fallback
                    .or(seen)
                    .or(slower.then_some(crate::phone_vulkan::Fallback::Slower));
                if let Some(word) = crate::phone_vulkan::count::key(
                    check,
                    backend,
                    outcome,
                    run_state == RunState::Failed,
                ) {
                    crate::stats::event(state, crate::stats::Area::PhoneVulkan, &word);
                }
            }
            if slower {
                crate::phone_vulkan::failed(
                    &finish_root.phone_vulkan(),
                    crate::phone_vulkan::Fallback::Slower,
                );
                state
                    .console()
                    .info("Graphics: Vulkan was slower than OpenGL here, OpenGL from now on");
            }
            // The mod's word: the menu, or a world played; the run says which counts.
            let menu = probe && crate::bisect::read_probe(&run_dir, crate::bisect::MENU);
            let played = probe && crate::bisect::read_probe(&run_dir, crate::bisect::world::WORD);
            // What the guard stopped (variant C), kept for the player to see.
            let guarded = crate::guard::read(&run_dir, Utc::now());
            if let Some(guarded) = &guarded {
                let _ = state.update_instance(instance_id, |i| i.guarded = Some(guarded.clone()));
            }
            // A good game: what it started with is the last good record. Not one
            // the guard kept going by stopping something.
            if run_state == RunState::Exited && exit_code == Some(0) && !probe && guarded.is_none()
            {
                super::fingerprint::after_good_game(&finish_root, instance_id, &crash_logs);
            }
            let _ = std::fs::remove_dir_all(&run_dir);
            let finished_at = Utc::now();
            // The feed's "Your week": kept on this computer only.
            let seconds = u32::try_from(outcome.duration.as_secs()).unwrap_or(u32::MAX);
            let new_worlds = crate::backup::worlds(&game_dir)
                .iter()
                .filter(|world| !worlds_before.contains(world))
                .count();
            // Advancements the game took, remembered by the achievements.
            let advancements = (!probe).then(|| {
                crate::achievements::after_game(
                    state,
                    &finish_root,
                    instance_id,
                    finished_at.timestamp() - i64::from(seconds),
                )
            });
            // A game that failed while loading was not played: no achievement, no time in
            // game, however long it loaded.
            let unplayed = !crate::play_history::came_to_play(
                run_state == RunState::Exited,
                with_friends
                    || state
                        .current_run()
                        .is_some_and(|run| run.run_id == finish_id && run.server.is_some()),
                &game_dir,
                (finished_at - outcome.duration).into(),
            );
            // Under the parental control a crash search's run counts too.
            if !probe || crate::parental::shared().has_pin() {
                // Both of the last day of a game open for longer.
                let seconds = seconds.min(crate::play_history::MAX_RUN_SECONDS);
                let game = crate::play_history::Entry {
                    instance_id,
                    started_at: finished_at.timestamp() - i64::from(seconds),
                    seconds,
                    new_worlds: u16::try_from(new_worlds).unwrap_or(u16::MAX),
                    with_friends,
                    advancements: advancements.unwrap_or(0),
                    unplayed,
                    clock_ahead: crate::parental::shared().clock_ahead(),
                };
                crate::parental::shared().played(&game);
                crate::play_history::add(&finish_root, game, finished_at.timestamp());
                // The day's minutes go to the account's other devices.
                crate::account_sync::service::wake();
            }
            let _ = state.update_instance(instance_id, |i| {
                if probe {
                    return;
                }
                // Time in game, counted as the play history counts it.
                if !unplayed && seconds >= crate::play_history::MIN_RUN_SECONDS {
                    i.played_seconds = i.played_seconds.saturating_add(u64::from(
                        seconds.min(crate::play_history::MAX_RUN_SECONDS),
                    ));
                }
                i.last_result = Some(LastResult {
                    kind: OperationKind::Launch,
                    outcome: match run_state {
                        RunState::Exited => Outcome::Succeeded,
                        RunState::Stopped => Outcome::Cancelled,
                        _ => Outcome::Failed,
                    },
                    finished_at,
                    error_code: error.as_ref().map(|e| e.code),
                    exit_code,
                    advancements: advancements.filter(|n| *n > 0),
                });
            });
            // Cleanup happens before the result is published, so whoever sees
            // the finished run also sees no handle or active-run record.
            finish_host.clear_handle(&finish_id);
            super::orphan::clear(&finish_root, &finish_id);
            state.finish_run(&finish_id, |run| {
                run.state = run_state;
                run.ended_at = Some(finished_at);
                run.exit_code = exit_code;
                run.signal = exit.and_then(|e| e.signal);
                run.diagnosis = diagnosis;
                run.graphics_retry = graphics_retry;
                run.window_retry = window_retry;
                run.thread_snapshot = stopped
                    && (super::hang::has_snapshot(&lines)
                        || crash_logs.join(super::hang::THREADS_FILE).is_file());
                run.duration_ms = u64::try_from(outcome.duration.as_millis()).ok();
                run.drain_timed_out = outcome.drain_timed_out;
                run.output_tail = lines[start..].to_vec();
                run.output_lines_dropped = dropped + start as u64;
                run.logging_degraded = degraded;
                run.error = error;
                if let Some(p) = run.probe.as_mut() {
                    p.menu = if p.world { played } else { menu };
                }
            });
            // Released only after exit, bounded drain and cleanup.
            drop(permit);
            state.announce_runs();
            finish_host.run_finished(&finish_id);
            // The player's command after the exit, after any exit: the
            // launcher does not wait for it, its output goes to the console.
            if let Some((words, facts)) = post_exit {
                let code = exit_code.map(|c| c.to_string()).unwrap_or_default();
                let out = Arc::clone(&finish_host);
                super::advanced::after_exit(words, &facts, code, move |line| {
                    out.app_state().console().info(line);
                });
            }
        };
        let tree = if whole_tree {
            child::Tree::EndsWithChild
        } else if grouped {
            child::Tree::Group
        } else {
            child::Tree::Alone
        };
        let supervised = match start {
            Start::Command(command, input, _) => {
                let (supervised, mut stdin) = child::spawn_with_stdin_in(
                    command,
                    tree,
                    windows_flags,
                    sink,
                    on_process_exit,
                    on_exit,
                )
                .map_err(|error| {
                    crate::error::java_blocked(&error).unwrap_or_else(|| {
                        LauncherError::new(ErrorCode::GameSpawnFailed, "Couldn’t start Java.")
                            .with_detail("ioKind", format!("{:?}", error.kind()))
                    })
                })?;
                // The entry class reads the main class and game arguments to the
                // end, then starts the game; a game that ends first only breaks the
                // pipe.
                let _ = std::thread::Builder::new()
                    .name("game-input".to_owned())
                    .spawn(move || {
                        use std::io::Write;
                        let _ = stdin.write_all(&input);
                    });
                supervised
            }
            #[cfg(target_os = "android")]
            Start::Phone(launch) => super::android::start(&launch, sink, on_process_exit, on_exit)?,
            #[cfg(not(target_os = "android"))]
            Start::Phone(_) => {
                drop((sink, on_process_exit, on_exit));
                return Err(LauncherError::new(
                    ErrorCode::GameSpawnFailed,
                    "The app's built-in Java is only available on a phone.",
                ));
            }
        };
        // Lets a restarted launcher recognize this game if the supervisor dies.
        // Under a wrapper, or the walls' stand-in on Linux, that is the Java
        // below it, found once it has started.
        if grouped || stands_in {
            let (record_root, record_run, wrapper, record_java) = (
                root.clone(),
                run_id.to_owned(),
                supervised.pid(),
                java.to_path_buf(),
            );
            // A stop with a save goes to that Java, checked again as it is asked: the
            // wrapper may not pass the request on.
            let found: Arc<Mutex<Option<u32>>> = Arc::default();
            let (close_found, close_java) = (Arc::clone(&found), java.to_path_buf());
            supervised.close_through(Arc::new(move |wrapper| {
                let pid = (*lock_or(&close_found))?;
                super::advanced::still_below(pid, wrapper, &close_java).then_some(pid)
            }));
            let _ = std::thread::Builder::new()
                .name("wrapped-java".to_owned())
                .spawn(move || {
                    let below = super::advanced::java_below(
                        wrapper,
                        &record_java,
                        std::time::Duration::from_secs(10),
                    );
                    *lock_or(&found) = below.filter(|pid| *pid != wrapper);
                    let pid = below.unwrap_or(wrapper);
                    super::orphan::record(
                        &record_root,
                        &record_run,
                        instance_id,
                        pid,
                        &record_java,
                    );
                });
        } else if cfg!(windows) && closed {
            // Closed in on Windows, the process started is the launcher's own
            // starter, which holds the game's Java in its job: the record names it, so
            // a launcher restarted or its uninstaller finds the game still running.
            let starter = std::env::current_exe().unwrap_or_else(|_| java.to_path_buf());
            super::orphan::record(root, run_id, instance_id, supervised.pid(), &starter);
        } else {
            super::orphan::record(root, run_id, instance_id, supervised.pid(), java);
            // A Java of the player's own may be a script that starts the real one in its
            // place (jenv, asdf): the record takes the program the system names.
            let (record_root, record_run) = (root.clone(), run_id.to_owned());
            let _ = std::thread::Builder::new()
                .name("java-program".to_owned())
                .spawn(move || {
                    for seconds in [1, 4, 10] {
                        std::thread::sleep(std::time::Duration::from_secs(seconds));
                        super::orphan::name_program(&record_root, &record_run);
                    }
                });
        }
        self.host.store_handle(run_id, supervised);
        {
            // One game runs at a time: an entry left by a game that ended at once goes.
            let mut clocks = lock_or(&self.clocks);
            clocks.clear();
            clocks.insert(run_id.to_owned(), clock);
        }
        if !probe {
            let _ = state.update_instance(instance_id, |i| i.last_played_at = Some(Utc::now()));
        }
        state.update_run(run_id, |run| {
            if run.state == RunState::Preflight {
                run.state = RunState::Running;
            }
        });
        self.host.run_started(run_id);
        Ok(())
    }
}

/// Opens what the game in the sandbox asks for until it ends, at most
/// `links::MAX_A_RUN` of them.
fn watch_links(
    running: &std::sync::atomic::AtomicBool,
    host: &dyn LaunchHost,
    run_dir: &std::path::Path,
    game_dir: &std::path::Path,
    offline: bool,
) {
    use crate::sandbox::links;
    let mut opened = 0;
    while running.load(std::sync::atomic::Ordering::Relaxed) {
        std::thread::sleep(links::EVERY);
        for request in links::take(run_dir, game_dir) {
            // A page would carry what the game wants out past "No network".
            if offline && matches!(request, links::Request::Link(_)) {
                continue;
            }
            if opened < links::MAX_A_RUN {
                host.open_for_game(&request);
                opened += 1;
            }
        }
    }
}

/// Watches a game asked to close until it ends: once it has been quiet too long,
/// its run says so and the player is asked.
fn watch_closing(host: &dyn LaunchHost, clock: &super::stop::StopClock, run_id: &str) {
    loop {
        std::thread::sleep(super::stop::WATCH_EVERY);
        let state = host.app_state();
        let Some(run) = state
            .current_run()
            .filter(|r| r.run_id == run_id && r.state == RunState::Stopping)
        else {
            return;
        };
        if !run.stop_overdue && clock.overdue(Instant::now()) {
            state.update_run(run_id, |run| run.stop_overdue = true);
            state
                .console()
                .info("The game has not closed yet: asking whether to stop it without saving");
        }
    }
}

/// Ends the run's own process, or a game that outlived a launcher restart once its
/// identity is checked again.
fn end_run(
    host: &dyn LaunchHost,
    stop_requested: &Mutex<HashSet<String>>,
    root: &crate::storage::paths::DataRoot,
    run_id: &str,
) -> bool {
    if host.kill(run_id) {
        return true;
    }
    lock_or(stop_requested).remove(run_id);
    super::orphan::read(root)
        .filter(|r| r.run_id == run_id)
        .is_some_and(|r| super::orphan::stop(&r))
}

/// Why the run ended, from its output and the files it left.
#[allow(clippy::too_many_arguments)]
fn explain(
    state: &crate::state::AppState,
    instance_id: InstanceId,
    (exit, console_question, loading): (super::crash::ExitInfo, bool, bool),
    output: &[String],
    (game_dir, logs_dir): (&std::path::Path, &std::path::Path),
    (spawned_at, before): (std::time::SystemTime, &super::crash::files::Before),
    redactor: &Redactor,
    phone_run: Option<&std::path::Path>,
    probe: bool,
) -> Option<super::crash::CrashDiagnosis> {
    use super::crash::{self, CrashInput, RunFile};
    let files = crash::files::collect(game_dir, spawned_at, before, output, redactor);
    fn as_file(file: &Option<(String, String)>) -> Option<RunFile<'_>> {
        file.as_ref().map(|(name, text)| RunFile { name, text })
    }
    // The installation's own JVM options, which win over its memory setting.
    let jvm_options = state
        .instance(instance_id)
        .and_then(|i| crate::runtime::custom::parse_jvm_arguments(&i.jvm_arguments).ok())
        .unwrap_or_default();
    let mut diagnosis = crash::diagnose(&CrashInput {
        exit,
        output,
        crash_report: as_file(&files.crash_report),
        jvm_error: as_file(&files.jvm_error),
        max_heap_mib: state
            .instance(instance_id)
            .map_or(0, |i| state.heap_for_launch(&i)),
        recommended_heap_mib: state.recommend_memory_for(instance_id).ok().map(|r| r.mib),
        console_question,
        loading,
        jvm_options: &jvm_options,
        // The sandbox's own folder when it closed this game in.
        sandbox: state
            .instance(instance_id)
            .filter(|i| i.sandbox.on && phone_run.is_none())
            .filter(|_| crate::sandbox::support() != crate::sandbox::Support::None)
            .map(|_| game_dir),
    });
    if let Some(run) = phone_run {
        let exit = super::phone::PhoneExit::read(run);
        if let Some(json) = exit
            .as_ref()
            .and_then(|e| serde_json::to_vec_pretty(e).ok())
        {
            let _ = crate::storage::atomic::write(&logs_dir.join(crash::PHONE_EXIT_COPY), &json);
        }
        let heap = state
            .instance(instance_id)
            .map_or(0, |i| state.heap_for_launch(&i));
        let recommended = state.recommend_memory_for(instance_id).ok().map(|r| r.mib);
        diagnosis = crash::on_phone(diagnosis, exit.as_ref(), heap, recommended);
    }
    if let Some(diagnosis) = diagnosis.as_mut() {
        offer_fixes(state, instance_id, game_dir, diagnosis);
        if !probe {
            ease_skins(state, instance_id, (game_dir, logs_dir), diagnosis);
        }
        // What changed since the last good game, and a crash in the world.
        let record = state
            .data_root()
            .and_then(|root| super::fingerprint::changes_for(&root, instance_id, logs_dir));
        crash::world::attach(
            diagnosis,
            record,
            game_dir,
            spawned_at,
            files.crash_report.as_ref().map(|(_, text)| text.as_str()),
        );
    }
    // Kept with the run's output for the export and a report.
    if let Some(diagnosis) = &diagnosis {
        state.console().say(
            crate::console::Level::Error,
            diagnosis.console_line(),
            crate::console::Said::Crash {
                kind: diagnosis.kind,
                details: diagnosis.details.clone(),
            },
        );
        let record = serde_json::json!({
            "analyzerVersion": crash::ANALYZER_VERSION,
            "diagnosis": diagnosis,
        });
        if let Ok(json) = serde_json::to_vec_pretty(&record) {
            let _ = crate::storage::atomic::write(&logs_dir.join(crash::DIAGNOSIS_FILE), &json);
        }
        for (file, name) in [
            (&files.crash_report, crash::REPORT_COPY),
            (&files.jvm_error, crash::JVM_ERROR_COPY),
        ] {
            if let Some((_, text)) = file {
                let _ = crate::storage::atomic::write(
                    &logs_dir.join(name),
                    crash::files::kept(text).as_bytes(),
                );
            }
        }
    }
    diagnosis
}

/// The mods that make the game's Java need less memory, from Smooth play's plan, so
/// the server can change or drop them: on a phone, with a loader they were measured on.
fn memory_mods(instance: &crate::storage::models::InstanceFile) -> Vec<String> {
    use crate::loader::LoaderKind;
    let fits = instance.loader.as_ref().is_some_and(|l| {
        matches!(
            l.kind,
            LoaderKind::Fabric | LoaderKind::Quilt | LoaderKind::Forge | LoaderKind::NeoForge
        )
    });
    if !crate::smooth::PHONE || !fits {
        return Vec::new();
    }
    match crate::smooth_plan::current().part("ferritecore") {
        Some(crate::smooth_plan::Part::Mods { has, .. }) => has.clone(),
        _ => Vec::new(),
    }
}

/// A crash of our own skins mod: the next games of the installation go without what
/// crashed, and the crash window says so.
fn ease_skins(
    state: &crate::state::AppState,
    instance_id: InstanceId,
    (game_dir, logs_dir): (&std::path::Path, &std::path::Path),
    diagnosis: &mut super::crash::CrashDiagnosis,
) {
    use crate::skins_ease;
    let Some(fault) = diagnosis.skins_fault else {
        return;
    };
    let Some(version) = skins_ease::version_of_run(logs_dir) else {
        return;
    };
    let mods = skins_ease::mods_mark(&game_dir.join("mods"));
    let mut step = None;
    let eased = state.update_instance(instance_id, |i| {
        let now = i
            .skins_eased
            .as_ref()
            .filter(|record| record.holds(&version, &mods))
            .map(|record| record.step);
        let next = skins_ease::next(fault, now);
        step = Some(next);
        i.skins_eased = Some(skins_ease::Record {
            step: next,
            version: version.clone(),
            mods: mods.clone(),
        });
    });
    if eased.is_ok() {
        diagnosis.skins_eased = step;
    }
}

/// The one-click fixes of a crash, from the installation as it is now.
fn offer_fixes(
    state: &crate::state::AppState,
    instance_id: InstanceId,
    game_dir: &std::path::Path,
    diagnosis: &mut super::crash::CrashDiagnosis,
) {
    use super::crash::fix;
    let Some(instance) = state.instance(instance_id) else {
        return;
    };
    let declared = state
        .required_java(instance_id)
        .ok()
        .map(|(major, _)| crate::install::plan::runtime_major(major));
    let java = declared.and_then(|declared| {
        let (major, custom) = match (&instance.custom_java, &instance.java) {
            (Some(own), _) => (own.major, true),
            (None, Some(launcher)) => (launcher.major, false),
            (None, None) => return None,
        };
        Some(fix::JavaInUse {
            declared,
            major,
            custom,
        })
    });
    if diagnosis.kind == super::crash::CrashKind::SandboxDenied {
        crate::stats::sandbox(state, crate::stats::SandboxStep::Denied);
    }
    // A graphics crash in "As in the game": the backend it last ran on is no longer
    // passed. After Vulkan the next start is on OpenGL; after OpenGL the game's own choice
    // and fallback work again.
    let graphics_crash = matches!(
        diagnosis.kind,
        super::crash::CrashKind::OpenglUnsupported
            | super::crash::CrashKind::GraphicsDriver
            | super::crash::CrashKind::PhoneGraphics
    );
    let cause = diagnosis
        .details
        .get("backend")
        .and_then(|word| crate::graphics::Backend::from_word(word));
    // Compatibility mode draws with Mesa on OpenGL: its crash says nothing about
    // the card's own backends.
    let by_mesa = crate::compat::OFFERED && instance.compat.on && instance.rtx.is_none();
    // What this run was told or said to draw with, else what the cause names: a game that
    // ends while Vulkan starts never says it runs on it.
    let on = state.current_run().and_then(|run| run.drew).or(cause);
    if graphics_crash && (!by_mesa || on == Some(crate::graphics::Backend::Vulkan)) {
        // A crash on Vulkan is kept; a modpack's Vulkan gives way.
        let _ = state.update_instance(instance_id, |i| {
            i.graphics.graphics_crashed(on);
            if i.graphics.choice.is_game() {
                i.graphics.last = None;
            }
        });
    }
    let mods = game_dir.join("mods");
    fix::offer(
        diagnosis,
        &fix::Setup {
            mods: instance.loader.is_some().then_some(mods.as_path()),
            heap_mib: state.heap_for_launch(&instance),
            heap_limit_mib: state.heap_limit_mib(),
            java,
            // A phone picks its graphics by itself: only a Vulkan chosen by hand has a way
            // back.
            graphics: if crate::smooth::PHONE {
                instance.graphics.choice == crate::graphics::Choice::Vulkan
            } else {
                instance.graphics.offered
            },
            // RTX Remix draws through NVIDIA's runtime, never Mesa's.
            compat: (crate::compat::OFFERED && instance.rtx.is_none()).then_some(instance.compat),
            driver_page: cfg!(windows),
            memory_mods: memory_mods(&instance),
        },
    );
    // A file in use or refused while the data is in a cloud, on a network drive or in a
    // read-only folder: moving the data is the way out, first among the buttons.
    if diagnosis.kind == super::crash::CrashKind::FileAccess
        && !crate::smooth::PHONE
        && state
            .data_root()
            .is_some_and(|root| crate::data_place::risk_of(root.path(), true).is_some())
    {
        diagnosis
            .actions
            .insert(0, super::crash::CrashAction::MoveData);
    }
    // The game found no OpenGL it can run on with the mode off: the
    // launcher turns it on, as its card check does, and the interface starts the game
    // again at once.
    if diagnosis.fix.compat_retry && !instance.compat.on {
        crate::stats::compat(state, crate::stats::CompatStep::OnCrash);
        let _ = state.update_instance(instance_id, |i| {
            if !i.compat.on && !i.compat.chosen {
                i.compat = crate::compat::Record::checked();
                // The installation's own from now, like the card check's.
                if let Some(shared) = i.shared.as_mut() {
                    shared.compat = false;
                }
            }
        });
        state
            .console()
            .info("Compatibility mode: the game found no OpenGL, on and started again");
    // The fast driver did not open the game: the next game takes LLVMpipe, which
    // the interface starts at once.
    } else if diagnosis.fix.compat_retry {
        crate::stats::compat(state, crate::stats::CompatStep::Retry);
        let _ = state.update_instance(instance_id, |i| {
            if i.compat.on {
                i.compat.driver = crate::compat::Driver::Software;
            }
        });
        state
            .console()
            .info("Compatibility mode: d3d12 did not open the game, llvmpipe next");
    } else if diagnosis.kind == super::crash::CrashKind::OpenglUnsupported
        && crate::compat::OFFERED
        && instance.compat.on
        && instance.compat.driver == crate::compat::Driver::Software
    {
        // LLVMpipe did not open the game either: nothing after it.
        crate::stats::compat(state, crate::stats::CompatStep::Failed);
    }
}

/// Whether a game folder's `mods/` has a jar that is on (stage 3):
/// only the answer is counted, never the files.
fn has_mods(game_dir: &std::path::Path) -> bool {
    std::fs::read_dir(game_dir.join("mods")).is_ok_and(|entries| {
        entries.take(10_000).flatten().any(|entry| {
            let name = entry.file_name();
            let name = name.to_string_lossy().to_ascii_lowercase();
            name.ends_with(".jar") && entry.file_type().is_ok_and(|t| t.is_file())
        })
    })
}

/// The play history's entry of a game that outlived the launcher which started it: it
/// ran `seconds` until `ended` (Unix seconds).
fn survivor_entry(
    record: &super::orphan::ActiveRunRecord,
    ended: i64,
    seconds: i64,
) -> crate::play_history::Entry {
    // One game counts at most a day, back from its end: a clock moved further ahead
    // would put the start, and with it the time counted, on a day before.
    let seconds = seconds.clamp(0, i64::from(crate::play_history::MAX_RUN_SECONDS));
    crate::play_history::Entry {
        instance_id: record.instance_id,
        started_at: ended.saturating_sub(seconds),
        seconds: u32::try_from(seconds).unwrap_or(u32::MAX),
        new_worlds: 0,
        with_friends: false,
        advancements: 0,
        unplayed: false,
        clock_ahead: crate::parental::shared().clock_ahead(),
    }
}

/// Whether a Mac's game on LWJGL 2 crashed in native code before its window opened.
fn mac_window_crash(
    run: &RunSummary,
    state: RunState,
    kind: Option<super::crash::CrashKind>,
) -> bool {
    run.mac_window_ahead
        && state == RunState::Failed
        && kind == Some(super::crash::CrashKind::NativeCrash)
}

#[cfg(test)]
#[cfg(unix)]
mod tests;

/// The phone's maker and model, for the update server's per-phone rules; None on
/// a computer.
fn phone_model() -> Option<String> {
    #[cfg(target_os = "android")]
    {
        super::android::phone_model()
    }
    #[cfg(not(target_os = "android"))]
    {
        None
    }
}

/// Whether an installation's game shares the settings and the server list of the
/// others: never one with its own, and never one walled off in the mod
/// sandbox, whose game may read and write those files.
fn shares_settings(root: &DataRoot, instance: &crate::storage::models::InstanceFile) -> bool {
    !instance.own_game_settings
        && !(crate::sandbox::OFFERED && instance.sandbox.on)
        && !crate::mods::held::in_installation(root, instance.id)
}

/// Whether a screen reader is on: a phone asks Android (TalkBack and the like)
/// through the app's own side.
fn screen_reader() -> Option<bool> {
    #[cfg(target_os = "android")]
    let system = super::android::screen_reader();
    #[cfg(not(target_os = "android"))]
    let system = screen_reader::active();
    super::onboarding::reader_on(system)
}
