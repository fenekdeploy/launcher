//! The game's resolution on a phone: the game draws a frame smaller than the
//! screen and Android stretches it over the whole screen, so a weak phone's graphics chip
//! has fewer pixels to fill. An installation keeps `auto` (chosen by the phone's tier) or
//! a percent of each side, 50 to 100 in steps of 5. The game screen (`GameActivity.kt`)
//! sets its surface to that size and turns the touches into the smaller frame's
//! coordinates; looking around keeps its sensitivity.

use serde::{Deserialize, Deserializer, Serialize, Serializer};

use crate::smooth::Tier;

/// The smallest percent: below it the game's own text is too soft to read.
pub const MIN_PERCENT: u8 = 50;
/// The whole screen.
pub const MAX_PERCENT: u8 = 100;
/// The slider's step.
pub const STEP: u8 = 5;

/// An installation's resolution on a phone.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub enum PhoneResolution {
    /// Chosen before each launch by the phone's tier ([`auto_percent`]).
    #[default]
    Auto,
    /// The player's own percent of each side: 50 to 100, a multiple of 5.
    Percent(u8),
}

impl PhoneResolution {
    pub fn is_auto(&self) -> bool {
        *self == Self::Auto
    }

    /// The percent the game is launched with on a phone of `tier`.
    pub fn percent(self, tier: Tier) -> u8 {
        match self {
            Self::Auto => auto_percent(tier),
            Self::Percent(percent) => percent,
        }
    }
}

/// The anonymous statistics' words: whether the percent was "auto" or the
/// player's own, and the percent a phone's game was launched with.
pub const WORDS: [&str; 13] = [
    "auto", "own", "50", "55", "60", "65", "70", "75", "80", "85", "90", "95", "100",
];

/// The two words a phone's game counts: how its percent was chosen, and the percent.
pub fn words(setting: PhoneResolution, percent: u8) -> [&'static str; 2] {
    let kind = if setting.is_auto() {
        WORDS[0]
    } else {
        WORDS[1]
    };
    let at = WORDS[2..]
        .iter()
        .find(|word| word.parse::<u8>().ok() == Some(percent))
        .copied()
        .unwrap_or(WORDS[WORDS.len() - 1]);
    [kind, at]
}

/// Whether `percent` is one the setting takes.
pub fn valid_percent(percent: u64) -> bool {
    (u64::from(MIN_PERCENT)..=u64::from(MAX_PERCENT)).contains(&percent)
        && percent.is_multiple_of(u64::from(STEP))
}

/// Where the game screen leaves a percent the player set in the game's "Controls" window
/// (stage 6): a number and a line end in the run's folder, written again on each
/// change. The core makes it the installation's own after the game.
pub const CHOSEN_FILE: &str = "resolution";
const CHOSEN_MAX: u64 = 8;

/// The percent the player set while the game ran, if the run holds one the setting takes.
/// The file is the game process's, so it is read as anyone's: a link, a long file or
/// anything but such a percent is none.
pub fn chosen_in_game(run: &std::path::Path) -> Option<u8> {
    let text =
        crate::storage::plain::read_small(run, std::path::Path::new(CHOSEN_FILE), CHOSEN_MAX)
            .ok()??;
    let text = text.strip_suffix('\n').unwrap_or(&text);
    if text.is_empty() || !text.bytes().all(|b| b.is_ascii_digit()) {
        return None;
    }
    let percent = text.parse::<u64>().ok().filter(|p| valid_percent(*p))?;
    u8::try_from(percent).ok()
}

/// What "auto" picks on a light phone. The phone lab measured Minecraft 1.21.4 in a new
/// world (15 November 2026): the old Mali phone (light) drew 37 frames a second at
/// 100 %, the same at 75 %, 46 at 60 % and 49 at 50 %. A second run with the interface
/// scale: 45 at 100 % (scale 3), 49.6 at 70 % (scale 2) and 50.5 at 60 %, where the scale
/// falls to 1 and the game's text is half as big. the owner chose 70 %: nearly all the gain with
/// the text still readable.
pub const LIGHT_PERCENT: u8 = 70;

/// [`LIGHT_PERCENT`], or the update server's within the slider's bounds and steps.
pub const LIGHT: crate::signed_data::tuning::Knob = crate::signed_data::tuning::Knob {
    name: "phoneLightPercent",
    built_in: LIGHT_PERCENT as u64,
    min: MIN_PERCENT as u64,
    max: MAX_PERCENT as u64,
};

fn light_percent() -> u8 {
    let value = LIGHT.get();
    let stepped = if value.is_multiple_of(u64::from(STEP)) {
        value
    } else {
        u64::from(LIGHT_PERCENT)
    };
    u8::try_from(stepped).unwrap_or(LIGHT_PERCENT)
}

/// The percent "auto" picks for a phone's tier. The middle and strong lab phones kept
/// their screens' 60 frames a second at every percent, so they keep the whole screen.
pub fn auto_percent(tier: Tier) -> u8 {
    match tier {
        Tier::Light => light_percent(),
        Tier::Middle | Tier::Strong => MAX_PERCENT,
    }
}

/// What "auto" picks on this device, for the settings to show and the launch to take:
/// the percent approved for the phone's chip family from the players' counts,
/// when the update server's data has one, else the phone's tier's, found once since the
/// phone's memory and processor do not change while the launcher runs.
pub fn auto_here(physical_mib: Option<u64>) -> u8 {
    static TIER: std::sync::OnceLock<u8> = std::sync::OnceLock::new();
    if !crate::smooth::PHONE {
        return MAX_PERCENT;
    }
    crate::signed_data::phone_auto::percent(crate::launch::phone::gpu_word()).unwrap_or_else(|| {
        *TIER.get_or_init(|| {
            PhoneResolution::Auto.percent(crate::smooth::this_phone_tier(physical_mib))
        })
    })
}

/// The percent this launch takes: on a phone the installation's setting, on a computer
/// always the whole window.
pub fn for_launch(setting: PhoneResolution, physical_mib: Option<u64>) -> u8 {
    match setting {
        _ if !crate::smooth::PHONE => MAX_PERCENT,
        PhoneResolution::Auto => auto_here(physical_mib),
        PhoneResolution::Percent(percent) => percent,
    }
}

impl Serialize for PhoneResolution {
    fn serialize<S: Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
        match self {
            Self::Auto => serializer.serialize_str("auto"),
            Self::Percent(percent) => serializer.serialize_u8(*percent),
        }
    }
}

/// Strict: "auto" or a whole number the setting takes; anything else is refused. The
/// interface's requests go through this.
impl<'de> Deserialize<'de> for PhoneResolution {
    fn deserialize<D: Deserializer<'de>>(deserializer: D) -> Result<Self, D::Error> {
        let value = serde_json::Value::deserialize(deserializer)?;
        from_value(&value).ok_or_else(|| {
            serde::de::Error::custom("the resolution is \"auto\" or 50 to 100 in steps of 5")
        })
    }
}

fn from_value(value: &serde_json::Value) -> Option<PhoneResolution> {
    match value {
        serde_json::Value::String(word) if word == "auto" => Some(PhoneResolution::Auto),
        serde_json::Value::Number(number) => number
            .as_u64()
            .filter(|percent| valid_percent(*percent))
            .and_then(|percent| u8::try_from(percent).ok())
            .map(PhoneResolution::Percent),
        _ => None,
    }
}

/// `instance.json`'s setting, read leniently: junk reads as "auto", never losing the
/// installation.
pub fn read_lenient<'de, D: Deserializer<'de>>(
    deserializer: D,
) -> Result<PhoneResolution, D::Error> {
    let value = serde_json::Value::deserialize(deserializer)?;
    Ok(from_value(&value).unwrap_or_default())
}

/// A percent kept in `instance.json` (the last counted game's), read leniently: anything
/// but a percent the setting takes reads as none.
pub fn read_percent<'de, D: Deserializer<'de>>(deserializer: D) -> Result<Option<u8>, D::Error> {
    let value = serde_json::Value::deserialize(deserializer)?;
    Ok(match from_value(&value) {
        Some(PhoneResolution::Percent(percent)) => Some(percent),
        _ => None,
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[derive(Deserialize)]
    struct File {
        #[serde(default, deserialize_with = "read_lenient")]
        value: PhoneResolution,
    }

    #[derive(Deserialize)]
    struct Kept {
        #[serde(default, deserialize_with = "read_percent")]
        value: Option<u8>,
    }

    fn kept(value: serde_json::Value) -> Option<u8> {
        serde_json::from_value::<Kept>(json!({ "value": value }))
            .unwrap()
            .value
    }

    #[test]
    fn a_kept_percent_is_one_the_setting_takes_or_none() {
        assert_eq!(kept(json!(60)), Some(60));
        assert_eq!(kept(json!(100)), Some(100));
        for junk in [
            json!("auto"),
            json!(77),
            json!(45),
            json!(-60),
            json!(60.5),
            json!(null),
            json!("60"),
        ] {
            assert_eq!(kept(junk.clone()), None, "{junk}");
        }
        assert_eq!(
            serde_json::from_value::<Kept>(json!({})).unwrap().value,
            None
        );
    }

    fn lenient(value: serde_json::Value) -> PhoneResolution {
        serde_json::from_value::<File>(json!({ "value": value }))
            .unwrap()
            .value
    }

    #[test]
    fn the_setting_takes_auto_and_steps_of_five_from_half_to_whole() {
        assert_eq!(
            serde_json::from_value::<PhoneResolution>(json!("auto")).unwrap(),
            PhoneResolution::Auto
        );
        for percent in (50..=100).step_by(5) {
            assert_eq!(
                serde_json::from_value::<PhoneResolution>(json!(percent)).unwrap(),
                PhoneResolution::Percent(percent)
            );
        }
        assert_eq!(
            serde_json::to_value(PhoneResolution::Auto).unwrap(),
            json!("auto")
        );
        assert_eq!(
            serde_json::to_value(PhoneResolution::Percent(75)).unwrap(),
            json!(75)
        );
    }

    #[test]
    fn junk_is_refused_from_the_interface_and_read_as_auto_from_a_file() {
        for junk in [
            json!(45),
            json!(0),
            json!(-75),
            json!(105),
            json!(77),
            json!(75.5),
            json!(1e300),
            json!(u64::MAX),
            json!(256 + 75),
            json!("75"),
            json!("AUTO"),
            json!(""),
            json!(null),
            json!(true),
            json!([75]),
            json!({ "percent": 75 }),
        ] {
            assert!(
                serde_json::from_value::<PhoneResolution>(junk.clone()).is_err(),
                "{junk}"
            );
            assert_eq!(lenient(junk.clone()), PhoneResolution::Auto, "{junk}");
        }
        assert_eq!(
            serde_json::from_value::<File>(json!({})).unwrap().value,
            PhoneResolution::Auto
        );
        assert_eq!(lenient(json!(60)), PhoneResolution::Percent(60));
    }

    #[test]
    fn auto_draws_less_only_on_a_light_phone_and_a_computer_keeps_the_whole_window() {
        assert_eq!(PhoneResolution::Auto.percent(Tier::Light), 70);
        assert_eq!(PhoneResolution::Auto.percent(Tier::Middle), 100);
        assert_eq!(PhoneResolution::Auto.percent(Tier::Strong), 100);
        assert!(valid_percent(u64::from(LIGHT_PERCENT)));
        for tier in [Tier::Light, Tier::Middle, Tier::Strong] {
            assert_eq!(PhoneResolution::Percent(75).percent(tier), 75);
            assert_eq!(PhoneResolution::Percent(100).percent(tier), 100);
        }
        assert_eq!(words(PhoneResolution::Auto, 60), ["auto", "60"]);
        assert_eq!(words(PhoneResolution::Percent(85), 85), ["own", "85"]);
        // Every percent the setting takes has its word; anything else counts as 100.
        for percent in (50..=100).step_by(5) {
            assert_eq!(
                words(PhoneResolution::Auto, percent)[1],
                percent.to_string()
            );
        }
        assert_eq!(words(PhoneResolution::Auto, 77), ["auto", "100"]);
        assert_eq!(words(PhoneResolution::Auto, 0), ["auto", "100"]);
        if !crate::smooth::PHONE {
            assert_eq!(for_launch(PhoneResolution::Percent(50), Some(4_000)), 100);
        }
    }

    #[test]
    fn a_percent_chosen_in_the_game_is_read_and_junk_is_none() {
        let dir = tempfile::tempdir().unwrap();
        let file = dir.path().join(CHOSEN_FILE);
        assert_eq!(chosen_in_game(dir.path()), None);
        for (text, read) in [
            ("70\n", Some(70)),
            ("50", Some(50)),
            ("100\n", Some(100)),
            ("45\n", None),
            ("72\n", None),
            ("105\n", None),
            ("0\n", None),
            ("", None),
            ("\n", None),
            (" 70\n", None),
            ("70 \n", None),
            ("+70\n", None),
            ("-70\n", None),
            ("70\n\n", None),
            ("7e1\n", None),
            ("auto\n", None),
            ("000000070", None),
            ("70\u{0}\n", None),
        ] {
            std::fs::write(&file, text).unwrap();
            assert_eq!(chosen_in_game(dir.path()), read, "{text:?}");
        }
        // A folder in the file's place is none.
        std::fs::remove_file(&file).unwrap();
        std::fs::create_dir(&file).unwrap();
        assert_eq!(chosen_in_game(dir.path()), None);
        std::fs::remove_dir(&file).unwrap();
        #[cfg(unix)]
        {
            let elsewhere = dir.path().join("elsewhere");
            std::fs::write(&elsewhere, "70\n").unwrap();
            std::os::unix::fs::symlink(&elsewhere, &file).unwrap();
            assert_eq!(chosen_in_game(dir.path()), None);
        }
    }
}
