//! Installation settings that follow "Shared for installations".
//!
//! Memory, window size and fullscreen of an installation are each either shared
//! or the installation's own. A shared one is written into the installation's own
//! fields whenever the shared settings change, so everything that reads an
//! installation (launch, its summary, crash help, reports) sees the value in
//! effect, and a launcher from before still plays it. The rule for which is
//! which is one: a value equal to the shared one is shared, any other is own.

use serde::{Deserialize, Serialize};

use crate::storage::models::{InstanceFile, Settings, SharedSettings};
use crate::validation::{self, MemoryPolicy};

/// One of the settings an installation can share.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum SharedSetting {
    Memory,
    Resolution,
    Fullscreen,
    /// "Open the console when the game starts".
    Console,
    /// Compatibility mode.
    Compat,
    /// The game's resolution on a phone, named as `SharedSettings` names it.
    #[serde(rename = "phoneResolution")]
    PhoneResolution,
}

/// The shared memory as an installation keeps it: chosen before each launch, or
/// this number within this computer's bounds.
fn shared_heap(settings: &Settings, memory: Option<&MemoryPolicy>) -> Option<u32> {
    settings.default_max_heap_mib.map(|mib| match memory {
        Some(memory) => mib.clamp(memory.min_heap_mib, memory.max_heap_mib),
        None => mib,
    })
}

fn shared_resolution(settings: &Settings) -> crate::storage::models::Resolution {
    validation::validate_resolution(settings.default_resolution).unwrap_or_default()
}

/// Which of the installation's values are the shared ones now.
pub fn matching(
    instance: &InstanceFile,
    settings: &Settings,
    memory: Option<&MemoryPolicy>,
) -> SharedSettings {
    SharedSettings {
        memory: match shared_heap(settings, memory) {
            None => instance.memory_auto,
            Some(mib) => !instance.memory_auto && instance.max_heap_mib == mib,
        },
        resolution: instance.resolution == shared_resolution(settings),
        fullscreen: instance.fullscreen == settings.default_fullscreen,
        console: instance.open_console == settings.default_open_console,
        compat: instance.compat.on == shared_compat(settings),
        phone_resolution: instance.phone_resolution == settings.default_phone_resolution,
    }
}

/// The shared compatibility mode: never on where the computer cannot take it.
fn shared_compat(settings: &Settings) -> bool {
    settings.default_compat && crate::compat::OFFERED
}

/// Writes the shared values into the settings the installation shares. True when
/// anything changed.
pub fn follow(
    instance: &mut InstanceFile,
    settings: &Settings,
    memory: Option<&MemoryPolicy>,
) -> bool {
    let before = instance.clone();
    let shared = instance.shared.unwrap_or_default();
    if shared.memory {
        match shared_heap(settings, memory) {
            // The number stays for when the player sets it again.
            None => instance.memory_auto = true,
            Some(mib) => {
                instance.memory_auto = false;
                instance.max_heap_mib = mib;
            }
        }
    }
    if shared.resolution {
        instance.resolution = shared_resolution(settings);
    }
    if shared.fullscreen {
        instance.fullscreen = settings.default_fullscreen;
    }
    if shared.console {
        instance.open_console = settings.default_open_console;
    }
    // The driver LLVMpipe stays while the mode stays on.
    if shared.compat && instance.compat.on != shared_compat(settings) {
        instance.compat = if shared_compat(settings) {
            crate::compat::Record::shared_on()
        } else {
            crate::compat::Record::default()
        };
    }
    if shared.phone_resolution {
        instance.phone_resolution = settings.default_phone_resolution;
    }
    *instance != before
}

/// After the player saved the installation's settings: each value equal to the
/// shared one is shared again, any other is own.
pub fn settle(instance: &mut InstanceFile, settings: &Settings, memory: Option<&MemoryPolicy>) {
    instance.shared = Some(matching(instance, settings, memory));
}

/// At load: a file from before keeps every value it had, and only those equal
/// to the shared ones become shared; then shared values are brought up to date (the
/// computer's memory may have changed). True when the file should be written.
pub fn settle_at_load(
    instance: &mut InstanceFile,
    settings: &Settings,
    memory: Option<&MemoryPolicy>,
) -> bool {
    let migrated = instance.shared.is_none();
    if migrated {
        settle(instance, settings, memory);
    }
    follow(instance, settings, memory) || migrated
}

/// "Make shared": the setting follows the shared one from now on. True when the
/// installation changed.
pub fn make_shared(
    instance: &mut InstanceFile,
    which: SharedSetting,
    settings: &Settings,
    memory: Option<&MemoryPolicy>,
) -> bool {
    let before = instance.clone();
    let mut shared = instance.shared.unwrap_or_default();
    match which {
        SharedSetting::Memory => shared.memory = true,
        SharedSetting::Resolution => shared.resolution = true,
        SharedSetting::Fullscreen => shared.fullscreen = true,
        SharedSetting::Console => shared.console = true,
        SharedSetting::Compat => shared.compat = true,
        SharedSetting::PhoneResolution => shared.phone_resolution = true,
    }
    instance.shared = Some(shared);
    follow(instance, settings, memory);
    *instance != before
}

/// The launcher set this installation's memory itself (RTX Remix, a pack's launch fix):
/// it keeps that amount as its own and no longer follows the shared memory.
pub fn own_memory(instance: &mut InstanceFile, heap_mib: u32) {
    instance.max_heap_mib = heap_mib;
    instance.memory_auto = false;
    if let Some(shared) = instance.shared.as_mut() {
        shared.memory = false;
    }
}

/// Whether the installation keeps its own value of `which`.
pub fn is_own(instance: &InstanceFile, which: SharedSetting) -> bool {
    let shared = instance.shared.unwrap_or_default();
    !match which {
        SharedSetting::Memory => shared.memory,
        SharedSetting::Resolution => shared.resolution,
        SharedSetting::Fullscreen => shared.fullscreen,
        SharedSetting::Console => shared.console,
        SharedSetting::Compat => shared.compat,
        SharedSetting::PhoneResolution => shared.phone_resolution,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::storage::models::Resolution;

    fn policy() -> MemoryPolicy {
        MemoryPolicy::from_physical_bytes(16384 * 1024 * 1024).unwrap()
    }

    fn instance() -> InstanceFile {
        let mut i: InstanceFile = serde_json::from_value(serde_json::json!({
            "schemaVersion": 1,
            "id": crate::storage::paths::InstanceId::generate(),
            "displayName": "A",
            "versionId": "1.21.1",
            "manifestSha1": null,
            "createdAt": "2026-11-14T00:00:00Z",
            "maxHeapMib": 4096,
            "resolution": {"width": 1280, "height": 720}
        }))
        .unwrap();
        i.memory_auto = true;
        i
    }

    #[test]
    fn a_file_from_before_keeps_every_value_and_shares_the_equal_ones() {
        let settings = Settings::default();
        let mut i = instance();
        i.resolution = Resolution {
            width: 1600,
            height: 900,
        };
        let before = i.clone();
        assert!(settle_at_load(&mut i, &settings, Some(&policy())));
        assert_eq!(
            i.shared,
            Some(SharedSettings {
                memory: true,
                resolution: false,
                fullscreen: true,
                console: true,
                compat: true,
                phone_resolution: true,
            })
        );
        assert_eq!(
            (i.max_heap_mib, i.memory_auto, i.resolution, i.fullscreen),
            (
                before.max_heap_mib,
                before.memory_auto,
                before.resolution,
                before.fullscreen
            )
        );
        // Settled once: the next load writes nothing.
        assert!(!settle_at_load(&mut i, &settings, Some(&policy())));
    }

    #[test]
    fn memory_auto_against_a_shared_number_stays_own_and_a_number_against_auto_too() {
        let mut settings = Settings {
            default_max_heap_mib: Some(6144),
            ..Settings::default()
        };
        let mut i = instance();
        settle_at_load(&mut i, &settings, Some(&policy()));
        assert!(
            !i.shared.unwrap().memory,
            "auto under a shared 6 GiB is own"
        );
        assert!(i.memory_auto);

        settings.default_max_heap_mib = None;
        let mut i = instance();
        i.memory_auto = false;
        settle_at_load(&mut i, &settings, Some(&policy()));
        assert!(!i.shared.unwrap().memory, "4 GiB under shared auto is own");
        assert_eq!(i.max_heap_mib, 4096);

        settings.default_max_heap_mib = Some(4096);
        let mut i = instance();
        i.memory_auto = false;
        settle_at_load(&mut i, &settings, Some(&policy()));
        assert!(i.shared.unwrap().memory, "the same number is shared");
    }

    #[test]
    fn a_change_of_the_shared_settings_reaches_shared_values_only() {
        let mut settings = Settings::default();
        let mut shared = instance();
        settle_at_load(&mut shared, &settings, Some(&policy()));
        let mut own = instance();
        own.resolution = Resolution {
            width: 1600,
            height: 900,
        };
        own.fullscreen = true;
        own.memory_auto = false;
        settle_at_load(&mut own, &settings, Some(&policy()));

        settings.default_max_heap_mib = Some(6144);
        settings.default_resolution = Resolution {
            width: 1920,
            height: 1080,
        };
        settings.default_fullscreen = true;
        assert!(follow(&mut shared, &settings, Some(&policy())));
        assert_eq!((shared.memory_auto, shared.max_heap_mib), (false, 6144));
        assert_eq!(shared.resolution.width, 1920);
        assert!(shared.fullscreen);

        // `own` keeps memory and window; its fullscreen is now equal but was own.
        assert!(!follow(&mut own, &settings, Some(&policy())));
        assert_eq!(own.max_heap_mib, 4096);
        assert_eq!(own.resolution.width, 1600);
    }

    #[test]
    fn a_shared_number_above_this_computer_is_clamped() {
        let settings = Settings {
            default_max_heap_mib: Some(64 * 1024),
            ..Settings::default()
        };
        let small = MemoryPolicy::from_physical_bytes(8192 * 1024 * 1024).unwrap();
        let mut i = instance();
        i.shared = Some(SharedSettings::ALL);
        follow(&mut i, &settings, Some(&small));
        assert_eq!(i.max_heap_mib, small.max_heap_mib);
        // And it still reads as shared there.
        assert!(matching(&i, &settings, Some(&small)).memory);
    }

    #[test]
    fn saving_the_shared_value_makes_it_shared_again() {
        let settings = Settings::default();
        let mut i = instance();
        i.resolution = Resolution {
            width: 1600,
            height: 900,
        };
        settle(&mut i, &settings, Some(&policy()));
        assert!(is_own(&i, SharedSetting::Resolution));
        i.resolution = settings.default_resolution;
        settle(&mut i, &settings, Some(&policy()));
        assert!(!is_own(&i, SharedSetting::Resolution));
    }

    #[test]
    fn make_shared_takes_the_shared_value() {
        let settings = Settings::default();
        let mut i = instance();
        i.fullscreen = true;
        settle(&mut i, &settings, Some(&policy()));
        assert!(is_own(&i, SharedSetting::Fullscreen));
        assert!(make_shared(
            &mut i,
            SharedSetting::Fullscreen,
            &settings,
            Some(&policy())
        ));
        assert!(!i.fullscreen);
        assert!(!is_own(&i, SharedSetting::Fullscreen));
        assert!(!make_shared(
            &mut i,
            SharedSetting::Fullscreen,
            &settings,
            Some(&policy())
        ));
    }

    /// "Open the console when the game starts" follows the shared setting, and a
    /// file from before it reads as shared, as its value was the shared one, off.
    #[test]
    fn the_console_setting_follows_the_shared_one() {
        let shared: SharedSettings =
            serde_json::from_str(r#"{"memory":true,"resolution":false,"fullscreen":true}"#)
                .unwrap();
        assert!(shared.console);
        let mut settings = Settings::default();
        let mut i = instance();
        i.shared = Some(SharedSettings::ALL);
        settings.default_open_console = true;
        assert!(follow(&mut i, &settings, Some(&policy())));
        assert!(i.open_console);
        // Turned off for this installation only: its own value from now on.
        i.open_console = false;
        settle(&mut i, &settings, Some(&policy()));
        assert!(is_own(&i, SharedSetting::Console));
        settings.default_open_console = false;
        assert!(!follow(&mut i, &settings, Some(&policy())));
        settings.default_open_console = true;
        assert!(!follow(&mut i, &settings, Some(&policy())));
        assert!(!i.open_console);
        assert!(make_shared(
            &mut i,
            SharedSetting::Console,
            &settings,
            Some(&policy())
        ));
        assert!(i.open_console);
    }

    #[test]
    fn junk_in_the_file_is_settled_again_and_the_installation_stays() {
        for junk in [
            serde_json::json!({"memory": "yes"}),
            serde_json::json!([true, true, true]),
            serde_json::json!("all"),
            serde_json::json!(null),
            serde_json::json!({"memory": -1, "resolution": {}}),
        ] {
            let mut v = serde_json::to_value(instance()).unwrap();
            v["shared"] = junk;
            let i: InstanceFile = serde_json::from_value(v).unwrap();
            assert_eq!(i.shared, None);
        }
        let mut v = serde_json::to_value(instance()).unwrap();
        v["shared"] = serde_json::json!({"memory": true, "extra": 1});
        let i: InstanceFile = serde_json::from_value(v).unwrap();
        assert_eq!(
            i.shared,
            Some(SharedSettings {
                memory: true,
                resolution: false,
                fullscreen: false,
                console: true,
                // A file from before follows the shared mode, off like it was.
                compat: true,
                // And one from before the shared resolution, "auto" like it was.
                phone_resolution: true,
            })
        );
    }

    #[test]
    fn the_shared_compatibility_mode_reaches_shared_installations_only() {
        use crate::compat::{Driver, Record};
        let mut settings = Settings::default();
        let mut follows = instance();
        let mut own = instance();
        settle_at_load(&mut follows, &settings, Some(&policy()));
        own.compat = Record::turned_off();
        settle(&mut own, &settings, Some(&policy()));
        assert!(
            !is_own(&own, SharedSetting::Compat),
            "off like the shared one"
        );
        // The player's own "on" against the shared "off".
        own.compat = Record::turned_on();
        settle(&mut own, &settings, Some(&policy()));
        assert!(is_own(&own, SharedSetting::Compat));
        settings.default_compat = true;
        let mut both = [follows.clone(), own.clone()];
        for i in &mut both {
            follow(i, &settings, Some(&policy()));
        }
        assert_eq!(both[0].compat.on, crate::compat::OFFERED);
        assert_eq!(both[1].compat, Record::turned_on());
        // LLVMpipe after a failed Direct3D 12 stays while the shared mode stays on.
        if crate::compat::OFFERED {
            both[0].compat.driver = Driver::Software;
            assert!(!follow(&mut both[0], &settings, Some(&policy())));
            assert_eq!(both[0].compat.driver, Driver::Software);
        }
        settings.default_compat = false;
        assert_eq!(
            follow(&mut both[0], &settings, Some(&policy())),
            crate::compat::OFFERED
        );
        assert_eq!(both[0].compat, Record::default());
        // "Make shared" takes the shared value.
        assert!(make_shared(
            &mut both[1],
            SharedSetting::Compat,
            &settings,
            Some(&policy())
        ));
        assert_eq!(both[1].compat, Record::default());
        assert!(!is_own(&both[1], SharedSetting::Compat));
    }

    #[test]
    fn the_shared_phone_resolution_reaches_shared_installations_only() {
        use crate::phone_resolution::PhoneResolution;
        let mut settings = Settings::default();
        let mut follows = instance();
        let mut own = instance();
        settle_at_load(&mut follows, &settings, Some(&policy()));
        assert!(!is_own(&follows, SharedSetting::PhoneResolution));
        own.phone_resolution = PhoneResolution::Percent(75);
        settle(&mut own, &settings, Some(&policy()));
        assert!(is_own(&own, SharedSetting::PhoneResolution));
        settings.default_phone_resolution = PhoneResolution::Percent(60);
        assert!(follow(&mut follows, &settings, Some(&policy())));
        assert!(!follow(&mut own, &settings, Some(&policy())));
        assert_eq!(follows.phone_resolution, PhoneResolution::Percent(60));
        assert_eq!(own.phone_resolution, PhoneResolution::Percent(75));
        // "Make shared" takes the shared value.
        assert!(make_shared(
            &mut own,
            SharedSetting::PhoneResolution,
            &settings,
            Some(&policy())
        ));
        assert_eq!(own.phone_resolution, PhoneResolution::Percent(60));
        assert!(!is_own(&own, SharedSetting::PhoneResolution));
        // The interface's name for it is the shared settings' own.
        assert_eq!(
            serde_json::to_value(SharedSetting::PhoneResolution).unwrap(),
            serde_json::json!("phoneResolution")
        );
        assert!(
            serde_json::to_value(SharedSettings::ALL)
                .unwrap()
                .get("phoneResolution")
                .is_some()
        );
    }
}
