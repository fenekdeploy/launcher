//! Crash diagnosis rules shared across Fenek Launcher, `crashlog.dev`, and WASM.
//!
//! Every rule here is pure Rust over log lines, crash reports, and JVM error files so all
//! surfaces classify crashes identically.

use std::collections::{BTreeMap, HashMap, HashSet};
use std::sync::LazyLock;

use regex::Regex;

use crate::kinds::{
    CoreDiagnosis, CrashAction, CrashInput, CrashKind, CrashNote, ExitInfo, GraphicsBackend,
    RunFile, SkinsFault, closed_by_its_window, is_console_question,
};

pub const MAX_EVIDENCE: usize = 5;
pub const MAX_EVIDENCE_CHARS: usize = 300;
const MAX_SUSPECTS: usize = 5;

/// The bundled `shared/crash-patterns.json` shipped with the repository.
const BUNDLED_PATTERNS_JSON: &str = include_str!("../../crash-patterns.json");

fn re(pattern: &str) -> Regex {
    Regex::new(pattern).expect("crash pattern")
}

/// A cause of a crash our server adds to the built-in rules (`shared/crash-patterns.json`).
///A cause that is about a mod names it: in the entry itself, or by a named
/// group of the pattern (`(?P<mod>…)`), the same three words in both.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct CrashPattern {
    pub kind: String,
    pub pattern: String,
    /// The ID of the mod that broke the game.
    pub r#mod: Option<String>,
    /// The ID of the mod that is missing or has the wrong version.
    pub needs: Option<String>,
    /// The version of it the game asks for.
    pub version: Option<String>,
}

impl CrashPattern {
    /// The most patterns, and the longest one.
    pub const MAX: usize = 64;
    pub const MAX_CHARS: usize = 512;

    /// The well-formed entries of `{"patterns": [{"kind", "pattern", "mod"?, "needs"?,
    /// "version"?}]}`, in order; the others are left out.
    pub fn read(data: &serde_json::Value) -> Vec<Self> {
        let Some(list) = data.get("patterns").and_then(serde_json::Value::as_array) else {
            return Vec::new();
        };
        list.iter()
            .take(Self::MAX)
            .filter_map(|entry| {
                let word = |key: &str| entry.get(key).and_then(serde_json::Value::as_str);
                let pattern = word("pattern")?;
                (!pattern.is_empty() && pattern.chars().count() <= Self::MAX_CHARS).then(|| Self {
                    kind: word("kind").unwrap_or_default().to_owned(),
                    pattern: pattern.to_owned(),
                    r#mod: word("mod").map(str::to_owned),
                    needs: word("needs").map(str::to_owned),
                    version: word("version").map(str::to_owned),
                })
            })
            .collect()
    }
}

/// The bundled `shared/crash-patterns.json` entries, read once.
pub fn bundled_patterns() -> &'static [CrashPattern] {
    static BUNDLED: LazyLock<Vec<CrashPattern>> = LazyLock::new(|| {
        serde_json::from_str(BUNDLED_PATTERNS_JSON)
            .map(|data| CrashPattern::read(&data))
            .unwrap_or_default()
    });
    &BUNDLED
}

/// Lines of the game output without log4j's XML wrapping.
fn plain(output: &[String]) -> Vec<String> {
    output
        .iter()
        .map(|line| crate::meta::untagged(line))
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
    loading: bool,
}

impl Context {
    /// The first line matching `pattern`, with its captures.
    fn find(&self, pattern: &Regex) -> Option<(String, regex::Captures<'_>)> {
        self.lines
            .iter()
            .find_map(|line| pattern.captures(line).map(|c| (line.clone(), c)))
    }

    /// [`Self::find`] past the `Suppressed:` lines: what a library tried and lived with, or
    /// one of several tries, never on its own what ended the game (Essential's junixsocket
    /// tries every Linux build it has on a phone and goes on without them).
    fn find_cause(&self, pattern: &Regex) -> Option<(String, regex::Captures<'_>)> {
        self.lines
            .iter()
            .filter(|line| !line.trim_start().starts_with("Suppressed:"))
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

fn diagnosis(kind: CrashKind, details: &[(&str, String)], lines: Vec<String>) -> CoreDiagnosis {
    CoreDiagnosis {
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
        ours: false,
        skins_fault: None,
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

/// The launcher's own guard halted LabyMod before it ran (`LabyModGuard.stop`): a file it
/// loads is not the one the launcher pinned.
fn labymod_guard(cx: &Context) -> Option<CoreDiagnosis> {
    static STOPPED: LazyLock<Regex> =
        LazyLock::new(|| re(r"^\[launcher-labymod\] stopped: ([a-z][a-z ]{0,20})"));
    let (line, _) = cx.find(&STOPPED)?;
    let mut d = diagnosis(
        CrashKind::BrokenInstallation,
        &[("area", "labymod_guard".to_owned())],
        vec![line],
    );
    d.actions = vec![CrashAction::Repair, CrashAction::OpenCrashReports];
    Some(d)
}

fn jvm_setup(cx: &Context) -> Option<CoreDiagnosis> {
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
    // The launcher's own helper jar is written and compared before every start: a Java that
    // cannot find its class (seen once, on a phone's Java 17) is most likely damaged.
    static MAIN: LazyLock<Regex> = LazyLock::new(|| {
        re(
            r"Error: Could not find or load main class (\S+)|java\.lang\.ClassNotFoundException: (to\.fenek\.compat\.Agent)\b",
        )
    });
    // A module is not among the jars of its layer. The game's own layer: a jar the
    // launcher gave is unreadable for that Java (the phone's LWJGL with a module
    // description for Java 25 under Forge 1.20.1's Java 17, fixed in 1.2.1). A layer
    // ModLauncher builds holds the mods and the libraries inside them, so there a mod
    // brought a library without what that one needs, and no repair helps.
    static MODULE: LazyLock<Regex> = LazyLock::new(|| {
        re(
            r"java\.lang\.module\.FindException: Module ([A-Za-z][\w.]{0,80}) not found(?:, required by ([A-Za-z][\w.]{0,80}))?",
        )
    });
    static MODS_LAYER: LazyLock<Regex> =
        LazyLock::new(|| re(r"cpw\.mods\.modlauncher\.ModuleLayerHandler\.buildLayer"));
    // Java's own class cut short: a file of the Java that came with the launcher is
    // damaged, which a repair puts back. Seen on Windows with Java 8 and Minecraft 1.3.
    static TRUNCATED: LazyLock<Regex> =
        LazyLock::new(|| re(r"java\.lang\.ClassFormatError: Truncated class file"));
    static OWN_CLASS: LazyLock<Regex> =
        LazyLock::new(|| re(r"^\s*at java\.lang\.ClassLoader\.findBootstrapClass\("));
    let damaged = cx
        .lines
        .windows(2)
        .find(|pair| TRUNCATED.is_match(&pair[0]) && OWN_CLASS.is_match(&pair[1]));
    if let Some(pair) = damaged {
        let mut d = diagnosis(
            CrashKind::BrokenInstallation,
            &[("area", "java_class".to_owned())],
            pair.to_vec(),
        );
        d.actions = vec![CrashAction::Repair];
        return Some(d);
    }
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
    if let Some((line, c)) = cx.find(&MODULE) {
        if cx.find(&MODS_LAYER).is_some() {
            let mut d = diagnosis(
                CrashKind::ModFailedToLoad,
                &[
                    ("module", c[1].to_owned()),
                    (
                        "requiredBy",
                        c.get(2).map_or_else(String::new, |m| m.as_str().to_owned()),
                    ),
                ],
                vec![line],
            );
            d.actions = vec![CrashAction::OpenMods];
            return Some(d);
        }
        let mut d = diagnosis(
            CrashKind::BrokenInstallation,
            &[("module", c[1].to_owned())],
            vec![line],
        );
        d.actions = vec![CrashAction::Repair];
        return Some(d);
    }
    if let Some((line, c)) = cx.find(&MAIN) {
        let file = c.get(1).or_else(|| c.get(2));
        let mut d = diagnosis(
            CrashKind::BrokenInstallation,
            &[(
                "file",
                file.map_or_else(String::new, |f| f.as_str().to_owned()),
            )],
            vec![line],
        );
        d.actions = vec![CrashAction::Repair];
        return Some(d);
    }
    None
}

fn java_version(cx: &Context) -> Option<CoreDiagnosis> {
    static OLD: LazyLock<Regex> = LazyLock::new(|| {
        re(
            r"class file version (\d+)(?:\.\d+)?\), this version of the Java Runtime only recognizes class file versions up to (\d+)",
        )
    });
    static NEW: LazyLock<Regex> =
        LazyLock::new(|| re(r"Unsupported class file major version (\d+)"));
    static NEW_LOADER: LazyLock<Regex> = LazyLock::new(|| {
        re(
            r"cannot be cast to (?:class )?java\.net\.URLClassLoader|(?:^|[^A-Za-z0-9_/])jdk/nashorn|NoSuchFieldException: ucp|module java\.base does not .?opens java\.(?:lang|util)",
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

/// Whether a crash report's description (lower case) is about reading a world.
fn of_a_world(description: &str) -> bool {
    ["nbt", "level.dat", "loading world", "reading chunk"]
        .iter()
        .any(|w| description.contains(w))
}

/// Whether the cut-short stream of `lines[at]` was no archive: its stack trace is there and
/// reads no zip or jar. The game reads worlds, players and saved data so, and names no file.
fn of_other_data(lines: &[String], at: usize) -> bool {
    static STREAM: LazyLock<Regex> =
        LazyLock::new(|| re(r"(?i:unexpected end of ZLIB input stream)"));
    static ARCHIVE: LazyLock<Regex> =
        LazyLock::new(|| re(r"\bjava\.util\.(?:zip\.Zip|jar\.)|zipfs|ZipFileSystem|JarFile"));
    if !STREAM.is_match(&lines[at]) {
        return false;
    }
    let mut frames = lines[at + 1..]
        .iter()
        .map(|l| l.trim_start())
        .take_while(|l| l.starts_with("at "))
        .peekable();
    frames.peek().is_some() && !frames.any(|l| ARCHIVE.is_match(l))
}

fn corrupt_files(cx: &Context) -> Option<CoreDiagnosis> {
    static ZIP: LazyLock<Regex> = LazyLock::new(|| {
        re(
            r"(?:ZipException: |^\s*)(zip END header not found|invalid LOC header|invalid CEN header|zip file is empty|invalid END header|invalid stored block lengths|invalid code lengths set|unexpected end of ZLIB input stream)|SHA1 digest error for (\S+)|Invalid signature file digest|Error reading mod|error in opening zip file|Broken zip file: |Failed to read as a zip: |Failed to read \S+ as a zip file|Found a zero byte file|File \S+ is not a jar file|(?i:unexpected end of ZLIB input stream)",
        )
    });
    static JAR: LazyLock<Regex> = LazyLock::new(|| re(r"([^\s\[\]'\x22]+\.jar)"));
    // A world's file cut short (a power cut, a full disk) reads the same: the report's
    // description tells it apart, and `crash_report` names it.
    if cx
        .report
        .iter()
        .find_map(|l| l.trim().strip_prefix("Description: "))
        .is_some_and(|d| of_a_world(&d.to_lowercase()))
    {
        return None;
    }
    let line = cx
        .lines
        .iter()
        .enumerate()
        .find(|(at, l)| ZIP.is_match(l) && !of_other_data(&cx.lines, *at))
        .map(|(_, l)| l.clone())?;
    let path = cx
        .lines
        .iter()
        .filter(|l| {
            ZIP.is_match(l) || l.contains("Error analyzing") || l.contains("zero byte")
            // Forge for 1.12.2 and older: "Unable to read the jar file x.jar - ignoring", or
            // "problem reading the entry … in the jar x.jar - probably a corrupt zip". The
            // second it also says of every whole jar with classes for a newer Java, such as
            // a phone's LWJGL.
            || l.contains("Unable to read the jar file")
            || (l.contains("probably a corrupt zip")
                && !l.contains("module-info.class")
                && !l.contains("META-INF/versions/"))
        })
        .find_map(|l| JAR.captures(l).map(|c| c[1].to_owned()));
    // Forge's two lines name a mod without its folder.
    let by_forge = path.as_deref().is_some_and(|p| {
        !p.contains(['/', '\\'])
            && cx.lines.iter().any(|l| {
                l.contains(p)
                    && (l.contains("Unable to read the jar file")
                        || l.contains("probably a corrupt zip"))
            })
    });
    // NeoForge names no file when a jar breaks its scan of the mods folder.
    let in_mods = path.as_deref().is_some_and(|p| {
        p.contains("/mods/")
            || p.contains("\\mods\\")
            || p.starts_with("mods")
            || p.starts_with("<mods>")
    }) || by_forge
        || (path.is_none()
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
        // A loader missing altogether: the mod is another loader's, as this one
        // would give itself.
        _ if missing && loader_name(&dependency).is_some() => CrashKind::ModForOtherLoader,
        "fabricloader" | "fabric-loader" | "fabric loader" | "quilt_loader" | "quilt loader"
        | "forge" | "minecraft forge" | "neoforge" | "fml" | "javafml" | "lowcodefml" => {
            CrashKind::LoaderTooOld
        }
        _ if missing => CrashKind::MissingDependency,
        _ => CrashKind::WrongDependencyVersion,
    }
}

/// The loader a dependency ID or name stands for, by the name players know.
fn loader_name(dependency: &str) -> Option<&'static str> {
    match dependency.to_lowercase().as_str() {
        "fabricloader" | "fabric-loader" | "fabric loader" => Some("Fabric"),
        "quilt_loader" | "quilt loader" => Some("Quilt"),
        "forge" | "minecraft forge" => Some("Forge"),
        "neoforge" => Some("NeoForge"),
        _ => None,
    }
}

/// A mod that needs a loader that is not there is made for that loader: said as
/// the file check says it, by the mod's name, with no requirement to meet.
fn as_other_loader(d: &mut CoreDiagnosis) {
    let Some(loader) = d.details.get("dependencyId").and_then(|id| loader_name(id)) else {
        return;
    };
    let name = d
        .details
        .get("mod")
        .or_else(|| d.details.get("modId"))
        .cloned()
        .unwrap_or_default();
    for key in ["dependency", "dependencyId", "required", "found", "count"] {
        d.details.remove(key);
    }
    d.details.insert("loader".to_owned(), loader.to_owned());
    if !name.is_empty() {
        d.details.insert("file".to_owned(), name);
    }
    d.actions.retain(|a| *a != CrashAction::LoaderSettings);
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

fn loader_dependencies(cx: &Context) -> Option<CoreDiagnosis> {
    // Fabric's `resolution.depends.*` messages. The other mod is "'Fabric API'
    // (fabric-api)" when some version of it is present, and only its ID
    // ("fabric-api") when it is missing; the version is a phrase such as
    // "version 1.2 or later", "any version before 2" or "any 1.x version". A name may hold
    // an apostrophe itself ("Mod 'Reese's Sodium Options'").
    static FABRIC: LazyLock<Regex> = LazyLock::new(|| {
        re(
            r"Mod '(.+?)' \(([^)]+)\) (\S+) requires (.+?) of (?:(?:mod )?'(.+?)' \(([^)]+)\)|([^\s,']+)), (?:which is missing|but only the wrong versions? (?:is|are) present: (.+?)|(which is disabled for this environment|which can't be loaded due to other constraints)[^!]*)!",
        )
    });
    static FABRIC_BREAKS: LazyLock<Regex> = LazyLock::new(|| {
        re(
            r"Mod '(.+?)' \(([^)]+)\) (\S+) is incompatible with (.+?) of (?:(?:mod )?'(.+?)' \(([^)]+)\)|([^\s,']+))",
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
    // Forge for 1.12.2 and older starts a mod's Mixin through its tweaker and has no Mixin
    // of its own: without the mod that brings it, the game ends before any mod loads. The
    // output names each file that asked for it, and the game's version.
    static NO_MIXIN: LazyLock<Regex> = LazyLock::new(|| {
        re(r"ClassNotFoundException: org\.spongepowered\.asm\.launch\.MixinTweaker\b")
    });
    static ASKS_MIXIN: LazyLock<Regex> = LazyLock::new(|| {
        re(r"Loading tweaker org\.spongepowered\.asm\.launch\.MixinTweaker from (.+?\.jar)\s*$")
    });
    static FML_1_7: LazyLock<Regex> =
        LazyLock::new(|| re(r"Forge Mod Loader version \S+ for Minecraft 1\.7\.10 "));
    static LEGACY_DUPLICATE: LazyLock<Regex> =
        LazyLock::new(|| re(r"Found a duplicate mod (\S+) at \[(.+?)\]?\s*$"));
    static LANGUAGE: LazyLock<Regex> = LazyLock::new(|| {
        re(r"(?:Mod file (\S+) )?needs language provider (\w+):(\S+) or above to load")
    });
    // Forge and NeoForge 1.17+ load each mod as a Java module; two mods that hold the
    // same package (a mod and its other edition, such as Xaero's Minimap and its
    // Fair-Play edition) stop the game before any mod loads. The modules are the mods'
    // IDs.
    static SPLIT_PACKAGE: LazyLock<Regex> = LazyLock::new(|| {
        re(
            r"Modules (\S+) and (\S+) export package \S+ to module \S+|Module \S+ reads package \S+ from both (\S+) and (\S+)|Package \S+ in both module (\S+) and module (\S+)",
        )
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
    if let Some((line, _)) = cx.find(&NO_MIXIN)
        && let Some((asks, c)) = cx.find(&ASKS_MIXIN)
    {
        let (name, id) = if cx.find(&FML_1_7).is_some() {
            ("UniMixins", "unimixins")
        } else {
            ("MixinBooter", "mixinbooter")
        };
        let mut d = diagnosis(
            CrashKind::MissingDependency,
            &[
                ("mod", file_name(&c[1])),
                ("dependency", name.to_owned()),
                ("dependencyId", id.to_owned()),
            ],
            vec![asks, line],
        );
        d.actions = vec![CrashAction::OpenMods];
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
    if let Some((line, c)) = cx.find(&SPLIT_PACKAGE) {
        let mut first = c
            .get(1)
            .or(c.get(3))
            .or(c.get(5))
            .map_or("", |m| m.as_str());
        let mut second = c
            .get(2)
            .or(c.get(4))
            .or(c.get(6))
            .map_or("", |m| m.as_str());
        // The second one is the one a button turns off: of a mod and its edition
        // ("xaerominimap", "xaerominimapfair"), the edition, whichever order the log has.
        if first.starts_with(second) {
            std::mem::swap(&mut first, &mut second);
        }
        let mut d = diagnosis(
            CrashKind::IncompatibleMods,
            &[
                ("mod", first.to_owned()),
                ("dependency", second.to_owned()),
                ("dependencyId", first.to_owned()),
                ("modId", second.to_owned()),
            ],
            vec![line],
        );
        d.actions = vec![CrashAction::OpenMods];
        return Some(d);
    }
    None
}

/// Most files [`listed_files`] names, and its most characters: the note shows a few, and
/// a log that lists thousands must not make every stored cause large.
const MAX_LISTED_FILES: usize = 10;
const MAX_LISTED_CHARS: usize = 300;

/// Quilt lists the files below its line, as "- <mods>/a.jar": the first few.
fn listed_files(cx: &Context, after: &str) -> String {
    let Some(start) = cx.lines.iter().position(|l| l == after) else {
        return String::new();
    };
    let mut listed = String::new();
    for name in cx.lines[start + 1..]
        .iter()
        .map(|l| l.trim())
        .take_while(|l| l.starts_with("- ") && l.ends_with(".jar"))
        .take(MAX_LISTED_FILES)
        .map(file_name)
    {
        let sep = if listed.is_empty() { "" } else { ", " };
        if listed.chars().count() + sep.len() + name.chars().count() > MAX_LISTED_CHARS {
            break;
        }
        listed.push_str(sep);
        listed.push_str(&name);
    }
    listed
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

/// Non-fatal resource or data-pack JSON warnings that Minecraft skips and continues past.
fn is_benign_json_warning(line: &str) -> bool {
    line.contains("Skipped language file:")
        || line.contains("Couldn't parse data file")
        || line.contains("Parsing error loading recipe")
        || line.contains("Parsing error loading loot table")
        || line.contains("Parsing error loading custom advancement")
}

fn config(cx: &Context) -> Option<CoreDiagnosis> {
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
    // When the game wrote a crash report, its fatal exception lives there: an earlier
    // caught config or JSON parse warning in stdout must not hide it.
    let search_lines: &[String] = if cx.report.is_empty() {
        &cx.lines
    } else {
        &cx.report
    };
    let file = search_lines
        .iter()
        .find_map(|line| FILE.captures(line).map(|c| (line.clone(), c)));
    let parse = search_lines.iter().find_map(|line| {
        if is_benign_json_warning(line) {
            return None;
        }
        PARSE.captures(line).map(|c| (line.clone(), c))
    });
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

/// The mod in a mixin config's name without its ending. A mod with several configs names
/// their part after its own ID (`somemod.client`), and some write the ID as a Java package
/// (`com.example.somemod`): the last word that is no such part.
fn mixin_config_mod(name: &str) -> &str {
    const PARTS: &[&str] = &[
        "client", "server", "common", "main", "core", "compat", "early", "late", "plugin",
        "fabric", "forge", "neoforge", "quilt", "mixin", "mixins",
    ];
    if name.split('.').any(|part| part == OUR_MOD) {
        return OUR_MOD;
    }
    name.rsplit('.')
        .find(|part| !part.is_empty() && !PARTS.contains(part))
        .unwrap_or(name)
}

fn mods_at_runtime(cx: &Context) -> Option<CoreDiagnosis> {
    static MIXIN: LazyLock<Regex> = LazyLock::new(|| {
        re(
            r"Mixin apply (?:for mod (\S+) )?failed|MixinApplyError|MixinTransformerError|InvalidInjectionException|InvalidMixinException|MixinPrepareError|MixinInitialisationError|Error initialising mixin config|Critical injection failure",
        )
    });
    // A line that names the mod outright.
    static MIXIN_MOD: LazyLock<Regex> = LazyLock::new(|| {
        re(r"Mixin apply for mod ([A-Za-z0-9_.-]+) failed|from mod ([A-Za-z0-9_.-]+)(?:->|\])")
    });
    // Else the mixin config's name, but only on a line of the failure: the log
    // lists every mod's config at startup ("Mixin config x.mixins.json from jar").
    static MIXIN_CONFIG: LazyLock<Regex> = LazyLock::new(|| {
        re(r"([A-Za-z0-9_.-]{1,128})\.mixins?\.json|mixins\.([A-Za-z0-9_.-]{1,128})\.json")
    });
    static ENTRYPOINT: LazyLock<Regex> = LazyLock::new(|| {
        re(
            r"Could not execute entrypoint stage '(\w+)' due to errors, provided by '([^']+)'|Failed to create mod instance\. ModID: ([^\s,]+)|(?:^|\s)(\S+) \((\S+)\) has failed to load correctly|Mod (\S+) has failed to load correctly|Caught exception from (.+?) \((\S+)\)|Failed to read (?:classTweaker|accessWidener) file from mod (\S+)",
        )
    });
    // OptiFine's own "(Reflector) Class not present" lines come in every run and name
    // no failure.
    static OPTIFINE: LazyLock<Regex> = LazyLock::new(|| {
        re(
            r"(?i)optifine.*(NoSuchMethodError|NoSuchFieldError|invalid services|incompatible|not compatible)|(NoSuchMethodError|NoSuchFieldError|invalid services).*optifine",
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
                    .map(|name| mixin_config_mod(&name).to_owned())
            });
        let mut d = diagnosis(
            CrashKind::MixinFailed,
            &[("modId", source.unwrap_or_default())],
            vec![line],
        );
        d.actions = vec![CrashAction::OpenMods];
        return Some(d);
    }
    if let Some(d) = forge_without_constructor_context(cx) {
        return Some(d);
    }
    if let Some((line, c)) = cx.find(&ENTRYPOINT) {
        let mod_id = [2, 3, 5, 6, 8, 9]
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
pub fn heap_options(options: &[String]) -> (Vec<&str>, Option<u32>) {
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
fn memory_set_by_options(d: &mut CoreDiagnosis, cx: &Context, options: &[String]) {
    let (shown, max) = heap_options(options);
    let applies = match d.kind {
        CrashKind::HeapUnavailable => !shown.is_empty(),
        // Only a maximum from the options explains running out.
        CrashKind::OutOfMemory => max.is_some(),
        CrashKind::NotResponding => max.is_some() && !cx.loading,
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
        } else if d.kind == CrashKind::NotResponding {
            d.details.remove("suggested");
            // Enough memory already: nothing to change there.
            if cx.recommended_heap_mib.is_none_or(|r| r <= max) {
                d.actions.clear();
                return;
            }
        }
    }
    d.actions = vec![CrashAction::JavaSettings];
}

/// The installation's recommendation when it is more, else 2 GiB more.
fn suggested_heap(cx: &Context) -> u32 {
    cx.recommended_heap_mib
        .filter(|r| *r > cx.max_heap_mib)
        .unwrap_or(cx.max_heap_mib.saturating_add(2048))
}

fn memory(cx: &Context) -> Option<CoreDiagnosis> {
    // A modpack's memory check (Prominence II): "You have allocated less
    // memory( 1024 MB) than the recommended minimum for this pack: 4096 MB."
    static PACK: LazyLock<Regex> = LazyLock::new(|| {
        re(
            r"(?i)allocated (?:less|not enough) memory\s*\(\s*(\d+)\s*MB\s*\)\s*than the (?:recommended )?minimum[^:]*:\s*(\d+)\s*MB",
        )
    });
    // Pre-launch modpack RAM checks that report insufficient heap without
    // printing a numeric MB threshold (e.g. ArdaCraft's `ardasettings` mod).
    static PACK_UNSPECIFIED: LazyLock<Regex> =
        LazyLock::new(|| re(r"(?i)RAM allocated is not sufficient to run\b"));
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
    if let Some((line, _)) = cx.find(&PACK_UNSPECIFIED) {
        let required = suggested_heap(cx);
        let mut d = diagnosis(
            CrashKind::PackNeedsMemory,
            &[
                ("memory", cx.max_heap_mib.to_string()),
                ("required", required.to_string()),
            ],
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
    // LWJGL's own allocation outside the Java heap: the error carries no message, its first
    // frame does (WaterMedia in a big pack on a phone, seen as "a mod failed to load").
    // Forge names the module before the class (MC-BOOTSTRAP/org.lwjgl@3.3.1+7/).
    static BARE: LazyLock<Regex> =
        LazyLock::new(|| re(r"java\.lang\.OutOfMemoryError(?:: null)?\s*$"));
    static LWJGL: LazyLock<Regex> =
        LazyLock::new(|| re(r"^\s*at (?:\S+/)?org\.lwjgl\.system\.MemoryUtil\."));
    let lwjgl = cx.lines.iter().enumerate().find(|(at, line)| {
        BARE.is_match(line)
            && cx.lines[at + 1..]
                .iter()
                .take(2)
                .any(|frame| LWJGL.is_match(frame))
    });
    let native = cx
        .find(&NATIVE)
        .map(|(line, _)| line)
        .or_else(|| lwjgl.map(|(_, line)| line.clone()));
    if let Some(line) = native {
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
fn no_window(cx: &Context, line: String, error: String) -> CoreDiagnosis {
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
fn ran_on(cx: &Context) -> Option<GraphicsBackend> {
    static FORCED: LazyLock<Regex> =
        LazyLock::new(|| re(r"Graphics backend forced to (opengl|vulkan) by launch argument"));
    static REPORT_BACKEND: LazyLock<Regex> =
        LazyLock::new(|| re(r"(?i)^\s*Graphics Backend:\s*(opengl|vulkan)\s*$"));
    if let Some((_, c)) = cx.find(&FORCED) {
        return GraphicsBackend::from_word(&c[1]);
    }
    if let Some(backend) = cx.lines.iter().find_map(|line| GraphicsBackend::seen(line)) {
        return Some(backend);
    }
    cx.report
        .iter()
        .find_map(|line| REPORT_BACKEND.captures(line))
        .and_then(|c| GraphicsBackend::from_word(&c[1]))
}

/// Whether the cause itself is Vulkan's, for a game that ended before it said what it draws
/// with: Vulkan's own error, a driver's file that serves only Vulkan, or the JVM's stack
/// inside Vulkan (NVIDIA has one file for both).
fn in_vulkan(cx: &Context, d: &CoreDiagnosis) -> bool {
    static DRIVER: LazyLock<Regex> =
        LazyLock::new(|| re(r"(?i)^(?:amdvlk|igvk|libvulkan|vulkan[-.]|libMoltenVK)"));
    static STACK: LazyLock<Regex> = LazyLock::new(|| {
        re(r"^[jJ]\s.*\b(?:org\.lwjgl\.vulkan\.VK|com\.mojang\.renderpearl\.backend\.vulkan\.)")
    });
    d.evidence.iter().any(|line| line.contains("VK_ERROR_"))
        || d.details
            .get("module")
            .is_some_and(|module| DRIVER.is_match(module))
        || (cx.jvm_error && cx.find(&STACK).is_some())
}

/// The line a phone's game screen writes when the player stops a start screen that
/// says the game is not responding, and the renderer it names.
fn start_screen_stopped(cx: &Context) -> Option<(String, String)> {
    static STOPPED: LazyLock<Regex> =
        LazyLock::new(|| re(r"^\[launcher\] start-screen-stop: renderer=([a-z0-9]{1,16}) "));
    cx.find(&STOPPED)
        .map(|(line, c)| (line.clone(), c[1].to_owned()))
}

/// The phone's game host loaded twice: the game's copy never gets the
/// screen's window, so the game starts and draws nothing.
fn second_game_host(cx: &Context) -> Option<String> {
    static SECOND: LazyLock<Regex> =
        LazyLock::new(|| re(r"^host: a second copy of the game host$"));
    cx.find(&SECOND).map(|(line, _)| line.clone())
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
fn gave_up(cx: &Context) -> Option<CoreDiagnosis> {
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

/// A shader of a resource pack, the player's (`file/Glow.zip`) or a server's.
static PACK_SHADER: LazyLock<Regex> =
    LazyLock::new(|| re(r"Couldn't compile (?:vertex|fragment) program \((?:file/|server[/,])"));

/// The mod whose shader of its own did not compile (1.17 to 1.21.1 name it `mod:shader`),
/// never the game or the loader: theirs say the card's OpenGL is too old. A resource pack's
/// shader has the pack before its name, and is no mod's.
fn shader_owner(line: &str) -> Option<&str> {
    static OWNED: LazyLock<Regex> = LazyLock::new(|| {
        re(
            r"Couldn't compile (?:vertex|fragment) program \([^()]{1,200}, ([a-z0-9_.-]{1,64}):[a-z0-9_./-]{1,200}\)",
        )
    });
    if PACK_SHADER.is_match(line) {
        return None;
    }
    let owner = OWNED.captures(line)?.get(1)?.as_str();
    (!matches!(owner, "minecraft" | "realms" | "forge" | "neoforge")).then_some(owner)
}

/// A mod's shader that ended the game: the phone's drawing layer or a card's driver refuses
/// what the mod wrote, while the game's own shaders compile. In a crash report only its own
/// lines count, since a game goes on after some such errors, and none when Java itself
/// crashed.
fn mod_shader(cx: &Context) -> Option<CoreDiagnosis> {
    if cx.jvm_error {
        return None;
    }
    let lines = if cx.report.is_empty() {
        &cx.lines
    } else {
        &cx.report
    };
    lines
        .iter()
        .filter(|line| line.contains("Invalid shaders/") && !line.contains("[CHAT]"))
        .find_map(|line| {
            let owner = shader_owner(line)?;
            let mut d = diagnosis(
                CrashKind::ModFailedToLoad,
                &[("modId", owner.to_owned())],
                vec![line.clone()],
            );
            d.actions = vec![CrashAction::OpenMods];
            Some(d)
        })
}

/// The lines at the end of a log that can say why the program ended itself.
const LAST_WORDS: usize = 5;

fn graphics(cx: &Context) -> Option<CoreDiagnosis> {
    static OPENGL: LazyLock<Regex> = LazyLock::new(|| {
        re(
            r"(?i)GLFW error (65542|65543|65544|65545)|driver does not appear to support OpenGL|Pixel format not accelerated|Couldn't set pixel format|(?:Failed to|Could not) choose (?:ARB )?pixel format|GLXBadFBConfig|WGL_ARB_create_context(?:_profile)? is unavailable|Failed to create the GLFW window|Could not create context|OpenGL 3\.2 (?:is )?(?:required|not supported)|NSGL: Failed to find a suitable pixel format|Unable to initialise OpenGL|GLFW error before init|No supported graphics backend was found|Couldn't find matching GLX visual|Storage qualifier not allowed in GLSL ES version 100|could not preload blit shader|Couldn't compile (?:vertex|fragment) program",
        )
    });
    static NO_GL_CAPS: LazyLock<Regex> =
        LazyLock::new(|| re(r"No GLCapabilities instance set for the current thread"));
    // 26.x on a card whose OpenGL makes no usable context: LWJGL ends the game while
    // the game's own OpenGL device is being made (a player's report, 2026-12-12).
    static NO_CONTEXT: LazyLock<Regex> = LazyLock::new(|| {
        re(r"No context is current or a function that is not available in the current context")
    });
    static MAKING_GL_DEVICE: LazyLock<Regex> = LazyLock::new(|| {
        re(r"renderpearl\.backend\.opengl\.(?:GlDevice\.<init>|GlBackend\.createDevice)")
    });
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
            // The library dyld refused (macOS), never the architecture it named.
            re(r#"([^/\s:'"(]+\.(?:dylib|jnilib))[^\n]*incompatible architecture \(have"#),
        ]
    });
    static VULKAN_LOADER_ERROR: LazyLock<Regex> =
        LazyLock::new(|| re(r"^\s*\[Vulkan Loader\] ERROR:.*\[VUID-"));
    static RIVATUNER: LazyLock<Regex> = LazyLock::new(|| re(r"RivaTuner Statistics Server"));
    // Not the card: Windows refused the full screen's resolution (a GLFW platform error,
    // the same number as a failed OpenGL context), and a shader a resource pack brings
    // that does not compile. Compatibility mode would only make either slower.
    static VIDEO_MODE: LazyLock<Regex> = LazyLock::new(|| re(r"Failed to set video mode"));
    static SHADER: LazyLock<Regex> =
        LazyLock::new(|| re(r"Couldn't compile (?:vertex|fragment) program"));
    static PACKS: LazyLock<Regex> = LazyLock::new(|| re(r"Reloading ResourceManager: .*\bfile/"));
    let packs = cx.find(&PACKS).is_some();
    if let Some(d) = mod_shader(cx) {
        return Some(d);
    }
    let opengl = cx.all(&OPENGL).find(|(line, _)| {
        !VIDEO_MODE.is_match(line)
            && !line.contains("[CHAT]")
            // Java itself crashed later: the game went on after the shader.
            && !(cx.jvm_error && SHADER.is_match(line))
            && !(packs && SHADER.is_match(line))
            && !PACK_SHADER.is_match(line)
            && shader_owner(line).is_none()
    });
    if let Some((line, c)) = opengl {
        let line = line.to_owned();
        let error = c.get(1).map_or_else(String::new, |m| m.as_str().to_owned());
        return Some(no_window(cx, line, error));
    }
    if let Some((line, _)) = cx.find(&NO_CONTEXT)
        && cx.find(&MAKING_GL_DEVICE).is_some()
    {
        return Some(no_window(cx, line, "No context is current".to_owned()));
    }
    if let Some((line, _)) = cx.find(&NO_GL_CAPS)
        && ran_on(cx) == Some(GraphicsBackend::Vulkan)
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
    // The Vulkan loader ends the program itself where the driver or an overlay's layer
    // hands it a bad object; it says so and aborts, with no report (a player's 26.4,
    // 2026-12-28). The same words earlier in a log are only a warning.
    if matches!(
        (cx.exit.code, cx.exit.signal),
        (Some(-1_073_740_791 | 134), _) | (_, Some(6))
    ) && let Some(line) = cx
        .lines
        .iter()
        .rev()
        .take(LAST_WORDS)
        .find(|line| VULKAN_LOADER_ERROR.is_match(line))
    {
        let mut d = diagnosis(
            CrashKind::GraphicsDriver,
            &[("module", "vulkan-1".to_owned()), ("vendor", String::new())],
            vec![line.clone()],
        );
        d.details.insert("backend".to_owned(), "vulkan".to_owned());
        return Some(d);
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
        // Vulkan's own loader comes with the graphics driver, not with the game: a
        // repair cannot bring it, the game on OpenGL runs without it.
        if is_vulkan_loader(&library) {
            let mut d = diagnosis(
                CrashKind::GraphicsDriver,
                &[("module", library), ("vendor", String::new())],
                vec![line],
            );
            d.details.insert("backend".to_owned(), "vulkan".to_owned());
            return Some(d);
        }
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

/// The Vulkan loader of Windows, Linux or macOS (MoltenVK), which the driver installs:
/// `vulkan-1.dll`, `libvulkan.so.1`, `libvulkan.1.dylib`, `libMoltenVK.dylib` or the bare
/// names LWJGL asks for; never a mod's library that only starts the same way.
fn is_vulkan_loader(library: &str) -> bool {
    let name = library.to_ascii_lowercase();
    let stem = name.strip_prefix("lib").unwrap_or(&name);
    let base = stem.split('.').next().unwrap_or(stem);
    matches!(base, "vulkan-1" | "vulkan" | "moltenvk")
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
fn mod_native_incompatible(cx: &Context) -> Option<CoreDiagnosis> {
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
            r"(?i)UnsatisfiedLinkError:[^\n]*/([^/\s:]+\.(?:dylib|jnilib)):[^\n]*mach-o file,\s*but is an incompatible architecture\s*\(have\s+'([^']+)',\s*need\s+'([^']+)'(?:\s+or\s+'[^']+')*\)",
        )
    });
    static PLATFORM_NATIVE: LazyLock<Regex> = LazyLock::new(|| {
        re(
            r"(?i)UnsatisfiedLinkError:[^\n]*[/\\]([^/\\\s:]+\.(?:dll|dylib|jnilib|so)):[^\n]*(?:\bWin32\b|wrong ELF class|cannot open shared object file|no suitable image found|incompatible architecture|invalid ELF header|can(?:no|')t load[^\n]*bit)",
        )
    });

    if let Some((line, c)) = cx.find_cause(&ANDROID_GLIBC) {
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

    if let Some((line, c)) = cx.find_cause(&ANDROID_ALIGN) {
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

    if let Some((line, c)) = cx.find_cause(&MACOS_ARCH) {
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

    if let Some((line, c)) = cx.find_cause(&PLATFORM_NATIVE) {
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
pub fn driver_vendor(module: &str) -> Option<&'static str> {
    static VENDORS: LazyLock<[(Regex, &'static str); 12]> = LazyLock::new(|| {
        [
            (
                // AMD…GLDriver, AMD…MTLDriver: an Intel Mac's AMD card.
                re(
                    r"(?i)^(atio6axx|atioglxx|atig6pxx|atiumd|amdxc|amdvlk|aticfx|amdocl)|^AMD\w*(GL|MTL)\w*Driver",
                ),
                "amd",
            ),
            (
                // igvk: Intel's Vulkan driver (26.x draws with Vulkan too).
                // AppleIntel…GLDriver, AppleIntel…MTLDriver: an Intel Mac's own graphics.
                re(
                    r"(?i)^(ig\w*icd(32|64)|igxelpicd|igdumd|igc\d*|igd\w*umd|igvk(32|64))|^AppleIntel\w*(GL|MTL)\w*Driver",
                ),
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
            // macOS: Apple silicon's driver (AGX), Apple's OpenGL over Metal and its
            // layers, and MoltenVK, the Vulkan over Metal that 26.x draws with.
            (
                re(
                    r"^(AGX\w*|AppleMetalOpenGLRenderer|GLEngine|libGL(Programmability|Image)?\.dylib|libGPUSupportMercury\.dylib|libMoltenVK\.dylib|IOGPU)\b",
                ),
                "apple",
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
                // `_mtk`: what MediaTek's phones with this chip call the same driver.
                re(
                    r"(?i)^(lib(EGL|GLES\w*)_(POWERVR|mtk)|libIMGegl|libsrv_um|libusc|libglslcompiler|vulkan\.powervr)",
                ),
                "powervr",
            ),
            (
                re(r"(?i)^(libGLES\w*_xclipse|vulkan\.samsung|libsgpu)"),
                "xclipse",
            ),
            (re(r"(?i)^libmobileglues"), "mobileglues"),
            (re(r"(?i)^libgl4es"), "gl4es"),
            // Windows' own OpenGL layer, which hands every call to the card's driver.
            (re(r"(?i)^opengl32\.dll$"), "windows"),
        ]
    });
    VENDORS
        .iter()
        .find(|(pattern, _)| pattern.is_match(module))
        .map(|(_, vendor)| *vendor)
}

fn native(cx: &Context) -> Option<CoreDiagnosis> {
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

/// Non-fatal desktop-library stderr messages emitted when Linux Landlock blocks
/// writes to `$HOME/.cache` or `$HOME/.config/pulse`: never the cause of a crash.
fn is_benign_access_warning(line: &str) -> bool {
    line.contains("dconf-CRITICAL")
        || line.contains("dconf-WARNING")
        || line.contains("for shader cache (Permission denied)")
        || line.contains("Failed to create secure directory (")
        || line.contains("Fontconfig error:")
        || line.contains("Fontconfig warning:")
}

/// A connection refused on the computer (Windows: a firewall or an antivirus blocking
/// Java, `SocketException: Permission denied: connect`), or Mojang's client library
/// failing to reach its services: the network, never a file the game may not touch.
fn is_network_refusal(line: &str) -> bool {
    line.contains("SocketException")
        || line.contains("ConnectException")
        || line.contains("MinecraftClientException")
        || line.contains("Permission denied: connect")
        || line.contains("Permission denied: getsockopt")
}

/// A library that lies on the disk and Windows would not let the game load: Smart App
/// Control, an administrator's rule, an antivirus. Java gives the file's path and then
/// Windows' own words, which come in the player's language, so the rule goes by the shape
/// of the line. Told apart are the refusals of another kind: a file for another processor
/// ("Win32" in every language, or Java's "Can't load … on a … platform"), one that lacks
/// another library, or one that failed as it started ("DLL" in every language).
fn refused_library(lines: &[String]) -> Option<CoreDiagnosis> {
    static REFUSED: LazyLock<Regex> = LazyLock::new(|| {
        re(r"UnsatisfiedLinkError: ((?:[A-Za-z]:|\\)\\[^\n]+?\.(?i:dll)): (\S[^\n]*)")
    });
    const OTHER_CAUSES: &[&str] = &[
        "Win32",
        "DLL",
        "Can't load",
        "Can't find dependent libraries",
        "specified procedure",
        "specified module",
    ];
    lines
        .iter()
        .filter(|line| !line.trim_start().starts_with("Suppressed:"))
        .find_map(|line| {
            let c = REFUSED.captures(line)?;
            (!OTHER_CAUSES.iter().any(|words| c[2].contains(words))).then(|| {
                diagnosis(
                    CrashKind::FileAccess,
                    &[("file", file_name(&c[1]))],
                    vec![line.clone()],
                )
            })
        })
}

/// [`refused_library`] in the crash report, where it ended the game: before the rules that
/// would call the library missing, or blame the mod that asked for it.
fn refused_library_in_report(cx: &Context) -> Option<CoreDiagnosis> {
    refused_library(&cx.report)
}

fn system(cx: &Context) -> Option<CoreDiagnosis> {
    static DISK: LazyLock<Regex> = LazyLock::new(|| {
        re(
            r"No space left on device|There is not enough space on the disk|not enough space on the disk",
        )
    });
    static ACCESS: LazyLock<Regex> = LazyLock::new(|| {
        re(
            // Paths may hold spaces ("Application Support"); macOS's sandbox refuses
            // with "Operation not permitted" (EPERM).
            r"AccessDeniedException: ([^\n]+?)(?: -> |\s*$)|FileSystemException: ([^\n]+?): (?:The process cannot access the file|Operation not permitted)|FileNotFoundException: ([^\n(]+?)\s*\((?:Permission denied|Operation not permitted)\)|being used by another process|Permission denied",
        )
    });
    if let Some((line, _)) = cx.find(&DISK) {
        return Some(diagnosis(CrashKind::DiskFull, &[], vec![line]));
    }
    // When the game wrote a crash report, its fatal exception lives there: an
    // earlier caught Permission denied warning in stdout/stderr must not hide it.
    let search_lines: &[String] = if cx.report.is_empty() {
        &cx.lines
    } else {
        &cx.report
    };
    if let Some(d) = refused_library(search_lines) {
        return Some(d);
    }
    let found = search_lines.iter().find_map(|line| {
        if is_benign_access_warning(line) || is_network_refusal(line) {
            return None;
        }
        ACCESS.captures(line).map(|c| (line.clone(), c))
    });
    if let Some((line, c)) = found {
        let path = c
            .get(1)
            .or(c.get(2))
            .or(c.get(3))
            .map(|m| m.as_str().trim());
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
fn crash_report(cx: &Context) -> Option<CoreDiagnosis> {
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
    } else if let Some(frame) = vulkan_failed(&cx.report) {
        lines.push(frame);
        let mut d = diagnosis(
            CrashKind::GraphicsDriver,
            &[("module", "Vulkan".to_owned()), ("vendor", String::new())],
            lines,
        );
        d.details.insert("backend".to_owned(), "vulkan".to_owned());
        d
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
    } else if of_a_world(&lower) {
        let mut d = diagnosis(CrashKind::WorldLoadFailed, &base, lines);
        d.actions = vec![CrashAction::Backups];
        d
    } else if let Some((frame, loader, version)) = loader_screen(&cx.report) {
        // Told apart by `area`, so the launcher says it is the loader's own bug.
        lines.push(frame);
        diagnosis(
            CrashKind::GameCrash,
            &[
                ("description", description),
                ("exception", evidence(&exception)),
                ("area", "loader_mod_list".to_owned()),
                ("loader", loader.to_owned()),
                ("version", version),
            ],
            lines,
        )
    } else {
        diagnosis(CrashKind::GameCrash, &base, lines)
    };
    d.actions.push(CrashAction::OpenCrashReports);
    Some(d)
}

/// The game's own Vulkan code at the top of an exception of the report: its frame. Or the
/// line on why the game loaded its files again, where the card's memory ran out then and
/// the game went on without its pictures ("atlas is not initialized", 26.4.1).
fn vulkan_failed(report: &[String]) -> Option<String> {
    if report
        .iter()
        .any(|l| l.contains("IllegalStateException: Tried to lookup sprite, but atlas is not"))
        && let Some(line) = report
            .iter()
            .find(|l| l.trim_start().starts_with("Recovery reason:") && l.contains("VK_ERROR_"))
    {
        return Some(evidence(line));
    }
    let mut lines = report
        .iter()
        .skip_while(|l| !l.starts_with("Description:"))
        .take_while(|l| !l.starts_with("A detailed walkthrough"));
    let mut top = true;
    lines.find_map(|line| {
        let Some(frame) = line.trim_start().strip_prefix("at ") else {
            top = true;
            return None;
        };
        let code = frame.rsplit('/').next().unwrap_or(frame);
        if frame.contains("java.base/") || code.starts_with("java.") || code.starts_with("jdk.") {
            return None;
        }
        (std::mem::take(&mut top)
            && frame
                .split(['/', '(', ' '])
                .any(|part| part.starts_with("com.mojang.renderpearl.backend.vulkan.")))
        .then(|| evidence(line))
    })
}

/// A Forge mod whose class takes the loader's context in its constructor, on a Forge from
/// before it passed one (1.20.1: since 47.3.10): "NoSuchMethodException: a.Mod.<init>()".
fn forge_without_constructor_context(cx: &Context) -> Option<CoreDiagnosis> {
    const SINCE: (u32, u32) = (3, 10);
    static FAILED: LazyLock<Regex> = LazyLock::new(|| {
        re(r"Failed to create mod instance\. ModID: ([^\s,]+), class ([A-Za-z0-9_.$]+)")
    });
    static FORGE: LazyLock<Regex> = LazyLock::new(|| {
        re(
            r"javafmllanguage[-@]1\.20\.1-(47\.([0-9]+)\.([0-9]+)).*FMLModContainer\.constructMod|FMLModContainer\.constructMod.*javafmllanguage[-@]1\.20\.1-(47\.([0-9]+)\.([0-9]+))",
        )
    });
    static NAME: LazyLock<Regex> =
        LazyLock::new(|| re(r"Failure message: (.+) \(([^\s()]+)\) has failed to load correctly"));
    let (_, forge) = cx.find(&FORGE)?;
    let part = |a: usize, b: usize| forge.get(a).or(forge.get(b)).map(|m| m.as_str());
    let found = part(1, 4)?.to_owned();
    if (part(2, 5)?.parse().ok()?, part(3, 6)?.parse().ok()?) >= SINCE {
        return None;
    }
    let (line, id) = cx.all(&FAILED).find_map(|(line, c)| {
        let missing = format!("NoSuchMethodException: {}.<init>()", &c[2]);
        cx.lines
            .iter()
            .any(|l| l.contains(&missing))
            .then(|| (line.to_owned(), c[1].to_owned()))
    })?;
    let name = cx
        .all(&NAME)
        .find(|(_, c)| c[2] == id)
        .map_or_else(|| id.clone(), |(_, c)| c[1].to_owned());
    let mut d = diagnosis(
        CrashKind::LoaderTooOld,
        &[
            ("mod", name),
            ("modId", id),
            ("dependency", "Forge".to_owned()),
            ("required", format!("47.{}.{}+", SINCE.0, SINCE.1)),
            ("found", found),
        ],
        vec![line],
    );
    d.actions = vec![CrashAction::OpenMods, CrashAction::LoaderSettings];
    Some(d)
}

/// The loader's own Mods list at the top of the crash: the first frames below the
/// exception, before any other code than Java's own. Its frame, the loader's name and
/// its version when the frame names it (`neoforge@21.9.16-beta`).
fn loader_screen(report: &[String]) -> Option<(String, &'static str, String)> {
    static SCREEN: LazyLock<Regex> = LazyLock::new(|| {
        re(r"\b(net\.neoforged\.neoforge|net\.minecraftforge)\.client\.gui\.ModListScreen\.")
    });
    static VERSION: LazyLock<Regex> =
        LazyLock::new(|| re(r"\b(?:neoforge|forge)@([0-9][0-9A-Za-z.+-]{0,40})/"));
    let frame = report
        .iter()
        .skip_while(|l| !l.starts_with("Description:"))
        .filter(|l| l.trim_start().starts_with("at "))
        .take_while(|l| !l.contains("net.minecraft.client.Minecraft."))
        .find(|l| !l.contains("java.base/"))?;
    let found = SCREEN.captures(frame)?;
    let loader = if &found[1] == "net.neoforged.neoforge" {
        "NeoForge"
    } else {
        "Forge"
    };
    let version = VERSION
        .captures(frame)
        .map(|c| c[1].to_owned())
        .unwrap_or_default();
    Some((evidence(frame), loader, version))
}

/// The message above the first unanswered console question.
fn console_question(cx: &Context) -> CoreDiagnosis {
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

/// Signed patterns compiled so far, by their text (None: it does not compile). The
/// bundled and the signed lists hold 64 patterns each at most; past `MAX_COMPILED` the
/// cache starts again, so patterns a newer list dropped do not stay forever.
static COMPILED: LazyLock<std::sync::Mutex<HashMap<String, Option<Regex>>>> =
    LazyLock::new(Default::default);
const MAX_COMPILED: usize = 256;

/// `pattern` compiled with a size limit (Rust's `regex` runs in linear time), once.
fn compiled(pattern: &str) -> Option<Regex> {
    let mut cache = COMPILED
        .lock()
        .unwrap_or_else(std::sync::PoisonError::into_inner);
    if let Some(found) = cache.get(pattern) {
        return found.clone();
    }
    let built = regex::RegexBuilder::new(pattern)
        .size_limit(256 * 1024)
        .dfa_size_limit(256 * 1024)
        .build()
        .ok();
    if cache.len() >= MAX_COMPILED {
        cache.clear();
    }
    cache.insert(pattern.to_owned(), built.clone());
    built
}

#[cfg(test)]
pub(crate) fn compiled_count() -> usize {
    COMPILED
        .lock()
        .unwrap_or_else(std::sync::PoisonError::into_inner)
        .len()
}

/// The causes a signed pattern may name only together with the mod's ID.
pub const SIGNED_MOD_KINDS: &[CrashKind] = &[CrashKind::ModFailedToLoad];

/// The causes a signed pattern may name only together with the IDs of both mods: the one
/// that asks and the one it lacks.
pub const SIGNED_NEEDS_KINDS: &[CrashKind] = &[
    CrashKind::MissingDependency,
    CrashKind::WrongDependencyVersion,
];

/// A mod's ID as the loaders write it. Whatever a log says beside a pattern reaches a
/// player only in this form.
fn is_mod_id(id: &str) -> bool {
    (2..=64).contains(&id.len())
        && id
            .bytes()
            .all(|b| b.is_ascii_lowercase() || b.is_ascii_digit() || b"_-.".contains(&b))
}

/// A version or a range of them (`>=1.2.3-beta.1`, `[4.15.0,)`, `1.21.x`), as a log or our
/// list names it. Each part begins with a number and a dot leads to one, so neither a
/// sentence nor an address passes.
fn is_version(version: &str) -> bool {
    let number = |part: &str| {
        let part = part.strip_prefix('v').unwrap_or(part);
        part.starts_with(|c: char| c.is_ascii_digit())
            && part
                .bytes()
                .all(|b| b.is_ascii_alphanumeric() || b"._-+*".contains(&b))
            && part.split('.').skip(1).all(|piece| {
                piece.starts_with(|c: char| c.is_ascii_digit()) || matches!(piece, "x" | "*")
            })
    };
    let mut parts = version
        .split([',', ' '])
        .map(|part| part.trim_matches(&['[', ']', '(', ')', '<', '>', '=', '~', '^'][..]))
        .filter(|part| !part.is_empty())
        .peekable();
    version.len() <= 64 && parts.peek().is_some() && parts.all(number)
}

/// The first signed pattern (`shared/crash-patterns.json`) a line matches, with
/// the cause it names: one of [`SIGNED_KINDS`], or one about a mod whose ID is known. A
/// line that names no sound ID is passed over for the next one that matches.
fn signed_patterns(cx: &Context, entries: &[CrashPattern]) -> Option<CoreDiagnosis> {
    entries.iter().find_map(|entry| {
        let kind = CrashKind::from_str_name(&entry.kind)?;
        let about_mod = SIGNED_MOD_KINDS.contains(&kind);
        let about_need = SIGNED_NEEDS_KINDS.contains(&kind);
        if !about_mod && !about_need && !SIGNED_KINDS.contains(&kind) {
            return None;
        }
        let pattern = compiled(&entry.pattern)?;
        if !about_mod && !about_need {
            let (line, _) = cx.find(&pattern)?;
            return Some(diagnosis(kind, &[], vec![line]));
        }
        cx.all(&pattern).find_map(|(line, found)| {
            let word = |given: &Option<String>, group: &str, ok: fn(&str) -> bool| {
                given
                    .as_deref()
                    .or_else(|| found.name(group).map(|m| m.as_str()))
                    .filter(|w| ok(w))
                    .map(str::to_owned)
            };
            let by = word(&entry.r#mod, "mod", is_mod_id)?;
            let mut details = vec![("modId", by.clone())];
            if about_need {
                let needs = word(&entry.needs, "needs", is_mod_id)?;
                details.push(("mod", by));
                details.push(("dependency", needs.clone()));
                details.push(("dependencyId", needs));
                let version = word(&entry.version, "version", is_version);
                details.push(("required", version.unwrap_or_default()));
            }
            let mut d = diagnosis(kind, &details, vec![line.to_owned()]);
            d.actions = vec![CrashAction::OpenMods];
            Some(d)
        })
    })
}

/// SIGBUS on the system the game ran on.
const SIGBUS: i32 = if cfg!(target_os = "macos") { 10 } else { 7 };
const BUS_EXIT: i32 = 128 + SIGBUS;

/// The game's own line that OpenGL is drawn over Direct3D 12 by Windows' basic driver.
/// A chat line that quotes it does not count.
fn is_basic_render(line: &str) -> bool {
    static BASIC: LazyLock<Regex> = LazyLock::new(|| {
        re(
            r"(?:RenderSystem|LoadingScreenRenderer|OpenGL Renderer|GL info): (?:OpenGL Renderer: |GL info: )?D3D12 \(Microsoft Basic Render Driver\)",
        )
    });
    BASIC.is_match(line) && !line.contains("[CHAT]")
}

/// What the exit code or signal alone says.
fn exit_status(cx: &Context) -> CoreDiagnosis {
    let code = cx.exit.code;
    let signal = cx.exit.signal;
    let details = [
        ("exitCode", code.map_or_else(String::new, |c| c.to_string())),
        ("signal", signal.map_or_else(String::new, |s| s.to_string())),
    ];
    let kind = match (code, signal) {
        (_, Some(9)) | (Some(137), None) => CrashKind::Killed,
        // -1073741510: Windows closed the program from outside (its console window was
        // closed, or the user signed out).
        (_, Some(15)) | (Some(143), None) | (Some(-1_073_741_510), _) => CrashKind::Terminated,
        (_, Some(6 | 11 | 4)) | (Some(132 | 134 | 139), None) => CrashKind::NativeCrash,
        // SIGBUS: 7 on Linux, 10 on macOS (where 10 is no user signal).
        (_, Some(SIGBUS)) | (Some(BUS_EXIT), None) => CrashKind::NativeCrash,
        // Windows status codes (as signed 32-bit exit codes).
        (
            Some(
                -1_073_741_819 | -1_073_740_791 | -1_073_741_571 | -1_073_740_940 | -1_073_741_676,
            ),
            _,
        ) => CrashKind::NativeCrash,
        (Some(-1_073_740_777), _) => CrashKind::Overlay,
        // 0xCFFFFFFF: a window that stopped responding, closed by the player or by Windows.
        (Some(-805_306_369), _) => CrashKind::NotResponding,
        (Some(-1_073_741_515 | -2_147_483_645), _) => CrashKind::BrokenInstallation,
        _ => CrashKind::Unknown,
    };
    // A Windows computer without its card's driver: Direct3D 12 there is drawn by the
    // processor, and that drawing is what fell (a player's 1.21.11, 2026-12-31). LLVMpipe
    // draws with the processor too, so nothing is lost by going on to it.
    if kind == CrashKind::NativeCrash
        && let Some(line) = cx.lines.iter().find(|line| is_basic_render(line))
    {
        return diagnosis(
            CrashKind::GraphicsDriver,
            &[("module", "d3d12".to_owned()), ("vendor", String::new())],
            vec![line.clone()],
        );
    }
    let mut d = diagnosis(kind, &details, Vec::new());
    match kind {
        CrashKind::Overlay => {
            d.details.insert("program".to_owned(), "D3DGear".to_owned());
        }
        // A large pack does not answer for minutes while it loads: more memory is no cure
        // for a player who did not wait.
        CrashKind::NotResponding if cx.loading => {
            d.details.insert("area".to_owned(), "loading".to_owned());
        }
        // Too little memory freezes a game too, so more is offered where the installation
        // has less than it should.
        CrashKind::NotResponding => {
            d.details
                .insert("memory".to_owned(), cx.max_heap_mib.to_string());
            if let Some(more) = cx.recommended_heap_mib.filter(|r| *r > cx.max_heap_mib) {
                d.details.insert("suggested".to_owned(), more.to_string());
                d.actions = vec![CrashAction::MemorySettings];
            }
        }
        CrashKind::Killed => d.actions = vec![CrashAction::MemorySettings],
        CrashKind::BrokenInstallation => d.actions = vec![CrashAction::Repair],
        _ => {}
    }
    d
}

/// Mods a crash report or stack trace points at.
fn suspects(cx: &Context) -> Vec<String> {
    suspects_in(cx.lines.iter().map(String::as_str))
}

/// The first `MAX_SUSPECTS` distinct mods the lines point at, in order. Stops reading
/// at the bound, so a log of many distinct names costs one pass at most.
fn suspects_in<'a>(lines: impl IntoIterator<Item = &'a str>) -> Vec<String> {
    // Forge and NeoForge: "Suspected Mods:" then "\tName (id), Version: 1.0".
    static LISTED: LazyLock<Regex> = LazyLock::new(|| {
        re(r"^\s*(?:Suspected Mods?:\s*)?(\S.*?) \(([a-z][a-z0-9_.-]*)\), Version: ")
    });
    static TRANSFORMER: LazyLock<Regex> =
        LazyLock::new(|| re(r"TRANSFORMER/([a-z][a-z0-9_.-]*)@[^/\s]+/"));
    let mut seen: HashSet<String> = HashSet::with_capacity(MAX_SUSPECTS);
    let mut found: Vec<String> = Vec::with_capacity(MAX_SUSPECTS);
    for line in lines {
        if found.len() >= MAX_SUSPECTS {
            break;
        }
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
            if !loader && seen.insert(id) {
                found.push(shown);
            }
        }
    }
    found
}

/// The skins mod's mod ID.
const OUR_MOD: &str = "fenekskins";

/// Whether our own code is in the failure: a stack frame of `to.fenek.*` (the skins
/// mod, its agents, the frames counter, the JVM helpers) or of a skins mod's Mixin
/// handler (`handler$…$fenekskins$…`), or the skins mod named as the mod that failed.
/// The skins mod in a list of loaded mods does not count: it is there in almost every
/// game. Nor does its Mixin config in a (Neo)Forge frame's note
/// (`{neoforge:mixin[APP:fenekskins.mixins.json:…]}`): that lists every Mixin applied
/// to the frame's class, so it sits on `Minecraft.run` in every crash of those games.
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

fn ours(cx: &Context, d: &CoreDiagnosis) -> bool {
    let framed = cx.lines.iter().any(|line| {
        let line = line.trim_start();
        let frame = line.starts_with("at ") || line.starts_with("Caused by:");
        frame && (mentions_our_package(line) || line.contains(&format!("${OUR_MOD}$")))
    });
    let named = ["modId", "mod"]
        .iter()
        .any(|k| d.details.get(*k).is_some_and(|v| v == OUR_MOD))
        || d.suspects
            .iter()
            .any(|s| s.ends_with(&format!("({OUR_MOD})")));
    framed || named
}

/// How far down the throwing trace our frame still counts as what threw: the game's own
/// drawing calls stand above it.
const FAULT_FRAMES: usize = 12;

/// How many lines the game may still print after the trace that ended it, with no report.
const FAULT_TAIL: usize = 40;

/// Whether the skins mod itself ended the game: it is the mod that failed to load, or the
/// first mod's code in the trace that did it is ours. [`ours`] is wider: our frame anywhere
/// in the log, also far under another mod's. The guard and the probe stand around other
/// mods' code, so their frames are passed by.
fn skins_fault(cx: &Context, d: &CoreDiagnosis) -> Option<SkinsFault> {
    if d.details.get("modId").is_some_and(|id| id == OUR_MOD) {
        return Some(SkinsFault::Mod);
    }
    // Memory, the graphics card, a full disk and the like have a cause and a cure of their
    // own, whoever's code they stopped.
    if !matches!(
        d.kind,
        CrashKind::GameCrash
            | CrashKind::Unknown
            | CrashKind::MixinFailed
            | CrashKind::ModFailedToLoad
            | CrashKind::TickingEntity
            | CrashKind::TickingBlockEntity
    ) {
        return None;
    }
    // The trace that did it: a crash report's own, without its "-- Head --" and the other
    // parts, else the last one the game printed. Its last cause is the one that threw.
    let trace: &[String] = if cx.report.is_empty() {
        &cx.lines
    } else {
        let end = cx
            .report
            .iter()
            .position(|l| l.starts_with("-- ") || l.starts_with("A detailed walkthrough"))
            .unwrap_or(cx.report.len());
        &cx.report[..end]
    };
    let is_frame = |line: &String| line.trim_start().starts_with("at ");
    let last = trace.iter().rposition(is_frame)?;
    // An error the game wrote long before its end was caught, and the game went on.
    if cx.report.is_empty() && trace.len() - last > FAULT_TAIL {
        return None;
    }
    let first = trace[..last]
        .iter()
        .rposition(|line| !is_frame(line))
        .map_or(0, |i| i + 1);
    for frame in trace[first..=last].iter().take(FAULT_FRAMES) {
        // Without the note of the Mixins applied to the class.
        let frame = frame.split(" {").next().unwrap_or(frame);
        let handler = frame.contains(&format!("${OUR_MOD}$"));
        if handler || frame.contains("to.fenek.skins.") {
            if of_the_guard(frame)
                || frame.contains("to.fenek.skins.probe.")
                || frame.contains(&format!("${OUR_MOD}$guard"))
            {
                continue;
            }
            let looks = ["GlowLayer", "DecorLayer", "WavyCape", "CapeLayer"]
                .iter()
                .any(|class| frame.contains(class));
            return Some(if looks {
                SkinsFault::Looks
            } else {
                SkinsFault::Mod
            });
        }
        if !of_the_game(frame) {
            return None;
        }
    }
    None
}

/// A frame of the guard's own classes, which several packages of ours hold: `GuardHooks`,
/// `TickableGuard`, `GuardSwaps`, `GuardGame`, and the guard itself.
fn of_the_guard(frame: &str) -> bool {
    frame
        .split_once("to.fenek.skins.")
        .and_then(|(_, code)| code.split('.').nth(1))
        .is_some_and(|class| class.starts_with("Guard") || class.starts_with("TickableGuard"))
}

/// A frame of the game, its loader, its libraries or Java, and not of a mod's handler merged
/// into a class of theirs (`handler$abc000$somemod$draw`).
fn of_the_game(frame: &str) -> bool {
    const THEIRS: &[&str] = &[
        "java.",
        "javax.",
        "jdk.",
        "sun.",
        "com.sun.",
        "net.minecraft.",
        "com.mojang.",
        "org.lwjgl.",
        "org.joml.",
        "io.netty.",
        "it.unimi.dsi.",
        "com.google.",
        "net.fabricmc.",
        "net.minecraftforge.",
        "net.neoforged.",
        "org.spongepowered.",
        "com.llamalad7.mixinextras.",
        "cpw.mods.",
    ];
    let code = frame.trim_start().trim_start_matches("at ");
    let code = code.split('(').next().unwrap_or(code);
    // A module or a class loader before the class: `java.base/`, `knot//`, `TRANSFORMER/x@1/`.
    let code = code.rsplit('/').next().unwrap_or(code);
    let method = code.rsplit('.').next().unwrap_or(code);
    // Before 1.17 the game's obfuscated classes have no package.
    (THEIRS.iter().any(|p| code.starts_with(p)) || code.matches('.').count() == 1)
        && ![
            "handler$",
            "redirect$",
            "wrapOperation$",
            "modify$",
            "modifyExpressionValue$",
            "modifyReturnValue$",
            "modifyReceiver$",
            "wrapMethod$",
            "localvar$",
            "args$",
            "constant$",
            "wrapWithCondition$",
        ]
        .iter()
        .any(|merged| method.starts_with(merged))
}

/// Explains why a run ended, or `None` when it simply ended. A run that
/// exited with code 0 counts only when it wrote a crash report (Forge's mod
/// error screen ends that way when the player closes it), or printed a fatal
/// startup message (`gave_up`).
pub fn diagnose_with(input: &CrashInput<'_>, patterns: &[CrashPattern]) -> Option<CoreDiagnosis> {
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
        loading: input.loading,
    };
    // Without a crash report a broken settings file in the output may be one the game
    // caught and passed: what ended the game (memory, the driver) is asked first.
    let causes: [fn(&Context) -> Option<CoreDiagnosis>; 4] = if cx.report.is_empty() {
        [memory, graphics, native, config]
    } else {
        [config, memory, graphics, native]
    };
    let rules: [fn(&Context) -> Option<CoreDiagnosis>; 13] = [
        labymod_guard,
        jvm_setup,
        java_version,
        loader_dependencies,
        refused_library_in_report,
        corrupt_files,
        causes[0],
        causes[1],
        causes[2],
        causes[3],
        mods_at_runtime,
        system,
        crash_report,
    ];
    // A clean exit without a report still failed when the loader's error
    // screen was closed: Forge for 1.12.2 writes no report for it. Only the
    // loaders' own dependency messages count then, and the game's own words
    // that it could not start (`gave_up`).
    // An uncatchable external SIGKILL (Linux OOM-killer or `kill -9`) with no crash
    // report, JVM error file or pending console question cannot be caused by an earlier
    // caught warning in stdout; only an explicit OutOfMemoryError is more specific.
    let external_sigkill = !input.console_question
        && cx.report.is_empty()
        && !cx.jvm_error
        && matches!(
            (cx.exit.code, cx.exit.signal),
            (_, Some(9)) | (Some(137), None)
        );
    let found = if clean {
        let found = loader_dependencies(&cx)
            .filter(|d| d.kind != CrashKind::DuplicateMods || d.details.contains_key("modId"))
            .or_else(|| gave_up(&cx));
        Some(found?)
    } else if external_sigkill {
        memory(&cx).or_else(|| Some(exit_status(&cx)))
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
    ) && !d.details.contains_key("backend")
        && let Some(backend) =
            ran_on(&cx).or_else(|| in_vulkan(&cx, &d).then_some(GraphicsBackend::Vulkan))
    {
        d.details
            .insert("backend".to_owned(), backend.word().to_owned());
    }
    // A phone's start screen the player stopped once the game no longer answered: told
    // apart by what drew, so these do not share one signature with every exit nobody
    // explained.
    if d.kind == CrashKind::Unknown
        && let Some((line, renderer)) = start_screen_stopped(&cx)
    {
        d.details
            .insert("area".to_owned(), "start_screen".to_owned());
        d.details.insert("module".to_owned(), renderer);
        d.evidence.push(line);
    }
    // Whatever ended it, a game whose host loaded twice never had the screen: one
    // signature of its own, whichever renderer it ran on.
    if d.kind == CrashKind::Unknown
        && let Some(line) = second_game_host(&cx)
    {
        d.details
            .insert("area".to_owned(), "second_host".to_owned());
        d.details.insert("module".to_owned(), "gamehost".to_owned());
        d.evidence.push(line);
    }
    d.details.retain(|_, v| !v.is_empty());
    memory_set_by_options(&mut d, &cx, input.jvm_options);
    // A mod missing or too old: the catalog may have the one it needs.
    if d.kind == CrashKind::ModForOtherLoader && d.details.contains_key("dependencyId") {
        as_other_loader(&mut d);
    }
    // The catalog's version of a mod made for another loader takes its place.
    if d.kind == CrashKind::ModForOtherLoader && d.details.contains_key("modId") {
        d.actions.insert(0, CrashAction::UpdateMod);
    }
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
    d.skins_fault = if d.ours { skins_fault(&cx, &d) } else { None };
    d.signature = d.compute_signature();
    Some(d)
}

/// Parses an allocated max heap in MiB from a crash report's `Memory:` line or `-Xmx` flag.
fn infer_max_heap_mib(text: &str) -> u32 {
    static REPORT_MEM: LazyLock<Regex> =
        LazyLock::new(|| re(r"Memory:[^\n]*up to \d+ bytes \((\d+) MB\)"));
    static XMX: LazyLock<Regex> = LazyLock::new(|| re(r"-Xmx(\d{1,12})([kKmMgGtT]?)\b"));
    if let Some(c) = REPORT_MEM.captures(text)
        && let Ok(mib) = c[1].parse::<u32>()
        && mib > 0
    {
        return mib;
    }
    if let Some(c) = XMX.captures(text)
        && let Ok(n) = c[1].parse::<u64>()
    {
        let mib = match c[2].to_ascii_lowercase().as_str() {
            "k" => n / 1024,
            "m" => n,
            "g" => n.saturating_mul(1024),
            "t" => n.saturating_mul(1024 * 1024),
            _ => n / (1024 * 1024),
        };
        if mib > 0 {
            return u32::try_from(mib).unwrap_or(u32::MAX);
        }
    }
    0
}

/// Parses a launcher-reported exit code from the tail of a standalone log (Vanilla, Prism,
/// MultiMC, Modrinth, CurseForge).
fn infer_exit_code(text: &str) -> Option<i32> {
    static EXIT: LazyLock<Regex> = LazyLock::new(|| {
        re(r"(?i)(?:Process (?:exited|crashed|ended) with (?:exit ?)?code|Exit Code:)\s*(-?\d+)\b")
    });
    text.lines()
        .rev()
        .take(25)
        .find_map(|line| EXIT.captures(line)?.get(1)?.as_str().parse::<i32>().ok())
        .filter(|&code| code != 0)
}

/// Diagnoses a standalone log, crash report, or `hs_err_pid` file without launcher process
/// metadata, using the bundled `shared/crash-patterns.json`.
///
/// Returns `None` when the text shows no identifiable crash (for example, a normal
/// `latest.log` with no error or crash report).
pub fn diagnose_text(text: &str) -> Option<CoreDiagnosis> {
    diagnose_text_with(text, bundled_patterns())
}

/// Same as [`diagnose_text`], with an explicit pattern list.
pub fn diagnose_text_with(text: &str, patterns: &[CrashPattern]) -> Option<CoreDiagnosis> {
    let exit_code = infer_exit_code(text);
    let max_heap_mib = infer_max_heap_mib(text);

    // Split standalone or appended crash reports and hs_err_pid headers so `crash_report()`
    // and `native()` see the exact structured inputs they expect.
    let (output_slice, crash_report, jvm_error) =
        if let Some(pos) = text.find("---- Minecraft Crash Report ----") {
            (
                &text[..pos],
                Some(RunFile {
                    name: "crash-report.txt",
                    text: &text[pos..],
                }),
                None,
            )
        } else if text.contains("A fatal error has been detected by the Java Runtime Environment")
            && (text.trim_start().starts_with('#') || text.contains("Native frames:"))
        {
            (
                "",
                None,
                Some(RunFile {
                    name: "hs_err_pid.log",
                    text,
                }),
            )
        } else if text
            .lines()
            .take(20)
            .any(|l| l.starts_with("Description: "))
        {
            (
                "",
                Some(RunFile {
                    name: "crash-report.txt",
                    text,
                }),
                None,
            )
        } else {
            (text, None, None)
        };

    let output: Vec<String> = output_slice.lines().map(str::to_owned).collect();
    let input = CrashInput {
        exit: ExitInfo {
            code: exit_code,
            signal: None,
        },
        output: &output,
        crash_report,
        jvm_error,
        max_heap_mib,
        recommended_heap_mib: None,
        console_question: false,
        loading: false,
        jvm_options: &[],
        sandbox: None,
    };

    let mut d = diagnose_with(&input, patterns)?;
    // Without an exit code from a running process, `Unknown` with no evidence means the log
    // simply had no recognizable crash.
    if d.kind == CrashKind::Unknown && d.evidence.is_empty() && !d.details.contains_key("exitCode")
    {
        return None;
    }
    // If heap size was unknown in a pasted log, avoid misleading "0 MiB" numbers.
    if max_heap_mib == 0 && d.details.get("memory").is_some_and(|v| v == "0") {
        d.details.remove("memory");
        d.details.remove("suggested");
    }
    Some(d)
}

#[cfg(test)]
mod tests {
    use std::cell::Cell;

    use super::*;

    #[test]
    fn a_version_is_numbers_and_never_words_or_an_address() {
        for good in [
            "1.2.3",
            "v2",
            ">=1.2.3-beta.1+mc1.20.1",
            "[4.15.0,)",
            "[1.0, 2.0)",
            "1.21.x",
            "0.6.*",
            "21.1.0-rc1",
        ] {
            assert!(is_version(good), "{good}");
        }
        let long = "1".repeat(65);
        for bad in [
            "",
            ",)",
            "any",
            "1 (evil.com)",
            "1.evil.com",
            "1 or newer",
            "1/2",
            "<b>1",
            "1\n2",
            &long,
        ] {
            assert!(!is_version(bad), "{bad}");
        }
    }

    #[test]
    fn suspects_keep_order_skip_loaders_and_repeats() {
        let lines = [
            "Suspected Mods: Fake Mod (fakemod), Version: 1.0",
            "\tFake Mod (fakemod), Version: 1.0",
            "\tMinecraft (minecraft), Version: 1.21.1",
            "at TRANSFORMER/othermod@2.0/net.example.Other.run(Other.java:1)",
            "at TRANSFORMER/net.minecraftforge.forge@52.0/net.example.Forge.run(Forge.java:1)",
        ];
        assert_eq!(
            suspects_in(lines),
            vec!["Fake Mod (fakemod)".to_owned(), "othermod".to_owned()]
        );
    }

    #[test]
    fn suspects_stop_reading_at_their_bound() {
        // A hostile log of many distinct names: reading must stop once the bound is
        // reached, not run through (and compare against) every name.
        let lines: Vec<String> = (0..100_000)
            .map(|i| format!("\tFake Mod {i} (fakemod{i}), Version: 1.0"))
            .collect();
        let read = Cell::new(0usize);
        let found = suspects_in(lines.iter().map(|l| {
            read.set(read.get() + 1);
            l.as_str()
        }));
        assert_eq!(found.len(), MAX_SUSPECTS);
        assert_eq!(found[0], "Fake Mod 0 (fakemod0)");
        assert!(read.get() <= MAX_SUSPECTS + 1, "read {} lines", read.get());
    }
}
