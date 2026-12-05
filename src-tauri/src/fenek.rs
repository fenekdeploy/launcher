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

/// The page's address on our site.
pub fn help_url(path: &str) -> Option<String> {
    help_path(path).then(|| format!("https://fenek.to{path}"))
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
            }
        }
        _ => fallback,
    }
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
    let body = json!({ "text": text, "lang": lang, "turns": turns_for(earlier) });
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

/// Reports one of Fenek's answers to the team, with the question before it.
pub async fn report<R: Runtime>(
    friends: &Friends,
    app: &AppHandle<R>,
    question: &str,
    answer: &FenekAnswer,
) -> Result<(), FenekProblem> {
    if !is_mark(&answer.mark) || clean(&answer.text, MAX_ANSWER).is_none() {
        return Err(FenekProblem::Invalid);
    }
    let body = json!({
        "question": clean(question, MAX_QUESTION).unwrap_or_default(),
        "answer": answer.text,
        "link": if help_path(&answer.link) { answer.link.as_str() } else { "" },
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
            assert_eq!(help_url(good).unwrap(), format!("https://fenek.to{good}"));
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
    fn an_answer_is_checked_again() {
        let mark = "0123456789abcdef0123456789abcdef";
        let got = answer_of(&json!({
            "kind": "words", "text": " Open Mods. ", "link": "/ru/help/mods/", "title": "Mods",
            "action": "open_mods", "mark": mark,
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
            }
        );
        // A page that is not our help, a button we do not have, a broken mark: dropped.
        let odd = answer_of(&json!({
            "kind": "words", "text": "Hi", "link": "https://evil.example/", "title": "x",
            "action": "run", "mark": "zz",
        }));
        assert_eq!(
            (odd.link.as_str(), odd.action.as_str(), odd.mark.as_str()),
            ("", "", "")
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
