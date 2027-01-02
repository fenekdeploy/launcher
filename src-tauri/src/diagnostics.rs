//! User-requested diagnostic export.
//!
//! The export is a ZIP built from an explicit file list: a summary of launcher
//! state, job outcomes and the launcher-captured output of recent runs. Account
//! files, tokens, install locks, argument files, worlds, screenshots and game
//! folders are never read. Every text is sanitized again on the way out: the home
//! and data directories are shortened, and anything shaped like a token or a
//! token argument is replaced, even though run logs were redacted when written.

use std::io::{Cursor, Write};
use std::path::Path;
use std::sync::LazyLock;

use chrono::Utc;
use regex::Regex;
use serde_json::{Value, json};

use crate::download::receipt;
use crate::error::{LauncherError, LauncherResult};
use crate::state::AppState;
use crate::storage::paths::DataRoot;

/// Most recent runs whose output is included.
pub const MAX_RUNS: usize = 3;
/// Newest bytes kept from one log file.
pub const MAX_LOG_BYTES: usize = 2 * 1024 * 1024;

/// Localized contents of `README.txt` inside the diagnostic export archive.
pub fn readme(language: &str) -> String {
    crate::i18n::fmt(
        language,
        "files.diagnosticsReadme",
        &[
            ("run", i18n_fmt::Arg::Text("<run>")),
            ("redacted", i18n_fmt::Arg::Text("<redacted>")),
        ],
    )
}

/// Credentials that can show up in logs, each with what replaces it. Not a
/// bare `code=` or `state=`: those are too often ordinary text (exit codes).
static TOKEN_PATTERNS: LazyLock<Vec<(Regex, &'static str)>> = LazyLock::new(|| {
    [
        // JWT-shaped values (Minecraft and Xbox tokens).
        (
            r"eyJ[A-Za-z0-9_-]{8,}\.[A-Za-z0-9_-]{8,}(\.[A-Za-z0-9_-]*)?",
            "<redacted>",
        ),
        // A value following a token-bearing argument or key.
        (
            r"(?i)(--accessToken|access_token|refresh_token|authorization:\s*bearer)([\s=:]+)\S+",
            "$1$2<redacted>",
        ),
        // A bearer token anywhere.
        (r"(?i)\b(bearer)\s+[A-Za-z0-9._~+/=-]{8,}", "$1 <redacted>"),
        // Xbox identity: XBL3.0 x=<user hash>;<token>
        (r"(?i)XBL3\.0\s+x=[^\s;]+;[^\s\x22']+", "XBL3.0 x=<redacted>"),
        // Microsoft compact tickets (d=<token>, t=<token>).
        (r"\b([dt])=EwA[A-Za-z0-9!*%._~+/=-]+", "$1=<redacted>"),
        // Token fields in JSON, with the worlds' tickets, invite codes, RCON
        // passwords and keys (W11).
        (
            r#"(?i)("(?:accessToken|refreshToken|xtoken|RpsTicket|id_token|ticket|inviteCode|rconPassword|secretKey|endpointKey)"\s*:\s*")[^"]*"#,
            "${1}<redacted>",
        ),
        // A world invite as a chat message carries it (`🌍 world <code>`).
        (r"(🌍 world )[A-Za-z0-9_-]{22}\b", "${1}<redacted>"),
        // The server's RCON password as server.properties writes it.
        (r"(?i)(rcon\.password=)\S+", "${1}<redacted>"),
    ]
    .into_iter()
    .filter_map(|(p, r)| Regex::new(p).ok().map(|re| (re, r)))
    .collect()
});

/// Sanitizes free text for export.
pub fn sanitize(text: &str, home: Option<&Path>, data_root: &Path) -> String {
    let mut out = text.to_owned();
    if let Some(root) = data_root.to_str().filter(|r| r.len() > 1) {
        out = out.replace(root, "<data>");
    }
    if let Some(home) = home.and_then(Path::to_str).filter(|h| h.len() > 1)
        && let Ok(word) = Regex::new(&regex::escape(home))
    {
        out = without_home(&out, &word);
    }
    for (pattern, replacement) in TOKEN_PATTERNS.iter() {
        out = pattern.replace_all(&out, *replacement).into_owned();
    }
    out
}

/// `~` in place of the home folder `home` finds. Of a longer name that only starts as its
/// own (`Ana.Smith` beside `Ana`), the whole name goes.
fn without_home(text: &str, home: &Regex) -> String {
    let mut out = String::with_capacity(text.len());
    let mut at = 0;
    for found in home.find_iter(text) {
        if found.start() < at {
            continue;
        }
        out.push_str(&text[at..found.start()]);
        let folder = found.as_str();
        let more = crate::reports::scrub::name_goes_on(
            &text[found.end()..],
            folder.contains(':') || folder.starts_with("/Users/"),
        );
        match folder.rfind(['/', '\\']).filter(|_| more > 0) {
            Some(parent) => {
                out.push_str(&folder[..=parent]);
                out.push_str("<user>");
            }
            None => out.push('~'),
        }
        at = found.end() + more;
    }
    out.push_str(&text[at..]);
    out
}

/// A folder of a Windows computer in the other ways it is written: doubled backslashes
/// (JSON, Java's escapes), forward slashes, letters of another case. None for others,
/// which have one spelling.
fn spellings(folder: &Path) -> Option<Regex> {
    let folder = folder.to_str()?;
    let bytes = folder.as_bytes();
    if !(bytes.len() > 3 && bytes[0].is_ascii_alphabetic() && bytes[1] == b':') {
        return None;
    }
    let parts: Vec<String> = folder
        .split(['\\', '/'])
        .filter(|p| !p.is_empty())
        .map(regex::escape)
        .collect();
    Regex::new(&format!(r"(?i)\b{}", parts.join(r"[\\/]{1,4}"))).ok()
}

/// Free text for the export: [`sanitize`], and the home and data folders however they
/// are written, with the user name of any other home folder.
fn exported(text: &str, home: Option<&Path>, data_root: &Path) -> String {
    let mut out = sanitize(text, home, data_root);
    if let Some(spelled) = spellings(data_root) {
        out = spelled.replace_all(&out, "<data>").into_owned();
    }
    if let Some(spelled) = home.and_then(spellings) {
        out = without_home(&out, &spelled);
    }
    crate::reports::scrub::HOME
        .replace_all(&out, "${1}<user>")
        .into_owned()
}

fn sanitize_value(value: &Value, home: Option<&Path>, root: &Path) -> Value {
    match value {
        Value::String(s) => Value::String(exported(s, home, root)),
        Value::Array(items) => Value::Array(
            items
                .iter()
                .map(|v| sanitize_value(v, home, root))
                .collect(),
        ),
        Value::Object(map) => Value::Object(
            map.iter()
                .map(|(k, v)| (k.clone(), sanitize_value(v, home, root)))
                .collect(),
        ),
        other => other.clone(),
    }
}

fn summary(state: &AppState) -> Value {
    let snapshot = state.snapshot();
    let instances: Vec<Value> = snapshot
        .instances
        .iter()
        .map(|i| {
            json!({
                "id": i.id,
                "versionId": i.version_id,
                "health": i.health,
                "lastResult": i.last_result,
                "maxHeapMib": i.max_heap_mib,
                "resolution": i.resolution,
                "shared": i.shared,
            })
        })
        .collect();
    json!({
        "generatedAt": Utc::now(),
        "appVersion": snapshot.app_version,
        "os": std::env::consts::OS,
        "arch": std::env::consts::ARCH,
        "osVersion": sysinfo::System::long_os_version(),
        "settings": {
            "theme": snapshot.settings.theme,
            "duringGameMode": snapshot.settings.during_game_mode,
            "defaultMaxHeapMib": snapshot.settings.default_max_heap_mib,
            "defaultResolution": snapshot.settings.default_resolution,
        },
        "dataRoot": snapshot.data_root.status,
        "account": {
            "accounts": snapshot.account.auth.accounts.iter().map(|a| a.state).collect::<Vec<_>>(),
            "noTokenProfiles": snapshot.account.notoken_profiles.len(),
            "sessionOnly": snapshot.account.auth.session_only,
        },
        "instances": instances,
        "activeOperation": snapshot.active_operation,
        "currentRun": snapshot.current_run,
        "lastRun": snapshot.last_run,
        "recentOperations": snapshot.recent_operations,
        "storageIssues": snapshot.storage_issues,
        "memory": snapshot.memory.policy,
    })
}

fn jobs(root: &DataRoot) -> Value {
    let receipts = receipt::list(root).unwrap_or_default();
    Value::Array(
        receipts
            .iter()
            .rev()
            .take(20)
            .map(|r| {
                json!({
                    "jobId": r.job_id,
                    "kind": r.kind,
                    "instanceId": r.instance_id,
                    "state": r.state,
                    "errorCode": r.error_code,
                    "createdAt": r.created_at,
                    "finishedAt": r.finished_at,
                    "downloads": r.downloads,
                })
            })
            .collect(),
    )
}

/// Run log directories, newest first; `selected` first if given.
fn run_dirs(root: &DataRoot, selected: Option<&str>) -> Vec<std::path::PathBuf> {
    let runs = root.runs_dir();
    let mut dirs: Vec<(std::time::SystemTime, std::path::PathBuf)> = std::fs::read_dir(&runs)
        .map(|entries| {
            entries
                .flatten()
                .filter(|e| e.file_type().is_ok_and(|t| t.is_dir()))
                .filter(|e| uuid::Uuid::parse_str(&e.file_name().to_string_lossy()).is_ok())
                .map(|e| {
                    let modified = e
                        .metadata()
                        .and_then(|m| m.modified())
                        .unwrap_or(std::time::UNIX_EPOCH);
                    (modified, e.path())
                })
                .collect()
        })
        .unwrap_or_default();
    dirs.sort_by_key(|d| std::cmp::Reverse(d.0));
    let mut ordered: Vec<std::path::PathBuf> = Vec::new();
    if let Some(run) = selected.filter(|r| uuid::Uuid::parse_str(r).is_ok()) {
        let dir = runs.join(run);
        if dir.is_dir() {
            ordered.push(dir);
        }
    }
    for (_, dir) in dirs {
        if !ordered.contains(&dir) {
            ordered.push(dir);
        }
    }
    ordered.truncate(MAX_RUNS);
    ordered
}

/// Builds the export archive in memory.
pub fn build(
    state: &AppState,
    root: &DataRoot,
    run: Option<&str>,
    home: Option<&Path>,
) -> LauncherResult<Vec<u8>> {
    let failed = |_| LauncherError::internal("Couldn’t build the diagnostic export.");
    let mut zip = zip::ZipWriter::new(Cursor::new(Vec::new()));
    let options = zip::write::SimpleFileOptions::default()
        .compression_method(zip::CompressionMethod::Deflated);
    let mut add = |name: &str, bytes: &[u8]| -> LauncherResult<()> {
        zip.start_file(name, options).map_err(failed)?;
        zip.write_all(bytes)
            .map_err(|_| LauncherError::internal("Couldn’t build the diagnostic export."))
    };
    let readme_text = readme(state.settings().language.as_str());
    add("README.txt", readme_text.as_bytes())?;
    let data_root = root.path();
    let pretty = |value: &Value| {
        serde_json::to_vec_pretty(&sanitize_value(value, home, data_root)).unwrap_or_default()
    };
    add("summary.json", &pretty(&summary(state)))?;
    add("jobs.json", &pretty(&jobs(root)))?;
    for dir in run_dirs(root, run) {
        let run_name = dir
            .file_name()
            .map(|n| n.to_string_lossy().into_owned())
            .unwrap_or_default();
        let Ok(entries) = std::fs::read_dir(&dir) else {
            continue;
        };
        let mut files: Vec<_> = entries
            .flatten()
            .map(|e| e.file_name().to_string_lossy().into_owned())
            .filter(|n| {
                (n.starts_with("output") && n.ends_with(".log"))
                    || [
                        crate::launch::crash::DIAGNOSIS_FILE,
                        crate::launch::crash::REPORT_COPY,
                        crate::launch::crash::JVM_ERROR_COPY,
                    ]
                    .contains(&n.as_str())
            })
            .collect();
        files.sort();
        for name in files {
            let Ok(bytes) = std::fs::read(dir.join(&name)) else {
                continue;
            };
            let tail = &bytes[bytes.len().saturating_sub(MAX_LOG_BYTES)..];
            let raw = String::from_utf8_lossy(tail);
            let folded = if name.starts_with("output") {
                crate::console::fold_text(&raw)
            } else {
                raw.into_owned()
            };
            let text = exported(&folded, home, data_root);
            add(&format!("runs/{run_name}/{name}"), text.as_bytes())?;
        }
    }
    let logs = data_root.join("logs");
    if let Ok(bytes) = std::fs::read(logs.join(crate::journal::LOG_FILE)) {
        let tail = &bytes[bytes.len().saturating_sub(MAX_LOG_BYTES)..];
        let text = exported(&String::from_utf8_lossy(tail), home, data_root);
        add("launcher.log", text.as_bytes())?;
    }
    let mut seen_crashes = std::collections::HashSet::new();
    for (idx, failure) in crate::journal::failures(&logs).into_iter().enumerate() {
        let value = serde_json::to_value(&failure).unwrap_or_default();
        let short_id: String = failure
            .id
            .chars()
            .filter(|c| c.is_ascii_alphanumeric())
            .take(8)
            .collect();
        let base = format!(
            "launcher-crashes/{}-{}",
            failure.at.format("%Y%m%dT%H%M%S"),
            crate::console::name(&failure.kind)
        );
        let mut name = if short_id.is_empty() {
            format!("{base}-{idx}.json")
        } else {
            format!("{base}-{short_id}.json")
        };
        if !seen_crashes.insert(name.clone()) {
            name = format!("{base}-{short_id}-{idx}.json");
            seen_crashes.insert(name.clone());
        }
        add(&name, &pretty(&value))?;
    }
    let cursor = zip.finish().map_err(failed)?;
    Ok(cursor.into_inner())
}

#[cfg(test)]
mod tests {
    use std::io::Read;

    use super::*;
    use crate::validation::MemoryPolicy;

    #[test]
    fn tokens_and_private_paths_are_removed() {
        let home = Path::new("/home/jurgen");
        let root = Path::new("/home/jurgen/.local/share/launcher");
        let text = "at /home/jurgen/.local/share/launcher/shared/x.jar user /home/jurgen/Desktop \
                    --accessToken abc.def-123 token eyJhbGciOiJIUzI1NiJ9.eyJzdWIiOiIxMjM0In0.sig \
                    refresh_token=0.AAAA-secret Authorization: Bearer xyz";
        let out = sanitize(text, Some(home), root);
        for leaked in [
            "jurgen",
            "abc.def-123",
            "eyJhbGciOi",
            "0.AAAA-secret",
            "xyz",
        ] {
            assert!(!out.contains(leaked), "{leaked} in {out}");
        }
        assert!(out.contains("<data>/shared/x.jar"));
        assert!(out.contains("~/Desktop"));
        assert!(out.contains("--accessToken <redacted>"));
    }

    #[test]
    fn a_folder_goes_however_it_is_written() {
        let home = Path::new(r"C:\Users\Jurgen B");
        let root = Path::new(r"C:\Users\Jurgen B\AppData\Local\Launcher");
        for text in [
            r"at C:\Users\Jurgen B\Desktop\a.txt",
            r"at C:\\Users\\Jurgen B\\AppData\\Local\\Launcher\\x.jar",
            "at c:/users/jurgen b/Desktop",
            "at file:/C:/Users/Jurgen B/AppData/Local/Launcher/shared",
        ] {
            let out = exported(text, Some(home), root);
            assert!(!out.to_lowercase().contains("jurgen"), "{out}");
        }
        // Another user's home folder keeps no name either.
        let out = exported("at /home/someone/.minecraft", None, Path::new("/nowhere"));
        assert_eq!(out, "at /home/<user>/.minecraft");
    }

    #[test]
    fn a_neighbours_name_that_starts_as_the_own_goes_whole() {
        let root = Path::new("/nowhere");
        for (home, text, hidden) in [
            ("/home/ana", "/home/ana.smith/x", "/home/<user>/x"),
            (
                "/home/ana",
                "no /home/anastasia, sorry",
                "no /home/<user>, sorry",
            ),
            ("/home/ana", "see /home/ana. Then a/b", "see ~. Then a/b"),
            ("/home/ana", "/home/ana is not in a/b", "~ is not in a/b"),
            (
                r"C:\Users\Ana",
                r"C:\Users\Ana Smith\x",
                r"C:\Users\<user>\x",
            ),
            (
                r"C:\Users\Ana",
                r"c:/users/ana.smith/x",
                "c:/users/<user>/x",
            ),
            (r"C:\Users\Ana", r"C:\Users\Ana\x", r"~\x"),
        ] {
            assert_eq!(exported(text, Some(Path::new(home)), root), hidden);
        }
    }

    #[test]
    fn xbox_microsoft_and_json_tokens_are_removed_ordinary_codes_kept() {
        let text = r#"XBL3.0 x=123456;opaque-token-value Bearer opaque.token.value-1 t=EwAAbcdef1234 {"accessToken": "secret-a", "refreshToken":"secret-b"} exit code=1 state=ready"#;
        let out = sanitize(text, None, Path::new("/nowhere"));
        for leaked in [
            "opaque-token-value",
            "opaque.token.value-1",
            "EwAAbcdef",
            "secret-a",
            "secret-b",
        ] {
            assert!(!out.contains(leaked), "{leaked} in {out}");
        }
        assert!(out.contains("exit code=1"), "{out}");
        assert!(out.contains("state=ready"), "{out}");
    }

    #[test]
    fn world_tickets_invites_and_rcon_passwords_are_removed() {
        let text = r#"{"ticket":"tk-secret-1","inviteCode":"AbCdEfGhIjKlMnOpQrStUv","rconPassword":"pw-secret-2"} 🌍 world ZyXwVuTsRqPoNmLkJiHgFe rcon.password=pw-secret-3 rcon.port=25575 {"secretKey": "key-secret-4"}"#;
        let out = sanitize(text, None, Path::new("/nowhere"));
        for leaked in [
            "tk-secret-1",
            "AbCdEfGhIjKlMnOpQrStUv",
            "pw-secret-2",
            "ZyXwVuTsRqPoNmLkJiHgFe",
            "pw-secret-3",
            "key-secret-4",
        ] {
            assert!(!out.contains(leaked), "{leaked} in {out}");
        }
        assert!(out.contains("🌍 world <redacted>"), "{out}");
        assert!(out.contains("rcon.port=25575"), "{out}");
    }

    #[test]
    fn the_archive_contains_only_the_listed_files() {
        let dir = tempfile::tempdir().unwrap();
        let root = DataRoot::new(dir.path().join("data")).unwrap();
        let state = AppState::initialize(
            Ok(root.clone()),
            "0.1.0",
            MemoryPolicy::from_physical_bytes(16 * 1024 * 1024 * 1024),
            Box::new(crate::state::NoopSink),
        );
        // Sensitive and private files that must never be exported.
        std::fs::write(root.accounts(), b"{\"secret\":\"vault-key\"}").unwrap();
        let run = uuid::Uuid::new_v4();
        let logs = root.run_logs(run);
        std::fs::create_dir_all(&logs).unwrap();
        std::fs::write(
            logs.join("output.log"),
            b"[main] eyJhbGciOiJIUzI1NiJ9.eyJzdWIiOiIxMjM0In0.sig\n",
        )
        .unwrap();
        std::fs::write(logs.join("jvm.args"), b"--secret").unwrap();
        std::fs::write(logs.join("diagnosis.json"), b"{\"kind\":\"out_of_memory\"}").unwrap();
        // The launcher's own log and a failure record.
        let launcher_logs = root.logs_dir();
        std::fs::write(
            launcher_logs.join("launcher.log"),
            b"INFO --accessToken eyJhbGciOiJIUzI1NiJ9.eyJzdWIiOiIxMjM0In0.sig\n",
        )
        .unwrap();
        crate::journal::record(
            &launcher_logs,
            &crate::journal::Failure::new(crate::journal::FailureKind::Panic, "0.1.0", "boom"),
        )
        .unwrap();
        let bytes = build(&state, &root, Some(&run.to_string()), None).unwrap();
        let mut archive = zip::ZipArchive::new(Cursor::new(bytes)).unwrap();
        let mut names: Vec<String> = (0..archive.len())
            .map(|i| archive.by_index(i).unwrap().name().unwrap().into_owned())
            .collect();
        names.sort();
        let failure = names
            .iter()
            .find(|n| n.starts_with("launcher-crashes/"))
            .cloned()
            .expect("the failure record");
        assert!(
            failure.contains("-panic-") && failure.ends_with(".json"),
            "{failure}"
        );
        assert_eq!(
            names,
            [
                "README.txt".to_owned(),
                "jobs.json".to_owned(),
                failure,
                "launcher.log".to_owned(),
                format!("runs/{run}/diagnosis.json"),
                format!("runs/{run}/output.log"),
                "summary.json".to_owned(),
            ]
        );
        let mut launcher = String::new();
        archive
            .by_name("launcher.log")
            .unwrap()
            .read_to_string(&mut launcher)
            .unwrap();
        assert!(!launcher.contains("eyJ"), "{launcher}");
        let mut log = String::new();
        archive
            .by_name(&format!("runs/{run}/output.log"))
            .unwrap()
            .read_to_string(&mut log)
            .unwrap();
        assert_eq!(log, "[main] <redacted>\n");
        let mut summary = String::new();
        archive
            .by_name("summary.json")
            .unwrap()
            .read_to_string(&mut summary)
            .unwrap();
        assert!(!summary.contains("vault-key") && !summary.contains(root.path().to_str().unwrap()));
        assert!(summary.contains("\"appVersion\": \"0.1.0\""));
    }

    #[test]
    fn same_second_failures_do_not_collide_in_zip() {
        let dir = tempfile::tempdir().unwrap();
        let root = DataRoot::new(dir.path().join("data")).unwrap();
        let state = AppState::initialize(
            Ok(root.clone()),
            "0.1.0",
            MemoryPolicy::from_physical_bytes(16 * 1024 * 1024 * 1024),
            Box::new(crate::state::NoopSink),
        );
        let logs = root.logs_dir();
        let at = chrono::Utc::now();
        for msg in ["first error", "second error"] {
            let mut record =
                crate::journal::Failure::new(crate::journal::FailureKind::Frontend, "0.1.0", msg);
            record.at = at;
            crate::journal::record(&logs, &record).unwrap();
        }
        let bytes = build(&state, &root, None, None).unwrap();
        let mut archive = zip::ZipArchive::new(Cursor::new(bytes)).unwrap();
        let crash_entries: Vec<String> = (0..archive.len())
            .map(|i| archive.by_index(i).unwrap().name().unwrap().into_owned())
            .filter(|n| n.starts_with("launcher-crashes/"))
            .collect();
        assert_eq!(crash_entries.len(), 2, "{crash_entries:?}");
    }
}
