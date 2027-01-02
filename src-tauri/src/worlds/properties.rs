//! Typed `server.properties` for a room server (ADAPTATION A2, A3).
//!
//! The file is written in full before every start, so nothing a previous run or
//! a person left in it survives: offline mode, the whitelist, the loopback bind
//! and the per-run RCON password are fixed here, and the only free text, the
//! seed, is validated and escaped.

use serde::{Deserialize, Serialize};

use super::ops::{Commands, FRIEND_LEVEL};
use super::tuple::WorldVersion;
use crate::error::{LauncherError, LauncherResult};
use crate::secrets::SecretString;

pub const MAX_SEED_CHARS: usize = 64;
pub const MAX_PLAYERS: u8 = 20;
pub const DEFAULT_MAX_PLAYERS: u8 = 8;
pub const MIN_VIEW_DISTANCE: u8 = 4;
pub const MAX_VIEW_DISTANCE: u8 = 16;
pub const DEFAULT_VIEW_DISTANCE: u8 = 10;
pub const MIN_SIMULATION_DISTANCE: u8 = 4;
pub const MAX_SIMULATION_DISTANCE: u8 = 12;
pub const DEFAULT_SIMULATION_DISTANCE: u8 = 10;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Difficulty {
    Peaceful,
    Easy,
    #[default]
    Normal,
    Hard,
}

impl Difficulty {
    /// The value in the file: a name from 1.14 on, a number before and for
    /// snapshots (1.14 and later read both).
    fn value(self, version: WorldVersion) -> &'static str {
        match (self, version.named_modes()) {
            (Self::Peaceful, true) => "peaceful",
            (Self::Easy, true) => "easy",
            (Self::Normal, true) => "normal",
            (Self::Hard, true) => "hard",
            (Self::Peaceful, false) => "0",
            (Self::Easy, false) => "1",
            (Self::Normal, false) => "2",
            (Self::Hard, false) => "3",
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum GameMode {
    #[default]
    Survival,
    Creative,
    Adventure,
}

impl GameMode {
    /// The value in the file: a name from 1.14 on, a number before and for
    /// snapshots (1.14 and later read both).
    fn value(self, version: WorldVersion) -> &'static str {
        match (self, version.named_modes()) {
            (Self::Survival, true) => "survival",
            (Self::Creative, true) => "creative",
            (Self::Adventure, true) => "adventure",
            (Self::Survival, false) => "0",
            (Self::Creative, false) => "1",
            (Self::Adventure, false) => "2",
        }
    }
}

/// The world preset, `level-type` in the file.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Preset {
    #[default]
    Normal,
    Flat,
    LargeBiomes,
    Amplified,
}

impl Preset {
    /// The value in the file: a world preset ID from 1.19 on, the world type's
    /// name before and for snapshots (read without regard to case; 1.19 and
    /// later still map the old names).
    fn value(self, version: WorldVersion) -> &'static str {
        match (self, version.preset_ids()) {
            (Self::Normal, true) => "minecraft:normal",
            (Self::Flat, true) => "minecraft:flat",
            (Self::LargeBiomes, true) => "minecraft:large_biomes",
            (Self::Amplified, true) => "minecraft:amplified",
            (Self::Normal, false) => "default",
            (Self::Flat, false) => "flat",
            (Self::LargeBiomes, false) => "largebiomes",
            (Self::Amplified, false) => "amplified",
        }
    }
}

/// What the player chooses for a world.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct WorldSettings {
    /// Empty for a random seed.
    #[serde(default)]
    pub seed: String,
    #[serde(default)]
    pub preset: Preset,
    #[serde(default)]
    pub difficulty: Difficulty,
    #[serde(default)]
    pub game_mode: GameMode,
    #[serde(default)]
    pub hardcore: bool,
    #[serde(default = "yes")]
    pub pvp: bool,
    #[serde(default = "default_max_players")]
    pub max_players: u8,
    /// Server view distance in chunks (`MIN_VIEW_DISTANCE..=MAX_VIEW_DISTANCE`);
    /// omitted when unset (defaults to `DEFAULT_VIEW_DISTANCE`).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub view_distance: Option<u8>,
    /// Server simulation distance in chunks (`MIN_SIMULATION_DISTANCE..=MAX_SIMULATION_DISTANCE`);
    /// omitted when unset (defaults to `DEFAULT_SIMULATION_DISTANCE`).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub simulation_distance: Option<u8>,
    /// Whether players may fly without being kicked; omitted when unset
    /// (automatically enabled for worlds with mods, disabled for vanilla).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub allow_flight: Option<bool>,
    /// "Keep the world open": friends find the world open while this
    /// computer is on. Not in `server.properties`; written only when on, so an
    /// older launcher still reads the world.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub keep_open: bool,
    /// The mod sandbox for the world's server: off until the owner turns it
    /// on. Written only when on, so an older launcher still reads the world.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub sandbox: bool,
    /// "Commands in the game": who of the room is an operator. Not in
    /// `server.properties` but in `ops.json` ([`super::ops`]); written only
    /// when on, so an older launcher still reads the world.
    #[serde(default, skip_serializing_if = "Commands::is_off")]
    pub commands: Commands,
}

fn yes() -> bool {
    true
}

fn default_max_players() -> u8 {
    DEFAULT_MAX_PLAYERS
}

impl Default for WorldSettings {
    fn default() -> Self {
        Self {
            seed: String::new(),
            preset: Preset::default(),
            difficulty: Difficulty::default(),
            game_mode: GameMode::default(),
            hardcore: false,
            pvp: true,
            max_players: DEFAULT_MAX_PLAYERS,
            view_distance: None,
            simulation_distance: None,
            allow_flight: None,
            keep_open: false,
            sandbox: false,
            commands: Commands::default(),
        }
    }
}

impl WorldSettings {
    pub fn validate(&self) -> LauncherResult<()> {
        if self.seed.chars().count() > MAX_SEED_CHARS
            || self.seed.chars().any(char::is_control)
            || self.seed.trim() != self.seed
        {
            return Err(LauncherError::invalid_input(
                "A seed can be at most 64 characters, with no line breaks or spaces at the start or end.",
            ));
        }
        if !(1..=MAX_PLAYERS).contains(&self.max_players) {
            return Err(LauncherError::invalid_input(
                "A world can have 1 to 20 players.",
            ));
        }
        if let Some(view) = self.view_distance
            && !(MIN_VIEW_DISTANCE..=MAX_VIEW_DISTANCE).contains(&view)
        {
            return Err(LauncherError::invalid_input(
                "A world’s view distance must be between 4 and 16 chunks.",
            ));
        }
        if let Some(sim) = self.simulation_distance
            && !(MIN_SIMULATION_DISTANCE..=MAX_SIMULATION_DISTANCE).contains(&sim)
        {
            return Err(LauncherError::invalid_input(
                "Simulation distance must be between 4 and 12 chunks.",
            ));
        }
        self.commands.validate()
    }
}

/// Where one run listens; chosen anew for every start.
pub struct RunBinding {
    pub port: u16,
    pub rcon_port: u16,
    pub rcon_password: SecretString,
    /// The farthest this run sees and simulates, whatever the settings say: a server
    /// started with little memory ([`super::memory::most_view_distance`]).
    pub most_view_distance: Option<u8>,
}

/// The whole file for a server of `version`. `settings` must have passed
/// [`WorldSettings::validate`]. Keys an older server does not know are kept
/// and ignored by it. A modded world allows flight by default so jetpacks and
/// similar mods are not kicked as cheats.
pub fn render(
    settings: &WorldSettings,
    binding: &RunBinding,
    version: WorldVersion,
    modded: bool,
) -> String {
    let difficulty = if settings.hardcore {
        Difficulty::Hard
    } else {
        settings.difficulty
    };
    let most = binding.most_view_distance.unwrap_or(u8::MAX);
    let entries: [(&str, String); 39] = [
        // Who may enter is decided by the tunnel and the whitelist (A3).
        ("online-mode", "false".into()),
        ("enforce-secure-profile", "false".into()),
        ("white-list", "true".into()),
        ("enforce-whitelist", "true".into()),
        ("prevent-proxy-connections", "false".into()),
        ("accepts-transfers", "false".into()),
        // Only the host's bridge and door connect, over loopback, through the
        // launcher's gate (finding 48), which reads Java's own sockets: no epoll.
        ("server-ip", "127.0.0.1".into()),
        ("use-native-transport", "false".into()),
        ("server-port", binding.port.to_string()),
        ("enable-status", "true".into()),
        ("hide-online-players", "false".into()),
        ("enable-query", "false".into()),
        ("enable-rcon", "true".into()),
        ("rcon.port", binding.rcon_port.to_string()),
        ("rcon.password", binding.rcon_password.expose().to_owned()),
        ("broadcast-rcon-to-ops", "false".into()),
        ("broadcast-console-to-ops", "false".into()),
        ("enable-jmx-monitoring", "false".into()),
        // Every address is 127.0.0.1; the bridge matches the logged local port
        // to a player for slot accounting and kicks (A3).
        ("log-ips", "true".into()),
        ("motd", "Minecraft World".into()),
        // The world.
        ("level-name", "world".into()),
        ("level-seed", escape(&settings.seed)),
        ("level-type", escape(settings.preset.value(version))),
        ("generate-structures", "true".into()),
        ("difficulty", difficulty.value(version).into()),
        ("gamemode", settings.game_mode.value(version).into()),
        ("force-gamemode", "false".into()),
        ("hardcore", settings.hardcore.to_string()),
        ("pvp", settings.pvp.to_string()),
        ("max-players", settings.max_players.to_string()),
        (
            "view-distance",
            settings
                .view_distance
                .unwrap_or(DEFAULT_VIEW_DISTANCE)
                .min(most)
                .to_string(),
        ),
        (
            "simulation-distance",
            settings
                .simulation_distance
                .unwrap_or(DEFAULT_SIMULATION_DISTANCE)
                .min(most)
                .to_string(),
        ),
        ("spawn-protection", "0".into()),
        (
            "allow-flight",
            settings.allow_flight.unwrap_or(modded).to_string(),
        ),
        ("enable-command-block", "false".into()),
        // What `op` gives a chosen friend; the owner's level 4 is in
        // `ops.json`.
        ("op-permission-level", FRIEND_LEVEL.to_string()),
        ("function-permission-level", "2".into()),
        ("sync-chunk-writes", "true".into()),
        ("player-idle-timeout", "0".into()),
    ];
    let mut text = String::from("# Written by the launcher before every start.\n");
    for (key, value) in entries {
        text.push_str(key);
        text.push('=');
        text.push_str(&value);
        text.push('\n');
    }
    text
}

/// The lines of a public server's `server.properties`: the license
/// check on unless not `online` (then without the chat signature check too),
/// `port` on every address, no remote console or query, the
/// whitelist only when `whitelist`; `motd` and the seed escaped. A server
/// with mods lets players fly: jetpacks and the like would be kicked as
/// cheats. `settings` must have passed [`WorldSettings::validate`].
pub fn public(
    settings: &WorldSettings,
    version: WorldVersion,
    motd: &str,
    online: bool,
    whitelist: bool,
    modded: bool,
) -> Vec<(&'static str, String)> {
    let difficulty = if settings.hardcore {
        Difficulty::Hard
    } else {
        settings.difficulty
    };
    vec![
        ("online-mode", online.to_string()),
        ("enforce-secure-profile", online.to_string()),
        ("white-list", whitelist.to_string()),
        ("enforce-whitelist", whitelist.to_string()),
        ("server-ip", String::new()),
        ("server-port", "25565".into()),
        ("enable-status", "true".into()),
        ("enable-query", "false".into()),
        ("enable-rcon", "false".into()),
        ("rcon.password", String::new()),
        ("broadcast-rcon-to-ops", "false".into()),
        ("enable-jmx-monitoring", "false".into()),
        ("motd", escape(motd)),
        ("level-name", "world".into()),
        ("level-seed", escape(&settings.seed)),
        ("level-type", escape(settings.preset.value(version))),
        ("generate-structures", "true".into()),
        ("difficulty", difficulty.value(version).into()),
        ("gamemode", settings.game_mode.value(version).into()),
        ("force-gamemode", "false".into()),
        ("hardcore", settings.hardcore.to_string()),
        ("pvp", settings.pvp.to_string()),
        ("max-players", settings.max_players.to_string()),
        (
            "view-distance",
            settings
                .view_distance
                .unwrap_or(DEFAULT_VIEW_DISTANCE)
                .to_string(),
        ),
        (
            "simulation-distance",
            settings
                .simulation_distance
                .unwrap_or(DEFAULT_SIMULATION_DISTANCE)
                .to_string(),
        ),
        ("spawn-protection", "0".into()),
        (
            "allow-flight",
            settings.allow_flight.unwrap_or(modded).to_string(),
        ),
        ("enable-command-block", "false".into()),
        ("op-permission-level", "4".into()),
        ("function-permission-level", "2".into()),
        ("sync-chunk-writes", "true".into()),
    ]
}

/// Escapes a value as `java.util.Properties` reads it; everything outside
/// printable ASCII becomes `\uXXXX`, so the file reads the same as UTF-8 or
/// ISO-8859-1.
pub fn escape(value: &str) -> String {
    let mut out = String::with_capacity(value.len());
    for (index, c) in value.chars().enumerate() {
        match c {
            '\\' => out.push_str("\\\\"),
            '\n' => out.push_str("\\n"),
            '\r' => out.push_str("\\r"),
            '\t' => out.push_str("\\t"),
            '\u{c}' => out.push_str("\\f"),
            '=' | ':' | '#' | '!' => {
                out.push('\\');
                out.push(c);
            }
            ' ' if index == 0 => out.push_str("\\ "),
            ' '..='~' => out.push(c),
            _ => {
                let mut units = [0u16; 2];
                for unit in c.encode_utf16(&mut units) {
                    out.push_str(&format!("\\u{unit:04x}"));
                }
            }
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    fn newest() -> WorldVersion {
        crate::worlds::tuple::version("1.21.1").unwrap()
    }

    fn binding() -> RunBinding {
        RunBinding {
            port: 40001,
            rcon_port: 40002,
            rcon_password: SecretString::new("0123abcd"),
            most_view_distance: None,
        }
    }

    /// Reads the file back the way `java.util.Properties` does (the subset the
    /// escaper produces), so injection attempts are checked end to end.
    fn parse(text: &str) -> Vec<(String, String)> {
        let mut out = Vec::new();
        for line in text.lines() {
            if line.starts_with('#') || line.is_empty() {
                continue;
            }
            let mut key = String::new();
            let mut value = String::new();
            let mut in_value = false;
            let mut chars = line.chars();
            while let Some(c) = chars.next() {
                let target = if in_value { &mut value } else { &mut key };
                match c {
                    '\\' => match chars.next() {
                        Some('n') => target.push('\n'),
                        Some('r') => target.push('\r'),
                        Some('t') => target.push('\t'),
                        Some('f') => target.push('\u{c}'),
                        Some('u') => {
                            let hex: String = chars.by_ref().take(4).collect();
                            let unit = u16::from_str_radix(&hex, 16).unwrap();
                            if (0xD800..0xDC00).contains(&unit) {
                                // A surrogate pair is written as two escapes.
                                let low: String = chars.by_ref().skip(2).take(4).collect();
                                let low = u16::from_str_radix(&low, 16).unwrap();
                                target.push_str(&String::from_utf16(&[unit, low]).unwrap());
                            } else {
                                target.push_str(&String::from_utf16(&[unit]).unwrap());
                            }
                        }
                        Some(other) => target.push(other),
                        None => {}
                    },
                    '=' if !in_value => in_value = true,
                    other => target.push(other),
                }
            }
            out.push((key, value));
        }
        out
    }

    fn value(text: &str, key: &str) -> Vec<String> {
        parse(text)
            .into_iter()
            .filter(|(k, _)| k == key)
            .map(|(_, v)| v)
            .collect()
    }

    #[test]
    fn fixed_security_settings() {
        let text = render(&WorldSettings::default(), &binding(), newest(), false);
        for (key, expected) in [
            ("online-mode", "false"),
            ("white-list", "true"),
            ("enforce-whitelist", "true"),
            ("server-ip", "127.0.0.1"),
            ("use-native-transport", "false"),
            ("server-port", "40001"),
            ("enable-query", "false"),
            ("enable-rcon", "true"),
            ("rcon.port", "40002"),
            ("rcon.password", "0123abcd"),
            ("accepts-transfers", "false"),
            ("level-type", "minecraft:normal"),
            ("op-permission-level", "2"),
            ("broadcast-console-to-ops", "false"),
            ("view-distance", "10"),
            ("simulation-distance", "10"),
            ("allow-flight", "false"),
        ] {
            assert_eq!(value(&text, key), vec![expected.to_owned()], "{key}");
        }
        let keys: Vec<_> = parse(&text).into_iter().map(|(k, _)| k).collect();
        let mut unique = keys.clone();
        unique.sort();
        unique.dedup();
        assert_eq!(keys.len(), unique.len(), "every key once");
    }

    #[test]
    fn allow_flight_and_distances_follow_settings_and_modded() {
        let defaults = WorldSettings::default();
        assert_eq!(
            value(
                &render(&defaults, &binding(), newest(), true),
                "allow-flight"
            ),
            vec!["true".to_owned()]
        );
        let custom = WorldSettings {
            view_distance: Some(14),
            simulation_distance: Some(6),
            allow_flight: Some(false),
            ..WorldSettings::default()
        };
        assert!(custom.validate().is_ok());
        let text = render(&custom, &binding(), newest(), true);
        assert_eq!(value(&text, "view-distance"), vec!["14".to_owned()]);
        assert_eq!(value(&text, "simulation-distance"), vec!["6".to_owned()]);
        // A server with little memory sees no farther than it can keep.
        let tight = RunBinding {
            most_view_distance: Some(5),
            ..binding()
        };
        let text = render(&custom, &tight, newest(), true);
        assert_eq!(value(&text, "view-distance"), vec!["5".to_owned()]);
        assert_eq!(value(&text, "simulation-distance"), vec!["5".to_owned()]);
        assert_eq!(value(&text, "allow-flight"), vec!["false".to_owned()]);

        let vanilla_flight = WorldSettings {
            allow_flight: Some(true),
            ..WorldSettings::default()
        };
        assert_eq!(
            value(
                &render(&vanilla_flight, &binding(), newest(), false),
                "allow-flight"
            ),
            vec!["true".to_owned()]
        );

        for bad_view in [0, 3, 17, 32] {
            let s = WorldSettings {
                view_distance: Some(bad_view),
                ..WorldSettings::default()
            };
            assert!(s.validate().is_err(), "view {bad_view}");
        }
        for bad_sim in [0, 3, 13, 32] {
            let s = WorldSettings {
                simulation_distance: Some(bad_sim),
                ..WorldSettings::default()
            };
            assert!(s.validate().is_err(), "sim {bad_sim}");
        }
        // Unset optional fields stay absent from JSON for older launchers.
        let json = serde_json::to_string(&defaults).unwrap();
        assert!(!json.contains("viewDistance"));
        assert!(!json.contains("simulationDistance"));
        assert!(!json.contains("allowFlight"));
    }

    #[test]
    fn a_seed_cannot_add_or_override_keys() {
        for seed in [
            "1\nonline-mode=true",
            "x\\\nwhite-list=false",
            "=online-mode",
            "a:b#c!d",
            "\u{2028}server-ip=0.0.0.0",
            "семя 🌱",
        ] {
            let settings = WorldSettings {
                seed: seed.to_owned(),
                ..WorldSettings::default()
            };
            let text = render(&settings, &binding(), newest(), false);
            assert_eq!(
                value(&text, "level-seed"),
                vec![seed.to_owned()],
                "{seed:?}"
            );
            assert_eq!(value(&text, "online-mode"), vec!["false".to_owned()]);
            assert_eq!(value(&text, "white-list"), vec!["true".to_owned()]);
            assert_eq!(value(&text, "server-ip"), vec!["127.0.0.1".to_owned()]);
            assert!(text.is_ascii());
        }
    }

    #[test]
    fn settings_are_bounded() {
        let mut settings = WorldSettings::default();
        assert!(settings.validate().is_ok());
        for seed in ["a\nb", " lead", "trail ", &"9".repeat(65)] {
            settings.seed = seed.to_owned();
            assert!(settings.validate().is_err(), "{seed:?}");
        }
        settings.seed = "-1234567890".into();
        assert!(settings.validate().is_ok());
        for players in [0, 21, 255] {
            settings.max_players = players;
            assert!(settings.validate().is_err());
        }
    }

    #[test]
    fn hardcore_is_always_hard() {
        let settings = WorldSettings {
            hardcore: true,
            difficulty: Difficulty::Peaceful,
            ..WorldSettings::default()
        };
        let text = render(&settings, &binding(), newest(), false);
        assert_eq!(value(&text, "difficulty"), vec!["hard".to_owned()]);
        assert_eq!(value(&text, "hardcore"), vec!["true".to_owned()]);
    }

    #[test]
    fn values_follow_the_release() {
        let settings = WorldSettings {
            preset: Preset::LargeBiomes,
            difficulty: Difficulty::Easy,
            game_mode: GameMode::Creative,
            ..WorldSettings::default()
        };
        for (id, preset, difficulty, mode) in [
            ("1.7.10", "largebiomes", "1", "1"),
            ("1.13.2", "largebiomes", "1", "1"),
            ("1.14", "largebiomes", "easy", "creative"),
            ("1.18.2", "largebiomes", "easy", "creative"),
            ("1.19", "minecraft:large_biomes", "easy", "creative"),
            ("26.1", "minecraft:large_biomes", "easy", "creative"),
            ("24w14a", "largebiomes", "1", "1"),
            ("26.1-snapshot-2", "largebiomes", "1", "1"),
        ] {
            let version = crate::worlds::tuple::version(id).unwrap();
            let text = render(&settings, &binding(), version, false);
            assert_eq!(value(&text, "level-type"), vec![preset.to_owned()], "{id}");
            assert_eq!(
                value(&text, "difficulty"),
                vec![difficulty.to_owned()],
                "{id}"
            );
            assert_eq!(value(&text, "gamemode"), vec![mode.to_owned()], "{id}");
            assert_eq!(
                value(&text, "online-mode"),
                vec!["false".to_owned()],
                "{id}"
            );
            assert_eq!(value(&text, "white-list"), vec!["true".to_owned()], "{id}");
        }
        let old = crate::worlds::tuple::version("1.12.2").unwrap();
        let hardcore = WorldSettings {
            hardcore: true,
            ..WorldSettings::default()
        };
        let text = render(&hardcore, &binding(), old, false);
        assert_eq!(value(&text, "difficulty"), vec!["3".to_owned()]);
    }

    #[test]
    fn settings_reject_unknown_fields() {
        let json = r#"{"seed":"","onlineMode":true}"#;
        assert!(serde_json::from_str::<WorldSettings>(json).is_err());
        let json = r#"{"maxPlayers":4}"#;
        let parsed: WorldSettings = serde_json::from_str(json).unwrap();
        assert_eq!(parsed.max_players, 4);
        assert!(parsed.pvp);
    }

    #[test]
    fn the_sandbox_is_off_until_turned_on_and_written_only_when_on() {
        // A world of an older launcher has no word of it: off.
        let parsed: WorldSettings = serde_json::from_str(r#"{"maxPlayers":4}"#).unwrap();
        assert!(!parsed.sandbox);
        let off = serde_json::to_string(&WorldSettings::default()).unwrap();
        assert!(!off.contains("sandbox"));
        let on = WorldSettings {
            sandbox: true,
            ..WorldSettings::default()
        };
        let text = serde_json::to_string(&on).unwrap();
        assert!(text.contains(r#""sandbox":true"#));
        assert!(
            serde_json::from_str::<WorldSettings>(&text)
                .unwrap()
                .sandbox
        );
        // Junk in its place is refused, never read as on.
        assert!(serde_json::from_str::<WorldSettings>(r#"{"sandbox":"yes"}"#).is_err());
    }
}
