//! What "Smooth play" puts in for each bottleneck: `shared/smooth-plan.json`,
//! signed by the update server as the `smooth-plan` kind, with the copy the
//! launcher was built with as the fallback.
//!
//! The data only picks: catalog projects (installed through the catalog's quarantine and
//! lock like any other), mod IDs, and lines of `options.txt` from a fixed list, each held
//! within the launcher's own bounds. Java options stay in the launcher
//! (`smooth::GC_OPTIONS`); the data can only turn them on. The pages of the graphics
//! card makers' drivers (`drivers`) are each held to its maker's host
//! (`compat::driver`).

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
    /// The garbage collector options for short pauses.
    Gc,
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
    if object.contains_key("gc") {
        return (only(&["gc"]) && object.get("gc")? == &Value::Bool(true)).then_some(Part::Gc);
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
/// launcher does not know or off its maker's host.
pub fn parse(data: &Value) -> Option<Plan> {
    let object = data.as_object()?;
    if object
        .keys()
        .any(|k| !matches!(k.as_str(), "about" | "parts" | "bottlenecks" | "drivers"))
    {
        return None;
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
        assert_eq!(
            plan.step(Bottleneck::Cpu, 0).unwrap()[0],
            "c2me",
            "a weak processor starts with C2ME (n6000, 2026-11-20)"
        );
        assert!(matches!(plan.part("gc"), Some(Part::Gc)));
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
        assert!(plan.offered("gc", "1.8.9"));
    }

    type Change = Box<dyn Fn(&mut Value)>;

    #[test]
    fn junk_plans_are_refused() {
        let cases: Vec<Change> = vec![
            Box::new(|d| d["extra"] = json!(1)),
            Box::new(|d| d["parts"]["gc"] = json!({"gc": false})),
            Box::new(|d| d["parts"]["gc"] = json!({"gc": true, "x": 1})),
            Box::new(|d| d["parts"]["retina"] = json!({"retina": false})),
            Box::new(|d| d["parts"]["retina"] = json!({"retina": "off"})),
            Box::new(|d| d["parts"]["retina"] = json!({"retina": true, "scale": 2})),
            Box::new(|d| d["parts"]["near"] = json!({"options": [{"key": "fov", "atMost": 1}]})),
            Box::new(|d| {
                d["parts"]["near"] =
                    json!({"options": [{"key": "simulationDistance", "atMost": 2}]})
            }),
            Box::new(|d| d["parts"]["near"] = json!({"options": []})),
            Box::new(|d| d["parts"]["Bad Name"] = json!({"gc": true})),
            Box::new(|d| d["parts"]["c2me"] = json!({"mods": ["../x"], "has": ["c2me"]})),
            Box::new(|d| d["parts"]["c2me"] = json!({"mods": [], "has": ["c2me"]})),
            Box::new(|d| d["parts"]["c2me"] = json!({"mods": ["c2me-fabric"]})),
            Box::new(|d| d["parts"]["c2me"] = json!({"java": ["-XX:+Bad"]})),
            Box::new(|d| d["bottlenecks"]["cpu"] = json!([["missing"]])),
            Box::new(|d| d["bottlenecks"]["cpu"] = json!([["gc"], ["gc"]])),
            Box::new(|d| d["bottlenecks"]["cpu"] = json!([])),
            Box::new(|d| {
                d["bottlenecks"].as_object_mut().unwrap().remove("memory");
            }),
            Box::new(|d| d["bottlenecks"]["sound"] = json!([["gc"]])),
            Box::new(|d| {
                d["bottlenecks"]["gpu"] = serde_json::to_value(vec![vec!["gc"]; 9]).unwrap()
            }),
            Box::new(|d| d["drivers"]["intel"] = json!("https://www.amd.com/en/support")),
            Box::new(|d| d["drivers"]["intel"] = json!("http://www.intel.com/detect")),
            Box::new(|d| d["drivers"]["intel"] = json!(1)),
            Box::new(|d| d["drivers"]["matrox"] = json!("https://www.matrox.com/")),
            Box::new(|d| d["drivers"] = json!(["https://www.intel.com/"])),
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
