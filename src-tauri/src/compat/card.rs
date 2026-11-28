//! The check before an installation's first game (stage 3): a Windows computer
//! whose every graphics adapter is one the launcher knows to lack the OpenGL the game
//! needs gets compatibility mode turned on (`By::Check`) before the game, rather
//! than an error after it.
//!
//! Only what Windows keeps about its display adapters in the registry is read: the
//! hardware id each driver was installed for, its section of the driver's INF file and,
//! for RTX Remix, the card's name and driver version.
//! Nothing is sent anywhere or written to the log but fixed words.

/// What an adapter cannot give the game.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub enum Lack {
    /// OpenGL 3.2, which Minecraft needs from 1.17: older Intel chips.
    Gl32,
    /// Any usable OpenGL: no driver of the card's maker, or a virtual machine's adapter
    /// without 3D.
    Any,
}

/// One display adapter as Windows keeps it.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Adapter {
    /// `MatchingDeviceId`, like `pci\ven_8086&dev_0126`.
    pub hardware: String,
    /// `InfSection`, like `MSBDA` for Windows' own basic display driver.
    pub section: String,
    /// `DriverDesc`, the card's name, like `NVIDIA GeForce RTX 5070 Laptop GPU`.
    pub name: String,
    /// `DriverVersion`, like `32.0.16.1692` (NVIDIA's 616.92).
    pub driver: String,
}

/// Intel chips whose Windows driver stops at OpenGL 3.1 or below: GMA 950 to
/// GMA 4500, the first HD Graphics (Ironlake) and HD 2000/3000 (Sandy Bridge). Intel
/// never released a newer driver for them.
const OLD_INTEL: &[&str] = &[
    // GMA 950, 3100, 3150
    "2772", "27a2", "27ae", "29b2", "29c2", "29d2", "a001", "a011",
    // GMA X3000, X3100, X3500
    "2972", "2982", "2992", "29a2", "2a02", "2a12", "2a13", // GMA 4500 family
    "2a42", "2e02", "2e12", "2e22", "2e32", "2e42", "2e92", // HD Graphics (Ironlake)
    "0042", "0046", // HD Graphics 2000 and 3000 (Sandy Bridge)
    "0102", "0106", "010a", "0112", "0116", "0122", "0126",
];

/// Virtual machines' adapters without 3D: VirtualBox, QEMU's standard VGA and QXL,
/// Cirrus.
const NO_3D_VENDORS: &[&str] = &["ven_80ee", "ven_1234", "ven_1b36", "ven_1013"];
/// Hyper-V's synthetic video, on its own bus.
const HYPER_V: &str = "vmbus\\{da0a7802-e377-4aac-8e77-0558eb1073f8}";

/// At most this many adapters are looked at; more is not a computer we know.
pub const MAX_ADAPTERS: usize = 16;
pub const MAX_VALUE_CHARS: usize = 200;

/// What one adapter lacks, when the launcher knows.
pub fn lack_of(adapter: &Adapter) -> Option<Lack> {
    let hardware = adapter.hardware.trim().to_ascii_lowercase();
    let section = adapter.section.trim().to_ascii_lowercase();
    if hardware.chars().count() > MAX_VALUE_CHARS || section.chars().count() > MAX_VALUE_CHARS {
        return None;
    }
    // "Microsoft Basic Display Adapter": no driver of the card's maker yet.
    if section == "msbda" || hardware == HYPER_V {
        return Some(Lack::Any);
    }
    let (vendor, device) = pci_ids(&hardware)?;
    if virtual_vendor(vendor) {
        return Some(Lack::Any);
    }
    (vendor == "8086" && device.is_some_and(|d| OLD_INTEL.contains(&d))).then_some(Lack::Gl32)
}

/// The vendor and device of a lowercase PCI hardware id (`pci\ven_8086&dev_0126`).
fn pci_ids(hardware: &str) -> Option<(&str, Option<&str>)> {
    let pci = hardware.strip_prefix("pci\\")?;
    let mut vendor = None;
    let mut device = None;
    for part in pci.split('&') {
        if let Some(v) = part.strip_prefix("ven_") {
            vendor = Some(v);
        } else if let Some(d) = part.strip_prefix("dev_") {
            device = Some(d);
        }
    }
    Some((vendor?, device))
}

/// Whether the PCI vendor (lowercase hex) is a virtual machine's adapter without 3D.
pub fn virtual_vendor(vendor: &str) -> bool {
    NO_3D_VENDORS
        .iter()
        .any(|v| v.strip_prefix("ven_") == Some(vendor))
}

/// Whether the adapter is a virtual machine's without 3D, by its hardware id.
pub fn virtual_adapter(adapter: &Adapter) -> bool {
    let hardware = adapter.hardware.trim().to_ascii_lowercase();
    hardware == HYPER_V || pci_ids(&hardware).is_some_and(|(vendor, _)| virtual_vendor(vendor))
}

/// Whether the adapter runs on Windows' own basic display driver.
pub fn basic(adapter: &Adapter) -> bool {
    adapter.section.trim().eq_ignore_ascii_case("msbda")
}

/// What the computer lacks when every adapter is one the launcher knows; `None` when
/// any adapter may be a good one, or there is none to look at. A leftover basic
/// adapter beside an old Intel chip lacks only OpenGL 3.2: the game takes the chip.
pub fn lack(adapters: &[Adapter]) -> Option<Lack> {
    if adapters.is_empty() || adapters.len() > MAX_ADAPTERS {
        return None;
    }
    adapters
        .iter()
        .map(lack_of)
        .collect::<Option<Vec<_>>>()?
        .into_iter()
        .min()
}

/// Whether the game version needs OpenGL 3.2: 1.17 and later (21w10a moved to the
/// core profile), the 26.x releases and weekly snapshots from 21w10a. Old alphas and
/// betas, and an id the launcher cannot read, do not.
pub fn needs_gl32(version_id: &str) -> bool {
    let id = version_id.trim();
    let mut parts = id.split(['.', '-', ' ', '_']);
    let first = parts.next().unwrap_or_default();
    if first == "1" {
        return parts
            .next()
            .and_then(|m| m.parse::<u32>().ok())
            .is_some_and(|minor| minor >= 17);
    }
    if !first.is_empty() && first.len() <= 3 && first.bytes().all(|b| b.is_ascii_digit()) {
        return first.parse::<u32>().is_ok_and(|year| year >= 25);
    }
    weekly(id).is_some_and(|week| week >= (21, 10))
}

fn weekly(id: &str) -> Option<(u32, u32)> {
    let (year, rest) = id.split_once('w')?;
    let week: String = rest.chars().take_while(char::is_ascii_digit).collect();
    if year.len() != 2 || week.len() != 2 || !year.bytes().all(|b| b.is_ascii_digit()) {
        return None;
    }
    Some((year.parse().ok()?, week.parse().ok()?))
}

/// Whether this game on this computer should start in the mode before its first game.
pub fn wants_mode(adapters: &[Adapter], version_id: &str) -> bool {
    match lack(adapters) {
        Some(Lack::Any) => true,
        Some(Lack::Gl32) => needs_gl32(version_id),
        None => false,
    }
}

/// The display adapters Windows keeps, from the display class of the registry.
#[cfg(windows)]
pub fn adapters() -> Vec<Adapter> {
    const CLASS: &str =
        r"SYSTEM\CurrentControlSet\Control\Class\{4d36e968-e325-11ce-bfc1-08002be10318}";
    let Ok(class) = windows_registry::LOCAL_MACHINE.open(CLASS) else {
        return Vec::new();
    };
    let Ok(keys) = class.keys() else {
        return Vec::new();
    };
    let mut out = Vec::new();
    // Adapters are 0000, 0001, …; "Properties" and the like are not.
    for name in keys
        .filter(|k| k.len() == 4 && k.bytes().all(|b| b.is_ascii_digit()))
        .take(MAX_ADAPTERS + 1)
    {
        let Ok(key) = class.open(&name) else {
            continue;
        };
        let hardware = key.get_string("MatchingDeviceId").unwrap_or_default();
        let section = key.get_string("InfSection").unwrap_or_default();
        if hardware.is_empty() && section.is_empty() {
            continue;
        }
        let bounded = |value: String| value.chars().take(MAX_VALUE_CHARS + 1).collect();
        out.push(Adapter {
            hardware,
            section,
            name: bounded(key.get_string("DriverDesc").unwrap_or_default()),
            driver: bounded(key.get_string("DriverVersion").unwrap_or_default()),
        });
    }
    out
}

/// Elsewhere the check never turns the mode on.
#[cfg(not(windows))]
pub fn adapters() -> Vec<Adapter> {
    Vec::new()
}

/// The PCI vendor (lowercase hex) of each display device Windows knows, with its own
/// driver or Windows' basic one: the class key of a basic adapter does not name the
/// card, the device's own key does.
#[cfg(windows)]
pub fn display_vendors() -> Vec<String> {
    const PCI: &str = r"SYSTEM\CurrentControlSet\Enum\PCI";
    const DISPLAY: &str = "{4d36e968-e325-11ce-bfc1-08002be10318}";
    const MAX_DEVICES: usize = 512;
    const MAX_INSTANCES: usize = 8;
    let Ok(pci) = windows_registry::LOCAL_MACHINE.open(PCI) else {
        return Vec::new();
    };
    let Ok(devices) = pci.keys() else {
        return Vec::new();
    };
    let mut out = Vec::new();
    for name in devices.take(MAX_DEVICES) {
        let id = format!("pci\\{}", name.to_ascii_lowercase());
        let Some((vendor, _)) = pci_ids(&id) else {
            continue;
        };
        if vendor.len() != 4 || !vendor.bytes().all(|b| b.is_ascii_hexdigit()) {
            continue;
        }
        let Ok(device) = pci.open(&name) else {
            continue;
        };
        let Ok(instances) = device.keys() else {
            continue;
        };
        let display = instances.take(MAX_INSTANCES).any(|instance| {
            device.open(&instance).is_ok_and(|key| {
                key.get_string("ClassGUID")
                    .is_ok_and(|class| class.eq_ignore_ascii_case(DISPLAY))
            })
        });
        if display {
            out.push(vendor.to_owned());
            if out.len() > MAX_ADAPTERS {
                break;
            }
        }
    }
    out
}

/// Elsewhere nothing is read.
#[cfg(not(windows))]
pub fn display_vendors() -> Vec<String> {
    Vec::new()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn adapter(hardware: &str, section: &str) -> Adapter {
        Adapter {
            hardware: hardware.to_owned(),
            section: section.to_owned(),
            ..Adapter::default()
        }
    }

    #[test]
    fn known_adapters_and_what_they_lack() {
        let basic = adapter("PCI\\CC_0300", "MSBDA");
        let hd3000 = adapter("PCI\\VEN_8086&DEV_0126", "iSNBM0");
        let gma = adapter("pci\\ven_8086&dev_2a42", "");
        let vbox = adapter("PCI\\VEN_80EE&DEV_BEEF", "VBoxWddm");
        let hyperv = adapter("VMBUS\\{DA0A7802-E377-4AAC-8E77-0558EB1073F8}", "SynthVid");
        let modern_intel = adapter("PCI\\VEN_8086&DEV_4680", "iADLD_w10_DS");
        let nvidia = adapter("PCI\\VEN_10DE&DEV_2684", "Section102");
        let vmware = adapter("PCI\\VEN_15AD&DEV_0405", "vm3d");
        assert_eq!(lack_of(&basic), Some(Lack::Any));
        assert_eq!(lack_of(&hd3000), Some(Lack::Gl32));
        assert_eq!(lack_of(&gma), Some(Lack::Gl32));
        assert_eq!(lack_of(&vbox), Some(Lack::Any));
        assert_eq!(lack_of(&hyperv), Some(Lack::Any));
        for good in [&modern_intel, &nvidia, &vmware] {
            assert_eq!(lack_of(good), None, "{good:?}");
        }
        // Junk is not known.
        for junk in [
            adapter("", ""),
            adapter("PCI\\VEN_8086", ""),
            adapter("PCI\\DEV_0126&VEN_10DE", ""),
            adapter("USB\\VEN_8086&DEV_0126", ""),
            adapter(&format!("PCI\\VEN_8086&DEV_0126{}", "x".repeat(300)), ""),
            adapter("PCI\\VEN_8086&DEV_01260", ""),
        ] {
            assert_eq!(lack_of(&junk), None, "{junk:?}");
        }
    }

    #[test]
    fn every_adapter_must_be_a_known_bad_one() {
        let basic = adapter("PCI\\CC_0300", "MSBDA");
        let hd3000 = adapter("PCI\\VEN_8086&DEV_0126", "");
        let nvidia = adapter("PCI\\VEN_10DE&DEV_2684", "");
        assert_eq!(lack(&[]), None);
        assert_eq!(lack(std::slice::from_ref(&basic)), Some(Lack::Any));
        assert_eq!(lack(&[basic.clone(), hd3000.clone()]), Some(Lack::Gl32));
        // A laptop's NVIDIA beside the old chip, or a leftover basic entry: no check.
        assert_eq!(lack(&[hd3000.clone(), nvidia.clone()]), None);
        assert_eq!(lack(&[basic.clone(), nvidia]), None);
        let many = vec![basic; MAX_ADAPTERS + 1];
        assert_eq!(lack(&many), None);
    }

    #[test]
    fn opengl_3_2_from_1_17() {
        for new in [
            "1.17",
            "1.17.1",
            "1.21.10",
            "1.17-pre1",
            "21w10a",
            "24w14a",
            "26.1",
            "26.2-snapshot-1",
            "25.4",
        ] {
            assert!(needs_gl32(new), "{new}");
        }
        for old in [
            "1.16.5",
            "1.8.9",
            "1.7.10",
            "21w08b",
            "20w49a",
            "b1.7.3",
            "a1.2.6",
            "rd-132211",
            "c0.30_01c",
            "",
            "1",
            "inf-20100618",
            "ww10a",
            "1x.17",
            "999999999999.1",
        ] {
            assert!(!needs_gl32(old), "{old}");
        }
    }

    #[test]
    fn the_check_turns_it_on_only_where_the_game_cannot_run() {
        let basic = adapter("PCI\\CC_0300", "MSBDA");
        let hd3000 = adapter("PCI\\VEN_8086&DEV_0126", "");
        assert!(wants_mode(std::slice::from_ref(&basic), "1.8.9"));
        assert!(wants_mode(std::slice::from_ref(&hd3000), "1.21.1"));
        assert!(!wants_mode(std::slice::from_ref(&hd3000), "1.16.5"));
        assert!(!wants_mode(&[], "1.21.1"));
    }
}
