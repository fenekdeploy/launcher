//! The feed's reminder about worlds without a recent backup.
//!
//! A world counts when it was played in the last 30 days (its `level.dat`
//! changed), changed after its newest backup, and that backup is older than
//! 14 days or there is none. A backup of the whole installation covers its
//! worlds. Nothing when the feed's card is off or every world is backed up
//! after each game anyway.

use std::path::Path;

use chrono::{DateTime, Duration, Utc};
use serde::{Deserialize, Serialize};

use super::store::{Scope, SnapshotInfo, Store};
use crate::error::LauncherResult;
use crate::state::AppState;
use crate::storage::paths::InstanceId;

/// Worlds last played longer ago are not asked about.
const PLAYED_WITHIN_DAYS: i64 = 30;
/// A backup this old, of a world played since, is reminded of.
const BACKUP_OLDER_THAN_DAYS: i64 = 14;
/// A world never backed up is asked about only once it is this old, so a new
/// world is not met by a reminder.
const NEW_WORLD_DAYS: i64 = 2;
/// Most worlds sent; the card shows one and counts the rest.
const MOST: usize = 20;
/// The first few carry their icon.
const ICONS: usize = 5;

/// A world to remind about, the one to show first first.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct WorldReminder {
    pub instance_id: InstanceId,
    pub instance_name: String,
    pub world: String,
    pub played_at: DateTime<Utc>,
    /// The newest backup of it (or of its whole installation); none yet.
    pub backed_up_at: Option<DateTime<Utc>>,
    /// The world's own `icon.png`, as the game made it.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub icon: Option<String>,
}

/// A world of an installation as found on disk.
#[derive(Debug, Clone)]
pub(crate) struct Found {
    pub instance_id: InstanceId,
    pub instance_name: String,
    pub world: String,
    pub played_at: DateTime<Utc>,
    /// When its folder was made, where the file system tells.
    pub created_at: Option<DateTime<Utc>>,
}

/// The worlds due a reminder, in order: never backed up first (most recently
/// played first), then the oldest backup first.
pub(crate) fn due(
    found: Vec<Found>,
    backups: &[SnapshotInfo],
    now: DateTime<Utc>,
) -> Vec<WorldReminder> {
    let mut due: Vec<WorldReminder> = found
        .into_iter()
        .filter_map(|world| {
            if now - world.played_at > Duration::days(PLAYED_WITHIN_DAYS) {
                return None;
            }
            let backed_up_at = backups
                .iter()
                .filter(|b| b.instance_id == world.instance_id)
                .filter(|b| match &b.scope {
                    Scope::World { name } => *name == world.world,
                    Scope::Installation => true,
                })
                .map(|b| b.created_at)
                .max();
            match backed_up_at {
                // The game writes level.dat on leaving the world, a moment
                // before a backup made after it: a minute of slack.
                Some(at) if world.played_at <= at + Duration::minutes(1) => return None,
                Some(at) if now - at < Duration::days(BACKUP_OLDER_THAN_DAYS) => return None,
                None if world
                    .created_at
                    .is_some_and(|made| now - made < Duration::days(NEW_WORLD_DAYS)) =>
                {
                    return None;
                }
                _ => {}
            }
            Some(WorldReminder {
                instance_id: world.instance_id,
                instance_name: world.instance_name,
                world: world.world,
                played_at: world.played_at,
                backed_up_at,
                icon: None,
            })
        })
        .collect();
    due.sort_by(|a, b| match (a.backed_up_at, b.backed_up_at) {
        (None, None) => b.played_at.cmp(&a.played_at),
        (None, Some(_)) => std::cmp::Ordering::Less,
        (Some(_), None) => std::cmp::Ordering::Greater,
        (Some(x), Some(y)) => x.cmp(&y).then(b.played_at.cmp(&a.played_at)),
    });
    due.truncate(MOST);
    due
}

fn time_of(at: std::io::Result<std::time::SystemTime>) -> Option<DateTime<Utc>> {
    at.ok().map(DateTime::<Utc>::from)
}

/// The worlds of one game folder with when each was last played.
fn found_in(game_dir: &Path, instance_id: InstanceId, instance_name: &str) -> Vec<Found> {
    super::worlds_to_keep(game_dir)
        .into_iter()
        .filter_map(|world| {
            let folder = game_dir.join("saves").join(&world);
            let level = std::fs::symlink_metadata(folder.join("level.dat"))
                .or_else(|_| std::fs::symlink_metadata(folder.join("level.dat_old")))
                .ok()?;
            if !level.is_file() {
                return None;
            }
            let played_at = time_of(level.modified())?;
            let created_at = std::fs::symlink_metadata(&folder)
                .ok()
                .and_then(|meta| time_of(meta.created()));
            Some(Found {
                instance_id,
                instance_name: instance_name.to_owned(),
                world,
                played_at,
                created_at,
            })
        })
        .collect()
}

/// The feed's worlds to remind about now.
pub fn reminders(state: &AppState) -> LauncherResult<Vec<WorldReminder>> {
    let settings = state.settings();
    if !settings.feed.enabled || !settings.feed.world_backups || settings.backup_after_play {
        return Ok(Vec::new());
    }
    let root = state.require_data_root()?;
    let mut found = Vec::new();
    for id in state.instance_ids() {
        if let Some(instance) = state.instance(id) {
            found.extend(found_in(&root.game_dir(id), id, &instance.display_name));
        }
    }
    let backups: Vec<SnapshotInfo> = Store::new(root.path())
        .list()
        .into_iter()
        .map(|s| s.info)
        .collect();
    let mut due = due(found, &backups, Utc::now());
    for reminder in due.iter_mut().take(ICONS) {
        let folder = root
            .game_dir(reminder.instance_id)
            .join("saves")
            .join(&reminder.world);
        reminder.icon = crate::worlds::safety::save_icon(&folder);
    }
    Ok(due)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::backup::store::Reason;

    fn now() -> DateTime<Utc> {
        "2026-11-01T12:00:00Z".parse().unwrap()
    }

    fn world(id: InstanceId, name: &str, played_days_ago: i64) -> Found {
        Found {
            instance_id: id,
            instance_name: "Fabric".into(),
            world: name.into(),
            played_at: now() - Duration::days(played_days_ago),
            created_at: Some(now() - Duration::days(100)),
        }
    }

    fn backup(id: InstanceId, scope: Scope, days_ago: i64) -> SnapshotInfo {
        SnapshotInfo {
            id: format!("{days_ago}"),
            instance_id: id,
            instance_name: "Fabric".into(),
            version_label: "26.3".into(),
            version_id: None,
            loader: None,
            scope,
            reason: Reason::Manual,
            created_at: now() - Duration::days(days_ago),
            file_count: 1,
            total_bytes: 1,
            new_bytes: 1,
        }
    }

    fn named(name: &str) -> Scope {
        Scope::World { name: name.into() }
    }

    #[test]
    fn reminds_of_played_worlds_without_a_recent_backup() {
        let a = InstanceId::generate();
        let b = InstanceId::generate();
        let found = vec![
            world(a, "Old backup", 1),
            world(a, "Fresh backup", 1),
            world(a, "Not played since", 30),
            world(a, "Never", 3),
            world(a, "Long ago", 40),
            world(b, "Whole installation", 2),
            world(b, "Played today", 0),
            world(a, "Never, played today", 0),
        ];
        let backups = vec![
            backup(a, named("Old backup"), 21),
            backup(a, named("Fresh backup"), 5),
            backup(a, named("Not played since"), 29),
            backup(b, Scope::Installation, 15),
            backup(
                a,
                Scope::World {
                    name: "Elsewhere".into(),
                },
                1,
            ),
        ];
        let due = due(found, &backups, now());
        let names: Vec<&str> = due.iter().map(|d| d.world.as_str()).collect();
        assert_eq!(
            names,
            [
                "Never, played today",
                "Never",
                "Old backup",
                "Played today",
                "Whole installation"
            ]
        );
        assert_eq!(due[0].backed_up_at, None);
        assert_eq!(due[2].backed_up_at, Some(now() - Duration::days(21)));
        assert_eq!(due[3].backed_up_at, Some(now() - Duration::days(15)));
        assert_eq!(due[4].instance_id, b);
    }

    #[test]
    fn a_backup_right_after_playing_counts() {
        let a = InstanceId::generate();
        let mut played = world(a, "World", 20);
        let mut kept = backup(a, named("World"), 20);
        kept.created_at = played.played_at + Duration::seconds(20);
        assert!(due(vec![played.clone()], &[kept.clone()], now()).is_empty());
        played.played_at = kept.created_at + Duration::hours(1);
        assert_eq!(due(vec![played], &[kept], now()).len(), 1);
    }

    #[test]
    fn a_new_world_waits_and_the_list_is_bounded() {
        let a = InstanceId::generate();
        let mut new = world(a, "New", 0);
        new.created_at = Some(now() - Duration::hours(3));
        assert!(due(vec![new.clone()], &[], now()).is_empty());
        new.created_at = None;
        assert_eq!(due(vec![new], &[], now()).len(), 1);
        let many: Vec<Found> = (0..50).map(|i| world(a, &format!("W{i}"), 1)).collect();
        assert_eq!(due(many, &[], now()).len(), MOST);
    }
}
