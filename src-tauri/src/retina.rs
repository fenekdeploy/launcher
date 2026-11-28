//! The game's window at the screen's full pixels or fewer. On a Mac it is
//! "Retina sharpness": with it off, the window draws one pixel a point instead of
//! Retina's four, 30 to 60% more frames on the Mac mini (Retina workflow). On Windows it
//! is "Full screen sharpness", offered where the main screen's scale is above 100%: with it
//! off, the game's window is made without Windows' scale and Windows stretches it, so a 4K
//! screen at 200% gets a 1920x1080 picture, 60% more frames in full screen on the game-test
//! machine. The player turns it off in the installation's window settings, or Smooth play
//! does when drawing the picture is what slows the game down; the player's choice wins. The
//! frame counter (`mod/agents/frames`, `Retina.java`) does it when the launch gives the game
//! [`PROPERTY_OFF`]: on a Mac GLFW's Retina hint and the window's size as the
//! framebuffer's for LWJGL 3.3 (1.19 and later), SDL's high pixel density for 26.x; on
//! Windows the window thread made unaware of the scale before GLFW or SDL makes the window.
//! LWJGL 3.2's callbacks (1.13 to 1.18) cannot be given the smaller size, and LWJGL 2
//! (before 1.13) draws a pixel a point already.

use crate::storage::models::InstanceFile;

use std::sync::atomic::{AtomicU32, Ordering};

/// The main screen's scale on Windows in percent, as the launcher last saw it (100 until
/// then).
static SCREEN_SCALE: AtomicU32 = AtomicU32::new(100);

/// A scale factor in percent, from 100 to 500; anything else is 100.
fn percent_of(factor: f64) -> u32 {
    let percent = (factor * 100.0).round();
    if percent.is_finite() && (100.0..=500.0).contains(&percent) {
        percent as u32
    } else {
        100
    }
}

/// Keeps the main screen's scale factor (Tauri's, 1.0 at 100%): read at the start and
/// when a window's scale changes.
pub fn note_screen_scale(factor: f64) {
    SCREEN_SCALE.store(percent_of(factor), Ordering::Relaxed);
}

/// The main screen's scale on Windows in percent; `None` elsewhere.
pub fn windows_scale() -> Option<u32> {
    cfg!(windows).then(|| SCREEN_SCALE.load(Ordering::Relaxed))
}

/// Whether this computer has the setting: a Mac, or Windows with the main screen's
/// scale above 100%.
pub fn offered() -> bool {
    cfg!(target_os = "macos") || windows_scale().is_some_and(|scale| scale > 100)
}

/// The frame counter's switch.
pub const PROPERTY_OFF: &str = "-Dfenekskins.retina=off";

/// The name of Smooth play's part for it (`shared/smooth-plan.json`).
pub const PART: &str = "retina";

/// Whether the game's window is drawn without Retina: the player's choice or a part of
/// Smooth play's.
pub fn off(instance: &InstanceFile) -> bool {
    instance.retina_off
        || instance
            .smooth
            .as_ref()
            .is_some_and(|record| record.parts.iter().any(|part| part.retina))
}

/// The player's choice, `on` or off. Turned on, it also takes Smooth play's part out, so
/// the window draws at Retina's pixels again.
pub fn choose(instance: &mut InstanceFile, on: bool) {
    instance.retina_off = !on;
    if let Some(record) = instance.smooth.as_mut().filter(|_| on) {
        record.parts.retain(|part| !part.retina);
    }
}

/// Whether the game opens its window through LWJGL 3.3 or SDL, where the switch works:
/// 1.19 and later, the year-numbered versions and the weekly snapshots after 1.19's release
/// (22w24a on).
pub fn draws_retina(version_id: &str) -> bool {
    let mut parts = version_id.split(['.', '-', ' ', '_']);
    let first = parts.next().unwrap_or_default();
    if first == "1" {
        return parts
            .next()
            .and_then(|minor| minor.parse::<u32>().ok())
            .is_some_and(|minor| minor >= 19);
    }
    if let Ok(year) = first.parse::<u32>() {
        return year >= 25;
    }
    let Some((year, rest)) = version_id.split_once('w') else {
        return false;
    };
    let week: String = rest.chars().take_while(char::is_ascii_digit).collect();
    if year.len() != 2
        || !year.bytes().all(|b| b.is_ascii_digit())
        || !(1..=2).contains(&week.len())
    {
        return false;
    }
    year.parse::<u32>()
        .ok()
        .zip(week.parse::<u32>().ok())
        .is_some_and(|date| date >= (22, 24))
}

/// Whether this launch opens the game's window at fewer pixels: without Retina, or without
/// Windows' scale.
pub fn in_launch(instance: &InstanceFile) -> bool {
    offered() && off(instance) && draws_retina(&instance.version_id)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_lwjgl_3_and_sdl_games_have_retina() {
        for yes in [
            "1.19",
            "1.19-pre1",
            "1.20.1",
            "1.21.1",
            "1.21.11",
            "26.3",
            "26.4-snapshot-10",
            "25w14a",
            "23w51b",
            "22w24a",
            "1.21.4-pre1",
        ] {
            assert!(draws_retina(yes), "{yes}");
        }
        for no in [
            "1.18.2", "1.13", "1.12.2", "1.8.9", "1.7.10", "22w19a", "18w01a", "17w31a", "b1.7.3",
            "a1.0.4", "c0.30", "", "junk", "1", "1.x", "99999w1a",
        ] {
            assert!(!draws_retina(no), "{no}");
        }
    }

    #[test]
    fn a_scale_is_kept_in_percent_within_bounds() {
        assert_eq!(percent_of(1.0), 100);
        assert_eq!(percent_of(1.25), 125);
        assert_eq!(percent_of(2.0), 200);
        assert_eq!(percent_of(1.749_999), 175);
        assert_eq!(percent_of(5.0), 500);
        for junk in [
            0.0,
            0.5,
            -2.0,
            5.1,
            1e9,
            f64::NAN,
            f64::INFINITY,
            f64::NEG_INFINITY,
        ] {
            assert_eq!(percent_of(junk), 100, "{junk}");
        }
    }

    #[test]
    fn the_players_choice_wins_over_smooth_play() {
        let mut instance: InstanceFile = serde_json::from_value(serde_json::json!({
            "schemaVersion": 1,
            "id": crate::storage::paths::InstanceId::generate(),
            "displayName": "A",
            "versionId": "1.21.1",
            "manifestSha1": null,
            "createdAt": "2026-11-21T00:00:00Z",
            "maxHeapMib": 4096,
            "resolution": {"width": 1280, "height": 720}
        }))
        .unwrap();
        assert!(!off(&instance));
        choose(&mut instance, false);
        assert!(off(&instance));
        choose(&mut instance, true);
        assert!(!off(&instance));
        assert!(!in_launch(&instance), "Retina on gives the game nothing");
        // Smooth play's part turns it off; the player turning it on takes the part out.
        instance.smooth = Some(
            serde_json::from_value(serde_json::json!({
                "since": "2026-11-21T00:00:00Z",
                "tier": "middle",
                "need": "gpu",
                "parts": [
                    {"name": "renderer", "step": 0},
                    {"name": "retina", "step": 0, "retina": true}
                ],
                "next": 1
            }))
            .unwrap(),
        );
        assert!(off(&instance));
        assert_eq!(in_launch(&instance), offered());
        instance.version_id = "1.12.2".to_owned();
        assert!(
            !in_launch(&instance),
            "LWJGL 2 draws a pixel a point already"
        );
        choose(&mut instance, true);
        assert!(!off(&instance));
        let parts = &instance.smooth.as_ref().unwrap().parts;
        assert_eq!(parts.len(), 1);
        assert_eq!(parts[0].name, "renderer");
    }
}
