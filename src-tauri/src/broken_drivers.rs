//! Graphics driver versions known to crash the game: the signed kind
//! `broken-drivers`, which the stats service keeps from the anonymous driver counts once
//! a thread or the owner listed each version. Before Play on Windows the launcher matches
//! it against the computer's own adapters here, so nothing about the computer leaves it
//! for this; a match asks the player to update the driver first.
//!
//! A list with one entry out of form is refused whole, as the update service refuses it.

use serde::Serialize;
use serde_json::Value;

use crate::compat::card::{self, Adapter};
use crate::pc_driver;

/// The most entries, as the update service allows.
pub const MAX_ENTRIES: usize = 500;
/// The makers a list may name: `pc_driver`'s, never `other`.
const MAKERS: [&str; 3] = ["intel", "amd", "nvidia"];

/// One listed driver version.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Entry {
    pub maker: String,
    pub version: String,
    /// The version that puts it right, when there is one.
    pub fix: Option<String>,
}

/// What the player is asked about before Play.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Warning {
    /// `intel`, `amd` or `nvidia`.
    pub maker: String,
    /// The computer's driver version, as Windows gives it.
    pub version: String,
    /// The version that puts it right, when the list knows one.
    pub fix: Option<String>,
}

/// The entries, or `None` when any of it is out of form.
pub(crate) fn read(data: &Value) -> Option<Vec<Entry>> {
    let object = data.as_object()?;
    if object.len() != 1 {
        return None;
    }
    let list = object.get("drivers")?.as_array()?;
    if list.len() > MAX_ENTRIES {
        return None;
    }
    list.iter()
        .map(|entry| {
            let entry = entry.as_object()?;
            if entry
                .keys()
                .any(|k| !matches!(k.as_str(), "maker" | "version" | "fix"))
            {
                return None;
            }
            let maker = entry.get("maker")?.as_str()?;
            let version = entry.get("version")?.as_str()?;
            if !MAKERS.contains(&maker) || !pc_driver::version_fine(version) {
                return None;
            }
            let fix = match entry.get("fix") {
                None => None,
                Some(fix) => Some(fix.as_str().filter(|f| pc_driver::version_fine(f))?),
            };
            Some(Entry {
                maker: maker.to_owned(),
                version: version.to_owned(),
                fix: fix.map(str::to_owned),
            })
        })
        .collect()
}

/// The signed list now, or none: without a list that holds, no driver is known bad.
pub fn current() -> Vec<Entry> {
    crate::signed_data::current(crate::signed_data::BROKEN_DRIVERS)
        .and_then(|data| read(&data))
        .unwrap_or_default()
}

/// The first of these adapters whose driver the list names. Windows' basic driver and
/// virtual adapters are passed over, as the counts pass them over.
pub fn matching(adapters: &[Adapter], list: &[Entry]) -> Option<Warning> {
    adapters
        .iter()
        .take(card::MAX_ADAPTERS)
        .filter(|a| !card::basic(a) && !card::virtual_adapter(a))
        .find_map(|adapter| {
            let maker = pc_driver::maker(&card::vendor_of(adapter)?);
            let version = adapter.driver.trim();
            list.iter()
                .find(|e| e.maker == maker && e.version == version)
                .map(|e| Warning {
                    maker: e.maker.clone(),
                    version: e.version.clone(),
                    fix: e.fix.clone(),
                })
        })
}

/// This computer's listed driver; none outside Windows or when nothing is listed.
pub fn here() -> Option<Warning> {
    if !cfg!(windows) {
        return None;
    }
    let list = current();
    if list.is_empty() {
        return None;
    }
    matching(&card::adapters(), &list)
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    fn adapter(hardware: &str, section: &str, driver: &str) -> Adapter {
        Adapter {
            hardware: hardware.to_owned(),
            section: section.to_owned(),
            name: String::new(),
            driver: driver.to_owned(),
        }
    }

    #[test]
    fn a_listed_driver_of_any_card_is_found_and_the_rest_pass() {
        let list = read(&json!({ "drivers": [
            { "maker": "intel", "version": "31.0.101.2111", "fix": "31.0.101.2125" },
            { "maker": "nvidia", "version": "32.0.15.6094" },
        ] }))
        .unwrap();
        let laptop = [
            adapter(r"PCI\VEN_8086&DEV_9A49", "iTGLD", " 31.0.101.2111 "),
            adapter(r"pci\ven_10de&dev_1f91", "Section026", "32.0.15.6614"),
        ];
        assert_eq!(
            matching(&laptop, &list),
            Some(Warning {
                maker: "intel".into(),
                version: "31.0.101.2111".into(),
                fix: Some("31.0.101.2125".into()),
            })
        );
        let updated = [
            adapter(r"PCI\VEN_8086&DEV_9A49", "iTGLD", "31.0.101.2125"),
            adapter(r"pci\ven_10de&dev_1f91", "Section026", "32.0.15.6094"),
        ];
        assert_eq!(matching(&updated, &list).unwrap().fix, None);
        // Another maker's card on the same version, and Windows' basic driver: no.
        let other = [
            adapter(r"PCI\VEN_1002&DEV_73BF", "ati2mtag", "31.0.101.2111"),
            adapter(r"PCI\VEN_8086&DEV_9A49", "MSBDA", "31.0.101.2111"),
        ];
        assert_eq!(matching(&other, &list), None);
        assert_eq!(matching(&laptop, &[]), None);
    }

    #[test]
    fn a_list_out_of_form_is_refused_whole() {
        assert_eq!(read(&json!({ "drivers": [] })), Some(Vec::new()));
        let good = json!({ "maker": "amd", "version": "31.0.24033.1003" });
        for bad in [
            json!({}),
            json!({ "drivers": [good.clone()], "more": 1 }),
            json!({ "drivers": [good.clone(), { "maker": "other", "version": "1.2" }] }),
            json!({ "drivers": [{ "maker": "amd", "version": "31" }] }),
            json!({ "drivers": [{ "maker": "amd", "version": "1.2", "fix": "" }] }),
            json!({ "drivers": [{ "maker": "amd", "version": "1.2", "note": "x" }] }),
            json!({ "drivers": vec![good.clone(); MAX_ENTRIES + 1] }),
        ] {
            assert_eq!(read(&bad), None, "{bad}");
        }
    }
}
