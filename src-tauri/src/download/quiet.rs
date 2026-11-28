//! Quieter downloads while the game runs.
//!
//! While a game runs, or a world is open to friends, every download of the
//! launcher (game files, Java, mods, worlds, the launcher's own update) takes
//! fewer streams and shares one speed limit: half of the speed the launcher
//! measured at full speed before, never under [`FLOOR`]. The files a launch
//! brings before the game starts are not slowed: while a launch prepares, no
//! game runs yet. «Faster» lifts the limit for what downloads now; it ends
//! once nothing has downloaded for [`BOOST_GAP`], and a new game starts quiet
//! again. There is no setting.
//!
//! The measured speed is kept in `DATA_ROOT/download-speed.json`, a number
//! and nothing else.

use std::path::Path;
use std::sync::{Mutex, MutexGuard, OnceLock, PoisonError};
use std::time::{Duration, Instant};

use serde::{Deserialize, Serialize};

/// Streams at once while quiet, instead of the executor's own number.
pub const QUIET_STREAMS: usize = 2;
/// The limit is never lower than this, in bytes per second.
pub const FLOOR: u64 = 1024 * 1024;
/// A run must bring this much in this time for its speed to count.
pub const MEASURE_MIN_BYTES: u64 = 16 * 1024 * 1024;
pub const MEASURE_MIN_TIME: Duration = Duration::from_secs(3);
/// A boost ends when nothing has downloaded for this long.
pub const BOOST_GAP: Duration = Duration::from_secs(15);
/// The limit lets this much time of bytes through at once.
const BURST: f64 = 0.25;
/// A measured speed above this is not believed (10 GiB/s).
const MAX_SPEED: u64 = 10 * 1024 * 1024 * 1024;
/// The speed file is a few bytes; anything bigger is not read.
const MAX_FILE: u64 = 4096;

#[derive(Debug, Default)]
struct Inner {
    /// A game process runs (from spawn until it exits).
    playing: bool,
    /// A launch prepares its files: nothing is slowed meanwhile.
    preflight: bool,
    /// World servers running (the hosting permit).
    hosting: usize,
    boosted: bool,
    /// Download runs going on now.
    running: usize,
    idle_since: Option<Instant>,
    /// Full speed the launcher last measured, in bytes per second; 0 unknown.
    measured: u64,
    loaded: bool,
    /// The limit's bucket, in bytes, and when it was filled last.
    tokens: f64,
    filled: Option<Instant>,
}

impl Inner {
    fn game(&self) -> bool {
        !self.preflight && (self.playing || self.hosting > 0)
    }

    /// Whether downloads are slowed now; an old boost ends here.
    fn quiet(&mut self, now: Instant) -> bool {
        if self.boosted
            && self.running == 0
            && self
                .idle_since
                .is_some_and(|idle| now.saturating_duration_since(idle) >= BOOST_GAP)
        {
            self.boosted = false;
        }
        self.game() && !self.boosted
    }

    fn rate(&self) -> u64 {
        (self.measured / 2).max(FLOOR)
    }

    /// A game that starts now starts quiet, whatever was boosted before.
    fn changed(&mut self, was_game: bool) {
        if !was_game && self.game() {
            self.boosted = false;
        }
    }
}

/// What «Downloads» shows.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct QuietView {
    /// Something downloads slower now because the game runs.
    pub slowed: bool,
}

type Announce = Box<dyn Fn() + Send + Sync>;

pub struct Quiet {
    inner: Mutex<Inner>,
    announce: OnceLock<Announce>,
}

impl std::fmt::Debug for Quiet {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Quiet").finish_non_exhaustive()
    }
}

impl Default for Quiet {
    fn default() -> Self {
        Self::new()
    }
}

static SHARED: Quiet = Quiet::new();

/// The launcher's one quiet state.
pub fn shared() -> &'static Quiet {
    &SHARED
}

#[derive(Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
struct SpeedFile {
    bytes_per_second: u64,
}

fn read_speed(path: &Path) -> Option<u64> {
    use std::io::Read;
    let file = std::fs::File::open(path).ok()?;
    let mut bytes = Vec::new();
    file.take(MAX_FILE).read_to_end(&mut bytes).ok()?;
    let speed = serde_json::from_slice::<SpeedFile>(&bytes)
        .ok()?
        .bytes_per_second;
    (speed <= MAX_SPEED).then_some(speed)
}

impl Quiet {
    pub const fn new() -> Self {
        Self {
            inner: Mutex::new(Inner {
                playing: false,
                preflight: false,
                hosting: 0,
                boosted: false,
                running: 0,
                idle_since: None,
                measured: 0,
                loaded: false,
                tokens: 0.0,
                filled: None,
            }),
            announce: OnceLock::new(),
        }
    }

    fn lock(&self) -> MutexGuard<'_, Inner> {
        self.inner.lock().unwrap_or_else(PoisonError::into_inner)
    }

    /// What tells the interface that [`Self::view`] changed; it must not wait
    /// for the app state, which may be locked by the caller.
    pub fn on_change(&self, announce: impl Fn() + Send + Sync + 'static) {
        let _ = self.announce.set(Box::new(announce));
    }

    fn changed_view(&self, before: QuietView) {
        if self.view() != before
            && let Some(announce) = self.announce.get()
        {
            announce();
        }
    }

    /// The game's state: a process runs, or a launch prepares its files. The
    /// app state announces it itself.
    pub fn set_game(&self, playing: bool, preflight: bool) {
        let mut inner = self.lock();
        let was = inner.game();
        inner.playing = playing;
        inner.preflight = preflight;
        inner.changed(was);
    }

    /// A world server started or stopped.
    pub fn set_hosting(&self, on: bool) {
        let before = self.view();
        {
            let mut inner = self.lock();
            let was = inner.game();
            inner.hosting = if on {
                inner.hosting.saturating_add(1)
            } else {
                inner.hosting.saturating_sub(1)
            };
            inner.changed(was);
        }
        self.changed_view(before);
    }

    pub fn view(&self) -> QuietView {
        let mut inner = self.lock();
        let quiet = inner.quiet(Instant::now());
        QuietView {
            slowed: quiet && inner.running > 0,
        }
    }

    /// Whether downloads are slowed now.
    pub fn is_quiet(&self) -> bool {
        self.lock().quiet(Instant::now())
    }

    /// Streams a run may use now instead of `full`.
    pub fn streams(&self, full: usize) -> usize {
        if self.is_quiet() {
            full.clamp(1, QUIET_STREAMS)
        } else {
            full
        }
    }

    /// The shared limit in bytes per second.
    pub fn rate(&self) -> u64 {
        self.lock().rate()
    }

    /// How long to wait after receiving `bytes`, when slowed.
    pub fn pace(&self, bytes: u64) -> Option<Duration> {
        self.pace_at(bytes, Instant::now())
    }

    fn pace_at(&self, bytes: u64, now: Instant) -> Option<Duration> {
        let mut inner = self.lock();
        if !inner.quiet(now) {
            inner.filled = None;
            return None;
        }
        let rate = inner.rate() as f64;
        let capacity = rate * BURST;
        let tokens = match inner.filled {
            None => capacity,
            Some(filled) => (inner.tokens
                + now.saturating_duration_since(filled).as_secs_f64() * rate)
                .min(capacity),
        };
        let tokens = tokens - bytes as f64;
        inner.tokens = tokens;
        inner.filled = Some(now);
        (tokens < 0.0).then(|| Duration::from_secs_f64(-tokens / rate))
    }

    /// «Faster»: what downloads now goes at full speed. Whether it changed.
    pub fn boost(&self) -> bool {
        let before = self.view();
        let boosted = {
            let mut inner = self.lock();
            let quiet = inner.quiet(Instant::now());
            if quiet {
                inner.boosted = true;
                inner.idle_since = None;
                inner.filled = None;
            }
            quiet
        };
        self.changed_view(before);
        boosted
    }

    /// A download run starts; it ends when the guard drops.
    pub fn enter(&self) -> Running<'_> {
        let before = self.view();
        {
            let mut inner = self.lock();
            inner.running += 1;
            inner.idle_since = None;
        }
        self.changed_view(before);
        Running { quiet: self }
    }

    fn leave(&self) {
        let before = self.view();
        {
            let mut inner = self.lock();
            inner.running = inner.running.saturating_sub(1);
            if inner.running == 0 {
                inner.idle_since = Some(Instant::now());
            }
        }
        self.changed_view(before);
    }

    /// Reads the speed measured before, once.
    pub fn load(&self, path: &Path) {
        if self.lock().loaded {
            return;
        }
        let speed = read_speed(path);
        let mut inner = self.lock();
        if !inner.loaded {
            inner.loaded = true;
            if inner.measured == 0 {
                inner.measured = speed.unwrap_or(0);
            }
        }
    }

    /// A run at full speed brought `bytes` in `elapsed`: the new speed to
    /// keep, when it counts. A slower run pulls the speed down by half the
    /// difference, a faster one sets it.
    pub fn measured(&self, bytes: u64, elapsed: Duration) -> Option<u64> {
        if bytes < MEASURE_MIN_BYTES || elapsed < MEASURE_MIN_TIME {
            return None;
        }
        let speed = ((bytes as f64 / elapsed.as_secs_f64()) as u64).min(MAX_SPEED);
        let mut inner = self.lock();
        inner.measured = if speed >= inner.measured {
            speed
        } else {
            inner.measured - (inner.measured - speed) / 2
        };
        Some(inner.measured)
    }

    /// Keeps the measured speed for the next start.
    pub fn save(path: &Path, speed: u64) {
        if let Ok(bytes) = serde_json::to_vec(&SpeedFile {
            bytes_per_second: speed,
        }) {
            let _ = crate::storage::atomic::write(path, &bytes);
        }
    }
}

/// One download run in progress.
pub struct Running<'a> {
    quiet: &'a Quiet,
}

impl Drop for Running<'_> {
    fn drop(&mut self) {
        self.quiet.leave();
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::Arc;
    use std::sync::atomic::{AtomicUsize, Ordering};

    #[test]
    fn only_a_running_game_or_an_open_world_is_quiet() {
        let quiet = Quiet::new();
        assert!(!quiet.is_quiet());
        assert_eq!(quiet.streams(8), 8);
        quiet.set_game(false, true);
        assert!(
            !quiet.is_quiet(),
            "a launch that prepares brings its files at full speed"
        );
        quiet.set_game(true, false);
        assert!(quiet.is_quiet());
        assert_eq!(quiet.streams(8), QUIET_STREAMS);
        assert_eq!(quiet.streams(1), 1);
        quiet.set_game(false, false);
        assert!(!quiet.is_quiet());
        quiet.set_hosting(true);
        assert!(quiet.is_quiet());
        quiet.set_game(false, true);
        assert!(
            !quiet.is_quiet(),
            "own game launching next to an open world"
        );
        quiet.set_game(false, false);
        quiet.set_hosting(false);
        quiet.set_hosting(false);
        assert!(!quiet.is_quiet(), "an extra stop never goes below none");
        quiet.set_hosting(true);
        assert!(quiet.is_quiet());
    }

    #[test]
    fn the_limit_is_half_the_measured_speed_never_under_the_floor() {
        let quiet = Quiet::new();
        assert_eq!(quiet.rate(), FLOOR, "unknown speed");
        assert_eq!(
            quiet.measured(MEASURE_MIN_BYTES - 1, Duration::from_secs(10)),
            None
        );
        assert_eq!(
            quiet.measured(100 * 1024 * 1024, Duration::from_secs(1)),
            None
        );
        let fast = quiet
            .measured(400 * 1024 * 1024, Duration::from_secs(10))
            .unwrap();
        assert_eq!(fast, 40 * 1024 * 1024);
        assert_eq!(quiet.rate(), 20 * 1024 * 1024);
        // A slower run pulls it halfway down.
        let slower = quiet
            .measured(200 * 1024 * 1024, Duration::from_secs(10))
            .unwrap();
        assert_eq!(slower, 30 * 1024 * 1024);
        let slow = Quiet::new();
        slow.measured(MEASURE_MIN_BYTES, Duration::from_secs(16));
        assert_eq!(slow.rate(), FLOOR, "a slow line still gets the floor");
        let absurd = Quiet::new();
        absurd.measured(u64::MAX, MEASURE_MIN_TIME);
        assert_eq!(absurd.rate(), MAX_SPEED / 2);
    }

    #[test]
    fn the_shared_limit_paces_all_bytes_together() {
        let quiet = Quiet::new();
        let start = Instant::now();
        assert_eq!(quiet.pace_at(FLOOR, start), None, "not quiet");
        quiet.set_game(true, false);
        // The burst passes, then every byte waits its share of the floor.
        let burst = (FLOOR as f64 * BURST) as u64;
        assert_eq!(quiet.pace_at(burst, start), None);
        let wait = quiet.pace_at(FLOOR / 2, start).unwrap();
        assert!((wait.as_secs_f64() - 0.5).abs() < 0.01, "{wait:?}");
        // A second stream waits behind the first.
        let wait = quiet.pace_at(FLOOR / 2, start).unwrap();
        assert!((wait.as_secs_f64() - 1.0).abs() < 0.01, "{wait:?}");
        // Time pays it back.
        let later = start + Duration::from_secs(2);
        assert_eq!(quiet.pace_at(1, later), None);
    }

    #[test]
    fn faster_lifts_it_until_the_downloads_end() {
        let quiet = Quiet::new();
        assert!(!quiet.boost(), "nothing to lift");
        quiet.set_game(true, false);
        let run = quiet.enter();
        assert!(quiet.view().slowed);
        assert!(quiet.boost());
        assert!(!quiet.is_quiet());
        assert!(!quiet.view().slowed);
        assert_eq!(quiet.pace(10 * FLOOR), None);
        drop(run);
        // A run right after the last goes on boosted.
        let next = quiet.enter();
        assert!(!quiet.is_quiet());
        drop(next);
        {
            let mut inner = quiet.lock();
            inner.idle_since = Some(Instant::now() - BOOST_GAP);
        }
        assert!(quiet.is_quiet(), "the boost ended with the downloads");
        // A boost ends with its game too.
        let _run = quiet.enter();
        quiet.boost();
        quiet.set_game(false, false);
        quiet.set_game(true, false);
        assert!(quiet.is_quiet());
    }

    #[test]
    fn the_interface_hears_only_changes() {
        let quiet = Quiet::new();
        let heard = Arc::new(AtomicUsize::new(0));
        let count = Arc::clone(&heard);
        quiet.on_change(move || {
            count.fetch_add(1, Ordering::Relaxed);
        });
        let a = quiet.enter();
        assert_eq!(
            heard.load(Ordering::Relaxed),
            0,
            "full speed: nothing to show"
        );
        quiet.set_hosting(true);
        assert_eq!(heard.load(Ordering::Relaxed), 1);
        let b = quiet.enter();
        assert_eq!(heard.load(Ordering::Relaxed), 1);
        drop(a);
        drop(b);
        assert_eq!(heard.load(Ordering::Relaxed), 2);
    }

    #[test]
    fn the_speed_file_is_bounded_and_checked() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("download-speed.json");
        Quiet::save(&path, 12_345_678);
        let quiet = Quiet::new();
        quiet.load(&path);
        assert_eq!(quiet.rate(), 12_345_678 / 2);
        for junk in [
            "".to_owned(),
            "{".to_owned(),
            r#"{"bytesPerSecond":-1}"#.to_owned(),
            r#"{"bytesPerSecond":"9"}"#.to_owned(),
            format!(r#"{{"bytesPerSecond":{}}}"#, MAX_SPEED + 1),
            format!(r#"{{"bytesPerSecond":1{}}}"#, " ".repeat(5000)),
        ] {
            std::fs::write(&path, junk.as_bytes()).unwrap();
            let quiet = Quiet::new();
            quiet.load(&path);
            assert_eq!(quiet.rate(), FLOOR, "{junk:.40}");
        }
        let missing = Quiet::new();
        missing.load(&dir.path().join("none.json"));
        assert_eq!(missing.rate(), FLOOR);
    }
}
