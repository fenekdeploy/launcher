//! The console journal: what the launcher did and what the game printed,
//! for the console window.
//!
//! Entries live only in memory, in a ring of [`CAPACITY`] entries; the oldest are
//! dropped first. Game lines arrive already redacted (launch/redact.rs) and
//! launcher entries are written from values that never hold a token, an
//! authorization code or a password. The console window polls [`Console::read`]
//! with the last sequence number it has seen.
//!
//! Launcher entries are also appended to `logs/launcher.log` once the data folder
//! is known (journal.rs); game output has its own run logs.

use std::collections::{BTreeMap, VecDeque};
use std::sync::{Mutex, PoisonError};

use chrono::{DateTime, Utc};
use serde::Serialize;

use crate::launch::crash::CrashKind;
use crate::state::dto::{InstallState, RunState};
use crate::storage::models::{OperationKind, Outcome};

/// Entries kept in memory.
pub const CAPACITY: usize = 10_000;
/// Longer lines are cut (with a marker) so one runaway line cannot fill memory.
pub const MAX_LINE_BYTES: usize = 64 * 1024;
/// Entries returned by one read.
pub const PAGE: usize = 2_000;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum Source {
    Launcher,
    Game,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum Level {
    Info,
    Warn,
    Error,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Entry {
    /// Increases by one per entry for the whole session, starting at 1.
    pub seq: u64,
    pub at: DateTime<Utc>,
    pub source: Source,
    pub level: Level,
    /// Game lines from standard error.
    #[serde(skip_serializing_if = "std::ops::Not::not")]
    pub stderr: bool,
    pub text: String,
    /// The same in parts, for the lines a player asks about.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub said: Option<Said>,
}

/// What a launcher's entry says, in parts: the console window puts it in the player's
/// language, while the text itself, `launcher.log` and a shared log keep the text as it is.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(
    tag = "what",
    rename_all = "camelCase",
    rename_all_fields = "camelCase"
)]
pub enum Said {
    /// A game starts, with this many mods and at most this memory.
    Starting {
        name: String,
        mods: u32,
        heap_mib: u32,
    },
    /// The entries after it, indented, are the game's arguments.
    Arguments,
    /// Why the game broke off: the cause as the crash window names it.
    Crash {
        kind: CrashKind,
        details: BTreeMap<String, String>,
    },
    Ended {
        state: RunState,
        ms: Option<u64>,
    },
    Created {
        name: String,
    },
    /// An installation or a repair moves on.
    Phase {
        kind: OperationKind,
        phase: InstallState,
    },
    Finished {
        kind: OperationKind,
        outcome: Outcome,
        name: String,
        files: u64,
        bytes: u64,
    },
}

/// Entries after a sequence number.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Page {
    pub entries: Vec<Entry>,
    /// Pass back as `after` to continue.
    pub last_seq: u64,
    /// Entries after the requested point that were already dropped from memory.
    pub missed: u64,
}

#[derive(Default)]
struct Ring {
    entries: VecDeque<Entry>,
    last_seq: u64,
    /// Errors the game printed, each with its stack counted once.
    game_errors: u64,
}

#[derive(Default)]
pub struct Console {
    ring: Mutex<Ring>,
    file: Mutex<Option<crate::journal::LogFile>>,
}

/// Cuts `text` to at most `max` bytes on a character boundary.
fn bounded(text: &str, max: usize) -> String {
    if text.len() <= max {
        return text.to_owned();
    }
    let mut end = max;
    while !text.is_char_boundary(end) {
        end -= 1;
    }
    format!("{} [… {} bytes cut]", &text[..end], text.len() - end)
}

/// The line that names a thrown error ("java.lang.NoClassDefFoundError: …",
/// "Exception in thread "main" …") and the lines of its stack ("at …",
/// "Caused by: …", "Suppressed: …", "... 12 more").
static THROWN: std::sync::LazyLock<regex::Regex> = std::sync::LazyLock::new(|| {
    regex::Regex::new(
        r"^(?:Exception in thread |(?:[a-z_][A-Za-z0-9_$]*\.)+[A-Z][A-Za-z0-9_$]*(?:Error|Exception|Throwable)(?::|$)|Caused by: |Suppressed: |\.\.\. \d+ (?:more|common frames omitted)$)",
    )
    .expect("thrown pattern")
});

/// The lines in which Java or the game says it stopped: Java's own start errors
/// ("Error: Could not find or load main class …", "Invalid maximum heap size"), its
/// fatal error header ("# A fatal error has been detected …", "#  EXCEPTION_ACCESS_VIOLATION")
/// and the game's crash marks ("#@!@# Game crashed!", "---- Minecraft Crash Report ----").
static FATAL: std::sync::LazyLock<regex::Regex> = std::sync::LazyLock::new(|| {
    regex::Regex::new(
        r"^(?:Error: |Error occurred during initialization of VM|Could not create the Java Virtual Machine|Invalid (?:initial|maximum) heap size|Unrecognized VM option|There is insufficient memory for the Java Runtime|# A fatal error has been detected|#  (?:EXCEPTION_[A-Z_]+|SIG[A-Z]+ |Internal Error|Out of Memory Error)|#@!@# Game crashed!|---- Minecraft Crash Report)",
    )
    .expect("fatal pattern")
});

/// A stack frame: "at" after leading whitespace.
fn is_frame(text: &str) -> bool {
    text.starts_with([' ', '\t']) && text.trim_start().starts_with("at ")
}

/// Level of a game line from the logger's usual markers (`[main/WARN]`,
/// `[Render thread/ERROR]`, `WARN:`) and from a thrown error with its stack;
/// everything else is information.
pub fn game_level(text: &str) -> Level {
    let mut end = text.len().min(160);
    while !text.is_char_boundary(end) {
        end -= 1;
    }
    let head = &text[..end];
    if head.contains("/ERROR]")
        || head.contains("/FATAL]")
        || head.contains("[SEVERE]")
        || is_frame(head)
        || THROWN.is_match(head.trim_start())
        || FATAL.is_match(head.trim_start())
    {
        Level::Error
    } else if head.contains("/WARN]") || head.contains("[WARNING]") {
        Level::Warn
    } else {
        Level::Info
    }
}

impl Console {
    fn push(&self, source: Source, level: Level, stderr: bool, text: &str, said: Option<Said>) {
        let mut ring = self.ring.lock().unwrap_or_else(PoisonError::into_inner);
        if source == Source::Game && level == Level::Error {
            let goes_on = ring
                .entries
                .iter()
                .rev()
                .find(|e| e.source == Source::Game)
                .is_some_and(|e| e.level == Level::Error)
                && THROWN.is_match(text.trim_start());
            if !goes_on && !is_frame(text) {
                ring.game_errors += 1;
            }
        }
        ring.last_seq += 1;
        let entry = Entry {
            seq: ring.last_seq,
            at: Utc::now(),
            source,
            level,
            stderr,
            text: bounded(text, MAX_LINE_BYTES),
            said,
        };
        if source == Source::Launcher
            && let Some(file) = self
                .file
                .lock()
                .unwrap_or_else(PoisonError::into_inner)
                .as_mut()
        {
            file.write_line(&format!(
                "{} {:<5} {}",
                entry.at.format("%Y-%m-%d %H:%M:%S%.3f"),
                name(&level),
                entry.text
            ));
        }
        if ring.entries.len() == CAPACITY {
            ring.entries.pop_front();
        }
        ring.entries.push_back(entry);
    }

    /// Errors the game printed since the launcher started; the lines of a thrown error's
    /// stack belong to the error above them.
    pub fn game_errors(&self) -> u64 {
        self.ring
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .game_errors
    }

    /// From now on launcher entries are written to `file` too.
    pub fn attach_file(&self, file: crate::journal::LogFile) {
        *self.file.lock().unwrap_or_else(PoisonError::into_inner) = Some(file);
    }

    pub fn info(&self, text: impl AsRef<str>) {
        self.push(Source::Launcher, Level::Info, false, text.as_ref(), None);
    }

    pub fn warn(&self, text: impl AsRef<str>) {
        self.push(Source::Launcher, Level::Warn, false, text.as_ref(), None);
    }

    pub fn error(&self, text: impl AsRef<str>) {
        self.push(Source::Launcher, Level::Error, false, text.as_ref(), None);
    }

    /// A launcher's entry the console window can say in the player's language.
    pub fn say(&self, level: Level, text: impl AsRef<str>, said: Said) {
        self.push(Source::Launcher, level, false, text.as_ref(), Some(said));
    }
}

type WarnHook = Box<dyn Fn(&str) + Send + Sync>;

static WARN_HOOK: std::sync::OnceLock<WarnHook> = std::sync::OnceLock::new();

/// Registers the launcher's console so background services without an
/// [`AppState`] reference can still append warnings to `launcher.log`.
pub fn set_warn_hook(hook: impl Fn(&str) + Send + Sync + 'static) {
    let _ = WARN_HOOK.set(Box::new(hook));
}

/// Writes a warning line to the launcher console and `launcher.log` when
/// initialized; a silent no-op in unit tests without a running app.
pub fn global_warn(text: impl AsRef<str>) {
    if let Some(hook) = WARN_HOOK.get() {
        hook(text.as_ref());
    }
}

impl Console {
    /// One redacted line of game output.
    pub fn game(&self, stderr: bool, text: &str) {
        self.push(Source::Game, game_level(text), stderr, text, None);
    }

    /// A game entry whose level is already known (a folded log4j event).
    pub fn game_event(&self, level: Level, text: &str) {
        self.push(Source::Game, level, false, text, None);
    }

    /// Up to [`PAGE`] entries after `after`.
    pub fn read(&self, after: u64) -> Page {
        let ring = self.ring.lock().unwrap_or_else(PoisonError::into_inner);
        let first = ring.entries.front().map_or(ring.last_seq + 1, |e| e.seq);
        let missed = first.saturating_sub(after.saturating_add(1));
        let entries: Vec<Entry> = ring
            .entries
            .iter()
            .skip_while(|e| e.seq <= after)
            .take(PAGE)
            .cloned()
            .collect();
        Page {
            last_seq: entries.last().map_or(after.max(first - 1), |e| e.seq),
            entries,
            missed,
        }
    }
}

/// Folds the game's log4j XML events (what Minecraft prints when started with
/// its launcher logging configuration) into one readable entry each:
/// `[thread/LEVEL] logger: message`, plus a stack trace when there is one. Any
/// other line passes through unchanged.
#[derive(Default)]
pub struct GameLines {
    pending: Option<String>,
}

const EVENT_START: &str = "<log4j:Event ";
const EVENT_END: &str = "</log4j:Event>";

impl GameLines {
    /// Feeds one standard-output line; returns what the console shows, if
    /// anything yet.
    pub fn feed(&mut self, line: &str) -> Option<(Level, String)> {
        let trimmed = line.trim();
        if let Some(pending) = &mut self.pending {
            pending.push_str(line);
            pending.push('\n');
            if trimmed.ends_with(EVENT_END) || pending.len() > MAX_LINE_BYTES {
                let event = self.pending.take().unwrap_or_default();
                return Some(fold(&event));
            }
            return None;
        }
        if trimmed == EVENT_END {
            // A stray closing tag (e.g. a log sliced mid-event) adds only XML noise.
            return None;
        }
        if trimmed.starts_with(EVENT_START) {
            if trimmed.ends_with(EVENT_END) {
                return Some(fold(trimmed));
            }
            self.pending = Some(format!("{line}\n"));
            return None;
        }
        Some((game_level(line), line.to_owned()))
    }

    /// Emits any unfinished pending event when the game stream closes.
    pub fn flush(&mut self) -> Option<(Level, String)> {
        let event = self.pending.take()?;
        Some(fold(&event))
    }
}

/// Folds any log4j XML events in `raw` into console-formatted lines using the
/// same [`GameLines`] parser as the live console.
pub fn fold_text(raw: &str) -> String {
    if !raw.contains("<log4j:") && !raw.contains(EVENT_END) {
        return raw.to_owned();
    }
    let mut parser = GameLines::default();
    let mut out: Vec<String> = Vec::new();
    for line in raw.lines() {
        if let Some((_, folded)) = parser.feed(line) {
            out.push(folded);
        }
    }
    if let Some((_, folded)) = parser.flush() {
        out.push(folded);
    }
    let mut joined = out.join("\n");
    if raw.ends_with('\n') && !joined.is_empty() {
        joined.push('\n');
    }
    joined
}

fn attribute<'a>(tag: &'a str, name: &str) -> Option<&'a str> {
    let start = tag.find(&format!(" {name}=\""))? + name.len() + 3;
    let len = tag[start..].find('"')?;
    Some(&tag[start..start + len])
}

fn cdata(event: &str, element: &str) -> Option<String> {
    let open = format!("<log4j:{element}><![CDATA[");
    let start = event.find(&open)? + open.len();
    let rest = &event[start..];
    let close = format!("]]></log4j:{element}>");
    let len = rest.find(&close).or_else(|| rest.find("]]>"))?;
    Some(rest[..len].replace("]]]]><![CDATA[>", "]]>"))
}

fn unescape(text: &str) -> String {
    text.replace("&quot;", "\"")
        .replace("&apos;", "'")
        .replace("&lt;", "<")
        .replace("&gt;", ">")
        .replace("&amp;", "&")
}

/// One log4j event as a console line; unreadable events stay as they were.
fn fold(event: &str) -> (Level, String) {
    let tag = event.split('>').next().unwrap_or(event);
    let (Some(level), Some(message)) = (attribute(tag, "level"), cdata(event, "Message")) else {
        return (Level::Info, event.trim_end().to_owned());
    };
    let thread = attribute(tag, "thread").map(unescape).unwrap_or_default();
    let logger = attribute(tag, "logger").map(unescape).unwrap_or_default();
    let mut text = format!("[{thread}/{level}] {logger}: {message}");
    if let Some(trace) = cdata(event, "Throwable") {
        text.push('\n');
        text.push_str(trace.trim_end());
    }
    let level = match level {
        "ERROR" | "FATAL" => Level::Error,
        "WARN" => Level::Warn,
        _ => Level::Info,
    };
    (level, text)
}

/// A value's serialized (snake_case) name, for journal text.
pub fn name<T: Serialize>(value: &T) -> String {
    serde_json::to_value(value)
        .ok()
        .and_then(|v| v.as_str().map(str::to_owned))
        .unwrap_or_default()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn reads_continue_where_they_stopped() {
        let console = Console::default();
        console.info("started");
        console.game(false, "[12:00:00] [main/WARN]: low memory");
        console.game(true, "[12:00:01] [Render thread/ERROR]: crash");
        let page = console.read(0);
        assert_eq!(page.entries.len(), 3);
        assert_eq!(page.missed, 0);
        assert_eq!(page.entries[1].level, Level::Warn);
        assert_eq!(page.entries[2].level, Level::Error);
        assert!(page.entries[2].stderr);
        assert_eq!(page.entries[0].source, Source::Launcher);
        let next = console.read(page.last_seq);
        assert!(next.entries.is_empty());
        assert_eq!(next.last_seq, 3);
        console.error("failed");
        let next = console.read(page.last_seq);
        assert_eq!(next.entries.len(), 1);
        assert_eq!(next.entries[0].seq, 4);
    }

    #[test]
    fn a_launchers_line_keeps_its_english_text_beside_its_parts() {
        let console = Console::default();
        console.info("plain");
        console.say(
            Level::Info,
            "Run 1a2b of \"Lab\": preflight",
            Said::Starting {
                name: "Lab".into(),
                mods: 3,
                heap_mib: 4096,
            },
        );
        console.say(
            Level::Error,
            "install abc: failed",
            Said::Finished {
                kind: OperationKind::Install,
                outcome: Outcome::Failed,
                name: "Lab".into(),
                files: 2,
                bytes: 5,
            },
        );
        let page = serde_json::to_value(console.read(0)).unwrap();
        assert!(page["entries"][0].get("said").is_none());
        assert_eq!(page["entries"][1]["text"], "Run 1a2b of \"Lab\": preflight");
        // The window's names for them (src/lib/contracts.ts, ConsoleSaid).
        assert_eq!(
            page["entries"][1]["said"],
            serde_json::json!({"what": "starting", "name": "Lab", "mods": 3, "heapMib": 4096})
        );
        assert_eq!(page["entries"][2]["level"], "error");
        assert_eq!(
            page["entries"][2]["said"],
            serde_json::json!({
                "what": "finished", "kind": "install", "outcome": "failed",
                "name": "Lab", "files": 2, "bytes": 5
            })
        );
    }

    #[test]
    fn the_oldest_entries_are_dropped_and_reported() {
        let console = Console::default();
        for i in 0..CAPACITY + 5 {
            console.info(format!("line {i}"));
        }
        let page = console.read(0);
        assert_eq!(page.missed, 5);
        assert_eq!(page.entries.len(), PAGE);
        assert_eq!(page.entries[0].text, "line 5");
        // A reader that is up to date misses nothing.
        let last = (CAPACITY + 5) as u64;
        assert_eq!(console.read(last).missed, 0);
        assert_eq!(console.read(last).last_seq, last);
    }

    #[test]
    fn a_thrown_error_and_its_stack_are_errors() {
        for line in [
            "java.lang.NoClassDefFoundError: Could not initialize class com.sun.jna.Native",
            "java.lang.IllegalStateException",
            "Exception in thread \"main\" java.lang.RuntimeException: boom",
            "\tat com.sun.jna.NativeLong.<clinit>(NativeLong.java:35)",
            "    at net.minecraft.client.main.Main.main(Main.java:172)",
            "Caused by: java.lang.ExceptionInInitializerError",
            "\tSuppressed: java.io.IOException: closed",
            "\t... 12 more",
            "\t... 3 common frames omitted",
            "Error: Could not find or load main class net.minecraft.client.main.Main",
            "Error occurred during initialization of VM",
            "Invalid maximum heap size: -Xmx99999g",
            "Unrecognized VM option 'UseFastStuff'",
            "# A fatal error has been detected by the Java Runtime Environment:",
            "#  EXCEPTION_ACCESS_VIOLATION (0xc0000005) at pc=0x00007ffb, pid=4242, tid=17",
            "#  SIGSEGV (0xb) at pc=0x00007f, pid=42, tid=43",
            "#@!@# Game crashed! Crash report saved to: #@!@# crash-2026-11-20.txt",
            "---- Minecraft Crash Report ----",
            "2013-07-01 12:00:00 [SEVERE] Unreported exception thrown!",
        ] {
            assert_eq!(game_level(line), Level::Error, "{line}");
        }
        for line in [
            "[12:00:01] [main/INFO]: Loaded 3 mods",
            "Error count is zero",
            "# Java options of this run",
            "Errors: none",
            "at the end of the world",
            "Description: Initializing game",
            "[12:00:02] [main/INFO]: java.lang.String is fine",
        ] {
            assert_eq!(game_level(line), Level::Info, "{line}");
        }
    }

    #[test]
    fn a_character_across_the_level_window_is_no_problem() {
        // "你" is three bytes: byte 160 falls inside one.
        let line = format!("[12:00:00] [Render thread/ERROR]: x{}", "你".repeat(60));
        assert!(!line.is_char_boundary(160));
        assert_eq!(game_level(&line), Level::Error);
        let console = Console::default();
        console.game(true, &line);
        assert_eq!(console.read(0).entries.len(), 1);
    }

    #[test]
    fn long_lines_are_cut_on_a_character_boundary() {
        let console = Console::default();
        let long = "é".repeat(MAX_LINE_BYTES);
        console.game(false, &long);
        let text = &console.read(0).entries[0].text;
        assert!(text.len() < MAX_LINE_BYTES + 64);
        assert!(text.ends_with("bytes cut]"));
    }

    #[test]
    fn log4j_events_fold_into_one_entry() {
        let mut lines = GameLines::default();
        let event = [
            r#"<log4j:Event logger="chm" timestamp="1792253042855" level="WARN" thread="Client thread">"#,
            "  <log4j:Message><![CDATA[Author: Paul Lamb, <www.paulscode.com>]]></log4j:Message>",
            "</log4j:Event>",
        ];
        assert_eq!(lines.feed(event[0]), None);
        assert_eq!(lines.feed(event[1]), None);
        assert_eq!(
            lines.feed(event[2]),
            Some((
                Level::Warn,
                "[Client thread/WARN] chm: Author: Paul Lamb, <www.paulscode.com>".to_owned()
            ))
        );
        // With a stack trace, and on one line.
        let one = concat!(
            r#"<log4j:Event logger="a &amp; b" timestamp="1" level="ERROR" thread="Render thread">"#,
            "<log4j:Message><![CDATA[Crash]]></log4j:Message>",
            "<log4j:Throwable><![CDATA[java.lang.Error: x\n\tat A.b(A.java:1)\n]]></log4j:Throwable>",
            "</log4j:Event>"
        );
        let (level, text) = lines.feed(one).unwrap();
        assert_eq!(level, Level::Error);
        assert_eq!(
            text,
            "[Render thread/ERROR] a & b: Crash\njava.lang.Error: x\n\tat A.b(A.java:1)"
        );
        // Plain lines (old versions) pass through.
        assert_eq!(
            lines.feed("27 achievements"),
            Some((Level::Info, "27 achievements".to_owned()))
        );
        // An unreadable event is shown as it was.
        assert_eq!(lines.feed("<log4j:Event broken>"), None);
        let (_, raw) = lines.feed("</log4j:Event>").unwrap();
        assert!(raw.starts_with("<log4j:Event broken>"));
    }

    #[test]
    fn names_are_snake_case() {
        assert_eq!(name(&Level::Warn), "warn");
        assert_eq!(name(&Source::Game), "game");
    }

    #[test]
    fn fold_text_and_flush_handle_xml_edges() {
        let raw = concat!(
            "</log4j:Event>\n",
            "<log4j:Event logger=\"net.minecraft.client.renderer.texture.TextureAtlas\" timestamp=\"1796337619432\" level=\"INFO\" thread=\"Render thread\">\n",
            "  <log4j:Message><![CDATA[Created: 1024x512x0 a]]]]><![CDATA[>b]]></log4j:Message>\n",
            "</log4j:Event>\n",
            "<log4j:Event logger=\"net.minecraft.Main\" timestamp=\"2\" level=\"ERROR\" thread=\"main\">\n",
            "  <log4j:Message><![CDATA[Abrupt exit]]></log4j:Message>\n",
        );
        let folded = fold_text(raw);
        assert_eq!(
            folded,
            "[Render thread/INFO] net.minecraft.client.renderer.texture.TextureAtlas: Created: 1024x512x0 a]]>b\n\
             [main/ERROR] net.minecraft.Main: Abrupt exit\n"
        );
    }

    #[test]
    fn a_thrown_error_counts_once_with_its_stack() {
        let console = Console::default();
        for line in [
            "[main/INFO]: Loading",
            "[main/ERROR]: Loading errors encountered",
            "java.lang.RuntimeException: broken",
            "\tat net.example.Mod.load(Mod.java:5)",
            "Caused by: java.lang.NullPointerException",
            "\tat net.example.Mod.init(Mod.java:9)",
            "[main/WARN]: Something small",
            "java.lang.IllegalStateException: again",
        ] {
            console.game(false, line);
        }
        console.error("The launcher's own errors are not the game's");
        assert_eq!(console.game_errors(), 2);
    }
}
