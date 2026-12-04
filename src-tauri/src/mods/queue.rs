//! The background queue of content work on existing installations: mods
//! added from the catalog, maps added as worlds, "Update all", a mood's update and a
//! new block of a mood, and a favourites folder's fitting versions.
//! One job runs at a time, first in first out, beside the queue of installs and
//! repairs (`install::service`); the dialogs that start a job close at once and
//! "Downloads" shows the queue.
//!
//! This module keeps the order and the cancel tokens; `commands::mods_enqueue_content`
//! adds jobs and `commands::run_content_queue` carries them out.

use std::collections::VecDeque;
use std::sync::Mutex;

use serde::{Deserialize, Serialize};

use crate::download::CancelToken;
use crate::error::{LauncherError, LauncherResult};
use crate::storage::paths::InstanceId;

/// Jobs waiting at most; one more is refused rather than kept without bound.
pub const MAX_WAITING: usize = 64;
/// Files one "Update all" job takes at most.
pub const MAX_STEPS: usize = 500;
/// The longest catalog version id or file path a job keeps.
const MAX_TEXT: usize = 1024;

/// A newer version for one file of an installation, as "Update all" takes it.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct UpdateStep {
    /// The file now, relative to the game folder.
    pub path: String,
    pub to_version_id: String,
}

/// What one job does to its installation.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "snake_case", deny_unknown_fields)]
pub enum ContentWork {
    /// A catalog version (and what it needs) put in, or a file replaced by it.
    Mods {
        version: String,
        #[serde(default)]
        world: Option<String>,
        #[serde(default)]
        replaces: Option<String>,
        #[serde(default)]
        without_copy: bool,
    },
    /// A map from the catalog added as a new world.
    World { version: String },
    /// Every listed file updated, one after another; one that cannot go is counted.
    UpdateAll { steps: Vec<UpdateStep> },
    /// A mood's set updated as a pack's update.
    MoodUpdate {
        #[serde(default)]
        without_copy: bool,
    },
    /// A new block of the installation's own mood put in.
    MoodAdd {
        block: String,
        #[serde(default)]
        without_copy: bool,
    },
    /// A favourites folder's fitting versions put in ("Install the fitting ones");
    ///the job keeps the files for "Take out what went in".
    FavInstall {
        picks: Vec<crate::mods::favs::FavPick>,
    },
}

impl ContentWork {
    /// The kind as the interface names it.
    pub fn kind(&self) -> &'static str {
        match self {
            Self::Mods { .. } => "mods",
            Self::World { .. } => "world",
            Self::UpdateAll { .. } => "update_all",
            Self::MoodUpdate { .. } => "mood_update",
            Self::MoodAdd { .. } => "mood_add",
            Self::FavInstall { .. } => "fav_install",
        }
    }

    /// Refuses empty, overlong or unbounded work before it is queued.
    pub fn check(&self) -> LauncherResult<()> {
        let text = |s: &str| {
            if s.is_empty() || s.len() > MAX_TEXT || s.chars().any(char::is_control) {
                Err(LauncherError::invalid_input(
                    "This content cannot be added.",
                ))
            } else {
                Ok(())
            }
        };
        match self {
            Self::Mods {
                version,
                world,
                replaces,
                ..
            } => {
                text(version)?;
                world.as_deref().map_or(Ok(()), text)?;
                replaces.as_deref().map_or(Ok(()), text)
            }
            Self::World { version } => text(version),
            Self::UpdateAll { steps } => {
                if steps.is_empty() || steps.len() > MAX_STEPS {
                    return Err(LauncherError::invalid_input("There is nothing to update."));
                }
                steps.iter().try_for_each(|s| {
                    text(&s.path)?;
                    text(&s.to_version_id)
                })
            }
            Self::MoodUpdate { .. } => Ok(()),
            Self::MoodAdd { block, .. } => text(block),
            Self::FavInstall { picks } => {
                if picks.is_empty() || picks.len() > crate::mods::favs::MAX_INSTALL {
                    return Err(LauncherError::invalid_input(
                        "These versions can’t be installed.",
                    ));
                }
                picks.iter().try_for_each(|p| {
                    text(&p.project_id)?;
                    text(&p.version_id)?;
                    text(&p.title)
                })
            }
        }
    }

    /// The same work going on without the copy of the worlds.
    pub fn without_copy(&self) -> Option<Self> {
        match self {
            Self::Mods {
                version,
                world,
                replaces,
                ..
            } => Some(Self::Mods {
                version: version.clone(),
                world: world.clone(),
                replaces: replaces.clone(),
                without_copy: true,
            }),
            Self::MoodUpdate { .. } => Some(Self::MoodUpdate { without_copy: true }),
            Self::MoodAdd { block, .. } => Some(Self::MoodAdd {
                block: block.clone(),
                without_copy: true,
            }),
            Self::World { .. } | Self::UpdateAll { .. } | Self::FavInstall { .. } => None,
        }
    }
}

/// One job: its id in the interface, its installation, what it does and the
/// token that stops it.
#[derive(Debug, Clone)]
pub struct ContentJob {
    pub id: String,
    pub instance_id: InstanceId,
    pub title: String,
    pub work: ContentWork,
    pub cancel: CancelToken,
}

/// What [`ContentQueue::cancel`] did.
#[derive(Debug, PartialEq, Eq)]
pub enum Cancelled {
    /// It was waiting and is out of the queue.
    Waiting,
    /// It runs; its token is cancelled and it stops at its next check.
    Running,
    /// No such job waits or runs.
    Unknown,
}

#[derive(Default)]
struct Inner {
    waiting: VecDeque<ContentJob>,
    running: Option<ContentJob>,
    /// A worker task carries out the queue now.
    worker: bool,
}

/// The queue: waiting jobs in order, the one running and whether a worker runs.
#[derive(Default)]
pub struct ContentQueue {
    inner: Mutex<Inner>,
}

impl ContentQueue {
    fn lock(&self) -> std::sync::MutexGuard<'_, Inner> {
        self.inner
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner)
    }

    /// Adds a job at the end. `Ok(true)` when no worker runs, so the caller
    /// starts one.
    pub fn push(&self, job: ContentJob) -> LauncherResult<bool> {
        job.work.check()?;
        let mut inner = self.lock();
        if inner.waiting.len() >= MAX_WAITING {
            return Err(LauncherError::invalid_input(
                "Too much is waiting in Downloads. Wait for some of it to finish.",
            ));
        }
        inner.waiting.push_back(job);
        let start = !inner.worker;
        inner.worker = true;
        Ok(start)
    }

    /// Takes the first waiting job and marks it running. `None` when nothing
    /// waits: the worker stops, and the next [`Self::push`] starts another.
    pub fn next(&self) -> Option<ContentJob> {
        let mut inner = self.lock();
        let job = inner.waiting.pop_front();
        inner.running.clone_from(&job);
        if job.is_none() {
            inner.worker = false;
        }
        job
    }

    /// The running job is over.
    pub fn finish(&self, id: &str) {
        let mut inner = self.lock();
        if inner.running.as_ref().is_some_and(|j| j.id == id) {
            inner.running = None;
        }
    }

    /// Stops a job: a waiting one leaves the queue, a running one is cancelled.
    pub fn cancel(&self, id: &str) -> Cancelled {
        let mut inner = self.lock();
        if let Some(at) = inner.waiting.iter().position(|j| j.id == id) {
            inner.waiting.remove(at);
            return Cancelled::Waiting;
        }
        match &inner.running {
            Some(job) if job.id == id => {
                job.cancel.cancel();
                Cancelled::Running
            }
            _ => Cancelled::Unknown,
        }
    }

    /// Whether a job for `instance` waits or runs.
    pub fn holds(&self, instance: InstanceId) -> bool {
        let inner = self.lock();
        inner
            .running
            .as_ref()
            .is_some_and(|j| j.instance_id == instance)
            || inner.waiting.iter().any(|j| j.instance_id == instance)
    }

    /// The ids of the waiting jobs, first first.
    #[cfg(test)]
    fn waiting(&self) -> Vec<String> {
        self.lock().waiting.iter().map(|j| j.id.clone()).collect()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn job(id: &str, instance: InstanceId) -> ContentJob {
        ContentJob {
            id: id.into(),
            instance_id: instance,
            title: "Sodium".into(),
            work: ContentWork::World {
                version: "v1".into(),
            },
            cancel: CancelToken::new(),
        }
    }

    #[test]
    fn jobs_run_first_in_first_out_and_one_worker_starts() {
        let queue = ContentQueue::default();
        let a = InstanceId::generate();
        assert!(
            queue.push(job("1", a)).unwrap(),
            "the first push starts a worker"
        );
        assert!(!queue.push(job("2", a)).unwrap(), "a worker already runs");
        assert!(!queue.push(job("3", a)).unwrap());
        assert_eq!(queue.next().unwrap().id, "1");
        assert!(queue.holds(a));
        queue.finish("1");
        assert_eq!(queue.next().unwrap().id, "2");
        queue.finish("2");
        assert_eq!(queue.next().unwrap().id, "3");
        queue.finish("3");
        assert!(queue.next().is_none());
        assert!(!queue.holds(a));
        assert!(
            queue.push(job("4", a)).unwrap(),
            "an idle queue starts a new worker"
        );
    }

    #[test]
    fn a_waiting_job_leaves_and_a_running_one_is_cancelled() {
        let queue = ContentQueue::default();
        let a = InstanceId::generate();
        queue.push(job("1", a)).unwrap();
        queue.push(job("2", a)).unwrap();
        queue.push(job("3", a)).unwrap();
        let running = queue.next().unwrap();
        assert_eq!(queue.cancel("2"), Cancelled::Waiting);
        assert_eq!(queue.waiting(), vec!["3".to_owned()]);
        assert!(!running.cancel.is_cancelled());
        assert_eq!(queue.cancel("1"), Cancelled::Running);
        assert!(running.cancel.is_cancelled());
        assert_eq!(queue.cancel("nope"), Cancelled::Unknown);
        queue.finish("1");
        assert_eq!(queue.cancel("1"), Cancelled::Unknown);
    }

    #[test]
    fn the_queue_is_bounded_and_junk_work_is_refused() {
        let queue = ContentQueue::default();
        let a = InstanceId::generate();
        for n in 0..MAX_WAITING {
            queue.push(job(&n.to_string(), a)).unwrap();
        }
        assert!(queue.push(job("one more", a)).is_err());

        let refused = |work: ContentWork| {
            let queue = ContentQueue::default();
            let mut j = job("x", a);
            j.work = work;
            queue.push(j).is_err()
        };
        assert!(refused(ContentWork::World {
            version: String::new()
        }));
        assert!(refused(ContentWork::World {
            version: "a\nb".into()
        }));
        assert!(refused(ContentWork::World {
            version: "v".repeat(MAX_TEXT + 1)
        }));
        assert!(refused(ContentWork::UpdateAll { steps: Vec::new() }));
        let step = UpdateStep {
            path: "mods/a.jar".into(),
            to_version_id: "v2".into(),
        };
        assert!(refused(ContentWork::UpdateAll {
            steps: vec![step.clone(); MAX_STEPS + 1]
        }));
        assert!(refused(ContentWork::Mods {
            version: "v".into(),
            world: None,
            replaces: Some(String::new()),
            without_copy: false,
        }));
        assert!(!refused(ContentWork::UpdateAll { steps: vec![step] }));
        let pick = crate::mods::favs::FavPick {
            project_id: "AANobbMI".into(),
            version_id: "v1".into(),
            title: "Sodium".into(),
        };
        assert!(refused(ContentWork::FavInstall { picks: Vec::new() }));
        assert!(refused(ContentWork::FavInstall {
            picks: vec![pick.clone(); crate::mods::favs::MAX_INSTALL + 1]
        }));
        assert!(refused(ContentWork::FavInstall {
            picks: vec![crate::mods::favs::FavPick {
                title: "a\u{7}b".into(),
                ..pick.clone()
            }]
        }));
        assert!(!refused(ContentWork::FavInstall { picks: vec![pick] }));
        assert!(!refused(ContentWork::MoodUpdate {
            without_copy: false
        }));
        assert!(refused(ContentWork::MoodAdd {
            block: String::new(),
            without_copy: false
        }));
    }

    #[test]
    fn only_work_that_copies_can_go_on_without_the_copy() {
        let mods = ContentWork::Mods {
            version: "v".into(),
            world: None,
            replaces: Some("mods/a.jar".into()),
            without_copy: false,
        };
        assert_eq!(
            mods.without_copy(),
            Some(ContentWork::Mods {
                version: "v".into(),
                world: None,
                replaces: Some("mods/a.jar".into()),
                without_copy: true,
            })
        );
        assert_eq!(
            ContentWork::MoodUpdate {
                without_copy: false
            }
            .without_copy(),
            Some(ContentWork::MoodUpdate { without_copy: true })
        );
        assert_eq!(
            ContentWork::World {
                version: "v".into()
            }
            .without_copy(),
            None
        );
    }

    #[test]
    fn work_reads_from_the_interface_and_refuses_unknown_fields() {
        let work: ContentWork = serde_json::from_str(
            r#"{"kind":"update_all","steps":[{"path":"mods/a.jar","toVersionId":"v2"}]}"#,
        )
        .unwrap();
        assert_eq!(work.kind(), "update_all");
        assert!(
            serde_json::from_str::<ContentWork>(r#"{"kind":"world","version":"v","x":1}"#).is_err()
        );
        assert!(serde_json::from_str::<ContentWork>(r#"{"kind":"shell","version":"v"}"#).is_err());
    }
}
