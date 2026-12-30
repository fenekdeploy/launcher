//! "Smoothest" on a phone: whether a 26.2+ game draws with the phone's own
//! Vulkan driver or with OpenGL (MobileGlues).
//!
//! The phone's driver is checked once per system build (`launch/vulkan.rs`): the
//! launcher writes "checking" before it asks, so a driver that takes the launcher down
//! with it counts as no Vulkan the next time. Vulkan is picked only when the check
//! finds all the game needs, the chip's family is one the update server lists as
//! verified (the signed kind `phone-vulkan`, with a built-in copy), no rule of
//! the update server turns it off for this phone, and Vulkan has not failed here on
//! this driver: a crash, a black screen (no frame 20 s after the game said Vulkan), the
//! game choosing OpenGL itself, or play 15 % slower than on OpenGL. After a crash or a
//! black screen the game starts once more by itself on OpenGL; a new driver gets
//! another try.
//!
//! The kept file holds the check's answer, the system build it was read on and the
//! failure: nothing leaves the phone from here.

use std::io::Read as _;
use std::path::Path;

use serde::{Deserialize, Serialize};

use crate::frames::FrameSample;
use crate::launch::vulkan::{self, Absent, Driver};

/// The longest kept file read.
const MAX_KEPT: u64 = 8 * 1024;
/// The longest system build kept.
const MAX_BUILD: usize = 200;
/// The longest answer kept, as the check bounds it.
const MAX_ANSWER: usize = 2048;

/// How Vulkan failed on this phone.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Fallback {
    /// The game crashed while drawing with Vulkan.
    Crash,
    /// No frame reached the screen 20 s after the game said Vulkan.
    Black,
    /// The game chose OpenGL itself.
    Refused,
    /// Play was 15 % or more slower than on OpenGL.
    Slower,
}

impl Fallback {
    pub fn word(self) -> &'static str {
        match self {
            Self::Crash => "crash",
            Self::Black => "black",
            Self::Refused => "refused",
            Self::Slower => "slower",
        }
    }

    /// The game starts once more by itself on OpenGL after it.
    pub fn retries(self) -> bool {
        matches!(self, Self::Crash | Self::Black)
    }
}

/// A failure on a driver version.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Failed {
    pub driver: u32,
    pub why: Fallback,
}

/// The kept file.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Kept {
    /// The system build the check was read on.
    #[serde(default)]
    pub build: String,
    /// Written before the check and cleared after it.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub probing: bool,
    /// The check took the launcher down with it.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub crashed: bool,
    /// The check's answer as it came; empty when there was none in time.
    #[serde(default)]
    pub answer: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub failed: Option<Failed>,
}

/// The kept file, or nothing known for a missing, large or damaged one.
pub fn load(path: &Path) -> Kept {
    let read = || -> Option<Kept> {
        let file = std::fs::File::open(path).ok()?;
        if !file.metadata().ok()?.is_file() {
            return None;
        }
        let mut text = String::new();
        file.take(MAX_KEPT + 1).read_to_string(&mut text).ok()?;
        if text.len() as u64 > MAX_KEPT {
            return None;
        }
        let kept: Kept = serde_json::from_str(&text).ok()?;
        (kept.build.len() <= MAX_BUILD && kept.answer.len() <= MAX_ANSWER).then_some(kept)
    };
    read().unwrap_or_default()
}

/// Writes the kept file through a temporary one, so a crash leaves the old or the new.
pub fn save(path: &Path, kept: &Kept) -> std::io::Result<()> {
    let text = serde_json::to_vec(kept).map_err(std::io::Error::other)?;
    let temporary = path.with_extension("json.tmp");
    std::fs::write(&temporary, text)?;
    std::fs::rename(&temporary, path)
}

impl Kept {
    /// The phone's driver as the check found it, or the word for why there is none.
    pub fn driver(&self) -> Result<Driver, &'static str> {
        if self.crashed {
            return Err("crashed");
        }
        vulkan::parse(&self.answer).map_err(Absent::word)
    }
}

/// Held while the kept file is read and written back: a second launch or installation
/// that comes during the check waits for its answer and never takes its mark for a crash.
static KEPT: std::sync::Mutex<()> = std::sync::Mutex::new(());

/// The kept check for this system `build`, checking the phone again (`check`, which
/// answers the check's text or `None`) only for a new build. A check that never
/// finished on this build counts as a crash of the driver.
pub fn refresh(path: &Path, build: &str, check: impl FnOnce() -> Option<String>) -> Kept {
    let _kept = KEPT
        .lock()
        .unwrap_or_else(std::sync::PoisonError::into_inner);
    let mut kept = load(path);
    if kept.build == build && build.len() <= MAX_BUILD {
        if kept.probing {
            kept.probing = false;
            kept.crashed = true;
            kept.answer.clear();
            let _ = save(path, &kept);
        }
        return kept;
    }
    let mut fresh = Kept {
        build: build.chars().take(MAX_BUILD).collect(),
        probing: true,
        ..Kept::default()
    };
    if save(path, &fresh).is_err() {
        // Without the mark a crash in the check would come back at every start.
        fresh.probing = false;
        fresh.answer.clear();
        return fresh;
    }
    let answer = check().unwrap_or_default();
    fresh.probing = false;
    fresh.answer = if answer.len() <= MAX_ANSWER {
        answer
    } else {
        String::new()
    };
    let _ = save(path, &fresh);
    fresh
}

/// Why "Smoothest" stays on OpenGL, for the console and the counts.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Refusal {
    /// No driver to speak of (`no_loader`, `crashed` …).
    Absent(&'static str),
    /// The driver lacks this for the game.
    Missing(&'static str),
    /// The chip's family is not one verified yet.
    Unverified,
    /// A rule of the update server turns it off for this phone.
    Off,
    /// Vulkan failed here on this driver.
    Failed(Fallback),
}

impl Refusal {
    /// The phone cannot draw this game with Vulkan at all, whatever is chosen.
    pub fn unfit(self) -> bool {
        matches!(self, Self::Absent(_) | Self::Missing(_))
    }

    pub fn words(self) -> String {
        match self {
            Self::Absent(word) => format!("no Vulkan driver ({word})"),
            Self::Missing(what) => format!("the driver lacks {what}"),
            Self::Unverified => "the graphics chip is not verified yet".to_owned(),
            Self::Off => "turned off for this phone".to_owned(),
            Self::Failed(why) => format!("Vulkan failed here before ({})", why.word()),
        }
    }
}

/// The chip families verified with Vulkan in the phone lab, when the update server's
/// list is missing.
pub const BUILT_IN_FAMILIES: [&str; 2] = ["adreno-7xx", "mali-5th"];

/// The update server's word on Vulkan (`shared/phone-vulkan.json`): `{"families": [...],
/// "off": [rules as phone-pace has them]}`. Unknown families and junk are left out; a
/// list that is not right is the built-in one.
pub fn verified_in(data: Option<&serde_json::Value>) -> Vec<&'static str> {
    let listed = data
        .and_then(|d| d.get("families"))
        .and_then(serde_json::Value::as_array)
        .filter(|items| items.len() <= crate::launch::phone::GPU_FAMILIES.len());
    match listed {
        Some(items) => items
            .iter()
            .filter_map(serde_json::Value::as_str)
            .filter_map(|name| {
                crate::launch::phone::GPU_FAMILIES
                    .iter()
                    .find(|family| **family == name && !matches!(name, "other" | "unknown"))
                    .copied()
            })
            .collect(),
        None => BUILT_IN_FAMILIES.to_vec(),
    }
}

/// Whether a rule of the update server turns Vulkan off for `phone`.
pub fn off_in(data: Option<&serde_json::Value>, phone: crate::phone_pace::Phone<'_>) -> bool {
    data.and_then(|d| d.get("off"))
        .and_then(serde_json::Value::as_array)
        .is_some_and(|rules| {
            rules
                .iter()
                .take(crate::phone_pace::MAX_RULES)
                .any(|rule| crate::phone_pace::holds(rule, phone))
        })
}

/// What "Smoothest" needs to know of the phone.
pub struct Phone<'a> {
    pub kept: &'a Kept,
    pub model: Option<&'a str>,
    pub android: u32,
}

/// The driver when "Smoothest" may draw `version_id` with Vulkan on this phone.
pub fn allowed(
    phone: &Phone<'_>,
    version_id: &str,
    data: Option<&serde_json::Value>,
) -> Result<Driver, Refusal> {
    let driver = phone.kept.driver().map_err(Refusal::Absent)?;
    if let Some(what) = vulkan::missing(&driver, version_id) {
        return Err(Refusal::Missing(what));
    }
    if let Some(failed) = phone.kept.failed
        && failed.driver == driver.version
    {
        return Err(Refusal::Failed(failed.why));
    }
    let family = crate::launch::phone::gpu_family(&driver.name);
    if !verified_in(data).contains(&family) {
        return Err(Refusal::Unverified);
    }
    let rules_phone = crate::phone_pace::Phone {
        model: phone.model,
        gpu: family,
        android: phone.android,
    };
    if off_in(data, rules_phone) {
        return Err(Refusal::Off);
    }
    Ok(driver)
}

/// Keeps a failure on the driver the check found.
pub fn failed(path: &Path, why: Fallback) {
    let _kept = KEPT
        .lock()
        .unwrap_or_else(std::sync::PoisonError::into_inner);
    let mut kept = load(path);
    if let Ok(driver) = kept.driver() {
        kept.failed = Some(Failed {
            driver: driver.version,
            why,
        });
        let _ = save(path, &kept);
    }
}

/// Whether a counted game on Vulkan was 15 % or more slower than the installation's
/// last counted one on OpenGL; both need a minute of counted play.
pub fn slower(vulkan: &FrameSample, opengl: &FrameSample) -> bool {
    vulkan.seconds >= 60
        && opengl.seconds >= 60
        && u64::from(vulkan.fps) * 100 < u64::from(opengl.fps) * 85
}

/// A crash on Vulkan this soon after the start counts as Vulkan's; a later one is left
/// to the crash's own help.
pub const EARLY: std::time::Duration = std::time::Duration::from_secs(180);

/// How long the game has to show a frame after it said Vulkan.
pub const BLACK_SECONDS: u64 = 20;
/// The SDL3 stand-in's line at its first frame on Vulkan (`android/game/vulkan/gamevulkan.c`).
pub const FIRST_FRAME: &str = "gamehost: first frame on vulkan";

/// Whether `line` is the stand-in's first-frame line, alone on its line.
pub fn first_frame(line: &str) -> bool {
    line.trim() == FIRST_FRAME
}

/// What the phone's check says for a game, with what the counts need of the phone.
#[derive(Debug, Clone)]
pub struct PhoneCheck {
    /// The driver when "Smoothest" may draw the game with Vulkan.
    pub verdict: Result<Driver, Refusal>,
    /// The driver the check found, whatever the verdict.
    pub driver: Option<Driver>,
    /// "Xiaomi 23090RA98G", as the phone names itself.
    pub model: Option<String>,
    pub android: u32,
}

/// "Smoothest" for `version_id` on this phone: the kept check (checked again for a new
/// system build), the update server's word and this phone's failures. Blocks up to the
/// check's own time limit the first time on a build. Never Vulkan on a computer.
pub fn for_phone(root: &crate::storage::paths::DataRoot, version_id: &str) -> PhoneCheck {
    #[cfg(target_os = "android")]
    {
        let device = crate::launch::phone::device();
        let model = crate::launch::android::phone_model();
        let android = device.map_or(0, |d| d.android);
        let Some(build) = crate::launch::android::system_build() else {
            return PhoneCheck {
                verdict: Err(Refusal::Absent("unread")),
                driver: None,
                model,
                android,
            };
        };
        let kept = refresh(
            &root.phone_vulkan(),
            &build,
            crate::launch::android::vulkan_answer,
        );
        let data = crate::signed_data::current(crate::signed_data::PHONE_VULKAN);
        let verdict = allowed(
            &Phone {
                kept: &kept,
                model: model.as_deref(),
                android,
            },
            version_id,
            data.as_deref(),
        );
        PhoneCheck {
            verdict,
            driver: kept.driver().ok(),
            model,
            android,
        }
    }
    #[cfg(not(target_os = "android"))]
    {
        let _ = (root, version_id);
        PhoneCheck {
            verdict: Err(Refusal::Absent("no_loader")),
            driver: None,
            model: None,
            android: 0,
        }
    }
}

/// The anonymous count of a phone's 26.2+ game (`phone_vulkan`, under the privacy
/// notice's part "Graphics on a phone"): `<chip>/<driver>/<maker>/<model>/<android>/
/// <check>/<backend>/<outcome>`. The chip and the phone as plain lowercase words, which
/// the service keeps only when its own lists of common models have them; no build, no
/// driver text, no identifier.
pub mod count {
    use super::{Driver, Fallback, PhoneCheck, Refusal};
    use crate::graphics::Backend;

    /// What the check said, as the counts know it.
    pub const CHECKS: [&str; 24] = [
        "ok",
        "no_loader",
        "no_instance",
        "no_device",
        "too_long",
        "unread",
        "crashed",
        "vulkan_1_2",
        "vk_khr_swapchain",
        "vk_khr_synchronization2",
        "vk_ext_vertex_attribute_divisor",
        "vk_khr_dynamic_rendering",
        "vk_khr_push_descriptor",
        "multidrawindirect",
        "drawindirectfirstinstance",
        "sampleranisotropy",
        "shaderdrawparameters",
        "timelinesemaphore",
        "hostqueryreset",
        "synchronization2",
        "dynamicrendering",
        "vertexattributeinstanceratedivisor",
        "unverified",
        "off",
    ];
    /// A check that failed here before is `failed`.
    pub const FAILED: &str = "failed";
    pub const BACKENDS: [&str; 2] = ["opengl", "vulkan"];
    pub const OUTCOMES: [&str; 5] = ["ok", "crash", "black", "refused", "slower"];
    /// The longest word of a chip, a maker or a model.
    pub const MAX_PART: usize = 32;

    /// The check's word.
    pub fn check_word(verdict: &Result<Driver, Refusal>) -> String {
        match verdict {
            Ok(_) => "ok".to_owned(),
            Err(Refusal::Absent(word)) => (*word).to_owned(),
            Err(Refusal::Missing(what)) => what.to_ascii_lowercase(),
            Err(Refusal::Unverified) => "unverified".to_owned(),
            Err(Refusal::Off) => "off".to_owned(),
            Err(Refusal::Failed(_)) => FAILED.to_owned(),
        }
    }

    /// Lowercase letters, digits and single hyphens, at most [`MAX_PART`]; `other` when
    /// nothing is left.
    pub fn plain(text: &str) -> String {
        let mut out = String::new();
        for c in text.chars() {
            if out.len() >= MAX_PART {
                break;
            }
            if c.is_ascii_alphanumeric() {
                out.push(c.to_ascii_lowercase());
            } else if !out.is_empty() && !out.ends_with('-') {
                out.push('-');
            }
        }
        let out = out.trim_end_matches('-').to_owned();
        if out.is_empty() {
            "other".to_owned()
        } else {
            out
        }
    }

    /// The chip's model: "Adreno (TM) 642L" is `adreno-642l`, "Mali-G52 MC2" `mali-g52`,
    /// "Mali-G720-Immortalis MC12" and "Immortalis-G715 MC11" `mali-g720` and `mali-g715`;
    /// anything else as a plain word.
    pub fn chip(name: &str) -> String {
        let lower = name.to_ascii_lowercase();
        let word_after = |key: &str| -> Option<String> {
            let rest = &lower[lower.find(key)? + key.len()..];
            let word: String = rest
                .trim_start_matches(|c: char| !c.is_ascii_alphanumeric())
                .chars()
                .take_while(char::is_ascii_alphanumeric)
                .take(8)
                .collect();
            (!word.is_empty()).then_some(word)
        };
        if lower.contains("adreno") {
            let rest = lower.replace("(tm)", "").replace("(r)", "");
            let digits = rest
                .split_once("adreno")
                .map(|(_, r)| r.split_whitespace().next().unwrap_or("").to_owned())
                .unwrap_or_default();
            return plain(&format!("adreno-{digits}"));
        }
        if let Some(word) = word_after("mali").or_else(|| word_after("immortalis")) {
            return plain(&format!("mali-{word}"));
        }
        plain(name.split(" MC").next().unwrap_or(name))
    }

    /// The driver's version as `<major>.<minor>`, its branch.
    pub fn driver(version: u32) -> String {
        format!("{}.{}", version >> 22, (version >> 12) & 0x3ff)
    }

    /// The phone's maker and model words from "Maker Model".
    pub fn phone(model: Option<&str>) -> (String, String) {
        match model.map(str::trim).and_then(|m| m.split_once(' ')) {
            Some((maker, model)) => (plain(maker), plain(model)),
            None => ("other".to_owned(), model.map_or("other".to_owned(), plain)),
        }
    }

    /// The count's word for a game that drew with `backend` and ended so.
    pub fn key(
        check: &PhoneCheck,
        backend: Backend,
        outcome: Option<Fallback>,
        crashed: bool,
    ) -> Option<String> {
        let (chip, driver) = check.driver.as_ref().map_or_else(
            || ("other".to_owned(), "other".to_owned()),
            |d| (self::chip(&d.name), self::driver(d.version)),
        );
        let (maker, model) = phone(check.model.as_deref());
        let android = if (21..=99).contains(&check.android) {
            check.android.to_string()
        } else {
            "other".to_owned()
        };
        let outcome = match outcome {
            Some(why) => why.word(),
            None if crashed => "crash",
            None => "ok",
        };
        let word = [
            chip,
            driver,
            maker,
            model,
            android,
            check_word(&check.verdict),
            backend.word().to_owned(),
            outcome.to_owned(),
        ]
        .join("/");
        fine(&word).then_some(word)
    }

    /// Whether `word` is one [`key`] makes.
    pub fn fine(word: &str) -> bool {
        let parts: Vec<&str> = word.split('/').collect();
        let plain_ok = |p: &str| {
            (1..=MAX_PART).contains(&p.len())
                && p.bytes()
                    .all(|b| b.is_ascii_lowercase() || b.is_ascii_digit() || b == b'-')
                && !p.starts_with('-')
                && !p.ends_with('-')
        };
        let number_ok =
            |p: &str| (1..=4).contains(&p.len()) && p.bytes().all(|b| b.is_ascii_digit());
        let driver_ok = |p: &str| {
            p == "other"
                || p.split_once('.')
                    .is_some_and(|(a, b)| number_ok(a) && number_ok(b))
        };
        let android_ok = |p: &str| p == "other" || (p.len() == 2 && number_ok(p));
        word.len() <= 200
            && parts.len() == 8
            && plain_ok(parts[0])
            && driver_ok(parts[1])
            && plain_ok(parts[2])
            && plain_ok(parts[3])
            && android_ok(parts[4])
            && (CHECKS.contains(&parts[5]) || parts[5] == FAILED)
            && BACKENDS.contains(&parts[6])
            && OUTCOMES.contains(&parts[7])
    }
}

/// A phone's 26.2+ game while it runs, one at a time: what the check said and, for
/// "Smoothest" on Vulkan (`auto`), the game's words and frames.
#[derive(Debug, Default)]
pub struct Watch {
    /// "Smoothest" picked Vulkan: its fallbacks apply.
    pub auto: bool,
    /// The backend passed to the game.
    pub backend: Option<crate::graphics::Backend>,
    /// The check, for the count.
    pub check: Option<PhoneCheck>,
    /// The game said what it draws with.
    pub said: std::sync::atomic::AtomicBool,
    /// The stand-in showed its first frame on Vulkan.
    pub shown: std::sync::atomic::AtomicBool,
    /// No frame came in time and the launcher stopped the game.
    pub black: std::sync::atomic::AtomicBool,
    /// The game chose OpenGL itself.
    pub refused: std::sync::atomic::AtomicBool,
}

impl Watch {
    /// What a line of the game's output says; `true` when it is the game's word that
    /// it draws with Vulkan, so the caller starts the black-screen clock.
    pub fn line(&self, text: &str, backend: Option<crate::graphics::Backend>) -> bool {
        use std::sync::atomic::Ordering::Relaxed;
        if first_frame(text) {
            self.shown.store(true, Relaxed);
        }
        // The game says it once, as it starts; a later line that says so is no word of it.
        let Some(backend) = backend else {
            return false;
        };
        if self.said.swap(true, Relaxed) {
            return false;
        }
        let vulkan = backend == crate::graphics::Backend::Vulkan;
        self.refused.store(!vulkan, Relaxed);
        vulkan
    }

    /// After the clock: whether the screen stayed black, marked so.
    pub fn stayed_black(&self) -> bool {
        use std::sync::atomic::Ordering::Relaxed;
        let black = !self.shown.load(Relaxed);
        if black {
            self.black.store(true, Relaxed);
        }
        black
    }

    /// How the game went, as the run ended: `crashed` when it ended with an error whose
    /// cause may be the graphics.
    pub fn outcome(&self, crashed: bool) -> Option<Fallback> {
        use std::sync::atomic::Ordering::Relaxed;
        if self.black.load(Relaxed) {
            Some(Fallback::Black)
        } else if self.refused.load(Relaxed) {
            Some(Fallback::Refused)
        } else if crashed {
            Some(Fallback::Crash)
        } else {
            None
        }
    }
}

/// Whether a crash on Vulkan may be the graphics': no known cause, or a cause of the
/// graphics or native code. A mod's error is not Vulkan's.
pub fn graphics_crash(kind: Option<crate::launch::crash::CrashKind>) -> bool {
    use crate::launch::crash::CrashKind;
    match kind {
        None => true,
        Some(kind) => matches!(
            kind,
            CrashKind::OpenglUnsupported
                | CrashKind::GraphicsDriver
                | CrashKind::NativeCrash
                | CrashKind::PhoneGraphics
                | CrashKind::PhoneCrash
        ),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const FITS: &str = r#"{"result":"ok","loader":4206592,"api":4206847,"vendor":20803,"device":1,"driver":2149580800,"name":"Adreno (TM) 720","driverId":8,"driverName":"Qualcomm Technologies Inc. Adreno Vulkan Driver","driverInfo":"Driver Build: 0762","extensions":["VK_KHR_swapchain","VK_KHR_synchronization2","VK_EXT_vertex_attribute_divisor","VK_KHR_dynamic_rendering","VK_KHR_push_descriptor"],"features":{"multiDrawIndirect":true,"drawIndirectFirstInstance":true,"samplerAnisotropy":true,"shaderDrawParameters":true,"timelineSemaphore":true,"hostQueryReset":true,"synchronization2":true,"dynamicRendering":true,"vertexAttributeInstanceRateDivisor":true}}"#;

    fn sample(fps: u32, seconds: u32) -> FrameSample {
        FrameSample {
            at: chrono::Utc::now(),
            seconds,
            fps,
            low: fps,
            stutters: 0,
            smooth: false,
            behind: 0,
        }
    }

    #[test]
    fn the_phone_is_checked_once_a_build_and_a_crash_in_the_check_counts() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("phone-vulkan.json");
        let mut asked = 0;
        let kept = refresh(&path, "build/1", || {
            asked += 1;
            Some(FITS.to_owned())
        });
        assert!(kept.driver().is_ok());
        let again = refresh(&path, "build/1", || panic!("checked twice"));
        assert_eq!(again, kept);
        assert_eq!(asked, 1);
        // The launcher went down during the check: the mark stays on disk.
        let mut probing = kept.clone();
        probing.probing = true;
        probing.answer.clear();
        save(&path, &probing).unwrap();
        let crashed = refresh(&path, "build/1", || panic!("checked after a crash"));
        assert_eq!(crashed.driver().unwrap_err(), "crashed");
        // A system update checks again.
        let updated = refresh(&path, "build/2", || Some(FITS.to_owned()));
        assert!(updated.driver().is_ok() && !updated.crashed);
        // No answer in time.
        let none = refresh(&path, "build/3", || None);
        assert_eq!(none.driver().unwrap_err(), "unread");
    }

    #[test]
    fn a_second_caller_during_the_check_waits_for_its_answer() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("phone-vulkan.json");
        let (checking, go) = (std::sync::mpsc::channel(), std::sync::mpsc::channel::<()>());
        let first = {
            let (path, checking) = (path.clone(), checking.0);
            std::thread::spawn(move || {
                refresh(&path, "build/1", || {
                    checking.send(()).unwrap();
                    go.1.recv().unwrap();
                    Some(FITS.to_owned())
                })
            })
        };
        checking.1.recv().unwrap();
        let second = {
            let path = path.clone();
            std::thread::spawn(move || refresh(&path, "build/1", || panic!("checked twice")))
        };
        std::thread::sleep(std::time::Duration::from_millis(100));
        go.0.send(()).unwrap();
        assert!(first.join().unwrap().driver().is_ok());
        assert!(second.join().unwrap().driver().is_ok());
        assert!(load(&path).driver().is_ok());
    }

    #[test]
    fn junk_on_disk_is_nothing_known() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("phone-vulkan.json");
        for junk in [
            "".to_owned(),
            "{".to_owned(),
            "[]".to_owned(),
            format!(r#"{{"build":"{}","answer":""}}"#, "b".repeat(300)),
            format!(r#"{{"build":"x","answer":"{}"}}"#, "a".repeat(3000)),
            " ".repeat(10_000),
            r#"{"build":"x","failed":{"driver":1,"why":"melted"}}"#.to_owned(),
        ] {
            std::fs::write(&path, &junk).unwrap();
            assert_eq!(load(&path), Kept::default(), "{junk:.40}");
        }
    }

    fn phone(kept: &Kept) -> Phone<'_> {
        Phone {
            kept,
            model: Some("HONOR ALI-NX1"),
            android: 34,
        }
    }

    #[test]
    fn vulkan_goes_only_where_all_holds() {
        let kept = Kept {
            build: "b".to_owned(),
            answer: FITS.to_owned(),
            ..Kept::default()
        };
        let driver = allowed(&phone(&kept), "26.3", None).unwrap();
        assert_eq!(driver.name, "Adreno (TM) 720");
        // A failure on this driver, and none on another one.
        let mut failed = kept.clone();
        failed.failed = Some(Failed {
            driver: driver.version,
            why: Fallback::Black,
        });
        assert_eq!(
            allowed(&phone(&failed), "26.3", None).unwrap_err(),
            Refusal::Failed(Fallback::Black)
        );
        failed.failed = Some(Failed {
            driver: driver.version + 1,
            why: Fallback::Black,
        });
        assert!(allowed(&phone(&failed), "26.3", None).is_ok());
        // The update server's families replace the built-in ones.
        let mali_only = serde_json::json!({ "families": ["mali-5th"] });
        assert_eq!(
            allowed(&phone(&kept), "26.3", Some(&mali_only)).unwrap_err(),
            Refusal::Unverified
        );
        // And its rules turn a phone off.
        let off = serde_json::json!({
            "families": ["adreno-7xx"],
            "off": [{ "models": ["honor ali-nx1"] }],
        });
        assert_eq!(
            allowed(&phone(&kept), "26.3", Some(&off)).unwrap_err(),
            Refusal::Off
        );
        let other_phone = serde_json::json!({
            "families": ["adreno-7xx"],
            "off": [{ "models": ["Pixel 9"] }],
        });
        assert!(allowed(&phone(&kept), "26.3", Some(&other_phone)).is_ok());
        // No driver.
        let crashed = Kept {
            crashed: true,
            ..kept.clone()
        };
        assert_eq!(
            allowed(&phone(&crashed), "26.3", None).unwrap_err(),
            Refusal::Absent("crashed")
        );
    }

    #[test]
    fn the_servers_families_are_only_known_ones() {
        assert_eq!(verified_in(None), BUILT_IN_FAMILIES.to_vec());
        let data = serde_json::json!({
            "families": ["adreno-6xx", "Adreno-7xx", "other", "unknown", "x".repeat(100), 7, null]
        });
        assert_eq!(verified_in(Some(&data)), vec!["adreno-6xx"]);
        let too_many = serde_json::json!({ "families": vec!["adreno-6xx"; 100] });
        assert_eq!(verified_in(Some(&too_many)), BUILT_IN_FAMILIES.to_vec());
        let not_a_list = serde_json::json!({ "families": "adreno-6xx" });
        assert_eq!(verified_in(Some(&not_a_list)), BUILT_IN_FAMILIES.to_vec());
        // An empty list turns Vulkan off everywhere.
        let empty = serde_json::json!({ "families": [] });
        assert!(verified_in(Some(&empty)).is_empty());
    }

    #[cfg(dev_tree)] // its shared/ file stays in the development repository
    #[test]
    fn the_repositorys_list_is_the_built_in_one() {
        let data: serde_json::Value =
            serde_json::from_str(include_str!("../../shared/phone-vulkan.json")).unwrap();
        assert_eq!(verified_in(Some(&data)), BUILT_IN_FAMILIES.to_vec());
        assert!(data["off"].as_array().is_some());
    }

    #[test]
    fn slower_needs_a_minute_of_each_and_fifteen_percent() {
        assert!(slower(&sample(50, 120), &sample(60, 120)));
        assert!(!slower(&sample(52, 120), &sample(60, 120)));
        assert!(!slower(&sample(10, 30), &sample(60, 120)));
        assert!(!slower(&sample(10, 120), &sample(60, 30)));
    }

    #[test]
    fn a_failure_is_kept_on_the_checked_driver_only() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("phone-vulkan.json");
        failed(&path, Fallback::Crash);
        assert_eq!(load(&path), Kept::default());
        refresh(&path, "b", || Some(FITS.to_owned()));
        failed(&path, Fallback::Crash);
        assert_eq!(load(&path).failed.map(|f| f.why), Some(Fallback::Crash));
    }

    #[test]
    fn a_watch_tells_black_refused_and_crash() {
        use crate::graphics::Backend;
        let watch = Watch::default();
        assert!(!watch.line("[Render thread/INFO]: hello", None));
        assert!(watch.line("x", Some(Backend::Vulkan)));
        assert!(
            !watch.line("x", Some(Backend::Vulkan)),
            "the clock starts once"
        );
        assert!(!watch.line("x", Some(Backend::Opengl)));
        assert_eq!(watch.outcome(false), None, "only the first word counts");
        assert!(watch.stayed_black());
        assert_eq!(watch.outcome(true), Some(Fallback::Black));
        let shown = Watch::default();
        shown.line("x", Some(Backend::Vulkan));
        shown.line(FIRST_FRAME, None);
        assert!(!shown.stayed_black());
        assert_eq!(shown.outcome(false), None);
        assert_eq!(shown.outcome(true), Some(Fallback::Crash));
        let refused = Watch::default();
        refused.line("x", Some(Backend::Opengl));
        assert_eq!(refused.outcome(false), Some(Fallback::Refused));
        assert!(Fallback::Crash.retries() && Fallback::Black.retries());
        assert!(!Fallback::Refused.retries() && !Fallback::Slower.retries());
    }

    #[test]
    fn only_a_graphics_or_unknown_crash_is_vulkans() {
        use crate::launch::crash::CrashKind;
        assert!(graphics_crash(None));
        assert!(graphics_crash(Some(CrashKind::NativeCrash)));
        assert!(graphics_crash(Some(CrashKind::GraphicsDriver)));
        // The phone's names for them (crash::on_phone), which a phone's run is given.
        assert!(graphics_crash(Some(CrashKind::PhoneGraphics)));
        assert!(graphics_crash(Some(CrashKind::PhoneCrash)));
        assert!(!graphics_crash(Some(CrashKind::PhoneMemory)));
        assert!(!graphics_crash(Some(CrashKind::MixinFailed)));
        assert!(!graphics_crash(Some(CrashKind::OutOfMemory)));
    }

    #[test]
    fn a_count_is_plain_words_only() {
        use crate::graphics::Backend;
        let driver = vulkan::parse(FITS).unwrap();
        let check = PhoneCheck {
            verdict: Ok(driver.clone()),
            driver: Some(driver),
            model: Some("HONOR ALI-NX1".to_owned()),
            android: 34,
        };
        assert_eq!(
            count::key(&check, Backend::Vulkan, None, false).as_deref(),
            Some("adreno-720/512.512/honor/ali-nx1/34/ok/vulkan/ok")
        );
        assert_eq!(
            count::key(&check, Backend::Vulkan, Some(Fallback::Black), false).as_deref(),
            Some("adreno-720/512.512/honor/ali-nx1/34/ok/vulkan/black")
        );
        let missing = PhoneCheck {
            verdict: Err(Refusal::Missing("VK_EXT_vertex_attribute_divisor")),
            model: Some("motorola moto g23".to_owned()),
            ..check.clone()
        };
        assert_eq!(
            count::key(&missing, Backend::Opengl, None, true).as_deref(),
            Some(
                "adreno-720/512.512/motorola/moto-g23/34/vk_ext_vertex_attribute_divisor/opengl/crash"
            )
        );
        let nothing = PhoneCheck {
            verdict: Err(Refusal::Absent("no_loader")),
            driver: None,
            model: None,
            android: 0,
        };
        assert_eq!(
            count::key(&nothing, Backend::Opengl, None, false).as_deref(),
            Some("other/other/other/other/other/no_loader/opengl/ok")
        );
        // Every check word `vulkan::missing` names is one the count knows.
        for name in [
            "vulkan_1_2",
            "VK_KHR_swapchain",
            "multiDrawIndirect",
            "dynamicRendering",
        ] {
            let w = count::check_word(&Err(Refusal::Missing(name)));
            assert!(count::CHECKS.contains(&w.as_str()), "{w}");
        }
        assert_eq!(count::chip("Mali-G52 MC2"), "mali-g52");
        assert_eq!(count::chip("Mali-G720-Immortalis MC12"), "mali-g720");
        assert_eq!(count::chip("Adreno (TM) 642L"), "adreno-642l");
        assert_eq!(count::chip("Adreno (R) 750"), "adreno-750");
        assert_eq!(count::chip("Immortalis-G715 MC11"), "mali-g715");
        assert_eq!(count::chip("Immortalis-G925 MC12"), "mali-g925");
        assert_eq!(count::chip("PowerVR Rogue GE8320"), "powervr-rogue-ge8320");
        assert_eq!(count::chip("../../etc/passwd"), "etc-passwd");
        assert_eq!(count::chip(""), "other");
        assert_eq!(count::phone(Some("x/y z")).0, "x-y");
        for junk in [
            "",
            "a/b/c",
            "adreno-720/512.512/honor/ali-nx1/34/ok/vulkan/ok/x",
            "Adreno-720/512.762/honor/ali-nx1/34/ok/vulkan/ok",
            "adreno-720/512/honor/ali-nx1/34/ok/vulkan/ok",
            "adreno-720/512.512/honor/ali nx1/34/ok/vulkan/ok",
            "adreno-720/512.512/honor/ali-nx1/340/ok/vulkan/ok",
            "adreno-720/512.512/honor/ali-nx1/34/maybe/vulkan/ok",
            "adreno-720/512.512/honor/ali-nx1/34/ok/metal/ok",
            "adreno-720/512.512/honor/ali-nx1/34/ok/vulkan/melted",
            "adreno-720/512.512/-honor/ali-nx1/34/ok/vulkan/ok",
        ] {
            assert!(!count::fine(junk), "{junk}");
        }
    }

    #[cfg(dev_tree)]
    #[test]
    fn the_counts_words_are_the_services() {
        let service = include_str!("../../services/stats/src/phone_vulkan.rs");
        let list = |name: &str| -> Vec<String> {
            let start = service
                .find(&format!("pub const {name}: &[&str] = &["))
                .unwrap_or_else(|| panic!("{name}"));
            let rest = &service[start..];
            let body = &rest[rest.find("= &[").unwrap() + 4..rest.find("];").unwrap()];
            body.split(',')
                .map(|w| w.trim().trim_matches('"').to_owned())
                .filter(|w| !w.is_empty())
                .collect()
        };
        let mut checks: Vec<String> = count::CHECKS.iter().map(|w| (*w).to_owned()).collect();
        checks.push(count::FAILED.to_owned());
        assert_eq!(list("CHECKS"), checks);
        assert_eq!(list("BACKENDS"), count::BACKENDS);
        assert_eq!(list("OUTCOMES"), count::OUTCOMES);
        // The lab's phones' chips are among the service's common ones.
        for chip in ["adreno-720", "mali-g720", "mali-g52"] {
            assert!(list("CHIPS").iter().any(|c| c == chip), "{chip}");
        }
    }

    #[test]
    fn the_first_frame_line_is_the_stand_ins_own() {
        assert!(first_frame("gamehost: first frame on vulkan"));
        assert!(first_frame("gamehost: first frame on vulkan\r"));
        assert!(!first_frame(
            "[Render thread/INFO]: gamehost: first frame on vulkan"
        ));
        assert!(!first_frame("chat: gamehost: first frame on vulkan please"));
    }
}
