//! "Link to the log": a game's log, scrubbed as a crash report is
//! (`reports::scrub`), shown to the player, then sent to crashlog.dev only when they
//! press "Make a link". The link, its end and its delete key stay in
//! `log-shares.json` in the data folder, for Settings → Privacy → "Log links" and
//! "Delete now"; the key never leaves this computer except to delete.
//!
//! The update server tunes the largest file and the links a day (`shared/tuning.json`)
//!within the bounds here; the service's address is built in, because it
//! widens what the launcher sends out.

use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::sync::{Mutex, PoisonError};
use std::time::Duration;

use chrono::{DateTime, Utc};
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};

use crate::error::{LauncherError, LauncherResult};
use crate::net::{LOG_SHARE_HOST, PublicClient, SourcePolicy};
use crate::reports::scrub;
use crate::signed_data::tuning::Knob;
use crate::state::AppState;

/// The largest file a link takes, before compression.
pub const MAX_KIB: Knob = Knob {
    name: "logShareMaxKib",
    built_in: 4096,
    min: 256,
    max: 8192,
};
/// Links a computer makes in a day (the service counts per address too).
pub const PER_DAY: Knob = Knob {
    name: "logSharePerDay",
    built_in: 20,
    min: 1,
    max: 100,
};
/// Links kept in the list; older ones have ended anyway.
const MAX_KEPT: usize = 200;
const FILE: &str = "log-shares.json";
/// The longest cause title and advice the launcher sends with a crash's log.
const MAX_CAUSE_CHARS: usize = 400;

/// What a link is made from.
#[derive(Debug, Clone, PartialEq, Eq, Deserialize)]
#[serde(tag = "type", rename_all = "camelCase")]
pub enum Subject {
    /// A finished game's output and crash report.
    #[serde(rename_all = "camelCase")]
    Run { instance_id: String, run_id: String },
    /// The game lines the console holds now.
    Console,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ShareFile {
    pub name: String,
    pub text: String,
    pub lines: usize,
    pub bytes: usize,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Preview {
    pub id: String,
    pub files: Vec<ShareFile>,
    pub removed: scrub::Counts,
    pub max_bytes: usize,
    /// The installation's name, kept for the list of links.
    #[serde(skip)]
    instance: Option<String>,
    /// The crash's cause, for the page's diagnosis.
    #[serde(skip)]
    kind: Option<String>,
}

/// A link the player made, as the frontend shows it.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Link {
    pub id: String,
    pub url: String,
    pub file: String,
    pub instance: Option<String>,
    pub created_at: DateTime<Utc>,
    pub expires_at: DateTime<Utc>,
}

/// A link with its delete key, as kept on disk.
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
struct Kept {
    #[serde(flatten)]
    link: Link,
    delete_key: String,
}

#[derive(Debug, Default, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
struct Book {
    #[serde(default)]
    links: Vec<Kept>,
    /// When links were made, for the day's limit (the last day's only).
    #[serde(default)]
    made: Vec<DateTime<Utc>>,
}

/// The cause's words as the crash panel shows them, in the player's language.
#[derive(Debug, Clone, Deserialize)]
pub struct CauseWords {
    pub title: String,
    pub fix: String,
}

pub struct LogShares {
    previews: Mutex<HashMap<String, Preview>>,
    /// One at a time: the list on disk is read and written whole.
    book: Mutex<()>,
}

impl Default for LogShares {
    fn default() -> Self {
        Self::new()
    }
}

/// A link's id as the service makes them: eight letters and digits.
pub fn valid_id(id: &str) -> bool {
    id.len() == 8 && id.bytes().all(|b| b.is_ascii_alphanumeric())
}

fn link_url(id: &str) -> String {
    format!("https://{LOG_SHARE_HOST}/{id}")
}

fn plain(text: &str, max: usize) -> Option<String> {
    let text: String = text.chars().filter(|c| !c.is_control()).collect();
    let text = text.trim();
    (!text.is_empty() && text.chars().count() <= max).then(|| text.to_owned())
}

impl LogShares {
    pub fn new() -> Self {
        Self {
            previews: Mutex::new(HashMap::new()),
            book: Mutex::new(()),
        }
    }

    fn path(state: &AppState) -> LauncherResult<PathBuf> {
        Ok(state.require_data_root()?.path().join(FILE))
    }

    fn read(path: &Path) -> Book {
        std::fs::read(path)
            .ok()
            .and_then(|b| serde_json::from_slice(&b).ok())
            .unwrap_or_default()
    }

    fn write(path: &Path, book: &Book) -> LauncherResult<()> {
        let bytes = serde_json::to_vec_pretty(book)
            .map_err(|_| LauncherError::internal("Couldn’t save the list of log links."))?;
        crate::storage::atomic::write_private(path, &bytes)
            .map_err(|e| LauncherError::from_io(&e, "Saving the list of log links"))
    }

    /// What a link would show, scrubbed, for the player to read first.
    pub fn preview(
        &self,
        state: &AppState,
        subject: &Subject,
        home: Option<&Path>,
    ) -> LauncherResult<Preview> {
        let root = state.require_data_root()?;
        let cx = crate::reports::scrub_context(state, &root, home);
        let max = MAX_KIB.get() as usize * 1024;
        let mut removed = scrub::Counts::default();
        let mut files = Vec::new();
        let mut add = |name: &str, text: &str| {
            // The newest part: errors are at the end.
            let (text, counts) = scrub::text(&crate::reports::newest(text, max), &cx);
            removed.add(counts);
            if !text.trim().is_empty() {
                files.push(ShareFile {
                    name: name.to_owned(),
                    lines: text.lines().count(),
                    bytes: text.len(),
                    text,
                });
            }
        };
        let (instance, kind) = match subject {
            Subject::Run {
                instance_id,
                run_id,
            } => {
                let run = crate::reports::valid_uuid(run_id)?;
                let instance_id: crate::storage::paths::InstanceId =
                    instance_id.parse().map_err(|_| {
                        LauncherError::invalid_input(
                            "The launcher doesn’t recognize this game session.",
                        )
                    })?;
                let logs = root.run_logs(run);
                if !logs.is_dir() {
                    return Err(LauncherError::invalid_input(
                        "The output from this game session isn’t kept anymore.",
                    ));
                }
                // The crash report first: it says most in the fewest lines.
                if let Some(text) =
                    crate::reports::read_text(&logs.join(crate::launch::crash::REPORT_COPY))
                {
                    add(crate::launch::crash::REPORT_COPY, &text);
                }
                if let Some(text) = crate::reports::read_text(&logs.join("output.log")) {
                    add("latest.log", &crate::console::fold_text(&text));
                }
                let kept: Value =
                    crate::reports::read_text(&logs.join(crate::launch::crash::DIAGNOSIS_FILE))
                        .and_then(|t| serde_json::from_str(&t).ok())
                        .unwrap_or(Value::Null);
                let kind = kept["diagnosis"]["kind"]
                    .as_str()
                    .filter(|k| {
                        k.len() <= 40 && k.bytes().all(|b| b.is_ascii_lowercase() || b == b'_')
                    })
                    .map(str::to_owned);
                let name = state.instance(instance_id).map(|i| i.display_name.clone());
                (name, kind)
            }
            Subject::Console => {
                let mut text = String::new();
                let mut after = 0;
                loop {
                    let page = state.read_console(after).page;
                    if page.entries.is_empty() {
                        break;
                    }
                    for entry in &page.entries {
                        if entry.source == crate::console::Source::Game {
                            text.push_str(&entry.text);
                            text.push('\n');
                        }
                    }
                    after = page.last_seq;
                }
                add("console.log", &text);
                (None, None)
            }
        };
        if files.is_empty() {
            return Err(LauncherError::invalid_input(
                "There’s no game log to share yet.",
            ));
        }
        let preview = Preview {
            id: uuid::Uuid::new_v4().to_string(),
            files,
            removed,
            max_bytes: max,
            instance,
            kind,
        };
        let mut previews = self.previews.lock().unwrap_or_else(PoisonError::into_inner);
        if previews.len() > 20 {
            previews.clear();
        }
        previews.insert(preview.id.clone(), preview.clone());
        Ok(preview)
    }

    /// Sends the chosen file and keeps the link.
    pub async fn create(
        &self,
        state: &AppState,
        preview_id: &str,
        file: &str,
        language: &str,
        cause: Option<CauseWords>,
    ) -> LauncherResult<Link> {
        let preview = self
            .previews
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .get(preview_id)
            .cloned()
            .ok_or_else(|| {
                LauncherError::invalid_input("This preview has expired. Open it again.")
            })?;
        let chosen = preview
            .files
            .iter()
            .find(|f| f.name == file)
            .ok_or_else(|| LauncherError::invalid_input("This file isn’t in the preview."))?;
        let path = Self::path(state)?;
        let now = Utc::now();
        {
            let _book = self.book.lock().unwrap_or_else(PoisonError::into_inner);
            let book = Self::read(&path);
            let today = book
                .made
                .iter()
                .filter(|t| now.signed_duration_since(**t) < chrono::Duration::days(1))
                .count();
            if today as u64 >= PER_DAY.get() {
                return Err(LauncherError::invalid_input(
                    "You’ve made a lot of log links today. Try again tomorrow.",
                ));
            }
        }
        // The launcher's language: crashlog.dev shows its page in it where it has the
        // words, else in the source language.
        let lang = crate::i18n::tag(language);
        let cause = match (&preview.kind, cause) {
            (Some(kind), Some(words)) => match (
                plain(&words.title, MAX_CAUSE_CHARS),
                plain(&words.fix, MAX_CAUSE_CHARS * 2),
            ) {
                (Some(title), Some(fix)) => {
                    Some(json!({ "kind": kind, "title": title, "fix": fix }))
                }
                _ => None,
            },
            _ => None,
        };
        let mut body = json!({ "name": chosen.name, "lang": lang, "text": chosen.text });
        if let Some(cause) = cause {
            body["cause"] = cause;
        }
        let gzip = crate::reports::gzip(&serde_json::to_vec(&body).unwrap_or_default());
        let client = PublicClient::new(SourcePolicy::LogShare, state.app_version())?;
        let url = url::Url::parse(&format!("https://{LOG_SHARE_HOST}/v1/logs"))
            .map_err(|_| LauncherError::internal("The link service address isn’t valid."))?;
        let request = client
            .post(&url)?
            .header(reqwest::header::CONTENT_TYPE, "application/json")
            .header(reqwest::header::CONTENT_ENCODING, "gzip")
            .timeout(Duration::from_secs(60))
            .body(gzip);
        let response = crate::connectivity::send(request)
            .await
            .map_err(|e| e.launcher_error())?;
        let status = response.status().as_u16();
        match status {
            201 => {}
            429 => {
                return Err(LauncherError::invalid_input(
                    "You’ve made a lot of log links today. Try again tomorrow.",
                ));
            }
            413 => {
                return Err(LauncherError::invalid_input(
                    "This log is too big to share as a link.",
                ));
            }
            422 => {
                return Err(LauncherError::invalid_input(
                    "This file doesn’t look like a game log.",
                ));
            }
            _ => {
                return Err(crate::net::status_error(
                    response.status(),
                    "The log link service",
                ));
            }
        }
        let answer = response
            .bytes()
            .await
            .map_err(|e| crate::net::map_transport_error(&e))?;
        let made = made_from(&answer)?;
        let link = Link {
            url: link_url(&made.id),
            id: made.id,
            file: chosen.name.clone(),
            instance: preview.instance.clone(),
            created_at: now,
            expires_at: made.expires,
        };
        let _book = self.book.lock().unwrap_or_else(PoisonError::into_inner);
        let mut book = Self::read(&path);
        book.made
            .retain(|t| now.signed_duration_since(*t) < chrono::Duration::days(1));
        book.made.push(now);
        book.links.retain(|k| k.link.expires_at > now);
        book.links.insert(
            0,
            Kept {
                link: link.clone(),
                delete_key: made.key,
            },
        );
        book.links.truncate(MAX_KEPT);
        Self::write(&path, &book)?;
        Ok(link)
    }

    /// The links still alive, newest first.
    pub fn list(&self, state: &AppState) -> LauncherResult<Vec<Link>> {
        let path = Self::path(state)?;
        let _book = self.book.lock().unwrap_or_else(PoisonError::into_inner);
        let now = Utc::now();
        Ok(Self::read(&path)
            .links
            .into_iter()
            .filter(|k| k.link.expires_at > now)
            .map(|k| k.link)
            .collect())
    }

    /// "Delete now": the service deletes it, then the list forgets it. A link the
    /// service no longer has is forgotten too.
    pub async fn delete(&self, state: &AppState, id: &str) -> LauncherResult<()> {
        if !valid_id(id) {
            return Err(LauncherError::invalid_input("Unknown link."));
        }
        let path = Self::path(state)?;
        let key = {
            let _book = self.book.lock().unwrap_or_else(PoisonError::into_inner);
            Self::read(&path)
                .links
                .iter()
                .find(|k| k.link.id == id)
                .map(|k| k.delete_key.clone())
                .ok_or_else(|| LauncherError::invalid_input("Unknown link."))?
        };
        let client = PublicClient::new(SourcePolicy::LogShare, state.app_version())?;
        let url = url::Url::parse(&format!("https://{LOG_SHARE_HOST}/v1/logs/{id}"))
            .map_err(|_| LauncherError::invalid_input("Unknown link."))?;
        let request = client
            .delete(&url)?
            .header("X-Delete-Key", key)
            .timeout(Duration::from_secs(30));
        let response = crate::connectivity::send(request)
            .await
            .map_err(|e| e.launcher_error())?;
        if !matches!(response.status().as_u16(), 204 | 404) {
            return Err(crate::net::status_error(
                response.status(),
                "The log link service",
            ));
        }
        let _book = self.book.lock().unwrap_or_else(PoisonError::into_inner);
        let mut book = Self::read(&path);
        book.links.retain(|k| k.link.id != id);
        Self::write(&path, &book)
    }

    /// The address of one of the player's own links, for the browser.
    pub fn url_of(&self, state: &AppState, id: &str) -> LauncherResult<String> {
        if !valid_id(id) {
            return Err(LauncherError::invalid_input("Unknown link."));
        }
        let known = self.list(state)?.iter().any(|l| l.id == id);
        if known {
            Ok(link_url(id))
        } else {
            Err(LauncherError::invalid_input("Unknown link."))
        }
    }
}

struct Made {
    id: String,
    key: String,
    expires: DateTime<Utc>,
}

/// The service's answer, checked: a plain id, a hex key, an end within 90 days.
fn made_from(body: &[u8]) -> LauncherResult<Made> {
    let bad =
        || LauncherError::internal("The log link service sent a reply the launcher didn’t expect.");
    if body.len() > 4096 {
        return Err(bad());
    }
    let answer: Value = serde_json::from_slice(body).map_err(|_| bad())?;
    let id = answer["id"]
        .as_str()
        .filter(|id| valid_id(id))
        .ok_or_else(bad)?;
    let key = answer["deleteKey"]
        .as_str()
        .filter(|k| k.len() == 48 && k.bytes().all(|b| b.is_ascii_hexdigit()))
        .ok_or_else(bad)?;
    let now = Utc::now();
    let expires = answer["expiresAt"]
        .as_i64()
        .and_then(|t| DateTime::from_timestamp(t, 0))
        .filter(|t| *t > now && *t <= now + chrono::Duration::days(91))
        .ok_or_else(bad)?;
    Ok(Made {
        id: id.to_owned(),
        key: key.to_owned(),
        expires,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_a_sound_answer_makes_a_link() {
        let soon = (Utc::now() + chrono::Duration::days(30)).timestamp();
        let key = "a".repeat(48);
        let good = json!({ "id": "k7Q2mX9a", "deleteKey": key, "expiresAt": soon, "url": "x" });
        let made = made_from(good.to_string().as_bytes()).unwrap();
        assert_eq!(made.id, "k7Q2mX9a");
        assert_eq!(link_url(&made.id), "https://crashlog.dev/k7Q2mX9a");
        for bad in [
            json!({ "id": "../evil", "deleteKey": key, "expiresAt": soon }),
            json!({ "id": "k7Q2mX9a/x", "deleteKey": key, "expiresAt": soon }),
            json!({ "id": "k7Q2mX9a", "deleteKey": "zz", "expiresAt": soon }),
            json!({ "id": "k7Q2mX9a", "deleteKey": key, "expiresAt": 1 }),
            json!({ "id": "k7Q2mX9a", "deleteKey": key, "expiresAt": soon * 2 }),
            json!({ "id": "k7Q2mX9a", "deleteKey": key }),
            json!([]),
        ] {
            assert!(made_from(bad.to_string().as_bytes()).is_err(), "{bad}");
        }
        assert!(made_from(b"not json").is_err());
        assert!(made_from(&vec![b' '; 5000]).is_err());
    }

    #[test]
    fn ids_and_words_are_checked() {
        assert!(valid_id("k7Q2mX9a"));
        for id in [
            "",
            "k7Q2mX9",
            "k7Q2mX9a1",
            "k7Q2mX9/",
            "k7Q2 X9a",
            "../../..",
        ] {
            assert!(!valid_id(id), "{id}");
        }
        assert_eq!(
            plain("  Mod failed\u{7}  ", 40).as_deref(),
            Some("Mod failed")
        );
        assert_eq!(plain("", 40), None);
        assert_eq!(plain(&"x".repeat(41), 40), None);
    }

    #[test]
    fn subjects_take_only_known_shapes() {
        let run: Subject =
            serde_json::from_value(json!({ "type": "run", "instanceId": "a", "runId": "b" }))
                .unwrap();
        assert!(matches!(run, Subject::Run { .. }));
        let console: Subject = serde_json::from_value(json!({ "type": "console" })).unwrap();
        assert_eq!(console, Subject::Console);
        for bad in [
            json!({ "type": "file", "path": "/etc/passwd" }),
            json!({}),
            json!("console"),
        ] {
            assert!(serde_json::from_value::<Subject>(bad).is_err());
        }
    }

    #[test]
    fn knobs_stay_in_their_bounds() {
        assert!(MAX_KIB.from(&json!({ "logShareMaxKib": 1_000_000 })) == MAX_KIB.built_in);
        assert_eq!(MAX_KIB.from(&json!({ "logShareMaxKib": 1024 })), 1024);
        assert_eq!(
            PER_DAY.from(&json!({ "logSharePerDay": 0 })),
            PER_DAY.built_in
        );
    }
}
