//! A crash in the world: which mod, which world. When nothing in the
//! installation changed since the last good game, the crash is most likely a mod's bug
//! with one thing in one world, and the player needs the mod's name and the world, not
//! a list of settings.
//!
//! The mod comes from, in this order: the namespace of the entity or block the report
//! names (`alexsmobs:crow`), the stack's first frame in a mod's own classes (the jar's
//! packages, from the launch's record: Fabric and Quilt name no suspects; NeoForge and
//! Forge name a frame's mod), the mod of a
//! Mixin handler in a game frame (`handler$zza000$alexsmobs$tick`), and Forge's
//! Suspected Mods. The world is the one of `saves/` the game opened during the run.

use std::path::Path;
use std::sync::LazyLock;
use std::time::SystemTime;

use regex::Regex;
use serde::{Deserialize, Serialize};

use crate::launch::fingerprint::ModPrint;

/// How the mod was found, most certain first.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum FoundBy {
    /// The entity's or block's own namespace.
    Thing,
    /// A stack frame in the mod's own classes.
    Stack,
    /// A Mixin handler of the mod in the game's code.
    Mixin,
    /// The loader's Suspected Mods.
    Suspect,
}

/// The mod a crash in the world points at.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct WorldMod {
    pub id: String,
    /// What the player knows it by.
    pub name: String,
    /// Its file (`mods/…`, as when on); none for a mod the folder does not have.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub file: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub version: Option<String>,
    /// The catalog's project, for "Update the mod".
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub project: Option<String>,
    pub by: FoundBy,
}

/// Where and in what a crash in the world happened.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct InWorld {
    /// The world's name, as the crash report gives it (`Level name`); none on a server
    /// or when unknown.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub world: Option<String>,
    /// Its folder in `saves/`, the one the game opened during the run: what a copy of it
    /// is kept and restored by.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub folder: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[serde(rename = "mod")]
    pub culprit: Option<WorldMod>,
}

/// Namespaces that are the game's or a loader's own, never a mod to blame.
const NOT_MODS: &[&str] = &[
    "minecraft",
    "forge",
    "neoforge",
    "fml",
    "fabric",
    "fabricloader",
    "quilt",
    "java",
    "mixin",
];

/// Packages that are the game's, Java's or a loader's: their frames say nothing.
const NOT_MOD_PACKAGES: &[&str] = &[
    "net.minecraft",
    "com.mojang",
    "java.",
    "javax.",
    "jdk.",
    "sun.",
    "org.spongepowered",
    "org.objectweb",
    "net.fabricmc",
    "org.quiltmc",
    "net.neoforged",
    "net.minecraftforge",
    "cpw.mods",
    "org.apache",
    "com.google",
    "io.netty",
    "it.unimi",
    "org.lwjgl",
    "com.llamalad7",
];

/// Most report lines looked at, and the longest line.
const MAX_LINES: usize = 4000;
const MAX_LINE: usize = 2000;
/// Longest world folder name shown.
const MAX_WORLD: usize = 120;

fn find_mod<'a>(mods: &'a [ModPrint], id: &str) -> Option<&'a ModPrint> {
    mods.iter().find(|m| m.id.as_deref() == Some(id))
}

fn named(m: &ModPrint, by: FoundBy) -> Option<WorldMod> {
    Some(WorldMod {
        id: m.id.clone()?,
        name: m.shown(),
        file: Some(m.file.path.clone()),
        version: m.version.clone(),
        project: m.project.clone(),
        by,
    })
}

fn valid_id(id: &str) -> bool {
    (1..=64).contains(&id.len())
        && id
            .bytes()
            .all(|b| b.is_ascii_lowercase() || b.is_ascii_digit() || b"_-.".contains(&b))
}

/// The mod of a stack frame's class: the mod whose packages are the longest start of it.
fn mod_of_class<'a>(mods: &'a [ModPrint], class: &str) -> Option<&'a ModPrint> {
    if NOT_MOD_PACKAGES.iter().any(|p| class.starts_with(p)) {
        return None;
    }
    mods.iter()
        .filter(|m| m.id.is_some())
        .filter_map(|m| {
            m.packages
                .iter()
                .filter(|p| class.starts_with(p.as_str()) && class[p.len()..].starts_with('.'))
                .map(|p| p.len())
                .max()
                .map(|len| (len, m))
        })
        .max_by_key(|(len, _)| *len)
        .map(|(_, m)| m)
}

/// The mod the crash points at, from the diagnosis's thing and suspects and the report.
pub fn culprit(
    entity_or_block: Option<&str>,
    suspects: &[String],
    report: &[String],
    mods: &[ModPrint],
) -> Option<WorldMod> {
    static FRAME: LazyLock<Regex> =
        LazyLock::new(|| super::re(r"^\s*at\s+(?:[\w.$@+-]*/)*([A-Za-z_$][\w.$]*)\.[\w$<>]+\("));
    static HANDLER: LazyLock<Regex> =
        LazyLock::new(|| super::re(r"\$(?:zz[a-z]\d+|[a-z]{3}\d{3})\$([a-z][a-z0-9_]{1,63})\$"));
    // NeoForge and Forge name the mod of a frame: `TRANSFORMER/alexsmobs@1.22.9/…`.
    static MODULE: LazyLock<Regex> =
        LazyLock::new(|| super::re(r"^\s*at\s+[A-Z]+/([a-z][a-z0-9_]{1,63})@"));
    static SUSPECT: LazyLock<Regex> = LazyLock::new(|| super::re(r"\(([a-z][a-z0-9_.-]*)\)$"));
    // The thing's own namespace: `alexsmobs:crow`.
    if let Some(thing) = entity_or_block
        && let Some((namespace, _)) = thing.split_once(':')
        && valid_id(namespace)
        && !NOT_MODS.contains(&namespace)
        && let Some(found) = find_mod(mods, namespace).and_then(|m| named(m, FoundBy::Thing))
    {
        return Some(found);
    }
    let lines = report
        .iter()
        .take(MAX_LINES)
        .filter(|l| l.len() <= MAX_LINE);
    let mut mixin: Option<WorldMod> = None;
    for line in lines {
        let Some(c) = FRAME.captures(line) else {
            continue;
        };
        let by_module = MODULE
            .captures(line)
            .filter(|m| !NOT_MODS.contains(&&m[1]))
            .and_then(|m| find_mod(mods, &m[1]));
        if let Some(m) = by_module
            .or_else(|| mod_of_class(mods, &c[1]))
            .and_then(|m| named(m, FoundBy::Stack))
        {
            return Some(m);
        }
        if mixin.is_none()
            && let Some(h) = HANDLER.captures(line)
            && !NOT_MODS.contains(&&h[1])
        {
            mixin = find_mod(mods, &h[1]).and_then(|m| named(m, FoundBy::Mixin));
        }
    }
    if mixin.is_some() {
        return mixin;
    }
    suspects.iter().find_map(|s| {
        let id = SUSPECT.captures(s)?[1].to_owned();
        find_mod(mods, &id).and_then(|m| named(m, FoundBy::Suspect))
    })
}

/// The world's name in the crash report: its first `Level name:`.
pub fn level_name(report: &[String]) -> Option<String> {
    report.iter().take(MAX_LINES).find_map(|line| {
        let name = line.trim_start().strip_prefix("Level name: ")?.trim();
        let name: String = name
            .chars()
            .filter(|c| !c.is_control() && !crate::launch::fingerprint::is_direction_mark(*c))
            .take(MAX_WORLD)
            .collect();
        (!name.is_empty()).then_some(name)
    })
}

/// The world of `saves/` the game opened during the run: the one whose `level.dat` or
/// `session.lock` was written last since it started. Folder names only; links are not
/// followed.
pub fn world_of_run(game_dir: &Path, since: SystemTime) -> Option<String> {
    let saves = game_dir.join("saves");
    let entries = std::fs::read_dir(&saves).ok()?;
    let mut best: Option<(SystemTime, String)> = None;
    for entry in entries.filter_map(Result::ok).take(10_000) {
        let Ok(meta) = entry.path().symlink_metadata() else {
            continue;
        };
        if !meta.is_dir() {
            continue;
        }
        let Ok(name) = entry.file_name().into_string() else {
            continue;
        };
        let written = ["session.lock", "level.dat"]
            .iter()
            .filter_map(|f| std::fs::symlink_metadata(entry.path().join(f)).ok())
            .filter_map(|m| m.modified().ok())
            .max();
        if let Some(written) = written.filter(|w| *w >= since)
            && best.as_ref().is_none_or(|(t, _)| written > *t)
        {
            best = Some((written, name));
        }
    }
    best.map(|(_, name)| {
        name.chars()
            .filter(|c| !c.is_control() && !crate::launch::fingerprint::is_direction_mark(*c))
            .take(MAX_WORLD)
            .collect()
    })
}

/// The kept diagnosis (`diagnosis.json`) as a report may carry it: no world
/// name or folder, and of the changes only those about mods, the loader, the game and
/// Java; what is not such a record is given back as it is.
pub fn for_report(kept: &str) -> String {
    let Ok(mut value) = serde_json::from_str::<serde_json::Value>(kept) else {
        return kept.to_owned();
    };
    let Some(diagnosis) = value.get_mut("diagnosis").and_then(|d| d.as_object_mut()) else {
        return kept.to_owned();
    };
    if let Some(in_world) = diagnosis.get_mut("inWorld").and_then(|w| w.as_object_mut()) {
        in_world.remove("world");
        in_world.remove("folder");
    }
    if let Some(items) = diagnosis
        .get_mut("changes")
        .and_then(|c| c.get_mut("items"))
        .and_then(|i| i.as_array_mut())
    {
        items.retain(|item| {
            serde_json::from_value::<crate::launch::fingerprint::ChangeKind>(item["kind"].clone())
                .is_ok_and(|kind| kind.reported())
        });
    }
    serde_json::to_string_pretty(&value).unwrap_or_else(|_| kept.to_owned())
}

/// Kinds of crash that may happen inside a world, where the world and mod matter.
fn in_a_world(kind: super::CrashKind) -> bool {
    use super::CrashKind;
    matches!(
        kind,
        CrashKind::TickingEntity
            | CrashKind::TickingBlockEntity
            | CrashKind::GameCrash
            | CrashKind::ServerHang
            | CrashKind::WorldLoadFailed
    )
}

/// Adds to a crash's diagnosis what changed since the last good game and, for a crash
/// in a world, the world and the mod it points at.
pub fn attach(
    d: &mut super::CrashDiagnosis,
    record: Option<(
        crate::launch::fingerprint::RunChanges,
        crate::launch::fingerprint::Fingerprint,
    )>,
    game_dir: &Path,
    since: SystemTime,
    report: Option<&str>,
) {
    let (changes, start) = match record {
        Some((changes, start)) => (Some(changes), Some(start)),
        None => (None, None),
    };
    d.changes = changes;
    if !in_a_world(d.kind) || report.is_none() {
        return;
    }
    let lines: Vec<String> = report
        .unwrap_or_default()
        .lines()
        .take(MAX_LINES)
        .map(str::to_owned)
        .collect();
    let thing = d
        .details
        .get("entity")
        .or_else(|| d.details.get("block"))
        .map(String::as_str);
    let mods = start.as_ref().map_or(&[][..], |s| s.mods.as_slice());
    let folder = world_of_run(game_dir, since);
    let found = InWorld {
        world: level_name(&lines).or_else(|| folder.clone()),
        folder,
        culprit: culprit(thing, &d.suspects, &lines, mods),
    };
    if found != InWorld::default() {
        d.in_world = Some(found);
    }
}

#[cfg(test)]
#[path = "world_tests.rs"]
mod tests;
