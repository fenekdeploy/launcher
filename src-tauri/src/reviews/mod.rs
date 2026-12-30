//! Reviews the player sends to the developers: More → Leave a review.
//!
//! The form builds a [`Draft`]; sending scrubs its text files once more, puts
//! it in `reviews/outbox/` and tries to deliver it: a proof of work for the
//! service's challenge, then the review. Delivered reviews are kept in
//! `reviews/sent.json` with their number and key, so the player can read the
//! answers ([`Reviews::mine`]) and delete a review. Nothing leaves the computer
//! until the player presses Send.

use std::fs;
use std::future::Future;
use std::path::{Path, PathBuf};
use std::pin::Pin;
use std::time::Duration;

use base64::Engine as _;
use chrono::{DateTime, Utc};
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use sha2::{Digest, Sha256};

use crate::error::{LauncherError, LauncherResult};
use crate::help_guide::Shot;
use crate::reports::scrub;
use crate::state::AppState;
use crate::storage::paths::DataRoot;

/// reviews.lapi.sh on the way in use.
fn base() -> String {
    crate::routes::base(crate::routes::Service::Reviews)
}
pub const MIN_MESSAGE_CHARS: usize = 3;
pub const MAX_MESSAGE_CHARS: usize = 5000;
/// A short subject the player gives the review ("Crash with shaders").
pub const MAX_SUBJECT_CHARS: usize = 80;
/// The longest sentence of a hint, and how long after sending one is asked for.
const MAX_HINT_CHARS: usize = 200;
const HINT_MINUTES: i64 = 10;
const MAX_IMAGES: usize = 5;
/// Five of the player's own and the eight logs the launcher may add.
const MAX_TEXTS: usize = 13;
/// The newest part of a text file that is sent.
pub const MAX_TEXT_BYTES: usize = 512 * 1024;
/// All the texts together, as the service counts them.
const MAX_TEXTS_BYTES: usize = 3 * 1024 * 1024;
/// A picture as the form made it (scaled to 2560 pixels).
const MAX_IMAGE_BYTES: usize = 8 * 1024 * 1024;
/// The whole review; the service takes 16 MiB.
const MAX_BODY_BYTES: usize = 15 * 1024 * 1024;
/// Lines of a game log kept.
const LOG_LINES: usize = 1500;
/// Runs and logs older than this are not "the latest".
const RECENT_DAYS: i64 = 7;
/// Launcher failure records of these last days.
const FAILURE_DAYS: i64 = 3;
/// Unsent reviews older than this are dropped.
const OUTBOX_DAYS: i64 = 30;
/// Open reviews (`sent` or `read`) are checked for answers at most this often,
/// unless the player explicitly refreshes. When no review is open or answered lately,
/// zero background requests are sent.
const CHECK_OPEN_MINUTES: i64 = 30;
/// An answered review can get a second answer ("the version with the fix is out"): it is
/// asked about this rarely, for this many days after its last answer.
const CHECK_ANSWERED_MINUTES: i64 = 6 * 60;
const FOLLOW_ANSWERED_DAYS: i64 = 30;
/// The hardest challenge the launcher solves (the service's limit too).
const MAX_BITS: u8 = 28;
/// Reviews remembered in `sent.json`.
const MAX_SENT: usize = 200;
/// Extensions of text files a review takes (the service's list).
pub const TEXT_EXTENSIONS: [&str; 13] = [
    "log",
    "txt",
    "json",
    "json5",
    "toml",
    "cfg",
    "conf",
    "properties",
    "yml",
    "yaml",
    "xml",
    "csv",
    "ini",
];

/// One file of a review: a scrubbed text, or a picture (PNG or JPEG, base64).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct DraftFile {
    pub name: String,
    /// `text` or `image`.
    pub kind: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub text: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub data: Option<String>,
}

/// What the form sends.
#[derive(Debug, Clone, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct Draft {
    pub kind: String,
    pub category: String,
    #[serde(default)]
    pub subcategory: Option<String>,
    /// Optional; one line of at most 80 characters.
    #[serde(default)]
    pub subject: Option<String>,
    pub message: String,
    #[serde(default)]
    pub rating: Option<u8>,
    /// Ask for the answers with the launcher account (any computer).
    #[serde(default)]
    pub link_account: bool,
    #[serde(default)]
    pub diagnostic_id: Option<String>,
    #[serde(default)]
    pub ad: Option<i64>,
    /// The monitoring's server complained about.
    #[serde(default)]
    pub listing: Option<i64>,
    /// What a complaint says is wrong (`complaintReasons` of
    /// shared/reviews-categories.json); the service keeps it only on a complaint.
    #[serde(default)]
    pub reason: Option<String>,
    #[serde(default)]
    pub files: Vec<DraftFile>,
}

/// Texts the form shows before sending, scrubbed.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Found {
    pub files: Vec<DraftFile>,
    pub removed: scrub::Counts,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum Delivery {
    Sent,
    /// Offline, or the service could not take it now: it goes later by itself.
    Queued,
    /// The service will not take it as it is; nothing is kept in the outbox.
    Refused,
}

/// Event pushed to the main window when background review polling finds updated unseen answers.
pub const UNSEEN_EVENT: &str = "reviews://unseen";

/// A review this computer sent (or synced from the signed-in account), with what the
/// service last said of it.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Sent {
    pub id: i64,
    /// Kept in `sent.json`; emptied before the interface gets the list.
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub key: String,
    pub sent_at: DateTime<Utc>,
    pub kind: String,
    pub category: String,
    pub subcategory: String,
    /// What the player called the review, if they did.
    #[serde(default)]
    pub subject: Option<String>,
    /// The start of the message, to recognise it.
    pub excerpt: String,
    pub account: bool,
    /// `sent`, `read`, `answered`, `closed` or `gone`.
    pub status: String,
    #[serde(default)]
    pub reply: Option<String>,
    #[serde(default)]
    pub replied: Option<DateTime<Utc>>,
    /// The player has seen the current answer.
    #[serde(default)]
    pub reply_seen: bool,
    /// A system notification was already shown for the current answer.
    #[serde(default)]
    pub reply_notified: bool,
    /// The launcher's screen the button under the answer opens.
    #[serde(default)]
    pub reply_show: Option<Shot>,
    /// What Fenek found right after the review was sent.
    #[serde(default)]
    pub hint: Option<Hint>,
    #[serde(default)]
    pub hint_seen: bool,
}

/// "The launcher may already have this": a sentence and the launcher's screen it is about.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Hint {
    pub text: String,
    pub show: Shot,
}

/// The service's hint, only one line of words and a screen this launcher shows.
fn hint_of(answer: &Value) -> Option<Hint> {
    let mut hint: Hint = serde_json::from_value(answer.clone()).ok()?;
    hint.text = one_line(&sanitize_reply(&hint.text))?;
    (hint.text.chars().count() <= MAX_HINT_CHARS && crate::help_guide::way(&hint.show).is_some())
        .then_some(hint)
}

/// A place of the service's answer that this launcher shows.
fn shot_of(value: &Value) -> Option<Shot> {
    let shot: Shot = serde_json::from_value(value.clone()).ok()?;
    crate::help_guide::way(&shot).is_some().then_some(shot)
}

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
struct SentFile {
    #[serde(default)]
    checked: Option<DateTime<Utc>>,
    #[serde(default)]
    reviews: Vec<Sent>,
}

impl SentFile {
    /// What the player has not seen yet: the team's answers, and places Fenek found
    /// after the form was left.
    fn unseen(&self) -> usize {
        self.reviews
            .iter()
            .filter(|r| (r.reply.is_some() && !r.reply_seen) || (r.hint.is_some() && !r.hint_seen))
            .count()
    }

    /// Whether a review waits for an answer, or for another one, and the last check is
    /// old enough to ask the service again.
    fn check_due(&self) -> bool {
        let now = Utc::now();
        let every = if self
            .reviews
            .iter()
            .any(|r| matches!(r.status.as_str(), "sent" | "read"))
        {
            CHECK_OPEN_MINUTES
        } else if self.reviews.iter().any(|r| {
            r.status == "answered"
                && r.replied.is_some_and(|at| {
                    now.signed_duration_since(at) < chrono::Duration::days(FOLLOW_ANSWERED_DAYS)
                })
        }) {
            CHECK_ANSWERED_MINUTES
        } else {
            return false;
        };
        self.checked
            .is_none_or(|at| now.signed_duration_since(at) > chrono::Duration::minutes(every))
    }
}

/// A new or updated developer reply that has not triggered an OS notification yet.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct FreshReply {
    pub id: i64,
    pub reply: String,
}

/// Result of a background review-answer check.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PollOutcome {
    pub unseen: usize,
    pub fresh_replies: Vec<FreshReply>,
}

/// The player's reviews, newest first, and how many answers are unread.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Mine {
    pub reviews: Vec<Sent>,
    pub unseen: usize,
    /// Reviews still waiting in the outbox.
    pub waiting: usize,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
struct Pending {
    created: DateTime<Utc>,
    attempts: u32,
    next: DateTime<Utc>,
    link_account: bool,
    /// The launcher account that linked it: the review goes with no other.
    #[serde(default)]
    account: Option<String>,
    /// The review without its challenge.
    body: Value,
}

/// The launcher account's access token, when the player linked a review.
pub enum Token {
    Token(String),
    /// Not signed in (any more): the review goes without the account.
    SignedOut,
    /// The account service did not answer: try later.
    Later,
}

type Boxed<'a, T> = Pin<Box<dyn Future<Output = T> + Send + 'a>>;

pub trait Accounts: Send + Sync {
    fn token<'a>(&'a self, state: &'a AppState) -> Boxed<'a, Token>;
    /// The ID of the launcher account signed in now.
    fn signed_in(&self, state: &AppState) -> Option<String>;
}

impl Accounts for crate::launcher_account::LauncherAccount {
    fn token<'a>(&'a self, state: &'a AppState) -> Boxed<'a, Token> {
        Box::pin(async move {
            if state.accounts_file().launcher_account.is_none() {
                return Token::SignedOut;
            }
            match self.access_token(state).await {
                Ok(token) => Token::Token(token.expose().to_owned()),
                Err(crate::launcher_account::AccountProblem::SignInAgain) => Token::SignedOut,
                Err(_) => Token::Later,
            }
        })
    }

    fn signed_in(&self, state: &AppState) -> Option<String> {
        state.accounts_file().launcher_account.map(|a| a.id)
    }
}

/// A request to the service: method, path, JSON body and headers; the answer's
/// status and body. Tests put a fake service here.
pub trait Transport: Send + Sync {
    fn call<'a>(
        &'a self,
        method: &'a str,
        path: &'a str,
        body: Option<Vec<u8>>,
        headers: Vec<(&'static str, String)>,
    ) -> Boxed<'a, Result<(u16, Vec<u8>), String>>;
}

pub struct Http(crate::net::PublicClient);

impl Http {
    pub fn new(app_version: &str) -> LauncherResult<Self> {
        crate::net::PublicClient::new(crate::net::SourcePolicy::Reviews, app_version).map(Self)
    }
}

impl Transport for Http {
    fn call<'a>(
        &'a self,
        method: &'a str,
        path: &'a str,
        body: Option<Vec<u8>>,
        headers: Vec<(&'static str, String)>,
    ) -> Boxed<'a, Result<(u16, Vec<u8>), String>> {
        Box::pin(async move {
            let url = url::Url::parse(&format!("{}{path}", base())).map_err(|e| e.to_string())?;
            let request = match method {
                "GET" => self.0.get(&url),
                "DELETE" => self.0.delete(&url),
                _ => self.0.post(&url),
            }
            .map_err(|e| e.message)?;
            let mut request = request.timeout(Duration::from_secs(60));
            for (name, value) in headers {
                request = request.header(name, value);
            }
            if let Some(body) = body {
                request = request
                    .header(reqwest::header::CONTENT_TYPE, "application/json")
                    .body(body);
            }
            // The account's export may list many reviews.
            let max = if path == "/v1/export" {
                16 * 1024 * 1024
            } else {
                256 * 1024
            };
            let (status, _, body) = self
                .0
                .get_bounded(request, max)
                .await
                .map_err(|e| e.message)?;
            Ok((status.as_u16(), body))
        })
    }
}

fn dir(root: &DataRoot) -> PathBuf {
    root.path().join("reviews")
}

fn outbox(root: &DataRoot) -> PathBuf {
    dir(root).join("outbox")
}

fn sent_path(root: &DataRoot) -> PathBuf {
    dir(root).join("sent.json")
}

fn read_sent(root: &DataRoot) -> SentFile {
    fs::read(sent_path(root))
        .ok()
        .and_then(|b| serde_json::from_slice(&b).ok())
        .unwrap_or_default()
}

fn write_sent(root: &DataRoot, file: &SentFile) -> LauncherResult<()> {
    fs::create_dir_all(dir(root)).map_err(|e| LauncherError::from_io(&e, "Saving your reviews"))?;
    crate::storage::atomic::write_private(
        &sent_path(root),
        &serde_json::to_vec_pretty(file).unwrap_or_default(),
    )
    .map_err(|e| LauncherError::from_io(&e, "Saving your reviews"))
}

/// Leading zero bits of a hash.
fn zeros(hash: &[u8]) -> u32 {
    let mut count = 0;
    for byte in hash {
        if *byte == 0 {
            count += 8;
        } else {
            return count + byte.leading_zeros();
        }
    }
    count
}

/// The first number that, hashed with the challenge, starts with `bits` zero
/// bits (the service's proof of work).
pub fn solve(challenge: &str, bits: u8) -> String {
    let bits = u32::from(bits.min(MAX_BITS));
    let mut n: u64 = 0;
    loop {
        let nonce = n.to_string();
        if zeros(&Sha256::digest(format!("{challenge}:{nonce}").as_bytes())) >= bits {
            return nonce;
        }
        n += 1;
    }
}

/// One line of text as the service keeps it: no control or reordering
/// characters, spaces collapsed; none when nothing is left.
fn one_line(text: &str) -> Option<String> {
    let words: Vec<&str> = text
        .split(|c: char| {
            c.is_control()
                || c.is_whitespace()
                || matches!(c, '\u{202A}'..='\u{202E}' | '\u{2066}'..='\u{2069}')
        })
        .filter(|w| !w.is_empty())
        .collect();
    (!words.is_empty()).then(|| words.join(" "))
}

/// A file name as the service keeps it, if it names a text file it takes.
pub fn text_name(name: &str) -> Option<String> {
    let base = name.rsplit(['/', '\\']).next().unwrap_or_default();
    let extension = base.rsplit_once('.')?.1.to_ascii_lowercase();
    (TEXT_EXTENSIONS.contains(&extension.as_str()) && !base.starts_with('.'))
        .then(|| base.chars().take(80).collect())
}

fn picture(data: &str) -> LauncherResult<()> {
    let too_big = || {
        LauncherError::invalid_input("A picture is too large. Remove it or choose a smaller one.")
    };
    if data.len() > MAX_IMAGE_BYTES / 3 * 4 + 4 {
        return Err(too_big());
    }
    let bytes = base64::engine::general_purpose::STANDARD
        .decode(data.as_bytes())
        .map_err(|_| LauncherError::invalid_input("Couldn’t read a picture. Add it again."))?;
    let png = bytes.starts_with(&[0x89, b'P', b'N', b'G']);
    let jpeg = bytes.starts_with(&[0xFF, 0xD8, 0xFF]);
    if !png && !jpeg {
        return Err(LauncherError::invalid_input(
            "Couldn’t read a picture. Add it again.",
        ));
    }
    Ok(())
}

/// The newest `max` bytes of a text, cut at a line start.
fn newest(text: &str, max: usize) -> String {
    crate::reports::newest(text, max)
}

fn last_lines(text: &str, lines: usize) -> String {
    let all: Vec<&str> = text.lines().collect();
    all[all.len().saturating_sub(lines)..].join("\n")
}

/// The end of a recent file the game wrote, at most `max` bytes: never through a link on
/// the way, never waiting on a pipe in its place.
fn recent_game_text(base: &Path, relative: &Path, max: u64) -> Option<String> {
    use std::io::{Seek, SeekFrom};
    let mut file = crate::storage::plain::open(base, relative).ok()??;
    let meta = file.metadata().ok()?;
    let recent = meta
        .modified()
        .ok()
        .map(DateTime::<Utc>::from)
        .is_some_and(|t| Utc::now().signed_duration_since(t) < chrono::Duration::days(RECENT_DAYS));
    if !recent {
        return None;
    }
    file.seek(SeekFrom::Start(meta.len().saturating_sub(max)))
        .ok()?;
    let bytes = crate::storage::plain::read_start(file, max).ok()?;
    Some(String::from_utf8_lossy(&bytes).into_owned())
}

fn read_text(path: &Path, max: u64) -> Option<String> {
    use std::io::Read;
    let file = fs::File::open(path).ok()?;
    let length = file.metadata().ok()?.len();
    let mut reader = std::io::BufReader::new(file);
    if length > max {
        use std::io::Seek;
        reader.seek(std::io::SeekFrom::Start(length - max)).ok()?;
    }
    let mut bytes = Vec::new();
    reader.take(max).read_to_end(&mut bytes).ok()?;
    Some(String::from_utf8_lossy(&bytes).into_owned())
}

pub struct Reviews {
    transport: Box<dyn Transport>,
    /// One delivery or check at a time.
    busy: tokio::sync::Mutex<()>,
    wake: tokio::sync::Notify,
}

impl Reviews {
    pub fn new(transport: Box<dyn Transport>) -> Self {
        Self {
            transport,
            busy: tokio::sync::Mutex::new(()),
            wake: tokio::sync::Notify::new(),
        }
    }

    /// The latest logs, scrubbed: the launcher log, the last run of the
    /// installation (or `run_id`'s), the installation's game log, the
    /// launcher's failures of the last days and a short `system.txt`.
    pub fn logs(
        &self,
        state: &AppState,
        instance_id: Option<&str>,
        run_id: Option<&str>,
        home: Option<&Path>,
    ) -> LauncherResult<Found> {
        let root = state.require_data_root()?;
        let instance = instance_id
            .map(|id| {
                id.parse::<crate::storage::paths::InstanceId>()
                    .map_err(|_| LauncherError::invalid_input("This installation does not exist."))
            })
            .transpose()?;
        let cx = crate::reports::scrub_context(state, &root, home);
        let mut found = Found {
            files: Vec::new(),
            removed: scrub::Counts::default(),
        };
        let mut add = |name: &str, text: &str| {
            let (text, counts) = scrub::text(&newest(text, MAX_TEXT_BYTES), &cx);
            found.removed.add(counts);
            if !text.trim().is_empty() {
                found.files.push(DraftFile {
                    name: name.to_owned(),
                    kind: "text".to_owned(),
                    text: Some(text),
                    data: None,
                });
            }
        };
        let logs = root.logs_dir();
        let launcher = crate::journal::tail(&logs.join(crate::journal::LOG_FILE), LOG_LINES);
        if !launcher.is_empty() {
            add("launcher.log", &launcher.join("\n"));
        }
        // The run: the one asked for, else the last one if it was this
        // installation's (or any, without one) and recent.
        let run =
            match run_id {
                Some(id) => Some(uuid::Uuid::parse_str(id).map_err(|_| {
                    LauncherError::invalid_input("This game session doesn’t exist.")
                })?),
                None => state.snapshot().last_run.and_then(|last| {
                    let ours = instance.is_none_or(|id| last.instance_id == Some(id));
                    let fresh = Utc::now().signed_duration_since(last.started_at)
                        < chrono::Duration::days(RECENT_DAYS);
                    (ours && fresh)
                        .then(|| uuid::Uuid::parse_str(&last.run_id).ok())
                        .flatten()
                }),
            };
        if let Some(run) = run {
            let dir = root.run_logs(run);
            if let Some(text) = read_text(&dir.join("output.log"), 8 * 1024 * 1024) {
                add("output.log", &last_lines(&text, LOG_LINES));
            }
            for name in [
                crate::launch::crash::DIAGNOSIS_FILE,
                crate::launch::crash::REPORT_COPY,
                crate::launch::crash::JVM_ERROR_COPY,
            ] {
                if let Some(text) = read_text(&dir.join(name), 4 * 1024 * 1024) {
                    add(name, &text);
                }
            }
        }
        if let Some(id) = instance
            && let Some(text) = recent_game_text(
                &root.game_dir(id),
                Path::new("logs/latest.log"),
                8 * 1024 * 1024,
            )
        {
            add("latest.log", &last_lines(&text, LOG_LINES));
        }
        let failures: Vec<_> = crate::journal::failures(&logs)
            .into_iter()
            .filter(|f| {
                Utc::now().signed_duration_since(f.at) < chrono::Duration::days(FAILURE_DAYS)
            })
            .take(5)
            .map(|mut f| {
                f.log_tail = Vec::new();
                f
            })
            .collect();
        if !failures.is_empty() {
            add(
                "launcher-failures.json",
                &serde_json::to_string_pretty(&failures).unwrap_or_default(),
            );
        }
        let mut system = format!(
            "Launcher {}\nOS {} {}\nLanguage {}\n",
            state.app_version(),
            std::env::consts::OS,
            std::env::consts::ARCH,
            state.settings().language.as_str(),
        );
        if let Some(i) = instance.and_then(|id| state.instance(id)) {
            system.push_str(&format!("Minecraft {}\n", i.version_id));
            if let Some(loader) = &i.loader {
                system.push_str(&format!(
                    "Loader {} {}\n",
                    crate::console::name(&loader.kind),
                    loader.version
                ));
            }
            system.push_str(&format!(
                "Memory for the game {} MiB{}\n",
                state.heap_for_launch(&i),
                if i.memory_auto {
                    " (chosen by the launcher)"
                } else {
                    ""
                }
            ));
            if let Some(java) = &i.java {
                system.push_str(&format!("Java {} ({})\n", java.major, java.release));
            }
            let game = root.game_dir(i.id);
            // Counted only in the game folder's own mods/, never through a link.
            let mods = crate::sandbox::plain_way(&game, Path::new("mods/x"))
                .then(|| fs::read_dir(game.join("mods")))
                .and_then(Result::ok)
                .map(|e| {
                    e.flatten()
                        .filter(|e| e.file_name().to_string_lossy().ends_with(".jar"))
                        .count()
                })
                .unwrap_or(0);
            system.push_str(&format!("Mods {mods}\n"));
        }
        add("system.txt", &system);
        Ok(found)
    }

    /// A text file the player picked, scrubbed like the logs.
    pub fn text_file(
        &self,
        state: &AppState,
        name: &str,
        text: &str,
        home: Option<&Path>,
    ) -> LauncherResult<Found> {
        let name = text_name(name).ok_or_else(|| {
            LauncherError::invalid_input(
                "You can only attach text files, like logs, configs and other plain text.",
            )
        })?;
        if text.contains('\0') {
            return Err(LauncherError::invalid_input(
                "This file isn’t plain text. Only text files can be attached.",
            ));
        }
        let root = state.require_data_root()?;
        let cx = crate::reports::scrub_context(state, &root, home);
        let (text, removed) = scrub::text(&newest(text, MAX_TEXT_BYTES), &cx);
        Ok(Found {
            files: vec![DraftFile {
                name,
                kind: "text".to_owned(),
                text: Some(text),
                data: None,
            }],
            removed,
        })
    }

    /// Checks a draft and builds the review the service gets.
    fn body(&self, state: &AppState, draft: Draft, home: Option<&Path>) -> LauncherResult<Value> {
        let message = draft.message.trim();
        let chars = message.chars().count();
        if chars < MIN_MESSAGE_CHARS {
            return Err(LauncherError::invalid_input("Write a few words first."));
        }
        if chars > MAX_MESSAGE_CHARS {
            return Err(LauncherError::invalid_input(
                "The message is too long. It can be up to 5000 characters.",
            ));
        }
        let subject = draft.subject.as_deref().and_then(one_line);
        if subject
            .as_deref()
            .is_some_and(|s| s.chars().count() > MAX_SUBJECT_CHARS)
        {
            return Err(LauncherError::invalid_input(
                "The subject is too long. It can be up to 80 characters.",
            ));
        }
        let plain = |s: &str, max: usize| {
            !s.is_empty()
                && s.len() <= max
                && s.bytes().all(|b| b.is_ascii_lowercase() || b == b'_')
        };
        if !plain(&draft.kind, 20)
            || !plain(&draft.category, 30)
            || draft.subcategory.as_deref().is_some_and(|s| !plain(s, 30))
        {
            return Err(LauncherError::invalid_input(
                "Choose what the review is about.",
            ));
        }
        let images = draft.files.iter().filter(|f| f.kind == "image").count();
        let texts = draft.files.iter().filter(|f| f.kind == "text").count();
        if images > MAX_IMAGES || texts > MAX_TEXTS {
            return Err(LauncherError::invalid_input(
                "Too many files: 5 pictures and 13 text files at most.",
            ));
        }
        let root = state.require_data_root()?;
        let cx = crate::reports::scrub_context(state, &root, home);
        let mut files = Vec::new();
        for file in draft.files {
            match (file.kind.as_str(), file.text, file.data) {
                ("text", Some(text), None) => {
                    let name = text_name(&file.name).ok_or_else(|| {
                        LauncherError::invalid_input(
                            "You can only attach text files, like logs, configs and other plain text.",
                        )
                    })?;
                    let (text, _) = scrub::text(&newest(&text, MAX_TEXT_BYTES), &cx);
                    files.push(json!({ "name": name, "kind": "text", "text": text }));
                }
                ("image", None, Some(data)) => {
                    picture(&data)?;
                    files.push(json!({ "name": "screenshot.png", "kind": "image", "data": data }));
                }
                _ => {
                    return Err(LauncherError::invalid_input(
                        "Couldn’t read a file. Add it again.",
                    ));
                }
            }
        }
        // The service's own limit for all the texts together.
        let text_bytes: usize = files
            .iter()
            .filter_map(|f| f["text"].as_str())
            .map(str::len)
            .sum();
        if text_bytes > MAX_TEXTS_BYTES {
            return Err(LauncherError::invalid_input(
                "The review is too big. Remove a picture or a long file.",
            ));
        }
        let diagnostic = draft.diagnostic_id.filter(|d| {
            d.len() <= 64
                && d.bytes()
                    .all(|b| b.is_ascii_alphanumeric() || b == b'-' || b == b'_')
        });
        let body = json!({
            "schema": 1,
            "kind": draft.kind,
            "category": draft.category,
            "subcategory": draft.subcategory,
            "subject": subject,
            "message": message,
            "rating": if draft.kind == "impression" { draft.rating.filter(|r| (1..=5).contains(r)) } else { None },
            "launcherVersion": state.app_version(),
            "os": format!("{} {}", std::env::consts::OS, std::env::consts::ARCH),
            "language": state.settings().language.as_str(),
            "installId": state.install_id()?,
            "diagnosticId": diagnostic,
            "ad": draft.ad.filter(|a| *a > 0),
            "listing": draft.listing.filter(|l| (1..=1_000_000_000).contains(l)),
            "reason": draft.reason.filter(|r| {
                !r.is_empty() && r.len() <= 32 && r.bytes().all(|b| b.is_ascii_lowercase() || b == b'_')
            }),
            "files": files,
        });
        if serde_json::to_vec(&body).map_or(0, |b| b.len()) > MAX_BODY_BYTES {
            return Err(LauncherError::invalid_input(
                "The review is too big. Remove a picture or a long file.",
            ));
        }
        Ok(body)
    }

    /// Puts the review in the outbox and tries to send it now.
    pub async fn send(
        &self,
        state: &AppState,
        accounts: &dyn Accounts,
        draft: Draft,
        home: Option<&Path>,
    ) -> LauncherResult<Delivery> {
        let account = draft
            .link_account
            .then(|| accounts.signed_in(state))
            .flatten();
        let failure = draft.diagnostic_id.clone();
        let body = self.body(state, draft, home)?;
        let root = state.require_data_root()?;
        let dir = outbox(&root);
        fs::create_dir_all(&dir).map_err(|e| LauncherError::from_io(&e, "Saving the review"))?;
        let id = uuid::Uuid::new_v4().to_string();
        let pending = Pending {
            created: Utc::now(),
            attempts: 0,
            next: Utc::now(),
            link_account: account.is_some(),
            account,
            body,
        };
        crate::storage::atomic::write_private(
            &dir.join(format!("{id}.json")),
            &serde_json::to_vec(&pending).unwrap_or_default(),
        )
        .map_err(|e| LauncherError::from_io(&e, "Saving the review"))?;
        state.console().info("A review was saved for sending");
        let delivery = self.deliver(state, accounts, &root, &id).await;
        if delivery == Delivery::Queued {
            self.wake.notify_one();
        }
        // Written from the launcher's offer to report its failure: that offer is answered.
        // Any other diagnostic ID names no failure record.
        if let Some(failure) = failure.filter(|_| delivery != Delivery::Refused) {
            let _ = crate::journal::mark_reported(&root.logs_dir(), &failure);
        }
        Ok(delivery)
    }

    /// Sends one review of the outbox: it stays there only while it is `Queued`.
    async fn deliver(
        &self,
        state: &AppState,
        accounts: &dyn Accounts,
        root: &DataRoot,
        id: &str,
    ) -> Delivery {
        let _busy = self.busy.lock().await;
        let path = outbox(root).join(format!("{id}.json"));
        let Some(mut pending) = fs::read(&path)
            .ok()
            .and_then(|b| serde_json::from_slice::<Pending>(&b).ok())
        else {
            return Delivery::Queued;
        };
        if state.offline() {
            return Delivery::Queued;
        }
        let console = state.console();
        let outcome = self.attempt(state, accounts, &pending).await;
        let delivery = match outcome {
            Ok((id, key, linked)) => {
                console.info("The review was sent to the developers");
                let body = &pending.body;
                let text = |k: &str| body[k].as_str().unwrap_or_default().to_owned();
                let mut file = read_sent(root);
                file.reviews.insert(
                    0,
                    Sent {
                        id,
                        key,
                        sent_at: Utc::now(),
                        kind: text("kind"),
                        category: text("category"),
                        subcategory: text("subcategory"),
                        subject: body["subject"].as_str().map(str::to_owned),
                        excerpt: text("message").chars().take(120).collect(),
                        account: linked,
                        status: "sent".to_owned(),
                        reply: None,
                        replied: None,
                        reply_seen: false,
                        reply_notified: false,
                        reply_show: None,
                        hint: None,
                        hint_seen: false,
                    },
                );
                file.reviews.truncate(MAX_SENT);
                let _ = write_sent(root, &file);
                Delivery::Sent
            }
            // The service has it, but its answer names no number to follow it by.
            Err(Some(201)) => {
                console.warn("The review was sent, but its answer could not be read");
                Delivery::Sent
            }
            Err(Some(status)) => {
                console.warn(format!(
                    "The review service refused a review (HTTP {status}); it was dropped"
                ));
                Delivery::Refused
            }
            Err(None) => Delivery::Queued,
        };
        if delivery != Delivery::Queued {
            let _ = fs::remove_file(&path);
        } else {
            pending.attempts += 1;
            let minutes = 2i64.saturating_pow(pending.attempts.min(9)).min(360);
            pending.next = Utc::now() + chrono::Duration::minutes(minutes);
            let _ = crate::storage::atomic::write_private(
                &path,
                &serde_json::to_vec(&pending).unwrap_or_default(),
            );
        }
        delivery
    }

    /// One try: a challenge, its proof of work, the review. Ok with the
    /// number, key and whether it went with the account; Err(Some(status)) when refused for good; Err(None)
    /// to try again later.
    async fn attempt(
        &self,
        state: &AppState,
        accounts: &dyn Accounts,
        pending: &Pending,
    ) -> Result<(i64, String, bool), Option<u16>> {
        let console = state.console();
        let mut headers = Vec::new();
        // Only with the account that linked it: once it signed out, the
        // review goes without an account, whoever signed in since.
        if pending.link_account
            && pending.account.is_some()
            && accounts.signed_in(state) == pending.account
        {
            match accounts.token(state).await {
                Token::Token(token) => headers.push(("authorization", format!("Bearer {token}"))),
                Token::SignedOut => {}
                Token::Later => return Err(None),
            }
        }
        let (status, answer) = self
            .transport
            .call("GET", "/v1/challenge", None, Vec::new())
            .await
            .map_err(|e| {
                console.warn(format!(
                    "Sending a review failed ({e}); it is tried again later"
                ));
                None
            })?;
        let answer: Value = serde_json::from_slice(&answer).unwrap_or(Value::Null);
        let (Some(challenge), Some(bits)) = (answer["challenge"].as_str(), answer["bits"].as_u64())
        else {
            console.warn(format!(
                "The review service is not taking reviews now (HTTP {status}); it is tried again later"
            ));
            return Err(None);
        };
        if challenge.len() > 100 {
            return Err(None);
        }
        let challenge = challenge.to_owned();
        let bits = u8::try_from(bits).unwrap_or(MAX_BITS).min(MAX_BITS);
        let solving = challenge.clone();
        let nonce = tokio::task::spawn_blocking(move || solve(&solving, bits))
            .await
            .map_err(|_| None)?;
        let mut body = pending.body.clone();
        body["challenge"] = json!(challenge);
        body["nonce"] = json!(nonce);
        let linked = !headers.is_empty();
        let (status, answer) = self
            .transport
            .call(
                "POST",
                "/v1/reviews",
                Some(serde_json::to_vec(&body).unwrap_or_default()),
                headers,
            )
            .await
            .map_err(|e| {
                console.warn(format!(
                    "Sending a review failed ({e}); it is tried again later"
                ));
                None
            })?;
        match status {
            201 => {
                let answer: Value = serde_json::from_slice(&answer).unwrap_or(Value::Null);
                match (answer["id"].as_i64(), answer["key"].as_str()) {
                    (Some(id), Some(key))
                        if id > 0
                            && key.len() == 64
                            && key.bytes().all(|b| b.is_ascii_hexdigit()) =>
                    {
                        Ok((id, key.to_owned(), linked))
                    }
                    _ => Err(Some(status)),
                }
            }
            400 | 413 | 415 | 422 => Err(Some(status)),
            _ => {
                console.warn(format!(
                    "Sending a review failed (HTTP {status}); it is tried again later"
                ));
                Err(None)
            }
        }
    }

    /// One pass of the uploader: reviews whose time has come.
    pub async fn flush(&self, state: &AppState, accounts: &dyn Accounts) {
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
                        let id = name.strip_suffix(".json")?.to_owned();
                        let pending: Pending =
                            serde_json::from_slice(&fs::read(e.path()).ok()?).ok()?;
                        Some((id, pending))
                    })
                    .collect()
            })
            .unwrap_or_default();
        for (id, pending) in due {
            if Utc::now().signed_duration_since(pending.created)
                > chrono::Duration::days(OUTBOX_DAYS)
            {
                let _ = fs::remove_file(dir.join(format!("{id}.json")));
                continue;
            }
            if pending.next <= Utc::now() {
                self.deliver(state, accounts, &root, &id).await;
            }
        }
    }

    /// Waits until a review waits for sending, or `every` passed.
    pub async fn wait(&self, every: Duration) {
        let _ = tokio::time::timeout(every, self.wake.notified()).await;
    }

    /// The player's reviews. Asks the service for answers when `refresh`, or
    /// when a review is open or answered lately and its next check is due.
    /// Sends zero network requests when `refresh == false` and there is no such review.
    pub async fn mine(
        &self,
        state: &AppState,
        accounts: &dyn Accounts,
        refresh: bool,
    ) -> LauncherResult<Mine> {
        let root = state.require_data_root()?;
        let mut file = read_sent(&root);
        let due = file.check_due();
        let signed_in = accounts.signed_in(state).is_some();
        if ((refresh && (!file.reviews.is_empty() || signed_in)) || due) && !state.offline() {
            let _busy = self.busy.lock().await;
            file = read_sent(&root);
            if self.check(state, accounts, &mut file, refresh).await {
                file.checked = Some(Utc::now());
                write_sent(&root, &file)?;
            }
        }
        let waiting = fs::read_dir(outbox(&root))
            .map(|e| e.flatten().count())
            .unwrap_or(0);
        let unseen = file.unseen();
        let reviews = file
            .reviews
            .into_iter()
            .map(|r| Sent {
                key: String::new(),
                ..r
            })
            .collect();
        Ok(Mine {
            reviews,
            unseen,
            waiting,
        })
    }

    /// Background check for replies to open reviews (`sent` or `read`) and for a second
    /// reply to one answered lately. Returns `None` immediately with zero network requests
    /// when there is none, when offline, or when the next check is not due.
    pub async fn poll_answers(
        &self,
        state: &AppState,
        accounts: &dyn Accounts,
    ) -> Option<PollOutcome> {
        let root = state.data_root()?;
        if state.offline() {
            return None;
        }
        if !read_sent(&root).check_due() {
            return None;
        }
        let _busy = self.busy.lock().await;
        let mut file = read_sent(&root);
        if !file.check_due() {
            return None;
        }
        let before_unseen = file.unseen();
        if !self.check(state, accounts, &mut file, false).await {
            return None;
        }
        file.checked = Some(Utc::now());
        if write_sent(&root, &file).is_err() {
            return None;
        }
        let unseen = file.unseen();
        let fresh_replies: Vec<FreshReply> = file
            .reviews
            .iter()
            .filter_map(|r| {
                if !r.reply_seen && !r.reply_notified {
                    r.reply.as_ref().map(|reply| FreshReply {
                        id: r.id,
                        reply: reply.clone(),
                    })
                } else {
                    None
                }
            })
            .collect();
        if fresh_replies.is_empty() && unseen == before_unseen {
            return None;
        }
        Some(PollOutcome {
            unseen,
            fresh_replies,
        })
    }

    /// Marks the given review IDs as having already shown an OS notification so the
    /// same reply never triggers a duplicate toast after restart.
    pub async fn mark_notified(&self, state: &AppState, ids: &[i64]) -> LauncherResult<()> {
        if ids.is_empty() {
            return Ok(());
        }
        let root = state.require_data_root()?;
        // Not beside a check or a sending, which would write over the marks.
        let _busy = self.busy.lock().await;
        let mut file = read_sent(&root);
        let mut changed = false;
        for review in &mut file.reviews {
            if ids.contains(&review.id) && !review.reply_notified {
                review.reply_notified = true;
                changed = true;
            }
        }
        if changed {
            write_sent(&root, &file)?;
        }
        Ok(())
    }

    /// Everything the service keeps about the signed-in account's reviews
    /// none when signed out or the service did not answer.
    pub async fn export(&self, state: &AppState, accounts: &dyn Accounts) -> Option<Value> {
        let Token::Token(token) = accounts.token(state).await else {
            return None;
        };
        let headers = vec![("authorization", format!("Bearer {token}"))];
        match self
            .transport
            .call("GET", "/v1/export", None, headers)
            .await
        {
            Ok((200, body)) => serde_json::from_slice(&body).ok(),
            _ => None,
        }
    }

    /// Asks the service for the reviews' states; true when at least one request answered.
    /// Anonymous reviews (`!account`) are never sent in the same HTTP request as the
    /// account's Bearer token, preserving privacy.
    async fn check(
        &self,
        state: &AppState,
        accounts: &dyn Accounts,
        file: &mut SentFile,
        include_account: bool,
    ) -> bool {
        let anon_keys: Vec<Value> = file
            .reviews
            .iter()
            .filter(|r| !r.account && !r.key.is_empty() && r.status != "gone")
            .take(50)
            .map(|r| json!({ "id": r.id, "key": r.key }))
            .collect();
        let account_keys: Vec<Value> = file
            .reviews
            .iter()
            .filter(|r| r.account && !r.key.is_empty() && r.status != "gone")
            .take(50)
            .map(|r| json!({ "id": r.id, "key": r.key }))
            .collect();
        let has_account_reviews = file.reviews.iter().any(|r| r.account && r.status != "gone");
        let ask_account =
            accounts.signed_in(state).is_some() && (include_account || has_account_reviews);

        let mut answered = false;

        if !anon_keys.is_empty() {
            let body = serde_json::to_vec(&json!({ "reviews": anon_keys })).unwrap_or_default();
            if let Ok((200, raw)) = self
                .transport
                .call("POST", "/v1/status", Some(body), Vec::new())
                .await
            {
                let parsed: Value = serde_json::from_slice(&raw).unwrap_or(Value::Null);
                apply_status_items(&mut file.reviews, &parsed, false);
                answered = true;
            }
        }

        if ask_account {
            let mut headers = Vec::new();
            if let Token::Token(token) = accounts.token(state).await {
                headers.push(("authorization", format!("Bearer {token}")));
            }
            if !headers.is_empty() || !account_keys.is_empty() {
                let allow_import = !headers.is_empty();
                let body =
                    serde_json::to_vec(&json!({ "reviews": account_keys })).unwrap_or_default();
                if let Ok((200, raw)) = self
                    .transport
                    .call("POST", "/v1/status", Some(body), headers)
                    .await
                {
                    let parsed: Value = serde_json::from_slice(&raw).unwrap_or(Value::Null);
                    apply_status_items(&mut file.reviews, &parsed, allow_import);
                    answered = true;
                }
            }
        } else if !account_keys.is_empty() {
            // Signed out on this device, but still hold the local key of a previously
            // account-linked review: query by key without Bearer.
            let body = serde_json::to_vec(&json!({ "reviews": account_keys })).unwrap_or_default();
            if let Ok((200, raw)) = self
                .transport
                .call("POST", "/v1/status", Some(body), Vec::new())
                .await
            {
                let parsed: Value = serde_json::from_slice(&raw).unwrap_or(Value::Null);
                apply_status_items(&mut file.reviews, &parsed, false);
                answered = true;
            }
        }

        answered
    }

    /// The launcher account left this device: its reviews, the ones sent here with it
    /// and the ones brought from the service, leave the list, so the next player on a
    /// shared computer does not read them. The account brings them back after a sign-in.
    pub async fn forget_account(&self, state: &AppState) -> LauncherResult<()> {
        let root = state.require_data_root()?;
        let _busy = self.busy.lock().await;
        let mut file = read_sent(&root);
        let before = file.reviews.len();
        file.reviews.retain(|r| !r.account);
        if file.reviews.len() == before {
            return Ok(());
        }
        write_sent(&root, &file)
    }

    /// Asks whether the launcher already has what the review just sent wishes for:
    /// the service waits for Fenek's look at it, 25 seconds at most. The answer is kept with
    /// the review, so it is under My reviews also when the player left the form.
    pub async fn hint(&self, state: &AppState) -> Option<Hint> {
        let root = state.data_root()?;
        let review = read_sent(&root).reviews.into_iter().next()?;
        let fresh = Utc::now().signed_duration_since(review.sent_at)
            < chrono::Duration::minutes(HINT_MINUTES);
        if !fresh || review.key.is_empty() || review.hint.is_some() {
            return None;
        }
        let headers = vec![("x-review-key", review.key)];
        let path = format!("/v1/reviews/{}/hint", review.id);
        // Not under `busy`: a check or another sending does not wait for it.
        let answer = self.transport.call("POST", &path, None, headers).await;
        let Ok((200, body)) = answer else {
            return None;
        };
        let hint = hint_of(&serde_json::from_slice(&body).ok()?)?;
        let _busy = self.busy.lock().await;
        let mut file = read_sent(&root);
        file.reviews.iter_mut().find(|r| r.id == review.id)?.hint = Some(hint.clone());
        write_sent(&root, &file).ok()?;
        Some(hint)
    }

    /// The player saw Fenek's places under the sent form; answers keep their mark.
    pub async fn hints_seen(&self, state: &AppState) -> LauncherResult<()> {
        let root = state.require_data_root()?;
        let _busy = self.busy.lock().await;
        let mut file = read_sent(&root);
        for review in &mut file.reviews {
            review.hint_seen = review.hint.is_some();
        }
        write_sent(&root, &file)
    }

    /// The player has read the answers.
    pub async fn seen(&self, state: &AppState) -> LauncherResult<()> {
        let root = state.require_data_root()?;
        // Not beside a check or a sending, which would write over the marks.
        let _busy = self.busy.lock().await;
        let mut file = read_sent(&root);
        for review in &mut file.reviews {
            review.reply_seen = true;
            review.reply_notified = true;
            review.hint_seen = review.hint.is_some();
        }
        write_sent(&root, &file)
    }

    /// Deletes a review on the service and here. Uses the local key when present, or
    /// the signed-in account's Bearer token for a review synced from another device.
    pub async fn delete(
        &self,
        state: &AppState,
        accounts: &dyn Accounts,
        id: i64,
    ) -> LauncherResult<()> {
        let root = state.require_data_root()?;
        let file = read_sent(&root);
        let review =
            file.reviews.iter().find(|r| r.id == id).ok_or_else(|| {
                LauncherError::invalid_input("This review isn’t on this computer.")
            })?;
        let key = review.key.clone();
        let account_linked = review.account;
        let headers = if !key.is_empty() {
            vec![("x-review-key", key)]
        } else if account_linked {
            match accounts.token(state).await {
                Token::Token(token) => vec![("authorization", format!("Bearer {token}"))],
                Token::SignedOut => {
                    return Err(LauncherError::new(
                        crate::error::ErrorCode::AuthReauthRequired,
                        "Sign in to your launcher account again.",
                    ));
                }
                Token::Later => {
                    return Err(LauncherError::new(
                        crate::error::ErrorCode::NetworkError,
                        "The review service could not be reached. Try again later.",
                    ));
                }
            }
        } else {
            return Err(LauncherError::invalid_input(
                "This review isn’t on this computer.",
            ));
        };
        let _busy = self.busy.lock().await;
        let result = self
            .transport
            .call("DELETE", &format!("/v1/reviews/{id}"), None, headers)
            .await;
        match result {
            Ok((204 | 404, _)) => {
                let mut file = read_sent(&root);
                file.reviews.retain(|r| r.id != id);
                write_sent(&root, &file)
            }
            _ => Err(LauncherError::new(
                crate::error::ErrorCode::NetworkError,
                "The review service could not be reached. Try again later.",
            )),
        }
    }
}

fn sanitize_reply(raw: &str) -> String {
    raw.chars()
        .filter(|c| !c.is_control() || *c == '\n')
        .take(5000)
        .collect()
}

fn sanitize_subject(raw: &str) -> Option<String> {
    let clean: String = raw
        .chars()
        .filter(|c| !c.is_control())
        .take(MAX_SUBJECT_CHARS)
        .collect();
    let trimmed = clean.trim();
    (!trimmed.is_empty()).then(|| trimmed.to_owned())
}

fn apply_status_items(reviews: &mut Vec<Sent>, answer: &Value, allow_import: bool) {
    let mut imported = false;
    for item in answer["reviews"].as_array().into_iter().flatten() {
        let Some(id) = item["id"].as_i64() else {
            continue;
        };
        let status = item["status"].as_str().unwrap_or("read");
        if !matches!(status, "sent" | "read" | "answered" | "closed" | "gone") {
            continue;
        }
        let reply = item["reply"].as_str().map(sanitize_reply);
        let replied = item["replied"]
            .as_i64()
            .and_then(|t| DateTime::from_timestamp(t, 0));

        if let Some(review) = reviews.iter_mut().find(|r| r.id == id) {
            review.status = status.to_owned();
            if reply.is_some() && reply != review.reply {
                review.reply = reply;
                review.reply_seen = false;
                review.reply_notified = false;
                review.replied = replied;
                review.reply_show = shot_of(&item["show"]);
            }
        } else if allow_import && status != "gone" {
            let sent_at = item["received"]
                .as_i64()
                .filter(|&t| t > 0)
                .and_then(|t| DateTime::from_timestamp(t, 0))
                .unwrap_or_else(Utc::now);
            let subject = item["subject"].as_str().and_then(sanitize_subject);
            let has_reply = reply.is_some();
            reviews.push(Sent {
                id,
                key: String::new(),
                sent_at,
                kind: String::new(),
                category: "other".to_owned(),
                subcategory: String::new(),
                subject,
                excerpt: String::new(),
                account: true,
                status: status.to_owned(),
                reply,
                replied,
                reply_seen: !has_reply,
                reply_notified: !has_reply,
                reply_show: shot_of(&item["show"]),
                hint: None,
                hint_seen: false,
            });
            imported = true;
        }
    }
    if imported {
        reviews.sort_by(|a, b| b.sent_at.cmp(&a.sent_at).then_with(|| b.id.cmp(&a.id)));
        reviews.truncate(MAX_SENT);
    }
}

#[cfg(test)]
mod tests;
