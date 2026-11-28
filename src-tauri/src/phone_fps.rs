//! How a game ran on a phone, for the anonymous counts: one `phone_fps` key a
//! game, every part a word of a fixed list, so the service sees "a game on an Adreno 6xx
//! at 70 % ran 25 to 35 frames a second and got warm" and never the phone, the game's
//! exact version, its mods or its worlds.
//!
//! The key is `phone_fps:<chip>/<percent>/<versions>/<graphics>/<fps>/<stutters>/<heat>/<memory>/<mods>`.

use std::io::Read;
use std::path::Path;

use crate::frames::FrameSample;

/// The graphics chip's family, as `phone_gpu` counts it.
pub const CHIPS: [&str; 15] = crate::launch::phone::GPU_FAMILIES;
/// The percent of the screen the game was drawn at.
pub const PERCENTS: [&str; 11] = [
    "50", "55", "60", "65", "70", "75", "80", "85", "90", "95", "100",
];
/// The game's version, roughly: before 1.13 (and every alpha, beta and classic), 1.13 to
/// 1.20, 1.21 to 26.1, and 26.2 on (Vulkan on phones).
pub const VERSIONS: [&str; 5] = ["old", "1.13-1.20", "1.21-26.1", "26.2+", "other"];
pub const GRAPHICS: [&str; 2] = ["opengl", "vulkan"];
/// Frames a second as most frames came (the median), in ranges.
/// The edges are the counter's colours: under 20 jerky, from 30 smooth.
pub const FPS: [&str; 6] = ["0-15", "15-20", "20-30", "30-40", "40-50", "50+"];
/// Frames of 50 ms and longer a minute: none, up to 3, more.
pub const STUTTERS: [&str; 3] = ["none", "few", "many"];
/// The phone's worst heat in the game.
pub const HEAT: [&str; 3] = ["cool", "warm", "hot"];
/// Whether Android said the phone was short of memory during the game.
pub const MEMORY: [&str; 2] = ["ok", "low"];
pub const MODS: [&str; 2] = ["vanilla", "mods"];

/// The run's file the game screen writes its worst heat and memory to (`FpsMeter.kt`).
pub const STRAIN_FILE: &str = "phone-state";
const MAX_STRAIN_BYTES: u64 = 64;

/// What `key` is made of.
pub struct Game<'a> {
    pub chip: &'a str,
    pub percent: u8,
    pub version: &'a str,
    pub vulkan: bool,
    pub sample: &'a FrameSample,
    pub strain: (&'static str, &'static str),
    pub mods: bool,
}

/// The word after `phone_fps:` of a game; `None` when a part is not one of the lists'.
pub fn key(game: &Game) -> Option<String> {
    let chip = CHIPS.iter().find(|c| **c == game.chip)?;
    let percent = PERCENTS.iter().find(|p| **p == game.percent.to_string())?;
    let parts = [
        *chip,
        *percent,
        version_band(game.version),
        GRAPHICS[usize::from(game.vulkan)],
        fps_range(game.sample.fps),
        stutter_word(game.sample.stutters, game.sample.seconds),
        game.strain.0,
        game.strain.1,
        MODS[usize::from(game.mods)],
    ];
    let word = parts.join("/");
    fine(&word).then_some(word)
}

/// Whether `word` is one `key` makes: nine parts, each of its own list.
pub fn fine(word: &str) -> bool {
    if word.len() > 96 {
        return false;
    }
    let lists: [&[&str]; 9] = [
        &CHIPS, &PERCENTS, &VERSIONS, &GRAPHICS, &FPS, &STUTTERS, &HEAT, &MEMORY, &MODS,
    ];
    let parts: Vec<&str> = word.split('/').collect();
    parts.len() == lists.len()
        && parts
            .iter()
            .zip(lists)
            .all(|(part, list)| list.contains(part))
}

/// The rough band of a version ID.
pub fn version_band(version: &str) -> &'static str {
    let number = |text: Option<&str>| text.and_then(|t| t.parse::<u32>().ok());
    // Alpha, beta, classic, indev, infdev and the first pre-classic ones.
    if ["a", "b", "c", "rd-", "inf-", "in-"].iter().any(|p| {
        version
            .strip_prefix(p)
            .is_some_and(|rest| rest.starts_with(|c: char| c.is_ascii_digit()))
    }) {
        return VERSIONS[0];
    }
    let base = version.split(['-', ' ']).next().unwrap_or("");
    let mut parts = base.split('.');
    let (Some(major), minor) = (number(parts.next()), number(parts.next())) else {
        return VERSIONS[4];
    };
    match (major, minor) {
        (1, Some(0..13)) => VERSIONS[0],
        (1, Some(13..21)) => VERSIONS[1],
        (1, Some(21..)) => VERSIONS[2],
        // Releases by year from 2026 (26.1, 26.2 …).
        (26, Some(0..2)) => VERSIONS[2],
        (26, Some(2..)) | (27..100, Some(_)) => VERSIONS[3],
        _ => VERSIONS[4],
    }
}

pub fn fps_range(fps: u32) -> &'static str {
    match fps {
        0..15 => FPS[0],
        15..20 => FPS[1],
        20..30 => FPS[2],
        30..40 => FPS[3],
        40..50 => FPS[4],
        _ => FPS[5],
    }
}

/// Stutters a minute of counted play as a word.
pub fn stutter_word(stutters: u32, seconds: u32) -> &'static str {
    if stutters == 0 {
        return STUTTERS[0];
    }
    let minutes = u64::from(seconds.max(60)) / 60;
    if u64::from(stutters) <= 3 * minutes {
        STUTTERS[1]
    } else {
        STUTTERS[2]
    }
}

/// The game's worst heat and memory from the run's `phone-state`: two known words, else
/// `None` (a game screen that never wrote it, or junk).
pub fn read_strain(run_dir: &Path) -> Option<(&'static str, &'static str)> {
    let path = run_dir.join(STRAIN_FILE);
    let meta = std::fs::symlink_metadata(&path).ok()?;
    if !meta.is_file() || meta.len() > MAX_STRAIN_BYTES {
        return None;
    }
    let mut text = String::new();
    std::fs::File::open(&path)
        .ok()?
        .take(MAX_STRAIN_BYTES)
        .read_to_string(&mut text)
        .ok()?;
    strain_of(&text)
}

fn strain_of(text: &str) -> Option<(&'static str, &'static str)> {
    let mut words = text.split_ascii_whitespace();
    let (heat, memory) = (words.next()?, words.next()?);
    let heat = HEAT.iter().find(|h| **h == heat)?;
    let memory = MEMORY.iter().find(|m| **m == memory)?;
    words.next().is_none().then_some((*heat, *memory))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn sample(fps: u32, stutters: u32, seconds: u32) -> FrameSample {
        FrameSample {
            at: chrono::Utc::now(),
            seconds,
            fps,
            low: fps,
            stutters,
            smooth: false,
            behind: 0,
        }
    }

    fn game<'a>(sample: &'a FrameSample, version: &'a str) -> Game<'a> {
        Game {
            chip: "adreno-6xx",
            percent: 70,
            version,
            vulkan: false,
            sample,
            strain: ("warm", "ok"),
            mods: true,
        }
    }

    #[test]
    fn a_game_is_one_key_of_known_words() {
        let s = sample(27, 2, 600);
        assert_eq!(
            key(&game(&s, "1.21.4")).as_deref(),
            Some("adreno-6xx/70/1.21-26.1/opengl/20-30/few/warm/ok/mods")
        );
        let s = sample(60, 0, 120);
        let mut g = game(&s, "26.4-snapshot-8");
        g.vulkan = true;
        g.mods = false;
        g.strain = ("cool", "low");
        assert_eq!(
            key(&g).as_deref(),
            Some("adreno-6xx/70/26.2+/vulkan/50+/none/cool/low/vanilla")
        );
    }

    #[test]
    fn a_part_outside_the_lists_makes_no_key() {
        let s = sample(40, 0, 120);
        let mut g = game(&s, "1.20.1");
        g.chip = "adreno-642l";
        assert_eq!(key(&g), None);
        let mut g = game(&s, "1.20.1");
        g.percent = 72;
        assert_eq!(key(&g), None);
        let mut g = game(&s, "1.20.1");
        g.percent = 101;
        assert_eq!(key(&g), None);
    }

    #[test]
    fn versions_fall_in_their_bands() {
        for (version, band) in [
            ("1.7.10", "old"),
            ("1.12.2", "old"),
            ("b1.7.3", "old"),
            ("a1.2.6", "old"),
            ("c0.30", "old"),
            ("rd-132211", "old"),
            ("inf-20100618", "old"),
            ("1.13", "1.13-1.20"),
            ("1.20.6", "1.13-1.20"),
            ("1.21", "1.21-26.1"),
            ("1.21.11", "1.21-26.1"),
            ("26.1", "1.21-26.1"),
            ("26.1.2", "1.21-26.1"),
            ("26.2", "26.2+"),
            ("26.4-snapshot-8", "26.2+"),
            ("27.1", "26.2+"),
            ("25w14a", "other"),
            ("", "other"),
            ("x", "other"),
            ("1", "other"),
            ("../1.21", "other"),
            ("99999999999999999999.1", "other"),
        ] {
            assert_eq!(version_band(version), band, "{version}");
        }
    }

    #[test]
    fn frames_and_stutters_fall_in_their_ranges() {
        assert_eq!(fps_range(0), "0-15");
        assert_eq!(fps_range(14), "0-15");
        assert_eq!(fps_range(15), "15-20");
        assert_eq!(fps_range(29), "20-30");
        assert_eq!(fps_range(30), "30-40");
        assert_eq!(fps_range(49), "40-50");
        assert_eq!(fps_range(50), "50+");
        assert_eq!(fps_range(u32::MAX), "50+");
        assert_eq!(stutter_word(0, 600), "none");
        assert_eq!(stutter_word(30, 600), "few");
        assert_eq!(stutter_word(31, 600), "many");
        assert_eq!(stutter_word(3, 10), "few");
        assert_eq!(stutter_word(u32::MAX, u32::MAX), "many");
    }

    #[test]
    fn every_key_passes_the_check_and_junk_does_not() {
        for chip in CHIPS {
            for version in ["1.12.2", "1.20.1", "1.21.4", "26.3", "?"] {
                let s = sample(20, 9, 60);
                let mut g = game(&s, version);
                g.chip = chip;
                assert!(fine(&key(&g).unwrap()));
            }
        }
        for junk in [
            "",
            "adreno-6xx/70/1.21-26.1/opengl/20-30/few/warm/ok",
            "adreno-6xx/70/1.21-26.1/opengl/20-30/few/warm/ok/mods/x",
            "adreno-6xx/70/1.21-26.1/opengl/20-30/few/warm/ok/Mods",
            "adreno-6xx/70/1.21-26.1/opengl/20-30/few/warm/ok/mods ",
            "adreno-6xx/71/1.21-26.1/opengl/20-30/few/warm/ok/mods",
            "adreno-6xx//1.21-26.1/opengl/20-30/few/warm/ok/mods",
            "adreno-6xx/70/1.21-26.1/opengl/20-30/few/warm/ok/mods\n",
            "<script>/70/1.21-26.1/opengl/20-30/few/warm/ok/mods",
        ] {
            assert!(!fine(junk), "{junk:?}");
        }
    }

    #[test]
    fn the_strain_file_takes_two_known_words_only() {
        assert_eq!(strain_of("warm low\n"), Some(("warm", "low")));
        assert_eq!(strain_of("cool ok"), Some(("cool", "ok")));
        for junk in [
            "",
            "warm",
            "low warm",
            "warm low x",
            "WARM low",
            "hot  okay",
            "\u{0}",
            "warm\nlow\nok",
        ] {
            assert_eq!(strain_of(junk), None, "{junk:?}");
        }
        let dir = tempfile::tempdir().unwrap();
        assert_eq!(read_strain(dir.path()), None);
        std::fs::write(dir.path().join(STRAIN_FILE), "hot ok\n").unwrap();
        assert_eq!(read_strain(dir.path()), Some(("hot", "ok")));
        std::fs::write(dir.path().join(STRAIN_FILE), "hot ok ".repeat(20)).unwrap();
        assert_eq!(read_strain(dir.path()), None);
    }
}
