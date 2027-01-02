//! Mod loaders: Fabric, Quilt, Forge, NeoForge and OptiFine, and for old
//! game versions Legacy Fabric, LiteLoader and Cleanroom.
//!
//! An installation can run a mod loader on top of a vanilla version. The loader's
//! version profile inherits from the vanilla descriptor: the launcher merges the
//! two into one plan instead of guessing. Every file is still verified by SHA-1
//! before use:
//!
//! - Fabric, Quilt and Legacy Fabric publish a version profile through their meta services;
//!   libraries without a published hash are pinned by their Maven `.sha1` file.
//! - Forge and NeoForge publish an installer jar, pinned by its Maven `.sha1`
//!   file. It holds the version profile, the install profile and the binary
//!   patches; its processors build the patched game with the private Java runtime
//!   (see [`processors`]).
//! - OptiFine on its own comes from the mods catalog, pinned by its SHA-256;
//!   its jar is also its installer (see [`optifine`]).
//!
//! What was resolved is stored once as a launcher-owned [`manifest::LoaderManifest`]
//! under its SHA-1, which the install lock names, so Repair and launch re-derive
//! the exact same plan without the network.

pub mod binpatch;
mod classfile;
pub mod coordinate;
pub mod deflate;
mod jar;
pub mod jarmods;
pub mod labymod;
pub mod legacy_forge;
pub mod liteloader;
pub mod lwjgl3ify;
pub mod lzma;
pub mod manifest;
pub mod meta;
pub mod modloader;
mod names;
pub mod optifine;
mod pool;
pub mod processors;
pub mod refused;
mod renamer;
mod splitter;
pub mod tools;

use std::cmp::Ordering;

use serde::{Deserialize, Serialize};

use crate::error::{LauncherError, LauncherResult};

/// The supported mod loaders.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum LoaderKind {
    Fabric,
    Quilt,
    /// Fabric for game versions before 1.14, from Legacy Fabric's meta.
    #[serde(rename = "legacyfabric")]
    LegacyFabric,
    Forge,
    #[serde(rename = "neoforge")]
    NeoForge,
    /// OptiFine on its own, without Forge.
    #[serde(rename = "optifine")]
    OptiFine,
    /// LiteLoader on its own, from the builds pinned in
    /// `shared/liteloader.json`.
    #[serde(rename = "liteloader")]
    LiteLoader,
    /// Cleanroom: Forge 1.12.2 on LWJGL 3 and a current Java, from its
    /// installer on CleanroomMC's Maven repository.
    #[serde(rename = "cleanroom")]
    Cleanroom,
    /// Ornithe: Fabric Loader on Alpha, Beta and releases before 1.14, with
    /// Ornithe's intermediary mappings, from its meta.
    #[serde(rename = "ornithe")]
    Ornithe,
    /// Ornithe with Quilt Loader in place of Fabric's.
    #[serde(rename = "ornithequilt")]
    OrnitheQuilt,
    /// Babric: Fabric Loader on Beta 1.7.3 with its own mappings and LWJGL,
    /// from its meta.
    #[serde(rename = "babric")]
    Babric,
    /// Risugami's ModLoader: a jar mod for Alpha, Beta and releases up to
    /// 1.6.2, from the builds pinned in `shared/modloader.json`.
    #[serde(rename = "modloader")]
    ModLoader,
    /// Forge 1.7.10 on LWJGL 3 and a current Java (GT New Horizons): the
    /// launch profile that lwjgl3ify carries in its own jar, from GTNH's Maven.
    #[serde(rename = "lwjgl3ify")]
    Lwjgl3ify,
    /// LabyMod's client, from the builds pinned in `shared/labymod.json`: a
    /// whole game profile on LWJGL 3 that brings its own libraries.
    #[serde(rename = "labymod")]
    LabyMod,
}

impl LoaderKind {
    pub const ALL: [Self; 14] = [
        Self::Fabric,
        Self::Quilt,
        Self::LegacyFabric,
        Self::Forge,
        Self::NeoForge,
        Self::OptiFine,
        Self::LiteLoader,
        Self::Cleanroom,
        Self::Ornithe,
        Self::OrnitheQuilt,
        Self::Babric,
        Self::ModLoader,
        Self::Lwjgl3ify,
        Self::LabyMod,
    ];

    pub fn as_str(self) -> &'static str {
        match self {
            Self::Fabric => "fabric",
            Self::Quilt => "quilt",
            Self::LegacyFabric => "legacyfabric",
            Self::Forge => "forge",
            Self::NeoForge => "neoforge",
            Self::OptiFine => "optifine",
            Self::LiteLoader => "liteloader",
            Self::Cleanroom => "cleanroom",
            Self::Ornithe => "ornithe",
            Self::OrnitheQuilt => "ornithequilt",
            Self::Babric => "babric",
            Self::ModLoader => "modloader",
            Self::Lwjgl3ify => "lwjgl3ify",
            Self::LabyMod => "labymod",
        }
    }

    /// Product name, for logs.
    pub fn name(self) -> &'static str {
        match self {
            Self::Fabric => "Fabric",
            Self::Quilt => "Quilt",
            Self::LegacyFabric => "Legacy Fabric",
            Self::Forge => "Forge",
            Self::NeoForge => "NeoForge",
            Self::OptiFine => "OptiFine",
            Self::LiteLoader => "LiteLoader",
            Self::Cleanroom => "Cleanroom",
            Self::Ornithe => "Ornithe",
            Self::OrnitheQuilt => "Ornithe Quilt",
            Self::Babric => "Babric",
            Self::ModLoader => "ModLoader",
            Self::Lwjgl3ify => "lwjgl3ify",
            Self::LabyMod => "LabyMod",
        }
    }

    /// Whether the loader ships an installer whose processors must run.
    pub fn uses_installer(self) -> bool {
        matches!(
            self,
            Self::Forge | Self::NeoForge | Self::OptiFine | Self::Cleanroom
        )
    }

    /// The loader that runs on this game version: Fabric's own loader on a
    /// release before 1.14 (`fabric-loader` in a `.mrpack`, Prism's
    /// `net.fabricmc.fabric-loader`) is installed through Legacy Fabric.
    pub fn for_game(self, game: &str) -> Self {
        if self == Self::Fabric && legacy_fabric_game(game) {
            Self::LegacyFabric
        } else {
            self
        }
    }

    /// Whether the loader runs a game made for LWJGL 2 on LWJGL 3 of its own, which
    /// brings every native (Cleanroom, lwjgl3ify).
    pub fn brings_lwjgl_3(self) -> bool {
        matches!(self, Self::Cleanroom | Self::Lwjgl3ify | Self::LabyMod)
    }

    /// Whether mods can be added: OptiFine on its own takes none, and LabyMod takes
    /// its own addons, which it installs in the game.
    pub fn takes_mods(self) -> bool {
        !matches!(self, Self::OptiFine | Self::LabyMod)
    }
}

/// A loader and the exact loader version an installation runs.
#[derive(Debug, Clone, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct LoaderChoice {
    pub kind: LoaderKind,
    /// The loader's own version id: `0.16.14` for Fabric, `1.21.1-52.1.0` (the
    /// Maven version) for Forge, `21.1.262` for NeoForge, `1.21.1_HD_U_J1` (the
    /// game version and the edition) for OptiFine.
    pub version: String,
}

impl LoaderChoice {
    pub fn validate(&self) -> LauncherResult<()> {
        if valid_version(&self.version) {
            Ok(())
        } else {
            Err(LauncherError::invalid_input(
                "Choose a mod loader version from the list.",
            ))
        }
    }
}

/// Loader and game version ids: 1–64 characters of letters, digits and `.+_-`,
/// starting with a letter or digit. They become URL path segments and Maven
/// versions, so nothing else is accepted.
pub fn valid_version(version: &str) -> bool {
    (1..=64).contains(&version.len())
        && version
            .bytes()
            .next()
            .is_some_and(|b| b.is_ascii_alphanumeric())
        && version
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || matches!(b, b'.' | b'+' | b'_' | b'-'))
}

/// A release Legacy Fabric serves rather than Fabric: `1.3` to `1.13.2`
/// Snapshots and later releases are Fabric's.
pub fn legacy_fabric_game(game: &str) -> bool {
    let mut parts = game.split('.');
    let (Some("1"), Some(minor)) = (parts.next(), parts.next()) else {
        return false;
    };
    let patch_ok = parts.next().is_none_or(|p| p.parse::<u32>().is_ok()) && parts.next().is_none();
    patch_ok && minor.parse::<u32>().is_ok_and(|m| (3..=13).contains(&m))
}

/// Orders version strings the way people read them: numeric runs compare as
/// numbers, and a pre-release (`-beta.2`, `-rc-1`) comes before its release.
pub fn compare_versions(a: &str, b: &str) -> Ordering {
    let (a_base, a_pre) = a.split_once('-').map_or((a, None), |(x, y)| (x, Some(y)));
    let (b_base, b_pre) = b.split_once('-').map_or((b, None), |(x, y)| (x, Some(y)));
    compare_tokens(a_base, b_base).then_with(|| match (a_pre, b_pre) {
        (None, None) => Ordering::Equal,
        (None, Some(_)) => Ordering::Greater,
        (Some(_), None) => Ordering::Less,
        (Some(x), Some(y)) => compare_tokens(x, y),
    })
}

fn compare_tokens(a: &str, b: &str) -> Ordering {
    let mut a = tokens(a).into_iter();
    let mut b = tokens(b).into_iter();
    loop {
        match (a.next(), b.next()) {
            (None, None) => return Ordering::Equal,
            (None, Some(_)) => return Ordering::Less,
            (Some(_), None) => return Ordering::Greater,
            (Some(x), Some(y)) => {
                let order = match (x.parse::<u64>(), y.parse::<u64>()) {
                    (Ok(x), Ok(y)) => x.cmp(&y),
                    (Ok(_), Err(_)) => Ordering::Greater,
                    (Err(_), Ok(_)) => Ordering::Less,
                    (Err(_), Err(_)) => x.cmp(y),
                };
                if order != Ordering::Equal {
                    return order;
                }
            }
        }
    }
}

/// Alternating digit and non-digit runs, separators dropped.
fn tokens(text: &str) -> Vec<&str> {
    let mut out = Vec::new();
    let mut start = None;
    let mut digits = false;
    for (i, c) in text.char_indices() {
        if !c.is_ascii_alphanumeric() {
            if let Some(s) = start.take() {
                out.push(&text[s..i]);
            }
            continue;
        }
        match start {
            Some(s) if c.is_ascii_digit() != digits => {
                out.push(&text[s..i]);
                start = Some(i);
            }
            Some(_) => {}
            None => start = Some(i),
        }
        digits = c.is_ascii_digit();
    }
    if let Some(s) = start {
        out.push(&text[s..]);
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn versions_order_numerically_with_prereleases_first() {
        let mut list = vec![
            "0.20.0-beta.9",
            "0.24.0",
            "0.20.0",
            "0.9.1",
            "0.20.0-beta.10",
            "0.20.2-beta.1",
            "0.16.14",
        ];
        list.sort_by(|a, b| compare_versions(a, b));
        assert_eq!(
            list,
            [
                "0.9.1",
                "0.16.14",
                "0.20.0-beta.9",
                "0.20.0-beta.10",
                "0.20.0",
                "0.20.2-beta.1",
                "0.24.0"
            ]
        );
        assert_eq!(
            compare_versions("26.1.2.122", "26.1.0.9"),
            Ordering::Greater
        );
        assert_eq!(
            compare_versions("1.21.1-52.1.0", "1.21.1-52.0.40"),
            Ordering::Greater
        );
    }

    #[test]
    fn old_releases_take_legacy_fabric() {
        for old in ["1.8.9", "1.12.2", "1.13.2", "1.3.1", "1.7"] {
            assert!(legacy_fabric_game(old), "{old}");
            assert_eq!(LoaderKind::Fabric.for_game(old), LoaderKind::LegacyFabric);
        }
        for new in [
            "1.14",
            "1.21.1",
            "26.1",
            "18w43b",
            "1.2.5",
            "1.12.2-pre1",
            "1.8.9.1",
            "1.x",
            "",
        ] {
            assert!(!legacy_fabric_game(new), "{new}");
            assert_eq!(LoaderKind::Fabric.for_game(new), LoaderKind::Fabric);
        }
        assert_eq!(LoaderKind::Forge.for_game("1.8.9"), LoaderKind::Forge);
        assert_eq!(LoaderKind::Quilt.for_game("1.8.9"), LoaderKind::Quilt);
        let json = serde_json::to_string(&LoaderKind::LegacyFabric).unwrap();
        assert_eq!(json, "\"legacyfabric\"");
    }

    #[test]
    fn loader_versions_are_plain_ids() {
        for good in ["0.16.14", "1.21.1-52.1.0", "21.1.262", "0.15.5+mixin.0.8.7"] {
            assert!(valid_version(good), "{good}");
        }
        for bad in ["", "../x", "1.0/2", "-1", "a b", "1.0?x", &"9".repeat(65)] {
            assert!(!valid_version(bad), "{bad}");
        }
        let json = serde_json::to_string(&LoaderKind::NeoForge).unwrap();
        assert_eq!(json, "\"neoforge\"");
        let json = serde_json::to_string(&LoaderKind::OptiFine).unwrap();
        assert_eq!(json, "\"optifine\"");
    }
}
