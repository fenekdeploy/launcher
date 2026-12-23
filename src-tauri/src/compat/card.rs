//! The check before an installation's first game (stage 3): a Windows computer
//! whose every graphics adapter is one the launcher knows to lack the OpenGL the game
//! needs gets compatibility mode turned on (`By::Check`) before the game, rather
//! than an error after it. The cards it knows, of every maker, come from the server
//! (`shared/graphics-cards.json`), so a newly found one needs no launcher update.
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

/// The cards the launcher knows, from the server (`graphics-cards`) or its
/// built-in copy: `shared/graphics-cards.json`.
const BUILT_IN: &str = include_str!("../../../shared/graphics-cards.json");
/// Bounds of the list: entries, devices or ranges in one, a name's characters.
const MAX_CARDS: usize = 64;
const MAX_DEVICES: usize = 400;
const MAX_NAME_CHARS: usize = 120;

/// One kind of card the list names.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Card {
    /// The PCI vendor, lowercase hex, or none for an exact hardware id.
    vendor: Option<String>,
    /// Its devices, lowercase hex; empty: every device of the vendor.
    devices: Vec<String>,
    /// An exact hardware id, lowercase, such as Hyper-V's.
    hardware: Option<String>,
    lacks: Lack,
    /// A virtual machine's adapter: no maker's driver to install.
    virtual_: bool,
}

impl Card {
    fn matches(&self, hardware: &str, ids: Option<(&str, Option<&str>)>) -> bool {
        if let Some(exact) = &self.hardware {
            return hardware == exact;
        }
        let Some((vendor, device)) = ids else {
            return false;
        };
        self.vendor.as_deref() == Some(vendor)
            && (self.devices.is_empty()
                || device.is_some_and(|d| self.devices.iter().any(|x| x == d)))
    }
}

/// The cards in use: the signed list when it holds and passes, else the built-in one.
pub fn cards() -> Vec<Card> {
    crate::signed_data::current(crate::signed_data::GRAPHICS_CARDS)
        .and_then(|data| cards_in(&data))
        .or_else(|| cards_in(&serde_json::from_str(BUILT_IN).ok()?))
        .unwrap_or_default()
}

fn hex4(text: &str) -> bool {
    text.len() == 4 && text.bytes().all(|b| matches!(b, b'0'..=b'9' | b'a'..=b'f'))
}

/// The list's cards, or `None` when anything in it is junk: an unknown field, a vendor
/// or device that is not four lowercase hex digits, an entry with both or neither of a
/// vendor and a hardware id, an unknown lack, too many.
pub(crate) fn cards_in(data: &serde_json::Value) -> Option<Vec<Card>> {
    let object = data.as_object()?;
    if object.keys().any(|k| k != "about" && k != "cards")
        || object.get("about").is_some_and(|a| !a.is_string())
    {
        return None;
    }
    let list = object.get("cards")?.as_array()?;
    if list.len() > MAX_CARDS {
        return None;
    }
    let mut out = Vec::with_capacity(list.len());
    for entry in list {
        let entry = entry.as_object()?;
        if entry.keys().any(|k| {
            !matches!(
                k.as_str(),
                "name" | "vendor" | "devices" | "hardware" | "lacks" | "virtual"
            )
        }) {
            return None;
        }
        let name = entry.get("name")?.as_str()?;
        if name.is_empty() || name.chars().count() > MAX_NAME_CHARS {
            return None;
        }
        let vendor = match entry.get("vendor") {
            None => None,
            Some(v) => Some(v.as_str().filter(|v| hex4(v))?.to_owned()),
        };
        let hardware = match entry.get("hardware") {
            None => None,
            Some(h) => {
                let h = h.as_str()?;
                if h.is_empty()
                    || h.chars().count() > MAX_VALUE_CHARS
                    || h != h.to_ascii_lowercase()
                {
                    return None;
                }
                Some(h.to_owned())
            }
        };
        if vendor.is_some() == hardware.is_some() {
            return None;
        }
        let devices = match entry.get("devices") {
            None => Vec::new(),
            Some(d) => {
                let d = d.as_array()?;
                if d.is_empty() || d.len() > MAX_DEVICES || vendor.is_none() {
                    return None;
                }
                d.iter()
                    .map(|x| x.as_str().filter(|x| hex4(x)).map(str::to_owned))
                    .collect::<Option<Vec<_>>>()?
            }
        };
        let lacks = match entry.get("lacks")?.as_str()? {
            "gl32" => Lack::Gl32,
            "any" => Lack::Any,
            _ => return None,
        };
        let virtual_ = match entry.get("virtual") {
            None => false,
            Some(v) => v.as_bool()?,
        };
        out.push(Card {
            vendor,
            devices,
            hardware,
            lacks,
            virtual_,
        });
    }
    Some(out)
}

/// At most this many adapters are looked at; more is not a computer we know.
pub const MAX_ADAPTERS: usize = 16;
pub const MAX_VALUE_CHARS: usize = 200;

/// What one adapter lacks, when the launcher knows.
pub fn lack_of(adapter: &Adapter) -> Option<Lack> {
    lack_in(adapter, &cards())
}

fn lack_in(adapter: &Adapter, cards: &[Card]) -> Option<Lack> {
    let hardware = adapter.hardware.trim().to_ascii_lowercase();
    let section = adapter.section.trim().to_ascii_lowercase();
    if hardware.chars().count() > MAX_VALUE_CHARS || section.chars().count() > MAX_VALUE_CHARS {
        return None;
    }
    // "Microsoft Basic Display Adapter": no driver of the card's maker yet.
    if section == "msbda" {
        return Some(Lack::Any);
    }
    let ids = pci_ids(&hardware);
    cards
        .iter()
        .find(|c| c.matches(&hardware, ids))
        .map(|c| c.lacks)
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

/// The PCI vendor (lowercase hex) of the adapter, by its hardware id.
pub fn vendor_of(adapter: &Adapter) -> Option<String> {
    let hardware = adapter.hardware.trim().to_ascii_lowercase();
    pci_ids(&hardware).map(|(vendor, _)| vendor.to_owned())
}

/// Whether the PCI vendor (lowercase hex) is a virtual machine's adapter without 3D.
pub fn virtual_vendor(vendor: &str) -> bool {
    cards()
        .iter()
        .any(|c| c.virtual_ && c.devices.is_empty() && c.vendor.as_deref() == Some(vendor))
}

/// Whether the adapter is a virtual machine's without 3D, by its hardware id.
pub fn virtual_adapter(adapter: &Adapter) -> bool {
    let hardware = adapter.hardware.trim().to_ascii_lowercase();
    let ids = pci_ids(&hardware);
    cards()
        .iter()
        .any(|c| c.virtual_ && c.matches(&hardware, ids))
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
    let cards = cards();
    adapters
        .iter()
        .map(|a| lack_in(a, &cards))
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
    fn the_list_names_every_maker_and_refuses_junk() {
        let built_in: serde_json::Value = serde_json::from_str(BUILT_IN).unwrap();
        assert!(cards_in(&built_in).is_some_and(|c| !c.is_empty()));
        let gl32 = Some(Lack::Gl32);
        assert_eq!(lack_of(&adapter("PCI\\VEN_10DE&DEV_0391", "")), gl32); // GeForce 7600 GT
        assert_eq!(lack_of(&adapter("PCI\\VEN_1002&DEV_7240", "")), gl32); // Radeon X1950 XTX
        assert_eq!(lack_of(&adapter("PCI\\VEN_8086&DEV_0BE1", "")), gl32); // GMA 3600
        assert_eq!(
            lack_of(&adapter("PCI\\VEN_1A03&DEV_2000", "")),
            Some(Lack::Any)
        );
        for good in [
            "PCI\\VEN_1002&DEV_9480", // Mobility Radeon HD 4650: OpenGL 3.3
            "PCI\\VEN_10DE&DEV_0191", // GeForce 8800: OpenGL 3.3
            "PCI\\VEN_8086&DEV_0162", // HD 4000: OpenGL 4.0
        ] {
            assert_eq!(lack_of(&adapter(good, "")), None, "{good}");
        }
        assert!(virtual_vendor("80ee") && virtual_vendor("1b36"));
        assert!(!virtual_vendor("8086") && !virtual_vendor("1a03"));
        let card = |entry: serde_json::Value| cards_in(&serde_json::json!({ "cards": [entry] }));
        assert!(
            card(serde_json::json!({"name": "A", "vendor": "8086", "lacks": "gl32"})).is_some()
        );
        for junk in [
            serde_json::json!({"name": "A", "vendor": "8086", "lacks": "gl31"}),
            serde_json::json!({"name": "A", "vendor": "80860", "lacks": "any"}),
            serde_json::json!({"name": "A", "vendor": "VEN_8086", "lacks": "any"}),
            serde_json::json!({"name": "A", "vendor": "8086", "devices": ["0126x"], "lacks": "any"}),
            serde_json::json!({"name": "A", "vendor": "8086", "devices": [], "lacks": "any"}),
            serde_json::json!({"name": "A", "lacks": "any"}),
            serde_json::json!({"name": "A", "vendor": "8086", "hardware": "x", "lacks": "any"}),
            serde_json::json!({"name": "A", "hardware": "VMBUS\\X", "lacks": "any"}),
            serde_json::json!({"name": "A", "hardware": "x", "devices": ["0126"], "lacks": "any"}),
            serde_json::json!({"name": "", "vendor": "8086", "lacks": "any"}),
            serde_json::json!({"name": "A", "vendor": "8086", "lacks": "any", "virtual": "yes"}),
            serde_json::json!({"name": "A", "vendor": "8086", "lacks": "any", "page": "x"}),
        ] {
            assert!(card(junk.clone()).is_none(), "{junk}");
        }
        let many: Vec<_> = (0..=MAX_CARDS)
            .map(|_| serde_json::json!({"name": "A", "vendor": "8086", "lacks": "any"}))
            .collect();
        assert!(cards_in(&serde_json::json!({ "cards": many })).is_none());
        assert!(cards_in(&serde_json::json!({ "cards": [], "more": 1 })).is_none());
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
