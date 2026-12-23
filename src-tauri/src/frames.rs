//! Frames of a game, counted on this computer for "Smooth play".
//!
//! The frame counter (`mod/agents/frames`, a Java agent that touches only the call
//! that shows a frame) writes the game's frame times to `frames.json` in the run's
//! folder: bins of 0.1 ms after a minute of warm-up. When the game ends the launcher
//! reads them into a [`FrameSample`] kept with the installation. Nothing is sent.

use std::io::Read as _;
use std::path::Path;

use chrono::{DateTime, Utc};
use serde::{Deserialize, Serialize};

/// The file in the run's folder.
pub const FILE: &str = "frames.json";
const MAX_BYTES: u64 = 512 * 1024;
/// Up to a second; the last bin holds the longer frames. (Counters before 1.0.66 stop at
/// 102.3 ms.)
const BINS: usize = 10_000;
const STEP_NANOS: u64 = 100_000;
/// Shorter games say too little.
pub const MIN_SECONDS: u32 = 60;
/// A frame this long is a stutter the player sees.
const STUTTER_BIN: usize = 500;
/// More frames than this in one bin is not a game (a week at 10 000 fps).
const MAX_COUNT: u64 = 10_000 * 3600 * 24 * 7;

/// How a game ran.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct FrameSample {
    pub at: DateTime<Utc>,
    /// Counted play, after the warm-up.
    pub seconds: u32,
    /// Frames a second, as most frames came (the median frame time).
    pub fps: u32,
    /// The slowest 1% of frames, as frames a second.
    pub low: u32,
    /// Frames of 50 ms and longer.
    pub stutters: u32,
    /// Whether "Smooth play" was on in that game.
    pub smooth: bool,
    /// How far the world's own work (the integrated server) fell behind, in ms a minute
    /// of play, from its "Can't keep up" lines: a weak processor's mark.
    #[serde(default, skip_serializing_if = "is_zero")]
    pub behind: u32,
}

fn is_zero(n: &u32) -> bool {
    *n == 0
}

/// The longest a single "Can't keep up" line counts (ms): the server says how far it is
/// behind after a pause too, such as a laptop's sleep.
pub const MAX_BEHIND_LINE_MS: u64 = 10_000;

/// Behind ms over a game's counted seconds, as ms a minute.
pub fn behind_per_minute(total_ms: u64, seconds: u32) -> u32 {
    if seconds == 0 {
        return 0;
    }
    u32::try_from(total_ms.saturating_mul(60) / u64::from(seconds)).unwrap_or(u32::MAX)
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Report {
    version: u32,
    seconds: u64,
    step: u64,
    bins: Vec<(usize, u64)>,
}

fn fps_of(bin: usize) -> u32 {
    // The middle of the bin: 0.1 ms steps.
    let nanos = (bin as u64 * STEP_NANOS) + STEP_NANOS / 2;
    u32::try_from(1_000_000_000 / nanos).unwrap_or(u32::MAX)
}

/// The sample in a report, or `None` for junk, an unknown format or too short a game.
pub fn parse(text: &[u8], at: DateTime<Utc>, smooth: bool) -> Option<FrameSample> {
    let report: Report = serde_json::from_slice(text).ok()?;
    if report.version != 1 || report.step != STEP_NANOS || report.bins.len() > BINS {
        return None;
    }
    let seconds = u32::try_from(report.seconds).ok()?;
    if seconds < MIN_SECONDS {
        return None;
    }
    let mut bins = vec![0_u64; BINS];
    for (bin, count) in report.bins {
        if bin >= BINS || count > MAX_COUNT || bins[bin] != 0 {
            return None;
        }
        bins[bin] = count;
    }
    let total: u64 = bins.iter().sum();
    if total < u64::from(seconds) {
        // Under a frame a second: not a game that was shown.
        return None;
    }
    // The bin where `share` of the frames have come, counted from the fast end.
    let at_share = |share_per_mille: u64| {
        let wanted = (total * share_per_mille).div_ceil(1000);
        let mut seen = 0;
        bins.iter()
            .position(|count| {
                seen += count;
                seen >= wanted
            })
            .unwrap_or(BINS - 1)
    };
    Some(FrameSample {
        at,
        seconds,
        fps: fps_of(at_share(500)),
        low: fps_of(at_share(990)),
        stutters: u32::try_from(bins[STUTTER_BIN..].iter().sum::<u64>()).unwrap_or(u32::MAX),
        smooth,
        behind: 0,
    })
}

/// The run's report, if the counter wrote one.
pub fn read(run_dir: &Path, smooth: bool) -> Option<FrameSample> {
    let path = run_dir.join(FILE);
    let meta = std::fs::symlink_metadata(&path).ok()?;
    if !meta.is_file() || meta.len() > MAX_BYTES {
        return None;
    }
    let mut bytes = Vec::new();
    std::fs::File::open(&path)
        .ok()?
        .take(MAX_BYTES)
        .read_to_end(&mut bytes)
        .ok()?;
    parse(&bytes, Utc::now(), smooth)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn report(seconds: u64, bins: &str) -> Vec<u8> {
        format!(r#"{{"version":1,"seconds":{seconds},"step":100000,"bins":{bins}}}"#).into_bytes()
    }

    #[test]
    fn a_game_reads_as_its_usual_and_its_slowest_frames() {
        // 99 frames of 16.6 ms (60 fps), one of 55 ms, for two minutes' worth.
        let text = report(120, "[[166,9900],[550,100]]");
        let sample = parse(&text, Utc::now(), true).unwrap();
        assert_eq!(sample.fps, 60);
        assert_eq!(sample.low, 60);
        assert_eq!(sample.stutters, 100);
        let text = report(120, "[[166,9800],[333,200]]");
        let sample = parse(&text, Utc::now(), false).unwrap();
        assert_eq!(sample.fps, 60);
        assert_eq!(sample.low, 29);
        assert_eq!(sample.stutters, 0);
        assert!(!sample.smooth);
    }

    #[test]
    fn slow_frames_of_a_weak_computer_are_told_apart() {
        // The weak laptop's slowest 1%: 184 ms and, after a step that made it worse, 272 ms.
        let low = |bin: usize| {
            let text = report(120, &format!("[[280,3000],[{bin},100]]"));
            parse(&text, Utc::now(), true).unwrap().low
        };
        assert_eq!((low(1840), low(2720)), (5, 3));
        assert_eq!(low(BINS - 1), 1);
    }

    #[test]
    fn junk_and_short_games_give_nothing() {
        let now = Utc::now();
        for junk in [
            report(30, "[[166,9900]]"),
            report(120, "[[10000,10]]"),
            report(120, "[[166,10],[166,10]]"),
            report(120, "[[166,1]]"),
            report(120, &format!("[[166,{}]]", MAX_COUNT + 1)),
            br#"{"version":2,"seconds":120,"step":100000,"bins":[[166,9900]]}"#.to_vec(),
            br#"{"version":1,"seconds":120,"step":1000,"bins":[[166,9900]]}"#.to_vec(),
            br#"{"version":1,"seconds":120,"step":100000,"bins":[[166,9900]],"x":1}"#.to_vec(),
            b"not json".to_vec(),
        ] {
            assert_eq!(parse(&junk, now, true), None);
        }
    }

    #[test]
    fn a_big_or_missing_file_is_not_read() {
        let dir = tempfile::tempdir().unwrap();
        assert_eq!(read(dir.path(), true), None);
        std::fs::write(dir.path().join(FILE), vec![b' '; MAX_BYTES as usize + 1]).unwrap();
        assert_eq!(read(dir.path(), true), None);
        std::fs::write(dir.path().join(FILE), report(120, "[[166,9900]]")).unwrap();
        assert_eq!(read(dir.path(), true).map(|s| s.fps), Some(60));
    }

    #[test]
    fn falling_behind_reads_as_ms_a_minute() {
        assert_eq!(behind_per_minute(3000, 120), 1500);
        assert_eq!(behind_per_minute(3000, 0), 0);
        assert_eq!(behind_per_minute(u64::MAX, 60), u32::MAX);
    }
}
