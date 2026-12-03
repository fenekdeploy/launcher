//! What made the game stop, in words a player can act on.
//!
//! After a run ends, the game's output, the crash report it wrote and the
//! JVM's fatal-error file are matched against known causes: launcher and Java
//! setup, memory, graphics drivers, mod loader dependency errors, broken mod or
//! config files, crash report categories, and finally the exit code or signal.
//! The rules were collected from the official exit-code help, the crash
//! analysers of other launchers and log services, the loaders' own messages,
//! and crashes reproduced with this launcher (see `crash/fixtures`).
//!
//! Only lines that show the cause are kept as evidence. The JVM's error file
//! repeats the full command line, access token included, so only its header
//! and frame lines are read.

use std::collections::BTreeMap;
use std::sync::LazyLock;

use regex::Regex;
use serde::{Deserialize, Serialize};

pub mod files;
pub mod fix;
pub mod world;

pub use fix::CrashFix;

/// Bumped when the rules change, so reports and statistics say which rules
/// explained a crash.
pub const ANALYZER_VERSION: u32 = 6;
/// Kept in a run's log folder after a crash.
pub const DIAGNOSIS_FILE: &str = "diagnosis.json";
pub const REPORT_COPY: &str = "crash-report.txt";
pub const JVM_ERROR_COPY: &str = "jvm-error.log";
/// Why Android ended a phone's game (stage 10): words and file names only.
pub const PHONE_EXIT_COPY: &str = "phone-exit.json";

/// Known causes, most specific first in [`diagnose`].
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum CrashKind {
    /// A JVM option the user added is not understood by this Java.
    JvmOption,
    /// The JVM could not reserve the configured heap.
    HeapUnavailable,
    /// The game or a mod needs a newer Java.
    JavaTooOld,
    /// The game or loader needs an older Java.
    JavaTooNew,
    /// A mod needs another mod that is not installed.
    MissingDependency,
    /// A mod needs another version of a mod that is installed.
    WrongDependencyVersion,
    /// A mod is made for another Minecraft version.
    WrongMinecraftVersion,
    /// A mod needs a newer mod loader.
    LoaderTooOld,
    /// Two installed mods cannot run together.
    IncompatibleMods,
    /// The same mod is installed twice.
    DuplicateMods,
    /// A mod is made for another loader (Fabric mod on Forge, ...).
    ModForOtherLoader,
    /// A mod or game file is damaged (incomplete download, broken archive).
    CorruptModFile,
    /// A mod's config file is damaged.
    CorruptConfig,
    /// A mod could not change the game's code (Mixin).
    MixinFailed,
    /// A mod failed while the loader started it.
    ModFailedToLoad,
    /// OptiFine does not work with this loader or these mods.
    OptifineConflict,
    /// The game's memory (heap) ran out.
    OutOfMemory,
    /// A modpack's own check wants more memory than the installation gives.
    PackNeedsMemory,
    /// The computer itself ran out of memory.
    SystemMemory,
    /// Killed by the system or another program (often for lack of memory).
    Killed,
    /// The graphics card or driver cannot give the game OpenGL.
    OpenglUnsupported,
    /// The graphics driver crashed.
    GraphicsDriver,
    /// Software that draws over games (overlay, recorder) crashed the game.
    Overlay,
    /// The game crashed in native code (outside Java).
    NativeCrash,
    /// A native library of the game is missing.
    MissingNativeLibrary,
    /// Game files or Java are incomplete; a repair restores them.
    BrokenInstallation,
    /// The disk is full.
    DiskFull,
    /// A file is locked or not allowed to be read or written.
    FileAccess,
    /// A world could not be read.
    WorldLoadFailed,
    /// The mod sandbox kept the game from a file outside its installation.
    SandboxDenied,
    /// An entity in the world crashes the game every tick.
    TickingEntity,
    /// A block entity in the world crashes the game every tick.
    TickingBlockEntity,
    /// The game froze and the watchdog stopped it.
    ServerHang,
    /// The player held F3 + C.
    DebugCrash,
    /// The game wrote a crash report; its category is named.
    GameCrash,
    /// Stopped by another program (not by the launcher's Stop).
    Terminated,
    /// The game asked a question in a console nobody can answer; the launcher
    /// ended it.
    ConsoleQuestion,
    /// Only the exit code is known.
    Unknown,
    /// Android closed the game to free memory (stage 10).
    PhoneMemory,
    /// The game crashed in the phone's graphics driver or our OpenGL layer.
    PhoneGraphics,
    /// The game crashed below Java on a phone, elsewhere.
    PhoneCrash,
}

/// What the player can do from the launcher.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum CrashAction {
    /// Put in or update the mod `dependencyId` from the catalog,
    /// when it has one.
    UpdateMod,
    OpenMods,
    OpenConfig,
    OpenCrashReports,
    OpenGameFolder,
    /// Settings → Installations: memory.
    MemorySettings,
    /// Settings → Installations: Java and JVM options.
    JavaSettings,
    /// Settings → Installations: mod loader version.
    LoaderSettings,
    Repair,
    Backups,
    /// Turn off the jar `fix.disable` in `mods/`.
    DisableMod,
    /// Give the game `fix.memoryMib`.
    RaiseMemory,
    /// The launcher's Java `fix.javaMajor`, put in by a repair.
    InstallJava,
    /// Start the game again on the other graphics backend `fix.graphics`.
    SwitchGraphics,
    /// "Start in compatibility mode": Mesa draws the game.
    CompatMode,
    /// "Start without the sandbox": only by the player's press.
    WithoutSandbox,
    /// Move the launcher's data out of a cloud, network or read-only folder.
    MoveData,
}

/// A finding besides the main cause.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct CrashNote {
    pub kind: CrashKind,
    pub details: BTreeMap<String, String>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct CrashDiagnosis {
    pub kind: CrashKind,
    /// Values for the explanation: mods, versions, files, Java versions.
    pub details: BTreeMap<String, String>,
    /// The lines that show the cause, as the game printed them.
    pub evidence: Vec<String>,
    /// Mods the crash report or stack trace points at.
    pub suspects: Vec<String>,
    /// The crash report or JVM error file of this run, by file name.
    pub report: Option<String>,
    pub actions: Vec<CrashAction>,
    pub notes: Vec<CrashNote>,
    /// Groups reports and statistics of this failure.
    #[serde(default)]
    pub signature: String,
    /// What the one-click fixes among `actions` change.
    #[serde(default, skip_serializing_if = "CrashFix::is_empty")]
    pub fix: CrashFix,
    /// Our own code is in the failure: the skins mod, its agents or the
    /// frames counter (`to.fenek.*`). Such groups are fixed first.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub ours: bool,
    /// What changed in the installation since its last good game: none
    /// without a record of both launches.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub changes: Option<super::fingerprint::RunChanges>,
    /// A crash in the world: the world and the mod it points at.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub in_world: Option<world::InWorld>,
}

impl CrashDiagnosis {
    /// The console's line for this diagnosis: the cause, the mods it points at,
    /// the report and the first line that shows it. Details stay out: they may hold
    /// paths.
    pub fn console_line(&self) -> String {
        let mut text = format!("Crash: {}", crate::console::name(&self.kind));
        if !self.suspects.is_empty() {
            text.push_str(&format!("; mods: {}", self.suspects.join(", ")));
        }
        if let Some(report) = &self.report {
            text.push_str(&format!("; report {report}"));
        }
        if let Some(line) = self
            .evidence
            .iter()
            .map(|l| l.trim())
            .find(|l| !l.is_empty())
        {
            let mut end = line.len().min(300);
            while !line.is_char_boundary(end) {
                end -= 1;
            }
            text.push_str(&format!("; shown by: {}", &line[..end]));
        }
        text
    }

    /// Groups reports and statistics of the same failure: the cause and
    /// the details that tell one failure from another, never paths or numbers
    /// that change from run to run.
    pub fn compute_signature(&self) -> String {
        const KEYS: &[&str] = &[
            "modId",
            "mod",
            "dependencyId",
            "module",
            "vendor",
            "program",
            "option",
            "library",
            "entity",
            "block",
            "area",
            "loader",
            "description",
        ];
        let mut parts: Vec<String> = KEYS
            .iter()
            .filter_map(|k| self.details.get(*k).map(|v| format!("{k}={v}")))
            .collect();
        if parts.is_empty()
            && let Some(first) = self.evidence.first()
        {
            // Nothing named: the first line that shows it, without numbers and
            // cut where a path starts: paths hold the player's and worlds' names,
            // and a name may hold spaces.
            let words: Vec<&str> = first.split(' ').collect();
            let cut = words
                .iter()
                .position(|w| w.contains(['/', '\\']))
                .unwrap_or(words.len());
            let mut kept = words[..cut].join(" ");
            if cut < words.len() {
                kept.push_str(" <path>");
            }
            let plain: String = kept
                .chars()
                .map(|c| if c.is_ascii_digit() { '#' } else { c })
                .take(120)
                .collect();
            parts.push(plain);
        }
        let mut signature = format!(
            "{}:{}{}",
            crate::console::name(&self.kind),
            if self.ours { "ours," } else { "" },
            parts.join(",")
        );
        signature.truncate(
            (0..=signature.len().min(290))
                .rev()
                .find(|i| signature.is_char_boundary(*i))
                .unwrap_or(0),
        );
        signature
    }
}

/// How the process ended.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct ExitInfo {
    pub code: Option<i32>,
    /// The Unix signal that ended it, if any.
    pub signal: Option<i32>,
}

impl ExitInfo {
    fn clean(self) -> bool {
        self.code == Some(0) && self.signal.is_none()
    }
}

/// What the window listener of clients before 1.6 prints before it ends the
/// game with code 1 when the player closes the window.
const CLOSED_BY_WINDOW: &str = "Someone is closing me!";

/// What the launcher's tweaker for the oldest games, Classic to Alpha 1.0, prints
/// when the player closes the window (`java/legacy-tweaker`): launchwrapper then
/// ends the game with code 1 without a word.
pub const CLOSED_BY_PLAYER: &str = "Launcher: the game window was closed";

/// Whether a game before 1.6 ended because the player closed its window: it
/// exits with code 1 then, which is no failure.
pub fn closed_by_its_window(exit: ExitInfo, output: &[String]) -> bool {
    exit.code == Some(1)
        && exit.signal.is_none()
        && output
            .iter()
            .rev()
            .filter(|line| !line.trim().is_empty())
            .take(10)
            .any(|line| matches!(line.trim(), CLOSED_BY_WINDOW | CLOSED_BY_PLAYER))
}

/// A file the game wrote during the run.
pub struct RunFile<'a> {
    pub name: &'a str,
    pub text: &'a str,
}

pub struct CrashInput<'a> {
    pub exit: ExitInfo,
    /// The game's output, redacted.
    pub output: &'a [String],
    pub crash_report: Option<RunFile<'a>>,
    pub jvm_error: Option<RunFile<'a>>,
    pub max_heap_mib: u32,
    /// What the installation should get, to suggest after running out.
    pub recommended_heap_mib: Option<u32>,
    /// The launcher ended the game because it kept asking on the console.
    pub console_question: bool,
    /// The installation's own JVM options: they come after the launcher's
    /// memory options and win over them.
    pub jvm_options: &'a [String],
    /// The game's own folder when it played in the mod sandbox: a file refused
    /// outside it is the sandbox's doing.
    pub sandbox: Option<&'a std::path::Path>,
}

/// After this many unanswered console questions the launcher ends the game.
pub const CONSOLE_QUESTION_LIMIT: u32 = 3;

/// A question asked on the console when no dialog can be shown: NeoForge's
/// `y/n:` and tinyfd's `[O]kay/[C]ancel:` or `[Y]es/[N]o:`. The game's input
/// is empty, so the question repeats without end and the game never goes on.
pub fn is_console_question(line: &str) -> bool {
    static QUESTION: LazyLock<Regex> =
        LazyLock::new(|| re(r"(?i)(?:^|\s)(?:y/n|\[o\]kay/\[c\]ancel|\[y\]es/\[n\]o)\s*[:?]?\s*$"));
    QUESTION.is_match(line)
}

const MAX_EVIDENCE: usize = 5;
const MAX_EVIDENCE_CHARS: usize = 300;
const MAX_SUSPECTS: usize = 5;

fn re(pattern: &str) -> Regex {
    Regex::new(pattern).expect("crash pattern")
}

/// Lines of the game output without log4j's XML wrapping.
fn plain(output: &[String]) -> Vec<String> {
    static TAG: LazyLock<Regex> = LazyLock::new(|| re(r"</?log4j:[A-Za-z]+[^>]*>"));
    output
        .iter()
        .map(|line| {
            let text = TAG.replace_all(line, "");
            let text = text.replace("<![CDATA[", "").replace("]]>", "");
            text.trim_end().to_owned()
        })
        .filter(|line| !line.trim().is_empty())
        .collect()
}

/// The JVM error file's header and frame lines; never its command line.
fn jvm_error_lines(text: &str) -> Vec<String> {
    let mut lines = Vec::new();
    let mut in_frames = false;
    for line in text.lines() {
        let trimmed = line.trim();
        if trimmed.starts_with("# If you would like to submit") {
            break;
        }
        if trimmed.starts_with('#') && !trimmed.contains("java_command") {
            lines.push(trimmed.to_owned());
        }
    }
    for line in text.lines() {
        if line.starts_with("Native frames:") {
            in_frames = true;
            continue;
        }
        if in_frames {
            if line.trim().is_empty() || lines.len() > 60 {
                break;
            }
            lines.push(line.trim_end().to_owned());
        }
    }
    lines
}

struct Context {
    /// Output, crash report and JVM error lines together.
    lines: Vec<String>,
    report: Vec<String>,
    report_name: Option<String>,
    jvm_error: bool,
    jvm_error_name: Option<String>,
    exit: ExitInfo,
    max_heap_mib: u32,
    recommended_heap_mib: Option<u32>,
    sandbox: Option<std::path::PathBuf>,
}

impl Context {
    /// The first line matching `pattern`, with its captures.
    fn find(&self, pattern: &Regex) -> Option<(String, regex::Captures<'_>)> {
        self.lines
            .iter()
            .find_map(|line| pattern.captures(line).map(|c| (line.clone(), c)))
    }

    fn all<'a>(
        &'a self,
        pattern: &'a Regex,
    ) -> impl Iterator<Item = (&'a str, regex::Captures<'a>)> {
        self.lines
            .iter()
            .filter_map(move |line| pattern.captures(line).map(|c| (line.as_str(), c)))
    }

    fn report_file(&self) -> Option<String> {
        self.report_name
            .clone()
            .or_else(|| self.jvm_error_name.clone())
    }
}

fn evidence(line: &str) -> String {
    let line = line.trim();
    if line.chars().count() > MAX_EVIDENCE_CHARS {
        let cut: String = line.chars().take(MAX_EVIDENCE_CHARS).collect();
        format!("{cut}…")
    } else {
        line.to_owned()
    }
}

fn diagnosis(kind: CrashKind, details: &[(&str, String)], lines: Vec<String>) -> CrashDiagnosis {
    CrashDiagnosis {
        kind,
        details: details
            .iter()
            .filter(|(_, v)| !v.is_empty())
            .map(|(k, v)| ((*k).to_owned(), v.clone()))
            .collect(),
        evidence: lines
            .iter()
            .take(MAX_EVIDENCE)
            .map(|l| evidence(l))
            .collect(),
        suspects: Vec::new(),
        report: None,
        actions: Vec::new(),
        notes: Vec::new(),
        signature: String::new(),
        fix: CrashFix::default(),
        ours: false,
        changes: None,
        in_world: None,
    }
}

fn file_name(path: &str) -> String {
    path.rsplit(['/', '\\']).next().unwrap_or(path).to_owned()
}

/// Java's class file version to the Java release (52 → 8, 65 → 21).
fn java_of_class(version: &str) -> String {
    version
        .parse::<u32>()
        .ok()
        .filter(|v| *v >= 45)
        .map_or_else(String::new, |v| (v - 44).to_string())
}

// ---------------------------------------------------------------- rules ----

fn jvm_setup(cx: &Context) -> Option<CrashDiagnosis> {
    static OPTION: LazyLock<Regex> = LazyLock::new(|| {
        re(
            r"(?:Unrecognized VM option|Improperly specified VM option|Unrecognized option:|Invalid -XX option) ?'?([^'\s]+)'?",
        )
    });
    static EXPERIMENTAL: LazyLock<Regex> = LazyLock::new(|| {
        re(r"VM option '([^'\s]+)' is (?:experimental|diagnostic) and must be enabled via")
    });
    static HEAP: LazyLock<Regex> = LazyLock::new(|| {
        re(
            r"Could not reserve enough space for (\d+)KB object heap|Invalid (?:maximum|initial) heap size|Initial heap size set to a larger value than the maximum heap size|The specified size exceeds the maximum representable size",
        )
    });
    static MAIN: LazyLock<Regex> =
        LazyLock::new(|| re(r"Error: Could not find or load main class (\S+)"));
    if let Some((line, c)) = cx.find(&OPTION).or_else(|| cx.find(&EXPERIMENTAL)) {
        return Some(diagnosis(
            CrashKind::JvmOption,
            &[("option", c[1].to_owned())],
            vec![line],
        ));
    }
    if let Some((line, _)) = cx.find(&HEAP) {
        return Some(diagnosis(
            CrashKind::HeapUnavailable,
            &[("memory", cx.max_heap_mib.to_string())],
            vec![line],
        ));
    }
    if let Some((line, c)) = cx.find(&MAIN) {
        return Some(diagnosis(
            CrashKind::BrokenInstallation,
            &[("file", c[1].to_owned())],
            vec![line],
        ));
    }
    None
}

fn java_version(cx: &Context) -> Option<CrashDiagnosis> {
    static OLD: LazyLock<Regex> = LazyLock::new(|| {
        re(
            r"class file version (\d+)(?:\.\d+)?\), this version of the Java Runtime only recognizes class file versions up to (\d+)",
        )
    });
    static NEW: LazyLock<Regex> =
        LazyLock::new(|| re(r"Unsupported class file major version (\d+)"));
    static NEW_LOADER: LazyLock<Regex> = LazyLock::new(|| {
        re(
            r"cannot be cast to (?:class )?java\.net\.URLClassLoader|jdk/nashorn|NoSuchFieldException: ucp|module java\.base does not .?opens java\.(?:lang|util)",
        )
    });
    if let Some((line, c)) = cx.find(&OLD) {
        return Some(diagnosis(
            CrashKind::JavaTooOld,
            &[
                ("required", java_of_class(&c[1])),
                ("found", java_of_class(&c[2])),
            ],
            vec![line],
        ));
    }
    if let Some((line, c)) = cx.find(&NEW) {
        return Some(diagnosis(
            CrashKind::JavaTooNew,
            &[("found", java_of_class(&c[1]))],
            vec![line],
        ));
    }
    if let Some((line, _)) = cx.find(&NEW_LOADER) {
        return Some(diagnosis(CrashKind::JavaTooNew, &[], vec![line]));
    }
    None
}

fn corrupt_files(cx: &Context) -> Option<CrashDiagnosis> {
    static ZIP: LazyLock<Regex> = LazyLock::new(|| {
        re(
            r"(?:ZipException: |^\s*)(zip END header not found|invalid LOC header|invalid CEN header|zip file is empty|invalid END header|invalid stored block lengths|invalid code lengths set|unexpected end of ZLIB input stream)|SHA1 digest error for (\S+)|Invalid signature file digest|Error reading mod|error in opening zip file|Broken zip file: |Failed to read as a zip: |Failed to read \S+ as a zip file|Found a zero byte file|File \S+ is not a jar file|(?i:unexpected end of ZLIB input stream)",
        )
    });
    static JAR: LazyLock<Regex> = LazyLock::new(|| re(r"([^\s\[\]'\x22]+\.jar)"));
    let (line, _) = cx.find(&ZIP)?;
    let path = cx
        .lines
        .iter()
        .filter(|l| ZIP.is_match(l) || l.contains("Error analyzing") || l.contains("zero byte"))
        .find_map(|l| JAR.captures(l).map(|c| c[1].to_owned()));
    // NeoForge names no file when a jar breaks its scan of the mods folder.
    let in_mods = path.as_deref().is_some_and(|p| {
        p.contains("/mods/")
            || p.contains("\\mods\\")
            || p.starts_with("mods")
            || p.starts_with("<mods>")
    }) || (path.is_none()
        && cx
            .lines
            .iter()
            .any(|l| l.contains("error occurred trying to setup the game directory")));
    let mut d = diagnosis(
        CrashKind::CorruptModFile,
        &[
            ("file", path.as_deref().map(file_name).unwrap_or_default()),
            ("place", if in_mods { "mods" } else { "game" }.to_owned()),
        ],
        vec![line],
    );
    d.actions = if in_mods {
        vec![CrashAction::OpenMods]
    } else {
        vec![CrashAction::Repair]
    };
    Some(d)
}

/// A dependency that is a mod loader, Minecraft or Java gets its own kind.
/// Quilt names them ("Minecraft", "Quilt Loader"), the others use IDs.
fn dependency_kind(dependency: &str, missing: bool) -> CrashKind {
    let dependency = dependency.to_lowercase();
    match dependency.as_str() {
        "minecraft" => CrashKind::WrongMinecraftVersion,
        "java" => CrashKind::JavaTooOld,
        _ if dependency.starts_with("openjdk") || dependency.starts_with("java hotspot") => {
            CrashKind::JavaTooOld
        }
        "fabricloader" | "fabric-loader" | "fabric loader" | "quilt_loader" | "quilt loader"
        | "forge" | "minecraft forge" | "neoforge" | "fml" | "javafml" | "lowcodefml" => {
            CrashKind::LoaderTooOld
        }
        _ if missing => CrashKind::MissingDependency,
        _ => CrashKind::WrongDependencyVersion,
    }
}

/// "version 1.2 or later" → "1.2 or later"; "any version" says nothing.
fn version_phrase(phrase: &str) -> String {
    let phrase = phrase.trim();
    if phrase == "any version" {
        return String::new();
    }
    phrase.strip_prefix("version ").unwrap_or(phrase).to_owned()
}

/// The other mod of a Fabric requirement: its name and ID.
fn fabric_dependency(c: &regex::Captures<'_>) -> (String, String) {
    let id = c.get(6).or(c.get(7)).map_or("", |m| m.as_str());
    let name = c.get(5).map_or(id, |m| m.as_str());
    (name.to_owned(), id.to_owned())
}

fn loader_dependencies(cx: &Context) -> Option<CrashDiagnosis> {
    // Fabric's `resolution.depends.*` messages. The other mod is "'Fabric API'
    // (fabric-api)" when some version of it is present, and only its ID
    // ("fabric-api") when it is missing; the version is a phrase such as
    // "version 1.2 or later", "any version before 2" or "any 1.x version".
    static FABRIC: LazyLock<Regex> = LazyLock::new(|| {
        re(
            r"Mod '([^']+)' \(([^)]+)\) (\S+) requires (.+?) of (?:(?:mod )?'([^']+)' \(([^)]+)\)|([^\s,']+)), (?:which is missing|but only the wrong versions? (?:is|are) present: (.+?)|(which is disabled for this environment|which can't be loaded due to other constraints)[^!]*)!",
        )
    });
    static FABRIC_BREAKS: LazyLock<Regex> = LazyLock::new(|| {
        re(
            r"Mod '([^']+)' \(([^)]+)\) (\S+) is incompatible with (.+?) of (?:(?:mod )?'([^']+)' \(([^)]+)\)|([^\s,']+))",
        )
    });
    // Quilt's `error.dep.*` and `error.break.*` titles: "<mod> requires
    // <version phrase> of <mod>, which is missing!" without IDs.
    static QUILT: LazyLock<Regex> = LazyLock::new(|| {
        re(
            r"^\s*(?:- )?(.+?) (?:transitively )?requires (.+?) of (.+?), (?:which is missing!|but only (?:a )?different versions? (?:is|are) present(?:: (.+))?)",
        )
    });
    static QUILT_BREAKS: LazyLock<Regex> = LazyLock::new(|| {
        re(
            r"^\s*(?:- )?(.+?) breaks(?: with)? (?:.+?) of (.+?), but (?:an incompatible version is|only incompatible versions are) present",
        )
    });
    static FORGE: LazyLock<Regex> = LazyLock::new(|| {
        re(
            r"Mod ID: '([^']+)', Requested by: '([^']+)', Expected range: '([^']*)', Actual version: '([^']*)'",
        )
    });
    // Forge's and NeoForge's screen texts (`missingdependency`,
    // `missingdependency.optional`, `incompatiblemod`) as logged, colour codes
    // removed; the next line says "Currently, <mod> is <version or not
    // installed>".
    static FORGE_MESSAGE: LazyLock<Regex> = LazyLock::new(|| {
        re(r"\bMod (\S+) (requires|only supports|is incompatible with) (\S+)(?: (.+?))?\s*$")
    });
    static CURRENTLY: LazyLock<Regex> = LazyLock::new(|| re(r"Currently, (\S+) is (.+?)\s*$"));
    // Forge for 1.12.2 and older: "MissingModsException: Mod tconstruct
    // (Tinkers' Construct) requires [mantle@[1.12-1.3.3.49,)]", then
    // "unknown : need [1.12-1.3.3.49,): have missing" (or the version found).
    static LEGACY: LazyLock<Regex> = LazyLock::new(|| {
        re(
            r"MissingModsException: Mod (\S+) \(([^)]+)\) requires \[([^@,\]\s]+)(?:@([\[(][^\])]*[\])]))?",
        )
    });
    static LEGACY_HAVE: LazyLock<Regex> = LazyLock::new(|| re(r": need \S+: have (.+?)\s*$"));
    static LEGACY_DUPLICATE: LazyLock<Regex> =
        LazyLock::new(|| re(r"Found a duplicate mod (\S+) at \[(.+?)\]?\s*$"));
    static LANGUAGE: LazyLock<Regex> = LazyLock::new(|| {
        re(r"(?:Mod file (\S+) )?needs language provider (\w+):(\S+) or above to load")
    });
    static DUPLICATE: LazyLock<Regex> = LazyLock::new(|| {
        re(
            r"Mod ID: '([^']+)' from mod files: (.+)|Mod (\S+) is present in multiple files: (.+)|Duplicate mod: (\S+)|Duplicate mandatory mod ids \[([^,\]]+)|(?i)(?:found|detected) duplicate mods?|duplicate mods? (?:found|detected)|is duplicated",
        )
    });

    // Fabric and Quilt list every unmet requirement; the first explains it.
    let fabric: Vec<_> = cx.all(&FABRIC).collect();
    if let Some((_, c)) = fabric.first() {
        let (name, did) = fabric_dependency(c);
        let missing = c.get(8).is_none() && c.get(9).is_none();
        let mut d = diagnosis(
            dependency_kind(&did, missing),
            &[
                ("mod", c[1].to_owned()),
                ("modId", c[2].to_owned()),
                ("dependency", name),
                ("dependencyId", did),
                ("required", version_phrase(&c[4])),
                (
                    "found",
                    c.get(8).map_or_else(String::new, |m| m.as_str().to_owned()),
                ),
                ("count", fabric.len().to_string()),
            ],
            fabric.iter().map(|(l, _)| (*l).to_owned()).collect(),
        );
        d.actions = vec![CrashAction::OpenMods];
        if d.kind == CrashKind::LoaderTooOld {
            d.actions.push(CrashAction::LoaderSettings);
        }
        if d.kind == CrashKind::JavaTooOld {
            d.actions = vec![CrashAction::JavaSettings];
        }
        return Some(d);
    }
    if let Some((line, c)) = cx.find(&FABRIC_BREAKS) {
        let (name, did) = fabric_dependency(&c);
        let mut d = diagnosis(
            CrashKind::IncompatibleMods,
            &[
                ("mod", c[1].to_owned()),
                ("modId", c[2].to_owned()),
                ("dependency", name),
                ("dependencyId", did),
            ],
            vec![line],
        );
        d.actions = vec![CrashAction::OpenMods];
        return Some(d);
    }
    let quilt: Vec<_> = cx.all(&QUILT).collect();
    if let Some((_, c)) = quilt.first() {
        let dependency = c[3].to_owned();
        let missing = c[0].contains("which is missing");
        let mut d = diagnosis(
            dependency_kind(&dependency, missing),
            &[
                ("mod", c[1].to_owned()),
                ("dependency", dependency.clone()),
                ("dependencyId", dependency),
                ("required", version_phrase(&c[2])),
                (
                    "found",
                    c.get(4).map_or_else(String::new, |m| m.as_str().to_owned()),
                ),
                ("count", quilt.len().to_string()),
            ],
            quilt.iter().map(|(l, _)| (*l).to_owned()).collect(),
        );
        d.actions = vec![CrashAction::OpenMods];
        if d.kind == CrashKind::LoaderTooOld {
            d.actions.push(CrashAction::LoaderSettings);
        }
        if d.kind == CrashKind::JavaTooOld {
            d.actions = vec![CrashAction::JavaSettings];
        }
        return Some(d);
    }
    if let Some((line, c)) = cx.find(&QUILT_BREAKS) {
        let mut d = diagnosis(
            CrashKind::IncompatibleMods,
            &[("mod", c[1].to_owned()), ("dependency", c[2].to_owned())],
            vec![line],
        );
        d.actions = vec![CrashAction::OpenMods];
        return Some(d);
    }
    let forge: Vec<_> = cx.all(&FORGE).collect();
    if let Some((_, c)) = forge.first() {
        let did = c[1].to_owned();
        let missing = &c[4] == "[MISSING]";
        let mut d = diagnosis(
            dependency_kind(&did, missing),
            &[
                ("mod", c[2].to_owned()),
                ("modId", c[2].to_owned()),
                ("dependency", did.clone()),
                ("dependencyId", did),
                ("required", c[3].to_owned()),
                (
                    "found",
                    if missing {
                        String::new()
                    } else {
                        c[4].to_owned()
                    },
                ),
                ("count", forge.len().to_string()),
            ],
            forge.iter().map(|(l, _)| (*l).to_owned()).collect(),
        );
        d.actions = vec![CrashAction::OpenMods];
        if d.kind == CrashKind::LoaderTooOld {
            d.actions.push(CrashAction::LoaderSettings);
        }
        return Some(d);
    }
    if let Some((line, c)) = cx.find(&FORGE_MESSAGE) {
        let did = c[3].to_owned();
        let found = cx
            .all(&CURRENTLY)
            .find(|(_, f)| f[1] == did)
            .map(|(_, f)| f[2].trim().to_owned())
            .filter(|v| !matches!(v.as_str(), "not installed" | "none"));
        let kind = if &c[2] == "is incompatible with" {
            CrashKind::IncompatibleMods
        } else {
            dependency_kind(&did, found.is_none() && &c[2] == "requires")
        };
        let mut d = diagnosis(
            kind,
            &[
                ("mod", c[1].to_owned()),
                ("modId", c[1].to_owned()),
                ("dependency", did.clone()),
                ("dependencyId", did),
                (
                    "required",
                    c.get(4)
                        .map(|m| m.as_str())
                        .filter(|r| *r != "any")
                        .unwrap_or_default()
                        .to_owned(),
                ),
                ("found", found.unwrap_or_default()),
            ],
            vec![line],
        );
        d.actions = vec![CrashAction::OpenMods];
        if d.kind == CrashKind::LoaderTooOld {
            d.actions.push(CrashAction::LoaderSettings);
        }
        return Some(d);
    }
    if let Some((line, c)) = cx.find(&LEGACY) {
        let did = c[3].to_owned();
        let found = cx
            .find(&LEGACY_HAVE)
            .map(|(_, h)| h[1].to_owned())
            .filter(|h| h != "missing");
        let mut d = diagnosis(
            dependency_kind(&did, found.is_none()),
            &[
                ("mod", c[2].to_owned()),
                ("modId", c[1].to_owned()),
                ("dependency", did.clone()),
                ("dependencyId", did),
                (
                    "required",
                    c.get(4).map_or_else(String::new, |m| m.as_str().to_owned()),
                ),
                ("found", found.unwrap_or_default()),
            ],
            vec![line],
        );
        d.actions = vec![CrashAction::OpenMods];
        if d.kind == CrashKind::LoaderTooOld {
            d.actions.push(CrashAction::LoaderSettings);
        }
        return Some(d);
    }
    if let Some((line, c)) = cx.find(&LEGACY_DUPLICATE) {
        let files = c[2]
            .split(", ")
            .map(file_name)
            .collect::<Vec<_>>()
            .join(", ");
        let mut d = diagnosis(
            CrashKind::DuplicateMods,
            &[("modId", c[1].to_owned()), ("files", files)],
            vec![line],
        );
        d.actions = vec![CrashAction::OpenMods];
        return Some(d);
    }
    if let Some((line, c)) = cx.find(&LANGUAGE) {
        let mut d = diagnosis(
            CrashKind::LoaderTooOld,
            &[
                (
                    "file",
                    c.get(1).map_or_else(String::new, |m| file_name(m.as_str())),
                ),
                ("required", format!("{}:{}", &c[2], &c[3])),
            ],
            vec![line],
        );
        d.actions = vec![CrashAction::LoaderSettings, CrashAction::OpenMods];
        return Some(d);
    }
    let duplicate = cx
        .all(&DUPLICATE)
        .find(|(_, c)| c.get(1).or(c.get(3)).or(c.get(5)).or(c.get(6)).is_some())
        .or_else(|| cx.all(&DUPLICATE).next())
        .map(|(l, c)| (l.to_owned(), c));
    if let Some((line, c)) = duplicate {
        let mut d = diagnosis(
            CrashKind::DuplicateMods,
            &[
                (
                    "modId",
                    c.get(1)
                        .or(c.get(3))
                        .or(c.get(5))
                        .or(c.get(6))
                        .map_or_else(String::new, |m| m.as_str().to_owned()),
                ),
                (
                    "files",
                    c.get(2)
                        .or(c.get(4))
                        .map(|m| m.as_str().to_owned())
                        .unwrap_or_else(|| listed_files(cx, &line)),
                ),
            ],
            vec![line],
        );
        d.actions = vec![CrashAction::OpenMods];
        return Some(d);
    }
    None
}

/// Quilt lists the files below its line, as "- <mods>/a.jar".
fn listed_files(cx: &Context, after: &str) -> String {
    let Some(start) = cx.lines.iter().position(|l| l == after) else {
        return String::new();
    };
    cx.lines[start + 1..]
        .iter()
        .map(|l| l.trim())
        .take_while(|l| l.starts_with("- ") && l.ends_with(".jar"))
        .map(file_name)
        .collect::<Vec<_>>()
        .join(", ")
}

fn other_loader(cx: &Context) -> Option<CrashNote> {
    static FABRIC_ON_FORGE: LazyLock<Regex> = LazyLock::new(|| {
        re(
            r"File (\S+) is (?:a|an) (Fabric|Quilt|Forge|NeoForge|LiteLoader) mod and cannot be loaded|File (\S+) is for (?:Minecraft Forge or an older version of NeoForge|an old(?:er)? version of (?:Minecraft )?Forge)",
        )
    });
    // Quilt: "Found 2 Forge mods." and "Found 1 Neoforge mods."
    static QUILT_SKIPPED: LazyLock<Regex> =
        LazyLock::new(|| re(r"Found \d+ (Forge|Neoforge) mods\."));
    static NO_TOML: LazyLock<Regex> = LazyLock::new(|| {
        re(r"Mod file (\S*[/\\]mods[/\\]\S+) is missing (?:neoforge\.)?mods\.toml file")
    });
    if let Some((_, c)) = cx.find(&FABRIC_ON_FORGE) {
        let file = c.get(1).or(c.get(3)).map_or("", |m| m.as_str());
        let loader = c.get(2).map_or("Forge", |m| m.as_str());
        return Some(CrashNote {
            kind: CrashKind::ModForOtherLoader,
            details: [
                ("file".to_owned(), file_name(file)),
                ("loader".to_owned(), loader.to_owned()),
            ]
            .into(),
        });
    }
    if let Some((_, c)) = cx.find(&QUILT_SKIPPED) {
        let loader = if &c[1] == "Forge" {
            "Forge"
        } else {
            "NeoForge"
        };
        return Some(CrashNote {
            kind: CrashKind::ModForOtherLoader,
            details: [("loader".to_owned(), loader.to_owned())].into(),
        });
    }
    cx.find(&NO_TOML).map(|(_, c)| CrashNote {
        kind: CrashKind::ModForOtherLoader,
        details: [("file".to_owned(), file_name(&c[1]))].into(),
    })
}

fn config(cx: &Context) -> Option<CrashDiagnosis> {
    static FILE: LazyLock<Regex> = LazyLock::new(|| {
        re(
            r"Failed loading config file (\S+) of type (\w+) for modid (\S+)|Error loading config file (\S+)|Failed to load config(?: file)? (\S+\.(?:toml|json5?|cfg|properties))",
        )
    });
    static PARSE: LazyLock<Regex> = LazyLock::new(|| {
        re(
            r"nightconfig\.core\.io\.ParsingException|ParsingException: Not enough data available|MalformedJsonException|JsonSyntaxException: .*(?:config|\.json)",
        )
    });
    let file = cx.find(&FILE);
    let parse = cx.find(&PARSE);
    if file.is_none() && parse.is_none() {
        return None;
    }
    let (name, mod_id) = file
        .as_ref()
        .map_or((String::new(), String::new()), |(_, c)| {
            let name = c
                .get(1)
                .or(c.get(4))
                .or(c.get(5))
                .map_or("", |m| m.as_str());
            (
                file_name(name),
                c.get(3).map_or_else(String::new, |m| m.as_str().to_owned()),
            )
        });
    let lines = [file.map(|(l, _)| l), parse.map(|(l, _)| l)]
        .into_iter()
        .flatten()
        .collect();
    let mut d = diagnosis(
        CrashKind::CorruptConfig,
        &[("file", name), ("modId", mod_id)],
        lines,
    );
    d.actions = vec![CrashAction::OpenConfig];
    Some(d)
}

fn mods_at_runtime(cx: &Context) -> Option<CrashDiagnosis> {
    static MIXIN: LazyLock<Regex> = LazyLock::new(|| {
        re(
            r"Mixin apply (?:for mod (\S+) )?failed|MixinApplyError|MixinTransformerError|InvalidInjectionException|InvalidMixinException|MixinPrepareError|Critical injection failure",
        )
    });
    // A line that names the mod outright.
    static MIXIN_MOD: LazyLock<Regex> =
        LazyLock::new(|| re(r"Mixin apply for mod (\S+) failed|from mod (\S+?)\]"));
    // Else the mixin config's name, but only on a line of the failure: the log
    // lists every mod's config at startup ("Mixin config x.mixins.json from jar").
    static MIXIN_CONFIG: LazyLock<Regex> =
        LazyLock::new(|| re(r"([A-Za-z0-9_-]+)\.mixins?\.json|mixins\.([A-Za-z0-9_-]+)\.json"));
    static ENTRYPOINT: LazyLock<Regex> = LazyLock::new(|| {
        re(
            r"Could not execute entrypoint stage '(\w+)' due to errors, provided by '([^']+)'|Failed to create mod instance\. ModID: ([^\s,]+)|(?:^|\s)(\S+) \((\S+)\) has failed to load correctly|Mod (\S+) has failed to load correctly|Caught exception from (.+?) \((\S+)\)",
        )
    });
    static OPTIFINE: LazyLock<Regex> = LazyLock::new(|| {
        re(
            r"(?i)optifine.*(reflector|NoSuchMethodError|NoSuchFieldError|invalid services|incompatible|not compatible)|(reflector|invalid services).*optifine",
        )
    });
    if let Some((line, _)) = cx.find(&OPTIFINE) {
        let mut d = diagnosis(CrashKind::OptifineConflict, &[], vec![line]);
        d.actions = vec![CrashAction::OpenMods];
        return Some(d);
    }
    if let Some((line, _)) = cx.find(&MIXIN) {
        let first = |c: regex::Captures<'_>| {
            [1, 2]
                .iter()
                .find_map(|i| c.get(*i))
                .map(|m| m.as_str().to_owned())
        };
        let source = MIXIN_MOD
            .captures(&line)
            .and_then(first)
            .or_else(|| cx.all(&MIXIN_MOD).find_map(|(_, c)| first(c)))
            .or_else(|| {
                cx.all(&MIXIN)
                    .find_map(|(failure, _)| MIXIN_CONFIG.captures(failure).and_then(first))
            });
        let mut d = diagnosis(
            CrashKind::MixinFailed,
            &[("modId", source.unwrap_or_default())],
            vec![line],
        );
        d.actions = vec![CrashAction::OpenMods];
        return Some(d);
    }
    if let Some((line, c)) = cx.find(&ENTRYPOINT) {
        let mod_id = [2, 3, 5, 6, 8]
            .iter()
            .find_map(|i| c.get(*i))
            .map_or_else(String::new, |m| m.as_str().to_owned());
        let name = c
            .get(4)
            .or(c.get(7))
            .map_or_else(String::new, |m| m.as_str().to_owned());
        let mut d = diagnosis(
            CrashKind::ModFailedToLoad,
            &[("modId", mod_id), ("mod", name)],
            vec![line],
        );
        d.actions = vec![CrashAction::OpenMods];
        return Some(d);
    }
    None
}

/// The memory options among the installation's JVM options (at most four), and
/// the maximum heap the last of them sets, in MiB.
fn heap_options(options: &[String]) -> (Vec<&str>, Option<u32>) {
    static HEAP: LazyLock<Regex> =
        LazyLock::new(|| re(r"^-(?:Xm([xs])|XX:(Max|Initial)HeapSize=)(\d{1,15})([kKmMgGtT]?)$"));
    let mut shown = Vec::new();
    let mut max = None;
    for option in options {
        let Some(c) = HEAP.captures(option) else {
            continue;
        };
        if shown.len() < 4 {
            shown.push(option.as_str());
        }
        if c.get(1).is_some_and(|m| m.as_str() == "x")
            || c.get(2).is_some_and(|m| m.as_str() == "Max")
        {
            let n: u64 = c[3].parse().unwrap_or(0);
            let bytes = match c[4].to_ascii_lowercase().as_str() {
                "k" => n.saturating_mul(1 << 10),
                "m" => n.saturating_mul(1 << 20),
                "g" => n.saturating_mul(1 << 30),
                "t" => n.saturating_mul(1 << 40),
                _ => n,
            };
            max = Some(u32::try_from(bytes >> 20).unwrap_or(u32::MAX));
        }
    }
    (shown, max)
}

/// The installation's JVM options set the memory, over its memory setting: the
/// numbers are theirs, and the fix is in the JVM options (heard from the game
/// test's crash scenarios).
fn memory_set_by_options(d: &mut CrashDiagnosis, cx: &Context, options: &[String]) {
    let (shown, max) = heap_options(options);
    let applies = match d.kind {
        CrashKind::HeapUnavailable => !shown.is_empty(),
        // Only a maximum from the options explains running out.
        CrashKind::OutOfMemory => max.is_some(),
        _ => false,
    };
    if !applies {
        return;
    }
    d.details.insert("options".to_owned(), shown.join(" "));
    if let Some(max) = max {
        d.details.insert("memory".to_owned(), max.to_string());
        if d.kind == CrashKind::OutOfMemory {
            let suggested = cx
                .recommended_heap_mib
                .filter(|r| *r > max)
                .unwrap_or(max.saturating_add(2048));
            d.details
                .insert("suggested".to_owned(), suggested.to_string());
        }
    }
    d.actions = vec![CrashAction::JavaSettings];
}

/// The installation's recommendation when it is more, else 2 GiB more.
fn suggested_heap(cx: &Context) -> u32 {
    cx.recommended_heap_mib
        .filter(|r| *r > cx.max_heap_mib)
        .unwrap_or(cx.max_heap_mib + 2048)
}

fn memory(cx: &Context) -> Option<CrashDiagnosis> {
    // A modpack's memory check (Prominence II): "You have allocated less
    // memory( 1024 MB) than the recommended minimum for this pack: 4096 MB."
    static PACK: LazyLock<Regex> = LazyLock::new(|| {
        re(
            r"(?i)allocated (?:less|not enough) memory\s*\(\s*(\d+)\s*MB\s*\)\s*than the (?:recommended )?minimum[^:]*:\s*(\d+)\s*MB",
        )
    });
    static HEAP: LazyLock<Regex> = LazyLock::new(|| {
        re(
            r"OutOfMemoryError: (Java heap space|GC overhead limit exceeded|Metaspace|Compressed class space|Requested array size exceeds VM limit)",
        )
    });
    static NATIVE: LazyLock<Regex> = LazyLock::new(|| {
        re(
            r"OutOfMemoryError: (?:unable to create (?:new )?native thread|Direct buffer memory|Cannot reserve \d+ bytes of direct buffer memory)|There is insufficient memory for the Java Runtime Environment to continue|Native memory allocation \((?:mmap|malloc)\) failed|Out of system resources|The paging file is too small",
        )
    });
    if let Some((line, c)) = cx.find(&PACK) {
        let mut d = diagnosis(
            CrashKind::PackNeedsMemory,
            &[("memory", c[1].to_owned()), ("required", c[2].to_owned())],
            vec![line],
        );
        d.actions = vec![CrashAction::MemorySettings];
        return Some(d);
    }
    if let Some((line, c)) = cx.find(&HEAP) {
        let suggested = suggested_heap(cx);
        let mut d = diagnosis(
            CrashKind::OutOfMemory,
            &[
                ("area", c[1].to_owned()),
                ("memory", cx.max_heap_mib.to_string()),
                ("suggested", suggested.to_string()),
            ],
            vec![line],
        );
        d.actions = vec![CrashAction::MemorySettings];
        return Some(d);
    }
    if let Some((line, _)) = cx.find(&NATIVE) {
        let mut d = diagnosis(
            CrashKind::SystemMemory,
            &[("memory", cx.max_heap_mib.to_string())],
            vec![line],
        );
        d.actions = vec![CrashAction::MemorySettings];
        return Some(d);
    }
    None
}

/// What 26.x prints when neither of its graphics backends (OpenGL, then Vulkan)
/// starts. The game shows it in a window of its own and exits with code 0.
static NO_BACKEND: LazyLock<Regex> =
    LazyLock::new(|| re(r"No supported graphics backend was found|Window\$WindowInitFailed"));

/// A 26.x run that tried Vulkan too.
static TRIED_VULKAN: LazyLock<Regex> =
    LazyLock::new(|| re(r"Tried Vulkan|Failed to create backend Vulkan"));

/// The graphics driver cannot open the game's window: the GLFW error code, and
/// `api: vulkan` when the game tried Vulkan as well (26.x).
fn no_window(cx: &Context, line: String, error: String) -> CrashDiagnosis {
    let api = if cx.find(&TRIED_VULKAN).is_some() {
        "vulkan"
    } else {
        ""
    };
    let mut evidence = vec![line];
    evidence.extend(
        cx.all(&BACKEND_TRIED)
            .map(|(l, _)| l.to_owned())
            .take(MAX_EVIDENCE),
    );
    evidence.dedup();
    diagnosis(
        CrashKind::OpenglUnsupported,
        &[("error", error), ("api", api.to_owned())],
        evidence,
    )
}

/// The backend a 26.2+ game was held to by `--graphicsBackend`, else the one it said
/// it runs on. Only the two known words count.
fn ran_on(cx: &Context) -> Option<crate::graphics::Backend> {
    static FORCED: LazyLock<Regex> =
        LazyLock::new(|| re(r"Graphics backend forced to (opengl|vulkan) by launch argument"));
    static REPORT_BACKEND: LazyLock<Regex> =
        LazyLock::new(|| re(r"(?i)^\s*Graphics Backend:\s*(opengl|vulkan)\s*$"));
    if let Some((_, c)) = cx.find(&FORCED) {
        return crate::graphics::Backend::from_word(&c[1]);
    }
    if let Some(backend) = cx.lines.iter().find_map(|line| crate::graphics::seen(line)) {
        return Some(backend);
    }
    cx.report
        .iter()
        .find_map(|line| REPORT_BACKEND.captures(line))
        .and_then(|c| crate::graphics::Backend::from_word(&c[1]))
}

/// Why each backend did not start (26.x lists them under the message).
static BACKEND_TRIED: LazyLock<Regex> = LazyLock::new(|| {
    re(
        r"^\s*(Failed to create window for OpenGL context|Vulkan is not supported|Failed to create backend (OpenGL|Vulkan)\b)",
    )
});

/// The game's own words that it could not start, when it then exits with code 0:
/// 26.x shows a window when no graphics backend starts and ends cleanly. Only
/// what is final counts, never a warning the game goes on after.
fn gave_up(cx: &Context) -> Option<CrashDiagnosis> {
    static FAILED: LazyLock<Regex> =
        LazyLock::new(|| re(r"Failed to start the minecraft client|Unreported exception thrown!"));
    if let Some((line, _)) = cx.find(&NO_BACKEND) {
        return Some(no_window(cx, line, String::new()));
    }
    let (line, _) = cx.find(&FAILED)?;
    // Shown as a failure with its cause unknown; the marker keeps it from
    // being taken for a run that simply ended.
    Some(diagnosis(
        CrashKind::Unknown,
        &[("gaveUp", "1".to_owned())],
        vec![line],
    ))
}

/// Harmless caught startup probes emitted on Android runs (our LWJGL fork checking
/// for Pojav, and oshi's JNA probing glibc) before the game runs; these must not
/// override the actual crash.
fn is_harmless_native_probe(line: &str) -> bool {
    line.contains("no pojavexec in java.library.path")
        || line.contains("org.lwjgl.vulkan.VK.getVulkanDriverHandle")
        || (line.contains("/.cache/JNA/temp/jna") && line.contains("dlopen failed:"))
}

/// Cleans a captured native library token to its bare filename so crash signatures stay
/// specific and never carry host directory paths.
fn clean_library_name(raw: &str) -> String {
    raw.rsplit(['/', '\\'])
        .next()
        .unwrap_or(raw)
        .trim_matches(|c: char| matches!(c, '"' | '\'' | ':' | ',' | ';' | ')' | '('))
        .to_owned()
}

fn graphics(cx: &Context) -> Option<CrashDiagnosis> {
    static OPENGL: LazyLock<Regex> = LazyLock::new(|| {
        re(
            r"(?i)GLFW error (65542|65543|65544|65545)|driver does not appear to support OpenGL|Pixel format not accelerated|Couldn't set pixel format|GLXBadFBConfig|WGL_ARB_create_context(?:_profile)? is unavailable|Failed to create the GLFW window|Could not create context|OpenGL 3\.2 (?:is )?(?:required|not supported)|NSGL: Failed to find a suitable pixel format|Unable to initialise OpenGL|GLFW error before init|No supported graphics backend was found|Couldn't find matching GLX visual",
        )
    });
    static NO_GL_CAPS: LazyLock<Regex> =
        LazyLock::new(|| re(r"No GLCapabilities instance set for the current thread"));
    static NATIVES: LazyLock<[Regex; 5]> = LazyLock::new(|| {
        [
            re(r"Failed to locate library: (\S+)"),
            re(
                r#"UnsatisfiedLinkError:[^\n]*dlopen failed:[^\n]*library "(lib(?:lwjgl\w*|glfw|openal|jemalloc|jinput|shaderc|spirv-cross|freetype|SDL3)[^"]*)""#,
            ),
            re(r"no (lwjgl\w*) in java\.library\.path"),
            re(
                r"UnsatisfiedLinkError[^\n]*?\b(lib(?:lwjgl|glfw|openal|jemalloc|jinput)[\w.-]*|(?:lwjgl|glfw|openal|jemalloc|jinput)\w*)",
            ),
            re(r"incompatible architecture \(have '?(\w+)'?, need '?(\w+)"),
        ]
    });
    static RIVATUNER: LazyLock<Regex> = LazyLock::new(|| re(r"RivaTuner Statistics Server"));
    if let Some((line, c)) = cx.find(&OPENGL) {
        let error = c.get(1).map_or_else(String::new, |m| m.as_str().to_owned());
        return Some(no_window(cx, line, error));
    }
    if let Some((line, _)) = cx.find(&NO_GL_CAPS)
        && ran_on(cx) == Some(crate::graphics::Backend::Vulkan)
    {
        return Some(diagnosis(
            CrashKind::OpenglUnsupported,
            &[
                ("error", "No GLCapabilities".to_owned()),
                ("api", "opengl".to_owned()),
            ],
            vec![line],
        ));
    }
    if let Some((line, _)) = cx.find(&RIVATUNER) {
        return Some(diagnosis(
            CrashKind::Overlay,
            &[("program", "RivaTuner Statistics Server".to_owned())],
            vec![line],
        ));
    }
    if let Some(d) = mod_native_incompatible(cx) {
        return Some(d);
    }
    if let Some((line, library)) = cx.lines.iter().find_map(|line| {
        if is_harmless_native_probe(line) {
            return None;
        }
        NATIVES.iter().find_map(|pat| {
            let c = pat.captures(line)?;
            let lib = c
                .get(1)
                .map_or_else(String::new, |m| clean_library_name(m.as_str()));
            Some((line.clone(), lib))
        })
    }) {
        let mut d = diagnosis(
            CrashKind::MissingNativeLibrary,
            &[("library", library)],
            vec![line],
        );
        d.actions = vec![CrashAction::Repair];
        return Some(d);
    }
    None
}

/// Infers a mod ID from a dot-directory (`/.sable/`) or library filename (`libsable_arm64.so`).
fn infer_native_mod_id(line: &str, module: &str) -> String {
    static DOT_DIR: LazyLock<Regex> = LazyLock::new(|| re(r"[/\\]\.([a-z][a-z0-9_-]{1,39})[/\\]"));
    DOT_DIR
        .captures(line)
        .map(|m| m[1].to_owned())
        .or_else(|| {
            module
                .strip_prefix("lib")
                .unwrap_or(module)
                .split(['_', '-', '.'])
                .next()
                .filter(|s| {
                    (2..=40).contains(&s.len())
                        && s.bytes()
                            .all(|b| b.is_ascii_lowercase() || b.is_ascii_digit())
                })
                .map(str::to_owned)
        })
        .unwrap_or_default()
}

/// True for vanilla Minecraft, LWJGL, or Java runtime native libraries that belong to
/// `MissingNativeLibrary` (Repair) rather than a third-party mod.
fn is_runtime_native_lib(module: &str, line: &str) -> bool {
    let lower_mod = module.to_ascii_lowercase();
    let stem = lower_mod.strip_prefix("lib").unwrap_or(&lower_mod);
    const RUNTIME_PREFIXES: &[&str] = &[
        "lwjgl",
        "openal",
        "soft_oal",
        "glfw",
        "jemalloc",
        "stb",
        "tinyfd",
        "shaderc",
        "jnidispatch",
        "jinput",
        "sapi",
        "objc",
        "java",
        "jvm",
        "jli",
        "awt",
        "nio",
        "net",
        "zip",
        "verify",
        "fontmanager",
        "freetype",
        "harfbuzz",
        "lcms",
        "mlib_image",
        "javajpeg",
        "splash",
        "management",
        "instrument",
        "prefs",
        "sunec",
        "jsound",
        "osx",
        "windowsaccessbridge",
        "vcruntime",
        "msvcp",
        "ucrtbase",
        "api-ms-win",
    ];
    if RUNTIME_PREFIXES.iter().any(|p| stem.starts_with(p)) {
        return true;
    }
    let lower_line = line.to_ascii_lowercase();
    [
        "/jre/",
        "\\jre\\",
        "/jdk/",
        "\\jdk\\",
        "/jbr/",
        "\\jbr\\",
        "/runtime/",
        "\\runtime\\",
    ]
    .iter()
    .any(|seg| lower_line.contains(seg))
}

/// A mod-bundled native library failed to load on the player's OS or CPU architecture:
/// 1. Android Bionic rejecting a desktop Linux glibc `.so` (`area = "android_native"`).
/// 2. Android 15+ rejecting a 4 KB-aligned `.so` on a 16 KB page device (`area = "android_align"`).
/// 3. macOS rejecting a wrong-architecture Mach-O `.dylib` (e.g. Intel on Apple Silicon, `area = "macos_arch"`).
/// 4. Any other mod-bundled `.dll`/`.dylib`/`.so` incompatible with the host (`area = "platform_native"`).
fn mod_native_incompatible(cx: &Context) -> Option<CrashDiagnosis> {
    static ANDROID_GLIBC: LazyLock<Regex> = LazyLock::new(|| {
        re(
            r#"UnsatisfiedLinkError:[^\n]*/([^/\s:]+\.so):\s*dlopen failed:\s*library "(lib(?:c|m|dl|pthread|rt|gcc_s|stdc\+\+)\.so\.\d+)" not found"#,
        )
    });
    static ANDROID_ALIGN: LazyLock<Regex> = LazyLock::new(|| {
        re(
            r#"(?i)UnsatisfiedLinkError:[^\n]*(?:dlopen failed:[^\n]*/([^/\s":]+\.so)["']?[^\n]*(?:16\s*KB|p_align|LOAD\s+segment[^\n]*align)|/([^/\s:]+\.so):\s*dlopen failed:[^\n]*(?:16\s*KB|p_align|LOAD\s+segment[^\n]*align))"#,
        )
    });
    static MACOS_ARCH: LazyLock<Regex> = LazyLock::new(|| {
        re(
            r"(?i)UnsatisfiedLinkError:[^\n]*/([^/\s:]+\.(?:dylib|jnilib)):[^\n]*mach-o file,\s*but is an incompatible architecture\s*\(have\s+'([^']+)',\s*need\s+'([^']+)'\)",
        )
    });
    static PLATFORM_NATIVE: LazyLock<Regex> = LazyLock::new(|| {
        re(
            r"(?i)UnsatisfiedLinkError:[^\n]*[/\\]([^/\\\s:]+\.(?:dll|dylib|jnilib|so)):[^\n]*(?:not a valid Win32 application|wrong ELF class|cannot open shared object file|no suitable image found|incompatible architecture|invalid ELF header|cannot load[^\n]*bit)",
        )
    });

    if let Some((line, c)) = cx.find(&ANDROID_GLIBC) {
        let module = c[1].to_owned();
        let library = c[2].to_owned();
        let mod_id = infer_native_mod_id(&line, &module);
        let mut details = vec![
            ("module", module),
            ("library", library),
            ("area", "android_native".to_owned()),
        ];
        if !mod_id.is_empty() {
            details.push(("modId", mod_id));
        }
        let mut d = diagnosis(CrashKind::ModFailedToLoad, &details, vec![line]);
        d.actions = vec![CrashAction::OpenMods];
        return Some(d);
    }

    if let Some((line, c)) = cx.find(&ANDROID_ALIGN) {
        let module = c
            .get(1)
            .or_else(|| c.get(2))
            .map_or_else(String::new, |m| m.as_str().to_owned());
        if !module.is_empty() && !is_runtime_native_lib(&module, &line) {
            let mod_id = infer_native_mod_id(&line, &module);
            let mut details = vec![("module", module), ("area", "android_align".to_owned())];
            if !mod_id.is_empty() {
                details.push(("modId", mod_id));
            }
            let mut d = diagnosis(CrashKind::ModFailedToLoad, &details, vec![line]);
            d.actions = vec![CrashAction::OpenMods];
            return Some(d);
        }
    }

    if let Some((line, c)) = cx.find(&MACOS_ARCH) {
        let module = c[1].to_owned();
        if !is_runtime_native_lib(&module, &line) {
            let have = c[2].to_owned();
            let need = c[3].to_owned();
            let mod_id = infer_native_mod_id(&line, &module);
            let mut details = vec![
                ("module", module),
                ("have", have),
                ("need", need),
                ("area", "macos_arch".to_owned()),
            ];
            if !mod_id.is_empty() {
                details.push(("modId", mod_id));
            }
            let mut d = diagnosis(CrashKind::ModFailedToLoad, &details, vec![line]);
            d.actions = vec![CrashAction::OpenMods];
            return Some(d);
        }
    }

    if let Some((line, c)) = cx.find(&PLATFORM_NATIVE) {
        let module = c[1].to_owned();
        if !is_runtime_native_lib(&module, &line) {
            let mod_id = infer_native_mod_id(&line, &module);
            let mut details = vec![("module", module), ("area", "platform_native".to_owned())];
            if !mod_id.is_empty() {
                details.push(("modId", mod_id));
            }
            let mut d = diagnosis(CrashKind::ModFailedToLoad, &details, vec![line]);
            d.actions = vec![CrashAction::OpenMods];
            return Some(d);
        }
    }

    None
}

/// The vendor of a graphics driver module, by file name.
fn driver_vendor(module: &str) -> Option<&'static str> {
    static VENDORS: LazyLock<[(Regex, &'static str); 10]> = LazyLock::new(|| {
        [
            (
                re(r"(?i)^(atio6axx|atioglxx|atig6pxx|atiumd|amdxc|amdvlk|aticfx|amdocl)"),
                "amd",
            ),
            (
                // igvk: Intel's Vulkan driver (26.x draws with Vulkan too).
                re(r"(?i)^(ig\w*icd(32|64)|igxelpicd|igdumd|igc\d*|igd\w*umd|igvk(32|64))"),
                "intel",
            ),
            (
                re(r"(?i)^(nvoglv|nvwgf2um|libnvidia|nvd3dum|nvlddmkm)"),
                "nvidia",
            ),
            (
                re(
                    r"(?i)^(radeonsi|iris|i965|crocus|swrast|kms_swrast|zink|nouveau|r600|virtio_gpu)_dri|^libgallium|^libGLX_mesa|^libvulkan_(radeon|intel|intel_hasvk|lvp|nouveau|virtio|dzn)",
                ),
                "mesa",
            ),
            // Phones (stage 10): the chip makers' drivers, and the OpenGL layers
            // the app carries (MobileGlues, gl4es) over OpenGL ES.
            (
                re(
                    r"(?i)^(libGLES\w*_adreno|libgsl|libllvm-(glnext|qgl|qcom)|vulkan\.adreno|libadreno)",
                ),
                "adreno",
            ),
            (
                re(r"(?i)^(libGLES_mali|libmali|vulkan\.mali|libgpud)"),
                "mali",
            ),
            (
                re(
                    r"(?i)^(libGLES\w*_POWERVR|libIMGegl|libsrv_um|libusc|libglslcompiler|vulkan\.powervr)",
                ),
                "powervr",
            ),
            (
                re(r"(?i)^(libGLES\w*_xclipse|vulkan\.samsung|libsgpu)"),
                "xclipse",
            ),
            (re(r"(?i)^libmobileglues"), "mobileglues"),
            (re(r"(?i)^libgl4es"), "gl4es"),
        ]
    });
    VENDORS
        .iter()
        .find(|(pattern, _)| pattern.is_match(module))
        .map(|(_, vendor)| *vendor)
}

/// A crash on a phone (stage 10), with why Android ended the game when it left no
/// exit code: Android's own reason and, for a crash below Java, the crashing thread's
/// first frames. The computer's causes that speak of a computer become the phone's.
pub fn on_phone(
    diagnosis: Option<CrashDiagnosis>,
    exit: Option<&super::phone::PhoneExit>,
    max_heap_mib: u32,
) -> Option<CrashDiagnosis> {
    let below_java = |d: &CrashDiagnosis| {
        matches!(
            d.kind,
            CrashKind::Killed | CrashKind::NativeCrash | CrashKind::Unknown | CrashKind::Terminated
        )
    };
    let mut d = match (diagnosis, exit) {
        (Some(d), Some(exit)) if below_java(&d) => phone_exit(exit, max_heap_mib).unwrap_or(d),
        (None, Some(exit)) => phone_exit(exit, max_heap_mib)?,
        (d, _) => d?,
    };
    match d.kind {
        CrashKind::SystemMemory => d.kind = CrashKind::PhoneMemory,
        CrashKind::GraphicsDriver => d.kind = CrashKind::PhoneGraphics,
        CrashKind::NativeCrash => d.kind = CrashKind::PhoneCrash,
        _ => {}
    }
    if let Some(exit) = exit {
        d.details.insert("android".to_owned(), exit.reason.clone());
    }
    Some(d)
}

/// The cause from Android's reason alone; None when it tells nothing more than the exit.
fn phone_exit(exit: &super::phone::PhoneExit, max_heap_mib: u32) -> Option<CrashDiagnosis> {
    match exit.reason.as_str() {
        "low_memory" => {
            let mut d = diagnosis(
                CrashKind::PhoneMemory,
                &[("memory", max_heap_mib.to_string())],
                Vec::new(),
            );
            d.actions = vec![CrashAction::MemorySettings];
            Some(d)
        }
        "crash_native" => {
            let named = |frame: &&String| frame.as_str() != "?";
            if let Some((module, vendor)) = exit
                .frames
                .iter()
                .filter(named)
                .find_map(|f| driver_vendor(f).map(|v| (f.clone(), v)))
            {
                return Some(diagnosis(
                    CrashKind::PhoneGraphics,
                    &[("module", module), ("vendor", vendor.to_owned())],
                    Vec::new(),
                ));
            }
            let module = exit.frames.iter().find(named).cloned().unwrap_or_default();
            let signal = match exit.signal {
                4 => "SIGILL",
                6 => "SIGABRT",
                7 => "SIGBUS",
                8 => "SIGFPE",
                9 => "SIGKILL",
                11 => "SIGSEGV",
                _ => "",
            }
            .to_owned();
            Some(diagnosis(
                CrashKind::PhoneCrash,
                &[("module", module), ("signal", signal)],
                Vec::new(),
            ))
        }
        _ => None,
    }
}

fn native(cx: &Context) -> Option<CrashDiagnosis> {
    static FATAL: LazyLock<Regex> = LazyLock::new(|| {
        re(
            r"A fatal error has been detected by the Java Runtime Environment|EXCEPTION_ACCESS_VIOLATION|EXCEPTION_STACK_OVERFLOW|EXCEPTION_IN_PAGE_ERROR",
        )
    });
    static SIGNAL: LazyLock<Regex> =
        LazyLock::new(|| re(r"(EXCEPTION_\w+|SIG[A-Z]+) \(0x[0-9a-f]+\)"));
    static FRAME: LazyLock<Regex> = LazyLock::new(|| re(r"^#?\s*[CjJVv]\s+\[([^\]+]+)"));
    static OVERLAY: LazyLock<Regex> = LazyLock::new(|| {
        re(
            r"(?i)\b(RTSSHooks\w*|DiscordHook\w*|graphics-hook\w*|nvspcap\w*|D3DGear\w*|OWClient\w*|GameOverlayRenderer\w*|MSIAfterburner\w*|bdcamvk\w*|action_x64)\b",
        )
    });
    if !cx.jvm_error && cx.find(&FATAL).is_none() {
        return None;
    }
    let fatal = cx.find(&FATAL).map(|(l, _)| l);
    let signal = cx.find(&SIGNAL).map(|(l, c)| (l, c[1].to_owned()));
    let frames: Vec<(String, String)> = cx
        .lines
        .iter()
        .filter_map(|l| FRAME.captures(l).map(|c| (l.clone(), c[1].to_owned())))
        .collect();
    let mut lines: Vec<String> = fatal.into_iter().collect();
    if let Some((l, _)) = &signal {
        lines.push(l.clone());
    }
    if let Some((overlay_line, program)) = cx.find(&OVERLAY).map(|(l, c)| (l, c[1].to_owned())) {
        lines.push(overlay_line);
        return Some(diagnosis(
            CrashKind::Overlay,
            &[("program", program)],
            lines,
        ));
    }
    if let Some((frame_line, module, vendor)) = frames
        .iter()
        .find_map(|(l, m)| driver_vendor(m).map(|v| (l.clone(), m.clone(), v)))
    {
        lines.push(frame_line);
        return Some(diagnosis(
            CrashKind::GraphicsDriver,
            &[("module", module), ("vendor", vendor.to_owned())],
            lines,
        ));
    }
    let frame = frames.first().cloned();
    if let Some((l, _)) = &frame {
        lines.push(l.clone());
    }
    let mut d = diagnosis(
        CrashKind::NativeCrash,
        &[
            ("module", frame.map(|(_, m)| m).unwrap_or_default()),
            ("signal", signal.map(|(_, s)| s).unwrap_or_default()),
        ],
        lines,
    );
    d.actions = vec![CrashAction::OpenGameFolder];
    Some(d)
}

fn system(cx: &Context) -> Option<CrashDiagnosis> {
    static DISK: LazyLock<Regex> = LazyLock::new(|| {
        re(
            r"No space left on device|There is not enough space on the disk|not enough space on the disk",
        )
    });
    static ACCESS: LazyLock<Regex> = LazyLock::new(|| {
        re(
            r"AccessDeniedException: (\S+)|FileSystemException: (\S+?): The process cannot access the file|being used by another process|Permission denied",
        )
    });
    if let Some((line, _)) = cx.find(&DISK) {
        return Some(diagnosis(CrashKind::DiskFull, &[], vec![line]));
    }
    if let Some((line, c)) = cx.find(&ACCESS) {
        let path = c.get(1).or(c.get(2)).map(|m| m.as_str());
        // In the sandbox: a refused file outside the game's folder. Only its name
        // is kept, as for any file here.
        if let (Some(own), Some(path)) = (&cx.sandbox, path) {
            let path = std::path::Path::new(path);
            // `has_root`: a Windows game may still name a `/`-rooted path.
            if path.has_root() && !path.starts_with(own) {
                let mut d = diagnosis(
                    CrashKind::SandboxDenied,
                    &[("file", file_name(&path.to_string_lossy()))],
                    vec![line],
                );
                d.actions = vec![CrashAction::OpenCrashReports, CrashAction::WithoutSandbox];
                return Some(d);
            }
        }
        let file = path.map_or_else(String::new, file_name);
        return Some(diagnosis(
            CrashKind::FileAccess,
            &[("file", file)],
            vec![line],
        ));
    }
    None
}

/// The crash report's category, the exception and what it names.
fn crash_report(cx: &Context) -> Option<CrashDiagnosis> {
    static DESCRIPTION: LazyLock<Regex> = LazyLock::new(|| re(r"^Description: (.+)$"));
    static ENTITY_TYPE: LazyLock<Regex> = LazyLock::new(|| re(r"^\s*Entity Type: (\S+)"));
    static ENTITY_AT: LazyLock<Regex> = LazyLock::new(|| re(r"^\s*Entity's Exact location: (.+)$"));
    static BLOCK_NAME: LazyLock<Regex> = LazyLock::new(|| re(r"^\s*Name: (\S+)"));
    static BLOCK_AT: LazyLock<Regex> = LazyLock::new(|| re(r"^\s*Block location: (.+)$"));
    static HANG: LazyLock<Regex> =
        LazyLock::new(|| re(r"(?i)a single server tick took ([\d.]+) seconds"));
    if cx.report.is_empty() {
        return None;
    }
    let find = |pattern: &Regex| {
        cx.report.iter().find_map(|l| {
            pattern
                .captures(l)
                .map(|c| (l.clone(), c[1].trim().to_owned()))
        })
    };
    let (desc_line, description) = find(&DESCRIPTION)?;
    // The exception follows the description after one empty line.
    let exception = cx
        .report
        .iter()
        .skip_while(|l| !l.starts_with("Description:"))
        .skip(1)
        .find(|l| !l.trim().is_empty())
        .cloned()
        .unwrap_or_default();
    let lower = description.to_lowercase();
    let mut lines = vec![desc_line.clone()];
    if !exception.is_empty() {
        lines.push(exception.clone());
    }
    let base = [
        ("description", description.clone()),
        ("exception", evidence(&exception)),
    ];
    let mut d = if lower.contains("manually triggered debug crash") {
        diagnosis(CrashKind::DebugCrash, &base, lines)
    } else if lower.contains("watching server") || find(&HANG).is_some() {
        let seconds = find(&HANG).map(|(_, s)| s).unwrap_or_default();
        diagnosis(
            CrashKind::ServerHang,
            &[("seconds", seconds), ("description", description)],
            lines,
        )
    } else if lower.contains("ticking entity")
        || lower.contains("rendering entity")
        // The player's own tick: an item in their inventory or a mod's effect on them
        // (Fabric 26.3's real report of a broken item says so).
        || lower.contains("ticking player")
    {
        let mut d = diagnosis(
            CrashKind::TickingEntity,
            &[
                (
                    "entity",
                    find(&ENTITY_TYPE).map(|(_, v)| v).unwrap_or_default(),
                ),
                (
                    "position",
                    find(&ENTITY_AT).map(|(_, v)| v).unwrap_or_default(),
                ),
                ("description", description),
            ],
            lines,
        );
        d.actions = vec![CrashAction::Backups];
        d
    } else if lower.contains("ticking block entity") {
        let mut d = diagnosis(
            CrashKind::TickingBlockEntity,
            &[
                (
                    "block",
                    find(&BLOCK_NAME).map(|(_, v)| v).unwrap_or_default(),
                ),
                (
                    "position",
                    find(&BLOCK_AT).map(|(_, v)| v).unwrap_or_default(),
                ),
                ("description", description),
            ],
            lines,
        );
        d.actions = vec![CrashAction::Backups];
        d
    } else if lower.contains("nbt")
        || lower.contains("level.dat")
        || lower.contains("loading world")
        || lower.contains("reading chunk")
    {
        let mut d = diagnosis(CrashKind::WorldLoadFailed, &base, lines);
        d.actions = vec![CrashAction::Backups];
        d
    } else {
        diagnosis(CrashKind::GameCrash, &base, lines)
    };
    d.actions.push(CrashAction::OpenCrashReports);
    Some(d)
}

/// What the exit code or signal alone says.
/// The message above the first unanswered console question.
fn console_question(cx: &Context) -> CrashDiagnosis {
    let first = cx
        .lines
        .iter()
        .position(|l| is_console_question(l))
        .unwrap_or(cx.lines.len());
    let start = first.saturating_sub(MAX_EVIDENCE);
    let lines = cx.lines[start..first]
        .iter()
        .filter(|l| !l.trim().is_empty())
        .cloned()
        .collect();
    diagnosis(CrashKind::ConsoleQuestion, &[], lines)
}

/// The causes a signed pattern may name: those explained without any detail.
pub const SIGNED_KINDS: &[CrashKind] = &[
    CrashKind::GraphicsDriver,
    CrashKind::OpenglUnsupported,
    CrashKind::Overlay,
    CrashKind::NativeCrash,
    CrashKind::BrokenInstallation,
    CrashKind::DiskFull,
    CrashKind::FileAccess,
    CrashKind::SystemMemory,
];

/// The first signed pattern (`shared/crash-patterns.json`) a line matches, with
/// the cause it names: only one of [`SIGNED_KINDS`], each pattern compiled with a size
/// limit (Rust's `regex` runs in linear time).
fn signed_patterns(cx: &Context, entries: &[(String, String)]) -> Option<CrashDiagnosis> {
    for (kind, pattern) in entries {
        let Ok(kind) = serde_json::from_value::<CrashKind>(serde_json::Value::String(kind.clone()))
        else {
            continue;
        };
        if !SIGNED_KINDS.contains(&kind) {
            continue;
        }
        let Ok(pattern) = regex::RegexBuilder::new(pattern)
            .size_limit(256 * 1024)
            .dfa_size_limit(256 * 1024)
            .build()
        else {
            continue;
        };
        if let Some((line, _)) = cx.find(&pattern) {
            return Some(diagnosis(kind, &[], vec![line]));
        }
    }
    None
}

fn exit_status(cx: &Context) -> CrashDiagnosis {
    let code = cx.exit.code;
    let signal = cx.exit.signal;
    let details = [
        ("exitCode", code.map_or_else(String::new, |c| c.to_string())),
        ("signal", signal.map_or_else(String::new, |s| s.to_string())),
    ];
    let kind = match (code, signal) {
        (_, Some(9)) | (Some(137), None) => CrashKind::Killed,
        (_, Some(15)) | (Some(143), None) => CrashKind::Terminated,
        (_, Some(6 | 11 | 7 | 4)) | (Some(134 | 139), None) => CrashKind::NativeCrash,
        // Windows status codes (as signed 32-bit exit codes).
        (
            Some(
                -1_073_741_819 | -1_073_740_791 | -1_073_741_571 | -1_073_740_940 | -1_073_741_676,
            ),
            _,
        ) => CrashKind::NativeCrash,
        (Some(-1_073_740_777), _) => CrashKind::Overlay,
        (Some(-805_306_369), _) => CrashKind::OutOfMemory,
        (Some(-1_073_741_515 | -2_147_483_645), _) => CrashKind::BrokenInstallation,
        _ => CrashKind::Unknown,
    };
    let mut d = diagnosis(kind, &details, Vec::new());
    match kind {
        CrashKind::Overlay => {
            d.details.insert("program".to_owned(), "D3DGear".to_owned());
        }
        CrashKind::OutOfMemory => {
            d.details
                .insert("memory".to_owned(), cx.max_heap_mib.to_string());
            d.details
                .insert("suggested".to_owned(), suggested_heap(cx).to_string());
            d.actions = vec![CrashAction::MemorySettings];
        }
        CrashKind::Killed => d.actions = vec![CrashAction::MemorySettings],
        CrashKind::BrokenInstallation => d.actions = vec![CrashAction::Repair],
        _ => {}
    }
    d
}

/// Mods a crash report or stack trace points at.
fn suspects(cx: &Context) -> Vec<String> {
    // Forge and NeoForge: "Suspected Mods:" then "\tName (id), Version: 1.0".
    static LISTED: LazyLock<Regex> = LazyLock::new(|| {
        re(r"^\s*(?:Suspected Mods?:\s*)?(\S.*?) \(([a-z][a-z0-9_.-]*)\), Version: ")
    });
    static TRANSFORMER: LazyLock<Regex> =
        LazyLock::new(|| re(r"TRANSFORMER/([a-z][a-z0-9_.-]*)@[^/\s]+/"));
    let mut found: Vec<(String, String)> = Vec::new();
    for line in &cx.lines {
        let entry = if let Some(c) = LISTED.captures(line) {
            Some((c[2].to_owned(), format!("{} ({})", &c[1], &c[2])))
        } else {
            TRANSFORMER
                .captures(line)
                .map(|c| (c[1].to_owned(), c[1].to_owned()))
        };
        if let Some((id, shown)) = entry {
            // Forge 1.21 names its own module net.minecraftforge.forge.
            let loader = matches!(
                id.as_str(),
                "minecraft" | "forge" | "neoforge" | "fml" | "net.minecraftforge.forge"
            );
            if !loader && !found.iter().any(|(known, _)| *known == id) {
                found.push((id, shown));
            }
        }
    }
    found.truncate(MAX_SUSPECTS);
    found.into_iter().map(|(_, shown)| shown).collect()
}

/// Explains why a run ended, or `None` when it simply ended. A run that
/// exited with code 0 counts only when it wrote a crash report (Forge's mod
/// error screen ends that way when the player closes it).
/// The skins mod's mod ID.
const OUR_MOD: &str = "fenekskins";

/// Whether our own code is in the failure: a stack frame of `to.fenek.*` (the skins
/// mod, its agents, the frames counter, the JVM helpers) or of the skins mod's
/// Mixins, or the skins mod named as the mod that failed. The skins mod in a
/// list of loaded mods does not count: it is there in almost every game.
fn mentions_our_package(line: &str) -> bool {
    let mut rest = line;
    while let Some(i) = rest.find("to.fenek.") {
        let before = rest[..i].chars().next_back();
        let after = &rest[i..];
        if !(before == Some('/')
            && (after.starts_with("to.fenek.launcher/") || after.starts_with("to.fenek.launcher-")))
        {
            return true;
        }
        rest = &rest[i + "to.fenek.".len()..];
    }
    false
}

fn ours(cx: &Context, d: &CrashDiagnosis) -> bool {
    let framed = cx.lines.iter().any(|line| {
        let line = line.trim_start();
        let frame = line.starts_with("at ") || line.starts_with("Caused by:");
        frame
            && (mentions_our_package(line)
                || line.contains(&format!("${OUR_MOD}$"))
                || line.contains(&format!("{OUR_MOD}.mixins")))
    });
    let named = ["modId", "mod"]
        .iter()
        .any(|k| d.details.get(*k).is_some_and(|v| v == OUR_MOD))
        || d.suspects
            .iter()
            .any(|s| s.ends_with(&format!("({OUR_MOD})")));
    framed || named
}

pub fn diagnose(input: &CrashInput<'_>) -> Option<CrashDiagnosis> {
    diagnose_with(input, &crate::signed_data::crash_patterns::entries())
}

/// [`diagnose`] with the signed patterns given.
fn diagnose_with(input: &CrashInput<'_>, patterns: &[(String, String)]) -> Option<CrashDiagnosis> {
    let report: Vec<String> = input
        .crash_report
        .as_ref()
        .map(|r| r.text.lines().map(str::to_owned).collect())
        .unwrap_or_default();
    let ended_well = input.exit.clean() || closed_by_its_window(input.exit, input.output);
    let clean = ended_well && report.is_empty() && input.jvm_error.is_none();
    let mut lines = plain(input.output);
    lines.extend(report.iter().cloned());
    if let Some(jvm) = &input.jvm_error {
        lines.extend(jvm_error_lines(jvm.text));
    }
    let cx = Context {
        lines,
        report,
        report_name: input.crash_report.as_ref().map(|r| r.name.to_owned()),
        jvm_error: input.jvm_error.is_some(),
        jvm_error_name: input.jvm_error.as_ref().map(|r| r.name.to_owned()),
        exit: input.exit,
        max_heap_mib: input.max_heap_mib,
        recommended_heap_mib: input.recommended_heap_mib,
        sandbox: input.sandbox.map(std::path::Path::to_path_buf),
    };
    let rules: [fn(&Context) -> Option<CrashDiagnosis>; 11] = [
        jvm_setup,
        java_version,
        loader_dependencies,
        corrupt_files,
        config,
        memory,
        graphics,
        native,
        mods_at_runtime,
        system,
        crash_report,
    ];
    // A clean exit without a report still failed when the loader's error
    // screen was closed: Forge for 1.12.2 writes no report for it. Only the
    // loaders' own dependency messages count then, and the game's own words
    // that it could not start (`gave_up`).
    let found = if clean {
        let found = loader_dependencies(&cx)
            .filter(|d| d.kind != CrashKind::DuplicateMods || d.details.contains_key("modId"))
            .or_else(|| gave_up(&cx));
        Some(found?)
    } else {
        match rules.iter().find_map(|rule| rule(&cx)) {
            // Only a report's category, or nothing: the patterns our server knows since
            // this launcher was built may name the cause.
            Some(d) if d.kind != CrashKind::GameCrash => Some(d),
            found => signed_patterns(&cx, patterns).or(found),
        }
    };
    let question = input.console_question.then(|| console_question(&cx));
    let mut d = match (found, question) {
        (Some(mut d), Some(question)) => {
            d.notes.push(CrashNote {
                kind: question.kind,
                details: BTreeMap::new(),
            });
            d
        }
        (Some(d), None) => d,
        (None, Some(question)) => question,
        (None, None) => exit_status(&cx),
    };
    if ended_well && d.kind == CrashKind::Unknown && !d.details.contains_key("gaveUp") {
        return None;
    }
    d.details.remove("gaveUp");
    d.details
        .entry("exitCode".to_owned())
        .or_insert_with(|| input.exit.code.map_or_else(String::new, |c| c.to_string()));
    // The backend a 26.2+ game failed on, for the button that tries the other.
    if matches!(
        d.kind,
        CrashKind::OpenglUnsupported | CrashKind::GraphicsDriver
    ) && let Some(backend) = ran_on(&cx)
    {
        d.details
            .insert("backend".to_owned(), backend.word().to_owned());
    }
    d.details.retain(|_, v| !v.is_empty());
    memory_set_by_options(&mut d, &cx, input.jvm_options);
    // A mod missing or too old: the catalog may have the one it needs.
    if matches!(
        d.kind,
        CrashKind::MissingDependency | CrashKind::WrongDependencyVersion
    ) && d.details.get("dependencyId").is_some_and(|id| {
        (1..=64).contains(&id.len())
            && id
                .bytes()
                .all(|b| b.is_ascii_lowercase() || b.is_ascii_digit() || b"_-.".contains(&b))
    }) {
        d.actions.insert(0, CrashAction::UpdateMod);
    }
    d.suspects = suspects(&cx);
    d.report = cx.report_file();
    if d.report.is_some() && !d.actions.contains(&CrashAction::OpenCrashReports) {
        d.actions.push(if cx.report_name.is_some() {
            CrashAction::OpenCrashReports
        } else {
            CrashAction::OpenGameFolder
        });
    }
    if !d.suspects.is_empty() && !d.actions.contains(&CrashAction::OpenMods) {
        d.actions.push(CrashAction::OpenMods);
    }
    d.actions.dedup();
    if let Some(note) = other_loader(&cx).filter(|_| d.kind != CrashKind::ModForOtherLoader) {
        d.notes.push(note);
    }
    d.ours = ours(&cx, &d);
    d.signature = d.compute_signature();
    Some(d)
}

impl ExitInfo {
    /// The exit code and, on Unix, the signal of a finished process.
    pub fn of(status: &std::process::ExitStatus) -> Self {
        #[cfg(unix)]
        let signal = std::os::unix::process::ExitStatusExt::signal(status);
        #[cfg(not(unix))]
        let signal = None;
        Self {
            code: status.code(),
            signal,
        }
    }
}

/// Builds the anonymous `phone_mod_crash` event word `<gpu>/<kind>/<mod_id>` from a crash
/// diagnosis on Android, or `None` when no valid culprit mod ID is identified.
pub fn phone_mod_crash_word(diagnosis: &CrashDiagnosis, gpu_family: &str) -> Option<String> {
    let mod_id = diagnosis
        .details
        .get("modId")
        .map(String::as_str)
        .filter(|id| crate::stats::usage::mod_id_fine(id))
        .or_else(|| {
            diagnosis
                .suspects
                .iter()
                .map(String::as_str)
                .find(|id| crate::stats::usage::mod_id_fine(id))
        })?;
    let has_glibc = diagnosis.evidence.iter().any(|line| {
        line.contains("libc.so.6") || line.contains("ld-linux") || line.contains("GLIBC_")
    });
    let kind = if has_glibc {
        "glibc"
    } else {
        match diagnosis.kind {
            CrashKind::PhoneGraphics | CrashKind::OpenglUnsupported | CrashKind::GraphicsDriver => {
                "gl"
            }
            CrashKind::PhoneCrash | CrashKind::NativeCrash | CrashKind::MissingNativeLibrary => {
                "native"
            }
            CrashKind::MixinFailed => "mixin",
            CrashKind::OutOfMemory
            | CrashKind::PhoneMemory
            | CrashKind::SystemMemory
            | CrashKind::PackNeedsMemory => "oom",
            CrashKind::ModFailedToLoad
            | CrashKind::MissingDependency
            | CrashKind::WrongDependencyVersion
            | CrashKind::WrongMinecraftVersion
            | CrashKind::LoaderTooOld
            | CrashKind::IncompatibleMods
            | CrashKind::DuplicateMods
            | CrashKind::ModForOtherLoader
            | CrashKind::CorruptModFile => "early",
            _ => "other",
        }
    };
    let gpu = crate::stats::usage::PHONE_GPUS
        .iter()
        .find(|&&family| family == gpu_family)
        .copied()
        .unwrap_or("other");
    Some(format!("{gpu}/{kind}/{mod_id}"))
}

#[cfg(test)]
mod tests;
