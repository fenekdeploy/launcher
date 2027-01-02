//! What the installer sends to the crash service when the player asks: a failed
//! install or removal with this run's short log ("Tell us" on the failure screen), and the
//! uninstaller's "Done" under "Why are you uninstalling?": the reason, the player's
//! words, and the logs while the box is ticked. Decided as text and tested on every system;
//! `win::unwork` posts it.
//!
//! Each goes as one report of the source `installer` (`services/crash/src/model.rs`
//! `INSTALLER_KINDS`) under a random ID used once, never the computer's or the player's:
//! the installer's version, Windows' line and build, the processor, the window's language
//! and the failure's step and number, or the answer itself. The log holds fixed step
//! names and numbers only (`log.rs`). The launcher's and the last game's logs are the
//! launcher's own words, scrubbed by it before the uninstaller sees them
//! (`src-tauri/src/reports/uninstall.rs`). The report carries the work the service asks for
//! (`services/crash/src/work.rs`).

use crate::reason::{REASONS, sha256};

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
/// Asks the launcher for its logs (`src-tauri/src/reports/uninstall.rs` `ARG`).
pub const LOGS_ARG: &str = "--uninstall-report";
/// The launcher's whole answer at most: its files hold up to 900 KiB, some of it escaped.
pub const MAX_LOGS: usize = 4 * 1024 * 1024;
/// The files taken from it, and all their text.
const MAX_FILES: usize = 8;
const MAX_TEXT: usize = 1000 * 1024;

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
    /// A failed removal: the code on the window, if there is one, and the log.
    Removal { code: Option<String>, log: String },
    /// A launcher the uninstaller could not mend: the code on the window and the log.
    Mending { code: String, log: String },
    /// The uninstaller's answer.
    Goodbye(Box<Goodbye>),
}

/// The server in front of the service refuses a body past 2 MB. A control character of a
/// log takes six bytes in JSON, so bounded texts alone do not keep it there.
const MAX_BODY: usize = 1_900_000;

/// What "Done" sends from the uninstaller's last screen.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Goodbye {
    /// The answer picked, by its place in `reason::REASONS`.
    pub reason: Option<usize>,
    pub note: String,
    /// While "Send logs" is ticked: this run's log, and the launcher's when it gave them.
    pub logs: Option<(String, Leaving)>,
}

impl Goodbye {
    /// Whether there is anything to send here. A reason alone is counted by the
    /// statistics (`reason.rs`) while they are on (`counted`).
    pub fn worth_sending(&self, counted: bool) -> bool {
        self.logs.is_some()
            || !clean_note(&self.note).is_empty()
            || (self.reason.is_some() && !counted)
    }
}

/// The launcher's answer to [`LOGS_ARG`], read strictly: what the service would refuse is
/// left out, so one odd word does not lose the rest.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Leaving {
    pub game: Option<Game>,
    pub crash: String,
    pub played: Option<String>,
    pub graphics: String,
    pub memory_gib: String,
    pub webview: String,
    pub files: Vec<File>,
}

#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Game {
    pub version: String,
    pub loader: String,
    pub loader_version: String,
    pub java: String,
    pub device: String,
    pub mods: u32,
}

#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct File {
    pub name: String,
    pub text: String,
}

/// Reads the launcher's line; nothing for a launcher that said nothing or something else.
pub fn leaving(line: &str) -> Leaving {
    let word = |v: &str, max: usize| {
        v.len() <= max
            && v.bytes()
                .all(|b| b.is_ascii_alphanumeric() || matches!(b, b'_' | b'-' | b'.' | b'+'))
    };
    let text = |v: &str, max: usize| v.len() <= max && !v.chars().any(char::is_control);
    let v: serde_json::Value = serde_json::from_str(line.trim()).unwrap_or_default();
    let said = |v: &serde_json::Value, key: &str| {
        let word = v.get(key).and_then(|w| w.as_str());
        word.unwrap_or_default().to_owned()
    };
    let mut l = Leaving {
        game: v.get("game").filter(|g| g.is_object()).map(|g| Game {
            version: said(g, "version"),
            loader: said(g, "loader"),
            loader_version: said(g, "loaderVersion"),
            java: said(g, "java"),
            device: said(g, "device"),
            mods: g
                .get("mods")
                .and_then(serde_json::Value::as_u64)
                .and_then(|n| u32::try_from(n).ok())
                .unwrap_or(0),
        }),
        crash: said(&v, "crash"),
        played: Some(said(&v, "played")).filter(|p| !p.is_empty()),
        graphics: said(&v, "graphics"),
        memory_gib: said(&v, "memoryGiB"),
        webview: said(&v, "webview"),
        files: v
            .get("files")
            .and_then(|f| f.as_array())
            .into_iter()
            .flatten()
            .map(|f| File {
                name: said(f, "name"),
                text: said(f, "text"),
            })
            .collect(),
    };
    l.game = l.game.filter(|g| {
        text(&g.version, 60)
            && text(&g.loader, 20)
            && text(&g.loader_version, 60)
            && text(&g.java, 60)
            && text(&g.device, 120)
    });
    l.played = l.played.filter(|p| text(p, 40));
    for v in [&mut l.crash, &mut l.graphics] {
        if !word(v, 40) {
            v.clear();
        }
    }
    let ranges = ["<4", "4-8", "8-16", "16-32", "32+", "unknown"];
    if !ranges.contains(&l.memory_gib.as_str()) {
        l.memory_gib.clear();
    }
    if !text(&l.webview, 60) {
        l.webview.clear();
    }
    let mut room = MAX_TEXT;
    l.files.retain(|f| {
        let fits = !f.name.is_empty() && word(&f.name, 80) && f.text.len() <= room;
        if fits {
            room -= f.text.len();
        }
        fits
    });
    l.files.truncate(MAX_FILES);
    l
}

/// The report's body under the random `id`.
pub fn body(id: &str, facts: &Facts, about: &About) -> String {
    let number = |code: &Option<i64>| code.map_or_else(|| "none".to_owned(), |c| c.to_string());
    let own_log = |log: &str| {
        (!log.is_empty()).then(|| File {
            name: crate::log::FILE_NAME.to_owned(),
            text: log.to_owned(),
        })
    };
    let mut report = serde_json::json!({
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
        "note": "",
    });
    let (kind, signature, files) = match about {
        About::Install { step, code, log } => (
            "setup_failed",
            format!("{step}:{}", number(code)),
            own_log(log).into_iter().collect(),
        ),
        About::Removal { code, log } => (
            "uninstall_failed",
            format!("remove:{}", code.as_deref().unwrap_or("none")),
            own_log(log).into_iter().collect(),
        ),
        About::Mending { code, log } => (
            "uninstall_failed",
            format!("mend:{code}"),
            own_log(log).into_iter().collect(),
        ),
        About::Goodbye(g) => {
            report["note"] = clean_note(&g.note).into();
            let mut files = Vec::new();
            if let Some((log, l)) = &g.logs {
                report["launcher"]["memoryGiB"] = l.memory_gib.as_str().into();
                report["launcher"]["webview"] = l.webview.as_str().into();
                report["game"] = l.game.as_ref().map_or(serde_json::Value::Null, |g| {
                    serde_json::json!({
                        "version": g.version,
                        "loader": g.loader,
                        "loaderVersion": g.loader_version,
                        "java": g.java,
                        "device": g.device,
                        "mods": g.mods,
                    })
                });
                report["summary"] = serde_json::json!({
                    "crash": l.crash,
                    "played": l.played.as_deref().unwrap_or_default(),
                    "graphics": l.graphics,
                });
                files.extend(l.files.iter().cloned());
                files.extend(own_log(log));
            }
            let reason = g.reason.and_then(|i| REASONS.get(i)).copied();
            (
                "uninstall_note",
                reason.unwrap_or_default().to_owned(),
                files,
            )
        }
    };
    report["kind"] = kind.into();
    report["signature"] = signature.into();
    fitted(report, files)
}

/// The report with as many of its files as [`MAX_BODY`] takes: the game's long output goes
/// first, then the rest from the last. The answer itself always goes.
fn fitted(mut report: serde_json::Value, mut files: Vec<File>) -> String {
    loop {
        report["files"] = files
            .iter()
            .map(|f| serde_json::json!({ "name": f.name, "text": f.text }))
            .collect();
        let body = report.to_string();
        if body.len() <= MAX_BODY || files.is_empty() {
            return body;
        }
        match files.iter().position(|f| f.name == "output.log") {
            Some(output) => files.remove(output),
            None => files.pop().unwrap_or_default(),
        };
    }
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

/// A letter typed into a field of `most` characters; whether it changed.
pub fn type_char(note: &mut String, most: usize, c: char) -> bool {
    if c.is_control() || note.chars().count() >= most {
        return false;
    }
    note.push(c);
    true
}

/// Text pasted into such a field, its lines joined; whether it changed.
pub fn paste(note: &mut String, most: usize, text: &str) -> bool {
    let room = most.saturating_sub(note.chars().count());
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
            code: Some("E-32".into()),
            log: String::new(),
        };
        let v: serde_json::Value = serde_json::from_str(&body(ID, &facts(), &removal)).unwrap();
        assert_eq!(v["signature"], "remove:E-32");
        assert_eq!(v["files"], serde_json::json!([]));
        let mending = About::Mending {
            code: "P-32".into(),
            log: "mend put".into(),
        };
        let v: serde_json::Value = serde_json::from_str(&body(ID, &facts(), &mending)).unwrap();
        assert_eq!(v["kind"], "uninstall_failed");
        assert_eq!(v["signature"], "mend:P-32");
        assert_eq!(v["files"][0]["text"], "mend put");
    }

    fn sent(goodbye: Goodbye) -> serde_json::Value {
        serde_json::from_str(&body(ID, &facts(), &About::Goodbye(Box::new(goodbye)))).unwrap()
    }

    #[test]
    fn an_answer_is_sent_flat_and_bounded() {
        let v = sent(Goodbye {
            note: format!("Didn't\n find\t shaders {}", "ж".repeat(600)),
            ..Goodbye::default()
        });
        let note = v["note"].as_str().unwrap();
        assert!(note.starts_with("Didn't find shaders ж"));
        assert_eq!(note.chars().count(), MAX_NOTE);
        assert_eq!(v["kind"], "uninstall_note");
        assert_eq!(v["signature"], "");
        assert_eq!(v["files"], serde_json::json!([]));
        // Without the box ticked nothing of the computer goes.
        assert!(v.get("game").is_none() && v.get("summary").is_none());
        assert!(v["launcher"].get("memoryGiB").is_none());
    }

    #[test]
    fn the_logs_go_with_the_reason_as_the_launcher_gave_them() {
        let line = r#"{"game":{"version":"1.21.1","loader":"fabric","loaderVersion":"0.16.9","java":"21","device":"","mods":3},"crash":"missing_dependency","played":"2026-12-28T05:00:00Z","graphics":"nvidia","memoryGiB":"8-16","webview":"131.0.1","files":[{"name":"output.log","text":"a line"},{"name":"../x","text":"no"}]}"#;
        let v = sent(Goodbye {
            reason: Some(0),
            note: String::new(),
            logs: Some(("shown".into(), leaving(&format!("{line}\r\n")))),
        });
        assert_eq!(v["signature"], "crash");
        assert_eq!(v["game"]["loaderVersion"], "0.16.9");
        assert_eq!(v["summary"]["crash"], "missing_dependency");
        assert_eq!(v["launcher"]["memoryGiB"], "8-16");
        let names: Vec<_> = v["files"]
            .as_array()
            .unwrap()
            .iter()
            .map(|f| f["name"].as_str().unwrap())
            .collect();
        assert_eq!(names, ["output.log", crate::log::FILE_NAME]);
        // A launcher that does not start any more: this run's log alone.
        let v = sent(Goodbye {
            logs: Some(("shown".into(), leaving(""))),
            ..Goodbye::default()
        });
        assert_eq!(v["files"].as_array().unwrap().len(), 1);
        assert_eq!(v["game"], serde_json::Value::Null);
    }

    #[test]
    fn a_body_too_large_for_the_server_loses_its_logs_and_never_the_answer() {
        let file = |name: &str, n: usize| File {
            name: name.into(),
            text: "\u{1}".repeat(n),
        };
        let with = |files: Vec<File>| {
            let goodbye = Goodbye {
                note: "it crashed".into(),
                logs: Some((
                    String::new(),
                    Leaving {
                        files,
                        ..Leaving::default()
                    },
                )),
                ..Goodbye::default()
            };
            let text = body(ID, &facts(), &About::Goodbye(Box::new(goodbye)));
            assert!(text.len() <= MAX_BODY);
            let v: serde_json::Value = serde_json::from_str(&text).unwrap();
            assert_eq!(v["note"], "it crashed");
            v["files"]
                .as_array()
                .unwrap()
                .iter()
                .map(|f| f["name"].as_str().unwrap().to_owned())
                .collect::<Vec<_>>()
        };
        let small = || file("diagnosis.json", 10);
        assert_eq!(
            with(vec![
                small(),
                file("output.log", 320_000),
                file("a.log", 90_000)
            ]),
            ["diagnosis.json", "a.log"]
        );
        assert_eq!(
            with(vec![
                small(),
                file("a.log", 200_000),
                file("b.log", 200_000)
            ]),
            ["diagnosis.json", "a.log"]
        );
        assert!(with(vec![file("a.log", 400_000)]).is_empty());
    }

    #[test]
    fn odd_words_of_the_launcher_are_left_out() {
        for junk in ["", "garbage", "[]", "5", r#"{"files":5}"#] {
            assert_eq!(leaving(junk), Leaving::default(), "{junk:?}");
        }
        let odd = leaving(
            r#"{"crash":"two words","graphics":"<b>","memoryGiB":"12","webview":"a\u0007","game":{"version":"a\nb"},"files":[{"name":"","text":"x"}]}"#,
        );
        assert_eq!(odd, Leaving::default());
        let big = serde_json::json!({ "files": [
            { "name": "a.log", "text": "x".repeat(MAX_TEXT) },
            { "name": "b.log", "text": "y" },
        ]});
        assert_eq!(leaving(&big.to_string()).files.len(), 1);
    }

    #[test]
    fn nothing_is_sent_when_nothing_was_answered() {
        let with = |reason, note: &str, logs: bool| Goodbye {
            reason,
            note: note.into(),
            logs: logs.then(Default::default),
        };
        for counted in [true, false] {
            assert!(!with(None, " \n", false).worth_sending(counted));
            assert!(with(None, "slow", false).worth_sending(counted));
            // The box alone is enough: it is ticked in sight, by "Done".
            assert!(with(None, "", true).worth_sending(counted));
        }
        // A reason alone is counted once, wherever it can be.
        assert!(!with(Some(1), "", false).worth_sending(true));
        assert!(with(Some(1), "", false).worth_sending(false));
    }

    #[test]
    fn typing_and_pasting_stop_at_the_limit() {
        let mut note = String::new();
        assert!(type_char(&mut note, MAX_NOTE, 'a'));
        assert!(!type_char(&mut note, MAX_NOTE, '\u{8}'));
        assert!(paste(&mut note, MAX_NOTE, "b\r\nc\u{1b}"));
        assert_eq!(note, "ab  c");
        assert!(paste(&mut note, MAX_NOTE, &"x".repeat(1000)));
        assert_eq!(note.chars().count(), MAX_NOTE);
        assert!(!type_char(&mut note, MAX_NOTE, 'y'));
        assert!(!paste(&mut note, MAX_NOTE, "z"));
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
