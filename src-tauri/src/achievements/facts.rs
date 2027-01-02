//! The facts the launcher's achievements are earned by, worked out
//! from what the launcher already keeps: the installations, the play history,
//! the accounts, the friends list and the statistics words the book counts.
//! Nothing here reads the network; [`values`] is plain arithmetic over
//! [`Known`], which `super` gathers.

use std::collections::{BTreeMap, BTreeSet};

use chrono::{FixedOffset, NaiveDate, TimeZone};

use super::book::{Book, Rule};
use super::store::Store;

/// One installation the player played.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Played {
    /// The installation's id: its hours count on after it is deleted.
    pub id: String,
    pub version: String,
    /// The mod loader's word (`fabric`), none for the plain game.
    pub loader: Option<String>,
    pub seconds: u64,
    /// The ids of its mods, read only when a rule asks for one.
    pub mods: BTreeSet<String>,
}

/// What the facts are worked out from.
#[derive(Debug, Clone)]
pub struct Known {
    pub played: Vec<Played>,
    /// When each game of the play history started (Unix seconds).
    pub games: Vec<i64>,
    /// The most mods in one installation.
    pub most_mods: u64,
    pub account: bool,
    /// Friends in the list; none when the list is out of reach.
    pub friends: Option<u64>,
    /// The player's offset from UTC, for days in a row.
    pub offset: FixedOffset,
}

impl Default for Known {
    fn default() -> Self {
        Self {
            played: Vec::new(),
            games: Vec::new(),
            most_mods: 0,
            account: false,
            friends: None,
            offset: chrono::Offset::fix(&chrono::Utc),
        }
    }
}

/// A snapshot, pre-release or release candidate: `24w14a`, `1.21-pre1`,
/// `1.21-rc1`, `26.1-snapshot-2`.
pub fn snapshot(version: &str) -> bool {
    let b = version.as_bytes();
    let weekly = b.len() == 6
        && b[..2].iter().all(u8::is_ascii_digit)
        && b[2] == b'w'
        && b[3..5].iter().all(u8::is_ascii_digit)
        && b[5].is_ascii_lowercase();
    weekly
        || ["-pre", "-rc", "-snapshot", " pre-release"]
            .iter()
            .any(|mark| version.to_ascii_lowercase().contains(mark))
}

/// A version before `1.<below>`: `1.7.10` below 8, and every alpha, beta,
/// classic, indev and infdev.
pub fn older(version: &str, below: u64) -> bool {
    if ["a1.", "b1.", "c0.", "rd-", "inf-", "in-"]
        .iter()
        .any(|p| version.starts_with(p))
    {
        return true;
    }
    let Some(rest) = version.strip_prefix("1.") else {
        return false;
    };
    let minor: String = rest.chars().take_while(char::is_ascii_digit).collect();
    minor.parse::<u64>().is_ok_and(|m| m < below)
}

/// The longest run of days in a row with a game, in the player's time.
pub fn streak(games: &[i64], offset: FixedOffset) -> u64 {
    let days: BTreeSet<NaiveDate> = games
        .iter()
        .filter_map(|at| offset.timestamp_opt(*at, 0).single())
        .map(|at| at.date_naive())
        .collect();
    let (mut best, mut run, mut last) = (0u64, 0u64, None::<NaiveDate>);
    for day in days {
        run = if last.and_then(|l| l.succ_opt()) == Some(day) {
            run + 1
        } else {
            1
        };
        best = best.max(run);
        last = Some(day);
    }
    best
}

/// The value of every fact the book asks for, now: each raised in `store` to
/// what it was before at most (facts only grow) and kept there.
pub fn values(book: &Book, known: &Known, store: &mut Store) -> BTreeMap<String, u64> {
    let hours = |seconds: u64| seconds / 3600;
    // Every installation's most hours, the deleted ones' too.
    store.keep_played(&known.played);
    let mut out = BTreeMap::new();
    for item in book.items() {
        let (fact, _) = item.rule.need();
        if out.contains_key(&fact) {
            continue;
        }
        let now = match &item.rule {
            Rule::Games(_) => known.games.len() as u64,
            Rule::Hours(_) => hours(store.played.values().map(|p| p.seconds).sum()),
            Rule::Streak(_) => streak(&known.games, known.offset),
            Rule::Versions(_) => {
                let names = known.played.iter().map(|p| p.version.clone());
                out.insert(fact.clone(), store.see("versions", names));
                continue;
            }
            Rule::Loaders(_) => {
                let names = known.played.iter().filter_map(|p| p.loader.clone());
                out.insert(fact.clone(), store.see("loaders", names));
                continue;
            }
            Rule::OldVersion(below) => {
                u64::from(known.played.iter().any(|p| older(&p.version, *below)))
            }
            Rule::Snapshot => u64::from(known.played.iter().any(|p| snapshot(&p.version))),
            Rule::Mods(_) => known.most_mods,
            Rule::ModHours(id, _) => hours(
                store
                    .played
                    .values()
                    .filter(|p| p.mods.contains(id))
                    .map(|p| p.seconds)
                    .sum(),
            ),
            Rule::Account => u64::from(known.account),
            Rule::Friends(_) => known.friends.unwrap_or(0),
            // Counted by the service: the account brings the value (`store.raise` keeps it).
            Rule::Hand | Rule::Invites(_) => 0,
            Rule::Event { area, words, .. } => words
                .iter()
                .map(|w| {
                    store
                        .events
                        .get(&format!("{area}:{w}"))
                        .copied()
                        .unwrap_or(0)
                })
                .fold(0u64, u64::saturating_add),
        };
        out.insert(fact.clone(), store.raise(&fact, now));
    }
    out
}

/// The mod ids the book's rules ask about.
pub fn wanted_mods(book: &Book) -> BTreeSet<String> {
    book.items()
        .filter_map(|i| match &i.rule {
            Rule::ModHours(id, _) => Some(id.clone()),
            _ => None,
        })
        .collect()
}
