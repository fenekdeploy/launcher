//! A world's FTB Quests progress: `ftbquests/<team uuid>.snbt` in the
//! save, one file per team. A player alone is a team of their own, named by
//! their UUID; a party has a UUID of its own and lists its players under
//! `player_data`. Read as the game wrote it, bounded like the book.

use std::collections::{HashMap, HashSet};
use std::fs;
use std::path::Path;

use serde_json::Value;

use super::book::{MAX_FILE, quest_id, read};
use super::snbt;

/// Team files looked at, at most.
const MAX_TEAMS: usize = 64;
/// Entries of one map of progress, at most.
const MAX_ENTRIES: usize = 50_000;

/// What a team did in a world.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Progress {
    pub completed: HashSet<String>,
    pub started: HashSet<String>,
    /// How far each task got, by task id.
    pub tasks: HashMap<String, u64>,
}

fn ids(value: Option<&Value>) -> HashSet<String> {
    value
        .and_then(Value::as_object)
        .into_iter()
        .flatten()
        .take(MAX_ENTRIES)
        .filter_map(|(id, _)| quest_id(id))
        .collect()
}

/// The progress in one team file's value.
pub fn from_value(value: &Value) -> Progress {
    Progress {
        completed: ids(value.get("completed")),
        started: ids(value.get("started")),
        tasks: value
            .get("task_progress")
            .and_then(Value::as_object)
            .into_iter()
            .flatten()
            .take(MAX_ENTRIES)
            .filter_map(|(id, n)| {
                let n = n.as_f64().filter(|f| f.is_finite() && *f > 0.0)?;
                Some((quest_id(id)?, n.min(1e12) as u64))
            })
            .collect(),
    }
}

/// The team files of a save, by name, with the UUID each is named by.
fn team_files(save: &Path) -> Vec<(uuid::Uuid, std::path::PathBuf)> {
    let dir = save.join("ftbquests");
    if !fs::symlink_metadata(&dir).is_ok_and(|m| m.is_dir()) {
        return Vec::new();
    }
    let mut out: Vec<_> = fs::read_dir(&dir)
        .map(|entries| {
            entries
                .flatten()
                .take(MAX_TEAMS * 4)
                .filter(|e| e.file_type().is_ok_and(|t| t.is_file()))
                .filter_map(|e| {
                    let name = e.file_name();
                    let stem = name.to_str()?.strip_suffix(".snbt")?;
                    Some((
                        uuid::Uuid::parse_str(stem).ok()?,
                        Path::new("ftbquests").join(&name),
                    ))
                })
                .collect()
        })
        .unwrap_or_default();
    out.sort();
    out.truncate(MAX_TEAMS);
    out
}

/// The team file at `relative` in the save: opened from above the save down,
/// through no link and never waiting on a pipe.
fn read_team(save: &Path, relative: &Path) -> Option<Value> {
    let mut budget = MAX_FILE;
    let file = crate::worlds::saves::open_in(save, relative).ok()??;
    snbt::parse(&read(file, MAX_FILE, &mut budget)?)
}

/// A team in a save: the UUID its file is named by, the players it lists
/// and what it did.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Team {
    pub id: uuid::Uuid,
    pub players: HashSet<uuid::Uuid>,
    pub progress: Progress,
}

/// Every team of a save with quest progress, by the UUID its file is named
/// by; a file that cannot be read is left out.
pub fn teams(save: &Path) -> Vec<Team> {
    team_files(save)
        .into_iter()
        .filter_map(|(id, path)| {
            let value = read_team(save, &path)?;
            let players = value
                .get("player_data")
                .and_then(Value::as_object)
                .into_iter()
                .flatten()
                .take(MAX_TEAMS * 4)
                .filter_map(|(key, _)| uuid::Uuid::parse_str(key).ok())
                .collect();
            Some(Team {
                id,
                players,
                progress: from_value(&value),
            })
        })
        .collect()
}

/// The team `player` plays in: a party that lists them, since FTB Teams
/// keeps a player's own team when they join one, else the team named by
/// their UUID.
pub fn team_of<'a>(teams: &'a [Team], player: &uuid::Uuid) -> Option<&'a Team> {
    teams
        .iter()
        .find(|t| t.id != *player && t.players.contains(player))
        .or_else(|| teams.iter().find(|t| t.id == *player))
}

/// The progress of `player`'s team in the save: the party that lists them,
/// else the team named by their UUID, else the only team there; none when
/// the world has no quest progress.
pub fn read_progress(save: &Path, player: Option<&uuid::Uuid>) -> Option<Progress> {
    let teams = teams(save);
    if let Some(found) = player.and_then(|p| team_of(&teams, p)) {
        return Some(found.progress.clone());
    }
    match teams.as_slice() {
        [only] => Some(only.progress.clone()),
        _ => None,
    }
}
