//! What a question to Fenek may bring from the launcher and what an answer may offer to do
//! there. The bot, the friends service and the launcher each check both with these
//! same rules, so a new action is one entry in `shared/fenek-actions.json`.

use std::collections::BTreeMap;
use std::sync::OnceLock;

use serde::{Deserialize, Serialize};

/// The facts of the player's game a question may bring, so Fenek answers for their game:
/// the system, the launcher's version, the chosen installation's Minecraft version, its
/// loader and how many mods it has. Nothing that names the player.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Game {
    pub os: String,
    pub launcher: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub version: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub loader: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub mods: Option<u32>,
}

/// The systems a question may name.
pub const SYSTEMS: [&str; 4] = ["windows", "macos", "linux", "android"];
/// The most mods a question may count.
pub const MAX_MODS: u32 = 10_000;

/// A version's shape: letters, digits and a few marks.
fn version_ok(v: &str) -> bool {
    (1..=40).contains(&v.len())
        && v.bytes()
            .all(|b| b.is_ascii_alphanumeric() || b"._- +".contains(&b))
}

impl Game {
    /// Each fact within its shape: a known system, a version's letters and digits, a
    /// loader's lowercase name and a count of mods.
    pub fn fits(&self) -> bool {
        SYSTEMS.contains(&self.os.as_str())
            && version_ok(&self.launcher)
            && self.version.as_deref().is_none_or(version_ok)
            && self.loader.as_deref().is_none_or(|l| {
                (1..=20).contains(&l.len()) && l.bytes().all(|b| b.is_ascii_lowercase())
            })
            && self.mods.is_none_or(|n| n <= MAX_MODS)
    }
}

/// One thing an answer offers to do in the launcher: an action of
/// `shared/fenek-actions.json` and what it takes.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Act {
    pub kind: String,
    #[serde(default)]
    pub value: String,
    /// The installation the player named for it, by its name; empty for the one chosen.
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub place: String,
}

/// What an action takes.
#[derive(Debug, Clone, PartialEq, Eq)]
enum Takes {
    /// A tag of the launcher's languages.
    Language,
    /// One of a few words.
    OneOf(Vec<String>),
    /// Nothing: the answer's catalog project is what it acts on.
    Project,
    /// Nothing at all.
    Nothing,
    /// Memory for the game in MiB, a multiple of 512 within bounds, or `auto`.
    Memory,
    /// A mod's name as the player or a log calls it; the launcher finds its file.
    ModName,
    /// A game for a new installation: nothing, a Minecraft version, or a version and a
    /// mod loader.
    Game,
    /// A new name for the installation.
    InstallationName,
    /// The game window's size, `<width>x<height>`.
    Size,
}

/// Memory an action may give the game, in MiB.
pub const MEMORY_MIB: std::ops::RangeInclusive<u32> = 1024..=32_768;
/// A mod's name at most, in characters.
pub const MAX_MOD_NAME: usize = 80;
/// An installation's name at most, in characters.
pub const MAX_PLACE: usize = 64;
/// The mod loaders a new installation may be offered with.
pub const LOADERS: [&str; 4] = ["fabric", "quilt", "forge", "neoforge"];

#[derive(Deserialize)]
struct File {
    actions: BTreeMap<String, Spec>,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Spec {
    value: Value,
}

#[derive(Deserialize)]
#[serde(untagged)]
enum Value {
    Named(String),
    OneOf(Vec<String>),
}

#[derive(Deserialize)]
struct Languages {
    languages: BTreeMap<String, serde_json::Value>,
}

/// The actions, read once from the file built in. A file that does not read gives none.
fn actions() -> &'static BTreeMap<String, Takes> {
    static ACTIONS: OnceLock<BTreeMap<String, Takes>> = OnceLock::new();
    ACTIONS.get_or_init(|| {
        let Ok(file) = serde_json::from_str::<File>(include_str!("../../fenek-actions.json"))
        else {
            return BTreeMap::new();
        };
        file.actions
            .into_iter()
            .filter_map(|(kind, spec)| {
                let takes = match spec.value {
                    Value::Named(n) if n == "launcher-language" => Takes::Language,
                    Value::Named(n) if n == "project" => Takes::Project,
                    Value::Named(n) if n.is_empty() => Takes::Nothing,
                    Value::Named(n) if n == "memory" => Takes::Memory,
                    Value::Named(n) if n == "mod-name" => Takes::ModName,
                    Value::Named(n) if n == "game" => Takes::Game,
                    // A cosmetic's, a cape's or a world's name in the player's words, checked like a
                    // mod's.
                    Value::Named(n) if n == "name" => Takes::ModName,
                    Value::Named(n) if n == "installation-name" => Takes::InstallationName,
                    Value::Named(n) if n == "size" => Takes::Size,
                    Value::Named(_) => return None,
                    Value::OneOf(words) => Takes::OneOf(words),
                };
                Some((kind, takes))
            })
            .collect()
    })
}

/// The launcher's languages: the two originals and those translated.
fn languages() -> &'static Vec<String> {
    static LANGUAGES: OnceLock<Vec<String>> = OnceLock::new();
    LANGUAGES.get_or_init(|| {
        let mut all = vec!["en".to_owned(), "ru".to_owned()];
        if let Ok(file) =
            serde_json::from_str::<Languages>(include_str!("../../launcher-languages.json"))
        {
            all.extend(file.languages.into_keys());
        }
        all
    })
}

/// The actions' names, for a model's schema.
pub fn kinds() -> Vec<&'static str> {
    actions().keys().map(String::as_str).collect()
}

/// Whether the action acts on the answer's catalog project.
pub fn needs_project(kind: &str) -> bool {
    actions().get(kind) == Some(&Takes::Project)
}

impl Act {
    /// A known action with what it takes. One on a project fits only beside a project.
    pub fn fits(&self, has_project: bool) -> bool {
        (self.place.is_empty() || name_ok(&self.place, MAX_PLACE)) && self.value_fits(has_project)
    }

    fn value_fits(&self, has_project: bool) -> bool {
        match actions().get(&self.kind) {
            Some(Takes::Language) => languages().contains(&self.value),
            Some(Takes::OneOf(words)) => words.contains(&self.value),
            Some(Takes::Project) => self.value.is_empty() && has_project,
            Some(Takes::Nothing) => self.value.is_empty(),
            Some(Takes::Memory) => {
                self.value == "auto"
                    || self.value.parse::<u32>().is_ok_and(|mib| {
                        MEMORY_MIB.contains(&mib) && mib % 512 == 0 && !self.value.starts_with('0')
                    })
            }
            Some(Takes::ModName) => name_ok(&self.value, MAX_MOD_NAME),
            Some(Takes::Game) => game_ok(&self.value),
            Some(Takes::InstallationName) => name_ok(&self.value, MAX_PLACE),
            Some(Takes::Size) => size_ok(&self.value),
            None => false,
        }
    }
}

/// A name of a mod or an installation: a few words, no control characters and nothing
/// path-like.
fn name_ok(name: &str, max: usize) -> bool {
    let n = name.chars().count();
    (1..=max).contains(&n)
        && name.trim() == name
        && !name.chars().any(|c| {
            c.is_control() || matches!(c, '/' | '\\' | '<' | '>' | ':' | '*' | '?' | '"' | '|')
        })
        && !name.contains("..")
}

/// The game window's width and height an action may set, in pixels.
pub const WIDTH: std::ops::RangeInclusive<u32> = 640..=7680;
pub const HEIGHT: std::ops::RangeInclusive<u32> = 480..=4320;

/// A window size: `<width>x<height>` within bounds, digits only.
fn size_ok(size: &str) -> bool {
    let number = |n: &str| {
        (!n.is_empty()
            && n.len() <= 4
            && !n.starts_with('0')
            && n.bytes().all(|b| b.is_ascii_digit()))
        .then(|| n.parse::<u32>().ok())
        .flatten()
    };
    size.split_once('x').is_some_and(|(w, h)| {
        number(w).is_some_and(|w| WIDTH.contains(&w))
            && number(h).is_some_and(|h| HEIGHT.contains(&h))
    })
}

/// A game for a new installation: empty, `<version>` or `<version> <loader>`.
fn game_ok(game: &str) -> bool {
    if game.is_empty() {
        return true;
    }
    let mut parts = game.split(' ');
    let version = parts.next().unwrap_or_default();
    let loader = parts.next();
    parts.next().is_none()
        && (1..=32).contains(&version.len())
        && version.starts_with(|c: char| c.is_ascii_alphanumeric())
        && version
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || matches!(b, b'.' | b'-' | b'_' | b'+'))
        && loader.is_none_or(|l| LOADERS.contains(&l))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn act(kind: &str, value: &str) -> Act {
        Act {
            kind: kind.into(),
            value: value.into(),
            place: String::new(),
        }
    }

    #[test]
    fn the_file_reads_and_every_action_takes_something_known() {
        let file: serde_json::Value =
            serde_json::from_str(include_str!("../../fenek-actions.json")).unwrap();
        let listed = file["actions"].as_object().unwrap().len();
        assert!(listed > 0);
        assert_eq!(kinds().len(), listed);
    }

    #[test]
    fn an_action_fits_only_with_what_it_takes() {
        assert!(act("language", "en").fits(false));
        assert!(act("language", "ru").fits(false));
        assert!(act("language", "ar").fits(false));
        assert!(!act("language", "xx").fits(false));
        assert!(!act("language", "").fits(false));
        assert!(act("theme", "dark").fits(false));
        assert!(!act("theme", "pink").fits(false));
        assert!(act("smooth_play", "on").fits(false));
        assert!(act("install", "").fits(true));
        assert!(!act("install", "").fits(false));
        assert!(!act("install", "sodium").fits(true));
        assert!(!act("delete_world", "").fits(true));
        assert!(act("memory", "4096").fits(false));
        assert!(act("memory", "auto").fits(false));
        for odd in ["4000", "512", "65536", "04096", "-1", "4 GB", ""] {
            assert!(!act("memory", odd).fits(false), "{odd}");
        }
        assert!(act("disable_mod", "Sodium").fits(false));
        assert!(act("disable_mod", "Better Combat (Fabric)").fits(false));
        for odd in [
            "",
            " Sodium",
            "../mods/x.jar",
            "mods/x",
            "a\nb",
            "x".repeat(81).as_str(),
        ] {
            assert!(!act("disable_mod", odd).fits(false), "{odd}");
        }
        assert!(act("repair", "").fits(false));
        assert!(!act("repair", "now").fits(false));
        assert!(act("graphics", "vulkan").fits(false));
        assert!(!act("graphics", "directx").fits(false));
        assert!(act("update_mods", "").fits(false));
        assert!(act("copy_installation", "").fits(false));
        assert!(!act("copy_installation", "Survival").fits(false));
        assert!(act("launcher_gamepad", "off").fits(false));
        assert!(act("crash_window", "").fits(false));
        for game in ["", "1.21.1", "1.21.1 fabric", "26.3-snapshot-2 neoforge"] {
            assert!(act("new_installation", game).fits(false), "{game}");
        }
        for odd in [
            "1.21.1 optifine",
            " 1.21.1",
            "1.21.1  fabric",
            "../x",
            "1.21.1 fabric x",
        ] {
            assert!(!act("new_installation", odd).fits(false), "{odd}");
        }
        for (kind, ok, odd) in [
            ("window_size", "1920x1080", "1920x1080x2"),
            ("window_size", "1280x720", "100x100"),
            ("rename_installation", "Survival 2", "../x"),
            ("wear_cosmetic", "Fox ears", ""),
            ("wear_cape", "Migrator", "a/b"),
            ("backup_world", "My World", ""),
            ("during_game", "keep_open", "quit"),
        ] {
            assert!(act(kind, ok).fits(false), "{kind} {ok}");
            assert!(!act(kind, odd).fits(false), "{kind} {odd}");
        }
        assert!(!act("window_size", "01920x1080").fits(false));
        let named = |place: &str| Act {
            place: place.into(),
            ..act("memory", "4096")
        };
        assert!(named("Survival 2").fits(false));
        assert!(!named(" Survival").fits(false));
        assert!(!named("a\nb").fits(false));
        assert!(!named(&"x".repeat(65)).fits(false));
        assert!(!act("chat_sound", "loud").fits(false));
        assert!(act("open_folder", "screenshots").fits(false));
        assert!(!act("open_folder", "/etc").fits(false));
        assert!(act("java", "21").fits(false));
        assert!(!act("java", "22").fits(false));
        assert!(needs_project("install"));
        assert!(!needs_project("theme"));
        // Unknown fields refuse the whole action.
        assert!(serde_json::from_str::<Act>(r#"{"kind":"theme","value":"dark","x":1}"#).is_err());
    }

    #[test]
    fn the_game_fits_only_in_its_shape() {
        let good = Game {
            os: "windows".into(),
            launcher: "1.0.9-beta".into(),
            version: Some("1.21.4".into()),
            loader: Some("fabric".into()),
            mods: Some(12),
        };
        assert!(good.fits());
        assert!(
            !Game {
                os: "beos".into(),
                ..good.clone()
            }
            .fits()
        );
        assert!(
            !Game {
                launcher: "<b>".into(),
                ..good.clone()
            }
            .fits()
        );
        assert!(
            !Game {
                loader: Some("Fabric".into()),
                ..good.clone()
            }
            .fits()
        );
        assert!(
            !Game {
                version: Some("x".repeat(41)),
                ..good.clone()
            }
            .fits()
        );
        assert!(
            !Game {
                mods: Some(MAX_MODS + 1),
                ..good
            }
            .fits()
        );
        assert!(
            serde_json::from_str::<Game>(r#"{"os":"linux","launcher":"1","nick":"x"}"#).is_err()
        );
    }
}
