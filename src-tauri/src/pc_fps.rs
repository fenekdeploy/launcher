//! How a game ran on a computer, for the anonymous counts: one `pc_fps` key a
//! game, every part a word of a fixed list, as phones send `phone_fps`. The
//! service sees "a light Windows computer with an Intel card ran 1.21 at 15 to 30 frames
//! a second with stutters", never the computer, its card's model, the game's exact
//! version, its mods or its worlds.
//!
//! The key is `pc_fps:<tier>/<system>/<card>/<versions>/<graphics>/<fps>/<stutters>/<mods>/<smooth>`.

use crate::frames::FrameSample;
use crate::phone_fps::{GRAPHICS, MODS, STUTTERS, VERSIONS, stutter_word, version_band};
use crate::smooth::Tier;

pub const SYSTEMS: [&str; 3] = ["windows", "mac", "linux"];
pub const TIERS: [&str; 3] = ["light", "middle", "strong"];
/// Who made the graphics cards: one maker, `two` makers at once (a laptop with a fast
/// card), `compat` when compatibility mode drew the game, else `other`.
pub const CARDS: [&str; 7] = ["intel", "amd", "nvidia", "apple", "two", "compat", "other"];
/// Frames a second as most frames came (the median), in ranges: under 30 is what Smooth
/// play is for, 60 a screen's usual rate.
pub const FPS: [&str; 6] = ["0-15", "15-30", "30-45", "45-60", "60-100", "100+"];
pub const SMOOTH: [&str; 2] = ["off", "on"];

/// What `key` is made of.
pub struct Game<'a> {
    pub tier: Tier,
    pub card: &'static str,
    pub version: &'a str,
    pub vulkan: bool,
    pub sample: &'a FrameSample,
    pub mods: bool,
    pub smooth: bool,
}

/// The word after `pc_fps:` of a game on this computer; `None` on a phone or when a part
/// is not one of the lists'.
pub fn key(game: &Game) -> Option<String> {
    key_on(system()?, game)
}

fn key_on(system: &'static str, game: &Game) -> Option<String> {
    let parts = [
        tier_word(game.tier),
        system,
        game.card,
        version_band(game.version),
        GRAPHICS[usize::from(game.vulkan)],
        fps_range(game.sample.fps),
        stutter_word(game.sample.stutters, game.sample.seconds),
        MODS[usize::from(game.mods)],
        SMOOTH[usize::from(game.smooth)],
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
        &TIERS, &SYSTEMS, &CARDS, &VERSIONS, &GRAPHICS, &FPS, &STUTTERS, &MODS, &SMOOTH,
    ];
    let parts: Vec<&str> = word.split('/').collect();
    parts.len() == lists.len()
        && parts
            .iter()
            .zip(lists)
            .all(|(part, list)| list.contains(part))
}

fn system() -> Option<&'static str> {
    if crate::smooth::PHONE {
        None
    } else if cfg!(windows) {
        Some(SYSTEMS[0])
    } else if cfg!(target_os = "macos") {
        Some(SYSTEMS[1])
    } else if cfg!(target_os = "linux") {
        Some(SYSTEMS[2])
    } else {
        None
    }
}

pub fn tier_word(tier: Tier) -> &'static str {
    match tier {
        Tier::Light => TIERS[0],
        Tier::Middle => TIERS[1],
        Tier::Strong => TIERS[2],
    }
}

pub fn fps_range(fps: u32) -> &'static str {
    match fps {
        0..15 => FPS[0],
        15..30 => FPS[1],
        30..45 => FPS[2],
        45..60 => FPS[3],
        60..100 => FPS[4],
        _ => FPS[5],
    }
}

/// The maker word of PCI vendors (lowercase hex, with or without `0x`): one maker, `two`
/// when there are cards of two or more, `other` when none is known.
pub fn maker_of(vendors: &[String]) -> &'static str {
    let mut makers: Vec<&'static str> = vendors
        .iter()
        .map(|v| match v.trim_start_matches("0x") {
            "8086" => CARDS[0],
            "1002" | "1022" => CARDS[1],
            "10de" => CARDS[2],
            "106b" => CARDS[3],
            _ => CARDS[6],
        })
        .filter(|m| *m != CARDS[6])
        .collect();
    makers.sort_unstable();
    makers.dedup();
    match makers.as_slice() {
        [] => CARDS[6],
        [one] => one,
        _ => CARDS[4],
    }
}

/// This computer's maker word: `compat` when compatibility mode drew the game, Apple on
/// an Apple silicon Mac, else from the display devices Windows or Linux keeps.
pub fn card_here(compat: bool) -> &'static str {
    if compat {
        return CARDS[5];
    }
    if cfg!(all(target_os = "macos", target_arch = "aarch64")) {
        return CARDS[3];
    }
    if cfg!(windows) {
        return maker_of(&crate::compat::card::display_vendors());
    }
    if cfg!(target_os = "linux") {
        let vendors: Vec<String> = crate::launch::advanced::gpu::cards()
            .into_iter()
            .map(|c| c.vendor)
            .collect();
        return maker_of(&vendors);
    }
    CARDS[6]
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

    #[test]
    fn a_game_is_one_key_of_known_words() {
        let s = sample(22, 9, 600);
        let game = Game {
            tier: Tier::Light,
            card: "intel",
            version: "1.21.4",
            vulkan: false,
            sample: &s,
            mods: false,
            smooth: false,
        };
        assert_eq!(
            key_on("windows", &game).as_deref(),
            Some("light/windows/intel/1.21-26.1/opengl/15-30/few/vanilla/off")
        );
        let s = sample(140, 40, 300);
        let game = Game {
            tier: Tier::Strong,
            card: "two",
            version: "26.4-snapshot-8",
            vulkan: true,
            sample: &s,
            mods: true,
            smooth: true,
        };
        assert_eq!(
            key_on("linux", &game).as_deref(),
            Some("strong/linux/two/26.2+/vulkan/100+/many/mods/on")
        );
        // A card word of no list is no key.
        let game = Game {
            card: "matrox",
            ..game
        };
        assert_eq!(key_on("linux", &game), None);
    }

    #[test]
    fn only_words_of_the_lists_pass() {
        assert!(fine("middle/mac/apple/old/opengl/45-60/none/vanilla/off"));
        for junk in [
            "middle/mac/apple/old/opengl/45-60/none/vanilla",
            "middle/mac/apple/old/opengl/45-60/none/vanilla/off/x",
            "middle/mac/apple/1.21.4/opengl/45-60/none/vanilla/off",
            "middle/bsd/apple/old/opengl/45-60/none/vanilla/off",
            "middle/mac/apple/old/opengl/44-60/none/vanilla/off",
            "",
        ] {
            assert!(!fine(junk), "{junk}");
        }
        assert!(!fine(&"a/".repeat(60)));
    }

    #[test]
    fn frames_fall_in_their_ranges() {
        assert_eq!(fps_range(0), "0-15");
        assert_eq!(fps_range(29), "15-30");
        assert_eq!(fps_range(30), "30-45");
        assert_eq!(fps_range(59), "45-60");
        assert_eq!(fps_range(99), "60-100");
        assert_eq!(fps_range(400), "100+");
    }

    #[test]
    fn makers_are_read_from_vendors() {
        let v = |list: &[&str]| list.iter().map(|s| (*s).to_owned()).collect::<Vec<_>>();
        assert_eq!(maker_of(&v(&["8086"])), "intel");
        assert_eq!(maker_of(&v(&["0x10de"])), "nvidia");
        assert_eq!(maker_of(&v(&["8086", "10de"])), "two");
        assert_eq!(maker_of(&v(&["1002", "1002"])), "amd");
        assert_eq!(maker_of(&v(&["80ee"])), "other");
        assert_eq!(maker_of(&v(&["80ee", "8086"])), "intel");
        assert_eq!(maker_of(&[]), "other");
    }
}
