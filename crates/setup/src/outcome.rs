//! How an install went, for the anonymous statistics, decided as text
//! and tested on every system.
//!
//! One record per run of the installer's window, sent when the window closes and
//! only when the player pressed "Install" and statistics stay on: the installer's
//! switch, the launcher's settings and the choices it has not read yet
//! ([`crate::reason::asks`]). Nothing names the computer or the player: a random batch
//! used once, the day, the work, and fixed words: the outcome and the step it ended
//! at, the kind of install, where WebView2 came from, whether Windows asked for an
//! administrator, the Windows line, the processor, the time as a range, the tries and
//! the launcher version this installer puts in, whether the game look was on, and a
//! failure's number (Windows'
//! error, an exit code, an HTTP status). `--silent` sends nothing.

use std::time::Duration;

pub const PATH: &str = "/v1/install";

/// How the run ended, in the service's words.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Ended {
    /// Installed and the launcher opened (or was not asked to).
    Done,
    /// Installed, but the launcher's window did not show in time.
    NotOpened,
    Failed(Step),
    /// The player stopped it: during the download, Microsoft's installer or the files.
    Canceled(Step),
    /// Windows asked for an administrator and the player said no, and nothing was
    /// installed after.
    AdminDeclined,
}

/// Where a run stopped.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Step {
    /// WebView2's download.
    Download,
    /// WebView2's file could not be written.
    DownloadDisk,
    /// The downloaded file was not Microsoft's.
    Signature,
    /// Microsoft's installer ended without WebView2.
    Webview,
    /// The program folder, or Windows' administrator step.
    Folder,
    /// The NSIS package.
    Package,
    /// This build has no launcher inside.
    NoPackage,
    /// The data folder's pointer or the choices.
    Choices,
    /// The files were being copied.
    Files,
}

impl Ended {
    pub fn word(self) -> &'static str {
        match self {
            Ended::Done => "done",
            Ended::NotOpened => "not_opened",
            Ended::Failed(_) => "failed",
            Ended::Canceled(_) => "canceled",
            Ended::AdminDeclined => "admin_declined",
        }
    }

    pub fn step(self) -> &'static str {
        match self {
            Ended::Failed(s) | Ended::Canceled(s) => s.word(),
            _ => "none",
        }
    }
}

impl Step {
    pub fn word(self) -> &'static str {
        match self {
            Step::Download => "download",
            Step::DownloadDisk => "download_disk",
            Step::Signature => "signature",
            Step::Webview => "webview",
            Step::Folder => "folder",
            Step::Package => "package",
            Step::NoPackage => "no_package",
            Step::Choices => "choices",
            Step::Files => "files",
        }
    }
}

/// What kind of install the player started.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Kind {
    Fresh,
    /// Over an older launcher, or one whose version cannot be read.
    Update,
    /// The same version again.
    Reinstall,
}

impl Kind {
    pub fn word(self) -> &'static str {
        match self {
            Kind::Fresh => "fresh",
            Kind::Update => "update",
            Kind::Reinstall => "reinstall",
        }
    }
}

/// Where WebView2 came from.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum Webview {
    /// Already on the computer.
    #[default]
    Had,
    Microsoft,
    /// Our mirror, when Microsoft did not answer.
    Mirror,
    /// Downloaded by an earlier try and kept.
    Kept,
    /// The run ended before WebView2 was in place.
    Missing,
}

impl Webview {
    pub fn word(self) -> &'static str {
        match self {
            Webview::Had => "had",
            Webview::Microsoft => "microsoft",
            Webview::Mirror => "mirror",
            Webview::Kept => "kept",
            Webview::Missing => "missing",
        }
    }

    /// From the source `webview::fetch` took the file from: its place in
    /// `webview::sources` (Microsoft first, then the mirror), `None` for the file an
    /// earlier try kept.
    pub fn from_source(source: Option<usize>) -> Self {
        match source {
            Some(0) => Webview::Microsoft,
            Some(_) => Webview::Mirror,
            None => Webview::Kept,
        }
    }
}

/// Whether Windows asked for an administrator.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum Admin {
    #[default]
    None,
    Granted,
    /// Declined at least once in this run.
    Declined,
}

impl Admin {
    pub fn word(self) -> &'static str {
        match self {
            Admin::None => "none",
            Admin::Granted => "granted",
            Admin::Declined => "declined",
        }
    }
}

/// The Windows line from its major version and build: 11 from build 22000 on.
pub fn windows_word(major: Option<u32>, build: Option<u32>) -> &'static str {
    match (major, build) {
        (Some(10), Some(b)) if b >= 22_000 => "11",
        (Some(10), Some(_)) => "10",
        _ => "other",
    }
}

/// The build number Windows keeps as text, only when it is a plain number.
pub fn build_number(text: Option<&str>) -> Option<u32> {
    let text = text?.trim();
    (!text.is_empty() && text.len() <= 6 && text.bytes().all(|b| b.is_ascii_digit()))
        .then(|| text.parse().ok())
        .flatten()
}

pub fn arch_word(arm64: bool) -> &'static str {
    if arm64 { "arm64" } else { "x64" }
}

/// From the first press of "Install" to the end, as a range.
pub fn time_range(took: Duration) -> &'static str {
    match took.as_secs() {
        0..30 => "0-30s",
        30..60 => "30-60s",
        60..120 => "1-2m",
        120..300 => "2-5m",
        300..900 => "5-15m",
        _ => "15m+",
    }
}

pub fn tries_range(tries: u32) -> &'static str {
    match tries {
        0 | 1 => "1",
        2 => "2",
        _ => "3+",
    }
}

/// The package's exit codes of its own (`src-tauri/nsis/hooks.nsh`): a program's file
/// could not be written. Its plain 2 is then Tauri's template giving up.
pub const PACKAGE_WRITE: i32 = 101;
/// The written file could not take the old one's place.
#[cfg(test)]
pub const PACKAGE_PLACE: i32 = 102;
/// The package ended well and the launcher is not there: an antivirus took it. Said by
/// this installer, not by the package.
pub const PACKAGE_GONE: i32 = 103;
/// Windows' `ERROR_DISK_FULL`.
const DISK_FULL: i32 = 112;

/// Why the package failed, as exactly as can be told: a file it could not write on a
/// disk with less room than the launcher takes (`need`) is a full disk.
pub fn package_code(code: Option<i32>, free: Option<u64>, need: Option<u64>) -> Option<i32> {
    match (code, free, need) {
        (Some(PACKAGE_WRITE), Some(free), Some(need)) if free < need => Some(DISK_FULL),
        _ => code,
    }
}

/// One run as it is sent.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Outcome {
    pub ended: Ended,
    pub kind: Kind,
    pub webview: Webview,
    pub admin: Admin,
    pub windows: &'static str,
    pub arch: &'static str,
    pub took: Duration,
    pub tries: u32,
    /// The launcher version this installer puts in.
    pub version: String,
    /// A failed run's number (stage 4): Windows' error, an exit code of the
    /// package or of Microsoft's installer, or the download's HTTP status.
    pub code: Option<i64>,
    /// The game look was on (`look.rs`), to compare it with the usual one.
    pub game_look: bool,
}

/// The request's body: words only, besides the batch, the day and the nonce.
pub fn body(batch: &str, day: &str, nonce: &str, o: &Outcome) -> String {
    serde_json::json!({
        "schema": 1,
        "batch": batch,
        "day": day,
        "nonce": nonce,
        "result": o.ended.word(),
        "step": o.ended.step(),
        "kind": o.kind.word(),
        "webview": o.webview.word(),
        "admin": o.admin.word(),
        "windows": o.windows,
        "arch": o.arch,
        "time": time_range(o.took),
        "tries": tries_range(o.tries),
        "version": o.version,
        "code": o.code,
        "look": if o.game_look { "game" } else { "plain" },
    })
    .to_string()
}

/// Whether the record may go: the installer's switch on, and the launcher's own
/// settings (an earlier install's) and unread choices not saying off.
pub fn sends(switch_on: bool, saved: &crate::reason::Saved) -> bool {
    switch_on && crate::reason::asks(saved)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_failed_package_says_why() {
        let need = Some(50_000_000);
        let full = package_code(Some(PACKAGE_WRITE), Some(4096), need);
        assert_eq!(full, Some(112));
        // Room enough: something holds the file.
        let held = package_code(Some(PACKAGE_WRITE), Some(60_000_000), need);
        assert_eq!(held, Some(PACKAGE_WRITE));
        // Unknown room or size says nothing more.
        assert_eq!(package_code(Some(PACKAGE_WRITE), None, need), Some(101));
        assert_eq!(package_code(Some(PACKAGE_WRITE), Some(1), None), Some(101));
        for other in [None, Some(2), Some(PACKAGE_PLACE), Some(PACKAGE_GONE)] {
            assert_eq!(package_code(other, Some(1), need), other);
        }
    }

    #[test]
    fn the_package_ends_with_these_codes() {
        let hooks = include_str!("../../../src-tauri/nsis/hooks.nsh");
        for (name, code) in [
            ("LAUNCHER_EXIT_WRITE", PACKAGE_WRITE),
            ("LAUNCHER_EXIT_PLACE", PACKAGE_PLACE),
        ] {
            assert!(
                hooks.contains(&format!("!define {name} {code}\n")),
                "{name}"
            );
            assert!(
                hooks.contains(&format!("SetErrorLevel ${{{name}}}\n")),
                "{name}"
            );
        }
    }

    fn outcome(ended: Ended) -> Outcome {
        Outcome {
            ended,
            kind: Kind::Fresh,
            webview: Webview::Had,
            admin: Admin::None,
            windows: "11",
            arch: "x64",
            took: Duration::from_secs(42),
            tries: 1,
            version: "0.1.0".into(),
            code: None,
            game_look: false,
        }
    }

    #[test]
    fn the_body_holds_words_only() {
        let text = body(
            "b",
            "2026-11-02",
            "7",
            &outcome(Ended::Failed(Step::Signature)),
        );
        let v: serde_json::Value = serde_json::from_str(&text).unwrap();
        assert_eq!(v["schema"], 1);
        assert_eq!(v["result"], "failed");
        assert_eq!(v["step"], "signature");
        assert_eq!(v["time"], "30-60s");
        assert_eq!(v["tries"], "1");
        assert_eq!(v.as_object().unwrap().len(), 16);
        assert_eq!(v["look"], "plain");
        assert_eq!(v["code"], serde_json::Value::Null);
        let mut failed = outcome(Ended::Failed(Step::Package));
        failed.code = Some(-2_147_024_891);
        let v: serde_json::Value = serde_json::from_str(&body("b", "d", "1", &failed)).unwrap();
        assert_eq!(v["code"], -2_147_024_891);
        let v: serde_json::Value =
            serde_json::from_str(&body("b", "d", "1", &outcome(Ended::Done))).unwrap();
        assert_eq!(v["step"], "none");
        let v: serde_json::Value = serde_json::from_str(&body(
            "b",
            "d",
            "1",
            &outcome(Ended::Canceled(Step::Download)),
        ))
        .unwrap();
        assert_eq!(
            (v["result"].as_str(), v["step"].as_str()),
            (Some("canceled"), Some("download"))
        );
        assert_eq!(Ended::AdminDeclined.word(), "admin_declined");
    }

    #[test]
    fn ranges_and_windows_lines() {
        assert_eq!(time_range(Duration::from_secs(0)), "0-30s");
        assert_eq!(time_range(Duration::from_secs(119)), "1-2m");
        assert_eq!(time_range(Duration::from_secs(299)), "2-5m");
        assert_eq!(time_range(Duration::from_secs(86_400)), "15m+");
        assert_eq!(tries_range(0), "1");
        assert_eq!(tries_range(2), "2");
        assert_eq!(tries_range(9), "3+");
        assert_eq!(windows_word(Some(10), Some(19045)), "10");
        assert_eq!(windows_word(Some(10), Some(26100)), "11");
        assert_eq!(windows_word(Some(10), None), "other");
        assert_eq!(windows_word(None, Some(26100)), "other");
        assert_eq!(build_number(Some(" 26100 ")), Some(26100));
        for junk in [
            None,
            Some(""),
            Some("26100.1"),
            Some("-1"),
            Some("12345678"),
            Some("abc"),
        ] {
            assert_eq!(build_number(junk), None, "{junk:?}");
        }
        assert_eq!(arch_word(true), "arm64");
        assert_eq!(Webview::from_source(Some(0)), Webview::Microsoft);
        assert_eq!(Webview::from_source(Some(1)), Webview::Mirror);
        assert_eq!(Webview::from_source(None), Webview::Kept);
    }

    #[test]
    fn nothing_goes_while_statistics_are_off_anywhere() {
        use crate::reason::Saved;
        use crate::remove::Read;
        let saved = |settings: Option<&str>, choices: Option<&str>| {
            let read = |t: Option<&str>| t.map_or(Read::Missing, |t| Read::Text(t.to_owned()));
            Saved {
                settings: read(settings),
                backup: Read::Missing,
                choices: vec![read(choices)],
            }
        };
        assert!(sends(true, &saved(None, None)));
        assert!(!sends(false, &saved(None, None)));
        assert!(!sends(true, &saved(Some(r#"{"stats":false}"#), None)));
        assert!(!sends(
            true,
            &saved(None, Some(r#"{"schemaVersion":1,"stats":false}"#))
        ));
        assert!(!sends(true, &saved(Some("garbage"), None)));
        assert!(sends(true, &saved(Some(r#"{"stats":true}"#), None)));
    }
}
