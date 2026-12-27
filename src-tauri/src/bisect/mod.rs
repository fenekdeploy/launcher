//! "Find the culprit": after a crash that neither the analyser, the
//! owner's solutions nor the helper could explain, the launcher turns the
//! player's mods off and on in groups and starts the game to its menu until
//! one mod, or a few that crash only together, is left.
//!
//! - [`groups`]: what each jar needs, so a mod never starts without it.
//! - [`search`]: which groups the next run turns on (delta debugging).
//! - [`ledger`]: `bisect.json`, written before the first rename, so every file
//!   comes back after a crash of the launcher or the computer.
//! - [`drive`]: one search from its ledger to its end, through a [`Runner`]
//!   that starts the game ([`game::GameRunner`]) or, in tests, pretends to.
//!
//! A run goes to the menu only: no server, world or Quick Play. The skins mod
//! says when the menu is shown (`-Dfenekskins.probe`); until it can, or
//! without it, the player is asked "Did the game open?". At most [`MAX_RUNS`]
//! runs and [`MAX_TIME`] of them, then everything is put back. Nothing leaves
//! the computer.

pub mod game;
pub mod groups;
pub mod ledger;
pub mod result;
pub mod search;
pub mod world;

use std::collections::{BTreeSet, HashMap};
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex, PoisonError};
use std::time::{Duration, Instant};

use serde::Serialize;

use crate::download::CancelToken;
use crate::error::{ErrorCode, LauncherError, LauncherResult};
use crate::install::service::BoxFuture;
use crate::storage::paths::InstanceId;
use ledger::{Ledger, Restored};
use search::{Finding, Search, Verdict};

/// The JVM property that tells the skins mod where to write `menu`.
pub const PROBE_PROPERTY: &str = "fenekskins.probe";
/// That file, in the run's folder.
pub const PROBE_FILE: &str = "probe";
/// Its word for a run to the menu; a run in a world writes [`world::WORD`].
pub const MENU: &str = "menu";
/// The most the launcher reads of it.
const PROBE_MAX: u64 = 64;
/// Bounds of one search.
pub const MAX_RUNS: u32 = 30;
pub const MAX_TIME: Duration = Duration::from_secs(2 * 3600);
/// Runs that showed neither the crash nor the menu before a search gives up,
/// and needs learned from the loader's "mod missing".
const MAX_UNCLEAR: u32 = 8;
const MAX_LEARNED: u32 = 20;
/// How long a run may take to the menu: a few times what the crash took, within
/// these bounds; then the player is asked.
const WAIT_MIN: Duration = Duration::from_secs(120);
const WAIT_MAX: Duration = Duration::from_secs(600);
/// The fewest jars a search is offered for.
pub const MIN_MODS: usize = 2;

/// Whether the skins mod wrote that the run got where it should: the file holds the one
/// word `word` ([`MENU`], or [`world::WORD`] for a world played), read up to
/// [`PROBE_MAX`] bytes; anything else is no.
pub fn read_probe(run_dir: &Path, word: &str) -> bool {
    use std::io::Read as _;
    let path = run_dir.join(PROBE_FILE);
    let Ok(meta) = std::fs::symlink_metadata(&path) else {
        return false;
    };
    if !meta.is_file() || meta.len() > PROBE_MAX {
        return false;
    }
    let mut text = String::new();
    std::fs::File::open(&path)
        .and_then(|f| f.take(PROBE_MAX).read_to_string(&mut text))
        .is_ok()
        && text.trim() == word
}

/// Whether an installation has a search that is not over: its mods
/// may then be changed only by the search.
pub fn unfinished(instance_dir: &Path) -> bool {
    Ledger::exists(instance_dir)
}

/// How long a run waits for the menu before the player is asked.
pub fn wait_for(crash_seconds: u32) -> Duration {
    (Duration::from_secs(u64::from(crash_seconds)) * 3).clamp(WAIT_MIN, WAIT_MAX)
}

/// About how many runs and minutes a search of `mods` jars takes, for the
/// offer: from the length of the run that crashed.
pub fn estimate(mods: usize, crash_seconds: u32) -> (u32, u32) {
    let groups: Vec<u32> = (0..mods.min(groups::MAX_UNITS) as u32).collect();
    let runs = Search::new(groups, Vec::new()).runs_left().min(MAX_RUNS);
    // A run to the menu takes about as long as the crash, plus starting Java.
    let per_run = u64::from(crash_seconds.clamp(20, 180)) + 10;
    let minutes = (u64::from(runs) * per_run).div_ceil(60);
    (runs, u32::try_from(minutes).unwrap_or(u32::MAX))
}

/// [`estimate`] for a search in a world: each run plays it for its time.
pub fn estimate_world(mods: usize, world: &world::World) -> (u32, u32) {
    let groups: Vec<u32> = (0..mods.min(groups::MAX_UNITS) as u32).collect();
    let runs = Search::new(groups, Vec::new()).runs_left().min(MAX_RUNS);
    let minutes = (u64::from(runs) * world.run_seconds()).div_ceil(60);
    (runs, u32::try_from(minutes).unwrap_or(u32::MAX))
}

/// What one run showed, as the runner saw it.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Seen {
    /// The menu was shown (the skins mod said so, or the player).
    pub menu: bool,
    pub crash: Option<Crash>,
}

/// A crash of a run, by what tells one crash from another.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Crash {
    pub signature: String,
    /// The analyser's kind, as the statistics name it (`missing_dependency`).
    pub kind: String,
    /// For a missing mod: who needs it, and what.
    pub mod_id: Option<String>,
    pub dependency_id: Option<String>,
}

impl Crash {
    pub fn of(d: &crate::launch::crash::CrashDiagnosis) -> Self {
        Self {
            signature: d.signature.clone(),
            kind: crate::console::name(&d.kind),
            mod_id: d.details.get("modId").cloned(),
            dependency_id: d.details.get("dependencyId").cloned(),
        }
    }
}

/// What a runner gets for one run.
pub struct Turn {
    pub wait: Duration,
    pub stop: CancelToken,
    pub ask: Arc<Ask>,
    /// The world each run plays, copied afresh before it.
    pub world: Option<world::World>,
}

/// Told when the question shows or goes.
type Tell = Box<dyn Fn(bool) + Send + Sync>;

/// The question "Did the game open?" and its answer.
#[derive(Default)]
pub struct Ask {
    asking: Mutex<bool>,
    answer: Mutex<Option<bool>>,
    on_change: Mutex<Option<Tell>>,
}

impl Ask {
    /// Called with the new state whenever the question shows or goes.
    pub fn on_change(&self, tell: impl Fn(bool) + Send + Sync + 'static) {
        *self
            .on_change
            .lock()
            .unwrap_or_else(PoisonError::into_inner) = Some(Box::new(tell));
    }

    /// Shows or hides the question; a new question forgets an old answer.
    pub fn set(&self, asking: bool) {
        let changed = {
            let mut now = self.asking.lock().unwrap_or_else(PoisonError::into_inner);
            std::mem::replace(&mut *now, asking) != asking
        };
        if asking {
            *self.answer.lock().unwrap_or_else(PoisonError::into_inner) = None;
        }
        if changed
            && let Some(tell) = self
                .on_change
                .lock()
                .unwrap_or_else(PoisonError::into_inner)
                .as_ref()
        {
            tell(asking);
        }
    }

    pub fn asking(&self) -> bool {
        *self.asking.lock().unwrap_or_else(PoisonError::into_inner)
    }

    /// The player's answer; only while asked.
    pub fn answer(&self, opened: bool) -> bool {
        if !self.asking() {
            return false;
        }
        *self.answer.lock().unwrap_or_else(PoisonError::into_inner) = Some(opened);
        true
    }

    pub fn take(&self) -> Option<bool> {
        self.answer
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .take()
    }
}

/// Starts the game with the files as they are and waits for its end.
pub trait Runner: Send + Sync {
    /// Ends with [`ErrorCode::OperationCancelled`] when stopped.
    fn run<'a>(&'a self, turn: &'a Turn) -> BoxFuture<'a, LauncherResult<Seen>>;
}

/// Why a search ended before its end.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum Why {
    /// The player pressed "Stop and put back", or "Put back as it was".
    Player,
    /// [`MAX_RUNS`] runs or [`MAX_TIME`].
    Limit,
    /// Too many runs that showed neither the crash nor the menu.
    Unclear,
    /// The mods folder changed under the search.
    Changed,
    /// The game could not be started, or the ledger written.
    Failed,
}

/// A mod a search found.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Culprit {
    pub file: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub title: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub project: Option<String>,
    /// The mod's own id (`entityculling`), for the crash report.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub id: Option<String>,
    /// That mod's own version, for the known broken versions.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub version: Option<String>,
}

/// How a search ended.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase", tag = "end")]
pub enum End {
    /// The crash comes from these mods; more than one: only together.
    Found {
        mods: Vec<Culprit>,
    },
    /// The game crashes without the player's mods.
    NotMods,
    /// The crash did not come back on the way to the menu.
    NotAgain,
    Stopped {
        why: Why,
    },
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Outcome {
    #[serde(flatten)]
    pub end: End,
    pub runs: u32,
    pub restored: Restored,
    /// The run whose crash was searched for, when known.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub crash_run: Option<String>,
}

/// A search of one installation, as the launcher shows it.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase", tag = "state")]
pub enum Status {
    Idle,
    /// Reading the jars before the first run.
    Reading,
    Running {
        /// The run going on now, and about how many in all.
        run: u32,
        about: u32,
        /// Mods still suspected.
        suspects: u32,
        /// "Did the game open?" is asked.
        asking: bool,
        /// Each run plays a copy of a world: the question is whether it played.
        world: bool,
    },
    /// A search left by a closed launcher: "Continue" or "Put back as it was".
    Unfinished {
        runs: u32,
    },
    /// Its `bisect.json` and the copy are damaged: the files the search turned
    /// off are not known.
    Damaged,
    Done(Outcome),
}

/// Units still suspected at this step.
fn suspects(ledger: &Ledger) -> u32 {
    let groups: Vec<u32> = match &ledger.search.step {
        search::Step::Narrow { frames } => frames.last().map(|f| f.set.clone()).unwrap_or_default(),
        search::Step::Common => ledger.search.common.clone(),
        search::Step::Needed { found, .. } => found.clone(),
        _ => (0..ledger.graph.groups.len() as u32).collect(),
    };
    groups
        .iter()
        .filter_map(|&g| ledger.graph.groups.get(g as usize))
        .map(|g| g.len() as u32)
        .sum()
}

/// What the run says for the search, or `None` when a need was learned and the
/// same step runs again.
fn verdict_of(ledger: &mut Ledger, seen: &Seen) -> Option<Verdict> {
    let verdict = match &seen.crash {
        Some(crash) if crash.signature == ledger.signature => Verdict::Crash,
        // The menu was shown, so the searched crash did not come before it: what broke
        // after it, such as a game that fails while it is closed, is not that crash.
        Some(_) if seen.menu => Verdict::Menu,
        Some(crash) => {
            // The loader says a mod needs one that is off: it goes with it now.
            if crash.kind == "missing_dependency"
                && ledger.learned < MAX_LEARNED
                && let (Some(by), Some(needed)) = (
                    crash.mod_id.as_deref().and_then(|id| ledger.giver(id)),
                    crash
                        .dependency_id
                        .as_deref()
                        .and_then(|id| ledger.giver(id)),
                )
                && ledger.graph.learn(by, needed)
            {
                ledger.learned += 1;
                return None;
            }
            Verdict::Unclear
        }
        None if seen.menu => Verdict::Menu,
        None => Verdict::Unclear,
    };
    if verdict == Verdict::Unclear {
        ledger.unclear += 1;
    }
    Some(verdict)
}

/// The folders of the installation a search works in.
pub struct Dirs {
    pub instance: PathBuf,
    pub game: PathBuf,
}

/// Runs a search from its ledger to its end and puts every file back.
pub async fn drive(
    mut ledger: Ledger,
    dirs: &Dirs,
    runner: &dyn Runner,
    turn: &Turn,
    report: &(dyn Fn(Status) + Send + Sync),
) -> Outcome {
    let progress = |ledger: &Ledger, asking: bool| Status::Running {
        run: ledger.runs + 1,
        about: (ledger.runs + ledger.search.runs_left()).clamp(ledger.runs + 1, MAX_RUNS),
        suspects: suspects(ledger),
        asking,
        world: ledger.world.is_some(),
    };
    // The groups whose needs were tried without them.
    let mut checked: Option<Vec<u32>> = None;
    let stopped = loop {
        if turn.stop.is_cancelled() {
            break Some(Why::Player);
        }
        let Some(groups) = ledger.search.next() else {
            let found = match ledger.search.finding() {
                Some(Finding::Found(found)) if checked.as_ref() != Some(found) => found.clone(),
                _ => break None,
            };
            let needs = ledger.graph.needed_by(&found);
            checked = Some(found);
            if ledger.search.check_needs(needs) {
                continue;
            }
            break None;
        };
        if ledger.runs >= MAX_RUNS || ledger.seconds >= MAX_TIME.as_secs() {
            break Some(Why::Limit);
        }
        if ledger.unclear >= MAX_UNCLEAR {
            break Some(Why::Unclear);
        }
        let on = ledger.graph.closure(&groups);
        // Written before any file is renamed.
        if ledger.save(&dirs.instance).is_err() {
            break Some(Why::Failed);
        }
        let (game, apply_ledger, apply_on) = (dirs.game.clone(), ledger.clone(), on.clone());
        let applied =
            tokio::task::spawn_blocking(move || ledger::apply(&game, &apply_ledger, &apply_on))
                .await;
        if !matches!(applied, Ok(Ok(()))) {
            break Some(Why::Changed);
        }
        if let Some(world) = ledger.world.clone() {
            let game = dirs.game.clone();
            let copied = tokio::task::spawn_blocking(move || world::refresh(&game, &world)).await;
            if !matches!(copied, Ok(Ok(()))) {
                break Some(Why::Failed);
            }
        }
        report(progress(&ledger, false));
        let started = Instant::now();
        let seen = runner.run(turn).await;
        turn.ask.set(false);
        ledger.seconds = ledger.seconds.saturating_add(started.elapsed().as_secs());
        let seen = match seen {
            Ok(seen) => seen,
            Err(e) if e.code == ErrorCode::OperationCancelled => break Some(Why::Player),
            Err(_) => break Some(Why::Failed),
        };
        ledger.runs += 1;
        if let Some(verdict) = verdict_of(&mut ledger, &seen) {
            ledger.search.feed(verdict);
        }
        if ledger.save(&dirs.instance).is_err() {
            break Some(Why::Failed);
        }
    };
    let end = match (stopped, ledger.search.finding()) {
        (Some(why), _) => End::Stopped { why },
        (None, Some(Finding::Found(groups))) => {
            let units: BTreeSet<u32> = groups
                .iter()
                .filter_map(|&g| ledger.graph.groups.get(g as usize))
                .flatten()
                .copied()
                .collect();
            End::Found {
                mods: units
                    .iter()
                    .filter_map(|&u| ledger.files.get(u as usize))
                    .map(|e| Culprit {
                        file: e.file.clone(),
                        title: e.title.clone(),
                        project: e.project.clone(),
                        id: e.ids.first().cloned(),
                        version: e.version.clone(),
                    })
                    .collect(),
            }
        }
        (None, Some(Finding::NotMods)) => End::NotMods,
        (None, Some(Finding::Unclear)) => End::Stopped { why: Why::Unclear },
        (None, Some(Finding::NotAgain) | None) => End::NotAgain,
    };
    let runs = ledger.runs;
    let restored = put_back(&ledger, dirs).await;
    Outcome {
        end,
        runs,
        restored,
        crash_run: ledger.crash_run,
    }
}

/// Puts every file of the ledger back and checks it; the ledger goes once no
/// file is left off.
pub async fn put_back(ledger: &Ledger, dirs: &Dirs) -> Restored {
    let (game, instance, ledger) = (dirs.game.clone(), dirs.instance.clone(), ledger.clone());
    tokio::task::spawn_blocking(move || {
        let mut restored = ledger::restore(&game, &ledger);
        // The search's copy of the world goes with it; the player's world was never opened.
        if ledger.world.is_some() && !world::remove(&game) {
            restored.stuck.push(format!("saves/{}", world::COPY));
        }
        if restored.stuck.is_empty() {
            Ledger::remove(&instance);
        }
        restored
    })
    .await
    .unwrap_or_else(|_| Restored {
        stuck: vec!["…".to_owned()],
        ..Restored::default()
    })
}

/// What the launcher knows to start a search: the crash and the installation.
pub struct Start<'a> {
    pub signature: &'a str,
    pub kind: &'a str,
    pub crash_seconds: u32,
    pub loader: Option<mod_meta::Loader>,
    pub version: &'a str,
    pub lock: &'a crate::mods::content::ContentLock,
    /// The run that crashed.
    pub crash_run: Option<&'a str>,
    /// Search in a copy of this world.
    pub world: Option<world::World>,
}

/// The ledger of a new search, from the jars on now; `None` when fewer than
/// [`MIN_MODS`] can be searched or they cannot be read.
pub fn prepare(game: &Path, start: &Start<'_>) -> Option<Ledger> {
    let scan = ledger::scan(game, start.lock, start.loader, start.version)?;
    if scan.files.len() < MIN_MODS {
        return None;
    }
    let graph = groups::Graph::build(&scan.units);
    let search = Search::new(graph.searched(), graph.common.clone());
    let ledger = Ledger {
        schema_version: crate::storage::document::SCHEMA_VERSION,
        started_at: chrono::Utc::now().timestamp(),
        signature: start.signature.chars().take(300).collect(),
        kind: start.kind.chars().take(64).collect(),
        files: scan.files,
        graph,
        search,
        runs: 0,
        seconds: 0,
        unclear: 0,
        learned: 0,
        wait_seconds: start.crash_seconds,
        crash_run: start
            .crash_run
            .filter(|r| ledger::run_id(r))
            .map(str::to_owned),
        world: start.world.clone(),
    };
    ledger.is_sound().then_some(ledger)
}

/// The searches of this launcher: one at a time for each installation.
#[derive(Default)]
pub struct Bisect {
    slots: Mutex<HashMap<InstanceId, Slot>>,
}

struct Slot {
    status: Status,
    stop: Option<CancelToken>,
    ask: Arc<Ask>,
}

/// Puts the mods a search left unfinished turned off back before the player's own game:
/// without them its worlds would lose their items and blocks. The ledger stays, so the
/// search can still go on. Refused while a file stays off or the record cannot say which
/// are.
pub fn before_play(dirs: &Dirs) -> LauncherResult<()> {
    let refused = |e: LauncherError| e.with_detail("crashSearch", "held");
    let ledger = match Ledger::load(&dirs.instance) {
        Ok(Some(ledger)) => ledger,
        Ok(None) => return Ok(()),
        Err(_) => return Err(refused(damaged())),
    };
    if ledger::restore(&dirs.game, &ledger).stuck.is_empty() {
        return Ok(());
    }
    Err(refused(LauncherError::new(
        ErrorCode::InstanceBusy,
        "The launcher couldn’t turn some mods back on after the search for the culprit. Close any program that’s using the mods folder and try again.",
    )))
}

fn damaged() -> LauncherError {
    LauncherError::new(
        ErrorCode::InvalidInput,
        "The search record is damaged. Check the installation’s mods by hand.",
    )
}

pub(crate) fn busy() -> LauncherError {
    LauncherError::new(
        ErrorCode::InstanceBusy,
        "This installation is already looking for the mod that crashes the game.",
    )
}

impl Bisect {
    fn slots(&self) -> std::sync::MutexGuard<'_, HashMap<InstanceId, Slot>> {
        self.slots.lock().unwrap_or_else(PoisonError::into_inner)
    }

    /// The status of an installation's search, with what is on disk.
    pub fn status(&self, id: InstanceId, instance_dir: &Path) -> Status {
        if let Some(slot) = self.slots().get(&id)
            && (slot.stop.is_some() || matches!(slot.status, Status::Done(_)))
        {
            return slot.status.clone();
        }
        match Ledger::load(instance_dir) {
            Ok(Some(ledger)) => Status::Unfinished { runs: ledger.runs },
            Ok(None) => Status::Idle,
            Err(_) => Status::Damaged,
        }
    }

    pub fn running(&self, id: InstanceId) -> bool {
        self.slots().get(&id).is_some_and(|s| s.stop.is_some())
    }

    /// Takes the installation for a search; fails while one runs.
    pub fn begin(&self, id: InstanceId) -> LauncherResult<(CancelToken, Arc<Ask>)> {
        let mut slots = self.slots();
        if slots.get(&id).is_some_and(|s| s.stop.is_some()) {
            return Err(busy());
        }
        let (stop, ask) = (CancelToken::new(), Arc::new(Ask::default()));
        slots.insert(
            id,
            Slot {
                status: Status::Reading,
                stop: Some(stop.clone()),
                ask: Arc::clone(&ask),
            },
        );
        Ok((stop, ask))
    }

    /// Records the status of a running search; `Done` frees the installation.
    pub fn set(&self, id: InstanceId, status: Status) {
        let mut slots = self.slots();
        if let Some(slot) = slots.get_mut(&id) {
            if matches!(status, Status::Done(_) | Status::Idle | Status::Damaged) {
                slot.stop = None;
            }
            slot.status = status;
        }
    }

    /// The question's state changed: the running status shows it.
    pub fn asking(&self, id: InstanceId, asking: bool) -> Option<Status> {
        let mut slots = self.slots();
        let slot = slots.get_mut(&id)?;
        if let Status::Running { asking: now, .. } = &mut slot.status {
            *now = asking;
        }
        Some(slot.status.clone())
    }

    pub fn stop(&self, id: InstanceId) -> bool {
        match self.slots().get(&id).and_then(|s| s.stop.as_ref()) {
            Some(stop) => {
                stop.cancel();
                true
            }
            None => false,
        }
    }

    /// The player's answer to "Did the game open?"; false when nothing is asked.
    pub fn answer(&self, id: InstanceId, opened: bool) -> bool {
        self.slots()
            .get(&id)
            .filter(|s| s.stop.is_some())
            .is_some_and(|s| s.ask.answer(opened))
    }

    /// Forgets a finished search's result once the player has seen it.
    pub fn dismiss(&self, id: InstanceId) {
        let mut slots = self.slots();
        if slots.get(&id).is_some_and(|s| s.stop.is_none()) {
            slots.remove(&id);
        }
    }
}

#[cfg(test)]
mod tests;
