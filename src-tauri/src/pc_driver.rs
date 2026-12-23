//! Which graphics driver versions a computer's games ran and crashed on, for the
//! anonymous counts: `pc_driver:<maker>/<version>/<outcome>`. The maker is a word
//! of a fixed list; the version is Windows' own `DriverVersion` of the card (digits and
//! dots, as `31.0.101.2125`), the same on every computer with that driver; the outcome is
//! `run` when a game started and `crash` when it crashed inside that maker's driver. The
//! service compares the two per version, and the versions the game crashes on far more
//! often become candidates for the list of known bad drivers.
//!
//! Windows only: elsewhere the driver comes with the system.

use crate::compat::card::{self, Adapter};

/// Who made the card, by its PCI vendor; `other` for any other maker.
pub const MAKERS: [&str; 4] = ["intel", "amd", "nvidia", "other"];
/// A game started on the driver, or crashed inside it.
pub const OUTCOMES: [&str; 2] = ["run", "crash"];
/// Each key at most this many times a day.
pub const MAX_A_DAY: u32 = 20;
/// The longest version kept: four parts of at most five digits.
const MAX_VERSION: usize = 23;

/// The maker word of a PCI vendor (lowercase hex).
pub(crate) fn maker(vendor: &str) -> &'static str {
    match vendor {
        "8086" => MAKERS[0],
        // ATI's id, and AMD's own on its newer processors' graphics.
        "1002" | "1022" => MAKERS[1],
        "10de" => MAKERS[2],
        _ => MAKERS[3],
    }
}

/// A driver version as Windows writes it: two to four parts of one to five digits.
pub fn version_fine(version: &str) -> bool {
    let parts: Vec<&str> = version.split('.').collect();
    version.len() <= MAX_VERSION
        && (2..=4).contains(&parts.len())
        && parts
            .iter()
            .all(|p| (1..=5).contains(&p.len()) && p.bytes().all(|b| b.is_ascii_digit()))
}

/// Whether `word` (after `pc_driver:`) is one this module makes.
pub fn fine(word: &str) -> bool {
    let mut parts = word.split('/');
    let (Some(maker), Some(version), Some(outcome), None) =
        (parts.next(), parts.next(), parts.next(), parts.next())
    else {
        return false;
    };
    MAKERS.contains(&maker) && version_fine(version) && OUTCOMES.contains(&outcome)
}

/// The words of these adapters: every card's driver for a game that started (`crashed`
/// none), or only the drivers of the maker a game crashed inside (`crashed`, the crash
/// analyser's vendor word). Windows' basic driver, virtual adapters and versions of
/// another shape are left out; each word once.
pub fn words(adapters: &[Adapter], crashed: Option<&str>) -> Vec<String> {
    let outcome = if crashed.is_some() {
        OUTCOMES[1]
    } else {
        OUTCOMES[0]
    };
    let mut out: Vec<String> = Vec::new();
    for adapter in adapters.iter().take(card::MAX_ADAPTERS) {
        if card::basic(adapter) || card::virtual_adapter(adapter) {
            continue;
        }
        let Some(vendor) = card::vendor_of(adapter) else {
            continue;
        };
        let maker = maker(&vendor);
        let version = adapter.driver.trim();
        if crashed.is_some_and(|c| c != maker) || !version_fine(version) {
            continue;
        }
        let word = format!("{maker}/{version}/{outcome}");
        if !out.contains(&word) {
            out.push(word);
        }
    }
    out
}

/// This computer's words; none outside Windows. A crash names its maker only when the
/// analyser knew it (`intel`, `amd`, `nvidia`).
pub fn here(crashed: Option<&str>) -> Vec<String> {
    if !cfg!(windows) {
        return Vec::new();
    }
    if crashed.is_some_and(|c| !MAKERS[..3].contains(&c)) {
        return Vec::new();
    }
    words(&card::adapters(), crashed)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn adapter(hardware: &str, section: &str, driver: &str) -> Adapter {
        Adapter {
            hardware: hardware.to_owned(),
            section: section.to_owned(),
            name: String::new(),
            driver: driver.to_owned(),
        }
    }

    #[test]
    fn a_laptop_counts_both_drivers_and_a_crash_only_its_makers() {
        let laptop = [
            adapter(r"PCI\VEN_8086&DEV_3EA0", "iCFLiG", "31.0.101.2125"),
            adapter(r"pci\ven_10de&dev_1f91", "Section026", "32.0.15.6094"),
            adapter(r"pci\ven_10de&dev_1f91", "Section026", "32.0.15.6094"),
        ];
        assert_eq!(
            words(&laptop, None),
            ["intel/31.0.101.2125/run", "nvidia/32.0.15.6094/run"]
        );
        assert_eq!(words(&laptop, Some("intel")), ["intel/31.0.101.2125/crash"]);
        assert!(words(&laptop, Some("amd")).is_empty());
        for word in words(&laptop, None) {
            assert!(fine(&word), "{word}");
        }
    }

    #[test]
    fn the_basic_driver_a_virtual_card_and_junk_are_left_out() {
        let odd = [
            adapter(r"pci\ven_8086&dev_0126", "MSBDA", "10.0.19041.1"),
            adapter(r"pci\ven_80ee&dev_beef", "VBoxVideo", "7.0.10.0"),
            adapter(
                r"pci\ven_1002&dev_73bf",
                "ati2mtag",
                "31.0.21921.1000; rm -rf",
            ),
            adapter(r"pci\ven_1002&dev_73bf", "ati2mtag", "1.2.3.4.5"),
            adapter(r"pci\ven_1002&dev_73bf", "ati2mtag", "123456.1"),
            adapter(r"root\basicdisplay", "", "10.0.1.1"),
            adapter(r"pci\ven_1a03&dev_2000", "ast", "1.13.0.1"),
        ];
        assert_eq!(words(&odd, None), ["other/1.13.0.1/run"]);
    }

    #[test]
    fn only_the_launchers_shape_is_fine() {
        assert!(fine("amd/31.0.21921.1000/crash"));
        for junk in [
            "amd/31.0.21921.1000",
            "amd/31.0.21921.1000/crash/x",
            "matrox/1.2/run",
            "intel/31.0.101.2125/hang",
            "intel/31.0.101.a/run",
            "intel/31/run",
            "intel//run",
        ] {
            assert!(!fine(junk), "{junk}");
        }
    }
}
