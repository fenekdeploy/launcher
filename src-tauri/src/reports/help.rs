//! The crash helper (stage 3): "Ask the helper" in the crash window.
//!
//! Only when the player presses the button, the launcher sends the crash
//! service the error's lines of this run (exception, `Caused by` and stack
//! lines, scrubbed of names and paths) and the installation's mod list (each
//! mod's id, catalog title and version). The service first asks for work: a
//! number whose SHA-256 with its challenge and the body starts with the bits
//! it names. A launcher account's token, when the player has one, raises the
//! day's limit.
//!
//! The answer is checked here again, as strictly as the service checks it:
//! plain words of one line, a mod from the list that was sent, at most one of
//! the crash window's own buttons. `disable_mod` gets its jar here, or no
//! button. Anything else is shown as "send a report".

use std::collections::{BTreeSet, HashMap};
use std::path::Path;
use std::time::{Duration, Instant};

use serde::{Deserialize, Serialize};
use serde_json::Value;
use sha2::{Digest, Sha256};

use super::scrub;
use crate::launch::crash::CrashAction;

pub const CHALLENGE_URL: &str = "https://crash.lapi.sh/v1/help/challenge";
pub const HELP_URL: &str = "https://crash.lapi.sh/v1/help";
pub const SCHEMA: u32 = 1;
/// The causes the helper takes; the window offers it for these only.
pub const KINDS: [&str; 3] = ["unknown", "game_crash", "mod_failed_to_load"];
/// The buttons an answer may carry, `none` for no button.
pub const ACTIONS: [&str; 9] = [
    "none",
    "open_mods",
    "open_config",
    "memory_settings",
    "java_settings",
    "loader_settings",
    "repair",
    "backups",
    "disable_mod",
];
pub const CONFIDENCES: [&str; 3] = ["high", "medium", "low"];
/// What the log sent may hold, as the service reads it.
pub const MAX_LOG: usize = 64 * 1024;
pub const MAX_LOG_LINES: usize = 400;
pub const MAX_MODS: usize = 500;
/// An answer's words at most, in characters.
pub const MAX_CAUSE: usize = 400;
/// The most work done for one question: a few seconds on a slow phone.
pub const MAX_BITS: u32 = 26;
/// One line of the log at most, in bytes.
const MAX_LINE: usize = 1000;
/// The service's answers are small.
const MAX_ANSWER: usize = 16 * 1024;
/// The service waits for the model up to 25 s.
const TIMEOUT: Duration = Duration::from_secs(45);
/// The look into `mods/` at most.
const MAX_LOOK: Duration = Duration::from_secs(10);
const MAX_JAR_BYTES: u64 = 256 * 1024 * 1024;

/// A mod as the service takes it.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Mod {
    pub id: String,
    pub name: String,
    pub version: String,
}

/// The question, as the service reads it (`schema` 1).
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct Question {
    pub schema: u32,
    pub lang: String,
    pub kind: String,
    pub signature: String,
    pub log: String,
    pub mods: Vec<Mod>,
    pub loader: String,
    pub game: String,
}

/// What the crash window shows.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(tag = "outcome", rename_all = "snake_case")]
pub enum Helped {
    /// The helper's words, and the one button they may carry.
    #[serde(rename_all = "camelCase")]
    Answer {
        cause: String,
        lang: String,
        #[serde(skip_serializing_if = "Option::is_none")]
        action: Option<CrashAction>,
        /// The jar in `mods/` that `disable_mod` turns off.
        #[serde(skip_serializing_if = "Option::is_none")]
        disable: Option<String>,
        #[serde(rename = "mod", skip_serializing_if = "Option::is_none")]
        mod_id: Option<String>,
    },
    /// The helper did not take this crash: a report is the way.
    Report,
    /// The day's questions are spent; signing in to a launcher account gives more.
    #[serde(rename_all = "camelCase")]
    Limit { signed_in: bool },
    /// The helper is off or busy.
    Busy,
}

/// A line of the error: an exception, its causes and its stack, or a crash
/// report's description.
fn error_line(line: &str) -> bool {
    let line = line.trim();
    let line = match line.strip_prefix('[') {
        Some(_) if line.contains("]: ") => line.rsplit_once("]: ").map_or(line, |(_, l)| l),
        _ => line,
    };
    line.starts_with("at ")
        || line.starts_with("Caused by: ")
        || line.starts_with("Exception in thread ")
        || line.starts_with("Description: ")
        || (line.starts_with("... ") && line.ends_with(" more"))
        || line
            .split([':', ' '])
            .next()
            .is_some_and(|first| first.ends_with("Exception") || first.ends_with("Error"))
}

/// The error's lines of a log, at most `max` of them, each cut short.
pub fn error_lines(text: &str, max: usize) -> Vec<String> {
    text.lines()
        .filter(|l| error_line(l))
        .take(max)
        .map(|l| {
            let l = l.trim_end();
            let mut cut = l.len().min(MAX_LINE);
            while !l.is_char_boundary(cut) {
                cut -= 1;
            }
            l[..cut].to_owned()
        })
        .collect()
}

/// What of a run's logs is sent: the error's lines of its crash report, then
/// of its output (the newest), scrubbed of names and paths, within the
/// service's bounds.
pub fn log_of(logs: &Path, cx: &scrub::Context<'_>) -> String {
    let read = |name: &str| {
        std::fs::read(logs.join(name))
            .ok()
            .map(|b| String::from_utf8_lossy(&b).into_owned())
    };
    let mut lines = read(crate::launch::crash::REPORT_COPY)
        .map(|t| error_lines(&t, MAX_LOG_LINES))
        .unwrap_or_default();
    if lines.len() < MAX_LOG_LINES
        && let Some(output) = read("output.log")
    {
        let mut found = error_lines(&output, usize::MAX);
        let room = MAX_LOG_LINES - lines.len();
        let skip = found.len().saturating_sub(room);
        lines.extend(found.drain(skip..));
    }
    let (text, _) = scrub::text(&lines.join("\n"), cx);
    let mut out = String::new();
    for line in text.lines() {
        if out.len() + line.len() + 1 > MAX_LOG {
            break;
        }
        out.push_str(line);
        out.push('\n');
    }
    out
}

/// A mod's id as loaders write them (and the service takes them).
pub fn mod_ok(id: &str) -> bool {
    super::solutions::mod_ok(id)
}

/// A mod's name or version: short, without control or direction characters.
fn label(text: &str, max: usize) -> String {
    let clean = text.chars().count() <= max
        && !text.chars().any(|c| {
            c.is_control()
                || matches!(c, '\u{200B}' | '\u{200E}' | '\u{200F}' | '\u{202A}'..='\u{202E}' | '\u{2066}'..='\u{2069}' | '\u{FEFF}')
        });
    if clean {
        text.trim().to_owned()
    } else {
        String::new()
    }
}

/// The mods on in `mods/`: each jar's own mods (not nested ones) by their id,
/// with the catalog's title for the jar (`titles`, by file name) when known.
pub fn mods_in(mods: &Path, titles: &HashMap<String, String>) -> Vec<Mod> {
    let started = Instant::now();
    let mut seen = BTreeSet::new();
    let mut out = Vec::new();
    for jar in crate::launch::crash::fix::jars_in(mods) {
        if started.elapsed() > MAX_LOOK || out.len() >= MAX_MODS {
            break;
        }
        let path = mods.join(&jar);
        if std::fs::metadata(&path).map_or(true, |m| m.len() > MAX_JAR_BYTES) {
            continue;
        }
        let Ok(file) = std::fs::File::open(&path) else {
            continue;
        };
        let manifests = mod_meta::read(std::io::BufReader::new(file));
        let title = titles.get(&jar).map(|t| label(t, 100)).unwrap_or_default();
        for provided in manifests.iter().flat_map(|m| &m.mods) {
            if provided.nested || !mod_ok(&provided.id) || !seen.insert(provided.id.clone()) {
                continue;
            }
            out.push(Mod {
                id: provided.id.clone(),
                name: title.clone(),
                version: label(provided.version.as_deref().unwrap_or_default(), 64),
            });
            if out.len() >= MAX_MODS {
                break;
            }
        }
    }
    out.sort_by(|a, b| a.id.cmp(&b.id));
    out
}

/// The service's work for a question (`services/crash/src/help.rs`): the
/// SHA-256 of `crash.lapi.sh|help|{challenge}|{hex SHA-256 of body}|{nonce}`.
pub fn digest(challenge: &str, body: &[u8], nonce: &str) -> [u8; 32] {
    let mut hash = prefix(challenge, body);
    hash.update(nonce.as_bytes());
    hash.finalize().into()
}

fn prefix(challenge: &str, body: &[u8]) -> Sha256 {
    let body = hex::encode(Sha256::digest(body));
    let mut hash = Sha256::new();
    hash.update(format!("crash.lapi.sh|help|{challenge}|{body}|").as_bytes());
    hash
}

/// A nonce of `bits` work, or none within the service's 20 digits.
pub fn solve(challenge: &str, body: &[u8], bits: u32) -> Option<String> {
    let start = prefix(challenge, body);
    let bits = bits.min(MAX_BITS);
    let mut digits = Digits([0; 20]);
    (0u64..10_000_000_000).find_map(|n| {
        let nonce = digits.format(n);
        let mut hash = start.clone();
        hash.update(nonce);
        (crate::stats::zeros(&hash.finalize()) >= bits)
            .then(|| String::from_utf8_lossy(nonce).into_owned())
    })
}

/// Decimal digits of a number without allocating.
struct Digits([u8; 20]);

impl Digits {
    fn format(&mut self, mut n: u64) -> &[u8] {
        let mut i = self.0.len();
        loop {
            i -= 1;
            self.0[i] = b'0' + (n % 10) as u8;
            n /= 10;
            if n == 0 {
                break;
            }
        }
        &self.0[i..]
    }
}

/// A challenge the service gave: 32 hex characters, and the bits it asks.
pub fn challenge_of(body: &[u8]) -> Option<(String, u32)> {
    if body.len() > 4096 {
        return None;
    }
    let value: Value = serde_json::from_slice(body).ok()?;
    let challenge = value["challenge"].as_str()?;
    let hex_ok = challenge.len() == 32
        && challenge
            .bytes()
            .all(|b| b.is_ascii_digit() || (b'a'..=b'f').contains(&b));
    let bits = value["bits"].as_u64().and_then(|b| u32::try_from(b).ok())?;
    (hex_ok && (1..=MAX_BITS).contains(&bits)).then(|| (challenge.to_owned(), bits))
}

/// Plain words for a player: one line, no control or direction characters, no
/// link, address or markup.
pub fn cause_ok(text: &str) -> bool {
    let lower = text.to_lowercase();
    (1..=MAX_CAUSE).contains(&text.chars().count())
        && text.trim() == text
        && !text.chars().any(|c| {
            c.is_control()
                || matches!(
                    c,
                    // ZWNJ and ZWJ (200C, 200D) join letters in some scripts.
                    '\u{200B}'
                        | '\u{200E}'
                        | '\u{200F}'
                        | '\u{202A}'..='\u{202E}'
                        | '\u{2066}'..='\u{2069}'
                        | '\u{FEFF}'
                        | '<'
                        | '>'
                        | '`'
                )
        })
        && !["://", "www.", "@", "http"]
            .iter()
            .any(|w| lower.contains(w))
}

/// What one answer of the service means.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Step {
    Done(Helped),
    /// The service asks for more work (or the challenge ran out): once more.
    Work,
    /// The account's token was refused: once more without it.
    Token,
}

/// Reads the service's answer to a question. `ids` are the mods that were
/// sent; a `disable_mod` gets its jar in [`settle`].
pub fn read_answer(
    status: u16,
    body: &[u8],
    lang: &str,
    ids: &BTreeSet<String>,
    signed_in: bool,
) -> Step {
    let value: Value = if body.len() <= MAX_ANSWER {
        serde_json::from_slice(body).unwrap_or(Value::Null)
    } else {
        Value::Null
    };
    match status {
        200 => {}
        428 => return Step::Work,
        401 if signed_in => return Step::Token,
        429 => return Step::Done(Helped::Limit { signed_in }),
        422 => return Step::Done(Helped::Report),
        _ => return Step::Done(Helped::Busy),
    }
    if value["outcome"] != "answer" {
        return Step::Done(Helped::Report);
    }
    let text = |key: &str| value[key].as_str().unwrap_or_default();
    let (cause, mod_id, action, confidence) = (
        text("cause"),
        text("mod"),
        text("action"),
        text("confidence"),
    );
    if !cause_ok(cause) || !ACTIONS.contains(&action) || !CONFIDENCES.contains(&confidence) {
        return Step::Done(Helped::Report);
    }
    let mod_id = (!mod_id.is_empty() && ids.contains(mod_id)).then(|| mod_id.to_owned());
    let action = if confidence == "low" || action == "none" {
        None
    } else {
        serde_json::from_value::<CrashAction>(Value::String(action.to_owned())).ok()
    };
    Step::Done(Helped::Answer {
        cause: cause.to_owned(),
        lang: lang.to_owned(),
        action,
        disable: None,
        mod_id,
    })
}

/// Gives `disable_mod` its jar (`jar` looks for it in `mods/`), or takes the
/// button away when there is none or the mod is not named.
pub fn settle(helped: Helped, jar: impl FnOnce(&str) -> Option<String>) -> Helped {
    match helped {
        Helped::Answer {
            cause,
            lang,
            action: Some(CrashAction::DisableMod),
            mod_id,
            ..
        } => {
            let disable = mod_id.as_deref().and_then(jar);
            Helped::Answer {
                cause,
                lang,
                action: disable.as_ref().map(|_| CrashAction::DisableMod),
                disable,
                mod_id,
            }
        }
        other => other,
    }
}

async fn post(
    client: &crate::net::PublicClient,
    url: &str,
    body: Vec<u8>,
    headers: &[(&str, String)],
) -> crate::error::LauncherResult<(u16, Vec<u8>)> {
    let url = url::Url::parse(url)
        .map_err(|_| crate::error::LauncherError::internal("The helper’s address isn’t valid."))?;
    // On the way in use; the work names crash.lapi.sh on every way.
    let url = crate::routes::on_way(crate::routes::Service::Crash, &url);
    let mut request = client
        .post(&url)?
        .header(reqwest::header::CONTENT_TYPE, "application/json")
        .timeout(TIMEOUT)
        .body(body);
    for (name, value) in headers {
        request = request.header(*name, value.as_str());
    }
    let (status, _, body) = client.get_bounded(request, MAX_ANSWER).await?;
    Ok((status.as_u16(), body))
}

/// Asks the helper: a challenge, its work (on a blocking thread), the
/// question. Once more after a refused token (without it) or a challenge that
/// ran out. `mods` is the installation's `mods/`, where `disable_mod` finds its jar.
pub async fn ask(
    client: &crate::net::PublicClient,
    question: &Question,
    token: Option<String>,
    mods: Option<std::path::PathBuf>,
) -> crate::error::LauncherResult<Helped> {
    let body = serde_json::to_vec(question).map_err(|_| {
        crate::error::LauncherError::internal("Couldn’t put the question together.")
    })?;
    let ids: BTreeSet<String> = question.mods.iter().map(|m| m.id.clone()).collect();
    let mut token = token;
    let mut work_again = true;
    for _ in 0..3 {
        let (status, answer) = post(client, CHALLENGE_URL, Vec::new(), &[]).await?;
        if status != 200 {
            return Ok(Helped::Busy);
        }
        let Some((challenge, bits)) = challenge_of(&answer) else {
            return Ok(Helped::Busy);
        };
        let (c, b) = (challenge.clone(), body.clone());
        let nonce = tauri::async_runtime::spawn_blocking(move || solve(&c, &b, bits))
            .await
            .ok()
            .flatten();
        let Some(nonce) = nonce else {
            return Ok(Helped::Busy);
        };
        let mut headers = vec![("launcher-work", format!("{challenge}:{nonce}"))];
        if let Some(token) = &token {
            headers.push(("authorization", format!("Bearer {token}")));
        }
        let (status, answer) = post(client, HELP_URL, body.clone(), &headers).await?;
        match read_answer(status, &answer, &question.lang, &ids, token.is_some()) {
            Step::Done(helped) => {
                let settled = tauri::async_runtime::spawn_blocking(move || {
                    settle(helped, |id| {
                        mods.as_deref()
                            .and_then(|d| crate::launch::crash::fix::jar_of_mod(d, id))
                    })
                })
                .await;
                return Ok(settled.unwrap_or(Helped::Busy));
            }
            Step::Token => token = None,
            Step::Work if work_again => work_again = false,
            Step::Work => return Ok(Helped::Busy),
        }
    }
    Ok(Helped::Busy)
}

#[cfg(test)]
#[path = "help_tests.rs"]
mod tests;
