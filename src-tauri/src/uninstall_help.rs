//! What the Windows uninstaller's "What happened?" asks of the launcher.
//!
//! Before its first question the uninstaller runs `launcher.exe --uninstall-look` once: one
//! line of JSON ([`Look`]) on standard output, before any window or plugin starts, with
//! what the launcher already knows. The last game and what ended it, how fast it drew and
//! what stopped the last sign-in. So an answer there is met with the thing itself ("Iris
//! needs a mod called Sodium"), not with another question. Nothing is written or sent.
//!
//! When the player takes the help, the uninstaller starts the launcher with
//! `--help-with <topic>`: a word of [`TOPICS`], never a link's (`site_link::help_in_args`).
//! Most topics only show the right place, as Fenek's "Show me" does: the way is
//! the `uninstall` list of `shared/help-guide.json`, signed by the update server. `crash`
//! opens the crash window, `crash-fix` presses its fix and plays, `smooth` turns "Smooth
//! play" on and plays: the player pressed exactly that on the uninstaller's button. The
//! fixes Fenek names there ([`FIXES`]) are pressed the same way.

use std::io::Write as _;
use std::path::PathBuf;

use chrono::{DateTime, Utc};
use crash_analyze::CrashAction;
use serde::{Deserialize, Serialize};
use tauri::{AppHandle, Manager, Runtime};

use crate::error::ErrorCode;
use crate::launch::crash::{CrashDiagnosis, DIAGNOSIS_FILE};
use crate::site_link::{INSTANCE, SiteLink};
use crate::state::AppState;
use crate::state::dto::{RunKind, RunState, RunSummary};
use crate::storage::models::InstanceFile;
use crate::storage::paths::DataRoot;

/// The argument that asks for the look (`crates/setup/src/uninstall.rs` `LOOK_ARG`).
pub const LOOK_ARG: &str = "--uninstall-look";
/// The argument before a topic (`crates/setup/src/uninstall.rs` `HELP_ARG`).
pub const HELP_ARG: &str = "--help-with";

pub const CRASH: &str = "crash";
const CRASH_FIX: &str = "crash-fix";
pub const SMOOTH: &str = "smooth";
/// The fixes Fenek names there, pressed in the crash window; the first two are
/// about a mod, whose ID stands after the topic.
pub const DISABLE_MOD: &str = "disable-mod";
pub const UPDATE_MOD: &str = "update-mod";
pub const MEMORY: &str = "memory";
pub const JAVA: &str = "java";
pub const REPAIR: &str = "repair";
pub const GRAPHICS: &str = "graphics";
pub const FIXES: [&str; 6] = [DISABLE_MOD, UPDATE_MOD, MEMORY, JAVA, REPAIR, GRAPHICS];
/// The last game once more, as it is.
pub const AGAIN: &str = "again";
/// Fenek's chat, which has its own way to open.
const FENEK: &str = "fenek";
/// Everything the uninstaller may ask for (`crates/setup/src/help.rs` names the same).
pub const TOPICS: &[&str] = &[
    CRASH,
    CRASH_FIX,
    SMOOTH,
    "nick",
    "account",
    "code",
    "mods",
    "play",
    "skin",
    FENEK,
    "friend-join",
    "friend-mods",
    "friend-invite",
    DISABLE_MOD,
    UPDATE_MOD,
    MEMORY,
    JAVA,
    REPAIR,
    GRAPHICS,
    AGAIN,
];

/// A sign-in's trouble older than this says little about why the launcher is removed.
const SIGN_IN_DAYS: i64 = 30;
/// Longer names and words are cut: the uninstaller draws them in one line.
const MAX_WORD: usize = 80;

/// The topic after [`HELP_ARG`], when it is one of the list, and the mod it is about.
pub fn topic_in_args(args: &[String]) -> Option<(&'static str, Option<String>)> {
    let at = args.iter().position(|a| a == HELP_ARG)?;
    let topic = args.get(at + 1)?;
    let topic = TOPICS.iter().find(|t| *t == topic).copied()?;
    if ![DISABLE_MOD, UPDATE_MOD].contains(&topic) {
        return Some((topic, None));
    }
    let about = args
        .get(at + 2)
        .filter(|id| crate::reports::help::mod_ok(id))?;
    Some((topic, Some(about.clone())))
}

/// The crash the interface opens the window of.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Asked {
    pub run_id: String,
    pub instance_id: String,
    /// The fix to press, the one the uninstaller's button named.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub fix: Option<CrashAction>,
}

/// The link of a topic with what the interface needs for it: the way to its place, the
/// crash window's run and fix, or the installation whose game starts.
pub fn ready<R: Runtime>(app: &AppHandle<R>, link: SiteLink) -> SiteLink {
    let Some(state) = app.try_state::<AppState>() else {
        return link;
    };
    prepared(&state, link)
}

pub(crate) fn prepared(state: &AppState, mut link: SiteLink) -> SiteLink {
    match link.slug.as_str() {
        CRASH | CRASH_FIX => {
            if let Some((instance, run)) =
                last_game(state).and_then(|last| Some((last.instance.id, last.run()?)))
            {
                let fix = run.diagnosis.as_ref().and_then(|d| Some(cure(d)?.0));
                let fix = fix.filter(|_| link.slug == CRASH_FIX);
                link.crash = Some(crash_window(state, instance, run, fix));
            }
            link
        }
        // A fix that does nothing here any more: the crash window alone.
        topic if FIXES.contains(&topic) => {
            if let Some(mut last) = last_game(state) {
                let fitted =
                    crate::uninstall_ask::fitted(state, &last, topic, link.about.as_deref());
                let fix = fitted.map(|(action, diagnosis)| {
                    last.diagnosis = Some(diagnosis);
                    action
                });
                let instance = last.instance.id;
                link.crash = last
                    .run()
                    .map(|run| crash_window(state, instance, run, fix));
            }
            link
        }
        AGAIN => {
            let Some(last) = last_game(state) else {
                return link;
            };
            link = SiteLink::new(INSTANCE, last.instance.id.to_string());
            link.start = true;
            link
        }
        SMOOTH => {
            let Some(last) = last_game(state) else {
                return link;
            };
            let smooth = last.instance.smooth.is_none();
            link = SiteLink::new(INSTANCE, last.instance.id.to_string());
            link.start = true;
            link.smooth = smooth;
            link
        }
        topic => {
            // A friend is asked into a world: without one the place is where it is made.
            let place = match topic {
                "friend-join" | "friend-invite" if !hosts_a_world(state) => "no-world",
                other => other,
            };
            link.way = crate::help_guide::uninstall_way(place);
            link
        }
    }
}

/// The crash window of `run`, which the launcher holds again, with the fix to press.
fn crash_window(
    state: &AppState,
    instance: crate::storage::paths::InstanceId,
    run: RunSummary,
    fix: Option<CrashAction>,
) -> Asked {
    let asked = Asked {
        run_id: run.run_id.clone(),
        instance_id: instance.to_string(),
        fix,
    };
    state.recall_run(run);
    asked
}

/// Whether this computer keeps a world made for friends.
fn hosts_a_world(state: &AppState) -> bool {
    state.data_root().is_some_and(|root| {
        std::fs::read_dir(root.worlds_dir())
            .into_iter()
            .flatten()
            .flatten()
            .any(|e| e.path().is_dir())
    })
}

/// The newest game started here, its installation still there.
pub(crate) struct LastGame {
    pub run: uuid::Uuid,
    at: DateTime<Utc>,
    pub instance: InstanceFile,
    pub diagnosis: Option<CrashDiagnosis>,
}

pub(crate) fn last_game(state: &AppState) -> Option<LastGame> {
    let root = state.data_root()?;
    let (run, id, at) = crate::launch::fingerprint::last_run(&root)?;
    let instance = state.instance(id)?;
    let diagnosis = kept_cause(&root.run_logs(run));
    Some(LastGame {
        run,
        at,
        instance,
        diagnosis,
    })
}

/// The cause the launcher kept with a run's output (`launch::service`).
fn kept_cause(logs: &std::path::Path) -> Option<CrashDiagnosis> {
    #[derive(Deserialize)]
    struct Kept {
        diagnosis: CrashDiagnosis,
    }
    let text = crate::reports::read_text(&logs.join(DIAGNOSIS_FILE))?;
    serde_json::from_str::<Kept>(&text)
        .ok()
        .map(|k| k.diagnosis)
}

impl LastGame {
    /// The run as the launcher held it before it was closed, for its crash window: the
    /// cause is kept on the disk, the run itself is not.
    fn run(self) -> Option<RunSummary> {
        Some(RunSummary {
            run_id: self.run.to_string(),
            kind: RunKind::Game,
            instance_id: Some(self.instance.id),
            state: RunState::Failed,
            started_at: self.at,
            ended_at: Some(self.at),
            exit_code: None,
            duration_ms: None,
            drain_timed_out: false,
            output_tail: Vec::new(),
            output_lines_dropped: 0,
            error: None,
            logging_degraded: false,
            signal: None,
            diagnosis: Some(self.diagnosis?),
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
        })
    }
}

/// What the uninstaller may offer for a crash: one press, and the game starts.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Cure {
    /// `add`, `update`, `disable`, `memory`, `java`, `graphics` or `repair`.
    pub kind: &'static str,
    /// The mod it is about.
    #[serde(skip_serializing_if = "String::is_empty")]
    #[serde(rename = "mod")]
    pub about: String,
    /// `add`: the mod that is missing.
    #[serde(skip_serializing_if = "String::is_empty")]
    pub needs: String,
}

/// The first fix of the crash window that needs nothing but the press, with its words.
/// `None` for a cause whose way out is a place to look at or a choice to make.
fn cure(diagnosis: &CrashDiagnosis) -> Option<(CrashAction, Cure)> {
    let word = |key: &str| {
        let text = diagnosis.details.get(key).map_or("", String::as_str);
        word(text)
    };
    let fix = &diagnosis.fix;
    let named = |kind: &'static str| Cure {
        kind,
        about: word("mod"),
        needs: String::new(),
    };
    let plain = |kind: &'static str| Cure {
        kind,
        ..Cure::default()
    };
    diagnosis.actions.iter().find_map(|action| {
        let found = match action {
            CrashAction::UpdateMod => {
                let needs = word("dependency");
                if diagnosis.kind == crash_analyze::CrashKind::MissingDependency {
                    let about = word("mod");
                    (!needs.is_empty() && !about.is_empty()).then_some(Cure {
                        kind: "add",
                        about,
                        needs,
                    })
                } else {
                    let mut cure = named("update");
                    // The mod another one wants in another version is what is updated.
                    if diagnosis.kind == crash_analyze::CrashKind::WrongDependencyVersion {
                        cure.about = needs;
                    }
                    (!cure.about.is_empty()).then_some(cure)
                }
            }
            CrashAction::DisableMod => {
                let cure = named("disable");
                (fix.disable.is_some() && !cure.about.is_empty()).then_some(cure)
            }
            CrashAction::RaiseMemory => fix.memory_mib.map(|_| plain("memory")),
            CrashAction::InstallJava => fix.java_major.map(|_| plain("java")),
            CrashAction::SwitchGraphics => fix.graphics.map(|_| plain("graphics")),
            CrashAction::CompatMode => fix.compat.map(|_| plain("graphics")),
            CrashAction::Repair => Some(plain("repair")),
            _ => None,
        };
        found.map(|cure| (*action, cure))
    })
}

/// A name in one short line, without control characters.
fn word(text: &str) -> String {
    text.split_whitespace()
        .collect::<Vec<_>>()
        .join(" ")
        .chars()
        .filter(|c| !c.is_control())
        .take(MAX_WORD)
        .collect()
}

/// The answer, one line of JSON.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Look {
    pub game: Option<Game>,
    /// What stopped the last sign-in, while no account is saved: `not_bought`, or
    /// `unfinished` for one that was cut off; empty when nothing did.
    pub sign_in: &'static str,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Game {
    pub name: String,
    pub version: String,
    /// The loader's kind; empty without one.
    pub loader: String,
    pub at: DateTime<Utc>,
    /// It ended with a cause the launcher keeps.
    pub crashed: bool,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub cure: Option<Cure>,
    /// Frames a second in the last counted game.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub fps: Option<u32>,
    /// "Smooth play" is on.
    pub smooth: bool,
}

/// What the launcher behind `state` knows.
pub fn look(state: &AppState, now: DateTime<Utc>) -> Look {
    let Some(root) = state.data_root() else {
        return Look::default();
    };
    Look {
        game: last_game(state).map(|last| Game {
            name: word(&last.instance.display_name),
            version: word(&last.instance.version_id),
            loader: last
                .instance
                .loader
                .as_ref()
                .map(|l| crate::console::name(&l.kind))
                .unwrap_or_default(),
            at: last.at,
            crashed: last.diagnosis.is_some(),
            cure: last.diagnosis.as_ref().and_then(|d| Some(cure(d)?.1)),
            fps: last.instance.frames.as_ref().map(|f| f.fps),
            smooth: last.instance.smooth.is_some(),
        }),
        sign_in: if state.accounts_file().accounts.is_empty() {
            crate::storage::document::peek::<SignInProblem>(&sign_in_file(&root), None)
                .filter(|p| (0..=SIGN_IN_DAYS).contains(&(now - p.at).num_days()))
                .map_or("", |p| sign_in_word(p.code))
        } else {
            ""
        },
    }
}

/// The last sign-in that failed: only the launcher's own code of it and the time.
#[derive(Debug, Serialize, Deserialize)]
struct SignInProblem {
    code: ErrorCode,
    at: DateTime<Utc>,
}

fn sign_in_file(root: &DataRoot) -> PathBuf {
    root.path().join("sign-in-problem.json")
}

/// Keeps what stopped a sign-in, over the one before it.
pub fn keep_sign_in_problem(root: &DataRoot, code: ErrorCode) {
    let problem = SignInProblem {
        code,
        at: Utc::now(),
    };
    if let Ok(json) = serde_json::to_vec(&problem) {
        let _ = crate::storage::atomic::write(&sign_in_file(root), &json);
    }
}

fn sign_in_word(code: ErrorCode) -> &'static str {
    match code {
        ErrorCode::NoGameAccess => "not_bought",
        ErrorCode::AuthTimeout | ErrorCode::AuthStateMismatch => "unfinished",
        _ => "",
    }
}

/// `launcher --uninstall-look`: writes the answer as one line and says to stop. `None` for
/// any other command line, which starts the launcher as usual.
pub fn from_command_line(args: &[String]) -> Option<i32> {
    match args {
        [_, arg] if arg == LOOK_ARG => {}
        _ => return None,
    }
    let Ok(state) = crate::reports::uninstall::observed() else {
        return Some(1);
    };
    let line = serde_json::to_string(&look(&state, Utc::now())).unwrap_or_default();
    let _ = writeln!(std::io::stdout(), "{line}");
    Some(0)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::launch::crash::CrashFix;
    use crash_analyze::CrashKind;

    fn args(list: &[&str]) -> Vec<String> {
        list.iter().map(|s| (*s).to_owned()).collect()
    }

    #[test]
    fn only_a_listed_topic_is_taken() {
        for topic in TOPICS {
            let about = [DISABLE_MOD, UPDATE_MOD].contains(topic);
            assert_eq!(
                topic_in_args(&args(&["launcher", HELP_ARG, topic, "sodium"])),
                Some((*topic, about.then(|| "sodium".to_owned())))
            );
            let alone = topic_in_args(&args(&["launcher", HELP_ARG, topic]));
            assert_eq!(alone.is_none(), about, "{topic}");
        }
        for list in [
            &["launcher"][..],
            &["launcher", HELP_ARG],
            &["launcher", HELP_ARG, "delete"],
            &["launcher", "crash"],
            &["launcher", HELP_ARG, DISABLE_MOD, "--instance"],
            &["launcher", HELP_ARG, DISABLE_MOD, "../x"],
        ] {
            assert_eq!(topic_in_args(&args(list)), None, "{list:?}");
        }
    }

    #[test]
    fn a_link_never_asks_for_help() {
        let list = args(&["launcher", HELP_ARG, "crash-fix", "fenek://open/mods"]);
        assert_eq!(crate::site_link::help_in_args(&list), None);
        for link in ["fenek://help/crash-fix", "fenek://help/nick"] {
            assert_eq!(crate::site_link::parse(link), None, "{link}");
        }
    }

    #[test]
    fn every_place_has_a_way() {
        for topic in TOPICS {
            let acts =
                [CRASH, CRASH_FIX, SMOOTH, FENEK, AGAIN].contains(topic) || FIXES.contains(topic);
            let way = crate::help_guide::uninstall_way(topic);
            assert_eq!(way.is_some(), !acts, "{topic}");
        }
        assert!(crate::help_guide::uninstall_way("no-world").is_some());
    }

    fn crash(
        kind: CrashKind,
        details: &[(&str, &str)],
        actions: Vec<CrashAction>,
    ) -> CrashDiagnosis {
        CrashDiagnosis {
            kind,
            details: details
                .iter()
                .map(|(k, v)| ((*k).to_owned(), (*v).to_owned()))
                .collect(),
            evidence: Vec::new(),
            suspects: Vec::new(),
            report: None,
            actions,
            notes: Vec::new(),
            signature: String::new(),
            fix: CrashFix::default(),
            ours: false,
            skins_fault: None,
            skins_eased: None,
            changes: None,
            in_world: None,
        }
    }

    /// The file as the launch writes it, which is not one of the launcher's documents.
    #[test]
    fn the_kept_cause_is_read() {
        let logs = tempfile::tempdir().unwrap();
        assert_eq!(kept_cause(logs.path()), None);
        let kept = crash(CrashKind::OutOfMemory, &[], vec![CrashAction::Repair]);
        let file = logs.path().join(DIAGNOSIS_FILE);
        let text = serde_json::json!({ "analyzerVersion": 1, "diagnosis": kept }).to_string();
        std::fs::write(&file, &text[..text.len() / 2]).unwrap();
        assert_eq!(kept_cause(logs.path()), None);
        std::fs::write(&file, text).unwrap();
        assert_eq!(kept_cause(logs.path()), Some(kept));
    }

    #[test]
    fn a_cure_is_the_first_fix_that_needs_only_the_press() {
        let missing = crash(
            CrashKind::MissingDependency,
            &[("mod", "Iris"), ("dependency", "Sodium\n x")],
            vec![CrashAction::UpdateMod, CrashAction::OpenMods],
        );
        let (action, found) = cure(&missing).unwrap();
        assert_eq!(action, CrashAction::UpdateMod);
        assert_eq!(
            (found.kind, found.about.as_str(), found.needs.as_str()),
            ("add", "Iris", "Sodium x")
        );
        // The mod to update is the one another mod wants in another version.
        let update = vec![CrashAction::UpdateMod];
        let names = [("mod", "Iris"), ("dependency", "Sodium")];
        for (kind, about) in [
            (CrashKind::WrongDependencyVersion, "Sodium"),
            (CrashKind::ModForOtherLoader, "Iris"),
        ] {
            let found = cure(&crash(kind, &names, update.clone())).unwrap().1;
            assert_eq!((found.kind, found.about.as_str()), ("update", about));
        }
        // Without its value a fix is no fix, so the next one is taken.
        let mut memory = crash(
            CrashKind::OutOfMemory,
            &[],
            vec![CrashAction::RaiseMemory, CrashAction::MemorySettings],
        );
        assert_eq!(cure(&memory), None);
        memory.fix.memory_mib = Some(4096);
        assert_eq!(cure(&memory).unwrap().1.kind, "memory");
        // The sandbox goes off only by a press on the launcher's own button.
        let sandbox = crash(
            CrashKind::Unknown,
            &[],
            vec![CrashAction::WithoutSandbox, CrashAction::OpenGameFolder],
        );
        assert_eq!(cure(&sandbox), None);
    }
}
