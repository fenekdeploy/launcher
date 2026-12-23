//! What the installer sends to the crash service when the player asks: a failed
//! install or removal with this run's short log ("Tell us" on the failure screen), and the
//! uninstaller's typed answer to "Why are you uninstalling?". Decided as text and tested
//! on every system; `win::unwork` posts it.
//!
//! Each goes as one report of the source `installer` (`services/crash/src/model.rs`
//! `INSTALLER_KINDS`) under a random ID used once, never the computer's or the player's:
//! the installer's version, Windows' line and build, the processor, the window's language
//! and the failure's step and number, or the answer itself. The log holds fixed step
//! names and numbers only (`log.rs`). The report carries the work the service asks for
//! (`services/crash/src/work.rs`).

use crate::reason::sha256;

/// The crash service and the path reports go to.
pub const HOST: &str = "crash.lapi.sh";
pub const PATH: &str = "/v1/reports";
/// The header the work goes in.
pub const WORK_HEADER: &str = "Launcher-Work";
/// Zero bits done unless the service asks for more, and the most done.
pub const DEFAULT_BITS: u32 = 20;
pub const MAX_BITS: u32 = 26;
/// The longest answer the uninstaller takes (the service's `MAX_UNINSTALL_NOTE_CHARS`).
pub const MAX_NOTE: usize = 500;
/// The log's lines sent with a failure, the last ones of this run.
pub const MAX_LOG_LINES: usize = 80;

/// The facts every report carries.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Facts {
    /// This installer's version.
    pub version: String,
    /// `10.0.<build>`, or `10` when the build is unknown.
    pub windows: String,
    pub arch: &'static str,
    /// The window's language tag.
    pub locale: &'static str,
}

/// What a report is about.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum About {
    /// A failed install: its step (`outcome::Step::word`) and number, and the log.
    Install {
        step: &'static str,
        code: Option<i64>,
        log: String,
    },
    /// A failed removal: its number and the log.
    Removal { code: Option<i64>, log: String },
    /// The uninstaller's typed answer.
    Note(String),
}

/// The report's body under the random `id`.
pub fn body(id: &str, facts: &Facts, about: &About) -> String {
    let number = |code: &Option<i64>| code.map_or_else(|| "none".to_owned(), |c| c.to_string());
    let (kind, signature, note, log) = match about {
        About::Install { step, code, log } => (
            "setup_failed",
            format!("{step}:{}", number(code)),
            String::new(),
            Some(log),
        ),
        About::Removal { code, log } => (
            "uninstall_failed",
            format!("remove:{}", number(code)),
            String::new(),
            Some(log),
        ),
        About::Note(text) => ("uninstall_note", String::new(), clean_note(text), None),
    };
    let files: Vec<serde_json::Value> = log
        .filter(|l| !l.is_empty())
        .map(|l| serde_json::json!({ "name": crate::log::FILE_NAME, "text": l }))
        .into_iter()
        .collect();
    serde_json::json!({
        "schema": 1,
        "installId": id,
        "launcher": {
            "version": facts.version,
            "os": "windows",
            "osVersion": facts.windows,
            "arch": facts.arch,
            "locale": facts.locale,
            "bundle": "setup",
        },
        "source": "installer",
        "kind": kind,
        "signature": signature,
        "note": note,
        "files": files,
    })
    .to_string()
}

/// The answer as sent: its whitespace in single spaces, no control characters, at most
/// [`MAX_NOTE`] characters.
pub fn clean_note(text: &str) -> String {
    text.split_whitespace()
        .collect::<Vec<_>>()
        .join(" ")
        .chars()
        .filter(|c| !c.is_control())
        .take(MAX_NOTE)
        .collect()
}

/// The last [`MAX_LOG_LINES`] lines of a log.
pub fn log_tail(lines: &[String]) -> String {
    let from = lines.len().saturating_sub(MAX_LOG_LINES);
    lines[from..].join("\n")
}

fn zeros(digest: &[u8]) -> u32 {
    let mut bits = 0;
    for byte in digest {
        if *byte == 0 {
            bits += 8;
        } else {
            return bits + byte.leading_zeros();
        }
    }
    bits
}

/// The work header for `id` on `day`: a nonce whose SHA-256 of
/// `crash.lapi.sh|<id>|<day>|<nonce>` starts with `bits` zero bits.
pub fn work(id: &str, day: &str, bits: u32) -> String {
    let prefix = format!("{HOST}|{id}|{day}|");
    let nonce = (0u64..)
        .map(|n| n.to_string())
        .find(|nonce| zeros(&sha256(format!("{prefix}{nonce}").as_bytes())) >= bits)
        .unwrap_or_default();
    format!("{id}:{day}:{nonce}")
}

/// What the service answered.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Reply {
    /// Stored, under the service's own ID.
    Stored(String),
    /// More work asked: the bits, if we do that many.
    Work(u32),
    Failed,
}

pub fn reply(status: u16, body: &str) -> Reply {
    let value = serde_json::from_str::<serde_json::Value>(body).ok();
    match status {
        201 => value
            .as_ref()
            .and_then(|v| v.get("id")?.as_str())
            .filter(|id| id.len() == 36 && id.bytes().all(|b| b.is_ascii_hexdigit() || b == b'-'))
            .map_or(Reply::Failed, |id| Reply::Stored(id.to_ascii_lowercase())),
        428 => value
            .filter(|v| v.get("error").and_then(|e| e.as_str()) == Some("work"))
            .and_then(|v| v.get("bits")?.as_u64())
            .and_then(|b| u32::try_from(b).ok())
            .filter(|b| (1..=MAX_BITS).contains(b))
            .map_or(Reply::Failed, Reply::Work),
        _ => Reply::Failed,
    }
}

/// The number the player gives us: the stored report's first eight letters, as
/// `3F2A-91C4`, which the panel finds the report by.
pub fn number(id: &str) -> String {
    let head: String = id
        .chars()
        .filter(char::is_ascii_hexdigit)
        .take(8)
        .collect::<String>()
        .to_ascii_uppercase();
    match head.len() {
        8 => format!("{}-{}", &head[..4], &head[4..]),
        _ => head,
    }
}

/// A letter typed into the answer; whether it changed.
pub fn type_char(note: &mut String, c: char) -> bool {
    if c.is_control() || note.chars().count() >= MAX_NOTE {
        return false;
    }
    note.push(c);
    true
}

/// Text pasted into the answer, its lines joined; whether it changed.
pub fn paste(note: &mut String, text: &str) -> bool {
    let room = MAX_NOTE.saturating_sub(note.chars().count());
    let flat: String = text
        .chars()
        .map(|c| if c.is_whitespace() { ' ' } else { c })
        .filter(|c| !c.is_control())
        .take(room)
        .collect();
    note.push_str(&flat);
    !flat.is_empty()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn facts() -> Facts {
        Facts {
            version: "1.2.6".into(),
            windows: "10.0.22631".into(),
            arch: "x64",
            locale: "ru",
        }
    }

    const ID: &str = "0b6f3c1e-8f0a-4d7b-9c2e-5a1d2e3f4a5b";

    #[test]
    fn a_failure_carries_its_step_number_and_log_and_nothing_else() {
        let about = About::Install {
            step: "package",
            code: Some(2),
            log: "package_exit code=2".into(),
        };
        let v: serde_json::Value = serde_json::from_str(&body(ID, &facts(), &about)).unwrap();
        assert_eq!(v["source"], "installer");
        assert_eq!(v["kind"], "setup_failed");
        assert_eq!(v["signature"], "package:2");
        assert_eq!(v["installId"], ID);
        assert_eq!(v["files"][0]["name"], "fenek-setup.log");
        assert_eq!(v["note"], "");
        assert_eq!(v["launcher"]["os"], "windows");
        let removal = About::Removal {
            code: None,
            log: String::new(),
        };
        let v: serde_json::Value = serde_json::from_str(&body(ID, &facts(), &removal)).unwrap();
        assert_eq!(v["signature"], "remove:none");
        assert_eq!(v["files"], serde_json::json!([]));
    }

    #[test]
    fn an_answer_is_sent_flat_and_bounded() {
        let note = About::Note(format!("Didn't\n find\t shaders {}", "ж".repeat(600)));
        let v: serde_json::Value = serde_json::from_str(&body(ID, &facts(), &note)).unwrap();
        let sent = v["note"].as_str().unwrap();
        assert!(sent.starts_with("Didn't find shaders ж"));
        assert_eq!(sent.chars().count(), MAX_NOTE);
        assert_eq!(v["kind"], "uninstall_note");
        assert_eq!(v["files"], serde_json::json!([]));
    }

    #[test]
    fn typing_and_pasting_stop_at_the_limit() {
        let mut note = String::new();
        assert!(type_char(&mut note, 'a'));
        assert!(!type_char(&mut note, '\u{8}'));
        assert!(paste(&mut note, "b\r\nc\u{1b}"));
        assert_eq!(note, "ab  c");
        assert!(paste(&mut note, &"x".repeat(1000)));
        assert_eq!(note.chars().count(), MAX_NOTE);
        assert!(!type_char(&mut note, 'y'));
        assert!(!paste(&mut note, "z"));
    }

    #[test]
    fn the_work_and_the_answers_read_as_the_service_says() {
        let header = work(ID, "2026-12-20", 8);
        let (rest, nonce) = header.rsplit_once(':').unwrap();
        assert_eq!(rest, format!("{ID}:2026-12-20"));
        let digest = sha256(format!("{HOST}|{ID}|2026-12-20|{nonce}").as_bytes());
        assert!(zeros(&digest) >= 8);
        assert_eq!(
            reply(201, &format!(r#"{{"id":"{ID}"}}"#)),
            Reply::Stored(ID.into())
        );
        assert_eq!(reply(201, r#"{"id":"<b>"}"#), Reply::Failed);
        assert_eq!(reply(200, "<html>"), Reply::Failed);
        assert_eq!(reply(428, r#"{"error":"work","bits":22}"#), Reply::Work(22));
        assert_eq!(reply(428, r#"{"error":"work","bits":60}"#), Reply::Failed);
        assert_eq!(number(ID), "0B6F-3C1E");
        assert_eq!(number("ab"), "AB");
    }

    #[test]
    fn the_log_tail_keeps_the_last_lines() {
        let lines: Vec<String> = (0..100).map(|i| format!("l{i}")).collect();
        let tail = log_tail(&lines);
        assert!(tail.starts_with("l20\n") && tail.ends_with("l99"));
        assert_eq!(log_tail(&[]), "");
    }
}
