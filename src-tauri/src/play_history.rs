//! The player's own play history, for the feed's "Your week" card.
//!
//! One entry per game played: the installation, when it started, how long
//! it ran, how many worlds it made and whether it was a world with friends.
//! No world names, servers or nicks. Kept on this computer only, in
//! `play-history.json`, for 90 days and at most 2000 entries; never sent
//! anywhere, the anonymous statistics included. A settings reset removes it.

use std::collections::HashMap;
use std::sync::Mutex;

use chrono::{Datelike, NaiveDate, Weekday};
use serde::{Deserialize, Serialize};

use crate::storage::atomic;
use crate::storage::paths::{DataRoot, InstanceId};

/// Entries older than this go.
pub const KEEP_DAYS: i64 = 90;
/// At most this many entries, the newest kept.
pub const MAX_ENTRIES: usize = 2000;
/// A week is summed up only when at least this much was played.
pub const MIN_WEEK_SECONDS: u64 = 30 * 60;
/// The card shows on this many first days of the new week.
pub const SHOWN_DAYS: u32 = 2;
/// A game shorter than this is not counted (it did not start, or closed at once).
pub const MIN_RUN_SECONDS: u32 = 60;
const MAX_FILE: u64 = 512 * 1024;
/// One game counts at most a day.
pub const MAX_RUN_SECONDS: u32 = 24 * 3600;
const MAX_NEW_WORLDS: u16 = 100;
/// Advancements one game counts at most.
const MAX_ADVANCEMENTS: u16 = 1000;

/// Writes one after another.
static WRITING: Mutex<()> = Mutex::new(());

/// One game played.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Entry {
    pub instance_id: InstanceId,
    /// Unix seconds.
    pub started_at: i64,
    pub seconds: u32,
    /// Worlds that were not in the installation before this game.
    pub new_worlds: u16,
    /// A world with friends (hosted or joined).
    pub with_friends: bool,
    /// Advancements taken in this game.
    #[serde(default)]
    pub advancements: u16,
    /// It ended before anything was played ([`came_to_play`]): a pack that loads for
    /// minutes and crashes. Its time counts for the parental control alone.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub unplayed: bool,
    /// Seconds the device's clock was ahead of the server's then
    /// (`parental::Parental::clock_ahead`): the parental control's day is the server's.
    #[serde(default, skip_serializing_if = "is_zero")]
    pub clock_ahead: i64,
}

#[allow(clippy::trivially_copy_pass_by_ref)] // serde calls it with a reference
fn is_zero(n: &i64) -> bool {
    *n == 0
}

/// Whether a game came to be played: it closed by itself, or before it failed or was
/// stopped it got onto a server or into a world, which it writes then (`level.dat`).
pub fn came_to_play(
    closed: bool,
    on_server: bool,
    game_dir: &std::path::Path,
    started: std::time::SystemTime,
) -> bool {
    closed
        || on_server
        || crate::backup::worlds(game_dir).iter().any(|world| {
            std::fs::symlink_metadata(game_dir.join("saves").join(world).join("level.dat"))
                .and_then(|meta| meta.modified())
                .is_ok_and(|at| at >= started)
        })
}

fn sound_start(at: i64, now: i64) -> bool {
    at <= now.saturating_add(86_400) && now.saturating_sub(at) <= KEEP_DAYS * 86_400
}

fn sound(entry: &Entry, now: i64) -> bool {
    entry.seconds <= MAX_RUN_SECONDS
        && entry.new_worlds <= MAX_NEW_WORLDS
        && entry.advancements <= MAX_ADVANCEMENTS
        && (sound_start(entry.started_at, now)
            // Written while the device's clock was wrong: its time by the server's.
            || sound_start(entry.started_at.saturating_sub(entry.clock_ahead), now))
}

/// The entries kept, oldest first: only sound ones of the last 90 days, at
/// most [`MAX_ENTRIES`].
pub fn read(root: &DataRoot, now: i64) -> Vec<Entry> {
    let Some(bytes) = crate::feed::read_small(&root.play_history(), MAX_FILE) else {
        return Vec::new();
    };
    let Ok(value) = serde_json::from_slice::<serde_json::Value>(&bytes) else {
        return Vec::new();
    };
    let mut entries: Vec<Entry> = value
        .get("games")
        .and_then(serde_json::Value::as_array)
        .into_iter()
        .flatten()
        .filter_map(|item| serde_json::from_value::<Entry>(item.clone()).ok())
        .filter(|entry| sound(entry, now))
        .collect();
    entries.sort_by_key(|e| e.started_at);
    let extra = entries.len().saturating_sub(MAX_ENTRIES);
    entries.drain(..extra);
    entries
}

/// Adds one game; a history that cannot be written only loses it.
pub fn add(root: &DataRoot, entry: Entry, now: i64) {
    if entry.seconds < MIN_RUN_SECONDS {
        return;
    }
    let _writing = WRITING
        .lock()
        .unwrap_or_else(std::sync::PoisonError::into_inner);
    let mut entries = read(root, now);
    let entry = Entry {
        seconds: entry.seconds.min(MAX_RUN_SECONDS),
        new_worlds: entry.new_worlds.min(MAX_NEW_WORLDS),
        advancements: entry.advancements.min(MAX_ADVANCEMENTS),
        ..entry
    };
    entries.push(entry);
    let extra = entries.len().saturating_sub(MAX_ENTRIES);
    entries.drain(..extra);
    if let Ok(bytes) = serde_json::to_vec(&serde_json::json!({ "games": entries })) {
        let _ = atomic::write(&root.play_history(), &bytes);
    }
}

/// The installation played most in a week.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Favorite {
    pub instance_id: InstanceId,
    pub seconds: u64,
}

/// What the "Your week" card shows of the week before this one.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct WeekSummary {
    /// Its first and last day, `YYYY-MM-DD` on this computer's clock.
    pub first_day: String,
    pub last_day: String,
    pub seconds: u64,
    pub games: u32,
    /// The week before it, to compare.
    pub previous_seconds: u64,
    /// Seconds played each day, from its first day.
    pub days: Vec<u64>,
    pub favorite: Option<Favorite>,
    pub new_worlds: u32,
    pub friends_seconds: u64,
    pub screenshots: u32,
    /// Advancements taken in the week.
    pub advancements: u32,
}

/// The first day of the week holding `day`.
pub fn week_start(day: NaiveDate, first: Weekday) -> NaiveDate {
    let back = (7 + day.weekday().num_days_from_monday() - first.num_days_from_monday()) % 7;
    day - chrono::Days::new(u64::from(back))
}

/// The week before the one holding `today`, summed up from `entries` (whose
/// start `day_of` places on a day of this computer's calendar). None while
/// it is no longer the first days of the new week, or under 30 minutes were
/// played.
pub fn last_week(
    entries: &[Entry],
    today: NaiveDate,
    first: Weekday,
    day_of: impl Fn(i64) -> Option<NaiveDate>,
    screenshots: u32,
) -> Option<WeekSummary> {
    let this_week = week_start(today, first);
    if (today - this_week).num_days() >= i64::from(SHOWN_DAYS) {
        return None;
    }
    let first_day = this_week - chrono::Days::new(7);
    let before = first_day - chrono::Days::new(7);
    let mut days = vec![0u64; 7];
    let mut by_instance: HashMap<InstanceId, u64> = HashMap::new();
    let mut summary = WeekSummary {
        first_day: first_day.to_string(),
        last_day: (this_week - chrono::Days::new(1)).to_string(),
        seconds: 0,
        games: 0,
        previous_seconds: 0,
        days: Vec::new(),
        favorite: None,
        new_worlds: 0,
        friends_seconds: 0,
        screenshots,
        advancements: 0,
    };
    for entry in entries.iter().filter(|e| !e.unplayed) {
        let Some(day) = day_of(entry.started_at) else {
            continue;
        };
        let seconds = u64::from(entry.seconds);
        if day >= before && day < first_day {
            summary.previous_seconds += seconds;
        }
        if day < first_day || day >= this_week {
            continue;
        }
        let index = usize::try_from((day - first_day).num_days()).unwrap_or(0);
        days[index.min(6)] += seconds;
        summary.seconds += seconds;
        summary.games += 1;
        summary.new_worlds += u32::from(entry.new_worlds);
        summary.advancements += u32::from(entry.advancements);
        if entry.with_friends {
            summary.friends_seconds += seconds;
        }
        *by_instance.entry(entry.instance_id).or_default() += seconds;
    }
    if summary.seconds < MIN_WEEK_SECONDS {
        return None;
    }
    summary.days = days;
    summary.favorite = by_instance
        .into_iter()
        .max_by(|a, b| a.1.cmp(&b.1).then(b.0.to_string().cmp(&a.0.to_string())))
        .map(|(instance_id, seconds)| Favorite {
            instance_id,
            seconds,
        });
    Some(summary)
}

/// Seconds the games of `instance` (of every installation when `None`) were open
/// between `from` and `to` (Unix seconds), counting only the part of each game inside
/// them: a game across midnight counts on both days.
pub fn played_between(entries: &[Entry], instance: Option<InstanceId>, from: i64, to: i64) -> u64 {
    entries
        .iter()
        .filter(|e| instance.is_none_or(|id| e.instance_id == id))
        .map(|e| {
            let end = e.started_at.saturating_add(i64::from(e.seconds));
            overlap(e.started_at, end, from, to)
        })
        .sum()
}

/// Seconds `[start, end)` and `[from, to)` share.
pub fn overlap(start: i64, end: i64, from: i64, to: i64) -> u64 {
    u64::try_from(end.min(to).saturating_sub(start.max(from))).unwrap_or(0)
}

/// One installation's playing time: today, the last 7 days and each of them.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct PlaytimeView {
    pub today_minutes: u64,
    pub week_minutes: u64,
    pub total_minutes: u64,
    /// The last 7 days, oldest first.
    pub days: Vec<PlayedDay>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct PlayedDay {
    /// `YYYY-MM-DD` on this device's clock.
    pub day: String,
    pub minutes: u64,
}

/// The playing time of `instance` from its history, the game open now (`running`:
/// its start, Unix seconds) and its total (`total_seconds`, kept on the installation).
/// `bounds` gives a local day's start and end in Unix seconds.
pub fn playtime(
    entries: &[Entry],
    instance: InstanceId,
    today: NaiveDate,
    now: i64,
    running: Option<i64>,
    total_seconds: u64,
    bounds: impl Fn(NaiveDate) -> (i64, i64),
) -> PlaytimeView {
    // A run that never came to play is no time in game, as in the total. Parental limits
    // count it (`played_between`).
    let played: Vec<Entry> = entries.iter().filter(|e| !e.unplayed).cloned().collect();
    let days: Vec<PlayedDay> = (0..7u64)
        .rev()
        .map(|back| {
            let day = today - chrono::Days::new(back);
            let (from, to) = bounds(day);
            let open = running.map_or(0, |start| overlap(start, now, from, to));
            PlayedDay {
                day: day.format("%Y-%m-%d").to_string(),
                minutes: (played_between(&played, Some(instance), from, to) + open) / 60,
            }
        })
        .collect();
    let open_total = running.map_or(0, |start| u64::try_from(now - start).unwrap_or(0));
    PlaytimeView {
        today_minutes: days.last().map_or(0, |d| d.minutes),
        week_minutes: days.iter().map(|d| d.minutes).sum(),
        total_minutes: (total_seconds + open_total) / 60,
        days,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const DAY: i64 = 86_400;

    fn date(s: &str) -> NaiveDate {
        s.parse().unwrap()
    }

    fn utc_day(t: i64) -> Option<NaiveDate> {
        chrono::DateTime::from_timestamp(t, 0).map(|d| d.date_naive())
    }

    fn at(day: &str, hour: i64) -> i64 {
        date(day)
            .and_hms_opt(0, 0, 0)
            .unwrap()
            .and_utc()
            .timestamp()
            + hour * 3600
    }

    fn game(id: InstanceId, start: i64, minutes: u32) -> Entry {
        Entry {
            instance_id: id,
            started_at: start,
            seconds: minutes * 60,
            new_worlds: 0,
            with_friends: false,
            advancements: 0,
            unplayed: false,
            clock_ahead: 0,
        }
    }

    #[test]
    fn a_game_played_by_a_wrong_clock_stays_by_the_servers() {
        let dir = tempfile::tempdir().unwrap();
        let root = DataRoot::new(dir.path().to_path_buf()).unwrap();
        let now = 1_798_000_000;
        let ahead = 30 * 86_400;
        let game = Entry {
            instance_id: InstanceId::generate(),
            started_at: now + ahead,
            seconds: 600,
            new_worlds: 0,
            with_friends: false,
            advancements: 0,
            unplayed: false,
            clock_ahead: ahead,
        };
        add(&root, game.clone(), now + ahead);
        assert_eq!(read(&root, now), vec![game.clone()]);
        // One that no server's time explains goes.
        let odd = Entry {
            clock_ahead: 0,
            ..game
        };
        add(&root, odd, now + ahead);
        assert_eq!(read(&root, now).len(), 1);
    }

    #[test]
    fn a_crash_while_loading_is_not_a_game_played() {
        let dir = tempfile::tempdir().unwrap();
        let started = std::time::SystemTime::now() - std::time::Duration::from_secs(120);
        let world = dir.path().join("saves/World");
        std::fs::create_dir_all(&world).unwrap();
        assert!(!came_to_play(false, false, dir.path(), started));
        assert!(came_to_play(true, false, dir.path(), started));
        assert!(came_to_play(false, true, dir.path(), started));
        // A world from before this game says nothing; one written in it does.
        let level = std::fs::File::create(world.join("level.dat")).unwrap();
        level
            .set_modified(started - std::time::Duration::from_secs(60))
            .unwrap();
        assert!(!came_to_play(false, false, dir.path(), started));
        level
            .set_modified(started + std::time::Duration::from_secs(60))
            .unwrap();
        assert!(came_to_play(false, false, dir.path(), started));
    }

    #[test]
    fn weeks_start_on_monday_or_saturday() {
        // 2026-11-04 is a Wednesday.
        assert_eq!(
            week_start(date("2026-11-04"), Weekday::Mon),
            date("2026-11-02")
        );
        assert_eq!(
            week_start(date("2026-11-02"), Weekday::Mon),
            date("2026-11-02")
        );
        assert_eq!(
            week_start(date("2026-11-04"), Weekday::Sat),
            date("2026-10-31")
        );
        assert_eq!(
            week_start(date("2026-10-31"), Weekday::Sat),
            date("2026-10-31")
        );
    }

    #[test]
    fn last_week_is_summed_up_early_in_the_new_week() {
        let a = InstanceId::generate();
        let b = InstanceId::generate();
        let mut entries = vec![
            // The week before last: compared with.
            game(a, at("2026-10-20", 10), 60),
            // Last week, Monday 26 October to Sunday 1 November.
            game(a, at("2026-10-26", 18), 120),
            Entry {
                new_worlds: 2,
                ..game(b, at("2026-10-28", 20), 90)
            },
            Entry {
                with_friends: true,
                ..game(a, at("2026-11-01", 15), 30)
            },
            // This week.
            game(b, at("2026-11-02", 9), 500),
        ];
        let week = last_week(&entries, date("2026-11-02"), Weekday::Mon, utc_day, 7).unwrap();
        assert_eq!(week.first_day, "2026-10-26");
        assert_eq!(week.last_day, "2026-11-01");
        assert_eq!(week.seconds, 240 * 60);
        assert_eq!(week.games, 3);
        assert_eq!(week.previous_seconds, 60 * 60);
        assert_eq!(week.days, [120 * 60, 0, 90 * 60, 0, 0, 0, 30 * 60]);
        assert_eq!(
            week.favorite,
            Some(Favorite {
                instance_id: a,
                seconds: 150 * 60
            })
        );
        assert_eq!(week.new_worlds, 2);
        assert_eq!(week.friends_seconds, 30 * 60);
        assert_eq!(week.screenshots, 7);
        // Tuesday still; Wednesday no more.
        assert!(last_week(&entries, date("2026-11-03"), Weekday::Mon, utc_day, 0).is_some());
        assert!(last_week(&entries, date("2026-11-04"), Weekday::Mon, utc_day, 0).is_none());
        // Under half an hour: nothing.
        entries.retain(|e| e.seconds == 30 * 60);
        entries[0].seconds = 29 * 60;
        assert!(last_week(&entries, date("2026-11-02"), Weekday::Mon, utc_day, 0).is_none());
    }

    #[test]
    fn the_file_is_bounded_and_read_with_care() {
        let dir = tempfile::tempdir().unwrap();
        let root = DataRoot::new(dir.path().to_path_buf()).unwrap();
        let now = at("2026-11-02", 12);
        let a = InstanceId::generate();
        assert!(read(&root, now).is_empty());
        add(&root, game(a, now - 3600, 0), now);
        assert!(read(&root, now).is_empty(), "a game under a minute");
        add(&root, game(a, now - 100 * DAY, 30), now);
        add(&root, game(a, now - 3600, 30), now);
        let kept = read(&root, now);
        assert_eq!(kept.len(), 1, "older than 90 days goes");
        let many: Vec<Entry> = (0..(MAX_ENTRIES as i64 + 10))
            .map(|n| game(a, now - 50 * DAY + n * 60, 5))
            .collect();
        std::fs::write(
            root.play_history(),
            serde_json::to_vec(&serde_json::json!({ "games": many })).unwrap(),
        )
        .unwrap();
        assert_eq!(read(&root, now).len(), MAX_ENTRIES);
        add(&root, game(a, now - 60, 5), now);
        let kept = read(&root, now);
        assert_eq!(kept.len(), MAX_ENTRIES);
        assert_eq!(kept.last().map(|e| e.started_at), Some(now - 60));
        std::fs::write(
            root.play_history(),
            serde_json::to_vec(&serde_json::json!({ "games": [
                {"instanceId": a, "startedAt": now, "seconds": 600, "newWorlds": 1, "withFriends": false},
                {"instanceId": "nope", "startedAt": now, "seconds": 600, "newWorlds": 1, "withFriends": false},
                {"instanceId": a, "startedAt": now, "seconds": 999_999, "newWorlds": 1, "withFriends": false},
                {"instanceId": a, "startedAt": now + 10 * DAY, "seconds": 600, "newWorlds": 1, "withFriends": false},
                {"instanceId": a, "startedAt": now, "seconds": 600, "newWorlds": 9999, "withFriends": false},
                {"instanceId": a, "startedAt": now, "seconds": -5, "newWorlds": 1, "withFriends": false},
                7, null
            ]}))
            .unwrap(),
        )
        .unwrap();
        assert_eq!(read(&root, now).len(), 1);
        std::fs::write(root.play_history(), "{").unwrap();
        assert!(read(&root, now).is_empty());
    }

    #[test]
    fn a_week_counts_the_advancements_its_games_took() {
        let id = InstanceId::generate();
        let mut one = game(id, at("2026-11-03", 10), 40);
        one.advancements = 3;
        let mut two = game(id, at("2026-11-04", 10), 40);
        two.advancements = 2;
        let week = last_week(&[one, two], date("2026-11-09"), Weekday::Mon, utc_day, 0).unwrap();
        assert_eq!(week.advancements, 5);
        let junk: Entry = serde_json::from_value(serde_json::json!({
            "instanceId": id, "startedAt": at("2026-11-03", 10), "seconds": 60,
            "newWorlds": 0, "withFriends": false, "advancements": 60000
        }))
        .unwrap();
        assert!(!sound(&junk, at("2026-11-04", 0)));
    }

    fn utc_bounds(day: NaiveDate) -> (i64, i64) {
        let from = day.and_hms_opt(0, 0, 0).unwrap().and_utc().timestamp();
        (from, from + DAY)
    }

    #[test]
    fn a_broken_entry_counts_nothing() {
        let mut entry = game(InstanceId::generate(), 0, 60);
        for started_at in [i64::MAX, i64::MIN] {
            entry.started_at = started_at;
            assert_eq!(
                played_between(std::slice::from_ref(&entry), None, 0, 86_400),
                0
            );
        }
    }

    #[test]
    fn a_game_across_midnight_counts_on_both_days() {
        let id = InstanceId::generate();
        let other = InstanceId::generate();
        let entries = vec![
            // 23:30 to 00:30.
            game(id, at("2026-11-15", 0) + 23 * 3600 + 1800, 60),
            game(other, at("2026-11-16", 9), 45),
        ];
        let today = utc_bounds(date("2026-11-16"));
        assert_eq!(
            played_between(&entries, Some(id), today.0, today.1),
            30 * 60
        );
        assert_eq!(played_between(&entries, None, today.0, today.1), 75 * 60);
        let view = playtime(
            &entries,
            id,
            date("2026-11-16"),
            at("2026-11-16", 12),
            None,
            5 * 3600,
            utc_bounds,
        );
        assert_eq!(view.today_minutes, 30);
        assert_eq!(view.week_minutes, 60);
        assert_eq!(view.total_minutes, 300);
        assert_eq!(view.days.len(), 7);
        assert_eq!(view.days[0].day, "2026-11-10");
        assert_eq!(view.days[5].minutes, 30);
    }

    #[test]
    fn a_run_that_never_came_to_play_is_no_time_in_game() {
        let id = InstanceId::generate();
        let mut crashed = game(id, at("2026-11-16", 9), 5);
        crashed.unplayed = true;
        let entries = [game(id, at("2026-11-16", 8), 20), crashed];
        let view = playtime(
            &entries,
            id,
            date("2026-11-16"),
            at("2026-11-16", 12),
            None,
            20 * 60,
            utc_bounds,
        );
        assert_eq!((view.today_minutes, view.week_minutes), (20, 20));
        assert_eq!(view.total_minutes, 20);
        // A parental limit counts the time the game was open.
        let today = utc_bounds(date("2026-11-16"));
        assert_eq!(
            played_between(&entries, Some(id), today.0, today.1),
            25 * 60
        );
    }

    #[test]
    fn the_game_open_now_counts_too() {
        let id = InstanceId::generate();
        let now = at("2026-11-16", 12);
        let view = playtime(
            &[],
            id,
            date("2026-11-16"),
            now,
            Some(now - 1200),
            600,
            utc_bounds,
        );
        assert_eq!(view.today_minutes, 20);
        assert_eq!(view.total_minutes, 30);
        // A start after now (a clock moved back) counts nothing.
        let view = playtime(
            &[],
            id,
            date("2026-11-16"),
            now,
            Some(now + 600),
            0,
            utc_bounds,
        );
        assert_eq!(view.today_minutes, 0);
        assert_eq!(view.total_minutes, 0);
    }
}
