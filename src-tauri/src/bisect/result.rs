//! What a crash search found, kept beside the crash's own run: the
//! crash report sends it, and the crash service shows it in the crash's group.
//!
//! Only fixed words, mod ids and numbers: never a file name, a title or a path.

use std::path::Path;

use serde::{Deserialize, Serialize};

use super::groups::clean_id;
use super::{End, MAX_RUNS, Outcome};

/// The file in the crashed run's log folder.
pub const FILE: &str = "crash-search.json";
/// Mods a result names at most: a search finds one or a pair, so more is junk.
pub const MAX_MODS: usize = 4;
const MAX_BYTES: u64 = 4 * 1024;

/// A search's end as the report says it.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct Record {
    /// `found`, `not_mods`, `not_again` or `stopped`.
    pub end: String,
    /// The ids of the mods found (`found` only).
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub mods: Vec<String>,
    /// Each found mod's own version, in the order of `mods`; empty when the jar
    /// names none (the crash service makes known broken versions of them).
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub versions: Vec<String>,
    pub runs: u32,
}

pub const ENDS: [&str; 4] = ["found", "not_mods", "not_again", "stopped"];

impl Record {
    pub fn of(outcome: &Outcome) -> Self {
        let (end, found): (_, Vec<(String, String)>) = match &outcome.end {
            End::Found { mods } => (
                "found",
                mods.iter()
                    .filter_map(|m| {
                        let id = m.id.as_deref().and_then(clean_id)?;
                        let version = m
                            .version
                            .as_deref()
                            .filter(|v| crate::mods::broken::version(v))
                            .unwrap_or_default();
                        Some((id, version.to_owned()))
                    })
                    .take(MAX_MODS)
                    .collect(),
            ),
            End::NotMods => ("not_mods", Vec::new()),
            End::NotAgain => ("not_again", Vec::new()),
            End::Stopped { .. } => ("stopped", Vec::new()),
        };
        let versions: Vec<String> = if found.iter().any(|(_, v)| !v.is_empty()) {
            found.iter().map(|(_, v)| v.clone()).collect()
        } else {
            Vec::new()
        };
        Self {
            end: end.to_owned(),
            mods: found.into_iter().map(|(id, _)| id).collect(),
            versions,
            runs: outcome.runs.min(MAX_RUNS),
        }
    }

    /// Whether it is one this launcher writes.
    pub fn is_sound(&self) -> bool {
        ENDS.contains(&self.end.as_str())
            && (self.end == "found" || self.mods.is_empty())
            && self.mods.len() <= MAX_MODS
            && self
                .mods
                .iter()
                .all(|m| clean_id(m).as_deref() == Some(m.as_str()))
            && (self.versions.is_empty() || self.versions.len() == self.mods.len())
            && self
                .versions
                .iter()
                .all(|v| v.is_empty() || crate::mods::broken::version(v))
            && self.runs <= MAX_RUNS
    }

    /// The word of the anonymous counts: found, none or stopped.
    pub fn stats_word(&self) -> &'static str {
        match self.end.as_str() {
            "found" => "found",
            "stopped" => "stopped",
            _ => "none",
        }
    }

    /// Writes the record into the crashed run's log folder, when it is still
    /// kept; nothing else is created.
    pub fn save(&self, logs: &Path) {
        if !std::fs::symlink_metadata(logs).is_ok_and(|m| m.is_dir()) {
            return;
        }
        if let Ok(text) = serde_json::to_vec_pretty(self) {
            let _ = crate::storage::atomic::write(&logs.join(FILE), &text);
        }
    }

    /// The record of a run, when one is there and sound.
    pub fn load(logs: &Path) -> Option<Self> {
        use std::io::Read as _;
        let path = logs.join(FILE);
        let meta = std::fs::symlink_metadata(&path).ok()?;
        if !meta.is_file() || meta.len() > MAX_BYTES {
            return None;
        }
        let mut text = String::new();
        std::fs::File::open(&path)
            .ok()?
            .take(MAX_BYTES)
            .read_to_string(&mut text)
            .ok()?;
        serde_json::from_str::<Self>(&text)
            .ok()
            .filter(Self::is_sound)
    }
}
