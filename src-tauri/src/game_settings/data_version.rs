//! The data version of an installation's game: the number its `options.txt` starts
//! with (`version:`), which a new file the launcher writes must carry so the game
//! does not take it for an old one and "upgrade" what is already new.

use std::io::Read;

use crate::storage::models::ArtifactRole;
use crate::storage::paths::{DataRoot, InstanceId};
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

/// The number a new `options.txt` of this game starts with: `Some(0)` for a game
/// before 1.10 that writes no line, `None` when not known (the launcher then makes
/// no new file and waits for the game's own).
pub fn of(root: &DataRoot, id: InstanceId, version_id: &str) -> Option<u32> {
    if let Some(data) = from_jar(root, id) {
        return Some(data);
    }
    of_name(version_id)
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

fn from_jar(root: &DataRoot, id: InstanceId) -> Option<u32> {
    let LockState::Complete(lock) = reconcile::read_lock(&root.install_lock(id)).ok()? else {
        return None;
    };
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
    world_version(&text)
}

/// `world_version` of a jar's `version.json`.
pub fn world_version(text: &str) -> Option<u32> {
    let value: serde_json::Value = serde_json::from_str(text).ok()?;
    let data = value.get("world_version")?.as_u64()?;
    u32::try_from(data)
        .ok()
        .filter(|d| (1..1_000_000).contains(d))
}
