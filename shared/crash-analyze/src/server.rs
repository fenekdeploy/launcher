//! Server-specific Minecraft crash causes (Paper, Purpur, Spigot, Folia, Velocity,
//! BungeeCord, and vanilla/modded dedicated servers).
//!
//! Kept separate from client [`crate::CrashKind`] so `shared/help-crash.json` and
//! existing launcher contracts never break.

use std::collections::BTreeMap;
use std::sync::LazyLock;

use regex::Regex;
use serde::{Deserialize, Serialize};

fn re(pattern: &str) -> Regex {
    Regex::new(pattern).expect("server crash pattern")
}

/// Dedicated server / proxy crash causes recognized on `crashlog.dev` and in WASM.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ServerCause {
    /// Server watchdog killed the server after a stalled tick.
    ServerWatchdog,
    /// Another process is already listening on the configured IP/port.
    ServerBindPort,
    /// `eula.txt` has not been accepted (`eula=true`).
    ServerEula,
    /// A server plugin is missing a required dependency plugin.
    PluginDependency,
    /// A plugin was built for a different server API / Java version.
    PluginApiVersion,
    /// A server world chunk, region file, or `level.dat` is corrupted.
    ServerWorldCorrupt,
}

impl ServerCause {
    pub const ALL: &'static [Self] = &[
        Self::ServerWatchdog,
        Self::ServerBindPort,
        Self::ServerEula,
        Self::PluginDependency,
        Self::PluginApiVersion,
        Self::ServerWorldCorrupt,
    ];

    pub const fn as_str(self) -> &'static str {
        match self {
            Self::ServerWatchdog => "server_watchdog",
            Self::ServerBindPort => "server_bind_port",
            Self::ServerEula => "server_eula",
            Self::PluginDependency => "plugin_dependency",
            Self::PluginApiVersion => "plugin_api_version",
            Self::ServerWorldCorrupt => "server_world_corrupt",
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ServerDiagnosis {
    pub kind: ServerCause,
    pub details: BTreeMap<String, String>,
    pub evidence: Vec<String>,
}

/// Detects dedicated-server-specific crash causes in a raw log.
pub fn diagnose_server(text: &str) -> Option<ServerDiagnosis> {
    static EULA: LazyLock<Regex> =
        LazyLock::new(|| re(r"(?i)You need to agree to the EULA in order to run the server"));
    static BIND_PORT: LazyLock<Regex> = LazyLock::new(|| {
        re(
            r"(?i)(?:\*{3,}\s*)?FAILED TO BIND TO PORT!|Perhaps a server is already running on that port\?",
        )
    });
    static PORT_NUM: LazyLock<Regex> =
        LazyLock::new(|| re(r"Starting Minecraft server on [^:\s]*:(\d{2,5})"));
    static PLUGIN_DEP: LazyLock<Regex> = LazyLock::new(|| {
        re(
            r"(?:UnknownDependencyException:\s*Unknown/missing dependency plugins:\s*\[([^\]]+)\]|Could not load 'plugins[/\\]([^']+)'[^\r\n]*UnknownDependencyException:\s*([^\r\n]+))",
        )
    });
    static PLUGIN_API: LazyLock<Regex> = LazyLock::new(|| {
        re(
            r"(?i)Unsupported API version\s+([0-9.]+)|org\.bukkit\.plugin\.InvalidPluginException:[^\r\n]*UnsupportedClassVersionError|Could not load 'plugins[/\\]([^']+)'[^\r\n]*compiled by a more recent version of the Java Runtime",
        )
    });
    static WATCHDOG: LazyLock<Regex> = LazyLock::new(|| {
        re(
            r"(?i)(?:The server has not responded for (\d+) seconds! Creating thread dump|A single server tick took ([0-9.]+) seconds \(should be max|Spigot Watchdog Thread|Paper Watchdog Thread)",
        )
    });
    static WORLD_CORRUPT: LazyLock<Regex> = LazyLock::new(|| {
        re(
            r"(?i)(?:Failed to load chunk|Chunk file at \[[^\]]+\] is in the wrong location|Corrupt(?:ed)? (?:chunk|region)|java\.io\.EOFException[^\r\n]*RegionFile|net\.minecraft\.world\.level\.chunk\.storage\.RegionFile)",
        )
    });

    if let Some(line) = text.lines().find(|l| EULA.is_match(l)) {
        return Some(ServerDiagnosis {
            kind: ServerCause::ServerEula,
            details: BTreeMap::new(),
            evidence: vec![line.trim().to_owned()],
        });
    }

    if let Some(line) = text.lines().find(|l| BIND_PORT.is_match(l)) {
        let mut details = BTreeMap::new();
        if let Some(port) = text
            .lines()
            .find_map(|l| PORT_NUM.captures(l))
            .map(|c| c[1].to_owned())
        {
            details.insert("port".to_owned(), port);
        }
        return Some(ServerDiagnosis {
            kind: ServerCause::ServerBindPort,
            details,
            evidence: vec![line.trim().to_owned()],
        });
    }

    if let Some((line, cap)) = text
        .lines()
        .find_map(|l| PLUGIN_DEP.captures(l).map(|c| (l, c)))
    {
        let mut details = BTreeMap::new();
        if let Some(dep) = cap.get(1).or_else(|| cap.get(3)) {
            details.insert("dependency".to_owned(), dep.as_str().trim().to_owned());
        }
        if let Some(plugin) = cap.get(2) {
            details.insert("plugin".to_owned(), plugin.as_str().trim().to_owned());
        }
        return Some(ServerDiagnosis {
            kind: ServerCause::PluginDependency,
            details,
            evidence: vec![line.trim().to_owned()],
        });
    }

    if let Some((line, cap)) = text
        .lines()
        .find_map(|l| PLUGIN_API.captures(l).map(|c| (l, c)))
    {
        let mut details = BTreeMap::new();
        if let Some(api) = cap.get(1) {
            details.insert("api".to_owned(), api.as_str().to_owned());
        }
        if let Some(plugin) = cap.get(2) {
            details.insert("plugin".to_owned(), plugin.as_str().to_owned());
        }
        return Some(ServerDiagnosis {
            kind: ServerCause::PluginApiVersion,
            details,
            evidence: vec![line.trim().to_owned()],
        });
    }

    if let Some((line, cap)) = text
        .lines()
        .find_map(|l| WATCHDOG.captures(l).map(|c| (l, c)))
    {
        let mut details = BTreeMap::new();
        if let Some(sec) = cap.get(1).or_else(|| cap.get(2)) {
            details.insert("seconds".to_owned(), sec.as_str().to_owned());
        }
        return Some(ServerDiagnosis {
            kind: ServerCause::ServerWatchdog,
            details,
            evidence: vec![line.trim().to_owned()],
        });
    }

    if let Some(line) = text.lines().find(|l| WORLD_CORRUPT.is_match(l)) {
        return Some(ServerDiagnosis {
            kind: ServerCause::ServerWorldCorrupt,
            details: BTreeMap::new(),
            evidence: vec![line.trim().to_owned()],
        });
    }

    None
}
