//! What "Smooth play" puts in for each bottleneck: `shared/smooth-plan.json`,
//! signed by the update server as the `smooth-plan` kind, with the copy the
//! launcher was built with as the fallback.
//!
//! The data only picks: catalog projects (installed through the catalog's quarantine and
//! lock like any other), mod IDs, and lines of `options.txt` from a fixed list, each held
//! within the launcher's own bounds. Java options stay in the launcher
//! (`smooth::GC_OPTIONS`); the data can only turn them on. The pages of the graphics
//! card makers' drivers (`drivers`) are each held to its maker's host
//! (`compat::driver`). The names of weak built-in graphics (`weakGpus`) keep a computer
//! that has nothing stronger off the strong tier (`smooth::device_tier`).

use std::collections::BTreeMap;

use serde::Serialize;
use serde_json::Value;

use crate::compat::driver::{self, Maker};

const BUILT_IN: &str = include_str!("../../shared/smooth-plan.json");

/// The most parts, steps a bottleneck has, parts in a step, projects and IDs of a part.
const MAX_PARTS: usize = 24;
const MAX_STEPS: usize = 8;
const MAX_STEP_PARTS: usize = 6;
const MAX_PROJECTS: usize = 4;
const MAX_IDS: usize = 16;
const MAX_OPTIONS: usize = 4;
/// The most names of weak built-in graphics, and the bounds of one.
const MAX_WEAK_GPUS: usize = 32;
const WEAK_GPU_LEN: std::ops::RangeInclusive<usize> = 4..=48;

/// What slows a computer's game down the most.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Serialize, serde::Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Bottleneck {
    /// The world's own work (the integrated server) on a weak processor.
    Cpu,
    /// Drawing the picture: the graphics card, a large screen.
    Gpu,
    /// No graphics driver: the processor draws through compatibility mode.
    Nodriver,
    /// Little memory: long collector pauses.
    Memory,
}

impl Bottleneck {
    pub const ALL: [Self; 4] = [Self::Cpu, Self::Gpu, Self::Nodriver, Self::Memory];

    pub fn as_str(self) -> &'static str {
        match self {
            Self::Cpu => "cpu",
            Self::Gpu => "gpu",
            Self::Nodriver => "nodriver",
            Self::Memory => "memory",
        }
    }
}

/// A line of `options.txt` a part holds at most at a value, and the bounds of that value.
pub const OPTION_KEYS: &[(&str, i64, i64)] =
    &[("renderDistance", 2, 32), ("simulationDistance", 5, 32)];

/// One piece a step puts in.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Part {
    /// Speed mods from the catalog: projects tried in order, and the mod IDs that mean the
    /// folder has one like it already.
    Mods {
        projects: Vec<String>,
        has: Vec<String>,
    },
    /// The video settings lowered by how strong the computer is (`smooth::Tier`).
    Video,
    /// Lines held at most at a value.
    Options(Vec<(String, i64)>),
    /// The game's window without Retina, on a Mac only (`crate::retina`).
    Retina,
}

/// The plan: the parts by name, and each bottleneck's steps in order.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Plan {
    pub parts: BTreeMap<String, Part>,
    pub bottlenecks: BTreeMap<Bottleneck, Vec<Vec<String>>>,
    /// Each maker's driver page, for "Install the driver".
    pub drivers: BTreeMap<Maker, String>,
    /// Pieces of the names of weak built-in graphics, in lower case, like
    /// `intel(r) uhd graphics` (`smooth::weak_graphics`).
    pub weak_gpus: Vec<String>,
}

impl Plan {
    /// The parts of `step` for `need`, by name; none past the last step.
    pub fn step(&self, need: Bottleneck, step: usize) -> Option<&[String]> {
        self.bottlenecks
            .get(&need)
            .and_then(|steps| steps.get(step))
            .map(Vec::as_slice)
    }

    pub fn part(&self, name: &str) -> Option<&Part> {
        self.parts.get(name)
    }

    /// Whether `step` for `need` reads the catalog: it has speed mods and the installation
    /// takes them (`modded`). Only such a step waits for the network; settings go in offline.
    pub fn needs_catalog(&self, need: Bottleneck, step: usize, modded: bool) -> bool {
        modded
            && self
                .step(need, step)
                .unwrap_or_default()
                .iter()
                .any(|name| matches!(self.part(name), Some(Part::Mods { .. })))
    }

    /// Whether the part can go in on this computer for this game: fewer pixels only on a
    /// Mac or a scaled Windows screen (`retina::offered`), for a game that draws at the
    /// screen's full pixels.
    pub fn offered(&self, name: &str, version_id: &str) -> bool {
        !matches!(self.part(name), Some(Part::Retina))
            || (crate::retina::offered() && crate::retina::draws_retina(version_id))
    }

    /// The names of `step` for `need` that can go in here, for the card.
    pub fn shown(&self, need: Bottleneck, step: usize, version_id: &str) -> Vec<String> {
        self.step(need, step)
            .unwrap_or_default()
            .iter()
            .filter(|name| self.offered(name, version_id))
            .cloned()
            .collect()
    }
}

/// The plan in use: the signed one when it holds and passes, else the built-in one.
pub fn current() -> Plan {
    crate::signed_data::current(crate::signed_data::SMOOTH_PLAN)
        .and_then(|data| parse(&data))
        .unwrap_or_else(built_in)
}

/// The plan the launcher was built with.
pub fn built_in() -> Plan {
    serde_json::from_str(BUILT_IN)
        .ok()
        .and_then(|data| parse(&data))
        .expect("the built-in smooth plan")
}

fn name_ok(name: &str, max: usize) -> bool {
    (1..=max).contains(&name.len())
        && name
            .bytes()
            .all(|b| b.is_ascii_lowercase() || b.is_ascii_digit() || b == b'-' || b == b'_')
}

fn names(value: Option<&Value>, max_items: usize, max_len: usize) -> Option<Vec<String>> {
    let list = value?.as_array()?;
    if list.is_empty() || list.len() > max_items {
        return None;
    }
    list.iter()
        .map(|v| {
            v.as_str()
                .filter(|s| name_ok(s, max_len))
                .map(str::to_owned)
        })
        .collect()
}

/// A piece of a graphics card's name: lower case letters, digits, spaces and `( ) - .`.
fn weak_gpu_ok(name: &str) -> bool {
    WEAK_GPU_LEN.contains(&name.len())
        && name.trim() == name
        && name
            .bytes()
            .all(|b| b.is_ascii_lowercase() || b.is_ascii_digit() || b" ()-.".contains(&b))
}

fn part(value: &Value) -> Option<Part> {
    let object = value.as_object()?;
    let only = |keys: &[&str]| object.keys().all(|k| keys.contains(&k.as_str()));
    if object.contains_key("mods") {
        if !only(&["mods", "has"]) {
            return None;
        }
        return Some(Part::Mods {
            projects: names(object.get("mods"), MAX_PROJECTS, 64)?,
            has: names(object.get("has"), MAX_IDS, 64)?,
        });
    }
    if object.contains_key("video") {
        return (only(&["video"]) && object.get("video")? == &Value::Bool(true))
            .then_some(Part::Video);
    }
    if object.contains_key("retina") {
        return (only(&["retina"]) && object.get("retina")? == &Value::Bool(true))
            .then_some(Part::Retina);
    }
    if !only(&["options"]) {
        return None;
    }
    let list = object.get("options")?.as_array()?;
    if list.is_empty() || list.len() > MAX_OPTIONS {
        return None;
    }
    let mut lines = Vec::new();
    for line in list {
        let line = line.as_object()?;
        if line.len() != 2 {
            return None;
        }
        let key = line.get("key")?.as_str()?;
        let at_most = line.get("atMost")?.as_i64()?;
        let (_, min, max) = OPTION_KEYS.iter().find(|(k, _, _)| *k == key)?;
        if !(*min..=*max).contains(&at_most) || lines.iter().any(|(k, _)| k == key) {
            return None;
        }
        lines.push((key.to_owned(), at_most));
    }
    Some(Part::Options(lines))
}

/// The plan in `data`, or `None` when anything in it is junk: an unknown field, a part of
/// no known kind, a step that names a part the plan has not, a bottleneck the launcher
/// does not know or does not find, a value past its bounds, a driver page of a maker the
/// launcher does not know or off its maker's host, a graphics name that is not plain.
pub fn parse(data: &Value) -> Option<Plan> {
    let object = data.as_object()?;
    if object.keys().any(|k| {
        !matches!(
            k.as_str(),
            "about" | "parts" | "bottlenecks" | "drivers" | "weakGpus"
        )
    }) {
        return None;
    }
    let mut weak_gpus = Vec::new();
    if let Some(raw) = object.get("weakGpus") {
        let list = raw.as_array()?;
        if list.len() > MAX_WEAK_GPUS {
            return None;
        }
        for name in list {
            let name = name.as_str().filter(|n| weak_gpu_ok(n))?;
            if weak_gpus.iter().any(|w| w == name) {
                return None;
            }
            weak_gpus.push(name.to_owned());
        }
    }
    let mut drivers = BTreeMap::new();
    if let Some(raw) = object.get("drivers") {
        for (name, page) in raw.as_object()? {
            let maker = Maker::ALL.into_iter().find(|m| m.as_str() == name)?;
            let page = page.as_str().filter(|p| driver::page_ok(maker, p))?;
            drivers.insert(maker, page.to_owned());
        }
    }
    let raw_parts = object.get("parts")?.as_object()?;
    if raw_parts.is_empty() || raw_parts.len() > MAX_PARTS {
        return None;
    }
    let mut parts = BTreeMap::new();
    for (name, value) in raw_parts {
        if !name_ok(name, 32) {
            return None;
        }
        parts.insert(name.clone(), part(value)?);
    }
    let raw_needs = object.get("bottlenecks")?.as_object()?;
    if raw_needs.len() != Bottleneck::ALL.len() {
        return None;
    }
    let mut bottlenecks = BTreeMap::new();
    for need in Bottleneck::ALL {
        let steps = raw_needs.get(need.as_str())?.as_array()?;
        if steps.is_empty() || steps.len() > MAX_STEPS {
            return None;
        }
        let mut seen = Vec::new();
        let mut out = Vec::new();
        for step in steps {
            let step = names(Some(step), MAX_STEP_PARTS, 32)?;
            for name in &step {
                // A part is put in once.
                if !parts.contains_key(name) || seen.contains(name) {
                    return None;
                }
                seen.push(name.clone());
            }
            out.push(step);
        }
        bottlenecks.insert(need, out);
    }
    Some(Plan {
        parts,
        bottlenecks,
        drivers,
        weak_gpus,
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    fn plain() -> Value {
        serde_json::from_str(BUILT_IN).unwrap()
    }

    #[test]
    fn the_built_in_plan_reads_and_starts_each_bottleneck() {
        let plan = built_in();
        for need in Bottleneck::ALL {
            assert!(plan.step(need, 0).is_some_and(|s| !s.is_empty()));
        }
        // C2ME drew more frames of half the world (the weak laptop, 2026-12-22): never in.
        assert!(plan.part("c2me").is_none());
        // Sodium has a step, and so a check, of its own there (2026-12-22).
        assert_eq!(plan.step(Bottleneck::Cpu, 1).unwrap(), ["renderer"]);
        // Every game has the collector options: no part puts them in.
        assert!(plan.part("gc").is_none());
        assert_eq!(
            plan.part("near"),
            Some(&Part::Options(vec![("simulationDistance".to_owned(), 5)]))
        );
        // ImmediatelyFast made the weak laptop and compatibility mode slower: never in.
        assert!(plan.part("immediatelyfast").is_none());
        // A Mac without Retina draws 30 to 60% more frames (Mac mini, 2026-11-21).
        assert_eq!(plan.part(crate::retina::PART), Some(&Part::Retina));
        assert!(
            plan.step(Bottleneck::Gpu, 0)
                .unwrap()
                .iter()
                .any(|n| n == "retina")
        );
    }

    #[test]
    fn retina_is_shown_only_where_it_can_go_in() {
        let plan = built_in();
        let first = plan.shown(Bottleneck::Gpu, 0, "1.21.1");
        assert_eq!(
            first.iter().any(|n| n == "retina"),
            crate::retina::offered(),
            "only a Mac or a scaled Windows screen"
        );
        assert!(
            !plan
                .shown(Bottleneck::Gpu, 0, "1.12.2")
                .iter()
                .any(|n| n == "retina")
        );
        assert!(first.iter().any(|n| n == "renderer"));
        assert!(plan.offered("video", "1.8.9"));
    }

    type Change = Box<dyn Fn(&mut Value)>;

    #[test]
    fn junk_plans_are_refused() {
        let cases: Vec<Change> = vec![
            Box::new(|d| d["extra"] = json!(1)),
            Box::new(|d| d["parts"]["gc"] = json!({"gc": true})),
            Box::new(|d| d["parts"]["video"] = json!({"video": false})),
            Box::new(|d| d["parts"]["video"] = json!({"video": true, "x": 1})),
            Box::new(|d| d["parts"]["retina"] = json!({"retina": false})),
            Box::new(|d| d["parts"]["retina"] = json!({"retina": "off"})),
            Box::new(|d| d["parts"]["retina"] = json!({"retina": true, "scale": 2})),
            Box::new(|d| d["parts"]["near"] = json!({"options": [{"key": "fov", "atMost": 1}]})),
            Box::new(|d| {
                d["parts"]["near"] =
                    json!({"options": [{"key": "simulationDistance", "atMost": 2}]})
            }),
            Box::new(|d| d["parts"]["near"] = json!({"options": []})),
            Box::new(|d| d["parts"]["Bad Name"] = json!({"video": true})),
            Box::new(|d| d["parts"]["c2me"] = json!({"mods": ["../x"], "has": ["c2me"]})),
            Box::new(|d| d["parts"]["c2me"] = json!({"mods": [], "has": ["c2me"]})),
            Box::new(|d| d["parts"]["c2me"] = json!({"mods": ["c2me-fabric"]})),
            Box::new(|d| d["parts"]["c2me"] = json!({"java": ["-XX:+Bad"]})),
            Box::new(|d| d["bottlenecks"]["cpu"] = json!([["missing"]])),
            Box::new(|d| d["bottlenecks"]["cpu"] = json!([["video"], ["video"]])),
            Box::new(|d| d["bottlenecks"]["cpu"] = json!([])),
            Box::new(|d| {
                d["bottlenecks"].as_object_mut().unwrap().remove("memory");
            }),
            Box::new(|d| d["bottlenecks"]["sound"] = json!([["video"]])),
            Box::new(|d| {
                d["bottlenecks"]["gpu"] = serde_json::to_value(vec![vec!["video"]; 9]).unwrap()
            }),
            Box::new(|d| d["drivers"]["intel"] = json!("https://www.amd.com/en/support")),
            Box::new(|d| d["drivers"]["intel"] = json!("http://www.intel.com/detect")),
            Box::new(|d| d["drivers"]["intel"] = json!(1)),
            Box::new(|d| d["drivers"]["matrox"] = json!("https://www.matrox.com/")),
            Box::new(|d| d["drivers"] = json!(["https://www.intel.com/"])),
            Box::new(|d| d["weakGpus"] = json!("intel(r) uhd graphics")),
            Box::new(|d| d["weakGpus"] = json!(["Intel(R) UHD Graphics"])),
            Box::new(|d| d["weakGpus"] = json!(["uhd"])),
            Box::new(|d| d["weakGpus"] = json!([" intel(r) uhd graphics"])),
            Box::new(|d| d["weakGpus"] = json!(["intel(r) uhd graphics*"])),
            Box::new(|d| d["weakGpus"] = json!(["intel(r) iris", "intel(r) iris"])),
            Box::new(|d| d["weakGpus"] = json!([1])),
            Box::new(|d| d["weakGpus"] = json!(vec!["intel(r) iris"; 33])),
        ];
        for (i, case) in cases.iter().enumerate() {
            let mut data = plain();
            case(&mut data);
            assert_eq!(parse(&data), None, "case {i}");
        }
        assert!(parse(&json!("text")).is_none());
        assert!(parse(&plain()).is_some());
    }

    #[test]
    fn weak_graphics_names_read() {
        let plan = built_in();
        assert!(plan.weak_gpus.iter().any(|n| n == "intel(r) uhd graphics"));
        assert!(plan.weak_gpus.iter().all(|n| weak_gpu_ok(n)));
        // Without the field no graphics keeps a computer off the strong tier.
        let mut data = plain();
        data.as_object_mut().unwrap().remove("weakGpus");
        assert!(parse(&data).is_some_and(|p| p.weak_gpus.is_empty()));
    }

    #[test]
    fn every_maker_has_its_driver_page() {
        let plan = built_in();
        for maker in Maker::ALL {
            assert!(
                plan.drivers
                    .get(&maker)
                    .is_some_and(|p| driver::page_ok(maker, p))
            );
        }
        // Without the field a plan still reads: the button then opens Windows Update.
        let mut data = plain();
        data.as_object_mut().unwrap().remove("drivers");
        assert!(parse(&data).is_some_and(|p| p.drivers.is_empty()));
    }
}
