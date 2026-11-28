//! The nicks an account had before: Minecraft shows none, so the
//! launcher keeps the last [`KEPT`] of each account it changed, in
//! `minecraft-nicks/<profile id>.json` in its data folder. What is read back
//! is checked again: only nicks Minecraft's rule allows, no repeats.

use std::path::{Path, PathBuf};

use super::api::is_nick;
use crate::storage::atomic;

/// Nicks kept per account.
pub const KEPT: usize = 10;
const MAX_BYTES: usize = 4 * 1024;

/// The file of one account, for a profile id of 32 hex digits only.
pub fn file(root: &Path, profile_id: &str) -> Option<PathBuf> {
    crate::skins::mojang::is_profile_id(profile_id).then(|| {
        root.join("minecraft-nicks")
            .join(format!("{profile_id}.json"))
    })
}

/// The account's earlier nicks, newest first; none for a missing or broken file.
pub fn load(file: &Path) -> Vec<String> {
    let Ok(bytes) = crate::skins::read_within(file, MAX_BYTES) else {
        return Vec::new();
    };
    let Ok(list) = serde_json::from_slice::<Vec<String>>(&bytes) else {
        return Vec::new();
    };
    let mut out: Vec<String> = Vec::new();
    for name in list {
        if is_nick(&name) && !out.iter().any(|n| n.eq_ignore_ascii_case(&name)) {
            out.push(name);
        }
        if out.len() == KEPT {
            break;
        }
    }
    out
}

/// Puts the nick the account had first, keeping [`KEPT`]; the nick it has now
/// is never listed.
pub fn remember(file: &Path, was: &str, now: &str) -> std::io::Result<()> {
    if !is_nick(was) {
        return Ok(());
    }
    let mut list = load(file);
    list.retain(|n| !n.eq_ignore_ascii_case(was) && !n.eq_ignore_ascii_case(now));
    list.insert(0, was.to_owned());
    list.truncate(KEPT);
    if let Some(dir) = file.parent() {
        std::fs::create_dir_all(dir)?;
    }
    let bytes = serde_json::to_vec(&list).map_err(std::io::Error::other)?;
    atomic::write(file, &bytes)
}
