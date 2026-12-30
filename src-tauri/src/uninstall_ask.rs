//! "Ask Fenek" in the Windows uninstaller's window.
//!
//! When the player presses it, the uninstaller runs `launcher.exe --uninstall-ask` once
//! and writes what they typed on its standard input. The launcher puts the question
//! together the way the crash window does ([`crate::reports::help`]): the last game's
//! errors, scrubbed on this computer, its mods, how it ran, what stopped the last sign-in.
//! It asks the crash service and prints one line of JSON ([`Said`]) with Fenek's words and
//! the button that fits, only one that works here ([`fitted`]). Of all this only the crash
//! service's list of known fixes is kept on the disk, as the crash window keeps it.
//!
//! The button starts the launcher with `--help-with <topic>`, as every other one there
//! does ([`crate::uninstall_help`]); `disable-mod` and `update-mod` take the mod's ID after
//! it. A fix of a crash is pressed in the crash window, where the player sees it done.

use std::collections::BTreeSet;
use std::io::{Read as _, Write as _};

use crash_analyze::{CrashAction, CrashKind};
use serde::{Deserialize, Serialize};
use serde_json::Value;

use crate::error::ErrorCode;
use crate::launch::crash::CrashDiagnosis;
use crate::reports::help::{self, Question, Step};
use crate::state::AppState;
use crate::uninstall_help::{self as topics, LastGame};

/// The argument that asks it (`crates/setup/src/help.rs` `ASK_ARG`).
pub const ASK_ARG: &str = "--uninstall-ask";
/// What the uninstaller may write at most, and of the player's words, in characters.
const MAX_ASKED: u64 = 8 * 1024;
const MAX_WORDS: usize = 300;
/// Memory is raised by this much at least, in whole halves of a GiB.
const RAISE_MIB: u32 = 1024;
const STEP_MIB: u32 = 512;

/// What the uninstaller asks.
#[derive(Debug, Clone, Default, PartialEq, Eq, Deserialize)]
#[serde(deny_unknown_fields)]
struct Asked {
    /// The window's language.
    lang: String,
    /// What the player typed; empty when they only pressed the button.
    words: String,
}

/// What a leaving player adds to a question (`services/crash/src/help.rs` `Leaving`).
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize)]
pub struct Leaving {
    pub words: String,
    /// How the last game went: `crash`, `fine` or `never`.
    pub last: &'static str,
    pub fps: u32,
    /// Megabytes the game may use.
    pub memory: u32,
    /// What stopped the last sign-in.
    pub sign_in: &'static str,
    /// The log's complaints besides the errors.
    pub notes: String,
}

/// The answer for the uninstaller, one line of JSON.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Said {
    /// `answer`, `unseen` when Fenek has nothing to say, `offline`, or `busy`.
    pub outcome: &'static str,
    #[serde(skip_serializing_if = "String::is_empty")]
    pub cause: String,
    /// The topic of the button, one of `uninstall_help::TOPICS`; empty without one.
    #[serde(skip_serializing_if = "String::is_empty")]
    pub button: String,
    /// The mod the button is about: its ID, and its name as the player knows it.
    #[serde(rename = "mod", skip_serializing_if = "String::is_empty")]
    pub about: String,
    #[serde(skip_serializing_if = "String::is_empty")]
    pub name: String,
}

impl Said {
    fn only(outcome: &'static str) -> Self {
        Self {
            outcome,
            ..Self::default()
        }
    }
}

/// The service's word for a button (`services/crash/src/help_text.rs` `LEAVING_ACTIONS`)
/// and the topic it opens.
const BUTTONS: [(&str, &str); 16] = [
    ("disable_mod", topics::DISABLE_MOD),
    ("update_mod", topics::UPDATE_MOD),
    ("mods", "mods"),
    ("memory", topics::MEMORY),
    ("java", topics::JAVA),
    ("repair", topics::REPAIR),
    ("graphics", topics::GRAPHICS),
    ("smooth", topics::SMOOTH),
    ("nick", "nick"),
    ("code", "code"),
    ("account", "account"),
    ("skin", "skin"),
    ("friend_join", "friend-join"),
    ("friend_mods", "friend-mods"),
    ("friend_invite", "friend-invite"),
    ("play", topics::AGAIN),
];

/// The service's answer, read as strictly as the crash window reads its own.
#[derive(Debug, Clone, PartialEq, Eq)]
enum Heard {
    Answer {
        cause: String,
        button: &'static str,
        about: String,
    },
    /// The owner's known solution of this crash.
    Known,
    Unseen,
    Busy,
}

fn read_answer(status: u16, body: &[u8], ids: &BTreeSet<String>, signed_in: bool) -> Step<Heard> {
    let value: Value = if body.len() <= help::MAX_ANSWER {
        serde_json::from_slice(body).unwrap_or(Value::Null)
    } else {
        Value::Null
    };
    match status {
        200 => {}
        428 => return Step::Work,
        401 if signed_in => return Step::Token,
        422 => return Step::Done(Heard::Unseen),
        _ => return Step::Done(Heard::Busy),
    }
    let text = |key: &str| value[key].as_str().unwrap_or_default();
    match text("outcome") {
        "answer" => {}
        "known" => return Step::Done(Heard::Known),
        _ => return Step::Done(Heard::Unseen),
    }
    let (cause, action, about) = (text("cause"), text("action"), text("mod"));
    let sure = text("confidence");
    if !help::cause_ok(cause) || !help::CONFIDENCES.contains(&sure) {
        return Step::Done(Heard::Unseen);
    }
    // A guess gets no button.
    let button = BUTTONS
        .iter()
        .find(|(word, _)| *word == action && sure != "low")
        .map_or("", |(_, topic)| topic);
    Step::Done(Heard::Answer {
        cause: cause.to_owned(),
        button,
        about: ids.get(about).cloned().unwrap_or_default(),
    })
}

/// The question about the last game, or about none.
fn compose(state: &AppState, asked: &Asked) -> (Question, Option<LastGame>) {
    let last = topics::last_game(state);
    let look = topics::look(state, chrono::Utc::now());
    let mut question = Question {
        schema: help::SCHEMA,
        lang: crate::i18n::tag(&asked.lang).to_owned(),
        kind: "unknown".to_owned(),
        signature: String::new(),
        log: String::new(),
        mods: Vec::new(),
        loader: String::new(),
        game: String::new(),
        leaving: None,
    };
    let mut leaving = Leaving {
        words: words(&asked.words),
        last: "never",
        sign_in: look.sign_in,
        ..Leaving::default()
    };
    if let (Some(root), Some(last)) = (state.data_root(), &last) {
        let home = crate::reports::uninstall::dirs_home();
        let cx = crate::reports::scrub_context(state, &root, home.as_deref());
        let logs = root.run_logs(last.run);
        question.log = help::log_of(&logs, &cx);
        question.game = last.instance.version_id.chars().take(40).collect();
        if let Some(loader) = &last.instance.loader {
            question.loader = crate::console::name(&loader.kind);
            question.mods = help::mods_of(&root, last.instance.id);
        }
        leaving.last = "fine";
        leaving.fps = last.instance.frames.as_ref().map_or(0, |f| f.fps);
        leaving.memory = state.heap_for_launch(&last.instance);
        let mut notes = help::notes_of(&logs, &cx);
        if let Some(d) = &last.diagnosis {
            leaving.last = "crash";
            question.kind = word_of(d.kind);
            question.signature = d.signature.clone();
            if let Some(own) = own_note(d) {
                notes = format!("{own}\n{notes}");
            }
        }
        leaving.notes = notes;
    }
    question.leaving = Some(leaving);
    (question, last)
}

/// What the launcher itself made of the crash, for the notes' first line.
fn own_note(d: &CrashDiagnosis) -> Option<String> {
    if d.kind == CrashKind::Unknown {
        return None;
    }
    let about = d.details.get("modId").filter(|id| help::mod_ok(id));
    let about = about.map(|id| format!(", mod {id}")).unwrap_or_default();
    Some(format!("Launcher: {}{about}", word_of(d.kind)))
}

fn word_of(kind: CrashKind) -> String {
    serde_json::to_value(kind)
        .ok()
        .and_then(|v| v.as_str().map(str::to_owned))
        .unwrap_or_default()
}

/// The player's words as the service takes them: one line, nothing hidden in it.
fn words(typed: &str) -> String {
    let seen: String = typed
        .chars()
        .filter(|c| {
            !matches!(c, '\u{200B}' | '\u{200E}' | '\u{200F}' | '\u{202A}'..='\u{202E}' | '\u{2060}'..='\u{2069}' | '\u{FEFF}')
        })
        .map(|c| if c.is_control() { ' ' } else { c })
        .collect();
    let line = seen.split_whitespace().collect::<Vec<_>>().join(" ");
    line.chars().take(MAX_WORDS).collect()
}

/// The last game's crash with the fix `topic` names put in and first among its buttons,
/// or `None` where it would do nothing: no crash, no such mod, no memory to give.
pub(crate) fn fitted(
    state: &AppState,
    last: &LastGame,
    topic: &str,
    about: Option<&str>,
) -> Option<(CrashAction, CrashDiagnosis)> {
    let mut d = last.diagnosis.clone()?;
    let instance = &last.instance;
    let action = match topic {
        topics::DISABLE_MOD | topics::UPDATE_MOD => {
            let (root, id) = (state.data_root()?, about?);
            instance.loader.as_ref()?;
            let found = help::mods_of(&root, instance.id)
                .into_iter()
                .find(|m| m.id == id)?;
            let mods = root.game_dir(instance.id).join("mods");
            let jar = crate::launch::crash::fix::jar_of_mod(&mods, id);
            // The window's own words were about another mod.
            if d.details.get("modId").map(String::as_str) != Some(id) {
                d.kind = CrashKind::Unknown;
                d.details.clear();
                if !found.name.is_empty() {
                    d.details.insert("mod".to_owned(), found.name);
                }
                d.details.insert("modId".to_owned(), id.to_owned());
            }
            if topic == topics::DISABLE_MOD {
                d.fix.disable = Some(jar?);
                CrashAction::DisableMod
            } else {
                d.details.insert("dependencyId".to_owned(), id.to_owned());
                CrashAction::UpdateMod
            }
        }
        topics::MEMORY => {
            let heap = state.heap_for_launch(instance);
            let mib = match d.fix.memory_mib {
                Some(mib) => mib,
                None => more_memory(heap, state.heap_limit_mib()?)?,
            };
            d.fix.memory_mib = Some(mib);
            CrashAction::RaiseMemory
        }
        topics::JAVA => {
            if d.fix.java_major.is_none() {
                let (declared, _) = state.required_java(instance.id).ok()?;
                let declared = crate::install::plan::runtime_major(declared);
                // The version's own Java is what ran: nothing to put in.
                if instance.custom_java.is_none() && instance.java_major.is_none() {
                    return None;
                }
                d.fix.java_major = Some(declared);
            }
            CrashAction::InstallJava
        }
        topics::GRAPHICS => {
            if d.fix.graphics.is_some() {
                CrashAction::SwitchGraphics
            } else if crate::compat::OFFERED && instance.rtx.is_none() && !instance.compat.on {
                d.fix.compat = Some(crate::compat::Driver::Fast);
                d.fix.compat_retry = false;
                CrashAction::CompatMode
            } else {
                return None;
            }
        }
        topics::REPAIR => CrashAction::Repair,
        _ => return None,
    };
    d.actions.retain(|a| *a != action);
    d.actions.insert(0, action);
    Some((action, d))
}

/// Half as much memory again, at least a GiB more, within what this computer allows.
fn more_memory(heap: u32, limit: u32) -> Option<u32> {
    let wanted = heap.saturating_add(RAISE_MIB.max(heap / 2)) / STEP_MIB * STEP_MIB;
    let mib = wanted.min(limit);
    (mib >= heap.saturating_add(STEP_MIB)).then_some(mib)
}

/// The answer with only a button that does something here.
fn settled(
    state: &AppState,
    last: Option<&LastGame>,
    mods: &[help::Mod],
    cause: String,
    button: &'static str,
    about: String,
) -> Said {
    let works = match button {
        "" => false,
        topics::AGAIN => last.is_some(),
        topics::SMOOTH => last.is_some_and(|l| l.instance.smooth.is_none()),
        topic if topics::FIXES.contains(&topic) => {
            last.is_some_and(|l| fitted(state, l, topic, Some(&about)).is_some())
        }
        _ => true,
    };
    let button = if works { button } else { "" };
    let named = [topics::DISABLE_MOD, topics::UPDATE_MOD].contains(&button);
    let name = mods.iter().find(|m| m.id == about);
    let name = name.map(|m| m.name.clone()).unwrap_or_default();
    Said {
        outcome: "answer",
        // Only a name the words hold is shown in them.
        name: if named && cause.contains(&name) {
            name
        } else {
            String::new()
        },
        about: if named { about } else { String::new() },
        cause,
        button: button.to_owned(),
    }
}

/// `launcher --uninstall-ask`: asks what stands on standard input, writes the answer as one
/// line and says to stop. `None` for any other command line.
pub fn from_command_line(args: &[String]) -> Option<i32> {
    match args {
        [_, arg] if arg == ASK_ARG => {}
        _ => return None,
    }
    let mut text = String::new();
    let read = std::io::stdin().take(MAX_ASKED).read_to_string(&mut text);
    let asked = read.ok().and_then(|_| serde_json::from_str(&text).ok());
    let (Some(asked), Ok(state)) = (asked, crate::reports::uninstall::observed()) else {
        return Some(1);
    };
    // The way to our servers this launcher found before: some networks have no
    // other.
    crate::update::load_routes(&state);
    let said = tauri::async_runtime::block_on(ask(&state, &asked));
    let line = serde_json::to_string(&said).unwrap_or_default();
    let _ = writeln!(std::io::stdout(), "{line}");
    Some(0)
}

async fn ask(state: &AppState, asked: &Asked) -> Said {
    let (question, last) = compose(state, asked);
    let ids: BTreeSet<String> = question.mods.iter().map(|m| m.id.clone()).collect();
    let policy = crate::net::SourcePolicy::CrashReports;
    let Ok(client) = crate::net::PublicClient::new(policy, state.app_version()) else {
        return Said::only("offline");
    };
    // Without the launcher account: these questions are counted by the network alone.
    let heard = help::put(&client, &question, None, |status, body, signed_in| {
        read_answer(status, body, &ids, signed_in)
    })
    .await;
    match heard {
        Err(e) if e.code == ErrorCode::NetworkError => Said::only("offline"),
        Err(_) | Ok(None | Some(Heard::Busy)) => Said::only("busy"),
        Ok(Some(Heard::Unseen)) => Said::only("unseen"),
        Ok(Some(Heard::Known)) => known(state, &client, &question).await,
        Ok(Some(Heard::Answer {
            cause,
            button,
            about,
        })) => settled(state, last.as_ref(), &question.mods, cause, button, about),
    }
}

/// The owner's solution of this crash: its words, and the crash window with its button.
async fn known(state: &AppState, client: &crate::net::PublicClient, question: &Question) -> Said {
    use crate::reports::solutions;
    let Some(root) = state.data_root() else {
        return Said::only("unseen");
    };
    let now = chrono::Utc::now().timestamp();
    let lang = crate::i18n::tag(&question.lang);
    let list = solutions::list(client, &root, lang, now).await;
    let (kind, signature) = (&question.kind, &question.signature);
    match solutions::find(&list.solutions, kind, signature, &question.lang, None) {
        Some(known) => Said {
            cause: known.text,
            button: topics::CRASH.to_owned(),
            ..Said::only("answer")
        },
        None => Said::only("unseen"),
    }
}

#[cfg(test)]
#[path = "uninstall_ask_tests.rs"]
mod tests;
