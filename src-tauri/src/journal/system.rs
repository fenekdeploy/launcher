//! The system's own record of how the launcher's last session ended (stage 2),
//! looked for when a session did not close: what the launcher could not write itself
//! when it was ended from outside or died in native code.
//!
//! - Windows: the Application log's events 1000 (Application Error: the module,
//!   exception code and offset) and 1002 (Application Hang) of the launcher's
//!   process, read with the system's `wevtutil`.
//! - macOS: the crash report (`.ips`, or `.crash` text on macOS 11) of the launcher's process in
//!   `~/Library/Logs/DiagnosticReports`: the exception, the termination reason and
//!   the crashed thread's frames.
//! - Android: why it ended the launcher's process (`LauncherExit.kt`): its reason, a
//!   native crash's frames, an ANR's main thread, a Kotlin or Java crash's class and
//!   frames; an end Android makes of any app out of sight is not offered.
//! - Linux keeps no such record by default.
//!
//! Only the process's own record is taken, matched by its ID; paths are left out.

// Both readers are tested on every system; each is used only on its own.
#![allow(dead_code)]

use chrono::{DateTime, Utc};

/// The longest record kept.
const MAX_TEXT: usize = 6000;
/// Frames of the crashed thread kept.
const MAX_FRAMES: usize = 30;

/// What the system recorded of a process's end.
#[derive(Clone)]
pub struct Record {
    pub text: String,
    /// Why it ended, when the system says (a phone's reason).
    pub cause: Option<String>,
    /// Ended as the system ends any app out of sight: not offered.
    pub quiet: bool,
}

/// The system's record of the process `pid`, started at `started_at`.
pub fn record_of(pid: u32, started_at: DateTime<Utc>) -> Option<Record> {
    imp::record_of(pid, started_at)
}

fn plain_record(text: Option<String>) -> Option<Record> {
    text.map(|text| Record {
        text,
        cause: None,
        quiet: false,
    })
}

/// The launcher's own program name, as the system's records name it.
#[cfg(any(windows, target_os = "macos"))]
fn own_name() -> Option<String> {
    let exe = std::env::current_exe().ok()?;
    Some(exe.file_name()?.to_string_lossy().into_owned())
}

/// A value without paths, control characters or length.
fn plain(value: &str) -> Option<String> {
    let value = value.trim();
    if value.is_empty() || value.contains('\\') || value.contains('/') {
        return None;
    }
    Some(
        value
            .chars()
            .map(|c| if c.is_control() { ' ' } else { c })
            .take(200)
            .collect(),
    )
}

fn bounded(lines: Vec<String>) -> Option<String> {
    if lines.is_empty() {
        return None;
    }
    Some(lines.join("\n").chars().take(MAX_TEXT).collect())
}

fn unescape(text: &str) -> String {
    text.replace("&lt;", "<")
        .replace("&gt;", ">")
        .replace("&quot;", "\"")
        .replace("&apos;", "'")
        .replace("&amp;", "&")
}

/// Windows events (`wevtutil qe … /f:xml`) of the process `pid` of the program
/// `program`.
pub(super) fn from_events(xml: &str, pid: u32, program: &str) -> Option<String> {
    use std::sync::LazyLock;
    static EVENT: LazyLock<regex::Regex> =
        LazyLock::new(|| regex::Regex::new(r"<Event[\s>]").expect("valid"));
    static ID: LazyLock<regex::Regex> =
        LazyLock::new(|| regex::Regex::new(r"<EventID[^>]*>(\d+)</EventID>").expect("valid"));
    static DATA: LazyLock<regex::Regex> = LazyLock::new(|| {
        regex::Regex::new(r#"<Data(?:\s+Name=['"]([^'"]*)['"])?\s*>([^<]*)</Data>"#).expect("valid")
    });
    const ERROR: [&str; 15] = [
        "AppName",
        "AppVersion",
        "AppTimeStamp",
        "ModuleName",
        "ModuleVersion",
        "ModuleTimeStamp",
        "ExceptionCode",
        "FaultingOffset",
        "ProcessId",
        "ProcessCreationTime",
        "AppPath",
        "ModulePath",
        "ReportId",
        "PackageFullName",
        "PackageRelativeAppId",
    ];
    const HANG: [&str; 10] = [
        "AppName",
        "AppVersion",
        "ProcessId",
        "StartTime",
        "TerminationTime",
        "AppPath",
        "ReportId",
        "PackageFullName",
        "PackageRelativeAppId",
        "HangType",
    ];
    let decimal = pid.to_string();
    let mut lines = Vec::new();
    for event in EVENT.split(xml).skip(1) {
        let Some(id) = ID.captures(event).and_then(|c| c.get(1)) else {
            continue;
        };
        let (title, names) = match id.as_str() {
            "1000" => ("Windows Application Error (event 1000)", &ERROR[..]),
            "1002" => ("Windows Application Hang (event 1002)", &HANG[..]),
            _ => continue,
        };
        let values: Vec<(Option<String>, String)> = DATA
            .captures_iter(event)
            .map(|c| {
                (
                    c.get(1).map(|n| n.as_str().to_owned()),
                    unescape(c.get(2).map_or("", |v| v.as_str())),
                )
            })
            .collect();
        // The number stands in its own field, in hexadecimal with `0x` or without it;
        // a named field may hold it in decimal too.
        let ours = values
            .iter()
            .any(|(_, v)| v.trim().eq_ignore_ascii_case(program))
            && values.iter().enumerate().any(|(i, (name, v))| {
                let v = v.trim();
                let field = name
                    .as_deref()
                    .filter(|n| !n.is_empty())
                    .or_else(|| names.get(i).copied());
                let digits = v
                    .strip_prefix("0x")
                    .or_else(|| v.strip_prefix("0X"))
                    .unwrap_or(v);
                field == Some("ProcessId")
                    && (v == decimal || u32::from_str_radix(digits, 16).is_ok_and(|n| n == pid))
            });
        if !ours {
            continue;
        }
        lines.push(title.to_owned());
        for (i, (name, value)) in values.iter().enumerate() {
            let name = name
                .clone()
                .filter(|n| !n.is_empty())
                .or_else(|| names.get(i).map(|n| (*n).to_owned()))
                .unwrap_or_else(|| format!("Value{i}"));
            if let (Some(name), Some(value)) = (plain(&name), plain(value)) {
                lines.push(format!("  {name}: {value}"));
            }
        }
    }
    bounded(lines)
}

/// A macOS crash report (`.ips`: a header line of JSON, then the report's JSON)
/// of the process `pid`.
pub(super) fn from_ips(text: &str, pid: u32) -> Option<String> {
    use serde_json::Value;
    let (head, body) = text.split_once('\n')?;
    let head: Value = serde_json::from_str(head).ok()?;
    let body: Value = serde_json::from_str(body).ok()?;
    if body.get("pid").and_then(Value::as_u64) != Some(u64::from(pid)) {
        return None;
    }
    let word = |v: Option<&Value>| v.and_then(Value::as_str).and_then(plain);
    let mut lines = vec![format!(
        "macOS crash report (bug type {})",
        word(head.get("bug_type")).unwrap_or_default()
    )];
    if let Some(exception) = body.get("exception") {
        let parts: Vec<String> = ["type", "signal", "codes", "subtype"]
            .iter()
            .filter_map(|k| word(exception.get(*k)).map(|v| format!("{k} {v}")))
            .collect();
        lines.push(format!("  exception: {}", parts.join(", ")));
    }
    if let Some(termination) = body.get("termination") {
        let parts: Vec<String> = ["namespace", "indicator", "byProc"]
            .iter()
            .filter_map(|k| word(termination.get(*k)).map(|v| format!("{k} {v}")))
            .collect();
        lines.push(format!("  termination: {}", parts.join(", ")));
    }
    let images: Vec<String> = body
        .get("usedImages")
        .and_then(Value::as_array)
        .map(|all| {
            all.iter()
                .map(|i| word(i.get("name")).unwrap_or_else(|| "?".to_owned()))
                .collect()
        })
        .unwrap_or_default();
    let faulting = body.get("faultingThread").and_then(Value::as_u64);
    let thread = faulting.and_then(|n| {
        body.get("threads")
            .and_then(Value::as_array)
            .and_then(|t| t.get(usize::try_from(n).ok()?))
    });
    if let Some(thread) = thread {
        lines.push(format!(
            "  crashed thread {}{}:",
            faulting.unwrap_or_default(),
            word(thread.get("name"))
                .or_else(|| word(thread.get("queue")))
                .map(|n| format!(" ({n})"))
                .unwrap_or_default()
        ));
        let frames = thread.get("frames").and_then(Value::as_array);
        for frame in frames.into_iter().flatten().take(MAX_FRAMES) {
            let image = frame
                .get("imageIndex")
                .and_then(Value::as_u64)
                .and_then(|i| images.get(usize::try_from(i).ok()?))
                .map_or("?", String::as_str);
            let offset = frame
                .get("imageOffset")
                .and_then(Value::as_u64)
                .unwrap_or_default();
            let symbol = word(frame.get("symbol"))
                .map(|s| format!(" {s}"))
                .unwrap_or_default();
            lines.push(format!("    {image} +0x{offset:x}{symbol}"));
        }
    }
    bounded(lines)
}

/// A macOS 11 crash report (`.crash`, plain text; later systems write `.ips`) of the
/// process `pid`: its exception lines and the crashed thread's frames, no paths.
pub(super) fn from_crash(text: &str, pid: u32) -> Option<String> {
    let field = |name: &str| {
        text.lines()
            .find_map(|l| l.strip_prefix(name)?.strip_prefix(':'))
            .map(str::trim)
    };
    let own = field("Process").and_then(|p| p.rsplit_once('[')?.1.strip_suffix(']'));
    if own.and_then(|p| p.trim().parse::<u32>().ok()) != Some(pid) {
        return None;
    }
    let mut lines = vec!["macOS crash report".to_owned()];
    for name in [
        "Exception Type",
        "Exception Codes",
        "Termination Reason",
        "Crashed Thread",
    ] {
        if let Some(value) = field(name).and_then(plain) {
            lines.push(format!("  {name}: {value}"));
        }
    }
    let frames = text
        .lines()
        .skip_while(|l| !(l.starts_with("Thread ") && l.contains(" Crashed")))
        .skip(1)
        .take_while(|l| !l.trim().is_empty())
        .take(MAX_FRAMES);
    for frame in frames {
        // "0   libsystem_kernel.dylib   0x00007fff2038e462 __pthread_kill + 10"
        let mut parts = frame.split_whitespace().skip(1);
        let (Some(image), Some(_address)) = (parts.next().and_then(plain), parts.next()) else {
            continue;
        };
        let symbol = plain(&parts.collect::<Vec<_>>().join(" "))
            .map(|s| format!(" {s}"))
            .unwrap_or_default();
        lines.push(format!("    {image}{symbol}"));
    }
    bounded(lines)
}

#[cfg(windows)]
mod imp {
    use std::path::Path;
    use std::process::{Command, Stdio};
    use std::time::{Duration, Instant};

    use chrono::{DateTime, Utc};

    pub fn record_of(pid: u32, started_at: DateTime<Utc>) -> Option<super::Record> {
        use std::os::windows::process::CommandExt;
        let root = std::env::var_os("SystemRoot")?;
        let program = Path::new(&root).join("System32").join("wevtutil.exe");
        let query = format!(
            "/q:*[System[(EventID=1000 or EventID=1002) and TimeCreated[@SystemTime>='{}']]]",
            started_at.format("%Y-%m-%dT%H:%M:%S%.3fZ")
        );
        let mut child = Command::new(program)
            .args(["qe", "Application", &query, "/f:xml", "/c:50"])
            .creation_flags(crate::lifecycle::child::WINDOWS_NO_WINDOW)
            .stdin(Stdio::null())
            .stdout(Stdio::piped())
            .stderr(Stdio::null())
            .spawn()
            .ok()?;
        let mut stdout = child.stdout.take()?;
        let reader = std::thread::spawn(move || {
            use std::io::Read;
            let mut text = String::new();
            let _ = stdout
                .by_ref()
                .take(4 * 1024 * 1024)
                .read_to_string(&mut text);
            text
        });
        let deadline = Instant::now() + Duration::from_secs(20);
        loop {
            match child.try_wait() {
                Ok(Some(_)) => break,
                Ok(None) if Instant::now() < deadline => {
                    std::thread::sleep(Duration::from_millis(100));
                }
                _ => {
                    let _ = child.kill();
                    let _ = child.wait();
                    break;
                }
            }
        }
        let text = reader.join().ok()?;
        super::plain_record(super::from_events(&text, pid, &super::own_name()?))
    }
}

#[cfg(target_os = "macos")]
mod imp {
    use std::fs;
    use std::io::Read;
    use std::path::PathBuf;

    use chrono::{DateTime, Utc};

    pub fn record_of(pid: u32, started_at: DateTime<Utc>) -> Option<super::Record> {
        let home = std::env::var_os("HOME").map(PathBuf::from)?;
        let dir = home.join("Library/Logs/DiagnosticReports");
        let name = super::own_name()?;
        let since = std::time::SystemTime::from(started_at);
        for entry in fs::read_dir(dir).ok()?.flatten() {
            let file = entry.file_name().to_string_lossy().into_owned();
            // `.crash`: macOS 11's own plain text.
            let ips = file.ends_with(".ips");
            if !file.starts_with(&name) || !(ips || file.ends_with(".crash")) {
                continue;
            }
            let fresh = entry
                .metadata()
                .and_then(|m| m.modified())
                .is_ok_and(|m| m >= since);
            if !fresh {
                continue;
            }
            let mut text = String::new();
            let Ok(file) = fs::File::open(entry.path()) else {
                continue;
            };
            if file
                .take(4 * 1024 * 1024)
                .read_to_string(&mut text)
                .is_err()
            {
                continue;
            }
            let record = if ips {
                super::from_ips(&text, pid)
            } else {
                super::from_crash(&text, pid)
            };
            if let Some(record) = record {
                return super::plain_record(Some(record));
            }
        }
        None
    }
}

#[cfg(target_os = "android")]
mod imp {
    use chrono::{DateTime, Utc};

    pub fn record_of(pid: u32, _started_at: DateTime<Utc>) -> Option<super::Record> {
        let exit = crate::launch::android::launcher_exit(pid)?;
        Some(super::Record {
            text: exit.text(),
            cause: Some(exit.exit.reason.clone()),
            quiet: exit.quiet(),
        })
    }
}

#[cfg(not(any(windows, target_os = "macos", target_os = "android")))]
mod imp {
    use chrono::{DateTime, Utc};

    pub fn record_of(_pid: u32, _started_at: DateTime<Utc>) -> Option<super::Record> {
        None
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_windows_error_event_of_the_launcher_is_kept_without_paths() {
        let xml = "<Events><Event xmlns='http://schemas.microsoft.com/win/2004/08/events/event'><System><Provider Name='Application Error'/><EventID Qualifiers='0'>1000</EventID></System><EventData><Data>launcher.exe</Data><Data>0.9.0.0</Data><Data>6735f0a1</Data><Data>EmbeddedBrowserWebView.dll</Data><Data>131.0.2903.70</Data><Data>67350000</Data><Data>c0000005</Data><Data>0000000000a1b2c3</Data><Data>0x1f40</Data><Data>0x1db35a0e1f2a3b4</Data><Data>C:\\Users\\Steve\\AppData\\Local\\Launcher\\launcher.exe</Data><Data>C:\\Program Files (x86)\\Microsoft\\EdgeWebView\\x.dll</Data><Data>5f1e2d3c-aaaa-bbbb-cccc-0123456789ab</Data><Data></Data><Data></Data></EventData></Event>\
<Event xmlns='x'><System><EventID>1000</EventID></System><EventData><Data>other.exe</Data><Data>1.0</Data><Data>0</Data><Data>m.dll</Data><Data>1</Data><Data>0</Data><Data>c0000005</Data><Data>0</Data><Data>0x1f40</Data></EventData></Event></Events>";
        let text = from_events(xml, 0x1f40, "Launcher.exe").expect("found");
        assert!(
            text.starts_with("Windows Application Error (event 1000)"),
            "{text}"
        );
        assert!(
            text.contains("ModuleName: EmbeddedBrowserWebView.dll"),
            "{text}"
        );
        assert!(text.contains("ExceptionCode: c0000005"), "{text}");
        assert!(
            !text.contains("Steve") && !text.contains("other.exe"),
            "{text}"
        );
        assert_eq!(text.matches("event 1000").count(), 1);
        assert_eq!(from_events(xml, 7, "launcher.exe"), None, "another process");
        // Some Windows builds leave `0x` out, and another field's number is no process.
        let bare = xml.replace("<Data>0x1f40</Data>", "<Data>1f40</Data>");
        assert!(from_events(&bare, 0x1f40, "launcher.exe").is_some());
        assert_eq!(from_events(xml, 0x6735_f0a1, "launcher.exe"), None);
        assert_eq!(from_events("<Event junk", 7, "launcher.exe"), None);
    }

    #[test]
    fn a_named_hang_event_is_read_by_its_names() {
        let xml = "<Event><System><EventID>1002</EventID></System><EventData><Data Name=\"AppName\">launcher.exe</Data><Data Name=\"ProcessId\">8000</Data><Data Name=\"HangType\">Cross-thread</Data><Data Name=\"Note\">a &amp; b</Data></EventData></Event>";
        let text = from_events(xml, 8000, "launcher.exe").expect("found");
        assert!(text.contains("Application Hang"), "{text}");
        assert!(text.contains("HangType: Cross-thread"), "{text}");
        assert!(text.contains("Note: a & b"), "{text}");
    }

    #[test]
    fn a_macos_crash_report_gives_the_exception_and_the_crashed_frames() {
        let head = r#"{"app_name":"launcher","bug_type":"309","timestamp":"2026-11-13 10:00:00.00 +0300"}"#;
        let body = serde_json::json!({
            "pid": 4242,
            "exception": {"type": "EXC_BAD_ACCESS", "signal": "SIGSEGV", "codes": "0x1, 0x0"},
            "termination": {"namespace": "SIGNAL", "indicator": "Segmentation fault: 11", "byProc": "exc handler"},
            "faultingThread": 1,
            "usedImages": [{"name": "launcher", "path": "/Applications/Launcher.app/Contents/MacOS/launcher"}, {"name": "WebKit"}],
            "threads": [
                {"frames": [{"imageIndex": 0, "imageOffset": 1}]},
                {"name": "tokio-runtime-worker", "frames": [
                    {"imageIndex": 1, "imageOffset": 4096, "symbol": "WebPageProxy::close"},
                    {"imageIndex": 0, "imageOffset": 255},
                    {"imageIndex": 9, "imageOffset": 1, "symbol": "/Users/steve/x"}
                ]}
            ]
        });
        let ips = format!("{head}\n{body}");
        let text = from_ips(&ips, 4242).expect("found");
        assert!(text.contains("bug type 309"), "{text}");
        assert!(
            text.contains("type EXC_BAD_ACCESS, signal SIGSEGV"),
            "{text}"
        );
        assert!(
            text.contains("crashed thread 1 (tokio-runtime-worker)"),
            "{text}"
        );
        assert!(
            text.contains("WebKit +0x1000 WebPageProxy::close"),
            "{text}"
        );
        assert!(text.contains("launcher +0xff"), "{text}");
        assert!(
            !text.contains("steve") && !text.contains("/Applications"),
            "{text}"
        );
        assert_eq!(from_ips(&ips, 1), None, "another process");
        assert_eq!(from_ips("not json\n{}", 4242), None);
    }

    #[test]
    fn a_macos_11_crash_report_gives_the_exception_and_the_crashed_frames() {
        let text = "Process:               Fenek Launcher [4242]\n\
Path:                  /Applications/Fenek Launcher.app/Contents/MacOS/launcher\n\
Exception Type:        EXC_BAD_ACCESS (SIGSEGV)\n\
Exception Codes:       KERN_INVALID_ADDRESS at 0x0000000000000010\n\
Crashed Thread:        2  tokio-runtime-worker\n\
\n\
Thread 0:: Dispatch queue: com.apple.main-thread\n\
0   libsystem_kernel.dylib        \t0x00007fff2038e462 mach_msg_trap + 10\n\
\n\
Thread 2 Crashed:: tokio-runtime-worker\n\
0   com.apple.WebKit              \t0x00007fff3a1b2c3d WebPageProxy::close() + 45\n\
1   launcher                      \t0x000000010a0b0c0d 0x10a000000 + 724013\n\
2   libsystem_pthread.dylib       \t0x00007fff203c18fc _pthread_start + 224\n\
\n\
Thread 3:\n";
        let out = from_crash(text, 4242).expect("found");
        assert!(
            out.contains("Exception Type: EXC_BAD_ACCESS (SIGSEGV)"),
            "{out}"
        );
        assert!(
            out.contains("com.apple.WebKit WebPageProxy::close() + 45"),
            "{out}"
        );
        assert!(
            out.contains("libsystem_pthread.dylib _pthread_start"),
            "{out}"
        );
        assert!(!out.contains("mach_msg_trap"), "{out}");
        assert!(!out.contains("/Applications"), "{out}");
        assert_eq!(from_crash(text, 1), None, "another process");
        assert_eq!(from_crash("nothing", 4242), None);
    }
}
