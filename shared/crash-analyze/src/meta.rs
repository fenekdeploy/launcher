//! Metadata, log-level classification, and mod/plugin extraction from Minecraft logs.

use std::collections::BTreeSet;
use std::sync::LazyLock;

use regex::Regex;
use serde::{Deserialize, Serialize};

fn re(pattern: &str) -> Regex {
    Regex::new(pattern).expect("meta pattern")
}

/// Severity of a single log line (shared across viewer rendering, counts, and WASM).
#[derive(Clone, Copy, PartialEq, Eq, Debug, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum LogLevel {
    Plain,
    Warn,
    Error,
}

static THROWN: LazyLock<Regex> = LazyLock::new(|| {
    re(
        r"^(?:Exception in thread |(?:[a-z_][A-Za-z0-9_$]*\.)+[A-Z][A-Za-z0-9_$]*(?:Error|Exception|Throwable)(?::|$)|Suppressed: |\.\.\. \d+ (?:more|common frames omitted)$)",
    )
});

static FATAL: LazyLock<Regex> = LazyLock::new(|| {
    re(
        r"^(?:Error: |Error occurred during initialization of VM|Could not create the Java Virtual Machine|Invalid (?:initial|maximum) heap size|Unrecognized VM option|There is insufficient memory for the Java Runtime|# A fatal error has been detected|#  (?:EXCEPTION_[A-Z_]+|SIG[A-Z]+ |Internal Error|Out of Memory Error)|#@!@# Game crashed!|---- Minecraft Crash Report)",
    )
});

/// Classifies one line of a Minecraft / JVM / server log.
pub fn level(line: &str) -> LogLevel {
    let t = line.trim_start();
    if line.contains("/ERROR]")
        || THROWN.is_match(t)
        || FATAL.is_match(t)
        || line.contains("[SEVERE]")
        || line.contains("/FATAL]")
        || line.contains("[ERROR]")
        || line.contains(" ERROR ")
        || t.starts_with("Caused by:")
        || t.starts_with("at ") && line.starts_with(['\t', ' '])
        || (t.contains("Exception") && !t.contains("/INFO]") && !t.contains("/WARN]"))
    {
        LogLevel::Error
    } else if line.contains("/WARN]")
        || line.contains("[WARN]")
        || line.contains("[WARNING]")
        || line.contains(" WARN ")
    {
        LogLevel::Warn
    } else {
        LogLevel::Plain
    }
}

/// A line of the game's output without log4j's XML wrapping.
pub(crate) fn untagged(line: &str) -> String {
    static TAG: LazyLock<Regex> = LazyLock::new(|| re(r"</?log4j:[A-Za-z]+[^>]*>"));
    let text = TAG.replace_all(line, "");
    let text = text.replace("<![CDATA[", "").replace("]]>", "");
    text.trim_end().to_owned()
}

/// The lines of the game's output as its console shows them, each with the level it was
/// logged at. A message's further lines have the level of its first, and what the game or
/// Java prints past the logger counts as a warning at least.
pub fn unwrapped(text: &str) -> Vec<(LogLevel, String)> {
    static EVENT: LazyLock<Regex> = LazyLock::new(|| re(r#"<log4j:Event [^>]*\blevel="([A-Z]+)""#));
    let named = |name: &str| match name {
        "ERROR" | "FATAL" => LogLevel::Error,
        "WARN" => LogLevel::Warn,
        _ => LogLevel::Plain,
    };
    let printed = |line: &str| match level(line) {
        LogLevel::Error => LogLevel::Error,
        _ if line.starts_with('#') => LogLevel::Error,
        _ => LogLevel::Warn,
    };
    let mut out = Vec::new();
    // The level of the message being read: an event's, or a line's with its own time.
    let mut held: Option<LogLevel> = None;
    for raw in text.lines() {
        if let Some(event) = EVENT.captures(raw) {
            held = Some(named(&event[1]));
        }
        let mut line = untagged(raw);
        // The tag's own indent is not the message's.
        if raw.trim_start().starts_with("<log4j:") {
            line = line.trim_start().to_owned();
        }
        let timed = line
            .strip_prefix('[')
            .is_some_and(|l| l.starts_with(|c: char| c.is_ascii_digit()));
        if timed {
            held = Some(level(&line));
        }
        if !line.trim().is_empty() {
            let at = held.unwrap_or_else(|| printed(&line));
            out.push((at, line));
        }
        if raw.contains("</log4j:Event>") {
            held = None;
        }
    }
    out
}

/// Counts distinct error runs (a message + its stacktrace counts as 1) and warning lines.
pub fn count_levels(text: &str) -> (usize, usize) {
    let mut errors = 0usize;
    let mut warnings = 0usize;
    let mut in_error = false;
    for l in text.lines() {
        match level(l) {
            LogLevel::Error => {
                if !in_error {
                    errors += 1;
                }
                in_error = true;
            }
            LogLevel::Warn => {
                warnings += 1;
                in_error = false;
            }
            LogLevel::Plain => {
                in_error = false;
            }
        }
    }
    (errors, warnings)
}

/// One detected mod or server plugin.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ModEntry {
    pub id: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub version: Option<String>,
}

/// What the log says about the Minecraft environment.
///
/// Old stored `logs.db` JSON rows only had `version`, `loader`, `mods`; all new
/// fields use `#[serde(default)]` for seamless backwards compatibility.
#[derive(Debug, Default, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct GameMeta {
    pub version: Option<String>,
    pub loader: Option<String>,
    pub mods: Option<u32>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub java: Option<String>,
    /// `"client"`, `"server"`, or `"proxy"`.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub environment: Option<String>,
    /// Paper, Purpur, Folia, Spigot, Velocity, BungeeCord, Fabric, Quilt, NeoForge, Forge, Vanilla.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub platform: Option<String>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub mod_list: Vec<ModEntry>,
}

const MAX_MOD_LIST: usize = 500;

static VERSION: LazyLock<Regex> = LazyLock::new(|| {
    re(
        r"(?:Loading Minecraft |Minecraft Version: |Starting minecraft server version |minecraft version |--version,? |Minecraft )(\d+\.\d+(?:\.\d+)?(?:-(?:pre|rc)\d+)?|\d{2}w\d{2}[a-z])\b",
    )
});
static LOADER: LazyLock<Regex> = LazyLock::new(|| {
    re(
        r"(?i)\b(Fabric Loader|Quilt Loader|NeoForge|Forge|LiteLoader|OptiFine)[ :v]*(\d+(?:\.\d+){1,3})",
    )
});
static SERVER_PLATFORM: LazyLock<Regex> = LazyLock::new(|| {
    re(
        r"(?i)\b(Purpur|Pufferfish|Folia|Paper|Spigot|CraftBukkit|Velocity|BungeeCord|Waterfall|Mohist|Arclight)\b(?:[^\r\n]{0,40}?\b(\d+\.\d+(?:\.\d+)*[^\s,;)]*))?",
    )
});
static JAVA_VER: LazyLock<Regex> = LazyLock::new(|| {
    re(
        r"(?:Java Version: |Java is |java\.version=|JRE version:.*?\(|OpenJDK.*?\s)(\d+(?:\.\d+){0,2}(?:_\d+)?)",
    )
});
static MODS_COUNT: LazyLock<Regex> = LazyLock::new(|| re(r"Loading (\d{1,5}) mods"));
// Fabric / Quilt mod list lines: "\t- fabric-api 0.105.0+1.21.1" or "   - sodium 0.6.0"
static FABRIC_MOD_LINE: LazyLock<Regex> =
    LazyLock::new(|| re(r"^\s+-\s+([a-z][a-z0-9_.-]{1,63})\s+(\S+)$"));
// Crash-report ModLauncher/Forge mod table: "\t\tsodium-fabric-0.6.0.jar |Sodium |sodium |0.6.0 |DONE"
static FORGE_TABLE_LINE: LazyLock<Regex> = LazyLock::new(|| {
    re(r"^\s+\S+\.jar\s*\|\s*[^|]+\|\s*([a-z][a-z0-9_.-]{1,63})\s*\|\s*([^\s|]+)\s*\|")
});
// Paper/Spigot plugin enable line: "Enabling Essentials v2.20.1" or "Loading plugin WorldEdit v7.3.0"
static SERVER_PLUGIN_LINE: LazyLock<Regex> = LazyLock::new(|| {
    re(
        r"\[(?:Server thread|main)/INFO\]:.*?\b(?:Enabling|Loading plugin)\s+([A-Za-z0-9_.-]{2,48})\s+v?(\d[^\s,;)]*)",
    )
});

/// Longest version a mod, plugin or server names itself with here; a longer one is cut,
/// so a crafted log cannot make every stored row large.
pub const MAX_VERSION_CHARS: usize = 64;

fn bounded(text: &str) -> String {
    text.chars().take(MAX_VERSION_CHARS).collect()
}

/// Extracts Minecraft version, loader/server platform, Java version, and mod/plugin list.
pub fn game_of(text: &str) -> GameMeta {
    let head: String = text.lines().take(2500).collect::<Vec<_>>().join("\n");
    let version = VERSION.captures(&head).map(|c| c[1].to_owned());
    let loader_cap = LOADER.captures(&head);
    let loader = loader_cap.as_ref().map(|c| format!("{} {}", &c[1], &c[2]));
    let server_cap = SERVER_PLATFORM.captures(&head);
    let java = JAVA_VER.captures(&head).map(|c| c[1].to_owned());

    let (platform, environment) = if let Some(cap) = &server_cap {
        let name = cap[1].to_owned();
        let env = if name.eq_ignore_ascii_case("velocity")
            || name.eq_ignore_ascii_case("bungeecord")
            || name.eq_ignore_ascii_case("waterfall")
        {
            "proxy"
        } else {
            "server"
        };
        (Some(name), Some(env.to_owned()))
    } else {
        let is_server = head.contains("Starting minecraft server")
            || head.contains("DedicatedServer")
            || head.contains("Server Watchdog")
            || head.contains("Preparing level ");
        let plat = loader_cap
            .as_ref()
            .map(|c| {
                let raw = &c[1];
                if raw.eq_ignore_ascii_case("fabric loader") {
                    "Fabric".to_owned()
                } else if raw.eq_ignore_ascii_case("quilt loader") {
                    "Quilt".to_owned()
                } else {
                    raw.to_owned()
                }
            })
            .or_else(|| version.as_ref().map(|_| "Vanilla".to_owned()));
        let env = if is_server {
            Some("server".to_owned())
        } else if plat.is_some() || version.is_some() {
            Some("client".to_owned())
        } else {
            None
        };
        (plat, env)
    };

    let mut seen = BTreeSet::new();
    let mut mod_list = Vec::new();
    for l in text.lines().take(8000) {
        if mod_list.len() >= MAX_MOD_LIST {
            break;
        }
        let found = FABRIC_MOD_LINE
            .captures(l)
            .or_else(|| FORGE_TABLE_LINE.captures(l))
            .or_else(|| SERVER_PLUGIN_LINE.captures(l));
        if let Some(c) = found {
            let id = c[1].to_owned();
            if matches!(
                id.as_str(),
                "minecraft" | "java" | "fabricloader" | "forge" | "neoforge"
            ) {
                continue;
            }
            if seen.insert(id.clone()) {
                let ver = c.get(2).map(|m| bounded(m.as_str().trim()));
                mod_list.push(ModEntry { id, version: ver });
            }
        }
    }

    let mods = MODS_COUNT
        .captures(&head)
        .and_then(|c| c[1].parse::<u32>().ok())
        .or_else(|| (!mod_list.is_empty()).then_some(mod_list.len() as u32));

    GameMeta {
        version,
        loader: loader.or_else(|| {
            server_cap.map(|c| match c.get(2) {
                Some(v) => format!("{} {}", &c[1], bounded(v.as_str())),
                None => c[1].to_owned(),
            })
        }),
        mods,
        java,
        environment,
        platform,
        mod_list,
    }
}
