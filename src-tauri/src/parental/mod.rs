//! Parental control: a PIN the parent sets, a limit of game time a day
//! (weekdays and weekends apart), bedtime, and the safe chat switch.
//!
//! Only the PIN's and the recovery code's scrypt hashes are kept (`pin`), in
//! `parental.json` and, as a copy, in the system vault: deleting the file does not
//! open the lock. Wrong PINs make the next try wait: five free, then one minute,
//! doubling up to an hour. Changing a rule needs the PIN given in the last ten
//! minutes. Today's time is the play history's (`play_history`), every installation
//! together, plus the game open now. Today's count is kept apart
//! (`parental-today.json` and the vault): each finished game adds to it, and the game
//! open is noted there every look of the clock, so a reset, another data folder, sync
//! turned off or a launcher ended before its game never counts less. It is a soft lock: another launcher is not
//! stopped, and Settings says where the whole-computer one is.

pub mod clock;
pub mod game;
pub mod pin;

use std::collections::BTreeMap;
use std::sync::{Mutex, OnceLock, PoisonError};
use std::time::Instant;

use chrono::{DateTime, Datelike, Days, NaiveDate, NaiveTime, TimeZone, Timelike, Weekday};
use serde::{Deserialize, Serialize};

use crate::error::{LauncherError, LauncherResult};
use crate::secrets::SecretString;
use crate::storage::atomic;
use crate::storage::paths::DataRoot;

use pin::Hashed;

/// Tries before the first wait.
pub const FREE_TRIES: u8 = 5;
const FIRST_WAIT: u32 = 60;
const LONGEST_WAIT: u32 = 3600;
/// How long a given PIN keeps the rules open.
pub const UNLOCKED_SECONDS: i64 = 10 * 60;
/// The most a day's limit may be.
const MAX_LIMIT: u32 = 24 * 60;
const MAX_FILE: u64 = 16 * 1024;
/// The key of the vault's copy.
const VAULT_KEY: &str = "parental-control";
/// The key of the vault's copy of today's count.
const DAY_KEY: &str = "parental-today";
/// The most seconds a day holds.
const DAY_SECONDS: u64 = 24 * 60 * 60;
/// Days whose counts are kept: a clock moved ahead and back finds today's again.
const DAYS_KEPT: usize = 5;
/// The extra times a parent can give at once.
pub const EXTRA_STEPS: [u32; 3] = [15, 30, 60];

/// No game from `from` to `to`, minutes after midnight; it may run past midnight.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct Bedtime {
    pub from: u16,
    pub to: u16,
}

/// What the parent set.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct Rules {
    pub weekday_minutes: Option<u32>,
    pub weekend_minutes: Option<u32>,
    pub bedtime: Option<Bedtime>,
    pub safe_chat: bool,
    /// Files other players made.
    #[serde(default)]
    pub players_mods: PlayersMods,
}

/// Who a child may take other players' own files from: `all`; `friends`,
/// none from the catalog; `pin`, none from the catalog and a parent's PIN before a
/// friend's is installed.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum PlayersMods {
    #[default]
    All,
    Friends,
    Pin,
}

impl Rules {
    /// Limits in steps of 15 minutes up to a day, bedtime times inside a day and
    /// apart, on the 5-minute grid.
    pub fn check(&self) -> LauncherResult<()> {
        let limit_ok = |m: Option<u32>| m.is_none_or(|m| m > 0 && m <= MAX_LIMIT && m % 15 == 0);
        let time_ok = |m: u16| m < 24 * 60 && m.is_multiple_of(5);
        let bedtime_ok = self
            .bedtime
            .is_none_or(|b| time_ok(b.from) && time_ok(b.to) && b.from != b.to);
        if limit_ok(self.weekday_minutes) && limit_ok(self.weekend_minutes) && bedtime_ok {
            Ok(())
        } else {
            Err(LauncherError::invalid_input(
                "These parental rules aren’t valid.",
            ))
        }
    }
}

/// Time a parent gave on top of one day's rules.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
struct Extra {
    /// `YYYY-MM-DD`, local.
    day: String,
    minutes: u32,
    /// Bedtime does not close play before this moment (Unix seconds).
    pass_until: i64,
}

#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
struct Failures {
    count: u8,
    wait_until: i64,
    next_wait: u32,
    /// When the running wait began, by the clock of then.
    #[serde(default)]
    started: i64,
}

/// When a wait ends, by the clock at `stamp`, or `None` when no wait runs. A clock
/// moved back before the wait began restarts it from now; while the launcher runs,
/// `steady` (seconds on its own monotonic clock since the wait began) counts it, so a
/// clock moved forward does not end it.
fn wait_end(failures: &mut Failures, stamp: i64, steady: Option<u64>) -> Option<i64> {
    if failures.wait_until == 0 {
        return None;
    }
    let length = (failures.wait_until - failures.started).clamp(0, i64::from(LONGEST_WAIT));
    if stamp < failures.started {
        failures.started = stamp;
        failures.wait_until = stamp + length;
        return Some(failures.wait_until);
    }
    let left = match steady {
        Some(elapsed) => length - i64::try_from(elapsed).unwrap_or(i64::MAX).min(length),
        None => failures.wait_until - stamp,
    };
    (left > 0).then_some(stamp + left)
}

/// What `parental.json` and the vault keep.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
struct Stored {
    pin: Option<Hashed>,
    recovery: Option<Hashed>,
    #[serde(default)]
    rules: Rules,
    #[serde(default)]
    extra: Option<Extra>,
    #[serde(default)]
    failures: Failures,
    /// The installations' own JVM options and Java that a parent saved with the PIN,
    /// by installation (a digest of both): only these take part in a launch.
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    java_by_parent: BTreeMap<String, String>,
}

/// The most installations whose own Java a parent approved.
const MAX_JAVA_APPROVED: usize = 500;

/// What an installation's own JVM options and Java come to, for [`Stored::java_by_parent`].
fn java_digest(options: &str, java: Option<&std::path::Path>) -> String {
    use sha2::Digest;
    let mut hash = sha2::Sha256::new();
    hash.update(options.trim().as_bytes());
    hash.update([0]);
    if let Some(java) = java {
        hash.update(java.to_string_lossy().as_bytes());
    }
    hex::encode(hash.finalize())
}

/// The most counted on one day (seconds): this device's finished games and the
/// account's other devices. Kept apart from `Stored`, so an older launcher
/// still reads the control.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
struct Counted {
    day: NaiveDate,
    here: u64,
    elsewhere: u64,
    /// The game open when the clock last looked: counted until its end is.
    #[serde(default)]
    open: Option<Open>,
}

/// A game open: when it started and when the clock last saw it (Unix seconds, by the
/// server's clock once it is known).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
struct Open {
    start: i64,
    seen: i64,
    /// Its start as the run has it, by the device's clock: which game this is. A count
    /// kept by a launcher before 1.2.9 has none, and `start` is the run's own there.
    #[serde(default)]
    run: i64,
}

impl Open {
    fn is(&self, run: i64) -> bool {
        run == if self.run == 0 { self.start } else { self.run }
    }

    fn seconds_in(&self, (from, to): (i64, i64)) -> u64 {
        crate::play_history::overlap(self.start, self.seen, from, to)
    }
}

impl Counted {
    fn sound(&self) -> bool {
        self.here <= DAY_SECONDS
            && self.elsewhere <= DAY_SECONDS
            && self.open.is_none_or(|o| o.start <= o.seen)
    }

    /// The larger count of one day.
    fn most(self, b: Self) -> Self {
        Self {
            day: self.day,
            here: self.here.max(b.here),
            elsewhere: self.elsewhere.max(b.elsewhere),
            open: match (self.open, b.open) {
                (Some(x), Some(y)) => Some(if x.seen >= y.seen { x } else { y }),
                (x, y) => x.or(y),
            },
        }
    }

    fn is_empty(&self) -> bool {
        self.here == 0 && self.elsewhere == 0 && self.open.is_none()
    }
}

/// The counts of the last days this device's clock showed, a day once, oldest first.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize)]
struct DayCounts(Vec<Counted>);

impl DayCounts {
    fn parse(bytes: &[u8]) -> Self {
        /// A launcher before 1.2.9 kept one day alone.
        #[derive(Deserialize)]
        #[serde(untagged)]
        enum Kept {
            Days(Vec<Counted>),
            One(Counted),
        }
        let read = match serde_json::from_slice(bytes) {
            Ok(Kept::Days(days)) => days,
            Ok(Kept::One(day)) => vec![day],
            Err(_) => Vec::new(),
        };
        let mut days = Self::default();
        for day in read.into_iter().filter(Counted::sound) {
            days.raise(day);
        }
        days
    }

    fn on(&self, day: NaiveDate) -> Option<Counted> {
        self.0.iter().find(|c| c.day == day).copied()
    }

    /// The open game whose run began at `run`, on whichever day it was last seen.
    fn open(&self, run: i64) -> Option<Open> {
        let open = self.0.iter().filter_map(|c| c.open);
        open.filter(|o| o.is(run)).max_by_key(|o| o.seen)
    }

    /// Puts `new` in place of its day's count.
    fn set(&mut self, new: Counted) {
        self.0.retain(|c| c.day != new.day);
        // Nothing counted: no day to keep in another's place.
        if new.is_empty() {
            return;
        }
        self.0.push(new);
        self.0.sort_by_key(|c| c.day);
        while self.0.len() > DAYS_KEPT {
            // The day counted now stays, whatever the clock says of the others.
            let oldest = usize::from(self.0[0].day == new.day);
            self.0.remove(oldest);
        }
    }

    /// Raises its day's count to at least `new`.
    fn raise(&mut self, new: Counted) {
        let most = self.on(new.day).map_or(new, |old| old.most(new));
        self.set(most);
    }
}

/// Why play is closed, and until when.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Closed {
    pub reason: ClosedReason,
    pub until: DateTime<chrono::Utc>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum ClosedReason {
    Limit,
    Bedtime,
}

/// Parental control as the interface shows it (src/lib/contracts.ts `ParentalView`).
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ParentalView {
    pub on: bool,
    pub unlocked_until: Option<DateTime<chrono::Utc>>,
    pub wait_until: Option<DateTime<chrono::Utc>>,
    pub rules: Rules,
    pub today_minutes: u64,
    pub extra_minutes: u32,
    pub left_minutes: Option<u64>,
    pub closed: Option<Closed>,
}

/// The answer to a PIN.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Answer {
    pub ok: bool,
    pub tries_left: u8,
    pub view: ParentalView,
}

/// A local day's start and end, in Unix seconds, on this device's clock.
pub fn local_day(day: NaiveDate) -> (i64, i64) {
    day_bounds(&chrono::Local, day)
}

fn day_bounds<Tz: TimeZone>(tz: &Tz, day: NaiveDate) -> (i64, i64) {
    (
        first_at(tz, day.and_time(NaiveTime::MIN)),
        first_at(tz, (day + Days::new(1)).and_time(NaiveTime::MIN)),
    )
}

fn at_minute<Tz: TimeZone>(tz: &Tz, day: NaiveDate, minute: u16) -> i64 {
    let time = NaiveTime::from_num_seconds_from_midnight_opt(u32::from(minute) * 60, 0)
        .unwrap_or(NaiveTime::MIN);
    first_at(tz, day.and_time(time))
}

/// The moment the clock shows `local`, or the first one after it where daylight saving
/// skips it (in some zones the clock skips midnight itself).
fn first_at<Tz: TimeZone>(tz: &Tz, local: chrono::NaiveDateTime) -> i64 {
    (0..=4 * 60)
        .find_map(|minutes| {
            tz.from_local_datetime(&(local + chrono::Duration::minutes(minutes)))
                .earliest()
        })
        .map_or_else(|| local.and_utc().timestamp(), |t| t.timestamp())
}

fn utc(seconds: i64) -> DateTime<chrono::Utc> {
    DateTime::from_timestamp(seconds, 0).unwrap_or_default()
}

/// Where today stands under `stored`'s rules at `now`, with `played` seconds today.
fn today<Tz: TimeZone>(stored: &Stored, now: &DateTime<Tz>, played: u64) -> Today {
    let tz = now.timezone();
    let day = now.date_naive();
    let stamp = now.timestamp();
    let rules = &stored.rules;
    let day_text = day.format("%Y-%m-%d").to_string();
    let extra_minutes = stored
        .extra
        .as_ref()
        .filter(|e| e.day == day_text)
        .map_or(0, |e| e.minutes);
    let weekend = matches!(day.weekday(), Weekday::Sat | Weekday::Sun);
    let limit = if weekend {
        rules.weekend_minutes
    } else {
        rules.weekday_minutes
    };
    let played_minutes = played / 60;
    let daily_left: Option<u64> =
        limit.map(|l| u64::from(l + extra_minutes).saturating_sub(played_minutes));
    let mut left = daily_left;
    let tomorrow = day + Days::new(1);
    let mut closed = None;
    if let Some(bed) = rules.bedtime {
        let minute = u16::try_from(now.hour() * 60 + now.minute()).unwrap_or(0);
        let in_bed = if bed.from < bed.to {
            minute >= bed.from && minute < bed.to
        } else {
            minute >= bed.from || minute < bed.to
        };
        let pass = stored.extra.as_ref().map_or(0, |e| e.pass_until);
        if in_bed && stamp >= pass {
            let ends_today = minute < bed.to;
            let until = at_minute(&tz, if ends_today { day } else { tomorrow }, bed.to);
            closed = Some(Closed {
                reason: ClosedReason::Bedtime,
                until: utc(until),
            });
        } else if !in_bed {
            // Bedtime coming later today shortens what is left, unless time the parent
            // gave runs past its start.
            let starts = at_minute(&tz, day, bed.from).max(pass);
            if starts > stamp {
                let until_bed = u64::try_from(starts - stamp)
                    .map(|seconds| seconds.div_ceil(60))
                    .unwrap_or(0);
                left = Some(left.map_or(until_bed, |l| l.min(until_bed)));
            }
        } else {
            let until_pass = u64::try_from(pass - stamp)
                .map(|seconds| seconds.div_ceil(60))
                .unwrap_or(0);
            left = Some(left.map_or(until_pass, |l| l.min(until_pass)));
        }
    }
    if closed.is_none() && daily_left == Some(0) {
        // Open again tomorrow, or when tomorrow's bedtime ends.
        let mut until = day_bounds(&tz, tomorrow).0;
        if let Some(bed) = rules.bedtime.filter(|b| b.from > b.to || b.from == 0) {
            until = until.max(at_minute(&tz, tomorrow, bed.to));
        }
        closed = Some(Closed {
            reason: ClosedReason::Limit,
            until: utc(until),
        });
    }
    Today {
        played_minutes,
        extra_minutes,
        left: if closed.is_some() { Some(0) } else { left },
        closed,
    }
}

struct Today {
    played_minutes: u64,
    extra_minutes: u32,
    left: Option<u64>,
    closed: Option<Closed>,
}

/// The game open now, timed by the launcher's own steady clock, so a device clock moved
/// before or during the game does not change how long it ran.
struct Running {
    /// Its start as the run has it, by the device's clock.
    run: i64,
    /// Seconds it had run when first seen here, and when that was.
    before: i64,
    seen: Instant,
    /// Its end was counted ([`Parental::played`]).
    over: bool,
}

impl Running {
    fn seconds(&self) -> i64 {
        let since = i64::try_from(self.seen.elapsed().as_secs()).unwrap_or(i64::MAX);
        self.before.saturating_add(since)
    }
}

struct Inner {
    root: Option<DataRoot>,
    stored: Stored,
    /// When the PIN was given: by the clock, and on the steady one.
    unlocked: Option<(i64, Instant)>,
    running: Option<Running>,
    /// This device's clock minus the server's, from the last answer that said (seconds).
    skew: i64,
    /// Seconds of finished games today, by day, until the next game ends.
    finished: Option<(NaiveDate, u64)>,
    /// The most counted each of the last days, here and, as sync said, on the account's
    /// other devices: the day's limit counts every device together.
    counted: DayCounts,
    /// When the running wait for a wrong PIN began, on the monotonic clock.
    wait_clock: Option<Instant>,
}

/// The launcher's parental control.
pub struct Parental {
    inner: Mutex<Inner>,
}

/// The one parental control of this process.
pub fn shared() -> &'static Parental {
    static SHARED: OnceLock<Parental> = OnceLock::new();
    SHARED.get_or_init(|| Parental {
        inner: Mutex::new(Inner {
            root: None,
            stored: Stored::default(),
            unlocked: None,
            running: None,
            skew: 0,
            finished: None,
            counted: DayCounts::default(),
            wait_clock: None,
        }),
    })
}

fn parse(bytes: &[u8]) -> Option<Stored> {
    serde_json::from_slice::<Stored>(bytes)
        .ok()
        .filter(|s| s.rules.check().is_ok() && s.java_by_parent.len() <= MAX_JAVA_APPROVED)
}

#[cfg(not(test))]
fn vault() -> std::sync::Arc<dyn crate::auth::vault::SecretStore> {
    crate::auth::vault::system_store()
}

/// Tests keep the vault's copies in memory, never in the system's vault. Each test (a
/// thread of its own) has its own: a count another one keeps of a later day would win.
#[cfg(test)]
fn vault() -> std::sync::Arc<dyn crate::auth::vault::SecretStore> {
    thread_local! {
        static TEST: std::sync::Arc<crate::auth::vault::MemoryStore> = std::sync::Arc::default();
    }
    TEST.with(|store| store.clone())
}

impl Parental {
    fn lock(&self) -> std::sync::MutexGuard<'_, Inner> {
        self.inner.lock().unwrap_or_else(PoisonError::into_inner)
    }

    /// Reads the saved control. The vault's copy wins: a file deleted or edited
    /// by hand does not open a lock set there.
    pub fn load(&self, root: &DataRoot) {
        let file = crate::icons::read_small(&root.parental(), MAX_FILE).and_then(|b| parse(&b));
        let kept = vault()
            .get(VAULT_KEY)
            .ok()
            .flatten()
            .and_then(|s| parse(s.expose().as_bytes()));
        let stored = match (kept, file) {
            (Some(kept), _) => kept,
            (None, Some(file)) => file,
            (None, None) => Stored::default(),
        };
        let file = crate::icons::read_small(&root.parental_today(), MAX_FILE)
            .map_or_else(DayCounts::default, |b| DayCounts::parse(&b));
        let kept = vault()
            .get(DAY_KEY)
            .ok()
            .flatten()
            .map_or_else(DayCounts::default, |s| {
                DayCounts::parse(s.expose().as_bytes())
            });
        let mut inner = self.lock();
        inner.root = Some(root.clone());
        inner.stored = stored;
        inner.finished = None;
        inner.counted = file;
        for day in kept.0 {
            inner.counted.raise(day);
        }
    }

    /// Keeps today's count, while the control is on.
    fn save_counted(inner: &Inner) {
        let (Some(root), Some(_)) = (&inner.root, &inner.stored.pin) else {
            return;
        };
        let Ok(text) = serde_json::to_string(&inner.counted) else {
            return;
        };
        let _ = atomic::write_private(&root.parental_today(), text.as_bytes());
        let _ = vault().put(DAY_KEY, &SecretString::new(text));
    }

    /// Raises the count to at least `here` and `elsewhere` seconds on `day`.
    fn count(inner: &mut Inner, day: NaiveDate, here: u64, elsewhere: u64) {
        let new = Counted {
            day,
            here: here.min(DAY_SECONDS),
            elsewhere: elsewhere.min(DAY_SECONDS),
            open: None,
        };
        let before = inner.counted.clone();
        inner.counted.raise(new);
        if before != inner.counted {
            Self::save_counted(inner);
        }
    }

    fn counted_on(inner: &Inner, day: NaiveDate) -> Counted {
        inner.counted.on(day).unwrap_or(Counted {
            day,
            here: 0,
            elsewhere: 0,
            open: None,
        })
    }

    fn save(inner: &Inner) -> LauncherResult<()> {
        let bytes = serde_json::to_vec(&inner.stored)
            .map_err(|_| LauncherError::internal("Couldn’t save parental control settings."))?;
        // Only the launcher's own control (loaded from its data folder) is kept; a
        // test's never reaches the system's vault.
        let Some(root) = &inner.root else {
            return Ok(());
        };
        // Each copy on its own: a file that cannot be written leaves the vault's, which
        // wins at the next start, up to date; without a vault the file alone keeps it.
        let filed = atomic::write_private(&root.parental(), &bytes).is_ok();
        let text = String::from_utf8(bytes).unwrap_or_default();
        let vaulted = vault().put(VAULT_KEY, &SecretString::new(text)).is_ok();
        if filed || vaulted {
            Ok(())
        } else {
            Err(LauncherError::internal(
                "Couldn’t save parental control settings.",
            ))
        }
    }

    /// Saves a change, or puts the control back as it was when nothing keeps it: a PIN
    /// or rule that would last only until the launcher closes is none.
    fn save_or_undo(inner: &mut Inner, before: &Stored) -> LauncherResult<()> {
        Self::save(inner).inspect_err(|_| {
            inner.stored = before.clone();
        })
    }

    /// Notes the server's clock from an answer's `Date` (Unix seconds): a device
    /// clock moved more than ten minutes counts by the server's.
    pub fn server_time(&self, server: i64) {
        let skew = chrono::Utc::now().timestamp() - server;
        self.lock().skew = if skew.abs() > 600 { skew } else { 0 };
    }

    /// How far the device's clock is ahead of the server's (seconds, 0 when it is not
    /// known or within ten minutes), for the play history's entry of a game.
    pub fn clock_ahead(&self) -> i64 {
        self.lock().skew
    }

    /// A game ended, before the play history writes it: its part of today is added to
    /// today's count, whatever the history holds by now, and it is no longer open.
    pub fn played(&self, game: &crate::play_history::Entry) {
        let mut inner = self.lock();
        let now = Self::now(&inner);
        let day = now.date_naive();
        let bounds = local_day(day);
        // Before the history holds it: a count read from the history then is never
        // added to twice.
        let mut counted = Self::counted_on(&inner, day);
        // The entry is by the device's clock, the day by the server's.
        let start = game.started_at.saturating_sub(inner.skew);
        let end = start.saturating_add(i64::from(
            game.seconds.min(crate::play_history::MAX_RUN_SECONDS),
        ));
        if game.seconds >= crate::play_history::MIN_RUN_SECONDS {
            let part = crate::play_history::overlap(start, end, bounds.0, bounds.1);
            counted.here = counted.here.saturating_add(part).min(DAY_SECONDS);
        }
        // The game noted open was this one (its run began a moment before its process).
        let run = inner.running.as_ref().map(|r| r.run);
        if counted.open.is_some_and(|o| {
            run.is_some_and(|run| o.is(run)) || (o.start <= end && o.seen >= start - 60)
        }) {
            counted.open = None;
        }
        if let Some(running) = inner.running.as_mut() {
            running.over = true;
        }
        inner.counted.set(counted);
        inner.finished = None;
        Self::save_counted(&inner);
    }

    /// When the game whose run began at `run` (by the device's clock) started, by the
    /// clock at `now`: `now` less the time it has run. `None` once its end was counted.
    fn started(inner: &mut Inner, now: &DateTime<chrono::Local>, run: i64) -> Option<i64> {
        let device = now.timestamp().saturating_add(inner.skew);
        let running = match inner.running.take() {
            Some(running) if running.run == run => running,
            _ => Running {
                run,
                // Never less than it was seen to run before the launcher was closed.
                before: device
                    .saturating_sub(run)
                    .max(Self::seen_running(inner, run))
                    .min(i64::from(crate::play_history::MAX_RUN_SECONDS)),
                seen: Instant::now(),
                over: false,
            },
        };
        let started = (!running.over).then(|| now.timestamp().saturating_sub(running.seconds()));
        inner.running = Some(running);
        started
    }

    /// Seconds the game whose run began at `run` was seen to run by the count kept on disk,
    /// 0 for another game.
    fn seen_running(inner: &Inner, run: i64) -> i64 {
        inner
            .counted
            .open(run)
            .map_or(0, |o| o.seen.saturating_sub(o.start).max(0))
    }

    /// [`Self::seen_running`] of a game an earlier launcher started.
    pub fn ran(&self, run: i64) -> i64 {
        Self::seen_running(&self.lock(), run)
    }

    /// The clock saw the game whose run began at `run` open: noted, so the minutes count even
    /// when the launcher ends before the game does. Another game noted before and never
    /// seen to end counts from now on as finished.
    pub fn still_open(&self, run: i64) {
        let mut inner = self.lock();
        let now = Self::now(&inner);
        let day = now.date_naive();
        let Some(start) = Self::started(&mut inner, &now, run) else {
            return;
        };
        Self::here_today(&mut inner, &now, Some(run));
        let mut counted = Self::counted_on(&inner, day);
        if let Some(old) = counted.open.filter(|o| !o.is(run)) {
            counted.here = counted
                .here
                .saturating_add(old.seconds_in(local_day(day)))
                .min(DAY_SECONDS);
            inner.finished = None;
        }
        counted.open = Some(Open {
            start,
            seen: now.timestamp(),
            run,
        });
        inner.counted.set(counted);
        Self::save_counted(&inner);
    }

    /// Minutes played on `day` on the account's other devices, from sync
    /// A day holds at most 1440 minutes; a smaller count than one heard
    /// before that day (sync turned off, a device forgotten) leaves it as it was.
    pub fn played_elsewhere(&self, day: NaiveDate, minutes: u64) {
        let mut inner = self.lock();
        Self::count(&mut inner, day, 0, minutes.min(1440) * 60);
    }

    fn now(inner: &Inner) -> DateTime<chrono::Local> {
        chrono::Local::now() - chrono::Duration::seconds(inner.skew)
    }

    /// Today and the seconds played today on this device, as sync between
    /// devices sends them.
    pub fn played_here(&self, running: Option<i64>) -> (NaiveDate, u64) {
        let mut inner = self.lock();
        let now = Self::now(&inner);
        (
            now.date_naive(),
            Self::here_today(&mut inner, &now, running),
        )
    }

    /// Seconds played today on every device: this one's and the others' sync said.
    fn played_today(inner: &mut Inner, now: &DateTime<chrono::Local>, running: Option<i64>) -> u64 {
        let elsewhere = Self::counted_on(inner, now.date_naive()).elsewhere;
        Self::here_today(inner, now, running) + elsewhere
    }

    /// Seconds played today in every installation: finished games and the one open.
    fn here_today(inner: &mut Inner, now: &DateTime<chrono::Local>, running: Option<i64>) -> u64 {
        let day = now.date_naive();
        let (from, to) = local_day(day);
        let finished = match inner.finished {
            Some((d, s)) if d == day => s,
            _ => {
                let s = inner.root.as_ref().map_or(0, |root| {
                    // Kept by the device's clock; the day is the server's.
                    let device = now.timestamp().saturating_add(inner.skew);
                    let mut entries = crate::play_history::read(root, device);
                    for entry in &mut entries {
                        entry.started_at = entry.started_at.saturating_sub(entry.clock_ahead);
                    }
                    crate::play_history::played_between(&entries, None, from, to)
                });
                // Never less than counted before today: the history may have been
                // reset, or be another data folder's.
                Self::count(inner, day, s, 0);
                let s = Self::counted_on(inner, day).here.max(s);
                inner.finished = Some((day, s));
                s
            }
        };
        let open = running
            .and_then(|run| Self::started(inner, now, run))
            .map_or(0, |start| {
                crate::play_history::overlap(start, now.timestamp(), from, to)
            });
        // A game noted open that this launcher does not run: its end was never seen.
        let unseen = Self::counted_on(inner, day)
            .open
            .filter(|o| !running.is_some_and(|run| o.is(run)))
            .map_or(0, |o| o.seconds_in((from, to)));
        finished + open + unseen
    }

    fn view_of(inner: &mut Inner, running: Option<i64>) -> ParentalView {
        let now = Self::now(inner);
        let stamp = now.timestamp();
        let on = inner.stored.pin.is_some();
        let played = Self::played_today(inner, &now, running);
        let today = today(&inner.stored, &now, played);
        let wait = Self::wait(inner, stamp);
        ParentalView {
            on,
            // The window counts by this device's clock: a moved one gets its own time.
            unlocked_until: Self::open_until(inner, stamp).map(|u| utc(u + inner.skew)),
            wait_until: wait.map(|w| utc(w + inner.skew)),
            rules: inner.stored.rules.clone(),
            today_minutes: today.played_minutes,
            extra_minutes: today.extra_minutes,
            left_minutes: if on { today.left } else { None },
            closed: today.closed.filter(|_| on).map(|c| Closed {
                until: c.until + chrono::Duration::seconds(inner.skew),
                ..c
            }),
        }
    }

    /// The control as the interface shows it; `running` is the open game's start.
    pub fn view(&self, running: Option<i64>) -> ParentalView {
        Self::view_of(&mut self.lock(), running)
    }

    /// What the parent chose about other players' files; `All` while no PIN is set.
    pub fn players_mods(&self) -> PlayersMods {
        let inner = self.lock();
        if inner.stored.pin.is_some() {
            inner.stored.rules.players_mods
        } else {
            PlayersMods::All
        }
    }

    /// Notes `instance`'s own JVM options and Java as the parent's, when they are saved
    /// with the PIN given lately; saved without, they wait for it.
    pub fn saved_java(&self, instance: &str, options: &str, java: Option<&std::path::Path>) {
        let mut inner = self.lock();
        if inner.stored.pin.is_none() {
            return;
        }
        let digest = java_digest(options, java);
        if inner.stored.java_by_parent.get(instance) == Some(&digest) {
            return;
        }
        if Self::is_open(&inner) {
            if inner.stored.java_by_parent.len() >= MAX_JAVA_APPROVED
                && !inner.stored.java_by_parent.contains_key(instance)
            {
                return;
            }
            inner
                .stored
                .java_by_parent
                .insert(instance.to_owned(), digest);
        } else {
            inner.stored.java_by_parent.remove(instance);
        }
        let _ = Self::save(&inner);
    }

    /// Whether `instance`'s own JVM options or Java wait for the parent: the control is
    /// on and they were not saved with the PIN (set before it, or changed by hand).
    pub fn java_waits(
        &self,
        instance: &str,
        options: &str,
        java: Option<&std::path::Path>,
    ) -> bool {
        if options.trim().is_empty() && java.is_none() {
            return false;
        }
        let inner = self.lock();
        inner.stored.pin.is_some()
            && inner.stored.java_by_parent.get(instance) != Some(&java_digest(options, java))
    }

    /// Safe chat is on (the mod is told before each game).
    pub fn safe_chat(&self) -> bool {
        let inner = self.lock();
        inner.stored.pin.is_some() && inner.stored.rules.safe_chat
    }

    /// When the running wait ends, by the clock now.
    fn wait(inner: &mut Inner, stamp: i64) -> Option<i64> {
        let steady = inner.wait_clock.map(|t| t.elapsed().as_secs());
        let end = wait_end(&mut inner.stored.failures, stamp, steady);
        if end.is_none() {
            inner.wait_clock = None;
        }
        end
    }

    /// Checks `secret` as the PIN (or, with `recovery`, the recovery code), counting
    /// a wrong one. A wait not over yet refuses without counting.
    fn try_secret(inner: &mut Inner, secret: &SecretString, recovery: bool) -> (bool, u8) {
        let stamp = Self::now(inner).timestamp();
        if Self::wait(inner, stamp).is_some() {
            return (false, 0);
        }
        let kept = if recovery {
            &inner.stored.recovery
        } else {
            &inner.stored.pin
        };
        let good = kept.as_ref().is_some_and(|k| pin::matches(secret, k));
        let failures = &mut inner.stored.failures;
        if good {
            *failures = Failures::default();
            inner.wait_clock = None;
            return (true, FREE_TRIES);
        }
        failures.count = failures.count.saturating_add(1);
        let left = FREE_TRIES.saturating_sub(failures.count);
        if left == 0 {
            let wait = failures.next_wait.clamp(FIRST_WAIT, LONGEST_WAIT);
            failures.wait_until = stamp + i64::from(wait);
            failures.started = stamp;
            inner.wait_clock = Some(Instant::now());
            failures.next_wait = (wait * 2).min(LONGEST_WAIT);
            failures.count = FREE_TRIES - 1;
        }
        (false, left)
    }

    fn answer(inner: &mut Inner, ok: bool, tries_left: u8, running: Option<i64>) -> Answer {
        let _ = Self::save(inner);
        Answer {
            ok,
            tries_left,
            view: Self::view_of(inner, running),
        }
    }

    /// Sets a new PIN: the first one freely, a later one with the current PIN or the
    /// recovery code as `proof`. Answers the new recovery code, shown once.
    pub fn set_pin(
        &self,
        proof: &SecretString,
        new_pin: &SecretString,
    ) -> LauncherResult<SecretString> {
        if !pin::valid_pin(new_pin.expose()) {
            return Err(LauncherError::invalid_input("A PIN must be 4 to 6 digits."));
        }
        let mut inner = self.lock();
        // Rules opened with the PIN lately need no proof again.
        let open = proof.expose().is_empty() && Self::is_open(&inner);
        if inner.stored.pin.is_some() && !open {
            let code = pin::normal_code(proof.expose());
            let (ok, _) = match code {
                Some(code) => Self::try_secret(&mut inner, &SecretString::new(code), true),
                None => Self::try_secret(&mut inner, proof, false),
            };
            if !ok {
                let _ = Self::save(&inner);
                return Err(LauncherError::invalid_input(
                    "The PIN or recovery code is wrong.",
                ));
            }
        }
        let code = pin::new_code()
            .ok_or_else(|| LauncherError::internal("Couldn’t get random numbers."))?;
        let plain = pin::normal_code(code.expose()).unwrap_or_default();
        let first = inner.stored.pin.is_none();
        let before = inner.stored.clone();
        inner.stored.pin = Some(
            pin::hash(new_pin)
                .ok_or_else(|| LauncherError::internal("Couldn’t get random numbers."))?,
        );
        inner.stored.recovery = Some(
            pin::hash(&SecretString::new(plain))
                .ok_or_else(|| LauncherError::internal("Couldn’t get random numbers."))?,
        );
        if first {
            // A new control starts with the safe chat on.
            inner.stored.rules.safe_chat = true;
        }
        Self::save_or_undo(&mut inner, &before)?;
        let stamp = Self::now(&inner).timestamp();
        inner.unlocked = Some((stamp, Instant::now()));
        Ok(code)
    }

    /// Opens the rules for ten minutes with the PIN.
    pub fn unlock(&self, secret: &SecretString, running: Option<i64>) -> Answer {
        let mut inner = self.lock();
        let (ok, left) = Self::try_secret(&mut inner, secret, false);
        if ok {
            let stamp = Self::now(&inner).timestamp();
            inner.unlocked = Some((stamp, Instant::now()));
        }
        Self::answer(&mut inner, ok, left, running)
    }

    /// Closes the rules again.
    pub fn relock(&self, running: Option<i64>) -> ParentalView {
        let mut inner = self.lock();
        inner.unlocked = None;
        Self::view_of(&mut inner, running)
    }

    /// Whether a parent set a PIN: the control is on.
    pub fn has_pin(&self) -> bool {
        self.lock().stored.pin.is_some()
    }

    /// Whether the rules are open now.
    pub fn unlocked(&self) -> bool {
        let inner = self.lock();
        inner.stored.pin.is_none() || Self::is_open(&inner)
    }

    /// The PIN was given lately and the rules are open.
    fn is_open(inner: &Inner) -> bool {
        Self::open_until(inner, Self::now(inner).timestamp()).is_some()
    }

    /// When the rules opened with the PIN close, by the clock at `stamp`. The clock and
    /// the steady one each end it: a clock moved back does not make it longer, nor does
    /// a device that slept, where the steady one stands still.
    fn open_until(inner: &Inner, stamp: i64) -> Option<i64> {
        let (at, steady) = inner.unlocked.filter(|_| inner.stored.pin.is_some())?;
        let gone = i64::try_from(steady.elapsed().as_secs()).unwrap_or(i64::MAX);
        let left = UNLOCKED_SECONDS - gone.max(stamp - at);
        (left > 0).then_some(stamp + left)
    }

    /// Changes the rules; the PIN must have been given lately.
    pub fn set_rules(&self, rules: Rules, running: Option<i64>) -> LauncherResult<ParentalView> {
        rules.check()?;
        let mut inner = self.lock();
        if !Self::is_open(&inner) {
            return Err(LauncherError::invalid_input(
                "Enter the parent's PIN first.",
            ));
        }
        let before = inner.stored.clone();
        inner.stored.rules = rules;
        Self::save_or_undo(&mut inner, &before)?;
        Ok(Self::view_of(&mut inner, running))
    }

    /// Gives `minutes` more today with the PIN; in bedtime it opens play that long.
    pub fn more_time(
        &self,
        secret: &SecretString,
        minutes: u32,
        running: Option<i64>,
    ) -> LauncherResult<Answer> {
        if !EXTRA_STEPS.contains(&minutes) {
            return Err(LauncherError::invalid_input(
                "You can add 15, 30 or 60 minutes.",
            ));
        }
        let mut inner = self.lock();
        let (ok, left) = Self::try_secret(&mut inner, secret, false);
        if ok {
            let now = Self::now(&inner);
            let day = now.date_naive().format("%Y-%m-%d").to_string();
            let stamp = now.timestamp();
            let prev = inner.stored.extra.take();
            let same_day_minutes = prev
                .as_ref()
                .filter(|e| e.day == day)
                .map_or(0, |e| e.minutes);
            let pass_from = prev.as_ref().map_or(stamp, |e| e.pass_until.max(stamp));
            inner.stored.extra = Some(Extra {
                day,
                minutes: same_day_minutes.saturating_add(minutes).min(MAX_LIMIT),
                pass_until: pass_from + i64::from(minutes) * 60,
            });
        }
        Ok(Self::answer(&mut inner, ok, left, running))
    }

    /// Turns the control off with the PIN: the hashes and rules go.
    pub fn turn_off(&self, secret: &SecretString, running: Option<i64>) -> Answer {
        let mut inner = self.lock();
        let (ok, left) = if secret.expose().is_empty() && Self::is_open(&inner) {
            (true, FREE_TRIES)
        } else {
            Self::try_secret(&mut inner, secret, false)
        };
        if ok {
            inner.stored = Stored::default();
            inner.unlocked = None;
            if inner.root.is_some() {
                let _ = vault().delete(VAULT_KEY);
            }
        }
        Self::answer(&mut inner, ok, left, running)
    }
}

/// The Unix time of an answer's `Date` header, when it is a sane one.
pub fn http_date(headers: &reqwest::header::HeaderMap) -> Option<i64> {
    let text = headers.get(reqwest::header::DATE)?.to_str().ok()?;
    if text.len() > 64 {
        return None;
    }
    let time = chrono::DateTime::parse_from_rfc2822(text).ok()?.timestamp();
    // 2024 to 2200: anything else is junk, not a clock.
    (1_704_067_200..7_258_118_400)
        .contains(&time)
        .then_some(time)
}

#[cfg(test)]
mod tests;
