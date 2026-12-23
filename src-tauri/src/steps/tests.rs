use chrono::Duration;

use super::*;
use crate::state::dto::RunState;
use crate::state::tests::game_run;
use crate::storage::reconcile::tests::summary;

fn forge() -> InstanceFile {
    let mut instance = summary(crate::storage::models::InstallationHealth::NotInstalled);
    instance.loader = Some(LoaderChoice {
        kind: LoaderKind::Forge,
        version: "1.21.1-52.1.0".into(),
    });
    instance
}

fn update(instance: &InstanceFile, phase: InstallState, files: (u64, u64)) -> ProgressUpdate {
    ProgressUpdate {
        operation_id: "op".into(),
        instance_id: Some(instance.id),
        kind: OperationKind::Install,
        phase,
        downloaded_bytes: files.0 * 10,
        total_download_bytes: Some(files.1 * 10),
        verified_files: files.0,
        total_files: Some(files.1),
        bytes_per_second: None,
        current_files: Vec::new(),
        approval: None,
    }
}

fn result(instance: &InstanceFile, outcome: Outcome, at: DateTime<Utc>) -> OperationResult {
    OperationResult {
        operation_id: "op".into(),
        instance_id: Some(instance.id),
        kind: OperationKind::Install,
        outcome,
        error: (outcome == Outcome::Failed).then(|| LauncherError::internal("Broken.")),
        finished_at: at,
        downloaded_files: 7,
        network_bytes: 70,
        reused_files: 3,
        pack: None,
    }
}

fn pack(state: &str, kept: u64) -> PreparingPackView {
    PreparingPackView {
        id: "pack".into(),
        version: "v".into(),
        title: "Pack".into(),
        display_name: "My pack".into(),
        kept,
        total: 9,
        state: state.into(),
        error: (state == "failed").then(|| "other".into()),
    }
}

fn newest(steps: &Steps) -> TaskView {
    steps.read(None, None).expect("tasks").tasks.remove(0)
}

fn shown(task: &TaskView) -> Vec<(StepId, StepState)> {
    task.steps.iter().map(|s| (s.id, s.state)).collect()
}

#[test]
fn a_modpack_is_one_task_from_the_catalog_to_the_loader() {
    use StepState::{Done, Later, Now};
    let steps = Steps::default();
    let t = Utc::now();
    let instance = forge();
    steps.preparing(&pack("preparing", 2), t);
    let task = newest(&steps);
    assert_eq!(task.name, "My pack");
    assert_eq!(
        (task.steps[0].counts.files, task.steps[0].counts.total_files),
        (2, 9)
    );
    assert_eq!(
        steps.cancels(task.id),
        Some(Cancels::Preparing("pack".into()))
    );

    steps.prepared("pack", &instance, t + Duration::seconds(5));
    // Taking the entry out of "Downloads" ends nothing: the pack is ready.
    steps.not_prepared("pack", t);
    assert_eq!(steps.cancels(task.id), Some(Cancels::Queued(instance.id)));

    let at = |s| t + Duration::seconds(s);
    let go =
        |phase, files, s| steps.progress(&update(&instance, phase, files), Some(&instance), at(s));
    go(InstallState::Resolving, (0, 0), 6);
    assert_eq!(
        shown(&newest(&steps)),
        [
            (StepId::Catalog, Done),
            (StepId::Mods, Later),
            (StepId::Game, Later),
            (StepId::Loader, Later)
        ]
    );
    go(InstallState::DownloadingMods, (0, 0), 7);
    go(InstallState::DownloadingMods, (4, 9), 8);
    let mods = &newest(&steps).steps[1];
    assert_eq!(
        (mods.state, mods.counts.files, mods.counts.bytes),
        (Now, 4, 40)
    );
    // The files unpacked are counted apart and never shown as downloaded.
    go(InstallState::UnpackingPack, (0, 1), 9);
    go(InstallState::UnpackingPack, (1, 1), 9);
    assert_eq!(newest(&steps).steps[1].counts.files, 4);

    // The first word of a phase still counts the one before.
    go(InstallState::Resolving, (1, 1), 10);
    go(InstallState::CheckingFiles, (1, 1), 11);
    assert_eq!(newest(&steps).steps[2].counts, Counts::default());
    go(InstallState::Downloading, (0, 100), 12);
    go(InstallState::Downloading, (100, 100), 13);
    steps.java("op", 21);
    // Java joins what Minecraft brought.
    go(InstallState::ExtractingRuntime, (100, 100), 14);
    go(InstallState::ExtractingRuntime, (1, 2), 15);
    let game = newest(&steps).steps[2].counts;
    assert_eq!((game.files, game.total_files), (101, 102));
    // The loader's installer downloads its own files.
    go(InstallState::PreparingLoader, (1, 2), 16);
    go(InstallState::Downloading, (1, 2), 17);
    go(InstallState::Finalizing, (1, 2), 18);
    let task = newest(&steps);
    assert_eq!(
        shown(&task),
        [
            (StepId::Catalog, Done),
            (StepId::Mods, Done),
            (StepId::Game, Done),
            (StepId::Loader, Now)
        ]
    );
    assert_eq!(task.steps[1].started_at, Some(at(7)));
    assert_eq!(task.steps[1].ended_at, Some(at(10)));

    steps.finished(
        &result(&instance, Outcome::Succeeded, at(20)),
        Some(&instance),
    );
    let page = steps.read(None, None).expect("tasks");
    assert_eq!(page.tasks.len(), 1);
    let task = &page.tasks[0];
    assert_eq!(
        (task.state, task.java, task.files, task.bytes),
        (TaskState::Done, Some(21), 10, 70)
    );
    assert_eq!(steps.cancels(task.id), None);
    // Nothing changed: nothing is sent.
    assert!(steps.read(Some(page.revision), None).is_none());
}

#[test]
fn what_failed_says_where_and_what_never_began_is_gone() {
    let steps = Steps::default();
    let t = Utc::now();
    let instance = forge();
    for phase in [InstallState::Resolving, InstallState::Resolving] {
        steps.progress(&update(&instance, phase, (0, 0)), Some(&instance), t);
    }
    steps.finished(&result(&instance, Outcome::Failed, t), Some(&instance));
    let task = newest(&steps);
    assert_eq!(shown(&task), [(StepId::Game, StepState::Failed)]);
    assert!(task.error.is_some());

    steps.preparing(&pack("preparing", 1), t);
    steps.preparing(&pack("failed", 1), t);
    let task = newest(&steps);
    assert_eq!(
        (task.state, task.reason.as_deref()),
        (TaskState::Failed, Some("other"))
    );
    steps.preparing(&pack("preparing", 1), t);
    steps.not_prepared("pack", t);
    assert_eq!(newest(&steps).state, TaskState::Cancelled);
}

#[test]
fn an_installation_taken_out_of_the_queue_is_cancelled() {
    let steps = Steps::default();
    let instance = forge();
    steps.preparing(&pack("preparing", 1), Utc::now());
    steps.prepared("pack", &instance, Utc::now());
    steps.left_queue(InstanceId::generate(), Utc::now());
    assert_eq!(newest(&steps).state, TaskState::Running);
    steps.left_queue(instance.id, Utc::now());
    assert_eq!(newest(&steps).state, TaskState::Cancelled);
}

#[test]
fn files_come_on_demand_and_stay_for_the_newest_tasks() {
    let steps = Steps::default();
    let t = Utc::now();
    let instance = forge();
    let install = |operation: &str| {
        let mut u = update(&instance, InstallState::Resolving, (0, 0));
        u.operation_id = operation.into();
        steps.progress(&u, Some(&instance), t);
        u.phase = InstallState::CheckingFiles;
        steps.progress(&u, Some(&instance), t);
        let log = steps.files(operation).expect("log");
        let before = steps.read(None, None).expect("tasks").revision;
        for i in 0..8 {
            let id = log.begin(&format!("{i}.jar"), 1);
            log.set(id, crate::download::files::FileState::Done);
        }
        assert!(steps.read(Some(before), None).is_some());
        let task = newest(&steps);
        assert_eq!((task.steps[0].files.len(), task.steps[0].listed), (5, 8));
        let whole = WholeStep {
            task: task.id,
            step: StepId::Game,
        };
        let page = steps.read(None, Some(whole)).expect("tasks");
        assert_eq!(page.tasks[0].steps[0].files.len(), 8);
        let mut r = result(&instance, Outcome::Succeeded, t);
        r.operation_id = operation.into();
        steps.finished(&r, None);
        assert!(steps.files(operation).is_none());
    };
    for i in 0..MAX_TASKS + 5 {
        install(&format!("op{i}"));
    }
    let tasks = steps.read(None, None).expect("tasks").tasks;
    assert_eq!(tasks.len(), MAX_TASKS);
    let listed: Vec<usize> = tasks.iter().map(|t| t.steps[0].listed).collect();
    assert_eq!(listed[..4], [8, 8, 8, 0]);
}

#[test]
fn a_start_carries_its_run_and_counts_its_own_errors() {
    let steps = Steps::default();
    let instance = forge();
    let mut run = game_run("run", Utc::now());
    steps.run(&run, Some(&instance), 5);
    let task = newest(&steps);
    assert_eq!((task.kind, task.errors), (TaskKind::Start, 0));
    assert_eq!(steps.cancels(task.id), None);
    let kept = task.run.expect("run");
    assert!(kept.output_tail.is_empty() && kept.server.is_none());

    run.state = RunState::Failed;
    run.ended_at = Some(Utc::now());
    steps.run_ended(&run, 8);
    let task = newest(&steps);
    assert_eq!((task.state, task.errors), (TaskState::Failed, 3));
    assert!(task.ended_at.is_some());

    // A crash search's run is none of the player's starts.
    let mut probe = game_run("probe", Utc::now());
    probe.probe = Some(crate::state::dto::ProbeRun::default());
    steps.run(&probe, None, 8);
    assert_eq!(steps.read(None, None).expect("tasks").tasks.len(), 1);
}

#[test]
fn a_waiting_installation_that_could_not_begin_says_why_and_the_revision_only_grows() {
    let steps = Steps::default();
    let instance = forge();
    steps.preparing(&pack("preparing", 1), Utc::now());
    steps.prepared("pack", &instance, Utc::now());
    let error = LauncherError::invalid_input("no");
    steps.not_started(instance.id, &error, Utc::now());
    let task = newest(&steps);
    assert_eq!(task.state, TaskState::Failed);
    assert_eq!(task.error, Some(error));

    // The task whose files changed most is pushed out by newer ones.
    let mut first = update(&instance, InstallState::Downloading, (0, 9));
    first.operation_id = "files".into();
    steps.progress(&first, Some(&instance), Utc::now());
    steps.progress(&first, Some(&instance), Utc::now());
    let files = steps.files("files").unwrap();
    for n in 0..50 {
        files.begin(&format!("{n}.jar"), 1);
    }
    let mut last = steps.read(None, None).unwrap().revision;
    for n in 0..MAX_TASKS + 2 {
        let mut next = update(&instance, InstallState::Downloading, (0, 9));
        next.operation_id = format!("op-{n}");
        steps.progress(&next, Some(&instance), Utc::now());
        let revision = steps.read(None, None).unwrap().revision;
        assert!(revision > last, "{revision} after {last}");
        last = revision;
    }
}
