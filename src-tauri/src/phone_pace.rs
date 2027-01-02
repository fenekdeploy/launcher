//! Steady frames on a phone: the screen's refresh rate, Android's performance
//! hints, sustained performance and the drawing thread on the big cores. The game screen
//! does them (`GamePace.kt`, `android/game/host/gamehost.c`); the launch tells it how
//! strong the phone is, the bounds the update server may tune, and which parts the update
//! server turned off for this phone (the signed kind `phone-pace`), so a part that
//! harms a phone goes off without a new launcher.
//!
//! The game screen leaves the run's `pace` with known words for the anonymous counts:
//! the player's choice, the highest rate the game had, and whether heat or the battery
//! saver held the screen at 60 Hz, or the phone itself kept it lower than asked.
//!
//! Some phones keep a game below the rate it asks for by their maker's own rule (an Honor
//! at 60 Hz, lab runs); only the phone's own setting changes that. Controls then
//! says so and shows the way there, with the names the phone's settings use: the update
//! server's `hints` pick them by the phone's maker, with a built-in list as the fallback.

use std::path::Path;

use serde::Serialize;

use crate::signed_data::tuning::Knob;
use crate::smooth::Tier;

/// The parts the update server may turn off: the screen's rate, the frame hint, Android's
/// sustained performance mode, the big cores, and the game's background threads out of the
/// drawing thread's way (phones that are not strong) (`PacePlan.PARTS` in
/// `GamePace.kt`).
pub const PARTS: [&str; 5] = ["rate", "hint", "sustained", "cores", "threads"];

/// The highest refresh rate a game asks for.
pub const MAX_HZ: Knob = Knob {
    name: "phoneMaxHz",
    built_in: 120,
    min: 60,
    max: 144,
};
/// Android's thermal status from which the phone counts as hot (2: moderate).
pub const HOT_STATUS: Knob = Knob {
    name: "phoneHotStatus",
    built_in: 2,
    min: 1,
    max: 6,
};
/// How long a phone stays cool before the screen goes above 60 Hz again.
pub const COOL_SECONDS: Knob = Knob {
    name: "phoneCoolSeconds",
    built_in: 120,
    min: 30,
    max: 900,
};

/// A new world's spawn chunk radius on a phone that is not strong: the game's rule
/// `spawnChunkRadius` (1.20.5 to 1.21.8), whose default the compat agent lowers from 2
/// (`compat::spawn_chunks_option`). A new world waits for that land before the player
/// comes in: on the lab's weak phones it opened 11 to 18 seconds sooner at 0 than at 2,
/// on strong ones the same. A game before the rule prepares 441 chunks (1.14 to 1.20.4) or
/// 625 (1.4 to 1.13.2) for every world, and the agent lowers that too: a new world of Forge
/// 1.20.1 stood at it for over 3 minutes on the lab's weakest phone. 2 leaves the game's own.
pub const SPAWN_CHUNKS: Knob = Knob {
    name: "phoneSpawnChunks",
    built_in: 0,
    min: 0,
    max: 2,
};

/// The spawn chunk radius a new world gets on a phone of `tier`, when lower than the
/// game's own: only a phone that is not strong, and only while the update server keeps
/// [`SPAWN_CHUNKS`] under 2.
pub fn spawn_chunks(tier: Tier) -> Option<u8> {
    let radius = SPAWN_CHUNKS.get();
    (tier != Tier::Strong && radius < 2).then_some(radius as u8)
}

/// How many milliseconds a phone that is not strong catches its world up before a frame
/// (`compat::catch_up_option`): the game does up to 10 steps of 50 ms' worth of world, and
/// while a step takes that long itself every frame carries all 10. On the lab's weakest
/// phone the first 75 seconds in a world drew 2 frames a second, and 6 to 7 at 100 ms. 0
/// leaves the game as it is.
pub const CATCH_UP_MS: Knob = Knob {
    name: "phoneCatchUpMs",
    built_in: 100,
    min: 0,
    max: 500,
};

/// The time a phone of `tier` catches its world up before a frame: only a phone that is
/// not strong, and only while the update server keeps [`CATCH_UP_MS`] above 0.
pub fn catch_up(tier: Tier) -> Option<u16> {
    let ms = CATCH_UP_MS.get();
    (tier != Tier::Strong && ms > 0).then_some(ms as u16)
}

/// Whether a phone that is not strong keeps the launcher's screen while a game plays (1)
/// or closes it (0). Its web view held 70 to 100 MB on the lab's phones during a game,
/// and only goes with the screen; an empty page in it freed nothing.
pub const KEEP_LAUNCHER: Knob = Knob {
    name: "phoneKeepLauncher",
    built_in: 0,
    min: 0,
    max: 1,
};

/// Whether the launcher's screen closes while a game plays on a phone of `tier`: only a
/// phone that is not strong, where the game's memory is short, and only while the
/// update server keeps [`KEEP_LAUNCHER`] at 0.
pub fn leave_launcher(tier: Tier) -> bool {
    tier != Tier::Strong && KEEP_LAUNCHER.get() == 0
}

/// What the game screen takes (`PacePlan.from` in `GamePace.kt`).
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct PhonePace {
    /// A strong phone's "auto" is the screen's highest rate; any other's is 60 Hz.
    pub strong: bool,
    pub max_hz: u16,
    pub hot_status: u8,
    pub cool_seconds: u16,
    /// Parts of [`PARTS`] turned off for this phone.
    pub off: Vec<&'static str>,
    /// Which of [`HINT_SETTINGS`] and [`HINT_CHOICES`] this phone's settings name.
    pub hint_setting: u8,
    pub hint_choice: u8,
}

/// The names a phone's settings give their refresh rate and its high choice, in the order
/// of the words `rateSettings` and `rateChoices` the game screen gets (`TouchWords`).
pub const HINT_SETTINGS: [&str; 2] = ["refresh_rate", "motion_smoothness"];
pub const HINT_CHOICES: [&str; 2] = ["high", "adaptive"];
/// The most hints, and makers in a hint, the launcher reads; a maker's longest name.
pub const MAX_HINTS: usize = 32;
pub const MAX_MAKERS: usize = 16;
pub const MAX_MAKER_CHARS: usize = 32;

/// Built in, for when the update server's list is missing: the makers whose settings do
/// not say "Screen refresh rate" and "High".
const BUILT_IN_HINTS: [(&str, u8, u8); 1] = [("samsung", 1, 1)];

impl Default for PhonePace {
    fn default() -> Self {
        Self {
            strong: false,
            max_hz: MAX_HZ.built_in as u16,
            hot_status: HOT_STATUS.built_in as u8,
            cool_seconds: COOL_SECONDS.built_in as u16,
            off: Vec::new(),
            hint_setting: 0,
            hint_choice: 0,
        }
    }
}

/// The phone as the update server's rules see it.
#[derive(Debug, Clone, Copy)]
pub struct Phone<'a> {
    /// "Xiaomi 23090RA98G", as the phone names itself.
    pub model: Option<&'a str>,
    /// Its graphics chip's family (`phone::GPU_FAMILIES`).
    pub gpu: &'a str,
    /// Android's API level, 0 when unknown.
    pub android: u32,
}

/// The launch's pace on a phone of `tier`.
pub fn for_launch(tier: Tier, phone: Phone<'_>) -> PhonePace {
    let data = crate::signed_data::current(crate::signed_data::PHONE_PACE);
    let off = data
        .as_ref()
        .map(|data| off_in(data, phone))
        .unwrap_or_default();
    let (hint_setting, hint_choice) = hint_in(data.as_deref(), phone.model);
    PhonePace {
        strong: tier == Tier::Strong,
        max_hz: MAX_HZ.get() as u16,
        hot_status: HOT_STATUS.get() as u8,
        cool_seconds: COOL_SECONDS.get() as u16,
        off,
        hint_setting,
        hint_choice,
    }
}

/// The phone's maker as the hints name it: the first word of its model, in small letters
/// ("HONOR ELI-NX9" is "honor").
fn maker(model: Option<&str>) -> Option<String> {
    let first = model?.split_whitespace().next()?;
    (first.len() <= MAX_MAKER_CHARS).then(|| first.to_ascii_lowercase())
}

/// Which names the phone's settings use (`HINT_SETTINGS`, `HINT_CHOICES`): the first of
/// `data`'s `hints` that names the phone's maker, `{"hints": [{"makers", "setting",
/// "choice"}]}`; without a list there, the built-in one; "Screen refresh rate" and "High"
/// for any other phone. A hint that is not right is passed over.
pub fn hint_in(data: Option<&serde_json::Value>, model: Option<&str>) -> (u8, u8) {
    let Some(maker) = maker(model) else {
        return (0, 0);
    };
    let Some(hints) = data
        .and_then(|d| d.get("hints"))
        .and_then(serde_json::Value::as_array)
    else {
        return BUILT_IN_HINTS
            .iter()
            .find(|(m, ..)| *m == maker)
            .map_or((0, 0), |(_, setting, choice)| (*setting, *choice));
    };
    let index = |value: Option<&serde_json::Value>, among: &[&str]| -> Option<u8> {
        let word = value?.as_str()?;
        among.iter().position(|w| *w == word).map(|i| i as u8)
    };
    for hint in hints.iter().take(MAX_HINTS) {
        let Some(makers) = hint
            .get("makers")
            .and_then(serde_json::Value::as_array)
            .filter(|m| (1..=MAX_MAKERS).contains(&m.len()))
        else {
            continue;
        };
        let (Some(setting), Some(choice)) = (
            index(hint.get("setting"), &HINT_SETTINGS),
            index(hint.get("choice"), &HINT_CHOICES),
        ) else {
            continue;
        };
        if makers.iter().any(|m| m.as_str() == Some(maker.as_str())) {
            return (setting, choice);
        }
    }
    (0, 0)
}

/// The launcher's own parts, not the game screen's: the game's texture updates sent to the
/// driver as they come. A rule that turns one off makes MobileGlues send them in another
/// way (`LAUNCHER_UPLOADS`, `GameActivity.kt`, `android/engine/mobileglues.diff`).
/// `uploads`: updates with rows of any length; off is [`Uploads::Pitch`].
pub const UPLOADS: &str = "uploads";
/// `small_uploads`: many small updates, each on its own; off is [`Uploads::Batch`].
pub const SMALL_UPLOADS: &str = "small_uploads";
/// `gl_thread`: MobileGlues hands the driver's work to a thread of its own; off
/// leaves it on the game's drawing thread ([`gl_thread`]).
pub const GL_THREAD: &str = "gl_thread";
/// The update server's file as the launcher was built, for when its signed copy is missing.
const BUILT_IN: &str = include_str!("../../shared/phone-pace.json");

/// How MobileGlues sends the game's texture updates, as the word `LAUNCHER_UPLOADS` takes.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize)]
pub enum Uploads {
    /// As they come.
    #[default]
    #[serde(rename = "")]
    Direct,
    /// 8-bit ones through a buffer with rows of a whole number of 64 pixels, the only rows
    /// an Adreno 5xx driver updates a texture from quickly.
    #[serde(rename = "pitch")]
    Pitch,
    /// The many small ones of animated sprites as a few large ones: a PowerVR driver behind
    /// ANGLE prepares each on the processor.
    #[serde(rename = "batch")]
    Batch,
}

/// How the game's texture updates go on `phone`: as they come, unless a rule of the update
/// server's (or the built-in copy, while the signed one is missing) turns one of the parts
/// above off for it.
pub fn uploads(phone: Phone<'_>) -> Uploads {
    with_data(|data| uploads_in(data, phone)).unwrap_or_default()
}

/// Whether MobileGlues gives the driver's work a thread of its own (`LAUNCHER_GL_THREAD`,
/// `gl/command_thread.cpp` in `android/engine/mobileglues.diff`): on a phone that is not
/// strong, unless a rule turns [`GL_THREAD`] off for it.
pub fn gl_thread(tier: Tier, phone: Phone<'_>) -> bool {
    tier != Tier::Strong && with_data(|data| !part_off(data, GL_THREAD, phone)).unwrap_or(false)
}

/// What `read` finds in the update server's file, or in the built-in copy while the signed
/// one is missing.
fn with_data<T>(read: impl Fn(&serde_json::Value) -> T) -> Option<T> {
    match crate::signed_data::current(crate::signed_data::PHONE_PACE) {
        Some(data) => Some(read(&data)),
        None => serde_json::from_str(BUILT_IN).ok().map(|data| read(&data)),
    }
}

/// Whether a rule of `data` that holds for `phone` turns `part` off.
fn part_off(data: &serde_json::Value, part: &str, phone: Phone<'_>) -> bool {
    data.get("rules")
        .and_then(serde_json::Value::as_array)
        .is_some_and(|rules| {
            rules.iter().take(MAX_RULES).any(|rule| {
                holds(rule, phone)
                    && rule
                        .get("off")
                        .and_then(serde_json::Value::as_array)
                        .is_some_and(|off| {
                            off.iter().take(MAX_OFF).any(|p| p.as_str() == Some(part))
                        })
            })
        })
}

/// [`uploads`] from `data`: `{"rules": [{…, "off": ["uploads"]}]}`.
pub fn uploads_in(data: &serde_json::Value, phone: Phone<'_>) -> Uploads {
    if part_off(data, UPLOADS, phone) {
        Uploads::Pitch
    } else if part_off(data, SMALL_UPLOADS, phone) {
        Uploads::Batch
    } else {
        Uploads::Direct
    }
}

/// The most rules, models in a rule and characters of a model the launcher reads.
pub const MAX_RULES: usize = 64;
/// The most entries of a rule's `off` read: [`PARTS`] and the launcher's own parts,
/// `animations`, [`UPLOADS`], [`SMALL_UPLOADS`] and [`GL_THREAD`] (`PACE_PARTS` on the update
/// server, which refuses longer).
pub const MAX_OFF: usize = PARTS.len() + 4;
pub const MAX_MODELS: usize = 32;
pub const MAX_MODEL_CHARS: usize = 64;

/// The parts `data`'s rules turn off for `phone`: `{"rules": [{"models", "gpus",
/// "android": [low, high], "off"}]}`. A rule holds for a phone when each list it has
/// names the phone (a model as the phone names itself, ignoring case; a chip family) and
/// its Android is within `android`; a rule with no list holds for every phone. Unknown
/// parts, families and junk are left out; a rule that is not right holds for none.
pub fn off_in(data: &serde_json::Value, phone: Phone<'_>) -> Vec<&'static str> {
    let Some(rules) = data.get("rules").and_then(serde_json::Value::as_array) else {
        return Vec::new();
    };
    let mut off: Vec<&'static str> = Vec::new();
    for rule in rules.iter().take(MAX_RULES) {
        if !holds(rule, phone) {
            continue;
        }
        let Some(parts) = rule.get("off").and_then(serde_json::Value::as_array) else {
            continue;
        };
        for part in parts
            .iter()
            .take(MAX_OFF)
            .filter_map(serde_json::Value::as_str)
        {
            if let Some(known) = PARTS.iter().find(|p| **p == part)
                && !off.contains(known)
            {
                off.push(known);
            }
        }
    }
    off.sort_by_key(|part| PARTS.iter().position(|p| p == part));
    off
}

pub(crate) fn holds(rule: &serde_json::Value, phone: Phone<'_>) -> bool {
    let list = |name: &str| -> Result<Option<Vec<&str>>, ()> {
        match rule.get(name) {
            None => Ok(None),
            Some(value) => {
                let items = value.as_array().ok_or(())?;
                if items.is_empty() || items.len() > MAX_MODELS {
                    return Err(());
                }
                items
                    .iter()
                    .map(|v| {
                        v.as_str()
                            .filter(|s| (1..=MAX_MODEL_CHARS).contains(&s.len()))
                    })
                    .collect::<Option<Vec<_>>>()
                    .map(Some)
                    .ok_or(())
            }
        }
    };
    let (Ok(models), Ok(gpus)) = (list("models"), list("gpus")) else {
        return false;
    };
    if let Some(models) = models {
        let Some(model) = phone.model else {
            return false;
        };
        if !models.iter().any(|m| m.eq_ignore_ascii_case(model.trim())) {
            return false;
        }
    }
    if let Some(gpus) = gpus
        && !gpus.contains(&phone.gpu)
    {
        return false;
    }
    match rule.get("android") {
        None => true,
        Some(range) => {
            let bounds: Option<Vec<u64>> = range
                .as_array()
                .filter(|r| r.len() == 2)
                .and_then(|r| r.iter().map(serde_json::Value::as_u64).collect());
            match bounds.as_deref() {
                Some([low, high]) if low <= high => {
                    phone.android > 0 && (*low..=*high).contains(&u64::from(phone.android))
                }
                _ => false,
            }
        }
    }
}

/// Where the game screen leaves its words.
pub const FILE: &str = "pace";
/// The anonymous counts' words (`phone_pace`): the player's choice, the highest
/// rate the game had, whether heat or the battery saver held the screen at 60 Hz, and
/// whether the phone itself kept it lower than asked.
pub const WORDS: [&str; 10] = [
    "auto", "sixty", "max", "60", "90", "120", "144", "hot", "saver", "phone",
];

/// The words of a run's `pace`: a choice, a rate, then `hot`, `saver` and `phone` if they came;
/// nothing at all when the file is missing or anything in it is not a known word in its
/// place.
pub fn words(run: &Path) -> Vec<&'static str> {
    match crate::storage::plain::read_small(run, std::path::Path::new(FILE), 64) {
        Ok(Some(text)) => words_in(&text),
        _ => Vec::new(),
    }
}

fn words_in(text: &str) -> Vec<&'static str> {
    let mut parts = text.split_ascii_whitespace();
    let known = |word: Option<&str>, among: &[&'static str]| -> Option<&'static str> {
        among.iter().copied().find(|w| Some(*w) == word)
    };
    let (Some(choice), Some(rate)) = (
        known(parts.next(), &WORDS[..3]),
        known(parts.next(), &WORDS[3..7]),
    ) else {
        return Vec::new();
    };
    let mut out = vec![choice, rate];
    for word in parts.by_ref().take(4) {
        match known(Some(word), &WORDS[7..]) {
            Some(flag) if !out.contains(&flag) => out.push(flag),
            _ => return Vec::new(),
        }
    }
    if parts.next().is_some() {
        return Vec::new();
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn only_a_phone_that_is_not_strong_lowers_a_new_worlds_spawn_chunks() {
        assert_eq!(spawn_chunks(Tier::Light), Some(0));
        assert_eq!(spawn_chunks(Tier::Middle), Some(0));
        assert_eq!(spawn_chunks(Tier::Strong), None);
        assert_eq!(catch_up(Tier::Light), Some(100));
        assert_eq!(catch_up(Tier::Strong), None);
        assert_eq!(CATCH_UP_MS.from(&json!({"phoneCatchUpMs": 0})), 0);
        assert_eq!(CATCH_UP_MS.from(&json!({"phoneCatchUpMs": 501})), 100);
        assert!(!leave_launcher(Tier::Strong));
        assert_eq!(KEEP_LAUNCHER.from(&json!({"phoneKeepLauncher": 1})), 1);
        assert_eq!(KEEP_LAUNCHER.from(&json!({"phoneKeepLauncher": 5})), 0);
        // The update server turns it off with the game's own 2; junk keeps the built-in.
        assert_eq!(SPAWN_CHUNKS.from(&json!({"phoneSpawnChunks": 2})), 2);
        assert_eq!(SPAWN_CHUNKS.from(&json!({"phoneSpawnChunks": 7})), 0);
    }

    const HONOR: Phone<'static> = Phone {
        model: Some("HONOR ELI-NX9"),
        gpu: "adreno-7xx",
        android: 35,
    };
    const MOTO: Phone<'static> = Phone {
        model: Some("motorola moto g23"),
        gpu: "mali-bifrost",
        android: 34,
    };

    const OLD_ADRENO: Phone<'static> = Phone {
        model: Some("FUJITSU F-01L"),
        gpu: "adreno-5xx",
        android: 27,
    };
    const PIXEL_11: Phone<'static> = Phone {
        model: Some("Google Pixel 11"),
        gpu: "powervr",
        android: 37,
    };

    #[test]
    fn texture_updates_go_another_way_only_on_the_phones_a_rule_names() {
        let data = json!({"rules": [
            {"gpus": ["adreno-5xx"], "off": ["animations", "uploads"]},
            {"gpus": ["powervr"], "android": [36, 99], "off": ["small_uploads"]},
        ]});
        assert_eq!(uploads_in(&data, OLD_ADRENO), Uploads::Pitch);
        assert_eq!(uploads_in(&data, PIXEL_11), Uploads::Batch);
        let old_powervr = Phone {
            android: 29,
            ..PIXEL_11
        };
        assert_eq!(uploads_in(&data, old_powervr), Uploads::Direct);
        assert_eq!(uploads_in(&data, HONOR), Uploads::Direct);
        // The game screen's parts know nothing of it.
        assert!(off_in(&data, OLD_ADRENO).is_empty());
        for junk in [
            json!({"rules": [{"off": ["animations"]}]}),
            json!({"rules": "uploads"}),
            json!({"rules": [{"off": "small_uploads"}]}),
        ] {
            assert_eq!(uploads_in(&junk, OLD_ADRENO), Uploads::Direct);
        }
    }

    #[test]
    fn the_driver_gets_a_thread_on_phones_that_are_not_strong() {
        assert!(gl_thread(Tier::Light, MOTO));
        assert!(gl_thread(Tier::Middle, MOTO));
        assert!(!gl_thread(Tier::Strong, HONOR));
        let data = json!({"rules": [{"models": ["Motorola Moto G23"], "off": ["gl_thread"]}]});
        assert!(part_off(&data, GL_THREAD, MOTO));
        assert!(!part_off(&data, GL_THREAD, HONOR));
        assert!(!part_off(
            &json!({"rules": [{"off": "gl_thread"}]}),
            GL_THREAD,
            MOTO
        ));
    }

    #[test]
    fn the_built_in_copy_names_the_chips_whose_updates_go_another_way() {
        let data: serde_json::Value = serde_json::from_str(BUILT_IN).unwrap();
        assert_eq!(uploads_in(&data, OLD_ADRENO), Uploads::Pitch);
        assert_eq!(uploads_in(&data, PIXEL_11), Uploads::Batch);
        assert_eq!(uploads_in(&data, MOTO), Uploads::Direct);
        assert_eq!(uploads_in(&data, HONOR), Uploads::Direct);
        // An Xperia 10 II's chip: measured from Android 12 on.
        let adreno_610 = |android| Phone {
            model: None,
            gpu: "adreno-6xx",
            android,
        };
        assert_eq!(uploads_in(&data, adreno_610(31)), Uploads::Batch);
        assert_eq!(uploads_in(&data, adreno_610(30)), Uploads::Direct);
        // No PowerVR phone has played with the driver's own thread yet.
        assert!(part_off(&data, GL_THREAD, PIXEL_11));
        assert!(!part_off(&data, GL_THREAD, MOTO));
        // The words GameActivity.kt and MobileGlues know.
        assert_eq!(
            json!([Uploads::Direct, Uploads::Pitch, Uploads::Batch]),
            json!(["", "pitch", "batch"])
        );
    }

    #[test]
    fn rules_turn_parts_off_only_for_the_phones_they_name() {
        let data = json!({"rules": [
            {"models": ["Motorola Moto G23"], "off": ["cores"]},
            {"gpus": ["adreno-7xx"], "android": [33, 34], "off": ["hint"]},
            {"gpus": ["mali-bifrost"], "off": ["sustained", "rate", "rate"]},
        ]});
        assert_eq!(off_in(&data, MOTO), ["rate", "sustained", "cores"]);
        // Android 15 is outside the second rule.
        assert!(off_in(&data, HONOR).is_empty());
        let older = Phone {
            android: 33,
            ..HONOR
        };
        assert_eq!(off_in(&data, older), ["hint"]);
        // A model rule never holds for a phone that did not say its model.
        let nameless = Phone {
            model: None,
            ..MOTO
        };
        assert_eq!(off_in(&data, nameless), ["rate", "sustained"]);
    }

    #[test]
    fn a_part_after_the_launchers_own_ones_still_turns_off() {
        let data = json!({"rules": [{"off": ["animations", "uploads", "small_uploads", "gl_thread", "rate", "hint", "sustained", "cores", "threads"]}]});
        assert_eq!(off_in(&data, MOTO), PARTS);
        assert_eq!(uploads_in(&data, MOTO), Uploads::Pitch);
        assert!(part_off(&data, GL_THREAD, MOTO));
    }

    #[test]
    fn a_rule_without_lists_holds_for_every_phone() {
        let data = json!({"rules": [{"off": ["cores"]}]});
        assert_eq!(off_in(&data, HONOR), ["cores"]);
        assert_eq!(off_in(&data, MOTO), ["cores"]);
    }

    #[test]
    fn junk_rules_turn_nothing_off() {
        for data in [
            json!(null),
            json!({}),
            json!({"rules": "all"}),
            json!({"rules": [{"models": [], "off": ["rate"]}]}),
            json!({"rules": [{"models": "Motorola Moto G23", "off": ["rate"]}]}),
            json!({"rules": [{"models": [7], "off": ["rate"]}]}),
            json!({"rules": [{"models": ["x".repeat(65)], "off": ["rate"]}]}),
            json!({"rules": [{"android": [35, 30], "off": ["rate"]}]}),
            json!({"rules": [{"android": [30], "off": ["rate"]}]}),
            json!({"rules": [{"android": "30-35", "off": ["rate"]}]}),
            json!({"rules": [{"off": ["everything", "rm -rf /", 1]}]}),
            json!({"rules": [{"off": "rate"}]}),
        ] {
            assert!(off_in(&data, MOTO).is_empty(), "{data}");
        }
        // An unknown Android never falls inside a range.
        let unknown = Phone { android: 0, ..MOTO };
        let data = json!({"rules": [{"android": [0, 99], "off": ["rate"]}]});
        assert!(off_in(&data, unknown).is_empty());
    }

    #[test]
    fn rules_past_the_bounds_are_not_read() {
        let mut rules = vec![json!({"gpus": ["powervr"], "off": ["rate"]}); MAX_RULES];
        rules.push(json!({"off": ["cores"]}));
        assert!(off_in(&json!({ "rules": rules }), MOTO).is_empty());
        let models: Vec<String> = (0..=MAX_MODELS).map(|n| format!("Phone {n}")).collect();
        let data = json!({"rules": [{"models": models, "off": ["rate"]}]});
        let phone = Phone {
            model: Some("Phone 0"),
            ..MOTO
        };
        assert!(off_in(&data, phone).is_empty());
    }

    #[test]
    fn a_strong_phone_s_auto_is_the_highest_rate() {
        let pace = for_launch(Tier::Strong, HONOR);
        assert!(pace.strong);
        assert_eq!(pace.max_hz, 120);
        assert_eq!((pace.hot_status, pace.cool_seconds), (2, 120));
        assert!(!for_launch(Tier::Middle, MOTO).strong);
        assert!(!for_launch(Tier::Light, MOTO).strong);
    }

    #[test]
    fn the_launch_reads_as_the_game_screen_expects() {
        let pace = PhonePace {
            off: vec!["hint"],
            ..PhonePace::default()
        };
        assert_eq!(
            serde_json::to_value(&pace).unwrap(),
            json!({"strong": false, "max_hz": 120, "hot_status": 2, "cool_seconds": 120, "off": ["hint"],
                "hint_setting": 0, "hint_choice": 0})
        );
    }

    #[test]
    fn the_hint_names_the_maker_s_own_settings() {
        // Built in, without the update server's list.
        assert_eq!(hint_in(None, Some("samsung SM-S918B")), (1, 1));
        assert_eq!(hint_in(None, HONOR.model), (0, 0));
        assert_eq!(hint_in(None, None), (0, 0));
        let data = json!({"hints": [
            {"makers": ["honor", "huawei"], "setting": "refresh_rate", "choice": "high"},
            {"makers": ["motorola"], "setting": "motion_smoothness", "choice": "adaptive"},
        ]});
        assert_eq!(hint_in(Some(&data), HONOR.model), (0, 0));
        assert_eq!(hint_in(Some(&data), MOTO.model), (1, 1));
        // The server's list replaces the built-in one.
        assert_eq!(hint_in(Some(&data), Some("samsung SM-S918B")), (0, 0));
    }

    #[test]
    fn junk_hints_are_passed_over() {
        for hint in [
            json!({"makers": [], "setting": "motion_smoothness", "choice": "adaptive"}),
            json!({"makers": "motorola", "setting": "motion_smoothness", "choice": "adaptive"}),
            json!({"makers": ["motorola"], "setting": "rm -rf /", "choice": "adaptive"}),
            json!({"makers": ["motorola"], "setting": "motion_smoothness", "choice": 1}),
            json!({"makers": ["motorola"], "setting": "motion_smoothness"}),
            json!({"makers": vec!["motorola"; MAX_MAKERS + 1], "setting": "motion_smoothness", "choice": "adaptive"}),
        ] {
            assert_eq!(
                hint_in(Some(&json!({ "hints": [hint] })), MOTO.model),
                (0, 0)
            );
        }
        let mut hints =
            vec![json!({"makers": ["x"], "setting": "refresh_rate", "choice": "high"}); MAX_HINTS];
        hints.push(
            json!({"makers": ["motorola"], "setting": "motion_smoothness", "choice": "adaptive"}),
        );
        assert_eq!(
            hint_in(Some(&json!({ "hints": hints })), MOTO.model),
            (0, 0)
        );
        let long = format!("{} X1", "a".repeat(MAX_MAKER_CHARS + 1));
        assert_eq!(hint_in(None, Some(&long)), (0, 0));
    }

    #[test]
    fn the_run_s_words_are_only_known_ones() {
        assert_eq!(words_in("auto 120\n"), ["auto", "120"]);
        assert_eq!(words_in("max 90 hot saver"), ["max", "90", "hot", "saver"]);
        assert_eq!(words_in("sixty 60 saver"), ["sixty", "60", "saver"]);
        assert_eq!(words_in("auto 60 phone"), ["auto", "60", "phone"]);
        assert_eq!(
            words_in("max 60 hot saver phone"),
            ["max", "60", "hot", "saver", "phone"]
        );
        for junk in [
            "",
            "auto",
            "120 auto",
            "auto 75",
            "auto 120 cold",
            "auto 120 hot hot",
            "auto 120 hot saver extra",
            "Auto 120",
            "auto 120 hot saver hot",
            "auto\u{0}120",
        ] {
            assert!(words_in(junk).is_empty(), "{junk:?}");
        }
        let dir = tempfile::tempdir().unwrap();
        assert!(words(dir.path()).is_empty());
        std::fs::write(dir.path().join(FILE), "max 120 hot\n").unwrap();
        assert_eq!(words(dir.path()), ["max", "120", "hot"]);
        std::fs::write(dir.path().join(FILE), "x".repeat(100)).unwrap();
        assert!(words(dir.path()).is_empty());
    }
}
