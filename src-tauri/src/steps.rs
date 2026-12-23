//! What the launcher did, step by step, for the console window's "Steps" view:
//! one task for each installation, repair and start of the game, newest last, with its
//! steps, their times, counts and files.
//!
//! Lives only in memory, bounded in tasks and files, and is never written to a log. The
//! state feeds it from the places that already publish progress; the window reads it at
//! most once a second and gets nothing when nothing changed.

use std::collections::VecDeque;
use std::sync::{Arc, Mutex, MutexGuard, PoisonError};

use chrono::{DateTime, Utc};
use serde::{Deserialize, Serialize};

use crate::download::files::{FileLog, FileNote};
use crate::error::LauncherError;
use crate::loader::{LoaderChoice, LoaderKind};
use crate::state::ProgressUpdate;
use crate::state::dto::{
    InstallState, OperationResult, PreparingPackView, RunKind, RunState, RunSummary,
};
use crate::storage::models::{InstanceFile, OperationKind, Outcome};
use crate::storage::paths::InstanceId;

/// Tasks kept; the oldest finished ones go first.
pub const MAX_TASKS: usize = 20;
/// The newest tasks that keep their lists of files.
const TASKS_WITH_FILES: usize = 3;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum TaskKind {
    Install,
    Repair,
    /// A start of the game: its steps come from [`Task::run`].
    Start,
}

/// The steps of an installation or a repair, in the order they go.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum StepId {
    /// The catalog prepares the modpack's files.
    Catalog,
    /// The copy before an update.
    Backup,
    /// The modpack's files.
    Mods,
    /// Minecraft and its Java.
    Game,
    /// The mod loader's installer.
    Loader,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum StepState {
    Later,
    Now,
    Done,
    Failed,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum TaskState {
    Running,
    Done,
    Failed,
    Cancelled,
}

/// How far a step is; all zero while nothing is counted.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Counts {
    pub files: u64,
    pub total_files: u64,
    pub bytes: u64,
    pub total_bytes: u64,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub bytes_per_second: Option<u64>,
}

struct Step {
    id: StepId,
    state: StepState,
    started_at: Option<DateTime<Utc>>,
    ended_at: Option<DateTime<Utc>>,
    /// The phase the counts belong to.
    phase: Option<InstallState>,
    counts: Counts,
    /// What earlier downloads of the same step brought (Minecraft, then Java).
    before: Counts,
    files: Arc<FileLog>,
}

impl Step {
    fn new(id: StepId) -> Self {
        Self {
            id,
            state: StepState::Later,
            started_at: None,
            ended_at: None,
            phase: None,
            counts: Counts::default(),
            before: Counts::default(),
            files: Arc::default(),
        }
    }

    fn end(&mut self, state: StepState, now: DateTime<Utc>) {
        self.state = state;
        self.ended_at = Some(now);
        self.counts.bytes_per_second = None;
    }

    fn totals(&self) -> Counts {
        Counts {
            files: self.before.files + self.counts.files,
            total_files: self.before.total_files + self.counts.total_files,
            bytes: self.before.bytes + self.counts.bytes,
            total_bytes: self.before.total_bytes + self.counts.total_bytes,
            bytes_per_second: self.counts.bytes_per_second,
        }
    }
}

/// What a task follows.
#[derive(Debug, Clone, PartialEq, Eq)]
enum Follows {
    /// The catalog's preparation of a modpack, by its entry's ID.
    Preparing(String),
    /// The modpack is ready; its installation waits for its turn.
    Queued(InstanceId),
    Operation(String),
    Run(String),
}

struct Task {
    id: u64,
    follows: Follows,
    kind: TaskKind,
    instance_id: Option<InstanceId>,
    name: String,
    version_id: Option<String>,
    loader: Option<LoaderChoice>,
    state: TaskState,
    started_at: DateTime<Utc>,
    ended_at: Option<DateTime<Utc>>,
    /// The Java the installation runs on, once known.
    java: Option<u16>,
    steps: Vec<Step>,
    error: Option<LauncherError>,
    /// Why the catalog could not prepare the modpack.
    reason: Option<String>,
    files: u64,
    bytes: u64,
    run: Option<RunSummary>,
    /// When the game's window opened.
    opened_at: Option<DateTime<Utc>>,
    /// Errors the game had printed when it started, then how many it printed.
    errors_before: u64,
    errors: u64,
}

impl Task {
    fn step(&mut self, id: StepId) -> &mut Step {
        let at = match self.steps.iter().position(|s| s.id >= id) {
            Some(at) if self.steps[at].id == id => at,
            Some(at) => {
                self.steps.insert(at, Step::new(id));
                at
            }
            None => {
                self.steps.push(Step::new(id));
                self.steps.len() - 1
            }
        };
        &mut self.steps[at]
    }

    fn current(&self) -> Option<StepId> {
        self.steps
            .iter()
            .find(|s| s.state == StepState::Now)
            .map(|s| s.id)
    }

    /// Makes `id` the step that goes on now; the one before it is done.
    fn begin(&mut self, id: StepId, now: DateTime<Utc>) {
        if self.current() == Some(id) {
            return;
        }
        for step in &mut self.steps {
            if step.state == StepState::Now {
                step.end(StepState::Done, now);
            }
        }
        let step = self.step(id);
        step.state = StepState::Now;
        step.started_at.get_or_insert(now);
        step.ended_at = None;
    }

    fn describe(&mut self, instance: &InstanceFile) {
        self.instance_id = Some(instance.id);
        self.name.clone_from(&instance.display_name);
        self.version_id = Some(instance.version_id.clone());
        self.loader.clone_from(&instance.loader);
    }

    /// The steps an installation goes through for certain.
    fn plan(&mut self) {
        self.step(StepId::Game);
        if self
            .loader
            .as_ref()
            .is_some_and(|l| LoaderKind::uses_installer(l.kind))
        {
            self.step(StepId::Loader);
        }
    }

    fn finish(&mut self, state: TaskState, now: DateTime<Utc>) {
        self.state = state;
        self.ended_at = Some(now);
        let last = match state {
            TaskState::Failed => StepState::Failed,
            // A step the player stopped is neither done nor broken: it stays as it was.
            TaskState::Cancelled => StepState::Later,
            TaskState::Running | TaskState::Done => StepState::Done,
        };
        // What was never begun did not happen.
        self.steps.retain(|s| s.state != StepState::Later);
        for step in &mut self.steps {
            if step.state == StepState::Now {
                step.end(last, now);
            }
            step.files.close();
        }
    }
}

/// A step as the window reads it.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct StepView {
    pub id: StepId,
    pub state: StepState,
    pub started_at: Option<DateTime<Utc>>,
    pub ended_at: Option<DateTime<Utc>>,
    pub counts: Counts,
    /// The newest files, what went wrong first; all kept ones when asked for.
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub files: Vec<FileNote>,
    /// Files the list holds.
    pub listed: usize,
}

/// A task as the window reads it.
#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct TaskView {
    pub id: u64,
    pub kind: TaskKind,
    pub instance_id: Option<InstanceId>,
    pub name: String,
    pub version_id: Option<String>,
    pub loader: Option<LoaderChoice>,
    pub state: TaskState,
    pub started_at: DateTime<Utc>,
    pub ended_at: Option<DateTime<Utc>>,
    pub java: Option<u16>,
    pub steps: Vec<StepView>,
    pub error: Option<LauncherError>,
    /// Why the catalog could not prepare the modpack: its word or a sentence.
    pub reason: Option<String>,
    pub files: u64,
    pub bytes: u64,
    /// The start itself, without its output and the server.
    pub run: Option<RunSummary>,
    /// When the game's window opened: the start is over.
    pub opened_at: Option<DateTime<Utc>>,
    /// Errors the game printed during it.
    pub errors: u64,
}

/// The step whose files are all wanted.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct WholeStep {
    pub task: u64,
    pub step: StepId,
}

/// The tasks, newest first, and what to pass back as `after`.
#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct StepsPage {
    pub revision: u64,
    pub tasks: Vec<TaskView>,
}

#[derive(Default)]
struct Inner {
    changes: u64,
    last_id: u64,
    tasks: VecDeque<Task>,
}

impl Inner {
    fn add(
        &mut self,
        follows: Follows,
        kind: TaskKind,
        name: String,
        started_at: DateTime<Utc>,
    ) -> &mut Task {
        self.last_id += 1;
        if self.tasks.len() >= MAX_TASKS {
            let old = self
                .tasks
                .iter()
                .position(|t| t.state != TaskState::Running)
                .unwrap_or(0);
            if let Some(gone) = self.tasks.remove(old) {
                // Its files' changes stay counted, so the revision never goes back.
                self.changes += gone.steps.iter().map(|s| s.files.changes()).sum::<u64>();
            }
        }
        // Long lists of files stay for the newest tasks only.
        let older = (self.tasks.len() + 1).saturating_sub(TASKS_WITH_FILES);
        for task in self.tasks.iter_mut().take(older) {
            if task.state != TaskState::Running {
                for step in &mut task.steps {
                    step.files.clear();
                }
            }
        }
        self.tasks.push_back(Task {
            id: self.last_id,
            follows,
            kind,
            instance_id: None,
            name,
            version_id: None,
            loader: None,
            state: TaskState::Running,
            started_at,
            ended_at: None,
            java: None,
            steps: Vec::new(),
            error: None,
            reason: None,
            files: 0,
            bytes: 0,
            run: None,
            opened_at: None,
            errors_before: 0,
            errors: 0,
        });
        let last = self.tasks.len() - 1;
        &mut self.tasks[last]
    }

    fn running(&mut self, follows: &Follows) -> Option<&mut Task> {
        self.tasks
            .iter_mut()
            .rev()
            .find(|t| t.state == TaskState::Running && t.follows == *follows)
    }

    /// Changes of the tasks and of the files being downloaded.
    fn revision(&self) -> u64 {
        self.changes
            + self
                .tasks
                .iter()
                .flat_map(|t| &t.steps)
                .map(|s| s.files.changes())
                .sum::<u64>()
    }
}

/// The journal of tasks. Its lock is taken last and never held across another one.
#[derive(Default)]
pub struct Steps(Mutex<Inner>);

impl Steps {
    fn change(&self) -> MutexGuard<'_, Inner> {
        let mut inner = self.0.lock().unwrap_or_else(PoisonError::into_inner);
        inner.changes += 1;
        inner
    }

    /// The catalog prepares a modpack: the first step of its installation.
    pub fn preparing(&self, pack: &PreparingPackView, now: DateTime<Utc>) {
        let mut inner = self.change();
        let follows = Follows::Preparing(pack.id.clone());
        if inner.running(&follows).is_none() {
            if pack.state != "preparing" {
                return;
            }
            let task = inner.add(
                follows.clone(),
                TaskKind::Install,
                pack.display_name.clone(),
                now,
            );
            task.begin(StepId::Catalog, now);
            task.step(StepId::Mods);
            task.step(StepId::Game);
        }
        let Some(task) = inner.running(&follows) else {
            return;
        };
        if pack.total > 0 {
            let counts = &mut task.step(StepId::Catalog).counts;
            counts.files = pack.kept.min(pack.total);
            counts.total_files = pack.total;
        }
        if pack.state != "preparing" {
            task.reason.clone_from(&pack.error);
            task.finish(TaskState::Failed, now);
        }
    }

    /// The modpack is ready and its installation is made: it waits for its turn.
    pub fn prepared(&self, pack: &str, instance: &InstanceFile, now: DateTime<Utc>) {
        let mut inner = self.change();
        let Some(task) = inner.running(&Follows::Preparing(pack.to_owned())) else {
            return;
        };
        task.follows = Follows::Queued(instance.id);
        task.describe(instance);
        task.plan();
        let step = task.step(StepId::Catalog);
        step.counts.files = step.counts.total_files;
        step.end(StepState::Done, now);
    }

    /// The player stopped waiting for the catalog, or took the entry away.
    pub fn not_prepared(&self, pack: &str, now: DateTime<Utc>) {
        if let Some(task) = self.change().running(&Follows::Preparing(pack.to_owned())) {
            task.finish(TaskState::Cancelled, now);
        }
    }

    /// The installation waiting for its turn was taken out of the queue.
    pub fn left_queue(&self, instance: InstanceId, now: DateTime<Utc>) {
        if let Some(task) = self.change().running(&Follows::Queued(instance)) {
            task.finish(TaskState::Cancelled, now);
        }
    }

    /// The installation's turn came, or it was about to wait for it, and it could not begin.
    pub fn not_started(&self, instance: InstanceId, error: &LauncherError, now: DateTime<Utc>) {
        if let Some(task) = self.change().running(&Follows::Queued(instance)) {
            task.finish(TaskState::Failed, now);
            task.error = Some(error.clone());
        }
    }

    /// Progress of an installation or a repair.
    pub fn progress(
        &self,
        update: &ProgressUpdate,
        instance: Option<&InstanceFile>,
        now: DateTime<Utc>,
    ) {
        let kind = match update.kind {
            OperationKind::Install => TaskKind::Install,
            OperationKind::Repair => TaskKind::Repair,
            _ => return,
        };
        let mut inner = self.change();
        let follows = Follows::Operation(update.operation_id.clone());
        if inner.running(&follows).is_none() {
            let queued = update.instance_id.map(Follows::Queued);
            match queued.and_then(|q| inner.running(&q)) {
                Some(task) => task.follows = follows.clone(),
                None => {
                    let task = inner.add(follows.clone(), kind, String::new(), now);
                    if let Some(instance) = instance {
                        task.describe(instance);
                    }
                    task.plan();
                }
            }
            // The first word comes before the operation knows of a modpack to put in.
            return;
        }
        let Some(task) = inner.running(&follows) else {
            return;
        };
        let current = task.current();
        let id = match update.phase {
            InstallState::PreparingPack => StepId::Catalog,
            InstallState::BackingUp => StepId::Backup,
            InstallState::DownloadingMods | InstallState::UnpackingPack => StepId::Mods,
            // The loader's installer downloads its own files.
            InstallState::CheckingFiles | InstallState::Downloading
                if current == Some(StepId::Loader) =>
            {
                StepId::Loader
            }
            InstallState::Resolving
            | InstallState::CheckingFiles
            | InstallState::Downloading
            | InstallState::ExtractingRuntime => StepId::Game,
            InstallState::PreparingLoader => StepId::Loader,
            InstallState::Finalizing
            | InstallState::CancelRequested
            | InstallState::AwaitingApproval => return,
        };
        if matches!(id, StepId::Catalog | StepId::Backup) {
            // A modpack goes in before the game.
            task.step(StepId::Mods);
        }
        task.begin(id, now);
        let step = task.step(id);
        let counts = Counts {
            files: update.verified_files,
            total_files: update.total_files.unwrap_or(0),
            bytes: update.downloaded_bytes,
            total_bytes: update.total_download_bytes.unwrap_or(0),
            bytes_per_second: update.bytes_per_second,
        };
        if step.phase != Some(update.phase) {
            // Java comes after Minecraft in the same step: what is there stays counted.
            if update.phase == InstallState::ExtractingRuntime {
                step.before = step.totals();
                step.before.bytes_per_second = None;
                step.counts = Counts::default();
            }
            step.phase = Some(update.phase);
            // The first word of a phase still carries the counts of the one before,
            // but for the catalog's, whose own come with each word.
            if update.phase != InstallState::PreparingPack {
                return;
            }
        }
        if update.phase == InstallState::UnpackingPack {
            // Files unpacked, not downloaded: the downloaded ones stay on show.
            return;
        }
        step.counts = counts;
    }

    /// Where the files of an operation's step are noted, while the step goes on.
    pub fn files(&self, operation_id: &str) -> Option<Arc<FileLog>> {
        let mut inner = self.0.lock().unwrap_or_else(PoisonError::into_inner);
        let task = inner.running(&Follows::Operation(operation_id.to_owned()))?;
        let id = task.current()?;
        Some(Arc::clone(&task.step(id).files))
    }

    /// The Java an installation runs on.
    pub fn java(&self, operation_id: &str, major: u16) {
        if let Some(task) = self
            .change()
            .running(&Follows::Operation(operation_id.to_owned()))
        {
            task.java = Some(major);
        }
    }

    /// The end of an installation or a repair.
    pub fn finished(&self, result: &OperationResult, instance: Option<&InstanceFile>) {
        let mut inner = self.change();
        let Some(task) = inner.running(&Follows::Operation(result.operation_id.clone())) else {
            return;
        };
        // A modpack's update may have changed the version and the loader.
        if let Some(instance) = instance {
            task.describe(instance);
        }
        task.finish(
            match result.outcome {
                Outcome::Succeeded => TaskState::Done,
                Outcome::Cancelled => TaskState::Cancelled,
                _ => TaskState::Failed,
            },
            result.finished_at,
        );
        if task.state == TaskState::Failed {
            task.error.clone_from(&result.error);
        }
        task.files = result.downloaded_files + result.reused_files;
        task.bytes = result.network_bytes;
    }

    /// A start of the player's game and how it goes; `errors` counts what the game has
    /// printed in all.
    pub fn run(&self, run: &RunSummary, instance: Option<&InstanceFile>, errors: u64) {
        // A crash search's runs are told by its own card.
        if run.kind != RunKind::Game || run.probe.is_some() {
            return;
        }
        let mut inner = self.change();
        let follows = Follows::Run(run.run_id.clone());
        if inner.running(&follows).is_none() {
            if run.ended_at.is_some() {
                return;
            }
            let task = inner.add(
                follows.clone(),
                TaskKind::Start,
                String::new(),
                run.started_at,
            );
            task.errors_before = errors;
            if let Some(instance) = instance {
                task.describe(instance);
            }
        }
        let Some(task) = inner.running(&follows) else {
            return;
        };
        let mut kept = run.clone();
        // The steps need neither the output nor the server.
        kept.output_tail = Vec::new();
        kept.server = None;
        task.run = Some(kept);
        if run.window_opened {
            task.opened_at.get_or_insert_with(Utc::now);
        }
        task.errors = errors.saturating_sub(task.errors_before);
    }

    /// The end of a start; its cause of a crash comes with it.
    pub fn run_ended(&self, run: &RunSummary, errors: u64) {
        self.run(run, None, errors);
        let mut inner = self.change();
        let Some(task) = inner.running(&Follows::Run(run.run_id.clone())) else {
            return;
        };
        let state = if run.diagnosis.is_some() || run.state == RunState::Failed {
            TaskState::Failed
        } else if run.state == RunState::Cancelled {
            TaskState::Cancelled
        } else {
            TaskState::Done
        };
        task.finish(state, run.ended_at.unwrap_or_else(Utc::now));
    }

    /// What a press on Cancel stops, for a task that can be stopped.
    pub fn cancels(&self, id: u64) -> Option<Cancels> {
        let inner = self.0.lock().unwrap_or_else(PoisonError::into_inner);
        let task = inner
            .tasks
            .iter()
            .find(|t| t.id == id && t.state == TaskState::Running)?;
        match &task.follows {
            Follows::Preparing(pack) => Some(Cancels::Preparing(pack.clone())),
            Follows::Queued(instance) => Some(Cancels::Queued(*instance)),
            Follows::Operation(operation) => Some(Cancels::Operation(operation.clone())),
            Follows::Run(_) => None,
        }
    }

    /// The tasks, newest first, or `None` when nothing changed since `after`.
    pub fn read(&self, after: Option<u64>, whole: Option<WholeStep>) -> Option<StepsPage> {
        let inner = self.0.lock().unwrap_or_else(PoisonError::into_inner);
        let revision = inner.revision();
        if after == Some(revision) {
            return None;
        }
        let step = |task: &Task, step: &Step| {
            let all = whole.is_some_and(|w| w.task == task.id && w.step == step.id);
            let (mut files, listed) = step.files.newest();
            if all {
                files = step.files.all();
            }
            StepView {
                id: step.id,
                state: step.state,
                started_at: step.started_at,
                ended_at: step.ended_at,
                counts: step.totals(),
                files,
                listed,
            }
        };
        let tasks = inner
            .tasks
            .iter()
            .rev()
            .map(|task| TaskView {
                id: task.id,
                kind: task.kind,
                instance_id: task.instance_id,
                name: task.name.clone(),
                version_id: task.version_id.clone(),
                loader: task.loader.clone(),
                state: task.state,
                started_at: task.started_at,
                ended_at: task.ended_at,
                java: task.java,
                steps: task.steps.iter().map(|s| step(task, s)).collect(),
                error: task.error.clone(),
                reason: task.reason.clone(),
                files: task.files,
                bytes: task.bytes,
                run: task.run.clone(),
                opened_at: task.opened_at,
                errors: task.errors,
            })
            .collect();
        Some(StepsPage { revision, tasks })
    }
}

/// See [`Steps::cancels`].
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Cancels {
    Preparing(String),
    Queued(InstanceId),
    Operation(String),
}

#[cfg(test)]
mod tests;
