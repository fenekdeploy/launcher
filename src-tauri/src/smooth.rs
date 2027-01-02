//! "Smooth play": one switch per installation that makes the game run
//! smoother on this computer, and takes back exactly what it changed.
//!
//! - It first finds what slows this computer down the most ([`Bottleneck`]): no
//!   graphics driver, a weak processor (few threads, or a world that fell behind in the
//!   last game), little memory, else drawing the picture.
//! - The plan for that bottleneck (`smooth_plan`, signed by our server) puts parts in
//!   by steps: speed mods from our catalog only, through the content installer (its
//!   hashes, quarantine and lock), the garbage collector options, the video settings for
//!   how strong the computer is, and lines of `options.txt` held at most at a value.
//!   A mod the folder has already (by its jar's mod ID) is not brought again.
//! - After each step the player plays: once the check's minutes are counted, a step
//!   that made the game slower goes out again ([`Removed`]), and the next step goes in.
//! - Garbage collector options for short pauses (G1) are put before the player's own
//!   JVM options at launch, and left out when those choose a collector.
//! - `options.txt` is only ever lowered; the value before is kept. Keys the file does
//!   not have are left alone, except in a file the game has not written yet.
//! - Turning it off removes only the files it added and puts each setting back, in the
//!   reverse order, unless the player changed it since.

use std::path::Path;

use chrono::{DateTime, Utc};
use serde::{Deserialize, Serialize};

use crate::frames::FrameSample;
use crate::mods::content::LocalJar;
use crate::signed_data::tuning::Knob;
use crate::smooth_plan::Bottleneck;

/// Files one turn-on adds at most, with what they need.
pub const MAX_ADDED: usize = 32;
const OPTIONS: &str = "options.txt";

/// How strong this computer is, for the video settings.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Tier {
    /// A weak computer: the settings go down the most.
    Light,
    Middle,
    /// The settings stay as they are; the mods do the work.
    Strong,
}

/// The thresholds of [`tier`] and [`phone_tier`]; the update server may tune each within
/// its bounds (`shared/tuning.json`).
pub const PC_LIGHT_BELOW_MIB: Knob = Knob {
    name: "pcLightBelowMib",
    // 8 GiB machines report a little less than 8192.
    built_in: 9 * 1024,
    min: 4 * 1024,
    max: 16 * 1024,
};
pub const PC_LIGHT_MAX_THREADS: Knob = Knob {
    name: "pcLightMaxThreads",
    built_in: 4,
    min: 2,
    max: 8,
};
pub const PC_STRONG_FROM_MIB: Knob = Knob {
    name: "pcStrongFromMib",
    built_in: 15 * 1024,
    min: 8 * 1024,
    max: 64 * 1024,
};
pub const PC_STRONG_FROM_THREADS: Knob = Knob {
    name: "pcStrongFromThreads",
    built_in: 8,
    min: 4,
    max: 32,
};
pub const PHONE_LIGHT_BELOW_MIB: Knob = Knob {
    name: "phoneLightBelowMib",
    built_in: 7 * 1024,
    min: 3 * 1024,
    max: 12 * 1024,
};
/// Below this a phone is small for the catalog's modpacks (`mods::phone_word`): a 4 GB one
/// reports about 3.6 GiB, a 6 GB one about 5.5.
pub const PHONE_SMALL_BELOW_MIB: Knob = Knob {
    name: "phoneSmallBelowMib",
    built_in: 5 * 1024,
    min: 2 * 1024,
    max: 7 * 1024,
};
pub const PHONE_LIGHT_BELOW: Knob = Knob {
    name: "phoneLightBelowKhz",
    built_in: PHONE_LIGHT_BELOW_KHZ,
    min: 1_500_000,
    max: 3_500_000,
};
pub const PHONE_STRONG_FROM_MIB: Knob = Knob {
    name: "phoneStrongFromMib",
    built_in: 11 * 1024,
    min: 6 * 1024,
    max: 24 * 1024,
};

/// Memory (MiB) and processor threads to a tier.
pub fn tier(physical_mib: Option<u64>, threads: usize) -> Tier {
    let mib = physical_mib.unwrap_or(0);
    let threads = threads as u64;
    if mib < PC_LIGHT_BELOW_MIB.get() || threads <= PC_LIGHT_MAX_THREADS.get() {
        Tier::Light
    } else if mib >= PC_STRONG_FROM_MIB.get() && threads >= PC_STRONG_FROM_THREADS.get() {
        Tier::Strong
    } else {
        Tier::Middle
    }
}

/// The launcher runs on a phone (stage 11): phones get tiers and settings of
/// their own, and only the speed mods the phone lab checked.
pub const PHONE: bool = cfg!(target_os = "android");

/// A phone whose fastest core tops out below this (kHz) is light whatever its memory: the
/// lab's moto g23 (Helio G85, 2.0 GHz, 8 GB) drew 3 to 5 frames a second in a new world at
/// middle settings (host measurement, 2026-11-11),
/// while 2.6 GHz and faster phones drew 58.
pub const PHONE_LIGHT_BELOW_KHZ: u64 = 2_400_000;

/// Memory (MiB) and the fastest core's top speed (kHz) to a phone's tier. Phones have
/// eight cores whatever their speed, so memory tells most apart: a 6 GB phone reports
/// about 5.5 GiB and a 12 GB one about 11.2; a slow processor makes any phone light (the
/// lab's moto g23 is light, Poco X8 Pro middle, Honor 200 strong). An unknown speed leaves
/// memory alone to decide.
pub fn phone_tier(physical_mib: Option<u64>, top_khz: Option<u64>) -> Tier {
    let mib = physical_mib.unwrap_or(0);
    let light_khz = PHONE_LIGHT_BELOW.get();
    if mib < PHONE_LIGHT_BELOW_MIB.get() || top_khz.is_some_and(|khz| khz < light_khz) {
        Tier::Light
    } else if mib >= PHONE_STRONG_FROM_MIB.get() {
        Tier::Strong
    } else {
        Tier::Middle
    }
}

/// The fastest core's top speed in kHz, from the kernel's cpufreq files
/// (`/sys/devices/system/cpu/cpu<n>/cpufreq/cpuinfo_max_freq`), or None.
pub fn top_cpu_khz() -> Option<u64> {
    top_cpu_khz_in(std::path::Path::new("/sys/devices/system/cpu"))
}

/// [`top_cpu_khz`] under `root`: at most 64 cores, each file read to 32 bytes, and only
/// speeds from 100 MHz to 10 GHz counted.
pub fn top_cpu_khz_in(root: &std::path::Path) -> Option<u64> {
    use std::io::Read as _;
    (0..64)
        .filter_map(|n| {
            let file = std::fs::File::open(root.join(format!("cpu{n}/cpufreq/cpuinfo_max_freq")));
            let mut text = String::new();
            file.ok()?.take(32).read_to_string(&mut text).ok()?;
            text.trim().parse::<u64>().ok()
        })
        .filter(|khz| (100_000..=10_000_000).contains(khz))
        .max()
}

/// This phone's tier, by its memory and processor.
pub fn this_phone_tier(physical_mib: Option<u64>) -> Tier {
    phone_tier(physical_mib, top_cpu_khz())
}

/// Whether the computer draws only with weak built-in graphics: every real display
/// adapter (not Windows' basic driver, not a virtual machine's) has a name with one of
/// `weak` (`smooth-plan` `weakGpus`) in it. A laptop with a graphics card beside its
/// built-in one is not, nor a computer whose adapters the launcher cannot read.
pub fn weak_graphics(adapters: &[crate::compat::card::Adapter], weak: &[String]) -> bool {
    use crate::compat::card;
    let mut real = adapters
        .iter()
        .filter(|a| !card::basic(a) && !card::virtual_adapter(a))
        .peekable();
    real.peek().is_some()
        && real.all(|a| {
            let name = a.name.to_ascii_lowercase();
            weak.iter().any(|w| name.contains(w.as_str()))
        })
}

/// A computer's tier with its graphics: weak built-in graphics are never strong, however
/// much memory and how many threads it has (an i7 with UHD Graphics drew its first world
/// at the game's own Fancy settings).
pub fn tier_with_graphics(tier: Tier, weak_graphics: bool) -> Tier {
    if weak_graphics && tier == Tier::Strong {
        Tier::Middle
    } else {
        tier
    }
}

/// This device's tier: a phone's by its memory, a computer's by memory, threads and its
/// graphics (Windows only: elsewhere the launcher reads no adapters).
pub fn device_tier(physical_mib: Option<u64>, threads: usize) -> Tier {
    if PHONE {
        return this_phone_tier(physical_mib);
    }
    let tier = tier(physical_mib, threads);
    if tier != Tier::Strong {
        return tier;
    }
    let weak = weak_graphics(
        &crate::compat::card::adapters(),
        &crate::smooth_plan::current().weak_gpus,
    );
    tier_with_graphics(tier, weak)
}

/// A file the button put in the game folder.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct AddedMod {
    /// Relative to the game folder, as installed (`mods/<file>.jar`).
    pub path: String,
    pub title: String,
    pub number: String,
}

/// One line of `options.txt` the button changed.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct OptionChange {
    pub key: String,
    /// The value before, as written in the file; none when the line was not there.
    pub was: Option<String>,
    /// The value the button wrote.
    pub set: String,
}

/// What "Smooth play" changed in an installation, kept with it until it is
/// turned off.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct SmoothRecord {
    pub since: DateTime<Utc>,
    pub tier: Tier,
    /// What it found slows this computer down the most.
    pub need: Bottleneck,
    /// The last game before it drew under `smoothSlowFps` frames a second
    /// ([`drawing_slow`]): only then does the card say drawing is hard for this computer.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub slow: bool,
    /// The parts put in, in order; they come out in the reverse order.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub parts: Vec<PartIn>,
    /// The next step of the plan to put in.
    pub next: u8,
    /// The parts that step puts in, by the plan as it was (for the card).
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub upcoming: Vec<String>,
    /// The games counted since the last step went in, toward its check.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub trial: Option<Trial>,
    /// Read and dropped: records written before say whether Windows was asked for
    /// the fast graphics card, which every game gets now. Goes once no launcher from
    /// before is left on the stable channel.
    #[serde(default, skip_serializing)]
    pub gpu: bool,
    /// Why parts were left out, in order.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub skipped: Vec<Skipped>,
    /// The parts that made the game slower and went out again.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub removed: Vec<Removed>,
    /// The last counted game before it was turned on.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub before: Option<FrameSample>,
    /// How the games ran with the steps it kept.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub after: Option<FrameSample>,
    /// It turned itself on after a slow game, not by the player's switch.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub auto: bool,
    /// The player answered the window that says it turned itself on.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub told: bool,
}

impl SmoothRecord {
    /// Every file it added.
    pub fn mods(&self) -> impl Iterator<Item = &AddedMod> {
        self.parts.iter().flat_map(|p| &p.mods)
    }
}

/// One part of the plan a step put in.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct PartIn {
    /// The plan's name of it (`c2me`, `video`...).
    pub name: String,
    pub step: u8,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub mods: Vec<AddedMod>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub options: Vec<OptionChange>,
    /// Read and dropped: a part of records written before put the collector
    /// options in, which every game gets now. Goes with [`SmoothRecord::gpu`].
    #[serde(default, skip_serializing)]
    pub gc: bool,
    /// The game's window draws without Retina on a Mac (`crate::retina`).
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub retina: bool,
}

/// A part that went out again, and by how much the game was slower with its step.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct Removed {
    pub part: String,
    /// The titles of the mods it had put in.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub mods: Vec<String>,
    /// The titles of those it left, as the player's mods need them.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub kept: Vec<String>,
    /// Frames a second fewer than before the step, in percent.
    pub percent: u32,
    /// The game crashed with its step in, while the step was being checked.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub crashed: bool,
}

/// The games counted toward the check of a step.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct Trial {
    pub step: u8,
    /// Counted seconds of play so far.
    pub seconds: u32,
    /// The counted seconds the check needs.
    pub need: u32,
    /// Frames a second, slowest 1% and behind ms a minute, each times its game's seconds.
    #[serde(default)]
    pub fps_seconds: u64,
    #[serde(default)]
    pub low_seconds: u64,
    #[serde(default)]
    pub behind_seconds: u64,
    #[serde(default)]
    pub stutters: u32,
    /// The mods' files when the step went in (names, as on): one the player added or
    /// took out since makes a slower game say nothing of the step, which then stays.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub mods: Vec<String>,
}

/// The names of the files in an installation's mods folder, as on, sorted.
pub fn mods_now(game: &std::path::Path) -> Vec<String> {
    let mut names: Vec<String> = std::fs::read_dir(game.join("mods"))
        .into_iter()
        .flatten()
        .flatten()
        .filter_map(|e| e.file_name().to_str().map(str::to_owned))
        .map(|n| n.strip_suffix(".disabled").map(str::to_owned).unwrap_or(n))
        .take(5000)
        .collect();
    names.sort();
    names.dedup();
    names
}

impl Trial {
    pub fn new(step: u8) -> Self {
        Self {
            step,
            seconds: 0,
            need: u32::try_from(CHECK_MINUTES.get() * 60).unwrap_or(u32::MAX),
            fps_seconds: 0,
            low_seconds: 0,
            behind_seconds: 0,
            stutters: 0,
            mods: Vec::new(),
        }
    }

    /// The games counted, as one sample; none before any.
    pub fn sample(&self) -> Option<FrameSample> {
        let seconds = u64::from(self.seconds);
        let mean = |sum: u64| u32::try_from(sum.checked_div(seconds)?).ok();
        Some(FrameSample {
            at: Utc::now(),
            seconds: self.seconds,
            fps: mean(self.fps_seconds)?,
            low: mean(self.low_seconds)?,
            stutters: self.stutters,
            smooth: true,
            behind: mean(self.behind_seconds)?,
        })
    }
}

/// How long the check of a step counts the player's games, and how much slower (in
/// percent of frames a second) a step may make the game before it goes out again.
pub const CHECK_MINUTES: Knob = Knob {
    name: "smoothCheckMinutes",
    built_in: 10,
    min: 3,
    max: 60,
};
pub const WORSE_PERCENT: Knob = Knob {
    name: "smoothWorsePercent",
    built_in: 8,
    min: 2,
    max: 40,
};
/// How much worse (in percent) the slowest 1% of frames may come with a step before it
/// goes out: a step can raise the usual frames while the stutters get longer. The
/// slowest frames vary more from game to game, so the margin is wider.
pub const WORSE_LOW_PERCENT: Knob = Knob {
    name: "smoothWorseLowPercent",
    built_in: 15,
    min: 5,
    max: 60,
};
/// A computer with this many processor threads or fewer has a weak processor.
pub const CPU_MAX_THREADS: Knob = Knob {
    name: "smoothCpuMaxThreads",
    built_in: 4,
    min: 2,
    max: 8,
};
/// A last game whose world fell behind this many ms a minute or more had a weak
/// processor: 1.5 s a minute is a world at under 98% of its speed.
pub const CPU_BEHIND_MS: Knob = Knob {
    name: "smoothCpuBehindMs",
    built_in: 1500,
    min: 200,
    max: 30_000,
};
/// A computer with less memory than this (MiB) waits on the collector the most.
pub const MEMORY_BELOW_MIB: Knob = Knob {
    name: "smoothMemoryBelowMib",
    // 8 GiB machines report a little less than 8192.
    built_in: 7 * 1024,
    min: 3 * 1024,
    max: 16 * 1024,
};

/// A played game under this many frames a second was slow to draw: only then
/// does the card call drawing this computer's bottleneck rather than a computer with
/// power to spare.
pub const SLOW_FPS: Knob = Knob {
    name: "smoothSlowFps",
    built_in: 60,
    min: 20,
    max: 240,
};

/// "Smooth play" turns itself on after a game that ran slower than this many frames a
/// second. 1 here and in [`AUTO_LOW_FPS`] on the server stops it turning on by
/// itself: no game counts under one frame a second.
pub const AUTO_FPS: Knob = Knob {
    name: "smoothAutoFps",
    built_in: 45,
    min: 1,
    max: 240,
};
/// Or whose slowest 1% of frames came slower than this many a second.
pub const AUTO_LOW_FPS: Knob = Knob {
    name: "smoothAutoLowFps",
    built_in: 25,
    min: 1,
    max: 240,
};
/// The counted minutes of play a game needs before it can turn it on: a short look at
/// the menu or a world loading says little.
pub const AUTO_MINUTES: Knob = Knob {
    name: "smoothAutoMinutes",
    built_in: 5,
    min: 1,
    max: 60,
};

/// Whether `last`, a game played without "Smooth play", ran slowly enough for it to turn
/// itself on.
pub fn auto_due(last: &FrameSample) -> bool {
    !last.smooth
        && u64::from(last.seconds) >= AUTO_MINUTES.get() * 60
        && (u64::from(last.fps) < AUTO_FPS.get() || u64::from(last.low) < AUTO_LOW_FPS.get())
}

/// Whether the last counted game drew slowly; `false` without one.
pub fn drawing_slow(last: Option<&FrameSample>) -> bool {
    last.is_some_and(|s| u64::from(s.fps) < SLOW_FPS.get())
}

/// What slows this computer down the most: compatibility mode (no driver) first,
/// then a weak processor by its threads or the last game's world falling behind, then
/// little memory, else drawing the picture.
pub fn bottleneck(
    compat: bool,
    physical_mib: Option<u64>,
    threads: usize,
    last: Option<&FrameSample>,
) -> Bottleneck {
    if compat {
        Bottleneck::Nodriver
    } else if threads as u64 <= CPU_MAX_THREADS.get()
        || last.is_some_and(|s| u64::from(s.behind) >= CPU_BEHIND_MS.get())
    {
        Bottleneck::Cpu
    } else if physical_mib.unwrap_or(0) < MEMORY_BELOW_MIB.get() {
        Bottleneck::Memory
    } else {
        Bottleneck::Gpu
    }
}

/// A smooth game counted toward the check of the last step.
pub fn counted(record: &mut SmoothRecord, sample: &FrameSample) {
    let Some(trial) = record.trial.as_mut().filter(|_| sample.smooth) else {
        return;
    };
    let seconds = u64::from(sample.seconds);
    trial.seconds = trial.seconds.saturating_add(sample.seconds);
    trial.fps_seconds = trial
        .fps_seconds
        .saturating_add(u64::from(sample.fps) * seconds);
    trial.low_seconds = trial
        .low_seconds
        .saturating_add(u64::from(sample.low) * seconds);
    trial.behind_seconds = trial
        .behind_seconds
        .saturating_add(u64::from(sample.behind) * seconds);
    trial.stutters = trial.stutters.saturating_add(sample.stutters);
}

/// What the check of a step decides.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Verdict {
    /// Too little played yet, or no check running.
    Wait,
    /// The step stays; the games with it.
    Keep(FrameSample),
    /// The step made the game slower by this percent, or the game crashed with the mods
    /// it put in: its parts go out again.
    Undo { percent: u32, crashed: bool },
}

/// The check of the last step: its games against the ones before it (with the steps
/// kept so far, or before "Smooth play" for the first step). Without a game to compare
/// with, the step stays. A game that `crashed` while a step with mods is checked takes
/// the step out at once: a speed mod such as C2ME changes how worlds are saved.
pub fn verdict(record: &SmoothRecord, crashed: bool) -> Verdict {
    let Some(trial) = &record.trial else {
        return Verdict::Wait;
    };
    if crashed
        && record
            .parts
            .iter()
            .any(|p| p.step == trial.step && !p.mods.is_empty())
    {
        return Verdict::Undo {
            percent: 0,
            crashed: true,
        };
    }
    if trial.seconds < trial.need {
        return Verdict::Wait;
    }
    let Some(now) = trial.sample() else {
        return Verdict::Wait;
    };
    let Some(was) = record.after.or(record.before).filter(|s| s.fps > 0) else {
        return Verdict::Keep(now);
    };
    match slower_by(&was, &now) {
        Some(percent) => Verdict::Undo {
            percent,
            crashed: false,
        },
        None => Verdict::Keep(now),
    }
}

/// How much slower, in percent, the games with a step ran than the ones before it, when
/// that is too much to keep the step: fewer frames a second, a slower slowest 1% of frames,
/// or a world that fell further behind (its lost speed as a share of a minute). More
/// frames are no gain when the world nearly stops: a mod that drew less and left the
/// world a quarter of its speed tripled the weak laptop's frames (2026-11-22). None when
/// the step may stay.
fn slower_by(was: &FrameSample, now: &FrameSample) -> Option<u32> {
    let loss = |was: u32, now: u32| {
        (was > 0).then(|| u64::from(was.saturating_sub(now)) * 100 / u64::from(was))
    };
    let fps = loss(was.fps, now.fps).filter(|&p| p >= WORSE_PERCENT.get());
    let low = loss(was.low, now.low).filter(|&p| p >= WORSE_LOW_PERCENT.get());
    // Behind is ms a minute: 600 ms more a minute is a world 1% slower.
    let world = Some(u64::from(now.behind.saturating_sub(was.behind)) / 600)
        .filter(|&p| p >= WORSE_PERCENT.get());
    [fps, low, world]
        .into_iter()
        .flatten()
        .max()
        .map(|p| u32::try_from(p.min(100)).unwrap_or(100))
}

/// A part that was not added, and why.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct Skipped {
    /// The candidate's name (`renderer`, `lithium`...) or `mods` / `gc`.
    pub part: String,
    /// `there` (the player has it), `no_version`, `in_the_way`, `no_loader`,
    /// `offline`, `own_gc`, `options_unreadable`.
    pub reason: String,
}

impl Skipped {
    pub fn new(part: &str, reason: &str) -> Self {
        Self {
            part: part.to_owned(),
            reason: reason.to_owned(),
        }
    }
}

/// The folder has a mod of one of these IDs already. OptiFine jars carry no manifest
/// the reader knows: their name tells, where `optifine` is one of the IDs.
pub fn has_already(local: &[LocalJar], ids: &[String]) -> bool {
    let has = |id: &str| {
        local.iter().any(|jar| {
            jar.manifests
                .iter()
                .any(|m| m.mods.iter().any(|p| p.id == id))
        })
    };
    let optifine = ids.iter().any(|id| id == "optifine")
        && local.iter().any(|jar| {
            let name = jar.path.rsplit('/').next().unwrap_or(&jar.path);
            name.to_ascii_lowercase().contains("optifine")
        });
    optifine || ids.iter().any(|id| has(id))
}

/// Options for short garbage collection pauses, given to every game on a computer
/// Java's own choice paused the weak laptop's game for up to 3.5 seconds, these
/// for 0.4 to 0.6 with the same frames (2026-11-20). HotSpot takes them from Java 8
/// to 25. G1 picks when to start marking itself: a fixed early start
/// (`InitiatingHeapOccupancyPercent=15`) kept the collector running beside the game on a weak
/// processor's few cores and doubled the server's tick there (the weak laptop, 2026-11-20).
pub const GC_OPTIONS: &[&str] = &[
    "-XX:+UseG1GC",
    "-XX:+ParallelRefProcEnabled",
    "-XX:MaxGCPauseMillis=40",
    "-XX:+UnlockExperimentalVMOptions",
    "-XX:G1NewSizePercent=30",
    "-XX:G1MaxNewSizePercent=40",
    "-XX:G1HeapRegionSize=8M",
    "-XX:G1ReservePercent=20",
    "-XX:+DisableExplicitGC",
];

/// The player's own options choose a garbage collector.
pub fn own_gc(arguments: &[String]) -> bool {
    arguments.iter().any(|a| {
        a.strip_prefix("-XX:+Use")
            .is_some_and(|rest| rest.ends_with("GC"))
    })
}

/// The JVM options of a launch with the garbage collector options before the
/// player's own; theirs come last, so they still win, and a collector of their own
/// keeps ours out. A phone's Java keeps its own collector: the phone lab never
/// checked these there.
pub fn with_gc(arguments: Vec<String>) -> Vec<String> {
    with_gc_for(arguments, PHONE)
}

fn with_gc_for(arguments: Vec<String>, phone: bool) -> Vec<String> {
    if phone || own_gc(&arguments) {
        return arguments;
    }
    GC_OPTIONS
        .iter()
        .map(|s| (*s).to_owned())
        .chain(arguments)
        .collect()
}

/// How a setting is made lighter.
#[derive(Clone, Copy)]
enum Rule {
    /// A number no higher than this.
    AtMost(i64),
    /// A number no lower than this (particles: 0 all, 1 fewer, 2 fewest).
    AtLeast(i64),
    /// `true` becomes `false`.
    Off,
    /// Clouds: `true` > `fast` > `false`, written as the file writes them.
    Clouds(&'static str),
}

/// The settings for a tier, on a phone or a computer: (key, rule, written in a new
/// file).
fn rules_for(tier: Tier, phone: bool) -> &'static [(&'static str, Rule, bool)] {
    if phone {
        return phone_rules(tier);
    }
    match tier {
        Tier::Light => &[
            ("renderDistance", Rule::AtMost(8), true),
            ("simulationDistance", Rule::AtMost(6), true),
            ("graphicsMode", Rule::AtMost(0), true),
            // The games before 1.16 read only this one; a new file has no `version:` line,
            // so a newer game's own fixes turn it into its graphics mode (1.16) and that into
            // its preset's parts (1.21.11): written in a new file too.
            ("fancyGraphics", Rule::Off, true),
            // 1.21.11+ split the graphics mode: Fast is these off, lowered where the game
            // wrote them.
            ("cutoutLeaves", Rule::Off, false),
            ("improvedTransparency", Rule::Off, false),
            // Clouds are written quoted since 1.19 and bare before: only lowered where
            // the game wrote the line itself.
            ("renderClouds", Rule::Clouds("false"), false),
            ("entityShadows", Rule::Off, true),
            ("particles", Rule::AtLeast(1), true),
            ("biomeBlendRadius", Rule::AtMost(0), true),
        ],
        Tier::Middle => &[
            ("renderDistance", Rule::AtMost(12), true),
            ("simulationDistance", Rule::AtMost(8), true),
            ("graphicsMode", Rule::AtMost(0), true),
            ("fancyGraphics", Rule::Off, true),
            ("cutoutLeaves", Rule::Off, false),
            ("improvedTransparency", Rule::Off, false),
            ("renderClouds", Rule::Clouds("fast"), false),
            ("biomeBlendRadius", Rule::AtMost(2), true),
        ],
        Tier::Strong => &[],
    }
}

/// A phone's settings: lower than a computer's of the same tier, every one written in
/// a new file (a phone's first game should not start at the game's own defaults), and
/// frames held by the screen, not by the game: 60 Hz to keep it cool, up to 120 on a strong
/// phone or when the player asks for the most (`crate::phone_pace`). The game's own
/// limit only stands above the highest rate: it counts its wait from when the last one
/// ended, always a little late, so a limit of 60 on a 60 Hz screen drew 55 to 58 (Test Lab,
/// 2026-12-24 to 2026-12-30), and it kept 60 frames on a screen the player had set to 120.
fn phone_rules(tier: Tier) -> &'static [(&'static str, Rule, bool)] {
    match tier {
        Tier::Light => &[
            ("renderDistance", Rule::AtMost(6), true),
            ("simulationDistance", Rule::AtMost(5), true),
            ("graphicsMode", Rule::AtMost(0), true),
            ("fancyGraphics", Rule::Off, true),
            ("renderClouds", Rule::Clouds("false"), true),
            ("entityShadows", Rule::Off, true),
            ("particles", Rule::AtLeast(2), true),
            ("biomeBlendRadius", Rule::AtMost(0), true),
            ("mipmapLevels", Rule::AtMost(0), true),
            // The blur behind menus over a world (1.20.5+) redraws the screen several times.
            ("menuBackgroundBlurriness", Rule::AtMost(0), true),
            ("maxFps", Rule::AtMost(130), true),
        ],
        Tier::Middle => &[
            ("renderDistance", Rule::AtMost(8), true),
            ("simulationDistance", Rule::AtMost(6), true),
            ("graphicsMode", Rule::AtMost(0), true),
            ("fancyGraphics", Rule::Off, true),
            ("renderClouds", Rule::Clouds("fast"), true),
            ("entityShadows", Rule::Off, true),
            ("particles", Rule::AtLeast(1), true),
            ("biomeBlendRadius", Rule::AtMost(1), true),
            ("mipmapLevels", Rule::AtMost(2), true),
            // The blur behind menus over a world (1.20.5+) redraws the screen several times.
            ("menuBackgroundBlurriness", Rule::AtMost(0), true),
            ("maxFps", Rule::AtMost(130), true),
        ],
        Tier::Strong => &[
            ("renderDistance", Rule::AtMost(12), true),
            ("simulationDistance", Rule::AtMost(8), true),
            ("renderClouds", Rule::Clouds("fast"), true),
            ("biomeBlendRadius", Rule::AtMost(2), true),
            ("maxFps", Rule::AtMost(130), true),
        ],
    }
}

fn clouds_weight(value: &str) -> u8 {
    match value {
        "true" => 2,
        "fast" => 1,
        _ => 0,
    }
}

/// The lighter value of a line, or none when it is light enough already or
/// is not one the rule knows.
fn lighter(rule: Rule, raw: &str) -> Option<String> {
    match rule {
        Rule::AtMost(n) => {
            let now: i64 = raw.trim().parse().ok()?;
            (now > n).then(|| n.to_string())
        }
        Rule::AtLeast(n) => {
            let now: i64 = raw.trim().parse().ok()?;
            (now < n).then(|| n.to_string())
        }
        Rule::Off => (raw.trim() == "true").then(|| "false".to_owned()),
        Rule::Clouds(to) => {
            let quoted = raw.starts_with('"') && raw.ends_with('"') && raw.len() >= 2;
            let bare = if quoted { &raw[1..raw.len() - 1] } else { raw };
            if !matches!(bare, "true" | "fast" | "false") {
                return None;
            }
            (clouds_weight(bare) > clouds_weight(to)).then(|| {
                if quoted {
                    format!("\"{to}\"")
                } else {
                    to.to_owned()
                }
            })
        }
    }
}

fn written(rule: Rule) -> String {
    match rule {
        Rule::AtMost(n) | Rule::AtLeast(n) => n.to_string(),
        Rule::Off => "false".to_owned(),
        Rule::Clouds(to) => to.to_owned(),
    }
}

/// Splits `key:value`; the game writes no spaces around the colon.
fn split(line: &str) -> Option<(&str, &str)> {
    let (key, value) = line.split_once(':')?;
    (!key.is_empty() && key.bytes().all(|b| b.is_ascii_alphanumeric() || b == b'_'))
        .then_some((key, value))
}

/// The file made lighter for a tier: `text` is none when the game has not
/// written it yet. None when nothing changes.
pub fn lighten(text: Option<&str>, tier: Tier) -> Option<(String, Vec<OptionChange>)> {
    lighten_for(text, tier, PHONE)
}

fn lighten_for(text: Option<&str>, tier: Tier, phone: bool) -> Option<(String, Vec<OptionChange>)> {
    lower_lines(text, rules_for(tier, phone))
}

/// The file with each rule's line lowered: `text` is none when the game has not written
/// it yet. None when nothing changes.
fn lower_lines(
    text: Option<&str>,
    rules: &[(&str, Rule, bool)],
) -> Option<(String, Vec<OptionChange>)> {
    let mut changes = Vec::new();
    let mut lines: Vec<String> = text
        .unwrap_or_default()
        .lines()
        .map(str::to_owned)
        .collect();
    for (key, rule, _) in rules {
        // The last line of a key is the one the game reads.
        if let Some(line) = lines
            .iter_mut()
            .rev()
            .find(|l| split(l).is_some_and(|(k, _)| k == *key))
        {
            let raw = split(line).map(|(_, v)| v.to_owned()).unwrap_or_default();
            if let Some(set) = lighter(*rule, &raw) {
                *line = format!("{key}:{set}");
                changes.push(OptionChange {
                    key: (*key).to_owned(),
                    was: Some(raw),
                    set,
                });
            }
        }
    }
    if text.is_none() {
        for (key, rule, new_file) in rules {
            if *new_file {
                let set = written(*rule);
                lines.push(format!("{key}:{set}"));
                changes.push(OptionChange {
                    key: (*key).to_owned(),
                    was: None,
                    set,
                });
            }
        }
    }
    if changes.is_empty() {
        return None;
    }
    let mut out = lines.join("\n");
    out.push('\n');
    Some((out, changes))
}

/// The first game in an installation, on a phone (stage 11) or a computer
/// when the game has not written `options.txt` yet (a pack brings its own),
/// the settings for this device's tier go in, as the game's defaults would; a strong
/// computer keeps the game's. The player changes them in the game as any other. True
/// when the file was written. `keep_screen`: the game's first-start accessibility screen
/// must still open (`launch::onboarding`), which the new file alone would turn off.
pub fn first_options(game: &Path, tier: Tier, keep_screen: bool) -> std::io::Result<bool> {
    first_options_for(game, tier, PHONE, keep_screen)
}

fn first_options_for(
    game: &Path,
    tier: Tier,
    phone: bool,
    keep_screen: bool,
) -> std::io::Result<bool> {
    if read_options(game)?.is_some() {
        return Ok(false);
    }
    let Some((mut out, _)) = lighten_for(None, tier, phone) else {
        return Ok(false);
    };
    if keep_screen {
        out = format!("{}\n{out}", crate::launch::onboarding::KEEPS_SCREEN);
    }
    std::fs::create_dir_all(game)?;
    crate::storage::atomic::write(&game.join(OPTIONS), out.as_bytes())?;
    Ok(true)
}

/// The file with each change taken back where the line still has the value
/// the button wrote. None when nothing is put back.
pub fn restore(text: &str, changes: &[OptionChange]) -> Option<String> {
    let mut lines: Vec<Option<String>> = text.lines().map(|l| Some(l.to_owned())).collect();
    let mut put_back = false;
    for change in changes {
        let Some(slot) = lines.iter_mut().rev().find(|l| {
            l.as_deref()
                .and_then(split)
                .is_some_and(|(k, _)| k == change.key)
        }) else {
            continue;
        };
        let now = slot
            .as_deref()
            .and_then(split)
            .map(|(_, v)| v)
            .unwrap_or_default();
        if now != change.set {
            continue;
        }
        *slot = change
            .was
            .as_ref()
            .map(|was| format!("{}:{was}", change.key));
        put_back = true;
    }
    if !put_back {
        return None;
    }
    let mut out = lines.into_iter().flatten().collect::<Vec<_>>().join("\n");
    out.push('\n');
    Some(out)
}

use crate::game_settings::read_options;

/// Lowers the video settings in the game folder; what changed.
pub fn apply_options(game: &Path, tier: Tier) -> std::io::Result<Vec<OptionChange>> {
    let text = read_options(game)?;
    let Some((out, changes)) = lighten(text.as_deref(), tier) else {
        return Ok(Vec::new());
    };
    std::fs::create_dir_all(game)?;
    crate::storage::atomic::write(&game.join(OPTIONS), out.as_bytes())?;
    Ok(changes)
}

/// Puts the settings back in the game folder.
pub fn restore_options(game: &Path, changes: &[OptionChange]) -> std::io::Result<()> {
    if changes.is_empty() {
        return Ok(());
    }
    let Some(text) = read_options(game)? else {
        return Ok(());
    };
    if let Some(out) = restore(&text, changes) {
        crate::storage::atomic::write(&game.join(OPTIONS), out.as_bytes())?;
    }
    Ok(())
}

/// Holds lines of `options.txt` at most at a value (a plan's `options` part, bounded by
/// `smooth_plan::OPTION_KEYS`); what changed.
pub fn hold_options(game: &Path, lines: &[(String, i64)]) -> std::io::Result<Vec<OptionChange>> {
    let rules: Vec<(&str, Rule, bool)> = lines
        .iter()
        .map(|(key, at_most)| (key.as_str(), Rule::AtMost(*at_most), true))
        .collect();
    let text = read_options(game)?;
    let Some((out, changes)) = lower_lines(text.as_deref(), &rules) else {
        return Ok(Vec::new());
    };
    std::fs::create_dir_all(game)?;
    crate::storage::atomic::write(&game.join(OPTIONS), out.as_bytes())?;
    Ok(changes)
}

/// Puts back the settings of parts, the last one first, so a line two parts lowered
/// gets the player's own value again.
pub fn restore_parts(game: &Path, parts: &[PartIn]) -> std::io::Result<()> {
    for part in parts.iter().rev() {
        restore_options(game, &part.options)?;
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    const VANILLA: &str = "version:3955\nrenderDistance:16\nsimulationDistance:12\n\
        graphicsMode:1\nrenderClouds:\"true\"\nentityShadows:true\nparticles:0\n\
        biomeBlendRadius:2\nfov:0.0\n";

    fn value<'a>(text: &'a str, key: &str) -> Option<&'a str> {
        text.lines()
            .rev()
            .filter_map(split)
            .find(|(k, _)| *k == key)
            .map(|(_, v)| v)
    }

    #[test]
    fn the_tier_follows_memory_and_threads() {
        assert_eq!(tier(Some(8_000), 16), Tier::Light);
        assert_eq!(tier(Some(32_000), 4), Tier::Light);
        assert_eq!(tier(None, 16), Tier::Light);
        assert_eq!(tier(Some(16_000), 6), Tier::Middle);
        assert_eq!(tier(Some(12_000), 12), Tier::Middle);
        assert_eq!(tier(Some(16_000), 12), Tier::Strong);
        assert_eq!(tier_with_graphics(Tier::Strong, true), Tier::Middle);
        assert_eq!(tier_with_graphics(Tier::Strong, false), Tier::Strong);
        assert_eq!(tier_with_graphics(Tier::Light, true), Tier::Light);
    }

    #[test]
    fn a_weak_computer_gets_lighter_settings_and_they_go_back_exactly() {
        let (out, changes) = lighten(Some(VANILLA), Tier::Light).unwrap();
        assert_eq!(value(&out, "renderDistance"), Some("8"));
        assert_eq!(value(&out, "simulationDistance"), Some("6"));
        assert_eq!(value(&out, "graphicsMode"), Some("0"));
        assert_eq!(value(&out, "renderClouds"), Some("\"false\""));
        assert_eq!(value(&out, "entityShadows"), Some("false"));
        assert_eq!(value(&out, "particles"), Some("1"));
        assert_eq!(value(&out, "biomeBlendRadius"), Some("0"));
        assert_eq!(value(&out, "fov"), Some("0.0"), "other lines stay");
        assert_eq!(changes.len(), 7);
        assert_eq!(restore(&out, &changes).unwrap(), VANILLA);
    }

    #[test]
    fn settings_are_only_ever_lowered() {
        let light = "renderDistance:4\ngraphicsMode:0\nparticles:2\nrenderClouds:\"false\"\n";
        assert!(lighten(Some(light), Tier::Light).is_none());
        let (out, changes) = lighten(Some(VANILLA), Tier::Middle).unwrap();
        assert_eq!(value(&out, "renderDistance"), Some("12"));
        assert_eq!(value(&out, "renderClouds"), Some("\"fast\""));
        assert_eq!(value(&out, "entityShadows"), Some("true"));
        assert_eq!(value(&out, "particles"), Some("0"));
        assert!(changes.iter().all(|c| c.key != "particles"));
        assert!(lighten(Some(VANILLA), Tier::Strong).is_none());
    }

    #[test]
    fn a_setting_the_player_changed_since_is_left_alone() {
        let (out, changes) = lighten(Some(VANILLA), Tier::Light).unwrap();
        let played = out.replace("renderDistance:8", "renderDistance:10");
        let back = restore(&played, &changes).unwrap();
        assert_eq!(value(&back, "renderDistance"), Some("10"));
        assert_eq!(value(&back, "graphicsMode"), Some("1"));
        // Nothing left of the button's values: nothing to write.
        let all_changed = "renderDistance:3\n";
        assert!(restore(all_changed, &changes).is_none());
    }

    #[test]
    fn a_game_with_graphics_presets_gets_its_fast_parts() {
        // 1.21.11+ writes no graphicsMode: Fast is these lines off.
        let modern = "version:4786\ngraphicsPreset:\"fancy\"\ncutoutLeaves:true\n\
            improvedTransparency:true\nrenderDistance:12\n";
        let (out, changes) = lighten_for(Some(modern), Tier::Middle, false).unwrap();
        assert_eq!(value(&out, "cutoutLeaves"), Some("false"));
        assert_eq!(value(&out, "improvedTransparency"), Some("false"));
        assert!(value(&out, "graphicsMode").is_none());
        assert!(value(&out, "fancyGraphics").is_none());
        assert_eq!(restore(&out, &changes).unwrap(), modern);
    }

    #[test]
    fn a_file_the_game_has_not_written_gets_the_plain_lines_and_loses_them_again() {
        let (out, changes) = lighten(None, Tier::Light).unwrap();
        assert_eq!(value(&out, "renderDistance"), Some("8"));
        assert!(value(&out, "renderClouds").is_none());
        assert!(changes.iter().all(|c| c.was.is_none()));
        assert_eq!(restore(&out, &changes).unwrap(), "\n");
    }

    #[test]
    fn old_versions_and_junk_lines_are_handled() {
        let old = "fancyGraphics:true\nrenderDistance:12\nrenderClouds:fast\n\
            junk line\n:x\nparticles:many\nrenderDistance:20\n";
        let (out, changes) = lighten(Some(old), Tier::Light).unwrap();
        assert_eq!(value(&out, "fancyGraphics"), Some("false"));
        assert_eq!(value(&out, "renderClouds"), Some("false"));
        assert_eq!(value(&out, "particles"), Some("many"));
        // The last line of a key is the one changed.
        assert!(out.contains("renderDistance:12\n"));
        assert_eq!(value(&out, "renderDistance"), Some("8"));
        assert!(out.contains("junk line"));
        assert_eq!(restore(&out, &changes).unwrap(), old);
    }

    #[test]
    fn only_weak_built_in_graphics_keep_a_computer_off_strong() {
        use crate::compat::card::Adapter;
        let weak = crate::smooth_plan::built_in().weak_gpus;
        let adapter = |hardware: &str, section: &str, name: &str| Adapter {
            hardware: hardware.to_owned(),
            section: section.to_owned(),
            name: name.to_owned(),
            driver: String::new(),
        };
        let uhd = adapter(
            "pci\\ven_8086&dev_5917",
            "iKBLD_w10_DS",
            "Intel(R) UHD Graphics 620",
        );
        let iris = adapter(
            "pci\\ven_8086&dev_9a49",
            "iTGLD_w10_DS",
            "Intel(R) Iris(R) Xe Graphics",
        );
        let vega = adapter(
            "pci\\ven_1002&dev_1636",
            "ati2mtag_R",
            "AMD Radeon(TM) Graphics",
        );
        let rtx = adapter(
            "pci\\ven_10de&dev_25a2",
            "Section",
            "NVIDIA GeForce RTX 3050 Laptop GPU",
        );
        let arc = adapter(
            "pci\\ven_8086&dev_56a0",
            "Section",
            "Intel(R) Arc(TM) A770 Graphics",
        );
        let rx = adapter("pci\\ven_1002&dev_73ff", "ati2mtag_R", "AMD Radeon RX 6600");
        let basic = adapter(
            "root\\basicdisplay",
            "MSBDA",
            "Microsoft Basic Display Adapter",
        );
        for alone in [&uhd, &iris, &vega] {
            assert!(
                weak_graphics(std::slice::from_ref(alone), &weak),
                "{}",
                alone.name
            );
            assert!(weak_graphics(&[alone.clone(), basic.clone()], &weak));
        }
        for strong in [&rtx, &arc, &rx] {
            assert!(
                !weak_graphics(std::slice::from_ref(strong), &weak),
                "{}",
                strong.name
            );
            assert!(!weak_graphics(&[uhd.clone(), strong.clone()], &weak));
        }
        assert!(!weak_graphics(&[], &weak));
        assert!(!weak_graphics(&[basic], &weak));
        assert!(!weak_graphics(&[uhd], &[]));
    }

    #[test]
    fn a_phone_tier_follows_its_memory_and_processor() {
        assert_eq!(phone_tier(None, None), Tier::Light);
        // 4 and 6 GB phones (what they report).
        assert_eq!(phone_tier(Some(3_700), None), Tier::Light);
        assert_eq!(phone_tier(Some(5_600), Some(3_000_000)), Tier::Light);
        // 8 GB.
        assert_eq!(phone_tier(Some(7_500), None), Tier::Middle);
        assert_eq!(phone_tier(Some(7_500), Some(3_400_000)), Tier::Middle);
        // 12 and 16 GB.
        assert_eq!(phone_tier(Some(11_300), Some(2_630_000)), Tier::Strong);
        assert_eq!(phone_tier(Some(15_200), None), Tier::Strong);
        // A slow processor: the lab's moto g23 (8 GB, 2.0 GHz), and a 12 GB one as slow.
        assert_eq!(phone_tier(Some(7_500), Some(2_000_000)), Tier::Light);
        assert_eq!(phone_tier(Some(11_300), Some(2_200_000)), Tier::Light);
        // A computer keeps its own rule.
        assert_eq!(tier(Some(7_500), 8), Tier::Light);
    }

    #[test]
    fn the_top_core_speed_is_read_bounded_and_junk_left_out() {
        let dir = tempfile::tempdir().unwrap();
        let core = |n: usize, text: &str| {
            let folder = dir.path().join(format!("cpu{n}/cpufreq"));
            std::fs::create_dir_all(&folder).unwrap();
            std::fs::write(folder.join("cpuinfo_max_freq"), text).unwrap();
        };
        assert_eq!(top_cpu_khz_in(dir.path()), None);
        core(0, "2000000\n");
        core(4, "2630000\n");
        core(5, "junk");
        core(6, "99999999999");
        core(7, &"9".repeat(4096));
        assert_eq!(top_cpu_khz_in(dir.path()), Some(2_630_000));
    }

    #[test]
    fn a_phone_gets_lower_settings_than_a_computer() {
        let (computer, _) = lighten_for(Some(VANILLA), Tier::Light, false).unwrap();
        let (phone, changes) = lighten_for(Some(VANILLA), Tier::Light, true).unwrap();
        assert_eq!(value(&computer, "renderDistance"), Some("8"));
        assert_eq!(value(&phone, "renderDistance"), Some("6"));
        assert_eq!(value(&phone, "simulationDistance"), Some("5"));
        assert_eq!(value(&phone, "particles"), Some("2"));
        assert_eq!(value(&phone, "renderClouds"), Some("\"false\""));
        // Keys the file has not are left alone in a file the game wrote.
        assert_eq!(value(&phone, "maxFps"), None);
        assert!(changes.iter().all(|c| c.was.is_some()));
        // A strong phone keeps its graphics but not a computer's distance.
        let (strong, _) = lighten_for(Some(VANILLA), Tier::Strong, true).unwrap();
        assert_eq!(value(&strong, "renderDistance"), Some("12"));
        assert_eq!(value(&strong, "graphicsMode"), Some("1"));
        assert!(lighten_for(Some(VANILLA), Tier::Strong, false).is_none());
        // Every phone tier puts each of its settings in a new file.
        for tier in [Tier::Light, Tier::Middle, Tier::Strong] {
            let (fresh, changes) = lighten_for(None, tier, true).unwrap();
            assert_eq!(changes.len(), phone_rules(tier).len());
            assert!(changes.iter().all(|c| c.was.is_none()));
            assert!(value(&fresh, "maxFps").is_some());
            let fps: i64 = value(&fresh, "maxFps").unwrap().parse().unwrap();
            assert!(fps <= 130);
        }
    }

    #[test]
    fn a_first_game_gets_this_devices_settings_and_a_written_file_is_left() {
        let dir = tempfile::tempdir().unwrap();
        let game = dir.path().join("game");
        assert!(first_options_for(&game, Tier::Middle, true, false).unwrap());
        let text = std::fs::read_to_string(game.join(OPTIONS)).unwrap();
        assert_eq!(value(&text, "renderDistance"), Some("8"));
        assert_eq!(value(&text, "maxFps"), Some("130"));
        // The game's (or a pack's) own file is never touched again.
        std::fs::write(game.join(OPTIONS), VANILLA).unwrap();
        assert!(!first_options_for(&game, Tier::Light, true, false).unwrap());
        assert!(!first_options_for(&game, Tier::Light, false, false).unwrap());
        assert_eq!(
            std::fs::read_to_string(game.join(OPTIONS)).unwrap(),
            VANILLA
        );
        // A weak computer starts light, a middle one a little lighter, a strong one as
        // the game would.
        let light = dir.path().join("light");
        assert!(first_options_for(&light, Tier::Light, false, false).unwrap());
        let text = std::fs::read_to_string(light.join(OPTIONS)).unwrap();
        assert_eq!(value(&text, "renderDistance"), Some("8"));
        assert_eq!(value(&text, "simulationDistance"), Some("6"));
        assert_eq!(value(&text, "graphicsMode"), Some("0"));
        // 1.8.9 to 1.12.2 read only the old line: Fast there too.
        assert_eq!(value(&text, "fancyGraphics"), Some("false"));
        assert_eq!(value(&text, "entityShadows"), Some("false"));
        assert_eq!(value(&text, "renderClouds"), None);
        assert_eq!(value(&text, "maxFps"), None);
        let middle = dir.path().join("middle");
        assert!(first_options_for(&middle, Tier::Middle, false, false).unwrap());
        let text = std::fs::read_to_string(middle.join(OPTIONS)).unwrap();
        assert_eq!(value(&text, "renderDistance"), Some("12"));
        assert_eq!(value(&text, "simulationDistance"), Some("8"));
        assert_eq!(value(&text, "fancyGraphics"), Some("false"));
        assert_eq!(value(&text, "version"), None);
        // With a screen reader on, the game's accessibility screen stays.
        let reader = dir.path().join("reader");
        assert!(first_options_for(&reader, Tier::Light, false, true).unwrap());
        let text = std::fs::read_to_string(reader.join(OPTIONS)).unwrap();
        assert!(
            text.starts_with("version:3337\nrenderDistance:8\n"),
            "{text}"
        );
        let strong = dir.path().join("strong");
        assert!(!first_options_for(&strong, Tier::Strong, false, false).unwrap());
        assert!(!strong.join(OPTIONS).exists());
        // A file that is not a plain file is an error, not a write.
        let odd = dir.path().join("odd");
        std::fs::create_dir_all(odd.join(OPTIONS)).unwrap();
        assert!(first_options_for(&odd, Tier::Light, false, false).is_err());
    }

    #[test]
    fn options_on_disk_are_lowered_and_put_back() {
        let dir = tempfile::tempdir().unwrap();
        std::fs::write(dir.path().join(OPTIONS), VANILLA).unwrap();
        let changes = apply_options(dir.path(), Tier::Light).unwrap();
        assert_eq!(changes.len(), 7);
        restore_options(dir.path(), &changes).unwrap();
        assert_eq!(
            std::fs::read_to_string(dir.path().join(OPTIONS)).unwrap(),
            VANILLA
        );
        // Not a plain file: refused, not followed.
        let other = tempfile::tempdir().unwrap();
        std::fs::create_dir(other.path().join(OPTIONS)).unwrap();
        assert!(apply_options(other.path(), Tier::Light).is_err());
    }

    fn record(parts: Vec<PartIn>) -> SmoothRecord {
        SmoothRecord {
            since: Utc::now(),
            tier: Tier::Light,
            need: Bottleneck::Cpu,
            slow: false,
            parts,
            next: 1,
            upcoming: vec![],
            trial: Some(Trial::new(0)),
            gpu: false,
            skipped: vec![],
            removed: vec![],
            before: None,
            after: None,
            auto: false,
            told: false,
        }
    }

    fn part(name: &str, gc: bool) -> PartIn {
        PartIn {
            name: name.to_owned(),
            step: 0,
            mods: vec![],
            options: vec![],
            gc,
            retina: false,
        }
    }

    fn game(fps: u32, seconds: u32, behind: u32) -> FrameSample {
        FrameSample {
            at: Utc::now(),
            seconds,
            fps,
            low: fps / 2,
            stutters: 1,
            smooth: true,
            behind,
        }
    }

    #[test]
    fn the_collector_options_go_first_and_never_against_the_players_own() {
        let args = with_gc_for(vec!["-Dx=1".to_owned()], false);
        assert_eq!(args[0], "-XX:+UseG1GC");
        assert_eq!(args.len(), GC_OPTIONS.len() + 1);
        assert_eq!(args.last().unwrap(), "-Dx=1");
        let own = vec!["-XX:+UseZGC".to_owned()];
        assert_eq!(with_gc_for(own.clone(), false), own);
        assert_eq!(with_gc_for(vec![], false).len(), GC_OPTIONS.len());
        // A phone's Java keeps its own.
        assert!(with_gc_for(vec![], true).is_empty());
    }

    #[test]
    fn records_from_before_every_game_got_the_collector_still_read() {
        let mut old = serde_json::to_value(record(vec![part("c2me", false)])).unwrap();
        old["gpu"] = serde_json::json!(true);
        old["parts"][0]["gc"] = serde_json::json!(true);
        let read: SmoothRecord = serde_json::from_value(old).unwrap();
        let again = serde_json::to_value(&read).unwrap();
        assert!(again.get("gpu").is_none());
        assert!(again["parts"][0].get("gc").is_none());
    }

    #[test]
    fn the_bottleneck_follows_the_driver_processor_and_memory() {
        let behind = game(30, 600, 4000);
        let calm = game(30, 600, 100);
        // The weak laptop (n6000: 4 threads, 8 GB) and a computer without a driver.
        assert_eq!(bottleneck(false, Some(7_800), 4, None), Bottleneck::Cpu);
        assert_eq!(bottleneck(true, Some(7_800), 4, None), Bottleneck::Nodriver);
        assert_eq!(
            bottleneck(false, Some(32_000), 16, Some(&behind)),
            Bottleneck::Cpu
        );
        assert_eq!(
            bottleneck(false, Some(32_000), 16, Some(&calm)),
            Bottleneck::Gpu
        );
        assert_eq!(
            bottleneck(false, Some(6_000), 8, Some(&calm)),
            Bottleneck::Memory
        );
        assert_eq!(bottleneck(false, None, 8, None), Bottleneck::Memory);
    }

    #[test]
    fn drawing_is_slow_only_after_a_slow_game() {
        assert!(!drawing_slow(None));
        assert!(drawing_slow(Some(&game(45, 600, 0))));
        assert!(!drawing_slow(Some(&game(60, 600, 0))));
        assert!(!drawing_slow(Some(&game(120, 600, 0))));
    }

    #[test]
    fn a_step_is_checked_after_its_minutes_and_kept_or_taken_back() {
        let mut on = record(vec![part("c2me", false)]);
        on.before = Some(game(20, 300, 0));
        // A game without Smooth play or with no check running is not counted.
        counted(
            &mut on,
            &FrameSample {
                smooth: false,
                ..game(99, 900, 0)
            },
        );
        assert_eq!(verdict(&on, false), Verdict::Wait);
        counted(&mut on, &game(60, 300, 0));
        assert_eq!(verdict(&on, false), Verdict::Wait, "five of ten minutes");
        counted(&mut on, &game(80, 300, 0));
        let Verdict::Keep(kept) = verdict(&on, false) else {
            panic!("faster: kept");
        };
        assert_eq!((kept.fps, kept.seconds, kept.stutters), (70, 600, 2));
        // The next step compares with the games of the steps kept.
        on.after = Some(kept);
        on.trial = Some(Trial::new(1));
        counted(&mut on, &game(66, 600, 0));
        assert!(matches!(verdict(&on, false), Verdict::Keep(s) if s.fps == 66));
        on.trial = Some(Trial::new(1));
        counted(&mut on, &game(63, 600, 0));
        assert_eq!(
            verdict(&on, false),
            Verdict::Undo {
                percent: 10,
                crashed: false
            }
        );
        // A crash while a step with mods is checked takes it out; without mods it waits.
        on.trial = Some(Trial::new(0));
        assert_eq!(verdict(&on, true), Verdict::Wait, "c2me has no files here");
        on.parts[0].mods.push(AddedMod {
            path: "mods/c2me.jar".to_owned(),
            title: "C2ME".to_owned(),
            number: "0.4.0".to_owned(),
        });
        assert_eq!(
            verdict(&on, true),
            Verdict::Undo {
                percent: 0,
                crashed: true
            }
        );
        // Without a game before, the step stays.
        let mut fresh = record(vec![]);
        counted(&mut fresh, &game(5, 600, 0));
        assert!(matches!(verdict(&fresh, false), Verdict::Keep(_)));
        fresh.trial = None;
        assert_eq!(verdict(&fresh, false), Verdict::Wait);
    }

    #[test]
    fn more_frames_do_not_keep_a_step_that_stutters_or_stops_the_world() {
        let was = game(10, 600, 0);
        // Three times the frames, the world at a quarter of its speed (45 s behind a
        // minute): the step goes out, as the world's lost speed.
        assert_eq!(slower_by(&was, &game(33, 600, 45_000)), Some(75));
        // The usual frames up, the slowest 1% down by a fifth: out.
        let stutters = FrameSample {
            low: 4,
            ..game(12, 600, 0)
        };
        assert_eq!(slower_by(&was, &stutters), Some(20));
        // Within each margin: kept.
        let close = FrameSample {
            low: 9,
            ..game(10, 600, 3_000)
        };
        assert_eq!(slower_by(&was, &close), None);
        // A world that was behind before and less now is a gain.
        assert_eq!(
            slower_by(&game(10, 600, 20_000), &game(11, 600, 5_000)),
            None
        );
        // Fewer frames and more stutters: the larger loss is shown.
        let both = FrameSample {
            low: 2,
            ..game(8, 600, 0)
        };
        assert_eq!(slower_by(&was, &both), Some(60));
    }

    #[test]
    fn lines_held_by_two_parts_go_back_to_the_players_own() {
        let dir = tempfile::tempdir().unwrap();
        std::fs::write(
            dir.path().join(OPTIONS),
            "renderDistance:16\nsimulationDistance:12\nrenderClouds:\"true\"\n",
        )
        .unwrap();
        let video = apply_options(dir.path(), Tier::Light).unwrap();
        let near = hold_options(dir.path(), &[("simulationDistance".to_owned(), 5)]).unwrap();
        assert_eq!(near.len(), 1);
        assert_eq!(near[0].was.as_deref(), Some("6"));
        let text = std::fs::read_to_string(dir.path().join(OPTIONS)).unwrap();
        assert!(text.contains("simulationDistance:5\n"), "{text}");
        // Held already: nothing more.
        assert!(
            hold_options(dir.path(), &[("simulationDistance".to_owned(), 8)])
                .unwrap()
                .is_empty()
        );
        let parts = [
            PartIn {
                options: video,
                ..part("video", false)
            },
            PartIn {
                options: near,
                ..part("near", false)
            },
        ];
        restore_parts(dir.path(), &parts).unwrap();
        let text = std::fs::read_to_string(dir.path().join(OPTIONS)).unwrap();
        assert_eq!(
            text,
            "renderDistance:16\nsimulationDistance:12\nrenderClouds:\"true\"\n"
        );
    }

    fn jar(path: &str, id: &str) -> LocalJar {
        LocalJar {
            natives: mod_meta::Natives::default(),
            path: path.to_owned(),
            manifests: vec![mod_meta::Manifest {
                loader: mod_meta::Loader::Fabric,
                mcmod: false,
                mods: vec![mod_meta::Provided {
                    id: id.to_owned(),
                    version: Some("1.0.0".to_owned()),
                    name: None,
                    nested: false,
                    side: mod_meta::Side::default(),
                    alias: false,
                }],
                needs: vec![],
                breaks: vec![],
            }],
        }
    }

    #[test]
    fn a_mod_the_folder_has_is_not_brought_again() {
        let ids = |list: &[&str]| list.iter().map(|s| (*s).to_owned()).collect::<Vec<_>>();
        let local = [
            jar("mods/rubidium.jar", "rubidium"),
            jar("mods/ferrite.jar", "ferritecore"),
        ];
        assert!(!has_already(&[], &ids(&["sodium"])));
        assert!(has_already(&local, &ids(&["sodium", "rubidium"])));
        assert!(has_already(&local, &ids(&["ferritecore"])));
        assert!(!has_already(&local, &ids(&["lithium"])));
        let optifine = LocalJar {
            natives: mod_meta::Natives::default(),
            path: "mods/OptiFine_1.20.1_HD_U_I6.jar".to_owned(),
            manifests: vec![],
        };
        assert!(has_already(
            std::slice::from_ref(&optifine),
            &ids(&["sodium", "optifine"])
        ));
        assert!(!has_already(&[optifine], &ids(&["lithium"])));
    }

    #[test]
    fn only_a_long_slow_game_without_it_turns_it_on_by_itself() {
        let game = |fps, low, seconds, smooth| FrameSample {
            at: Utc::now(),
            seconds,
            fps,
            low,
            stutters: 0,
            smooth,
            behind: 0,
        };
        // Under 45 frames a second, or the slowest 1% under 25, over five minutes.
        assert!(auto_due(&game(30, 20, 600, false)));
        assert!(auto_due(&game(90, 18, 300, false)));
        // Fast enough both ways.
        assert!(!auto_due(&game(45, 25, 600, false)));
        // Too short a look to judge by.
        assert!(!auto_due(&game(20, 10, 299, false)));
        // A game it was already on in says nothing about turning it on.
        assert!(!auto_due(&game(20, 10, 600, true)));
    }

    #[test]
    fn the_mods_of_a_step_are_read_as_on_and_kept_with_its_check() {
        let dir = tempfile::tempdir().unwrap();
        let mods = dir.path().join("mods");
        std::fs::create_dir_all(&mods).unwrap();
        for name in ["b.jar", "a.jar.disabled", "sodium.jar"] {
            std::fs::write(mods.join(name), b"").unwrap();
        }
        let mut trial = Trial::new(0);
        trial.mods = mods_now(dir.path());
        assert_eq!(trial.mods, ["a.jar", "b.jar", "sodium.jar"]);
        let back: Trial = serde_json::from_value(serde_json::to_value(&trial).unwrap()).unwrap();
        assert_eq!(back, trial);
        // Turned on by the player is the same set; one added is not.
        std::fs::rename(mods.join("a.jar.disabled"), mods.join("a.jar")).unwrap();
        assert_eq!(mods_now(dir.path()), trial.mods);
        std::fs::write(mods.join("iris.jar"), b"").unwrap();
        assert_ne!(mods_now(dir.path()), trial.mods);
    }
}
