//! What a phone's own Vulkan driver offers, against what a 26.2+ game needs.
//!
//! The launcher's process reads the driver once (`android/game/vkcheck/vkcheck.c`,
//! `VulkanCheck.kt`) and hands over a short JSON object. Everything in it is checked
//! again here: only the known keys, the known extension and feature names, numbers in
//! range and short printable text. Anything else reads as no answer, and the game stays
//! on OpenGL.

use std::collections::BTreeMap;

use serde::Deserialize;

/// The longest answer read.
const MAX_ANSWER: usize = 2048;
/// The longest text of the driver's kept.
const MAX_TEXT: usize = 96;

/// The extensions the check names, the only ones an answer may list.
const EXTENSIONS: [&str; 7] = [
    "VK_KHR_swapchain",
    "VK_KHR_synchronization2",
    "VK_EXT_vertex_attribute_divisor",
    "VK_KHR_dynamic_rendering",
    "VK_KHR_push_descriptor",
    "VK_KHR_portability_subset",
    "VK_KHR_vertex_attribute_divisor",
];

/// The features the check names, the only ones an answer may list.
const FEATURES: [&str; 9] = [
    "multiDrawIndirect",
    "drawIndirectFirstInstance",
    "samplerAnisotropy",
    "shaderDrawParameters",
    "timelineSemaphore",
    "hostQueryReset",
    "synchronization2",
    "dynamicRendering",
    "vertexAttributeInstanceRateDivisor",
];

/// Vulkan 1.2, which the game asks of the device.
const VULKAN_1_2: u32 = (1 << 22) | (2 << 12);

/// The answer as the check writes it.
#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields, rename_all = "camelCase")]
struct Answer {
    result: String,
    #[serde(default)]
    loader: Option<u32>,
    #[serde(default)]
    api: Option<u32>,
    #[serde(default)]
    vendor: Option<u32>,
    #[serde(default)]
    device: Option<u32>,
    #[serde(default)]
    driver: Option<u32>,
    #[serde(default)]
    name: Option<String>,
    #[serde(default)]
    driver_id: Option<u32>,
    #[serde(default)]
    driver_name: Option<String>,
    #[serde(default)]
    driver_info: Option<String>,
    #[serde(default)]
    extensions: Option<Vec<String>>,
    #[serde(default)]
    features: Option<BTreeMap<String, bool>>,
}

/// Why a phone has no Vulkan driver to speak of, by the check's own fixed words.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Absent {
    /// No `libvulkan.so`, or it has no `vkCreateInstance`.
    NoLoader,
    /// The loader is older than Vulkan 1.1 or made no instance.
    NoInstance,
    /// No device, or one without the functions the check needs.
    NoDevice,
    /// The check's answer did not fit its buffer.
    TooLong,
    /// No answer in time, or one that did not read right.
    Unread,
}

impl Absent {
    /// The word for the statistics and the console.
    pub fn word(self) -> &'static str {
        match self {
            Self::NoLoader => "no_loader",
            Self::NoInstance => "no_instance",
            Self::NoDevice => "no_device",
            Self::TooLong => "too_long",
            Self::Unread => "unread",
        }
    }
}

/// The phone's Vulkan device, as far as the game cares.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Driver {
    /// The device's Vulkan version (`VK_MAKE_API_VERSION`).
    pub api: u32,
    pub vendor: u32,
    pub device: u32,
    /// The driver's own version number, which a driver update changes.
    pub version: u32,
    /// `VkDriverId`, where the device tells it.
    pub driver_id: Option<u32>,
    /// The device's name ("Adreno (TM) 642L", "Mali-G52 MC2"), printable ASCII.
    pub name: String,
    /// The driver's name and build, printable ASCII; empty where it does not tell.
    pub driver_name: String,
    pub driver_info: String,
    /// The needed extensions the device has.
    pub extensions: Vec<&'static str>,
    /// The needed features the device has on.
    pub features: Vec<&'static str>,
}

/// Reads the check's answer; anything that does not read right is [`Absent::Unread`].
pub fn parse(text: &str) -> Result<Driver, Absent> {
    if text.is_empty() || text.len() > MAX_ANSWER {
        return Err(Absent::Unread);
    }
    let answer: Answer = serde_json::from_str(text).map_err(|_| Absent::Unread)?;
    match answer.result.as_str() {
        "ok" => {}
        "no_loader" => return Err(Absent::NoLoader),
        "no_instance" => return Err(Absent::NoInstance),
        "no_device" => return Err(Absent::NoDevice),
        "too_long" => return Err(Absent::TooLong),
        _ => return Err(Absent::Unread),
    }
    let (Some(_), Some(api), Some(vendor), Some(device), Some(version)) = (
        answer.loader,
        answer.api,
        answer.vendor,
        answer.device,
        answer.driver,
    ) else {
        return Err(Absent::Unread);
    };
    let name = text_of(answer.name.as_deref().ok_or(Absent::Unread)?)?;
    let driver_name = text_of(answer.driver_name.as_deref().unwrap_or(""))?;
    let driver_info = text_of(answer.driver_info.as_deref().unwrap_or(""))?;
    let mut extensions = Vec::new();
    for listed in answer.extensions.ok_or(Absent::Unread)? {
        let known = EXTENSIONS
            .iter()
            .find(|name| **name == listed)
            .ok_or(Absent::Unread)?;
        if !extensions.contains(known) {
            extensions.push(*known);
        }
    }
    let mut features = Vec::new();
    for (listed, on) in answer.features.ok_or(Absent::Unread)? {
        let known = FEATURES
            .iter()
            .find(|name| **name == listed)
            .ok_or(Absent::Unread)?;
        if on {
            features.push(*known);
        }
    }
    Ok(Driver {
        api,
        vendor,
        device,
        version,
        driver_id: answer.driver_id,
        name,
        driver_name,
        driver_info,
        extensions,
        features,
    })
}

/// A driver's text: printable ASCII without quotes or backslashes, as the check writes it.
fn text_of(text: &str) -> Result<String, Absent> {
    let fine = text.len() <= MAX_TEXT
        && text
            .bytes()
            .all(|b| (b' '..=b'~').contains(&b) && b != b'"' && b != b'\\');
    if fine {
        Ok(text.trim().to_owned())
    } else {
        Err(Absent::Unread)
    }
}

/// Which of the game's sets a version asks for: 26.2 and 26.3 also need dynamic
/// rendering and push descriptors, which 26.4 dropped.
fn older_set(version_id: &str) -> bool {
    ["26.2", "26.3"].iter().any(|old| {
        version_id
            .strip_prefix(old)
            .is_some_and(|rest| rest.is_empty() || rest.starts_with(['.', '-', ' ']))
    })
}

/// What the game needs that the driver lacks, the first thing by the game's own order;
/// `None` when it has everything.
pub fn missing(driver: &Driver, version_id: &str) -> Option<&'static str> {
    if driver.api < VULKAN_1_2 {
        return Some("vulkan_1_2");
    }
    let older = older_set(version_id);
    let mut extensions = vec![
        "VK_KHR_swapchain",
        "VK_KHR_synchronization2",
        "VK_EXT_vertex_attribute_divisor",
    ];
    let mut features = vec![
        "multiDrawIndirect",
        "drawIndirectFirstInstance",
        "samplerAnisotropy",
        "shaderDrawParameters",
        "timelineSemaphore",
        "hostQueryReset",
        "synchronization2",
        "vertexAttributeInstanceRateDivisor",
    ];
    if older {
        extensions.extend(["VK_KHR_dynamic_rendering", "VK_KHR_push_descriptor"]);
        features.push("dynamicRendering");
    }
    // Vulkan 1.3 has synchronization2 and dynamic rendering without the extensions.
    let v13 = driver.api >= (1 << 22) | (3 << 12);
    extensions
        .into_iter()
        .filter(|name| {
            !(v13
                && matches!(
                    *name,
                    "VK_KHR_synchronization2" | "VK_KHR_dynamic_rendering"
                ))
        })
        // The SDL3 stand-in hands the game the KHR divisor under the EXT name.
        .filter(|name| {
            !(*name == "VK_EXT_vertex_attribute_divisor"
                && driver
                    .extensions
                    .contains(&"VK_KHR_vertex_attribute_divisor"))
        })
        .find(|name| !driver.extensions.contains(name))
        .or_else(|| {
            features
                .into_iter()
                .find(|name| !driver.features.contains(name))
        })
}

#[cfg(test)]
mod tests {
    use super::*;

    const ADRENO: &str = r#"{"result":"ok","loader":4206847,"api":4202696,"vendor":20803,"device":117441025,"driver":2149777408,"name":"Adreno (TM) 642L","driverId":2,"driverName":"Qualcomm Technologies Inc. Adreno Vulkan Driver","driverInfo":"Driver Build: abc","extensions":["VK_KHR_swapchain","VK_KHR_synchronization2","VK_EXT_vertex_attribute_divisor","VK_KHR_dynamic_rendering","VK_KHR_push_descriptor"],"features":{"multiDrawIndirect":true,"drawIndirectFirstInstance":true,"samplerAnisotropy":true,"shaderDrawParameters":true,"timelineSemaphore":true,"hostQueryReset":true,"synchronization2":true,"dynamicRendering":true,"vertexAttributeInstanceRateDivisor":true}}"#;

    #[test]
    fn a_full_driver_fits_every_version() {
        let driver = parse(ADRENO).expect("reads");
        assert_eq!(driver.name, "Adreno (TM) 642L");
        assert_eq!(driver.driver_id, Some(2));
        for version in ["26.2", "26.3", "26.3.1", "26.4-snapshot-8", "26.4", "27.1"] {
            assert_eq!(missing(&driver, version), None, "{version}");
        }
    }

    #[test]
    fn what_is_missing_depends_on_the_version() {
        let text = ADRENO.replace(r#","VK_KHR_push_descriptor""#, "");
        let driver = parse(&text).expect("reads");
        assert_eq!(missing(&driver, "26.3"), Some("VK_KHR_push_descriptor"));
        assert_eq!(
            missing(&driver, "26.2-rc-1"),
            Some("VK_KHR_push_descriptor")
        );
        assert_eq!(missing(&driver, "26.4"), None);
        // "26.20" is not 26.2.
        assert_eq!(missing(&driver, "26.20"), None);

        let text = ADRENO.replace(r#""hostQueryReset":true"#, r#""hostQueryReset":false"#);
        assert_eq!(
            missing(&parse(&text).unwrap(), "26.4"),
            Some("hostQueryReset")
        );

        let old = ADRENO.replace(r#""api":4202696"#, r#""api":4198400"#);
        assert_eq!(missing(&parse(&old).unwrap(), "26.4"), Some("vulkan_1_2"));
    }

    #[test]
    fn the_khr_divisor_stands_for_the_ext_one() {
        let text = ADRENO.replace(
            r#""VK_EXT_vertex_attribute_divisor""#,
            r#""VK_KHR_vertex_attribute_divisor""#,
        );
        assert_eq!(missing(&parse(&text).unwrap(), "26.4"), None);
        let text = ADRENO.replace(r#","VK_EXT_vertex_attribute_divisor""#, "");
        assert_eq!(
            missing(&parse(&text).unwrap(), "26.4"),
            Some("VK_EXT_vertex_attribute_divisor")
        );
    }

    #[test]
    fn vulkan_1_3_needs_no_extension_for_what_joined_it() {
        let text = ADRENO
            .replace(r#""api":4202696"#, r#""api":4206592"#)
            .replace(r#","VK_KHR_synchronization2""#, "")
            .replace(r#","VK_KHR_dynamic_rendering""#, "");
        assert_eq!(missing(&parse(&text).unwrap(), "26.3"), None);
    }

    #[test]
    fn the_checks_own_words_say_why_there_is_none() {
        assert_eq!(parse(r#"{"result":"no_loader"}"#), Err(Absent::NoLoader));
        assert_eq!(
            parse(r#"{"result":"no_instance","loader":4194304}"#),
            Err(Absent::NoInstance)
        );
        assert_eq!(
            parse(r#"{"result":"no_device","loader":4206847}"#),
            Err(Absent::NoDevice)
        );
        assert_eq!(parse(r#"{"result":"too_long"}"#), Err(Absent::TooLong));
        assert_eq!(Absent::Unread.word(), "unread");
    }

    #[test]
    fn junk_reads_as_no_answer() {
        let long = format!(r#"{{"result":"ok","name":"{}"}}"#, "a".repeat(3000));
        for junk in [
            "",
            "null",
            "[]",
            "{}",
            r#"{"result":"maybe"}"#,
            r#"{"result":"ok"}"#,
            long.as_str(),
            &ADRENO.replace("VK_KHR_swapchain", "VK_KHR_other"),
            &ADRENO.replace("multiDrawIndirect", "everything"),
            &ADRENO.replace(r#""name":"#, r#""extra":1,"name":"#),
            &ADRENO.replace("Adreno (TM) 642L", "Adreno <script>\\\"x"),
            &ADRENO.replace(r#""api":4202696"#, r#""api":-1"#),
            &ADRENO.replace(r#""api":4202696"#, r#""api":"1.3""#),
            &ADRENO.replace("Adreno (TM) 642L", &"x".repeat(97)),
            &ADRENO.replace("Adreno (TM) 642L", "Adreno\u{7}"),
        ] {
            assert_eq!(parse(junk), Err(Absent::Unread), "{junk}");
        }
    }
}
