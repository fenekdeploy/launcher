//! Shared input bounds.
//!
//! The frontend mirrors these limits for convenience, but only these checks are
//! authoritative.

use serde::Serialize;

use crate::error::{ErrorCode, LauncherError, LauncherResult};
use crate::signed_data::tuning::Knob;
use crate::storage::models::Resolution;

pub const MIN_HEAP_MIB: u32 = 1024;
const ANDROID_LOW_RAM_MIN_HEAP_MIB: u32 = 768;
const ANDROID_LOW_RAM_THRESHOLD_MIB: u64 = 3584;
const ANDROID_MIN_RESERVE_MIB: u64 = 1024;
/// Computers below 3 GiB: an old version of the game still runs in this much.
const LOW_RAM_MIN_HEAP_MIB: u32 = 512;
const LOW_RAM_THRESHOLD_MIB: u64 = 3 * 1024;
pub const MAX_HEAP_CAP_MIB: u32 = 32 * 1024;
pub const INITIAL_HEAP_MIB: u32 = 512;
pub const MIN_WIDTH: u32 = 640;
pub const MAX_WIDTH: u32 = 7680;
pub const MIN_HEIGHT: u32 = 480;
pub const MAX_HEIGHT: u32 = 4320;
pub const MAX_DISPLAY_NAME_CHARS: usize = 64;

const MIB: u64 = 1024 * 1024;
const LARGE_MACHINE_MIB: u64 = 8 * 1024;
const LARGE_MACHINE_DEFAULT_HEAP_MIB: u32 = 4096;
const SMALL_MACHINE_DEFAULT_HEAP_MIB: u32 = 2048;

/// Heap limits for this machine.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct MemoryPolicy {
    pub physical_mib: u64,
    pub min_heap_mib: u32,
    pub max_heap_mib: u32,
    pub recommended_heap_mib: u32,
    /// True on machines below 8 GiB, where the default is lowered.
    pub low_memory: bool,
}

impl MemoryPolicy {
    /// Upper bound: `min(32768, physical − reserve)` MiB. The system keeps a fifth
    /// of a computer's memory and 2 GiB at least; below 4 GiB it keeps half and 1 GiB
    /// at least, so a 2 GB computer can still play an old version. Android has a
    /// smaller reserve of its own, so 3 GB phones (~2740 MiB usable RAM after
    /// kernel/GPU carveout) can create and launch instances.
    pub fn from_physical_bytes(bytes: u64) -> LauncherResult<Self> {
        Self::from_physical_bytes_for(bytes, cfg!(target_os = "android"))
    }

    pub(crate) fn from_physical_bytes_for(bytes: u64, mobile: bool) -> LauncherResult<Self> {
        let physical_mib = bytes / MIB;
        let (reserve, min_heap_mib) = if mobile {
            let reserve = (physical_mib / 4).max(ANDROID_MIN_RESERVE_MIB);
            let floor = if physical_mib < ANDROID_LOW_RAM_THRESHOLD_MIB {
                ANDROID_LOW_RAM_MIN_HEAP_MIB
            } else {
                MIN_HEAP_MIB
            };
            (reserve, floor)
        } else {
            let reserve = (physical_mib / 2).clamp(1024, 2048).max(physical_mib / 5);
            let floor = if physical_mib < LOW_RAM_THRESHOLD_MIB {
                LOW_RAM_MIN_HEAP_MIB
            } else {
                MIN_HEAP_MIB
            };
            (reserve, floor)
        };
        let available = physical_mib.saturating_sub(reserve);
        let max_heap_mib =
            u32::try_from(available.min(u64::from(MAX_HEAP_CAP_MIB))).unwrap_or(MAX_HEAP_CAP_MIB);
        if max_heap_mib < min_heap_mib {
            return Err(LauncherError::templated(
                ErrorCode::InsufficientMemory,
                "This computer reports {physicalMib} MiB of memory, which leaves less than {minHeapMib} MiB for the game after memory is set aside for the system.",
                crate::error::params([
                    ("physicalMib", physical_mib.into()),
                    ("minHeapMib", min_heap_mib.into()),
                ]),
            )
            .with_detail(
                "physicalMib",
                i64::try_from(physical_mib).unwrap_or(i64::MAX),
            ));
        }
        let low_memory = physical_mib < LARGE_MACHINE_MIB;
        let preferred = if mobile && physical_mib < 4096 {
            1024
        } else if low_memory {
            SMALL_MACHINE_DEFAULT_HEAP_MIB
        } else {
            LARGE_MACHINE_DEFAULT_HEAP_MIB
        };
        Ok(Self {
            physical_mib,
            min_heap_mib,
            max_heap_mib,
            recommended_heap_mib: preferred.clamp(min_heap_mib, max_heap_mib),
            low_memory,
        })
    }

    /// Reads physical memory from the operating system.
    pub fn detect() -> LauncherResult<Self> {
        use sysinfo::{MemoryRefreshKind, RefreshKind, System};
        let system = System::new_with_specifics(
            RefreshKind::nothing().with_memory(MemoryRefreshKind::nothing().with_ram()),
        );
        Self::from_physical_bytes(system.total_memory())
    }

    pub fn validate_heap(&self, mib: u32) -> LauncherResult<u32> {
        if (self.min_heap_mib..=self.max_heap_mib).contains(&mib) {
            Ok(mib)
        } else {
            Err(LauncherError::templated(
                ErrorCode::InvalidInput,
                "On this computer, maximum memory must be between {min} and {max} MiB.",
                crate::error::params([
                    ("min", self.min_heap_mib.into()),
                    ("max", self.max_heap_mib.into()),
                ]),
            ))
        }
    }

    /// Initial heap for a launch: never above the maximum.
    pub fn initial_heap_mib(max_heap_mib: u32) -> u32 {
        INITIAL_HEAP_MIB.min(max_heap_mib)
    }
}

/// What an installation runs, for its recommended memory.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum Workload {
    /// Minecraft 1.12.2 and older without a mod loader.
    Legacy,
    /// Minecraft 1.13 and newer without a mod loader.
    Vanilla,
    /// With a mod loader; the mods in the game folder decide the amount.
    Modded { mods: u32 },
}

/// Recommended heap per workload on a machine with room for it. Measured on
/// Minecraft 1.20.1: the game itself keeps about 0.4 GiB live and
/// peaks near 0.9 GiB in the old generation, a loader adds little, and large
/// mod packs need several GiB.
const LEGACY_HEAP_MIB: u32 = 2048;
const VANILLA_HEAP_MIB: u32 = 3072;
const FEW_MODS_HEAP_MIB: u32 = 4096;
const MANY_MODS_HEAP_MIB: u32 = 6144;
const LARGE_PACK_HEAP_MIB: u32 = 8192;
/// Up to this many mods count as a few (performance or utility mods).
const FEW_MODS: u32 = 50;
/// More than this many mods is a large pack.
const MANY_MODS: u32 = 150;

/// A phone's large pack: from this many mods, on a phone that reports this much
/// memory (an 8 GB one about 7.5 GiB), the game gets this much at least, though it is more
/// than the quarter every other game gets there. A heap of 0 turns it off.
pub const PHONE_PACK_FROM_MODS: Knob = Knob {
    name: "phonePackFromMods",
    built_in: 100,
    min: 50,
    max: 1000,
};
pub const PHONE_PACK_FROM_MIB: Knob = Knob {
    name: "phonePackFromMib",
    built_in: 7 * 1024,
    min: 5 * 1024,
    max: 16 * 1024,
};
pub const PHONE_PACK_HEAP_MIB: Knob = Knob {
    name: "phonePackHeapMib",
    built_in: 3072,
    min: 0,
    max: 6 * 1024,
};

/// Release versions before 1.13 and every alpha, beta, classic and indev id.
fn legacy_version(version_id: &str) -> bool {
    if let Some(rest) = version_id.strip_prefix("1.") {
        let minor: String = rest.chars().take_while(char::is_ascii_digit).collect();
        return minor.parse::<u32>().is_ok_and(|m| m <= 12);
    }
    ["a", "b", "c", "rd-", "inf-"]
        .iter()
        .any(|p| version_id.starts_with(p) && !version_id.contains('w'))
}

impl Workload {
    pub fn of(version_id: &str, modded: bool, mods: u32) -> Self {
        if modded {
            Self::Modded { mods }
        } else if legacy_version(version_id) {
            Self::Legacy
        } else {
            Self::Vanilla
        }
    }

    fn heap_mib(self) -> u32 {
        match self {
            Self::Legacy => LEGACY_HEAP_MIB,
            Self::Vanilla => VANILLA_HEAP_MIB,
            Self::Modded { mods } if mods <= FEW_MODS => FEW_MODS_HEAP_MIB,
            Self::Modded { mods } if mods <= MANY_MODS => MANY_MODS_HEAP_MIB,
            Self::Modded { .. } => LARGE_PACK_HEAP_MIB,
        }
    }
}

/// A recommended maximum heap and why.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct MemoryRecommendation {
    pub mib: u32,
    pub workload: Workload,
    /// What the workload asks for, when this computer cannot give that much.
    pub wanted_mib: Option<u32>,
}

impl MemoryPolicy {
    /// The heap for `workload` on this computer: what it needs, but at most
    /// half of the physical memory (the rest stays for the system, the game's
    /// native memory and the launcher) and within the allowed range. Physical
    /// memory counts in whole GiB as people know it: a 16 GiB computer reports
    /// a little less (16093 MiB here) and still gives 8192 MiB.
    pub fn recommend(&self, workload: Workload) -> MemoryRecommendation {
        self.recommend_on(workload, cfg!(target_os = "android"))
    }

    fn recommend_on(&self, workload: Workload, mobile: bool) -> MemoryRecommendation {
        let wanted = workload.heap_mib();
        let gib = (self.physical_mib + 512) / 1024;
        // A phone keeps much of its memory for the system and its apps, and ends a game
        // that takes too much: a quarter there, and more only for a large pack.
        let share = gib * 1024 / if mobile { 4 } else { 2 };
        let large_pack = mobile
            && self.physical_mib >= PHONE_PACK_FROM_MIB.get()
            && matches!(workload, Workload::Modded { mods }
                if u64::from(mods) >= PHONE_PACK_FROM_MODS.get());
        let share = if large_pack {
            share.max(PHONE_PACK_HEAP_MIB.get())
        } else {
            share
        };
        let mib = wanted
            .min(u32::try_from(share).unwrap_or(u32::MAX))
            .min(self.max_heap_mib)
            .max(self.min_heap_mib);
        MemoryRecommendation {
            mib,
            workload,
            wanted_mib: (mib < wanted).then_some(wanted),
        }
    }
}

/// Bounds reported to the UI.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ResolutionBounds {
    pub min_width: u32,
    pub max_width: u32,
    pub min_height: u32,
    pub max_height: u32,
}

pub const RESOLUTION_BOUNDS: ResolutionBounds = ResolutionBounds {
    min_width: MIN_WIDTH,
    max_width: MAX_WIDTH,
    min_height: MIN_HEIGHT,
    max_height: MAX_HEIGHT,
};

pub fn validate_resolution(resolution: Resolution) -> LauncherResult<Resolution> {
    if (MIN_WIDTH..=MAX_WIDTH).contains(&resolution.width)
        && (MIN_HEIGHT..=MAX_HEIGHT).contains(&resolution.height)
    {
        Ok(resolution)
    } else {
        Err(LauncherError::templated(
            ErrorCode::InvalidInput,
            "Window size must be {minWidth}–{maxWidth} × {minHeight}–{maxHeight} pixels.",
            crate::error::params([
                ("minWidth", MIN_WIDTH.into()),
                ("maxWidth", MAX_WIDTH.into()),
                ("minHeight", MIN_HEIGHT.into()),
                ("maxHeight", MAX_HEIGHT.into()),
            ]),
        ))
    }
}

/// Trims surrounding whitespace and enforces 1–64 characters without control
/// characters or the invisible marks that change the direction of text, in
/// Unicode's composed form (NFC). Any script is fine. The name is
/// display text only and never becomes a path.
pub fn validate_display_name(raw: &str) -> LauncherResult<String> {
    // Bounded before NFC, which can make a text longer.
    if raw.len() > 4096 {
        return Err(LauncherError::templated(
            ErrorCode::InvalidInput,
            "The installation name must be 1–{max} characters.",
            crate::error::params([("max", (MAX_DISPLAY_NAME_CHARS as u64).into())]),
        ));
    }
    let composed = crate::mods::import::names::nfc(raw);
    let name = composed.trim();
    let length = name.chars().count();
    if length == 0 || length > MAX_DISPLAY_NAME_CHARS {
        return Err(LauncherError::templated(
            ErrorCode::InvalidInput,
            "The installation name must be 1–{max} characters.",
            crate::error::params([("max", (MAX_DISPLAY_NAME_CHARS as u64).into())]),
        ));
    }
    if name.chars().any(char::is_control) {
        return Err(LauncherError::invalid_input(
            "The installation name can’t contain control characters.",
        ));
    }
    if name
        .chars()
        .any(crate::mods::import::names::is_direction_mark)
    {
        return Err(LauncherError::invalid_input(
            "The installation name can’t contain invisible text direction marks.",
        ));
    }
    Ok(name.to_owned())
}

/// Longest installation note, in characters.
pub const MAX_NOTES_CHARS: usize = 4000;

/// Installation notes: up to [`MAX_NOTES_CHARS`] characters of text, with line
/// breaks and tabs but no other control characters. Line endings become `\n`
/// and surrounding blank space is dropped.
pub fn validate_notes(raw: &str) -> LauncherResult<String> {
    let notes = raw.replace("\r\n", "\n").replace('\r', "\n");
    let notes = notes.trim();
    if notes.chars().count() > MAX_NOTES_CHARS {
        return Err(LauncherError::templated(
            ErrorCode::InvalidInput,
            "Notes can’t be longer than {max} characters.",
            crate::error::params([("max", (MAX_NOTES_CHARS as u64).into())]),
        ));
    }
    if notes
        .chars()
        .any(|c| c.is_control() && c != '\n' && c != '\t')
    {
        return Err(LauncherError::invalid_input(
            "Notes can’t contain control characters.",
        ));
    }
    Ok(notes.to_owned())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn notes_keep_lines_and_refuse_control_characters() {
        assert_eq!(validate_notes("  a\r\nb\tc\n ").unwrap(), "a\nb\tc");
        assert_eq!(validate_notes("").unwrap(), "");
        assert!(validate_notes("a\u{0007}").is_err());
        assert!(validate_notes(&"x".repeat(MAX_NOTES_CHARS + 1)).is_err());
        assert!(validate_notes(&"ж".repeat(MAX_NOTES_CHARS)).is_ok());
    }

    const GIB: u64 = 1024 * MIB;

    #[test]
    fn memory_policy_matches_specified_formula() {
        let p16 = MemoryPolicy::from_physical_bytes(16 * GIB).unwrap();
        // reserve = max(2048, 3276) = 3276; max = 16384 - 3276
        assert_eq!(p16.max_heap_mib, 16384 - 3276);
        assert_eq!(p16.recommended_heap_mib, 4096);
        assert!(!p16.low_memory);

        let p8 = MemoryPolicy::from_physical_bytes(8 * GIB).unwrap();
        assert_eq!(p8.max_heap_mib, 8192 - 2048);
        assert_eq!(p8.recommended_heap_mib, 4096);

        let p4 = MemoryPolicy::from_physical_bytes(4 * GIB).unwrap();
        assert_eq!(p4.max_heap_mib, 2048);
        assert_eq!(p4.recommended_heap_mib, 2048);
        assert!(p4.low_memory);

        let p256 = MemoryPolicy::from_physical_bytes(256 * GIB).unwrap();
        assert_eq!(p256.max_heap_mib, MAX_HEAP_CAP_MIB);
    }

    #[test]
    fn recommendations_follow_the_workload_and_the_machine() {
        let p16 = MemoryPolicy::from_physical_bytes(16 * GIB).unwrap();
        let mib = |w| p16.recommend(w).mib;
        assert_eq!(mib(Workload::of("1.7.10", false, 0)), 2048);
        assert_eq!(mib(Workload::of("b1.7.3", false, 0)), 2048);
        assert_eq!(mib(Workload::of("1.12.2", false, 0)), 2048);
        assert_eq!(mib(Workload::of("1.13", false, 0)), 3072);
        assert_eq!(mib(Workload::of("1.21.1", false, 0)), 3072);
        assert_eq!(mib(Workload::of("26.3", false, 0)), 3072);
        assert_eq!(mib(Workload::of("24w14a", false, 0)), 3072);
        assert_eq!(mib(Workload::of("1.20.1", true, 0)), 4096);
        assert_eq!(mib(Workload::of("1.20.1", true, 50)), 4096);
        assert_eq!(mib(Workload::of("1.12.2", true, 51)), 6144);
        assert_eq!(mib(Workload::of("1.20.1", true, 330)), 8192);
        assert_eq!(
            p16.recommend(Workload::of("1.20.1", true, 330)).wanted_mib,
            None
        );

        // A 16 GiB computer reports a little less and still gets 8192 MiB.
        let reported = MemoryPolicy::from_physical_bytes(16_093 * MIB).unwrap();
        assert_eq!(reported.recommend(Workload::Modded { mods: 442 }).mib, 8192);

        // 8 GiB: at most half for the game.
        let p8 = MemoryPolicy::from_physical_bytes(8 * GIB).unwrap();
        let large = p8.recommend(Workload::Modded { mods: 330 });
        assert_eq!((large.mib, large.wanted_mib), (4096, Some(8192)));
        assert_eq!(p8.recommend(Workload::Vanilla).mib, 3072);
        // 4 GiB: the allowed maximum (2048) wins.
        let p4 = MemoryPolicy::from_physical_bytes(4 * GIB).unwrap();
        assert_eq!(p4.recommend(Workload::Vanilla).mib, 2048);
        assert_eq!(p4.recommend(Workload::Legacy).wanted_mib, None);
    }

    #[test]
    fn a_large_pack_gets_more_on_a_phone_with_room() {
        let mib = |phone: u64, mods| {
            MemoryPolicy::from_physical_bytes_for(phone * MIB, true)
                .unwrap()
                .recommend_on(Workload::Modded { mods }, true)
                .mib
        };
        // 8 GB: the quarter up to 99 mods, 3 GiB from 100.
        assert_eq!((mib(7700, 0), mib(7700, 99)), (2048, 2048));
        assert_eq!((mib(7700, 100), mib(7700, 330)), (3072, 3072));
        // 4 and 6 GB: the quarter whatever the pack.
        assert_eq!((mib(3700, 330), mib(5600, 330)), (1024, 1280));
        // 16 GB: its quarter is more already.
        assert_eq!(mib(15_400, 330), 3840);
        // A computer gives half, as before.
        let pc = MemoryPolicy::from_physical_bytes_for(8 * GIB, false).unwrap();
        let large = pc.recommend_on(Workload::Modded { mods: 330 }, false);
        assert_eq!(large.mib, 4096);
    }

    #[test]
    fn small_machines_get_a_clear_error() {
        let error = MemoryPolicy::from_physical_bytes_for(1535 * MIB, false).unwrap_err();
        assert_eq!(error.code, ErrorCode::InsufficientMemory);
        assert!(MemoryPolicy::from_physical_bytes_for(1536 * MIB, false).is_ok());
    }

    #[test]
    fn computers_below_three_gigabytes_can_play() {
        // A 2 GB computer reports a little less.
        let two = MemoryPolicy::from_physical_bytes_for(1793 * MIB, false).unwrap();
        assert_eq!((two.min_heap_mib, two.max_heap_mib), (512, 769));
        assert_eq!(two.recommended_heap_mib, 769);
        assert_eq!(two.recommend(Workload::Vanilla).mib, 769);
        assert!(two.validate_heap(512).is_ok());
        assert!(two.validate_heap(1024).is_err());
        // More memory never means less for the game.
        let most = |mib: u64| {
            MemoryPolicy::from_physical_bytes_for(mib * MIB, false)
                .unwrap()
                .max_heap_mib
        };
        for mib in 1537..12_000 {
            assert!(most(mib) >= most(mib - 1), "{mib}");
        }
        assert_eq!((most(3072), most(4096), most(8192)), (1536, 2048, 6144));
    }

    #[test]
    fn android_three_gib_phones_are_allowed() {
        // Real 3 GB Android phones report ~2740 MiB after kernel/GPU carveout.
        let phone3 = MemoryPolicy::from_physical_bytes_for(2740 * MIB, true).unwrap();
        assert_eq!(phone3.min_heap_mib, 768);
        assert_eq!(phone3.max_heap_mib, 1716);
        assert_eq!(phone3.recommended_heap_mib, 1024);
        assert!(phone3.validate_heap(768).is_ok());
        assert!(phone3.validate_heap(1024).is_ok());

        // 2 GB phone (~1850 MiB usable) still clears the 768 MiB floor.
        let phone2 = MemoryPolicy::from_physical_bytes_for(1850 * MIB, true).unwrap();
        assert_eq!(phone2.min_heap_mib, 768);
        assert_eq!(phone2.max_heap_mib, 826);

        // Truly tiny (<1.75 GiB usable) phones still get a clear error.
        let tiny = MemoryPolicy::from_physical_bytes_for(1500 * MIB, true).unwrap_err();
        assert_eq!(tiny.code, ErrorCode::InsufficientMemory);

        // 4 GB phone (~3700 MiB usable) keeps the standard 1024 MiB floor.
        let phone4 = MemoryPolicy::from_physical_bytes_for(3700 * MIB, true).unwrap();
        assert_eq!(phone4.min_heap_mib, 1024);
        assert_eq!(phone4.max_heap_mib, 2676);
    }

    #[test]
    fn heap_bounds_are_enforced() {
        let policy = MemoryPolicy::from_physical_bytes(16 * GIB).unwrap();
        assert!(policy.validate_heap(1023).is_err());
        assert!(policy.validate_heap(1024).is_ok());
        assert!(policy.validate_heap(policy.max_heap_mib).is_ok());
        assert!(policy.validate_heap(policy.max_heap_mib + 1).is_err());
        assert_eq!(MemoryPolicy::initial_heap_mib(4096), 512);
        assert_eq!(MemoryPolicy::initial_heap_mib(256), 256);
    }

    #[test]
    fn detected_memory_is_plausible() {
        // The CI and development hosts have well over 3 GiB.
        let policy = MemoryPolicy::detect().unwrap();
        assert!(policy.physical_mib > 1024);
    }

    #[test]
    fn resolution_bounds_are_inclusive() {
        let ok = |w, h| {
            validate_resolution(Resolution {
                width: w,
                height: h,
            })
            .is_ok()
        };
        assert!(ok(640, 480));
        assert!(ok(7680, 4320));
        assert!(!ok(639, 480));
        assert!(!ok(640, 479));
        assert!(!ok(7681, 720));
        assert!(!ok(1280, 4321));
        assert!(!ok(0, 0));
    }

    #[test]
    fn display_names_are_trimmed_and_bounded() {
        assert_eq!(validate_display_name("  My world  ").unwrap(), "My world");
        assert_eq!(
            validate_display_name(&"é".repeat(64))
                .unwrap()
                .chars()
                .count(),
            64
        );
        assert!(validate_display_name(&"é".repeat(65)).is_err());
        assert!(validate_display_name("   ").is_err());
        assert!(validate_display_name("a\nb").is_err());
        assert!(validate_display_name(&"a".repeat(1_000_000)).is_err());
        assert!(validate_display_name("pack\u{202e}gpj.exe").is_err());
        assert_eq!(validate_display_name("Мои\u{306}").unwrap(), "Мой");
        assert!(
            validate_display_name("../../etc").is_ok(),
            "names are not paths"
        );
    }
}
