//! "Install the driver" in Smooth play: a Windows computer whose graphics card
//! runs on Windows' own basic display driver draws the game with the processor, in
//! compatibility mode, 2 to 5 times slower than with the card's own driver. The card's
//! maker is read from what Windows keeps about the device (its PCI vendor), the maker's
//! own page for its free driver opens, or Windows Update's optional updates when the
//! maker is not one the launcher knows. The launcher downloads and installs nothing.
//!
//! The pages come with the signed Smooth play plan (`shared/smooth-plan.json`,
//! `drivers`), each only on its maker's own host, which the launcher keeps here.

use serde::Serialize;

use super::card::{self, Adapter, Lack};

/// A graphics card maker with a driver page.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Serialize)]
#[serde(rename_all = "lowercase")]
pub enum Maker {
    Intel,
    Amd,
    Nvidia,
}

impl Maker {
    pub const ALL: [Self; 3] = [Self::Intel, Self::Amd, Self::Nvidia];

    pub fn as_str(self) -> &'static str {
        match self {
            Self::Intel => "intel",
            Self::Amd => "amd",
            Self::Nvidia => "nvidia",
        }
    }

    /// The only host the maker's page may be on: a signed plan cannot point elsewhere.
    pub fn host(self) -> &'static str {
        match self {
            Self::Intel => "www.intel.com",
            Self::Amd => "www.amd.com",
            Self::Nvidia => "www.nvidia.com",
        }
    }

    /// The maker of a PCI vendor id (lowercase hex, as in `ven_8086`).
    fn of_vendor(vendor: &str) -> Option<Self> {
        match vendor {
            "8086" => Some(Self::Intel),
            // ATI's id, and AMD's own on its newer processors' graphics.
            "1002" | "1022" => Some(Self::Amd),
            "10de" => Some(Self::Nvidia),
            _ => None,
        }
    }
}

/// What the card shows about the driver.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Offer {
    /// A driver can be installed; false for a card whose maker never released one with
    /// the OpenGL the game needs (old Intel chips).
    pub install: bool,
    /// Whose page opens; none: Windows Update.
    pub maker: Option<Maker>,
}

/// Where Windows Update shows the drivers it has for this computer.
pub const WINDOWS_UPDATE: &str = "ms-settings:windowsupdate-optionalupdates";

/// The offer for a computer with these display adapters and display devices (the PCI
/// vendor of each, lowercase hex): an install when a card runs on Windows' basic driver,
/// with its maker when every device has the same known one; "none newer" for an old
/// Intel chip; nothing when a card works, or for a virtual machine.
pub fn offer(adapters: &[Adapter], vendors: &[String]) -> Option<Offer> {
    let lack = card::lack(adapters)?;
    if vendors.len() > card::MAX_ADAPTERS
        || vendors.iter().any(|v| card::virtual_vendor(v))
        || adapters.iter().any(card::virtual_adapter)
    {
        return None;
    }
    if lack == Lack::Gl32 {
        return Some(Offer {
            install: false,
            maker: None,
        });
    }
    if !adapters.iter().any(card::basic) {
        return None;
    }
    let mut makers: Vec<Option<Maker>> = vendors.iter().map(|v| Maker::of_vendor(v)).collect();
    makers.sort();
    makers.dedup();
    let maker = match makers.as_slice() {
        [Some(one)] => Some(*one),
        _ => None,
    };
    Some(Offer {
        install: true,
        maker,
    })
}

/// This computer's offer: Windows only.
pub fn current() -> Option<Offer> {
    if !cfg!(windows) || !super::OFFERED {
        return None;
    }
    offer(&card::adapters(), &card::display_vendors())
}

/// What the button opens: the maker's page from the plan, else Windows Update.
pub fn destination(offer: Offer, plan: &crate::smooth_plan::Plan) -> Option<String> {
    if !offer.install {
        return None;
    }
    Some(
        offer
            .maker
            .and_then(|maker| plan.drivers.get(&maker).cloned())
            .unwrap_or_else(|| WINDOWS_UPDATE.to_owned()),
    )
}

/// What "Update the graphics driver" opens after a game crashed in a driver (`vendor`, the
/// crash analyser's word for it): that maker's page from the plan, else Windows Update.
/// Windows only: elsewhere the driver comes with the system.
pub fn crash_destination(vendor: &str, plan: &crate::smooth_plan::Plan) -> Option<String> {
    if !cfg!(windows) {
        return None;
    }
    Some(
        Maker::ALL
            .into_iter()
            .find(|maker| maker.as_str() == vendor)
            .and_then(|maker| plan.drivers.get(&maker).cloned())
            .unwrap_or_else(|| WINDOWS_UPDATE.to_owned()),
    )
}

/// A maker's page as the plan may give it: HTTPS on the maker's own host, default port,
/// no credentials, at most 256 characters.
pub fn page_ok(maker: Maker, raw: &str) -> bool {
    raw.len() <= 256
        && url::Url::parse(raw).is_ok_and(|url| {
            url.scheme() == "https"
                && url.host_str() == Some(maker.host())
                && url.port().is_none()
                && url.username().is_empty()
                && url.password().is_none()
        })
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

    fn vendors(list: &[&str]) -> Vec<String> {
        list.iter().map(|v| (*v).to_owned()).collect()
    }

    #[test]
    fn a_card_on_the_basic_driver_gets_its_makers_page() {
        let basic = adapter("PCI\\CC_0300", "MSBDA");
        for (vendor, maker) in [
            ("8086", Maker::Intel),
            ("1002", Maker::Amd),
            ("1022", Maker::Amd),
            ("10de", Maker::Nvidia),
        ] {
            assert_eq!(
                offer(std::slice::from_ref(&basic), &vendors(&[vendor])),
                Some(Offer {
                    install: true,
                    maker: Some(maker)
                })
            );
        }
        // A maker the launcher does not know, two makers, or none read: Windows Update.
        for list in [&["1a03"][..], &["8086", "10de"], &[]] {
            assert_eq!(
                offer(std::slice::from_ref(&basic), &vendors(list)),
                Some(Offer {
                    install: true,
                    maker: None
                }),
                "{list:?}"
            );
        }
    }

    #[test]
    fn an_old_intel_chip_has_no_newer_driver() {
        let hd3000 = adapter("PCI\\VEN_8086&DEV_0126", "iSNBM0");
        assert_eq!(
            offer(&[hd3000], &vendors(&["8086"])),
            Some(Offer {
                install: false,
                maker: None
            })
        );
    }

    #[test]
    fn a_working_card_or_a_virtual_machine_gets_nothing() {
        let basic = adapter("PCI\\CC_0300", "MSBDA");
        let nvidia = adapter("PCI\\VEN_10DE&DEV_2684", "Section102");
        let vbox = adapter("PCI\\VEN_80EE&DEV_BEEF", "VBoxWddm");
        let hyperv = adapter("VMBUS\\{DA0A7802-E377-4AAC-8E77-0558EB1073F8}", "SynthVid");
        assert_eq!(
            offer(std::slice::from_ref(&nvidia), &vendors(&["10de"])),
            None
        );
        assert_eq!(offer(&[basic.clone(), nvidia], &vendors(&["10de"])), None);
        assert_eq!(offer(&[vbox], &vendors(&["80ee"])), None);
        assert_eq!(offer(&[hyperv], &vendors(&[])), None);
        // QEMU's standard VGA on the basic driver: no driver to install.
        assert_eq!(
            offer(std::slice::from_ref(&basic), &vendors(&["1234"])),
            None
        );
        assert_eq!(offer(&[], &vendors(&["8086"])), None);
        let many = vendors(&["8086"; card::MAX_ADAPTERS + 1]);
        assert_eq!(offer(&[basic], &many), None);
    }

    #[test]
    fn pages_only_on_their_makers_host() {
        assert!(page_ok(
            Maker::Intel,
            "https://www.intel.com/content/www/us/en/support/detect.html"
        ));
        assert!(page_ok(
            Maker::Nvidia,
            "https://www.nvidia.com/en-us/software/nvidia-app/"
        ));
        for (maker, bad) in [
            (Maker::Intel, "http://www.intel.com/detect"),
            (Maker::Intel, "https://www.amd.com/en/support"),
            (Maker::Amd, "https://www.amd.com.evil.example/"),
            (Maker::Amd, "https://user@www.amd.com/"),
            (Maker::Amd, "https://www.amd.com:8443/"),
            (Maker::Nvidia, "javascript:alert(1)"),
            (Maker::Nvidia, "ms-settings:windowsupdate"),
            (Maker::Nvidia, ""),
        ] {
            assert!(!page_ok(maker, bad), "{bad}");
        }
        let long = format!("https://www.intel.com/{}", "a".repeat(300));
        assert!(!page_ok(Maker::Intel, &long));
    }

    #[test]
    fn the_button_opens_the_plans_page_or_windows_update() {
        let plan = crate::smooth_plan::built_in();
        for maker in Maker::ALL {
            let page = destination(
                Offer {
                    install: true,
                    maker: Some(maker),
                },
                &plan,
            )
            .unwrap();
            assert!(page_ok(maker, &page), "{page}");
        }
        assert_eq!(
            destination(
                Offer {
                    install: true,
                    maker: None
                },
                &plan
            )
            .as_deref(),
            Some(WINDOWS_UPDATE)
        );
        assert_eq!(
            destination(
                Offer {
                    install: false,
                    maker: None
                },
                &plan
            ),
            None
        );
    }

    #[test]
    fn a_crash_opens_its_drivers_maker_or_windows_update() {
        let plan = crate::smooth_plan::built_in();
        if !cfg!(windows) {
            assert_eq!(crash_destination("intel", &plan), None);
            return;
        }
        for maker in Maker::ALL {
            let page = crash_destination(maker.as_str(), &plan).unwrap();
            assert!(page_ok(maker, &page), "{page}");
        }
        for vendor in ["windows", "other", "mesa", "", "https://example.com"] {
            assert_eq!(
                crash_destination(vendor, &plan).as_deref(),
                Some(WINDOWS_UPDATE)
            );
        }
    }
}
