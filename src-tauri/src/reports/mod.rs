//! Crash reports the player chooses to send, and anonymous counts of crashes
//! (stages 2 and 3).
//!
//! A report is first a [`Preview`]: scrubbed files the player reads and picks
//! from. Sending puts it in `reports/outbox/` (gzip); the uploader posts it to
//! the crash service when the computer is online and tries again later after a
//! failure. Nothing is sent without the player's press, except the counts of
//! crashes, which go with the anonymous statistics: on unless the
//! player turned them off in Settings → Privacy.

pub mod help;
pub mod scrub;
pub mod solutions;
pub mod uninstall;

use std::collections::HashMap;
use std::fs;
use std::io::Write;
use std::path::{Path, PathBuf};
use std::sync::{Mutex, PoisonError};
use std::time::Duration;

use chrono::{DateTime, Utc};
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};

use crate::error::{LauncherError, LauncherResult};
use crate::state::AppState;
use crate::storage::paths::DataRoot;

pub const REPORTS_URL: &str = "https://crash.lapi.sh/v1/reports";
pub const FEEDBACK_URL: &str = "https://crash.lapi.sh/v1/feedback";
/// The newest part of one file kept in a report.
const MAX_FILE_BYTES: usize = 512 * 1024;
/// At most this much of the end of a file a game wrote is read.
const GAME_FILE_BYTES: u64 = 8 * 1024 * 1024;
/// A sent report, compressed.
const MAX_GZIP_BYTES: usize = 1024 * 1024;
/// Lines of game output kept from its end.
const OUTPUT_LINES: usize = 1500;
/// Lines of game output kept from its start: Java, the loader, the mods and
/// the errors of loading them are printed there.
const OUTPUT_HEAD_LINES: usize = 300;
/// The most of a file the start of the output may take.
const OUTPUT_HEAD_BYTES: usize = 96 * 1024;
/// How much of the start of Java's error file a report keeps.
const JVM_ERROR_HEAD_BYTES: usize = 192 * 1024;
/// Mod files of one installation listed in a report, and hashed.
const MAX_MODS_LISTED: usize = 600;
const MAX_MODS_HASHED: usize = 400;
/// Larger mod files are listed without their SHA-1.
const MAX_HASHED_BYTES: u64 = 64 * 1024 * 1024;
/// Forge's and NeoForge's `debug.log` counts as this run's when it was
/// written this close to the run's output.
const DEBUG_LOG_WINDOW: Duration = Duration::from_secs(10 * 60);
/// Unsent reports older than this are dropped.
const OUTBOX_DAYS: i64 = 30;
/// Statistics events kept while offline.
const MAX_QUEUED_EVENTS: usize = 500;

/// What a report is about.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "type", rename_all = "camelCase")]
pub enum Subject {
    /// A game run that crashed.
    #[serde(rename_all = "camelCase")]
    Game { run_id: String, instance_id: String },
    /// A failure of the launcher itself (journal.rs).
    #[serde(rename_all = "camelCase")]
    Launcher { failure_id: String },
    /// A hosted world's server that crashed or hung too often.
    #[serde(rename_all = "camelCase")]
    World { world_id: String },
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct GameInfo {
    pub version: String,
    pub loader: String,
    pub loader_version: String,
    pub java: String,
    /// A phone's graphics chip and Android version (stage 10); empty elsewhere.
    #[serde(default)]
    pub device: String,
    pub mods: u32,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct File {
    pub name: String,
    pub text: String,
    /// Left unticked in the preview: long and seldom needed (Forge's
    /// `debug.log`); the player ticks it to send it.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub optional: bool,
}

/// What would be sent, for the player to read first.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Preview {
    pub id: String,
    /// `game` or `launcher`.
    pub source: String,
    pub kind: String,
    pub signature: String,
    pub game: Option<GameInfo>,
    pub files: Vec<File>,
    /// How much the scrubbing replaced.
    pub removed: scrub::Counts,
    #[serde(skip)]
    summary: Value,
    #[serde(skip)]
    analyzer_version: u32,
    #[serde(skip)]
    failure_id: Option<String>,
    /// Original launcher version of a deferred launcher crash/hang report so
    /// sending an old failure after upgrading does not stamp the new version.
    #[serde(skip)]
    launcher_version: Option<String>,
}

/// The result of pressing Send.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum Delivery {
    /// The service has it.
    Sent,
    /// Offline or the service is unreachable: it goes later by itself.
    Queued,
    /// The service refused it for good: nobody will read it.
    Refused,
}

/// One statistics event (stage 3); the service counts them per day.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Event {
    pub source: String,
    pub kind: String,
    pub signature: String,
    pub launcher_version: String,
    pub os: String,
    pub game_version: String,
    pub loader: String,
    pub loader_version: String,
    pub analyzer_version: u32,
    pub exit_code: Option<i64>,
}

/// Posts JSON (gzip) to the service; the real one checks the host and uses
/// HTTPS, tests record what would be sent.
pub trait Poster: Send + Sync {
    /// `work` goes as the `Launcher-Work` header (a report's proof of work).
    fn post<'a>(
        &'a self,
        url: &'a str,
        gzip_json: Vec<u8>,
        work: Option<String>,
    ) -> std::pin::Pin<Box<dyn std::future::Future<Output = Result<Answer, String>> + Send + 'a>>;
}

/// What the service answered: its status and, when it asks for more work
/// (428), the bits it asks for.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Answer {
    pub status: u16,
    pub bits: Option<u32>,
}

/// The work a report carries unless the service asks for more, and the most
/// it may ask (well under a second, and a few seconds, on a slow computer).
/// Less in the tests, whose builds hash slowly.
pub const WORK_BITS: u32 = if cfg!(test) { 8 } else { 20 };
pub const MAX_WORK_BITS: u32 = 26;

/// The crash service's proof of work (`services/crash/src/work.rs`): a number
/// whose SHA-256 with the report's id and the UTC day starts with `bits` zero
/// bits.
pub fn solve(id: &str, day: &str, bits: u32) -> String {
    use sha2::{Digest, Sha256};
    let bits = bits.min(MAX_WORK_BITS);
    (0u64..)
        .map(|n| n.to_string())
        .find(|nonce| {
            let digest = Sha256::digest(format!("crash.lapi.sh|{id}|{day}|{nonce}").as_bytes());
            crate::stats::zeros(&digest) >= bits
        })
        .unwrap_or_default()
}

pub struct HttpPoster(crate::net::PublicClient);

impl HttpPoster {
    pub fn new(app_version: &str) -> LauncherResult<Self> {
        crate::net::PublicClient::new(crate::net::SourcePolicy::CrashReports, app_version).map(Self)
    }
}

impl Poster for HttpPoster {
    fn post<'a>(
        &'a self,
        url: &'a str,
        gzip_json: Vec<u8>,
        work: Option<String>,
    ) -> std::pin::Pin<Box<dyn std::future::Future<Output = Result<Answer, String>> + Send + 'a>>
    {
        Box::pin(async move {
            let url = url::Url::parse(url).map_err(|e| e.to_string())?;
            // On the way in use: crash.lapi.sh or its edge's name.
            let url = crate::routes::on_way(crate::routes::Service::Crash, &url);
            let mut request = self
                .0
                .post(&url)
                .map_err(|e| e.message)?
                .header(reqwest::header::CONTENT_TYPE, "application/json")
                .header(reqwest::header::CONTENT_ENCODING, "gzip")
                .timeout(Duration::from_secs(30))
                .body(gzip_json);
            if let Some(work) = work {
                request = request.header("Launcher-Work", work);
            }
            let response = crate::connectivity::send(request).await.map_err(|e| {
                e.launcher_error()
                    .safe_details
                    .and_then(|d| d.get("transport").map(|t| format!("{t:?}")))
                    .unwrap_or_else(|| "transport".to_owned())
            })?;
            let status = response.status().as_u16();
            let bits = if status == 428 {
                let body = response.bytes().await.unwrap_or_default();
                work_asked(&body)
            } else {
                None
            };
            Ok(Answer { status, bits })
        })
    }
}

/// The bits a 428 answer asks for: `{"error":"work","bits":N}`, N within
/// what a launcher does.
pub(crate) fn work_asked(body: &[u8]) -> Option<u32> {
    if body.len() > 4096 {
        return None;
    }
    let answer: Value = serde_json::from_slice(body).ok()?;
    (answer["error"] == "work")
        .then(|| answer["bits"].as_u64())
        .flatten()
        .and_then(|b| u32::try_from(b).ok())
        .filter(|b| (1..=MAX_WORK_BITS).contains(b))
}

pub(crate) fn gzip(bytes: &[u8]) -> Vec<u8> {
    let mut gz = flate2::write::GzEncoder::new(Vec::new(), flate2::Compression::default());
    let _ = gz.write_all(bytes);
    gz.finish().unwrap_or_default()
}

/// The newest part of a text in at most `max` bytes, cut at a line start.
pub(crate) fn newest(text: &str, max: usize) -> String {
    if text.len() <= max {
        return text.to_owned();
    }
    const LEFT_OUT: &str = "[… earlier lines left out]\n";
    let header = if max >= LEFT_OUT.len() { LEFT_OUT } else { "" };
    let mut start = text.len() - (max - header.len());
    while !text.is_char_boundary(start) {
        start += 1;
    }
    let rest = &text[start..];
    // One line longer than all the room keeps its end.
    let rest = match rest.find('\n') {
        Some(i) if i + 1 < rest.len() => &rest[i + 1..],
        _ => rest,
    };
    format!("{header}{rest}")
}

/// The oldest part of a text in at most `max` bytes.
fn oldest(text: &str, max: usize) -> &str {
    let mut cut = text.len().min(max);
    while !text.is_char_boundary(cut) {
        cut -= 1;
    }
    &text[..cut]
}

/// Java's own error file: what it names first, the crashed thread with its stack and
/// registers, and the end with the computer's memory. A phone's file is longer than a
/// report takes, for its list of some thousand pieces of memory, which goes first.
fn jvm_error(text: &str) -> String {
    if text.len() <= MAX_FILE_BYTES {
        return text.to_owned();
    }
    let head = oldest(text, JVM_ERROR_HEAD_BYTES);
    let head = head.rfind('\n').map_or(head, |end| &head[..=end]);
    let rest = newest(&text[head.len()..], MAX_FILE_BYTES - head.len());
    format!("{head}{rest}")
}

/// The start and the end of a game's output: the start names Java, the
/// loader, the mods and the errors of loading them, the end shows the crash.
fn start_and_end(text: &str) -> String {
    let lines: Vec<&str> = text.lines().collect();
    if lines.len() <= OUTPUT_HEAD_LINES + OUTPUT_LINES {
        return newest(&lines.join("\n"), MAX_FILE_BYTES);
    }
    let head = lines[..OUTPUT_HEAD_LINES].join("\n");
    let head = oldest(&head, OUTPUT_HEAD_BYTES);
    let left = lines.len() - OUTPUT_HEAD_LINES - OUTPUT_LINES;
    let tail = lines[lines.len() - OUTPUT_LINES..].join("\n");
    let tail = newest(&tail, MAX_FILE_BYTES - head.len() - 64);
    format!("{head}\n[… {left} lines left out]\n{tail}")
}

/// Forge's and NeoForge's own `debug.log` of this run: written within
/// [`DEBUG_LOG_WINDOW`] of the run's output.
fn run_debug_log(game_dir: &Path, output: &Path) -> Option<String> {
    let relative = Path::new("logs").join("debug.log");
    let path = game_dir.join(&relative);
    let written = |p: &Path| fs::metadata(p).and_then(|m| m.modified()).ok();
    let (debug, run) = (written(&path)?, written(output)?);
    let apart = debug
        .duration_since(run)
        .or_else(|_| run.duration_since(debug))
        .ok()?;
    (apart <= DEBUG_LOG_WINDOW)
        .then(|| read_game_text(game_dir, &relative))
        .flatten()
}

/// The graphics the game reported, from its crash report or output: what
/// tells one driver's crash from another's on a computer.
fn graphics_line(output: &str, crash_report: Option<&str>) -> Option<String> {
    static PATTERNS: std::sync::LazyLock<Vec<regex::Regex>> = std::sync::LazyLock::new(|| {
        [
            r"Backend API:\s*(.+)",
            r"GL info:.*Renderer:\s*'([^']+)'",
            r"(?i)\bGL_RENDERER\b\s*[:=]\s*(.+)",
            r"OpenGL:\s*(.+?\bGL version\b.*)",
        ]
        .iter()
        .filter_map(|p| regex::Regex::new(p).ok())
        .collect()
    });
    let texts = [crash_report.unwrap_or_default(), output];
    texts.iter().find_map(|text| {
        text.lines().find_map(|line| {
            PATTERNS.iter().find_map(|p| {
                p.captures(line)
                    .and_then(|c| c.get(1))
                    .map(|m| m.as_str().trim().chars().take(120).collect::<String>())
                    // A renderer name has slashes (`RTX 3060/PCIe/SSE2`), never a path.
                    .filter(|g| {
                        !g.is_empty()
                            && !g.contains('\\')
                            && !g.starts_with('/')
                            && !g.contains(" /")
                    })
            })
        })
    })
}

/// The Java an installation runs: the launcher's or the player's own.
fn java_of(instance: &crate::storage::models::InstanceFile) -> String {
    match (&instance.custom_java, &instance.java) {
        (Some(own), _) => format!(
            "own {}",
            own.java_version.chars().take(40).collect::<String>()
        ),
        (None, Some(java)) => format!(
            "{} {}",
            crate::console::name(&java.provider),
            java.release.chars().take(40).collect::<String>()
        ),
        (None, None) => String::new(),
    }
}

/// The window's engine and its version (WebView2, WebKitGTK, WKWebView), read
/// once: an old or broken one explains many errors in the window.
fn webview_version() -> &'static str {
    static VERSION: std::sync::OnceLock<String> = std::sync::OnceLock::new();
    VERSION.get_or_init(|| {
        #[cfg(desktop)]
        let version = tauri::webview_version().unwrap_or_default();
        #[cfg(not(desktop))]
        let version = String::new();
        version
            .chars()
            .filter(|c| c.is_ascii_alphanumeric() || ".-_ ()".contains(*c))
            .take(60)
            .collect()
    })
}

/// The computer's memory as a range of GiB, never the exact amount.
fn memory_range(mib: Option<u64>) -> &'static str {
    match mib.map(|m| m / 1024) {
        None => "unknown",
        Some(0..=3) => "<4",
        Some(4..=7) => "4-8",
        Some(8..=15) => "8-16",
        Some(16..=31) => "16-32",
        Some(_) => "32+",
    }
}

/// One line per mod file: its catalog project and version when the launcher
/// installed it, its SHA-1 otherwise, and whether the launcher itself added it
/// ("Smooth play", "Gamepad", the skins mod), so a crash can be repeated.
fn mod_list(
    root: &DataRoot,
    instance_id: crate::storage::paths::InstanceId,
    instance: Option<&crate::storage::models::InstanceFile>,
) -> Vec<String> {
    let game = root.game_dir(instance_id);
    let added: HashMap<String, &'static str> = instance
        .map(|i| {
            let smooth = i
                .smooth
                .iter()
                .flat_map(crate::smooth::SmoothRecord::mods)
                .map(|m| (m, "smooth play"));
            let pad = i
                .gamepad
                .iter()
                .flat_map(|r| &r.mods)
                .map(|m| (m, "gamepad"));
            smooth
                .chain(pad)
                .map(|(m, what)| (m.path.trim_start_matches("mods/").to_owned(), what))
                .collect()
        })
        .unwrap_or_default();
    let mut hashed = 0;
    let mut lines: Vec<String> = crate::mods::content::list(root, instance_id)
        .items
        .into_iter()
        .filter(|item| item.folder == "mods" && !item.directory)
        .take(MAX_MODS_LISTED)
        .map(|item| {
            let file = item
                .path
                .rsplit('/')
                .next()
                .unwrap_or(&item.path)
                .to_owned();
            let mut line = file.clone();
            if !item.enabled {
                line.push_str(" [off]");
            }
            if let (Some(project), Some(version)) = (&item.project_id, &item.version_id) {
                line.push_str(&format!(
                    " | {} {} | {} {project}/{version}",
                    item.title.as_deref().unwrap_or_default(),
                    item.version_number.as_deref().unwrap_or_default(),
                    item.source.as_deref().unwrap_or("catalog"),
                ));
                if item.from_pack {
                    line.push_str(" | from the modpack");
                }
            } else if hashed < MAX_MODS_HASHED
                && let Some(sha1) = sha1_of_game_file(&game, Path::new(&item.path))
            {
                hashed += 1;
                line.push_str(&format!(" | sha1 {sha1}"));
            }
            let plain = crate::mods::content::enabled_form(&file);
            if crate::skins_mod::is_ours(plain) {
                line.push_str(" | added by the launcher: skins mod");
            } else if let Some(what) = added.get(plain) {
                line.push_str(&format!(" | added by the launcher: {what}"));
            }
            line
        })
        .collect();
    lines.sort();
    lines
}

/// The catalog's modpack the installation was made from: it crashes the same way
/// for everyone who plays it. A pack by a share code is a player's own, so it is not named.
fn pack_facts(root: &DataRoot, id: crate::storage::paths::InstanceId) -> Value {
    crate::mods::content::catalog_pack(root, id).map_or(Value::Null, |pack| {
        json!({
            "title": pack.title,
            "number": pack.version_number,
            "version": pack.version_id,
        })
    })
}

/// How the launcher starts this installation's game: its modpack, Java, memory, the
/// player's own options and the launcher's own parts that were on.
fn launch_facts(state: &AppState, instance: &crate::storage::models::InstanceFile) -> Value {
    let java = match (&instance.custom_java, &instance.java) {
        (Some(own), _) => json!({ "own": true, "major": own.major, "version": own.java_version }),
        (None, Some(java)) => json!({
            "own": false,
            "provider": crate::console::name(&java.provider),
            "major": java.major,
            "release": java.release,
        }),
        (None, None) => Value::Null,
    };
    let facts = crate::stats::system::facts();
    json!({
        "pack": state.data_root().map_or(Value::Null, |root| pack_facts(&root, instance.id)),
        "java": java,
        "javaForMods": instance.java_major,
        "memoryMib": state.heap_for_launch(instance),
        "memoryAuto": instance.memory_auto,
        // Which of these follow the shared settings.
        "shared": instance.shared.unwrap_or_default(),
        "jvmArguments": instance.jvm_arguments,
        "gameArguments": instance.game_arguments,
        "fullscreen": instance.fullscreen,
        // How the game draws: OpenGL or Vulkan where the game has the choice (the
        // player's and the last run's), and on a phone the built-in OpenGL the player
        // picked, so a picture that never came is read with its renderer.
        "graphics": {
            "choice": instance.graphics.choice,
            "last": instance.graphics.last,
        },
        "phoneRenderer": crate::smooth::PHONE.then(|| instance.effective_phone_renderer()),
        "skinsMod": instance.launcher_skins.then_some(crate::skins_mod::MOD_VERSION),
        "smoothPlay": instance.smooth.as_ref().map(|r| json!({
            "tier": crate::console::name(&r.tier),
            "need": r.need.as_str(),
            "parts": r.parts.iter().map(|p| p.name.as_str()).collect::<Vec<_>>(),
            "removed": r.removed.iter().map(|p| p.part.as_str()).collect::<Vec<_>>(),
            "mods": r.mods().map(|m| format!("{} {}", m.title, m.number)).collect::<Vec<_>>(),
            "options": r.parts.iter().map(|p| p.options.len()).sum::<usize>(),
        })),
        "gamepad": instance.gamepad.as_ref().map(|g| g.part.clone()),
        "sharedGameSettings": !instance.own_game_settings,
        "serverBuild": instance.server_build.is_some(),
        "worldRoom": instance.world_room.is_some(),
        // "Advanced launch": names and yes or no only.
        "advancedLaunch": state.data_root().map_or(Value::Null, |root| {
            crate::launch::advanced::load(&root, instance.id)
                .map(|o| crate::launch::advanced::report_facts(&o))
                .unwrap_or(Value::Null)
        }),
        "computer": {
            "memoryGiB": memory_range(state.physical_mib()),
            "cores": facts.cores,
        },
    })
}

/// Nicks taken from one of a world server's lists or its console at most.
const MAX_NICKS: usize = 200;
/// The longest signature the crash service takes (`services/crash/src/model.rs`).
const MAX_SIGNATURE_BYTES: usize = 300;

/// What a report about a hosted world's server holds, read from its folder.
struct WorldReport {
    log: Option<String>,
    crash: Option<String>,
    threads: Option<String>,
    mods: Vec<String>,
    guests: Vec<String>,
    hung: bool,
    signature: String,
    game: GameInfo,
}

/// The players a world's server lets in or remembers (`whitelist.json`,
/// `usercache.json`): its console names them in any words, not only as they come and go.
fn server_nicks(dir: &Path) -> Vec<String> {
    #[derive(Deserialize)]
    struct Known {
        name: String,
    }
    ["whitelist.json", "usercache.json"]
        .iter()
        .filter_map(|file| read_game_text(dir, Path::new(file)))
        .filter_map(|text| serde_json::from_str::<Vec<Known>>(&text).ok())
        .flat_map(|known| known.into_iter().take(MAX_NICKS))
        .map(|k| k.name)
        .filter(|n| {
            (2..=16).contains(&n.len()) && n.bytes().all(|b| b.is_ascii_alphanumeric() || b == b'_')
        })
        .collect()
}

/// Reads the server folder of the world `world_id` (blocking): the last lines of its
/// console (the server writes no log of its own, `worlds::console`), its newest crash report and the snapshot of its threads taken when it hung.
fn world_report(root: &DataRoot, world_id: &str) -> LauncherResult<WorldReport> {
    let missing = || LauncherError::invalid_input("This report does not exist.");
    let id: crate::storage::paths::WorldId = world_id.parse().map_err(|_| missing())?;
    let world = crate::worlds::world::load(root, id).map_err(|_| missing())?;
    let dir = root.world_server_dir(id);
    let log = crate::worlds::console::of_ended(id);
    let newest_in = |folder: &str, ext: &str| -> Option<(std::time::SystemTime, PathBuf)> {
        fs::read_dir(dir.join(folder))
            .ok()?
            .flatten()
            .filter(|e| e.path().extension().is_some_and(|x| x == ext))
            .filter(|e| e.file_type().is_ok_and(|t| t.is_file()))
            .filter_map(|e| {
                let at = e.metadata().ok()?.modified().ok()?;
                Some((at, Path::new(folder).join(e.file_name())))
            })
            .max_by_key(|(at, _)| *at)
    };
    let crash_file = newest_in("crash-reports", "txt");
    let threads_path = dir.join(crate::launch::hang::THREADS_FILE);
    let threads_at = fs::metadata(&threads_path).and_then(|m| m.modified()).ok();
    let hung = match (threads_at, &crash_file) {
        (Some(t), Some((c, _))) => t > *c,
        (Some(_), None) => true,
        (None, _) => false,
    };
    let crash = crash_file.and_then(|(_, p)| read_game_text(&dir, &p));
    let threads =
        threads_at.and_then(|_| read_game_text(&dir, Path::new(crate::launch::hang::THREADS_FILE)));
    let signature = if hung {
        threads.as_deref().map(crate::launch::hang::signature)
    } else {
        crash.as_deref().map(crash_signature)
    }
    .unwrap_or_default();
    let listed = crate::worlds::pack::world_mods(root, &world);
    let mods: Vec<String> = listed
        .iter()
        .map(|m| {
            format!(
                "{} {}{}",
                m.name,
                m.version.as_deref().unwrap_or("?"),
                if m.off { " [off]" } else { "" }
            )
        })
        .collect();
    let mut guests = log.as_deref().map(log_nicks).unwrap_or_default();
    guests.extend(server_nicks(&dir));
    let game = GameInfo {
        version: world.minecraft.clone(),
        loader: world
            .pack
            .as_ref()
            .map(|p| crate::console::name(&p.loader.kind))
            .unwrap_or_default(),
        loader_version: world
            .pack
            .as_ref()
            .map(|p| p.loader.version.clone())
            .unwrap_or_default(),
        java: String::new(),
        device: String::new(),
        mods: u32::try_from(listed.iter().filter(|m| !m.off).count()).unwrap_or(u32::MAX),
    };
    Ok(WorldReport {
        log,
        crash,
        threads,
        mods,
        guests,
        hung,
        signature,
        game,
    })
}

/// The nicks a server log names when players come and go, as the game prints its lines
/// and as [`crate::console::fold_text`] does (`[thread/LEVEL] logger: …`), and a player's
/// own game in its copy of the chat.
fn log_nicks(log: &str) -> Vec<String> {
    static NICK: std::sync::LazyLock<regex::Regex> = std::sync::LazyLock::new(|| {
        regex::Regex::new(
            r"(?m)(?:\](?:: | [\w.$/-]+: )(?:\[System\] )?(?:\[CHAT\] )?|\[CDATA\[(?:\[System\] )?\[CHAT\] )(?:([A-Za-z0-9_]{2,16})(?:\[/[^\]]*\] logged in| joined the game| left the game| lost connection)|UUID of player ([A-Za-z0-9_]{2,16}) is )",
        )
        .expect("valid")
    });
    let mut found: Vec<String> = NICK
        .captures_iter(log)
        .filter_map(|c| c.get(1).or(c.get(2)).map(|m| m.as_str().to_owned()))
        .collect();
    found.sort();
    found.dedup();
    found.truncate(MAX_NICKS);
    found
}

/// What groups one server crash with others: the description and the first
/// line of the error a crash report gives.
fn crash_signature(report: &str) -> String {
    let mut lines = report.lines().map(str::trim);
    let description = lines
        .by_ref()
        .find_map(|l| l.strip_prefix("Description: "))
        .unwrap_or_default();
    let error = lines.find(|l| !l.is_empty()).unwrap_or_default();
    format!("{description} | {error}")
}

/// A signature as long as the service takes it: a longer one has the whole report refused.
fn within_limit(mut signature: String) -> String {
    let mut cut = signature.len().min(MAX_SIGNATURE_BYTES);
    while !signature.is_char_boundary(cut) {
        cut -= 1;
    }
    signature.truncate(cut);
    signature
}

/// The end of a file a game or a hosted world's server wrote, at most
/// [`GAME_FILE_BYTES`]: never through a link on the way, never waiting on a pipe in its
/// place, and never a huge file whole.
fn read_game_text(base: &Path, relative: &Path) -> Option<String> {
    use std::io::{Seek, SeekFrom};
    let mut file = crate::storage::plain::open(base, relative).ok()??;
    let len = file.metadata().ok()?.len();
    file.seek(SeekFrom::Start(len.saturating_sub(GAME_FILE_BYTES)))
        .ok()?;
    let bytes = crate::storage::plain::read_start(file, GAME_FILE_BYTES).ok()?;
    Some(String::from_utf8_lossy(&bytes).into_owned())
}

/// The SHA-1 of a file of the game folder at most [`MAX_HASHED_BYTES`] long, as it is
/// now: never through a link, never waiting on a pipe a game swapped in, and
/// never more read than the bound.
fn sha1_of_game_file(game: &Path, relative: &Path) -> Option<String> {
    use sha1::Digest as _;
    let file = crate::storage::plain::open(game, relative).ok()??;
    if file.metadata().ok()?.len() > MAX_HASHED_BYTES {
        return None;
    }
    let bytes = crate::storage::plain::read_start(file, MAX_HASHED_BYTES + 1).ok()?;
    if bytes.len() as u64 > MAX_HASHED_BYTES {
        return None;
    }
    Some(format!("{:x}", sha1::Sha1::digest(&bytes)))
}

/// A file of the launcher's own run logs, which no game writes.
pub(crate) fn read_text(path: &Path) -> Option<String> {
    fs::read(path)
        .ok()
        .map(|b| String::from_utf8_lossy(&b).into_owned())
}

pub(crate) fn valid_uuid(id: &str) -> LauncherResult<uuid::Uuid> {
    uuid::Uuid::parse_str(id)
        .map_err(|_| LauncherError::invalid_input("This report does not exist."))
}

fn outbox(root: &DataRoot) -> PathBuf {
    root.path().join("reports").join("outbox")
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
struct Pending {
    created: DateTime<Utc>,
    attempts: u32,
    next: DateTime<Utc>,
    /// The bits the service last asked for, when more than `WORK_BITS`.
    #[serde(default)]
    work_bits: Option<u32>,
}

/// Who and where to hide in what leaves the computer: the names of saved
/// accounts and profiles, the launcher account's nick, the home folder and the
/// data folder (also used by reviews).
pub(crate) fn scrub_context<'a>(
    state: &AppState,
    root: &'a DataRoot,
    home: Option<&'a Path>,
) -> scrub::Context<'a> {
    let accounts = state.accounts_file();
    let names = accounts
        .accounts
        .iter()
        .chain(accounts.active.iter())
        .map(|a| a.profile_name.clone())
        .chain(accounts.notoken_profiles.iter().map(|p| p.name.clone()))
        .chain(accounts.launcher_account.iter().map(|a| a.nick.clone()))
        .collect();
    scrub::Context {
        names,
        home,
        data_root: root.path(),
    }
}

/// Previews waiting for the player's choice, and the uploader's wake-up.
pub struct Reports {
    previews: Mutex<HashMap<String, Preview>>,
    poster: Box<dyn Poster>,
    wake: tokio::sync::Notify,
}

impl Reports {
    pub fn new(poster: Box<dyn Poster>) -> Self {
        Self {
            previews: Mutex::new(HashMap::new()),
            poster,
            wake: tokio::sync::Notify::new(),
        }
    }

    fn context<'a>(
        state: &AppState,
        root: &'a DataRoot,
        home: Option<&'a Path>,
    ) -> scrub::Context<'a> {
        scrub_context(state, root, home)
    }

    /// Builds what a report about `subject` would hold, scrubbed, and keeps it for
    /// [`Self::send`].
    pub fn preview(
        &self,
        state: &AppState,
        subject: &Subject,
        home: Option<&Path>,
    ) -> LauncherResult<Preview> {
        let preview = Self::compose(state, subject, home)?;
        let mut previews = self.previews.lock().unwrap_or_else(PoisonError::into_inner);
        if previews.len() > 20 {
            previews.clear();
        }
        previews.insert(preview.id.clone(), preview.clone());
        drop(previews);
        let opened = if preview.source == "game" {
            "opened_game"
        } else {
            "opened_launcher"
        };
        crate::stats::event(state, crate::stats::Area::Report, opened);
        Ok(preview)
    }

    /// What a report about `subject` holds, scrubbed.
    fn compose(
        state: &AppState,
        subject: &Subject,
        home: Option<&Path>,
    ) -> LauncherResult<Preview> {
        let root = state.require_data_root()?;
        let mut cx = Self::context(state, &root, home);
        // A world server's log names its guests: they go like the player's own names.
        let world = match subject {
            Subject::World { world_id } => Some(world_report(&root, world_id)?),
            _ => None,
        };
        if let Some(world) = &world {
            cx.names.extend(world.guests.iter().cloned());
        }
        // So does the log of a game with a world open to friends: its own server writes
        // there who came and left.
        let output = match subject {
            Subject::Game { run_id, .. } => {
                read_text(&root.run_logs(valid_uuid(run_id)?).join("output.log"))
                    .map(|text| crate::console::fold_text(&text))
            }
            _ => None,
        };
        cx.names
            .extend(output.as_deref().map(log_nicks).unwrap_or_default());
        let mut removed = scrub::Counts::default();
        let mut files = Vec::new();
        let mut add_file = |name: &str, text: &str, optional: bool| {
            let (text, counts) = scrub::text(&newest(text, MAX_FILE_BYTES), &cx);
            removed.add(counts);
            if !text.trim().is_empty() {
                files.push(File {
                    name: name.to_owned(),
                    text,
                    optional,
                });
            }
        };
        let preview = match subject {
            Subject::Game {
                run_id,
                instance_id,
            } => {
                let run = valid_uuid(run_id)?;
                let instance_id: crate::storage::paths::InstanceId = instance_id
                    .parse()
                    .map_err(|_| LauncherError::invalid_input("This report does not exist."))?;
                let logs = root.run_logs(run);
                if !logs.is_dir() {
                    return Err(LauncherError::invalid_input(
                        "The output from this game session isn’t kept anymore.",
                    ));
                }
                let kept: Value = read_text(&logs.join(crate::launch::crash::DIAGNOSIS_FILE))
                    .and_then(|t| serde_json::from_str(&t).ok())
                    .unwrap_or(Value::Null);
                let diagnosis: Option<crate::launch::crash::CrashDiagnosis> =
                    serde_json::from_value(kept["diagnosis"].clone()).ok();
                if let Some(text) = &output {
                    add_file("output.log", &start_and_end(text), false);
                }
                for name in [
                    crate::launch::crash::DIAGNOSIS_FILE,
                    crate::launch::crash::REPORT_COPY,
                    crate::launch::crash::JVM_ERROR_COPY,
                    crate::launch::crash::PHONE_EXIT_COPY,
                ] {
                    if let Some(text) = read_text(&logs.join(name)) {
                        // No world name, options or configs from the changes.
                        let text = if name == crate::launch::crash::DIAGNOSIS_FILE {
                            crate::launch::crash::world::for_report(&text)
                        } else if name == crate::launch::crash::JVM_ERROR_COPY {
                            jvm_error(&text)
                        } else {
                            text
                        };
                        add_file(name, &text, false);
                    }
                }
                // A game the player stopped with a snapshot of its threads.
                let snapshot = diagnosis
                    .is_none()
                    .then(|| {
                        crate::launch::hang::snapshot_text(
                            output.as_deref().unwrap_or_default(),
                            &logs,
                        )
                    })
                    .flatten();
                if let Some(text) = read_text(&logs.join(crate::launch::hang::THREADS_FILE)) {
                    add_file(crate::launch::hang::THREADS_FILE, &text, false);
                }
                // What "Find the culprit" found for this crash: mod ids
                // and numbers only, shown to the player as a file.
                let search = crate::bisect::result::Record::load(&logs);
                if let Some(record) = &search {
                    add_file(
                        crate::bisect::result::FILE,
                        &serde_json::to_string_pretty(record).unwrap_or_default(),
                        false,
                    );
                }
                let instance = state.instance(instance_id);
                let game_dir = root.game_dir(instance_id);
                let mods = mod_list(&root, instance_id, instance.as_ref());
                if !mods.is_empty() {
                    add_file("mods.txt", &mods.join("\n"), false);
                }
                if let Some(instance) = &instance {
                    add_file(
                        "launch.json",
                        &serde_json::to_string_pretty(&launch_facts(state, instance))
                            .unwrap_or_default(),
                        false,
                    );
                }
                let forge = instance
                    .as_ref()
                    .and_then(|i| i.loader.as_ref())
                    .is_some_and(|l| {
                        matches!(
                            l.kind,
                            crate::loader::LoaderKind::Forge
                                | crate::loader::LoaderKind::NeoForge
                                | crate::loader::LoaderKind::Cleanroom
                                | crate::loader::LoaderKind::Lwjgl3ify
                        )
                    });
                if forge && let Some(text) = run_debug_log(&game_dir, &logs.join("output.log")) {
                    add_file("debug.log", &text, true);
                }
                let graphics = graphics_line(
                    output.as_deref().unwrap_or_default(),
                    read_text(&logs.join(crate::launch::crash::REPORT_COPY)).as_deref(),
                );
                let game = instance.map(|i| GameInfo {
                    version: i.version_id.clone(),
                    loader: i
                        .loader
                        .as_ref()
                        .map(|l| crate::console::name(&l.kind))
                        .unwrap_or_default(),
                    loader_version: i
                        .loader
                        .as_ref()
                        .map(|l| l.version.clone())
                        .unwrap_or_default(),
                    java: java_of(&i),
                    device: crate::launch::phone::device()
                        .filter(|d| !d.gpu_name.is_empty())
                        .map(|d| format!("{}, Android API {}", d.gpu_name, d.android))
                        .or(graphics)
                        .unwrap_or_default(),
                    mods: u32::try_from(mods.iter().filter(|m| !m.contains(" [off]")).count())
                        .unwrap_or(u32::MAX),
                });
                let summary = diagnosis
                    .as_ref()
                    .map(|d| {
                        let details = serde_json::to_string(&d.details).unwrap_or_default();
                        let (details, _) = scrub::text(&details, &cx);
                        json!({
                            "details": serde_json::from_str::<Value>(&details).unwrap_or(Value::Null),
                            "suspects": d.suspects,
                            "exitCode": d.details.get("exitCode"),
                        })
                    })
                    .unwrap_or(Value::Null);
                let summary = match (summary, &search) {
                    (Value::Object(mut map), Some(record)) => {
                        map.insert("search".to_owned(), json!(record));
                        Value::Object(map)
                    }
                    (Value::Null, Some(record)) => json!({ "search": record }),
                    (summary, _) => summary,
                };
                Preview {
                    id: String::new(),
                    source: "game".to_owned(),
                    kind: match (&diagnosis, &snapshot) {
                        (Some(d), _) => crate::console::name(&d.kind),
                        (None, Some(_)) => "game_hang".to_owned(),
                        (None, None) => "unknown".to_owned(),
                    },
                    signature: match (&diagnosis, &snapshot) {
                        (Some(d), _) => d.compute_signature(),
                        (None, Some(text)) => crate::launch::hang::signature(text),
                        (None, None) => String::new(),
                    },
                    game,
                    files: Vec::new(),
                    removed: scrub::Counts::default(),
                    summary,
                    analyzer_version: kept["analyzerVersion"].as_u64().map_or(0, |v| v as u32),
                    failure_id: None,
                    launcher_version: None,
                }
            }
            Subject::World { .. } => {
                let Some(world) = world.as_ref() else {
                    return Err(LauncherError::invalid_input("This report does not exist."));
                };
                if let Some(text) = &world.log {
                    add_file("latest.log", &start_and_end(text), false);
                }
                if let Some(text) = &world.crash {
                    add_file(crate::launch::crash::REPORT_COPY, text, false);
                }
                if let Some(text) = &world.threads {
                    add_file(crate::launch::hang::THREADS_FILE, text, false);
                }
                if !world.mods.is_empty() {
                    add_file("mods.txt", &world.mods.join("\n"), false);
                }
                Preview {
                    id: String::new(),
                    source: "game".to_owned(),
                    kind: if world.hung {
                        "world_server_hang".to_owned()
                    } else {
                        "world_server_crash".to_owned()
                    },
                    signature: scrub::text(&world.signature, &cx).0,
                    game: Some(world.game.clone()),
                    files: Vec::new(),
                    removed: scrub::Counts::default(),
                    summary: Value::Null,
                    analyzer_version: 0,
                    failure_id: None,
                    launcher_version: None,
                }
            }
            Subject::Launcher { failure_id } => {
                let logs = root.logs_dir();
                let failure = crate::journal::failures(&logs)
                    .into_iter()
                    .find(|f| f.id == *failure_id)
                    .ok_or_else(|| LauncherError::invalid_input("This report does not exist."))?;
                let mut record = failure.clone();
                record.log_tail = Vec::new();
                add_file(
                    "failure.json",
                    &serde_json::to_string_pretty(&record).unwrap_or_default(),
                    false,
                );
                let log = if failure.log_tail.is_empty() {
                    crate::journal::tail(&logs.join(crate::journal::LOG_FILE), 300).join("\n")
                } else {
                    failure.log_tail.join("\n")
                };
                add_file("launcher.log", &log, false);
                Preview {
                    id: String::new(),
                    source: "launcher".to_owned(),
                    kind: crate::console::name(&failure.kind),
                    signature: failure.signature(),
                    game: None,
                    files: Vec::new(),
                    removed: scrub::Counts::default(),
                    summary: json!({ "version": failure.version }),
                    analyzer_version: 0,
                    failure_id: Some(failure.id.clone()),
                    launcher_version: (!failure.version.trim().is_empty())
                        .then(|| failure.version.clone()),
                }
            }
        };
        Ok(Preview {
            id: uuid::Uuid::new_v4().to_string(),
            // After the scrubbing, whose marks can be longer than what they hide.
            signature: within_limit(preview.signature),
            files,
            removed,
            ..preview
        })
    }

    /// Puts the chosen files of a preview in the outbox and tries to send it.
    pub async fn send(
        &self,
        state: &AppState,
        preview_id: &str,
        files: &[String],
        note: &str,
        home: Option<&Path>,
    ) -> LauncherResult<Delivery> {
        let preview = self
            .previews
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .remove(preview_id)
            .ok_or_else(|| {
                LauncherError::invalid_input("This report preview has expired. Open it again.")
            })?;
        let (root, id) = match Self::save(state, &preview, files, note, home) {
            Ok(saved) => saved,
            Err(error) => {
                // Nothing is saved: the window that shows it can send it again.
                self.previews
                    .lock()
                    .unwrap_or_else(PoisonError::into_inner)
                    .insert(preview_id.to_owned(), preview);
                return Err(error);
            }
        };
        // Saved is answered: without internet it goes later, and is not offered again.
        if let Some(failure) = &preview.failure_id {
            let _ = crate::journal::mark_reported(&root.logs_dir(), failure);
        }
        state.console().info(format!(
            "Crash report about {} ({}) saved for sending",
            preview.kind, preview.source
        ));
        let sent = if preview.source == "game" {
            "sent_game"
        } else {
            "sent_launcher"
        };
        crate::stats::event(state, crate::stats::Area::Report, sent);
        let delivery = self.deliver(state, &root, &id).await;
        if delivery == Delivery::Queued {
            self.wake.notify_one();
        }
        Ok(delivery)
    }

    /// Writes the chosen files of a preview to the outbox: the folder of data and the
    /// report's own id.
    fn save(
        state: &AppState,
        preview: &Preview,
        files: &[String],
        note: &str,
        home: Option<&Path>,
    ) -> LauncherResult<(DataRoot, String)> {
        let root = state.require_data_root()?;
        let cx = Self::context(state, &root, home);
        let note: String = note.chars().take(2000).collect();
        let (note, _) = scrub::text(&note, &cx);
        let facts = crate::stats::system::facts();
        let settings = state.settings();
        let launcher_version = preview
            .launcher_version
            .as_deref()
            .unwrap_or_else(|| state.app_version());
        let body = json!({
            "schema": 1,
            "installId": state.install_id()?,
            "launcher": {
                "version": launcher_version,
                "os": std::env::consts::OS,
                "osVersion": facts.os_version,
                "arch": std::env::consts::ARCH,
                "locale": settings.language.as_str(),
                "webview": webview_version(),
                "bundle": facts.bundle,
                "channel": crate::console::name(&settings.update_channel),
                "memoryGiB": memory_range(state.physical_mib()),
            },
            "source": preview.source,
            "kind": preview.kind,
            "signature": preview.signature,
            "analyzerVersion": preview.analyzer_version,
            "game": preview.game,
            "summary": preview.summary,
            "note": note,
            "files": preview.files.iter().filter(|f| files.contains(&f.name)).collect::<Vec<_>>(),
        });
        let compressed = gzip(&serde_json::to_vec(&body).unwrap_or_default());
        if compressed.len() > MAX_GZIP_BYTES {
            return Err(LauncherError::invalid_input(
                "This report is too large. Leave out the largest file and send it again.",
            ));
        }
        let dir = outbox(&root);
        fs::create_dir_all(&dir).map_err(|e| LauncherError::from_io(&e, "Saving the report"))?;
        let id = uuid::Uuid::new_v4().to_string();
        crate::storage::atomic::write(&dir.join(format!("{id}.json.gz")), &compressed)
            .map_err(|e| LauncherError::from_io(&e, "Saving the report"))?;
        let pending = Pending {
            created: Utc::now(),
            attempts: 0,
            next: Utc::now(),
            work_bits: None,
        };
        crate::storage::atomic::write(
            &dir.join(format!("{id}.meta.json")),
            &serde_json::to_vec(&pending).unwrap_or_default(),
        )
        .map_err(|e| LauncherError::from_io(&e, "Saving the report"))?;
        Ok((root, id))
    }

    /// Sends one outbox report now; it leaves the outbox once the service has it or
    /// refused it for good.
    async fn deliver(&self, state: &AppState, root: &DataRoot, id: &str) -> Delivery {
        let dir = outbox(root);
        let meta_path = dir.join(format!("{id}.meta.json"));
        let body_path = dir.join(format!("{id}.json.gz"));
        let Some(mut meta) = fs::read(&meta_path)
            .ok()
            .and_then(|b| serde_json::from_slice::<Pending>(&b).ok())
        else {
            return Delivery::Queued;
        };
        let Ok(body) = fs::read(&body_path) else {
            let _ = fs::remove_file(&meta_path);
            return Delivery::Queued;
        };
        if state.offline() {
            return Delivery::Queued;
        }
        // The work, again with what the service asks once if it asks more.
        let mut bits = meta.work_bits.unwrap_or(WORK_BITS).clamp(1, MAX_WORK_BITS);
        let mut result;
        let mut tries = 0;
        loop {
            tries += 1;
            let day = Utc::now().date_naive().to_string();
            let (for_id, for_day) = (id.to_owned(), day.clone());
            let nonce = tokio::task::spawn_blocking(move || solve(&for_id, &for_day, bits))
                .await
                .unwrap_or_default();
            result = self
                .poster
                .post(
                    REPORTS_URL,
                    body.clone(),
                    Some(format!("{id}:{day}:{nonce}")),
                )
                .await;
            match result {
                Ok(Answer {
                    status: 428,
                    bits: Some(asked),
                }) if asked > bits && tries < 2 => {
                    bits = asked;
                    meta.work_bits = Some(asked);
                }
                _ => break,
            }
        }
        let console = state.console();
        let limited = result.as_ref().is_ok_and(|a| a.status == 429);
        let delivery = match result.map(|a| a.status) {
            Ok(201) => {
                console.info("Crash report sent to the developers");
                Delivery::Sent
            }
            Ok(status @ (400 | 413 | 415 | 422)) => {
                console.warn(format!(
                    "The crash service refused a report (HTTP {status}); it was dropped"
                ));
                Delivery::Refused
            }
            Ok(409) => {
                console.info("The crash service already has this report");
                Delivery::Sent
            }
            Ok(status) => {
                console.warn(format!(
                    "Sending a crash report failed (HTTP {status}); it is tried again later"
                ));
                Delivery::Queued
            }
            Err(error) => {
                console.warn(format!(
                    "Sending a crash report failed ({error}); it is tried again later"
                ));
                Delivery::Queued
            }
        };
        if delivery != Delivery::Queued {
            let _ = fs::remove_file(&body_path);
            let _ = fs::remove_file(&meta_path);
        } else {
            meta.attempts += 1;
            let minutes = 2i64.saturating_pow(meta.attempts.min(9)).min(360);
            meta.next = Utc::now() + chrono::Duration::minutes(minutes);
            // The service has used the id up by the time it says "too many": under the
            // same one the next try would read as already received, and be lost.
            if limited {
                let id = uuid::Uuid::new_v4().to_string();
                let renamed = dir.join(format!("{id}.meta.json"));
                let saved = crate::storage::atomic::write(
                    &renamed,
                    &serde_json::to_vec(&meta).unwrap_or_default(),
                );
                if saved.is_ok() {
                    if fs::rename(&body_path, dir.join(format!("{id}.json.gz"))).is_ok() {
                        let _ = fs::remove_file(&meta_path);
                        return delivery;
                    }
                    let _ = fs::remove_file(&renamed);
                }
            }
            let _ = crate::storage::atomic::write(
                &meta_path,
                &serde_json::to_vec(&meta).unwrap_or_default(),
            );
        }
        delivery
    }

    /// One pass of the uploader: due reports, then queued statistics.
    pub async fn flush(&self, state: &AppState) {
        let Some(root) = state.data_root() else {
            return;
        };
        if state.offline() {
            return;
        }
        let dir = outbox(&root);
        let due: Vec<(String, Pending)> = fs::read_dir(&dir)
            .map(|entries| {
                entries
                    .flatten()
                    .filter_map(|e| {
                        let name = e.file_name().to_string_lossy().into_owned();
                        let id = name.strip_suffix(".meta.json")?.to_owned();
                        let meta: Pending =
                            serde_json::from_slice(&fs::read(e.path()).ok()?).ok()?;
                        Some((id, meta))
                    })
                    .collect()
            })
            .unwrap_or_default();
        for (id, meta) in due {
            if Utc::now().signed_duration_since(meta.created) > chrono::Duration::days(OUTBOX_DAYS)
            {
                let _ = fs::remove_file(dir.join(format!("{id}.json.gz")));
                let _ = fs::remove_file(dir.join(format!("{id}.meta.json")));
                continue;
            }
            if meta.next <= Utc::now() {
                self.deliver(state, &root, &id).await;
            }
        }
        Self::flush_stats(state, &root);
    }

    /// Counts an earlier version queued for crash.lapi.sh join the anonymous
    /// statistics of today, while they are on; the queue goes.
    fn flush_stats(state: &AppState, root: &DataRoot) {
        let path = stats_queue(root);
        if !path.exists() {
            return;
        }
        let events: Vec<Event> = fs::read(&path)
            .ok()
            .and_then(|b| serde_json::from_slice(&b).ok())
            .unwrap_or_default();
        for event in events.into_iter().take(MAX_QUEUED_EVENTS) {
            count(state, event);
        }
        let _ = fs::remove_file(&path);
    }

    /// "Did this help?" under an explanation (stage 3): sent at once, only the
    /// cause and its signature.
    pub async fn feedback(
        &self,
        state: &AppState,
        kind: &str,
        signature: &str,
        helpful: bool,
        helper: bool,
    ) -> LauncherResult<()> {
        let mut body = json!({
            "schema": 1,
            "kind": kind,
            "signature": signature,
            "helpful": helpful,
            "analyzerVersion": crate::launch::crash::ANALYZER_VERSION,
            "launcherVersion": state.app_version(),
        });
        if helper {
            body["helper"] = json!(true);
        }
        match self
            .poster
            .post(
                FEEDBACK_URL,
                gzip(&serde_json::to_vec(&body).unwrap_or_default()),
                None,
            )
            .await
        {
            Ok(Answer { status: 204, .. }) => Ok(()),
            _ => Err(LauncherError::new(
                crate::error::ErrorCode::NetworkError,
                "The answer could not be sent. Try again when you are online.",
            )),
        }
    }

    /// Waits until a report is queued or `every` passes.
    pub async fn wait(&self, every: Duration) {
        let _ = tokio::time::timeout(every, self.wake.notified()).await;
    }
}

fn stats_queue(root: &DataRoot) -> PathBuf {
    root.path().join("reports").join("stats.json")
}

/// Counts an event for the anonymous statistics, unless the player turned
/// them off: it goes with the launcher's own use to stats.lapi.sh,
/// the cause, the loader, the launcher's version and the signature only.
pub fn count(state: &AppState, event: Event) {
    crate::stats::note(
        state,
        &crate::stats::Note::Crash {
            source: &event.source,
            kind: &event.kind,
            loader: (!event.loader.is_empty()).then_some(event.loader.as_str()),
            version: &event.launcher_version,
            signature: &event.signature,
        },
    );
}

/// The statistics were turned off: counted events that wait go.
pub fn forget_stats(state: &AppState) {
    if let Some(root) = state.data_root() {
        let _ = fs::remove_file(stats_queue(&root));
    }
}

#[cfg(test)]
mod tests;
