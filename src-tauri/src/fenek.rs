//! Fenek, the AI helper, as a contact in Friends: the questions go to the
//! friends service with the launcher account's token, and the answers come back from
//! it. The conversation itself stays on this device (the interface keeps it); each
//! question takes the latest turns with it, Fenek's with the marks the service gave
//! them. Everything an answer carries is checked again here before the interface
//! sees it: its words bounded, its help page one of our site's help pages, its button
//! one of the launcher's own.

use std::time::Duration;

use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use tauri::{AppHandle, Runtime};

use crate::friends::{Friends, FriendsProblem};

/// A question's characters at most, and an answer's.
pub const MAX_QUESTION: usize = 500;
pub const MAX_ANSWER: usize = 700;
const MAX_TITLE: usize = 120;
/// Earlier turns a question takes with it.
pub const MAX_TURNS: usize = 5;
/// How long the launcher waits for an answer (the service waits 45 seconds for the bot).
const WAIT: Duration = Duration::from_secs(60);

/// What went wrong asking Fenek, for the interface to say in the player's language.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum FenekProblem {
    SignedOut,
    Network,
    /// Fenek is not there right now.
    Away,
    /// The player's last question has no answer yet.
    Waiting,
    /// The day's questions are used up.
    Limit,
    /// Too many players ask at once.
    Busy,
    /// No answer in time.
    Slow,
    Muted,
    Banned,
    EmailNotConfirmed,
    Invalid,
    Server,
}

impl From<FriendsProblem> for FenekProblem {
    fn from(problem: FriendsProblem) -> Self {
        match problem {
            FriendsProblem::SignedOut => Self::SignedOut,
            FriendsProblem::Network => Self::Network,
            FriendsProblem::Muted => Self::Muted,
            FriendsProblem::Banned => Self::Banned,
            FriendsProblem::EmailNotConfirmed => Self::EmailNotConfirmed,
            FriendsProblem::Invalid => Self::Invalid,
            _ => Self::Server,
        }
    }
}

/// A refusal's problem.
fn problem_of(status: u16, body: &Value) -> FenekProblem {
    match (status, body["error"].as_str().unwrap_or_default()) {
        (503, "away") => FenekProblem::Away,
        (503, "busy") => FenekProblem::Busy,
        (409, "waiting") => FenekProblem::Waiting,
        (429, "limit") => FenekProblem::Limit,
        (429, _) => FenekProblem::Busy,
        (504, _) => FenekProblem::Slow,
        (403, "mute") => FenekProblem::Muted,
        (403, "ban") => FenekProblem::Banned,
        (403, "email_not_confirmed") => FenekProblem::EmailNotConfirmed,
        (400 | 404 | 422, _) => FenekProblem::Invalid,
        _ => FenekProblem::Server,
    }
}

/// A turn of the conversation as the device keeps it.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct FenekTurn {
    /// `player` or `fenek`.
    pub who: String,
    pub text: String,
    /// The service's mark on Fenek's words.
    #[serde(default)]
    pub mark: String,
}

/// Fenek's answer as the interface shows it.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct FenekAnswer {
    /// `words`, or a fixed text of the catalog: `fallback`, `safety` or `off`.
    pub kind: String,
    pub text: String,
    /// A help page of our site (`/<tag>/help/mods/`), and its title.
    pub link: String,
    pub title: String,
    /// The launcher's button, or empty.
    pub action: String,
    pub mark: String,
    /// The launcher's screen and part a step of the answer's help page shows ("Show
    /// me"), only one the launcher shows (`help_guide`).
    #[serde(default)]
    pub show: Option<crate::help_guide::Shot>,
    /// The catalog project the player asked about: its page opens in Mods.
    #[serde(default)]
    pub project: Option<FenekProject>,
    /// The projects Fenek recommends, at most [`CARDS`], shown as cards.
    #[serde(default)]
    pub cards: Vec<FenekProject>,
    /// What the launcher may do on the player's press (`shared/fenek-actions.json`).
    #[serde(default)]
    pub act: Option<fenek_act::Act>,
}

/// Recommended projects in an answer at most.
const CARDS: usize = 3;

/// A catalog project an answer offers.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct FenekProject {
    /// `mod`, `modpack`, `resourcepack`, `shader`, `datapack` or `world`.
    pub kind: String,
    pub slug: String,
    pub title: String,
}

/// The catalog's kinds whose pages the launcher opens.
const PROJECT_KINDS: [&str; 6] = [
    "mod",
    "modpack",
    "resourcepack",
    "shader",
    "datapack",
    "world",
];

/// The answer's project, when its kind, slug and title fit.
fn project_of(value: &Value) -> Option<FenekProject> {
    let kind = value["kind"].as_str()?;
    let slug = value["slug"].as_str()?;
    let title = clean(value["title"].as_str()?, MAX_TITLE)?;
    let slug_ok = (1..=64).contains(&slug.len())
        && slug
            .bytes()
            .all(|b| b.is_ascii_lowercase() || b.is_ascii_digit() || b == b'-' || b == b'_');
    (PROJECT_KINDS.contains(&kind) && slug_ok && !title.contains('\n')).then(|| FenekProject {
        kind: kind.to_owned(),
        slug: slug.to_owned(),
        title,
    })
}

/// The launcher's buttons an answer may carry.
pub const ACTIONS: [&str; 6] = [
    "open_mods",
    "open_installations",
    "open_friends",
    "open_settings",
    "open_accounts",
    "ask_team",
];

/// A help page of our site: an optional language segment, then `/help/` and letters,
/// digits, `-`, `_`, `.` and `/`, ending with a slash.
pub fn help_path(path: &str) -> bool {
    if path.len() > 200 || path.contains("..") || !path.ends_with('/') {
        return false;
    }
    let rest = match path.strip_prefix('/').and_then(|p| p.split_once('/')) {
        Some(("help", _)) => &path[1..],
        Some((lang, rest))
            if (2..=8).contains(&lang.len())
                && lang
                    .bytes()
                    .all(|b| b.is_ascii_lowercase() || b.is_ascii_digit() || b == b'-')
                && lang.as_bytes()[0].is_ascii_lowercase() =>
        {
            rest
        }
        _ => return false,
    };
    rest.strip_prefix("help/").is_some_and(|page| {
        page.bytes()
            .all(|b| b.is_ascii_alphanumeric() || b"/-_.".contains(&b))
    })
}

/// The page's address on our site. Any help page opens: the host is fixed here and
/// [`help_path`] takes nothing but a page under `/help/`.
pub fn help_url(path: &str) -> Option<url::Url> {
    help_path(path)
        .then(|| url::Url::parse(&format!("https://fenek.to{path}")).ok())
        .flatten()
}

/// Text without control or direction characters (line breaks kept), trimmed, within
/// `max` characters; None when empty or longer.
fn clean(text: &str, max: usize) -> Option<String> {
    let kept: String = text
        .chars()
        .filter(|c| {
            (*c == '\n' || !c.is_control())
                && !matches!(c, '\u{200E}' | '\u{200F}' | '\u{202A}'..='\u{202E}' | '\u{2066}'..='\u{2069}')
        })
        .collect();
    let kept = kept.trim();
    (!kept.is_empty() && kept.chars().count() <= max).then(|| kept.to_owned())
}

fn is_mark(mark: &str) -> bool {
    mark.len() == 32 && mark.bytes().all(|b| matches!(b, b'0'..=b'9' | b'a'..=b'f'))
}

/// The service's answer, checked again: one that does not fit reads as the catalog's
/// "could not answer".
pub fn answer_of(value: &Value) -> FenekAnswer {
    let fallback = FenekAnswer {
        kind: "fallback".to_owned(),
        ..FenekAnswer::default()
    };
    let field = |key: &str| value[key].as_str().unwrap_or_default();
    match field("kind") {
        kind @ ("fallback" | "safety" | "off") => FenekAnswer {
            kind: kind.to_owned(),
            ..fallback
        },
        "words" => {
            let Some(text) = clean(field("text"), MAX_ANSWER) else {
                return fallback;
            };
            let mark = field("mark");
            let action = field("action");
            let (link, title) = match (help_path(field("link")), clean(field("title"), MAX_TITLE)) {
                (true, Some(title)) if !title.contains('\n') => (field("link").to_owned(), title),
                _ => (String::new(), String::new()),
            };
            let project = project_of(&value["project"]);
            FenekAnswer {
                kind: "words".to_owned(),
                text,
                link,
                title,
                action: if ACTIONS.contains(&action) {
                    action.to_owned()
                } else {
                    String::new()
                },
                mark: if is_mark(mark) {
                    mark.to_owned()
                } else {
                    String::new()
                },
                show: shot_of(&value["show"]),
                act: act_of(&value["act"], project.is_some()),
                project,
                cards: value["cards"]
                    .as_array()
                    .into_iter()
                    .flatten()
                    .take(CARDS)
                    .filter_map(project_of)
                    .collect(),
            }
        }
        _ => fallback,
    }
}

/// The answer's action, when it is one of ours with what it takes.
fn act_of(value: &Value, has_project: bool) -> Option<fenek_act::Act> {
    serde_json::from_value::<fenek_act::Act>(value.clone())
        .ok()
        .filter(|a| a.fits(has_project))
}

/// The answer's screen to show, when the launcher shows it.
fn shot_of(value: &Value) -> Option<crate::help_guide::Shot> {
    let shot = crate::help_guide::Shot {
        screen: value["screen"].as_str()?.to_owned(),
        ring: value["ring"].as_str()?.to_owned(),
    };
    crate::help_guide::way(&shot).map(|_| shot)
}

/// The facts of the player's game a question takes, so Fenek answers for their game: the
/// system, the launcher's version, and the chosen installation's Minecraft version, its
/// loader and how many mods its folder has. Nothing that names the player or a file; none
/// when a fact does not fit.
fn game_facts<R: Runtime>(app: &AppHandle<R>) -> Option<fenek_act::Game> {
    use tauri::Manager as _;
    let os = if crate::smooth::PHONE {
        "android"
    } else if cfg!(windows) {
        "windows"
    } else if cfg!(target_os = "macos") {
        "macos"
    } else {
        "linux"
    };
    let mut game = fenek_act::Game {
        os: os.to_owned(),
        launcher: app.package_info().version.to_string(),
        version: None,
        loader: None,
        mods: None,
    };
    let state = app.try_state::<crate::state::AppState>()?;
    if let Some(instance) = state
        .settings()
        .selected_instance_id
        .and_then(|id| state.instance(id))
    {
        game.version = Some(instance.version_id.clone());
        game.loader = instance
            .loader
            .as_ref()
            .and_then(|l| serde_json::to_value(l.kind).ok())
            .and_then(|v| v.as_str().map(str::to_owned));
        game.mods = state
            .data_root()
            .map(|root| mods_in(&root.game_dir(instance.id).join("mods")));
    }
    game.fits().then_some(game)
}

/// The mod files turned on in a folder (`.jar`), counted up to a bound.
fn mods_in(folder: &std::path::Path) -> u32 {
    std::fs::read_dir(folder)
        .map(|entries| {
            entries
                .flatten()
                .filter(|e| {
                    e.path()
                        .extension()
                        .is_some_and(|x| x.eq_ignore_ascii_case("jar"))
                })
                .take(fenek_act::MAX_MODS as usize)
                .count() as u32
        })
        .unwrap_or(0)
}

/// The latest turns a question takes with it, each bounded; Fenek's only with a mark.
pub fn turns_for(turns: &[FenekTurn]) -> Vec<Value> {
    let kept: Vec<Value> = turns
        .iter()
        .filter_map(|t| match t.who.as_str() {
            "player" => {
                clean(&t.text, MAX_QUESTION).map(|text| json!({ "who": "player", "text": text }))
            }
            "fenek" if is_mark(&t.mark) => clean(&t.text, MAX_ANSWER)
                .map(|text| json!({ "who": "fenek", "text": text, "mark": t.mark })),
            _ => None,
        })
        .collect();
    let skip = kept.len().saturating_sub(MAX_TURNS);
    kept[skip..].to_vec()
}

/// A language tag of the interface's shape.
fn lang_ok(lang: &str) -> bool {
    (2..=16).contains(&lang.len())
        && lang.bytes().all(|b| b.is_ascii_alphanumeric() || b == b'-')
        && lang.as_bytes()[0].is_ascii_alphabetic()
}

/// Whether Fenek answers now.
pub async fn status<R: Runtime>(
    friends: &Friends,
    app: &AppHandle<R>,
) -> Result<bool, FenekProblem> {
    match friends
        .call_waiting(
            app,
            reqwest::Method::GET,
            "/v1/fenek",
            None,
            Duration::from_secs(20),
        )
        .await?
    {
        Ok(value) => Ok(value["here"].as_bool() == Some(true)),
        Err((status, body)) => Err(problem_of(status, &body)),
    }
}

/// Asks Fenek; its answer, checked.
pub async fn ask<R: Runtime>(
    friends: &Friends,
    app: &AppHandle<R>,
    text: &str,
    lang: &str,
    earlier: &[FenekTurn],
) -> Result<FenekAnswer, FenekProblem> {
    let (Some(text), true) = (clean(text, MAX_QUESTION), lang_ok(lang)) else {
        return Err(FenekProblem::Invalid);
    };
    let mut body = json!({ "text": text, "lang": lang, "turns": turns_for(earlier) });
    if let Some(game) = game_facts(app) {
        body["game"] = json!(game);
    }
    match friends
        .call_waiting(
            app,
            reqwest::Method::POST,
            "/v1/fenek/ask",
            Some(body),
            WAIT,
        )
        .await?
    {
        Ok(value) => Ok(answer_of(&value)),
        Err((status, body)) => Err(problem_of(status, &body)),
    }
}

/// What a player can say was wrong with an answer, as the friends service names it.
const REASONS: [&str; 3] = ["off_topic", "not_worked", "unclear"];

/// Reports one of Fenek's answers to the team, with the question before it and what was
/// wrong.
pub async fn report<R: Runtime>(
    friends: &Friends,
    app: &AppHandle<R>,
    question: &str,
    answer: &FenekAnswer,
    reason: &str,
    lang: &str,
) -> Result<(), FenekProblem> {
    if !is_mark(&answer.mark)
        || clean(&answer.text, MAX_ANSWER).is_none()
        || !REASONS.contains(&reason)
        || !lang_ok(lang)
    {
        return Err(FenekProblem::Invalid);
    }
    let body = json!({
        "question": clean(question, MAX_QUESTION).unwrap_or_default(),
        "answer": answer.text,
        "link": if help_path(&answer.link) { answer.link.as_str() } else { "" },
        "reason": reason,
        "lang": lang,
        "mark": answer.mark,
    });
    match friends
        .call_waiting(
            app,
            reqwest::Method::POST,
            "/v1/fenek/report",
            Some(body),
            Duration::from_secs(20),
        )
        .await?
    {
        Ok(_) => Ok(()),
        Err((status, body)) => Err(problem_of(status, &body)),
    }
}

/// The team's reply at most, in characters, and the replies read.
const MAX_REPLY: usize = 1000;
const REPLIES: usize = 20;

/// What the team wrote to this account: a reply to its complaint about an answer, or a
/// message the team sent first.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct FenekReply {
    pub id: i64,
    /// It answers a complaint.
    pub report: bool,
    /// The question the answer was for, or empty.
    pub question: String,
    pub text: String,
    /// The place its "Show me" button opens, when this launcher shows it.
    pub show: Option<crate::help_guide::Shot>,
    /// When it was written (Unix seconds).
    pub at: i64,
    pub seen: bool,
}

/// The replies the service gave with the lists, checked again; an odd one is dropped.
pub fn replies_of(value: &Value) -> Vec<FenekReply> {
    let mut replies: Vec<FenekReply> = value
        .as_array()
        .into_iter()
        .flatten()
        .take(REPLIES)
        .filter_map(|reply| {
            Some(FenekReply {
                id: reply["id"].as_i64()?,
                report: reply["report"].as_bool()?,
                question: reply["question"]
                    .as_str()
                    .and_then(|q| clean(q, MAX_QUESTION))
                    .unwrap_or_default(),
                text: clean(reply["text"].as_str()?, MAX_REPLY)?,
                show: shot_of(&reply["show"]),
                // Seconds a date can hold.
                at: reply["at"]
                    .as_i64()
                    .filter(|at| (1..=253_402_300_799).contains(at))?,
                seen: reply["seen"].as_bool()?,
            })
        })
        .collect();
    replies.sort_by_key(|r| (r.at, r.id));
    replies
}

/// The player saw the team's replies written up to `at`.
pub async fn replies_seen<R: Runtime>(
    friends: &Friends,
    app: &AppHandle<R>,
    at: i64,
) -> Result<(), FenekProblem> {
    match friends
        .call_waiting(
            app,
            reqwest::Method::POST,
            "/v1/fenek/replies/seen",
            Some(json!({ "at": at })),
            Duration::from_secs(20),
        )
        .await?
    {
        Ok(_) => {
            friends.fenek_replies_read(app, at);
            Ok(())
        }
        Err((status, body)) => Err(problem_of(status, &body)),
    }
}

/// Sends one question Fenek could not answer to the help's list, when the player
/// presses for it: the question and its language alone, never the conversation.
pub async fn suggest<R: Runtime>(
    friends: &Friends,
    app: &AppHandle<R>,
    question: &str,
    lang: &str,
) -> Result<(), FenekProblem> {
    let Some(question) = clean(question, MAX_QUESTION) else {
        return Err(FenekProblem::Invalid);
    };
    if !lang_ok(lang) {
        return Err(FenekProblem::Invalid);
    }
    let body = json!({ "question": question, "lang": lang });
    match friends
        .call_waiting(
            app,
            reqwest::Method::POST,
            "/v1/fenek/suggest",
            Some(body),
            Duration::from_secs(20),
        )
        .await?
    {
        Ok(_) => Ok(()),
        Err((status, body)) => Err(problem_of(status, &body)),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_our_help_pages_open() {
        for good in [
            "/help/mods/",
            "/ru/help/mods/",
            "/pt-br/help/crash/out-of-memory/",
        ] {
            assert!(help_path(good), "{good}");
            assert_eq!(
                help_url(good).unwrap().as_str(),
                format!("https://fenek.to{good}")
            );
        }
        for bad in [
            "",
            "/",
            "/download/",
            "/ru/mods/",
            "//evil.example/help/",
            "/ru/help/../../x/",
            "/ru/help/mods",
            "/RU/help/mods/",
            "/ru/help/a b/",
            "/ru/help/a?b/",
            "https://evil.example/help/",
            "/ru/x/help/mods/",
        ] {
            assert!(!help_path(bad), "{bad}");
        }
    }

    #[test]
    fn only_turned_on_mod_files_are_counted() {
        let dir = tempfile::tempdir().unwrap();
        for name in ["a.jar", "b.JAR", "c.jar.disabled", "notes.txt"] {
            std::fs::write(dir.path().join(name), b"x").unwrap();
        }
        assert_eq!(mods_in(dir.path()), 2);
        assert_eq!(mods_in(&dir.path().join("missing")), 0);
    }

    #[test]
    fn an_action_passes_only_when_it_fits() {
        assert!(act_of(&json!({ "kind": "theme", "value": "dark" }), false).is_some());
        assert!(act_of(&json!({ "kind": "language", "value": "de" }), false).is_some());
        for odd in [
            json!({ "kind": "install", "value": "" }),
            json!({ "kind": "theme", "value": "pink" }),
            json!({ "kind": "delete_world", "value": "" }),
            json!({ "kind": "theme", "value": "dark", "more": 1 }),
            json!("theme"),
            Value::Null,
        ] {
            assert!(act_of(&odd, false).is_none(), "{odd}");
        }
    }

    #[test]
    fn an_answer_is_checked_again() {
        let mark = "0123456789abcdef0123456789abcdef";
        let got = answer_of(&json!({
            "kind": "words", "text": " Open Mods. ", "link": "/ru/help/mods/", "title": "Mods",
            "action": "open_mods", "mark": mark,
            "show": { "screen": "instance-settings", "ring": "memory" },
            "project": { "kind": "modpack", "slug": "rlcraft", "title": "RLCraft" },
            "cards": [
                { "kind": "world", "slug": "fenek-land", "title": "Fenek Land" },
                { "kind": "mod", "slug": "../x", "title": "X" },
                { "kind": "mod", "slug": "a", "title": "A\nB" },
                { "kind": "mod", "slug": "fourth", "title": "Fourth" },
            ],
            "act": { "kind": "install", "value": "" },
        }));
        assert_eq!(
            got,
            FenekAnswer {
                kind: "words".into(),
                text: "Open Mods.".into(),
                link: "/ru/help/mods/".into(),
                title: "Mods".into(),
                action: "open_mods".into(),
                mark: mark.into(),
                show: Some(crate::help_guide::Shot {
                    screen: "instance-settings".into(),
                    ring: "memory".into(),
                }),
                project: Some(FenekProject {
                    kind: "modpack".into(),
                    slug: "rlcraft".into(),
                    title: "RLCraft".into(),
                }),
                // At most three are read, and an odd one is dropped.
                cards: vec![FenekProject {
                    kind: "world".into(),
                    slug: "fenek-land".into(),
                    title: "Fenek Land".into(),
                }],
                act: Some(fenek_act::Act {
                    kind: "install".into(),
                    value: String::new(),
                    ..Default::default()
                }),
            }
        );
        // A page that is not our help, a button we do not have, a broken mark: dropped.
        let odd = answer_of(&json!({
            "kind": "words", "text": "Hi", "link": "https://evil.example/", "title": "x",
            "action": "run", "mark": "zz",
            "show": { "screen": "mods-launch-check", "ring": "check" },
            "project": { "kind": "plugin", "slug": "../x", "title": "X" },
        }));
        assert_eq!(
            (
                odd.link.as_str(),
                odd.action.as_str(),
                odd.mark.as_str(),
                odd.show,
                odd.project
            ),
            ("", "", "", None, None)
        );
        for bad in [
            json!({ "kind": "words", "text": "" }),
            json!({ "kind": "words", "text": "x".repeat(MAX_ANSWER + 1) }),
            json!({ "kind": "other" }),
            json!(null),
        ] {
            assert_eq!(answer_of(&bad).kind, "fallback", "{bad}");
        }
        assert_eq!(
            answer_of(&json!({ "kind": "safety", "text": "x" })).text,
            ""
        );
        assert_eq!(
            answer_of(&json!({ "kind": "words", "text": "a\u{202E}b" })).text,
            "ab"
        );
    }

    #[test]
    fn the_teams_replies_are_checked_again() {
        let reply = |id: i64, more: Value| {
            let mut reply = json!({
                "id": id, "report": true, "question": "Where?", "text": "Fixed!",
                "at": 100 - id, "seen": false,
            });
            for (key, value) in more.as_object().unwrap() {
                reply[key] = value.clone();
            }
            reply
        };
        let shot = json!({ "screen": "instance-settings", "ring": "memory" });
        let got = replies_of(&json!([
            reply(1, json!({ "show": shot, "text": " a\u{202E}b\nc " })),
            reply(
                2,
                json!({ "show": { "screen": "nowhere", "ring": "x" }, "question": 5 })
            ),
            reply(3, json!({ "text": "" })),
            reply(4, json!({ "text": "x".repeat(MAX_REPLY + 1) })),
            reply(5, json!({ "at": i64::MAX })),
            reply(6, json!({ "seen": "no" })),
            reply(7, json!({ "report": null })),
            "junk",
            reply(-9, json!({ "report": false, "question": "" })),
        ]));
        // Oldest first; a place this launcher does not show loses only its button.
        assert_eq!(got.iter().map(|r| r.id).collect::<Vec<_>>(), [2, 1, -9]);
        assert!(got[0].report && !got[2].report);
        assert_eq!((&got[0].show, got[0].question.as_str()), (&None, ""));
        assert_eq!(got[1].text, "ab\nc");
        assert_eq!(got[1].show.as_ref().unwrap().ring, "memory");
        for none in [json!(null), json!({}), json!("x")] {
            assert!(replies_of(&none).is_empty());
        }
    }

    #[test]
    fn a_question_takes_the_latest_turns_and_fenek_s_only_with_a_mark() {
        let mark = "0123456789abcdef0123456789abcdef".to_owned();
        let turn = |who: &str, text: &str, mark: &str| FenekTurn {
            who: who.into(),
            text: text.into(),
            mark: mark.into(),
        };
        let turns = [
            turn("player", "Hi", ""),
            turn("fenek", "Hello", &mark),
            turn("fenek", "Unmarked", ""),
            turn("system", "x", ""),
            turn("player", " ", ""),
        ];
        assert_eq!(
            turns_for(&turns),
            vec![
                json!({ "who": "player", "text": "Hi" }),
                json!({ "who": "fenek", "text": "Hello", "mark": mark }),
            ]
        );
        let many: Vec<FenekTurn> = (0..9).map(|n| turn("player", &n.to_string(), "")).collect();
        let given = turns_for(&many);
        assert_eq!(given.len(), MAX_TURNS);
        assert_eq!(given[0]["text"], "4");
    }

    #[test]
    fn refusals_read_as_the_player_s_problems() {
        let at = |status, error: &str| problem_of(status, &json!({ "error": error }));
        assert_eq!(at(503, "away"), FenekProblem::Away);
        assert_eq!(at(503, "busy"), FenekProblem::Busy);
        assert_eq!(at(409, "waiting"), FenekProblem::Waiting);
        assert_eq!(at(429, "limit"), FenekProblem::Limit);
        assert_eq!(at(504, "slow"), FenekProblem::Slow);
        assert_eq!(at(403, "mute"), FenekProblem::Muted);
        assert_eq!(at(400, "text"), FenekProblem::Invalid);
        assert_eq!(at(500, ""), FenekProblem::Server);
    }
}
