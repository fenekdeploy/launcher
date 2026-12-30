//! The help's guides' screens: `shared/help-guide.json`, signed by the update
//! server as the `help-guide` kind, with the copy the launcher was built with as
//! the fallback. When Fenek answers from a help page, "Show me" opens the screen a step
//! of that page shows and rings the part it names, as the site's demo does.
//!
//! The data names the launcher's own words (catalog keys) and style class names, never
//! code or addresses. The launcher walks a screen's way only by opening things: a rail
//! item, a tab, and the buttons, menu items and parts on its list of presses, which only open a
//! screen, a dialog or a menu. A screen whose way needs anything else (a button that
//! changes something, typing, picking an option, a demo scene) is not shown, and steps
//! the site's demo presses only when it sees them (signing in, closing a panel) are left
//! out, so nothing a player has is changed by a guide.

use std::collections::BTreeMap;

use serde::Serialize;
use serde_json::{Map, Value};

const BUILT_IN: &str = include_str!("../../shared/help-guide.json");

/// The most screens, steps of a screen's way and rings of a screen.
const MAX_SCREENS: usize = 256;
const MAX_STEPS: usize = 12;
const MAX_RINGS: usize = 16;

const PRESSES_FILE: &str = include_str!("../../src/app/guidePresses.json");

/// What a guide may press in the launcher on its way to a screen: catalog keys of
/// buttons and menu items, and style classes (`press`) of parts, each only opening
/// something (`src/app/guidePresses.json`, which the site reads to know what the launcher
/// shows). Launcher code, not signed data: it bounds what a guide can do.
fn presses() -> &'static [String] {
    static LIST: std::sync::OnceLock<Vec<String>> = std::sync::OnceLock::new();
    LIST.get_or_init(|| {
        let file: Value = serde_json::from_str(PRESSES_FILE).expect("guide presses");
        file["presses"]
            .as_array()
            .expect("guide presses")
            .iter()
            .filter_map(|p| p.as_str().map(str::to_owned))
            .collect()
    })
}

fn may_press(key: &str) -> bool {
    presses().iter().any(|p| p == key)
}

/// Each screen the launcher shows, by name: its launcher screen, its way and its rings.
type Screens = BTreeMap<String, (String, Vec<Value>, BTreeMap<String, Value>)>;

/// A screen and the part of it to ring.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, serde::Deserialize)]
pub struct Shot {
    pub screen: String,
    pub ring: String,
}

/// A screen the launcher can show: its way and the part to ring, as the interface
/// walks them (`src/app/guide.ts`).
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct Way {
    /// The launcher's screen (`fenek://open/<launcher>`).
    pub launcher: String,
    pub open: Vec<Value>,
    pub ring: Value,
}

/// A catalog key, a style class or a name: letters, digits, `.`, `-` and `_`.
fn word_ok(word: &str) -> bool {
    (1..=80).contains(&word.len())
        && word
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || b"._-".contains(&b))
}

fn word_of<'a>(step: &'a Map<String, Value>, key: &str) -> Option<&'a str> {
    step.get(key).and_then(Value::as_str).filter(|w| word_ok(w))
}

/// Only these keys, each of its kind.
fn fields_ok(step: &Map<String, Value>, words: &[&str], flags: &[&str], numbers: &[&str]) -> bool {
    step.iter().all(|(key, value)| {
        if words.contains(&key.as_str()) {
            value.as_str().is_some_and(word_ok)
        } else if flags.contains(&key.as_str()) {
            value.is_boolean()
        } else if numbers.contains(&key.as_str()) {
            value.as_i64().is_some_and(|n| (-50..=50).contains(&n))
        } else {
            false
        }
    })
}

/// A step the launcher takes, or None for one it leaves out (the demo's optional
/// presses); Err for one it never takes, which hides the whole screen.
fn step_of(step: &Value) -> Result<Option<Value>, ()> {
    let step = step.as_object().ok_or(())?;
    if step.get("optional").and_then(Value::as_bool) == Some(true) {
        return Ok(None);
    }
    let fits = if step.contains_key("nav") {
        fields_ok(step, &["nav"], &[], &[])
    } else if step.contains_key("tab") {
        fields_ok(step, &["tab"], &["starts"], &[])
    } else if let Some(key) = word_of(step, "button") {
        may_press(key)
            && fields_ok(
                step,
                &["button", "within"],
                &["starts", "optional"],
                &["index"],
            )
    } else if let Some(key) = word_of(step, "menu") {
        may_press(key) && fields_ok(step, &["menu"], &["starts"], &[])
    } else if let Some(key) = word_of(step, "press") {
        may_press(key) && fields_ok(step, &["press", "within"], &[], &["index"])
    } else {
        false
    };
    if fits {
        Ok(Some(Value::Object(step.clone())))
    } else {
        Err(())
    }
}

/// A ring as the launcher draws it: what finds the part, without the demo's pointer act.
fn ring_of(ring: &Value) -> Option<Value> {
    let mut ring = ring.as_object()?.clone();
    ring.remove("act");
    let finders = ["button", "text", "label", "role", "tab", "heading", "part"];
    let found = finders.iter().filter(|k| ring.contains_key(**k)).count() == 1;
    (found
        && fields_ok(
            &ring,
            &[finders.as_slice(), &["up"]].concat(),
            &["starts"],
            &["index"],
        ))
    .then_some(Value::Object(ring))
}

/// Every screen the launcher can show, by name, with its rings; None when the data's
/// shape is wrong.
pub fn parse(data: &Value) -> Option<Screens> {
    let screens = data.get("screens")?.as_object()?;
    if screens.len() > MAX_SCREENS {
        return None;
    }
    let mut out = BTreeMap::new();
    for (name, screen) in screens {
        if !word_ok(name) {
            return None;
        }
        let Some(launcher) = screen
            .get("launcher")
            .and_then(Value::as_str)
            .filter(|w| word_ok(w))
        else {
            continue;
        };
        let (Some(open), Some(rings)) = (
            screen.get("open").and_then(Value::as_array),
            screen.get("rings").and_then(Value::as_object),
        ) else {
            continue;
        };
        if open.len() > MAX_STEPS || rings.len() > MAX_RINGS {
            continue;
        }
        let Ok(steps) = open.iter().map(step_of).collect::<Result<Vec<_>, ()>>() else {
            continue;
        };
        let rings: BTreeMap<String, Value> = rings
            .iter()
            .filter(|(ring, _)| word_ok(ring))
            .filter_map(|(ring, find)| ring_of(find).map(|find| (ring.clone(), find)))
            .collect();
        if rings.is_empty() {
            continue;
        }
        out.insert(
            name.clone(),
            (
                launcher.to_owned(),
                steps.into_iter().flatten().collect(),
                rings,
            ),
        );
    }
    Some(out)
}

/// The way to a screen and its part, from the signed data when it holds and parses,
/// else from the built-in copy; None for a screen or part the launcher does not show.
pub fn way(shot: &Shot) -> Option<Way> {
    let signed =
        crate::signed_data::current(crate::signed_data::HELP_GUIDE).and_then(|data| parse(&data));
    let screens = signed.or_else(built_in)?;
    let (launcher, open, rings) = screens.get(&shot.screen)?;
    Some(Way {
        launcher: launcher.clone(),
        open: open.clone(),
        ring: rings.get(&shot.ring)?.clone(),
    })
}

/// The place a topic of the uninstaller's help is about (`uninstall_help`), from the same
/// data: its `uninstall` list names a screen and a part of it for each topic.
pub fn uninstall_way(topic: &str) -> Option<Way> {
    let shot = |data: &Value| -> Option<Shot> {
        serde_json::from_value(data.get("uninstall")?.get(topic)?.clone()).ok()
    };
    crate::signed_data::current(crate::signed_data::HELP_GUIDE)
        .and_then(|data| way(&shot(&data)?))
        .or_else(|| way(&shot(&serde_json::from_str(BUILT_IN).ok()?)?))
}

fn built_in() -> Option<Screens> {
    serde_json::from_str(BUILT_IN)
        .ok()
        .and_then(|data| parse(&data))
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn the_built_in_guide_parses_and_shows_most_screens() {
        let screens = built_in().expect("the built-in guide");
        assert!(screens.len() > 50, "{}", screens.len());
        let way = way(&Shot {
            screen: "instance-settings".into(),
            ring: "memory".into(),
        })
        .expect("memory");
        assert_eq!(way.launcher, "installation-settings");
        assert_eq!(
            way.ring,
            json!({ "text": "instanceSettings.memory", "up": "group" })
        );
    }

    #[test]
    fn a_screen_whose_way_changes_something_is_not_shown() {
        for (screen, ring) in [
            // Starts the game.
            ("mods-launch-check", "check"),
            // Types in a form.
            ("servers-add-send", "send"),
            // Needs the demo's scene.
            ("installs-crash", "memory"),
            // Makes a backup.
            ("backups-restore", "restore"),
        ] {
            assert_eq!(
                way(&Shot {
                    screen: screen.into(),
                    ring: ring.into()
                }),
                None,
                "{screen}"
            );
        }
    }

    #[test]
    fn optional_presses_are_left_out() {
        let way = way(&Shot {
            screen: "friends".into(),
            ring: "add".into(),
        })
        .expect("friends");
        assert!(
            way.open.iter().all(|s| s.get("optional").is_none()),
            "{:?}",
            way.open
        );
    }

    #[test]
    fn junk_and_unknown_presses_are_refused() {
        let data = |open: Value, ring: Value| json!({ "screens": { "s": { "launcher": "settings", "open": open, "rings": { "r": ring } } } });
        let shows = |data: Value| parse(&data).is_some_and(|s| s.contains_key("s"));
        assert!(shows(data(
            json!([{ "nav": "settings" }]),
            json!({ "text": "a.b" })
        )));
        for open in [
            json!([{ "button": "install.play" }]),
            json!([{ "fill": "a", "value": "b" }]),
            json!([{ "nav": "a b" }]),
            json!([{ "nav": "settings", "run": "x" }]),
            json!([{ "press": "mainAction" }]),
            json!([{ "menu": "install.verify" }]),
            json!([{ "button": "details.title", "index": 1000 }]),
            json!(["settings"]),
        ] {
            assert!(
                !shows(data(open.clone(), json!({ "text": "a.b" }))),
                "{open}"
            );
        }
        for ring in [
            json!({ "text": "a.b", "button": "c" }),
            json!({ "text": "<b>" }),
            json!({}),
            json!({ "text": "a", "onclick": "x" }),
        ] {
            assert!(
                !shows(data(json!([{ "nav": "settings" }]), ring.clone())),
                "{ring}"
            );
        }
        // The demo's pointer act is dropped, the ring kept.
        let parsed = parse(&data(json!([]), json!({ "text": "a", "act": "on" }))).unwrap();
        assert_eq!(parsed["s"].2["r"], json!({ "text": "a" }));
    }
}
