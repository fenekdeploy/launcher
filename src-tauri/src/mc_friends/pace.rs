//! How often the launcher asks Minecraft's friends service: never
//! more often than the game itself.
//!
//! The game asks for its friends' statuses once a minute (or as the service's
//! `Retry-After` says) and, while nothing calls for it, at least every five
//! of those. The launcher does the same: once an interval while the player
//! has the Minecraft tab open, every five intervals while it is closed. A
//! failure waits what the service asked, or twice as long each time, up to
//! half an hour. Times are seconds.

/// The game's own interval, when the service names none.
pub const INTERVAL: u64 = 60;
/// How many intervals pass between requests while the tab is closed.
pub const CLOSED_TIMES: u64 = 5;
/// The longest wait after failures.
pub const MAX_WAIT: u64 = 30 * 60;

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Pace {
    interval: u64,
    last: Option<i64>,
    /// No request before this time (after a failure).
    wait_until: i64,
    failures: u32,
    /// Something changed: the next request goes one interval after the last
    /// even while the tab is closed.
    asked: bool,
}

impl Default for Pace {
    fn default() -> Self {
        Self {
            interval: INTERVAL,
            last: None,
            wait_until: 0,
            failures: 0,
            asked: false,
        }
    }
}

impl Pace {
    /// When the next request may go: at once for the first one, then one
    /// interval (tab open) or five (closed) after the last, never before a
    /// failure's wait has passed.
    pub fn next(&self, open: bool) -> i64 {
        let every = if open || self.asked {
            self.interval
        } else {
            self.interval * CLOSED_TIMES
        };
        let after_last = self.last.map_or(i64::MIN, |t| t + every as i64);
        after_last.max(self.wait_until)
    }

    pub fn due(&self, now: i64, open: bool) -> bool {
        self.next(open) <= now
    }

    /// A request was answered; `retry_after` is the service's interval.
    pub fn done(&mut self, now: i64, retry_after: Option<u64>) {
        self.last = Some(now);
        self.failures = 0;
        self.wait_until = 0;
        self.asked = false;
        if let Some(seconds) = retry_after {
            self.interval = seconds.clamp(INTERVAL, 3600);
        }
    }

    /// A request failed: the service's wait, or one interval doubled for each
    /// failure in a row, at most [`MAX_WAIT`].
    pub fn failed(&mut self, now: i64, retry_after: Option<u64>) {
        self.last = Some(now);
        self.failures = self.failures.saturating_add(1);
        let doubled = self
            .interval
            .saturating_mul(1u64 << self.failures.min(6).saturating_sub(1));
        let wait = retry_after.unwrap_or(doubled).clamp(INTERVAL, MAX_WAIT);
        self.wait_until = now + wait as i64;
    }

    /// Asks for the next request one interval after the last, as the game
    /// does after its own change: never sooner, never before a failure's
    /// wait, even while the tab is closed.
    pub fn soon(&mut self) {
        self.asked = true;
    }

    #[cfg(test)]
    pub fn interval(&self) -> u64 {
        self.interval
    }
}
