//! Shared crash diagnosis types and constants.
//!
//! Used by Fenek Launcher (`src-tauri`), `crashlog.dev` (`services/logs`), and the
//! browser WASM analyzer (`shared/crash-analyze-wasm`) so crash classification stays
//! strictly identical everywhere.

use std::collections::BTreeMap;
use std::sync::LazyLock;

use regex::Regex;
use serde::{Deserialize, Serialize};

/// Bumped when the rules change, so reports and statistics say which rules
/// explained a crash.
pub const ANALYZER_VERSION: u32 = 22;

/// After this many unanswered console questions the launcher ends the game.
pub const CONSOLE_QUESTION_LIMIT: u32 = 3;

/// What the window listener of clients before 1.6 prints before it ends the
/// game with code 1 when the player closes the window.
const CLOSED_BY_WINDOW: &str = "Someone is closing me!";

/// What the launcher's tweaker for the oldest games, Classic to Alpha 1.0, prints
/// when the player closes the window (`java/legacy-tweaker`): launchwrapper then
/// ends the game with code 1 without a word.
pub const CLOSED_BY_PLAYER: &str = "Launcher: the game window was closed";

/// Known causes, most specific first in [`crate::diagnose_with`].
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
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
    /// The game's window stopped responding, and Windows closed the game: the player
    /// pressed "Close the program", or ended it in Task Manager.
    NotResponding,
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

impl CrashKind {
    /// Every variant in declaration order, used by parity tests against
    /// `shared/help-crash.json` and localized catalogs.
    pub const ALL: &'static [Self] = &[
        Self::JvmOption,
        Self::HeapUnavailable,
        Self::JavaTooOld,
        Self::JavaTooNew,
        Self::MissingDependency,
        Self::WrongDependencyVersion,
        Self::WrongMinecraftVersion,
        Self::LoaderTooOld,
        Self::IncompatibleMods,
        Self::DuplicateMods,
        Self::ModForOtherLoader,
        Self::CorruptModFile,
        Self::CorruptConfig,
        Self::MixinFailed,
        Self::ModFailedToLoad,
        Self::OptifineConflict,
        Self::OutOfMemory,
        Self::PackNeedsMemory,
        Self::SystemMemory,
        Self::Killed,
        Self::OpenglUnsupported,
        Self::GraphicsDriver,
        Self::Overlay,
        Self::NativeCrash,
        Self::MissingNativeLibrary,
        Self::BrokenInstallation,
        Self::DiskFull,
        Self::FileAccess,
        Self::WorldLoadFailed,
        Self::SandboxDenied,
        Self::TickingEntity,
        Self::TickingBlockEntity,
        Self::ServerHang,
        Self::DebugCrash,
        Self::GameCrash,
        Self::NotResponding,
        Self::Terminated,
        Self::ConsoleQuestion,
        Self::Unknown,
        Self::PhoneMemory,
        Self::PhoneGraphics,
        Self::PhoneCrash,
    ];

    /// Canonical `snake_case` identifier matching serde serialization and
    /// `ui.crash.kinds.<name>` in `src/locales/messages/*.json`.
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::JvmOption => "jvm_option",
            Self::HeapUnavailable => "heap_unavailable",
            Self::JavaTooOld => "java_too_old",
            Self::JavaTooNew => "java_too_new",
            Self::MissingDependency => "missing_dependency",
            Self::WrongDependencyVersion => "wrong_dependency_version",
            Self::WrongMinecraftVersion => "wrong_minecraft_version",
            Self::LoaderTooOld => "loader_too_old",
            Self::IncompatibleMods => "incompatible_mods",
            Self::DuplicateMods => "duplicate_mods",
            Self::ModForOtherLoader => "mod_for_other_loader",
            Self::CorruptModFile => "corrupt_mod_file",
            Self::CorruptConfig => "corrupt_config",
            Self::MixinFailed => "mixin_failed",
            Self::ModFailedToLoad => "mod_failed_to_load",
            Self::OptifineConflict => "optifine_conflict",
            Self::OutOfMemory => "out_of_memory",
            Self::PackNeedsMemory => "pack_needs_memory",
            Self::SystemMemory => "system_memory",
            Self::Killed => "killed",
            Self::OpenglUnsupported => "opengl_unsupported",
            Self::GraphicsDriver => "graphics_driver",
            Self::Overlay => "overlay",
            Self::NativeCrash => "native_crash",
            Self::MissingNativeLibrary => "missing_native_library",
            Self::BrokenInstallation => "broken_installation",
            Self::DiskFull => "disk_full",
            Self::FileAccess => "file_access",
            Self::WorldLoadFailed => "world_load_failed",
            Self::SandboxDenied => "sandbox_denied",
            Self::TickingEntity => "ticking_entity",
            Self::TickingBlockEntity => "ticking_block_entity",
            Self::ServerHang => "server_hang",
            Self::DebugCrash => "debug_crash",
            Self::GameCrash => "game_crash",
            Self::NotResponding => "not_responding",
            Self::Terminated => "terminated",
            Self::ConsoleQuestion => "console_question",
            Self::Unknown => "unknown",
            Self::PhoneMemory => "phone_memory",
            Self::PhoneGraphics => "phone_graphics",
            Self::PhoneCrash => "phone_crash",
        }
    }

    /// Parse a canonical `snake_case` name back into a [`CrashKind`].
    pub fn from_str_name(name: &str) -> Option<Self> {
        Self::ALL.iter().copied().find(|k| k.as_str() == name)
    }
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
    /// Settings -> Installations: memory.
    MemorySettings,
    /// Settings -> Installations: Java and JVM options.
    JavaSettings,
    /// Settings -> Installations: mod loader version.
    LoaderSettings,
    Repair,
    Backups,
    /// Turn off the jar `fix.disable` in `mods/`.
    DisableMod,
    /// Give the game `fix.memoryMib`.
    RaiseMemory,
    /// "Use less memory": put in the mod `fix.memoryMod`, with which the game's Java
    /// needs less memory, on a phone.
    SaveMemory,
    /// The launcher's Java `fix.javaMajor`, put in by a repair.
    InstallJava,
    /// Start the game again on the other graphics backend `fix.graphics`.
    SwitchGraphics,
    /// "Update the graphics driver": the maker's page of the driver the game crashed in,
    /// else Windows Update.
    UpdateDriver,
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

/// Pure, launcher-agnostic diagnosis produced by [`crate::diagnose_with`].
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct CoreDiagnosis {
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
    /// Our own code is in the failure: the skins mod, its agents or the
    /// frames counter (`to.fenek.*`).
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub ours: bool,
    /// The skins mod itself ended the game, not only stood somewhere in the trace.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub skins_fault: Option<SkinsFault>,
}

/// Which part of the skins mod ended the game: what a launcher can turn off next.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum SkinsFault {
    /// Drawing the cape, the glow or the cosmetics.
    Looks,
    /// Anything else of it.
    Mod,
}

impl CoreDiagnosis {
    /// Groups reports and statistics of the same failure: the cause and
    /// the details that tell one failure from another, never paths or numbers
    /// that change from run to run.
    pub fn compute_signature(&self) -> String {
        compute_signature(self.kind, self.ours, &self.details, &self.evidence)
    }
}

/// A detail as one failure keeps it from run to run: a run of six or more digits, such
/// as the random part of a native library unpacked to a temporary file
/// (`libzstd-jni-1.5.7-1214623715671477172038.so`), becomes one `#`, so the same crash
/// keeps one signature. Versions and shorter numbers stay.
fn steady(value: &str) -> String {
    fn flush(out: &mut String, digits: &mut String) {
        if digits.len() >= 6 {
            out.push('#');
        } else {
            out.push_str(digits);
        }
        digits.clear();
    }
    let mut out = String::with_capacity(value.len());
    let mut digits = String::new();
    for c in value.chars() {
        if c.is_ascii_digit() {
            digits.push(c);
        } else {
            flush(&mut out, &mut digits);
            out.push(c);
        }
    }
    flush(&mut out, &mut digits);
    out
}

/// Shared signature computation so launcher and server always produce identical
/// crash signatures for the same diagnosis.
pub fn compute_signature(
    kind: CrashKind,
    ours: bool,
    details: &BTreeMap<String, String>,
    evidence: &[String],
) -> String {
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
        // Android's reason for a phone's game it ended: memory, a signal, a native crash.
        "android",
    ];
    let mut parts: Vec<String> = KEYS
        .iter()
        .filter_map(|k| details.get(*k).map(|v| format!("{k}={}", steady(v))))
        .collect();
    if parts.is_empty()
        && let Some(first) = evidence.first()
    {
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
        kind.as_str(),
        if ours { "ours," } else { "" },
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

/// How the process ended.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct ExitInfo {
    pub code: Option<i32>,
    /// The Unix signal that ended it, if any.
    pub signal: Option<i32>,
}

impl ExitInfo {
    pub(crate) fn clean(self) -> bool {
        self.code == Some(0) && self.signal.is_none()
    }

    /// The exit code and, on Unix, the signal of a finished process.
    #[cfg(not(target_arch = "wasm32"))]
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
    /// The game ended before its main menu, as the launcher saw in its output. False
    /// where nobody watched it, such as a log given to read.
    pub loading: bool,
    /// The installation's own JVM options: they come after the launcher's
    /// memory options and win over them.
    pub jvm_options: &'a [String],
    /// The game's own folder when it played in the mod sandbox: a file refused
    /// outside it is the sandbox's doing.
    pub sandbox: Option<&'a std::path::Path>,
}

/// A question asked on the console when no dialog can be shown: NeoForge's
/// `y/n:` and tinyfd's `[O]kay/[C]ancel:` or `[Y]es/[N]o:`.
pub fn is_console_question(line: &str) -> bool {
    static QUESTION: LazyLock<Regex> = LazyLock::new(|| {
        Regex::new(r"(?i)(?:^|\s)(?:y/n|\[o\]kay/\[c\]ancel|\[y\]es/\[n\]o)\s*[:?]?\s*$")
            .expect("console question pattern")
    });
    QUESTION.is_match(line)
}

/// Graphics backend reported by 26.2+ games (`opengl` or `vulkan`).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum GraphicsBackend {
    Opengl,
    Vulkan,
}

impl GraphicsBackend {
    pub(crate) fn word(self) -> &'static str {
        match self {
            Self::Opengl => "opengl",
            Self::Vulkan => "vulkan",
        }
    }

    pub(crate) fn from_word(word: &str) -> Option<Self> {
        if word.eq_ignore_ascii_case("opengl") {
            Some(Self::Opengl)
        } else if word.eq_ignore_ascii_case("vulkan") {
            Some(Self::Vulkan)
        } else {
            None
        }
    }

    /// Parses `Using graphics backend Vulkan, using drivers: ...` when it begins a log
    /// message. The lines come without log4j's XML, so a message of it begins its line.
    pub(crate) fn seen(line: &str) -> Option<Self> {
        const USING: &str = "Using graphics backend ";
        let at = line.find(USING)?;
        let before = &line[..at];
        let starts_message = before.trim().is_empty()
            || (before.ends_with("]: ") && before.matches("]: ").count() == 1);
        if !starts_message {
            return None;
        }
        let rest = &line[at + USING.len()..];
        let word = rest.split(',').next()?;
        (word.len() <= 16)
            .then(|| Self::from_word(word.trim()))
            .flatten()
    }
}
