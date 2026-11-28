//! How a hosted world's server keeps up (stage 4): ticks a second, time
//! a tick takes, memory, for the owner's room.
//!
//! Since 1.20.3 the game says it itself (`tick query`, through RCON); before
//! that only its «Can't keep up» lines tell that it falls behind. Memory is the
//! server process's own, against the heap the launcher gave it.

use std::collections::VecDeque;
use std::time::{Duration, Instant};

use serde::Serialize;

/// The first protocol with `tick query` (1.20.3).
pub const TICK_QUERY_PROTOCOL: i32 = 765;
/// How far back «Can't keep up» lines count.
pub const BEHIND_WINDOW: Duration = Duration::from_secs(10 * 60);
/// At most this many such lines are kept.
const BEHIND_KEPT: usize = 256;

/// What the owner's room shows about the server.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Health {
    /// Ticks a second (20 when it keeps up), when the server says.
    pub tps: Option<u16>,
    /// Average time a tick takes, in microseconds, when the server says.
    pub tick_us: Option<u32>,
    /// The server process's memory, in MiB.
    pub memory_mib: Option<u32>,
    /// The heap the launcher gave the server, in MiB.
    pub heap_mib: u32,
    /// How many times it said it fell behind within [`BEHIND_WINDOW`].
    pub behind: u32,
}

/// The rate and average tick time `tick query` answers, from its `en_us`
/// lines: `Target tick rate: 20.0 per second.` and
/// `Average time per tick: 1.2ms (Target: 50.0ms)`. Through RCON the lines
/// may come joined without a break.
pub fn tick_query(text: &str) -> Option<(f32, f32)> {
    let rate = number_after(text, "Target tick rate: ")?;
    let average = number_after(text, "Average time per tick: ")?;
    (rate > 0.0 && rate <= 10_000.0 && (0.0..1_000_000.0).contains(&average))
        .then_some((rate, average))
}

/// The number right after `label`, read up to its first non-number sign.
fn number_after(text: &str, label: &str) -> Option<f32> {
    let (_, rest) = text.split_once(label)?;
    let digits: String = rest
        .chars()
        .take(16)
        .take_while(|c| c.is_ascii_digit() || matches!(c, '.' | ','))
        .map(|c| if c == ',' { '.' } else { c })
        .collect();
    let digits = digits.trim_end_matches('.');
    let value: f32 = digits.parse().ok()?;
    value.is_finite().then_some(value)
}

/// Whole ticks a second from the target rate and the average tick time: the
/// target while a tick takes less than its share of a second.
pub fn tps(rate: f32, average_ms: f32) -> u16 {
    let reached = if average_ms > 0.0 {
        (1000.0 / average_ms).min(rate)
    } else {
        rate
    };
    // Both are checked to be within range (`tick_query`).
    #[allow(clippy::cast_possible_truncation, clippy::cast_sign_loss)]
    let whole = reached.round().clamp(0.0, 10_000.0) as u16;
    whole
}

/// The average tick time in whole microseconds.
pub fn tick_us(average_ms: f32) -> u32 {
    #[allow(clippy::cast_possible_truncation, clippy::cast_sign_loss)]
    let us = (average_ms * 1000.0).round().clamp(0.0, 1e9) as u32;
    us
}

/// The server's «Can't keep up» lines of the last [`BEHIND_WINDOW`].
#[derive(Debug, Default)]
pub struct Behind(VecDeque<Instant>);

impl Behind {
    pub fn add(&mut self, at: Instant) {
        if self.0.len() >= BEHIND_KEPT {
            self.0.pop_front();
        }
        self.0.push_back(at);
    }

    pub fn count(&mut self, now: Instant) -> u32 {
        while self
            .0
            .front()
            .is_some_and(|at| now.saturating_duration_since(*at) >= BEHIND_WINDOW)
        {
            self.0.pop_front();
        }
        u32::try_from(self.0.len()).unwrap_or(u32::MAX)
    }
}

/// The memory of process `pid` in MiB.
pub fn memory_mib(pid: u32) -> Option<u32> {
    use sysinfo::{Pid, ProcessRefreshKind, ProcessesToUpdate, System};
    let pid = Pid::from_u32(pid);
    let mut system = System::new();
    system.refresh_processes_specifics(
        ProcessesToUpdate::Some(&[pid]),
        true,
        ProcessRefreshKind::nothing().with_memory(),
    );
    let bytes = system.process(pid)?.memory();
    u32::try_from(bytes / (1024 * 1024)).ok()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_games_own_tick_answer_is_read() {
        let lines = "The game is running normally\nTarget tick rate: 20.0 per second.\nAverage time per tick: 1.2ms (Target: 50.0ms)\nPercentiles: P50: 1.1ms P95: 2.0ms P99: 3.1ms, sample: 100";
        assert_eq!(tick_query(lines), Some((20.0, 1.2)));
        // Joined without breaks, as RCON may give it.
        let joined = lines.replace('\n', "");
        assert_eq!(tick_query(&joined), Some((20.0, 1.2)));
        assert_eq!(
            tick_query("Target tick rate: 20,0 per second.Average time per tick: 62,5ms"),
            Some((20.0, 62.5))
        );
    }

    #[test]
    fn junk_is_no_tick_answer() {
        for text in [
            "",
            "Unknown or incomplete command, see below for error",
            "Target tick rate: per second. Average time per tick: 1ms",
            "Target tick rate: 0.0 per second. Average time per tick: 1ms",
            "Target tick rate: 20 per second. Average time per tick: -1ms",
            "Target tick rate: 20 per second. Average time per tick: 2000000ms",
            "Target tick rate: 99999999999999999999 per second. Average time per tick: 1ms",
            "Target tick rate: 1.2.3 per second. Average time per tick: 1ms",
        ] {
            assert_eq!(tick_query(text), None, "{text}");
        }
    }

    #[test]
    fn ticks_a_second_fall_only_when_a_tick_takes_too_long() {
        assert_eq!(tps(20.0, 1.2), 20);
        assert_eq!(tps(20.0, 100.0), 10);
        assert_eq!(tps(20.0, 0.0), 20);
        assert_eq!(tps(20.0, 62.5), 16);
        assert_eq!(tick_us(1.2), 1200);
        assert_eq!(tick_us(62.5), 62_500);
    }

    #[test]
    fn falling_behind_counts_for_ten_minutes() {
        let start = Instant::now();
        let mut behind = Behind::default();
        behind.add(start);
        behind.add(start + Duration::from_secs(60));
        assert_eq!(behind.count(start + Duration::from_secs(61)), 2);
        assert_eq!(behind.count(start + BEHIND_WINDOW), 1);
        assert_eq!(behind.count(start + BEHIND_WINDOW * 2), 0);
        for _ in 0..1000 {
            behind.add(start);
        }
        assert_eq!(behind.count(start), 256);
    }

    #[test]
    fn this_process_has_memory() {
        assert!(memory_mib(std::process::id()).is_some_and(|m| m > 0));
        assert_eq!(memory_mib(u32::MAX - 7), None);
    }
}
