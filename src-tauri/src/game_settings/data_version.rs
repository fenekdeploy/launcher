//! The data version of an installation's game: the number its `options.txt` starts
//! with (`version:`), which a new file the launcher writes must carry so the game
//! does not take it for an old one and "upgrade" what is already new.

use std::io::Read;

use chrono::{DateTime, Utc};

use crate::install::descriptor::MAX_DESCRIPTOR_BYTES;
use crate::storage::models::{ArtifactRole, InstallLock};
use crate::storage::paths::{DataRoot, InstanceId, SafeName};
use crate::storage::reconcile::{self, LockState};

/// The longest `version.json` read from a game jar.
const MAX_VERSION_JSON: u64 = 64 * 1024;

/// Releases from 1.10 (the first with the line) to 1.13.2, whose jars carry no
/// `version.json`. From 1.14 the jar says it.
const RELEASES: &[(&str, u32)] = &[
    ("1.10", 510),
    ("1.10.1", 511),
    ("1.10.2", 512),
    ("1.11", 819),
    ("1.11.1", 921),
    ("1.11.2", 922),
    ("1.12", 1139),
    ("1.12.1", 1241),
    ("1.12.2", 1343),
    ("1.13", 1519),
    ("1.13.1", 1628),
    ("1.13.2", 1631),
];

/// Games released in this span write no `version:` line and keep sound and music
/// as volumes: from Beta 1.1_01 to 1.9.4. It names the games no rule of
/// [`of_name`] knows, such as April Fools versions and snapshots of those years.
const NO_LINE_FROM: &str = "2010-12-21T22:00:00Z";
const NO_LINE_UNTIL: &str = "2016-05-10T10:17:16Z";

/// The number a new `options.txt` of this game starts with: `Some(0)` for a game
/// before 1.10 that writes no line, `None` when not known (the launcher then makes
/// no new file and waits for the game's own).
pub fn of(root: &DataRoot, id: InstanceId, version_id: &str) -> Option<u32> {
    let lock = match reconcile::read_lock(&root.install_lock(id)) {
        Ok(LockState::Complete(lock)) => Some(lock),
        _ => None,
    };
    if let Some(data) = lock.as_ref().and_then(|lock| from_jar(root, lock)) {
        return Some(data);
    }
    of_name(version_id).or_else(|| lock.and_then(|lock| from_release_time(root, &lock)))
}

/// From the version's name alone.
pub fn of_name(version_id: &str) -> Option<u32> {
    if let Some((_, data)) = RELEASES.iter().find(|(name, _)| *name == version_id) {
        return Some(*data);
    }
    // 1.0 to 1.9.4 and their minor releases, and the betas from b1.1: no line.
    if let Some(rest) = version_id.strip_prefix("1.") {
        let minor = rest.split('.').next().and_then(|m| m.parse::<u32>().ok());
        let plain = rest.bytes().all(|b| b.is_ascii_digit() || b == b'.');
        return (plain && minor.is_some_and(|m| m < 10)).then_some(0);
    }
    if let Some(rest) = version_id.strip_prefix("b1.") {
        let minor = rest
            .split(['.', '_'])
            .next()
            .and_then(|m| m.parse::<u32>().ok());
        return minor.is_some_and(|m| m >= 1).then_some(0);
    }
    None
}

fn from_jar(root: &DataRoot, lock: &InstallLock) -> Option<u32> {
    world_version(&jar_version_json(root, lock)?)
}

/// The `version.json` inside the game jar of an installed game (1.14 on).
fn jar_version_json(root: &DataRoot, lock: &InstallLock) -> Option<String> {
    let client = lock
        .artifacts
        .iter()
        .find(|a| a.role == ArtifactRole::Client)?;
    // Paths in the lock are relative to the data root and never climb out of it.
    if client
        .path
        .split('/')
        .any(|part| part == ".." || part.is_empty())
    {
        return None;
    }
    let path = root.path().join(&client.path);
    let file = std::fs::File::open(path).ok()?;
    let mut jar = zip::ZipArchive::new(std::io::BufReader::new(file)).ok()?;
    let entry = jar.by_name("version.json").ok()?;
    if entry.size() > MAX_VERSION_JSON {
        return None;
    }
    let mut text = String::new();
    entry
        .take(MAX_VERSION_JSON)
        .read_to_string(&mut text)
        .ok()?;
    Some(text)
}

/// The resource pack format a game takes as its own.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum PackFormat {
    /// One number, `pack_format` (1.14 to 1.21.8).
    Single(u32),
    /// A major version, `min_format` and `max_format` (1.21.9 on).
    Major(u32),
}

/// The resource pack format of an installation's game, read from its jar: `None` when
/// the game is not installed or its jar does not say (before 1.14).
pub fn resource_pack_format(root: &DataRoot, id: InstanceId) -> Option<PackFormat> {
    match reconcile::read_lock(&root.install_lock(id)) {
        Ok(LockState::Complete(lock)) => pack_format(&jar_version_json(root, &lock)?),
        _ => None,
    }
}

/// The resource pack format of a jar's `version.json`.
pub fn pack_format(text: &str) -> Option<PackFormat> {
    let value: serde_json::Value = serde_json::from_str(text).ok()?;
    let pack = value.get("pack_version")?;
    let number = |key: &str| {
        pack.get(key)
            .and_then(serde_json::Value::as_u64)
            .and_then(|n| u32::try_from(n).ok())
    };
    if let Some(major) = number("resource_major") {
        return (65..100_000)
            .contains(&major)
            .then_some(PackFormat::Major(major));
    }
    if let Some(single) = number("resource") {
        return (1..65)
            .contains(&single)
            .then_some(PackFormat::Single(single));
    }
    // 1.14 to 1.17 write the number alone.
    let single = pack.as_u64().and_then(|n| u32::try_from(n).ok())?;
    (1..65)
        .contains(&single)
        .then_some(PackFormat::Single(single))
}

/// `Some(0)` for a game whose version file dates it between Beta 1.1_01 and 1.9.4.
fn from_release_time(root: &DataRoot, lock: &InstallLock) -> Option<u32> {
    let name = SafeName::parse(&lock.version_id).ok()?;
    let file = std::fs::File::open(root.version_descriptor(&name, &lock.descriptor.sha1)).ok()?;
    let mut text = String::new();
    file.take(MAX_DESCRIPTOR_BYTES as u64 + 1)
        .read_to_string(&mut text)
        .ok()?;
    if text.len() > MAX_DESCRIPTOR_BYTES {
        return None;
    }
    released_without_line(&text).then_some(0)
}

/// Whether the `releaseTime` of a version file falls in the span of games that
/// write no `version:` line.
pub fn released_without_line(text: &str) -> bool {
    let Ok(value) = serde_json::from_str::<serde_json::Value>(text) else {
        return false;
    };
    let Some(time) = value
        .get("releaseTime")
        .and_then(serde_json::Value::as_str)
        .filter(|t| t.len() <= 40)
        .and_then(|t| DateTime::parse_from_rfc3339(t).ok())
    else {
        return false;
    };
    let time = time.with_timezone(&Utc);
    let bound = |t: &str| DateTime::parse_from_rfc3339(t).map(|t| t.with_timezone(&Utc));
    matches!(
        (bound(NO_LINE_FROM), bound(NO_LINE_UNTIL)),
        (Ok(from), Ok(until)) if from <= time && time <= until
    )
}

/// `world_version` of a jar's `version.json`.
pub fn world_version(text: &str) -> Option<u32> {
    let value: serde_json::Value = serde_json::from_str(text).ok()?;
    let data = value.get("world_version")?.as_u64()?;
    u32::try_from(data)
        .ok()
        .filter(|d| (1..1_000_000).contains(d))
}
