//! Installation groups and colour labels.
//!
//! A group says where an installation lies: one name per installation, and
//! the list is cut into sections by it. A label says what it is: the player
//! keeps up to [`MAX_LABELS`] of them (a name and one of six colours) in the
//! settings, and an installation carries up to [`MAX_PER_INSTANCE`] by id.
//!
//! Both are the player's own text. They are cleaned here, never sent
//! anywhere, and never written to logs. Files are read leniently: a damaged
//! or edited entry is dropped instead of failing the whole file.

use serde::{Deserialize, Deserializer, Serialize};

use crate::error::{ErrorCode, LauncherError, LauncherResult};

/// The longest group name, in characters.
pub const MAX_GROUP_CHARS: usize = 40;
/// The longest label name, in characters.
pub const MAX_LABEL_CHARS: usize = 24;
/// How many labels the player keeps.
pub const MAX_LABELS: usize = 32;
/// How many labels one installation carries.
pub const MAX_PER_INSTANCE: usize = 3;
/// How many collapsed groups are remembered.
pub const MAX_COLLAPSED: usize = 128;
/// The longest label id.
const MAX_ID_CHARS: usize = 32;

/// A label's colour: a tone pair of `tokens.css` by name, never a colour value.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Default)]
#[serde(rename_all = "camelCase")]
pub enum LabelColor {
    Green,
    Blue,
    Yellow,
    Red,
    #[default]
    Grey,
    Violet,
}

/// One of the player's labels.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct InstanceLabel {
    pub id: String,
    pub name: String,
    pub color: LabelColor,
}

/// Characters that turn the direction of the text around them, or hide.
fn is_hidden(c: char) -> bool {
    matches!(
        c,
        '\u{061C}'
            | '\u{200B}'
            | '\u{200E}'
            | '\u{200F}'
            | '\u{202A}'..='\u{202E}'
            | '\u{2060}'..='\u{206F}'
            | '\u{FEFF}'
            | '\u{FFF9}'..='\u{FFFB}'
    )
}

/// The text without control and direction characters, with runs of white
/// space as one space, trimmed.
pub fn clean(raw: &str) -> String {
    let mut out = String::with_capacity(raw.len().min(256));
    let mut space = false;
    // Bounded first: a huge string from a file is not walked whole.
    for c in raw.chars().take(1024) {
        if c.is_whitespace() {
            space = !out.is_empty();
            continue;
        }
        if c.is_control() || is_hidden(c) {
            continue;
        }
        if space {
            out.push(' ');
            space = false;
        }
        out.push(c);
    }
    out
}

/// Names compared as the player reads them: "Builds" and "builds" are one.
pub fn same(a: &str, b: &str) -> bool {
    a.to_lowercase() == b.to_lowercase()
}

fn cut(text: String, max: usize) -> String {
    if text.chars().count() <= max {
        text
    } else {
        text.chars()
            .take(max)
            .collect::<String>()
            .trim_end()
            .to_owned()
    }
}

/// A group name the player typed: empty is no group.
pub fn validate_group(raw: &str) -> LauncherResult<String> {
    let group = clean(raw);
    if group.chars().count() > MAX_GROUP_CHARS {
        return Err(LauncherError::templated(
            ErrorCode::InvalidInput,
            "A group name can be at most {max} characters.",
            crate::error::params([("max", (MAX_GROUP_CHARS as u64).into())]),
        ));
    }
    Ok(group)
}

/// A group name from a file (ours or another launcher's): cleaned and cut.
pub fn lenient_group(raw: &str) -> String {
    cut(clean(raw), MAX_GROUP_CHARS)
}

/// A label name the player typed.
pub fn validate_label_name(raw: &str) -> LauncherResult<String> {
    let name = clean(raw);
    let length = name.chars().count();
    if length == 0 || length > MAX_LABEL_CHARS {
        return Err(LauncherError::templated(
            ErrorCode::InvalidInput,
            "A label name must be 1–{max} characters.",
            crate::error::params([("max", (MAX_LABEL_CHARS as u64).into())]),
        ));
    }
    Ok(name)
}

/// An id the core made: lower-case letters, digits and `-`.
pub fn valid_id(id: &str) -> bool {
    !id.is_empty()
        && id.len() <= MAX_ID_CHARS
        && id
            .bytes()
            .all(|b| b.is_ascii_lowercase() || b.is_ascii_digit() || b == b'-')
}

/// A new label id.
pub fn new_id() -> String {
    let id = uuid::Uuid::new_v4().simple().to_string();
    id[..12].to_owned()
}

/// What the player asks the labels to be.
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct LabelDraft {
    /// The label it was; none for a new one.
    #[serde(default)]
    pub id: Option<String>,
    pub name: String,
    pub color: LabelColor,
}

/// The labels the player asks for, checked against the ones kept: known ids
/// stay, a new label gets a new id, names are unique without case.
pub fn validate_labels(
    current: &[InstanceLabel],
    drafts: Vec<LabelDraft>,
) -> LauncherResult<Vec<InstanceLabel>> {
    if drafts.len() > MAX_LABELS {
        return Err(LauncherError::templated(
            ErrorCode::InvalidInput,
            "You can have up to {max} labels.",
            crate::error::params([("max", (MAX_LABELS as u64).into())]),
        ));
    }
    let mut out: Vec<InstanceLabel> = Vec::with_capacity(drafts.len());
    for draft in drafts {
        let name = validate_label_name(&draft.name)?;
        if out.iter().any(|l| same(&l.name, &name)) {
            return Err(LauncherError::invalid_input(
                "Two labels can’t have the same name.",
            ));
        }
        let id = match draft.id {
            Some(id) => {
                if !current.iter().any(|l| l.id == id) {
                    return Err(LauncherError::invalid_input("This label no longer exists."));
                }
                if out.iter().any(|l| l.id == id) {
                    return Err(LauncherError::invalid_input("A label is listed twice."));
                }
                id
            }
            None => loop {
                let id = new_id();
                if !current.iter().chain(out.iter()).any(|l| l.id == id) {
                    break id;
                }
            },
        };
        out.push(InstanceLabel {
            id,
            name,
            color: draft.color,
        });
    }
    Ok(out)
}

/// An installation's labels as asked: known ones only, each once, at most
/// [`MAX_PER_INSTANCE`].
pub fn validate_instance_labels(
    known: &[InstanceLabel],
    asked: &[String],
) -> LauncherResult<Vec<String>> {
    let mut out: Vec<String> = Vec::new();
    for id in asked {
        if !known.iter().any(|l| &l.id == id) {
            return Err(LauncherError::invalid_input("This label no longer exists."));
        }
        if !out.contains(id) {
            out.push(id.clone());
        }
    }
    if out.len() > MAX_PER_INSTANCE {
        return Err(LauncherError::templated(
            ErrorCode::InvalidInput,
            "An installation can have at most {max} labels.",
            crate::error::params([("max", (MAX_PER_INSTANCE as u64).into())]),
        ));
    }
    Ok(out)
}

/// A group as another installation already spells it, so "builds" joins
/// "Builds".
pub fn spelled<'a>(group: String, others: impl IntoIterator<Item = &'a str>) -> String {
    if group.is_empty() {
        return group;
    }
    others
        .into_iter()
        .find(|other| !other.is_empty() && same(other, &group))
        .map_or(group, str::to_owned)
}

/// `instance.json`'s group, read leniently.
pub fn read_group<'de, D: Deserializer<'de>>(deserializer: D) -> Result<String, D::Error> {
    let value = serde_json::Value::deserialize(deserializer)?;
    Ok(value.as_str().map(lenient_group).unwrap_or_default())
}

/// `instance.json`'s label ids, read leniently.
pub fn read_instance_labels<'de, D: Deserializer<'de>>(
    deserializer: D,
) -> Result<Vec<String>, D::Error> {
    let value = serde_json::Value::deserialize(deserializer)?;
    let mut out: Vec<String> = Vec::new();
    for id in value
        .as_array()
        .into_iter()
        .flatten()
        .filter_map(|v| v.as_str())
    {
        if out.len() == MAX_PER_INSTANCE {
            break;
        }
        if valid_id(id) && !out.iter().any(|o| o == id) {
            out.push(id.to_owned());
        }
    }
    Ok(out)
}

/// `settings.json`'s labels, read leniently: a broken entry or a repeated
/// id or name is dropped.
pub fn read_labels<'de, D: Deserializer<'de>>(
    deserializer: D,
) -> Result<Vec<InstanceLabel>, D::Error> {
    let value = serde_json::Value::deserialize(deserializer)?;
    let mut out: Vec<InstanceLabel> = Vec::new();
    for entry in value.as_array().into_iter().flatten() {
        if out.len() == MAX_LABELS {
            break;
        }
        let Some(id) = entry
            .get("id")
            .and_then(|v| v.as_str())
            .filter(|id| valid_id(id))
        else {
            continue;
        };
        let name = cut(
            clean(
                entry
                    .get("name")
                    .and_then(|v| v.as_str())
                    .unwrap_or_default(),
            ),
            MAX_LABEL_CHARS,
        );
        if name.is_empty() || out.iter().any(|l| l.id == id || same(&l.name, &name)) {
            continue;
        }
        let color = entry
            .get("color")
            .and_then(|v| LabelColor::deserialize(v).ok())
            .unwrap_or_default();
        out.push(InstanceLabel {
            id: id.to_owned(),
            name,
            color,
        });
    }
    Ok(out)
}

/// `settings.json`'s collapsed groups, read leniently.
pub fn read_collapsed<'de, D: Deserializer<'de>>(deserializer: D) -> Result<Vec<String>, D::Error> {
    let value = serde_json::Value::deserialize(deserializer)?;
    let mut out: Vec<String> = Vec::new();
    for name in value
        .as_array()
        .into_iter()
        .flatten()
        .filter_map(|v| v.as_str())
    {
        if out.len() == MAX_COLLAPSED {
            break;
        }
        let name = lenient_group(name);
        if !out.iter().any(|o| same(o, &name)) {
            out.push(name);
        }
    }
    Ok(out)
}

/// The collapsed groups after one is folded or opened. The empty name is the
/// section of installations without a group.
pub fn toggle_collapsed(
    current: &[String],
    group: &str,
    collapsed: bool,
) -> LauncherResult<Vec<String>> {
    let group = validate_group(group)?;
    let mut out: Vec<String> = current
        .iter()
        .filter(|g| !same(g, &group))
        .cloned()
        .collect();
    if collapsed {
        if out.len() >= MAX_COLLAPSED {
            out.remove(0);
        }
        out.push(group);
    }
    Ok(out)
}

/// The largest `instgroups.json` read (Prism Launcher, MultiMC).
pub const MAX_PRISM_GROUPS_BYTES: u64 = 256 * 1024;

/// Prism Launcher's and MultiMC's `instgroups.json`: each instance folder's
/// group. Format version 1, as Prism's `InstanceList::loadGroupList` reads it:
/// `{"formatVersion": "1", "groups": {"<name>": {"hidden": bool,
/// "instances": ["<folder>", …]}}}`. Anything else is no groups.
pub fn prism_groups(text: &str) -> Vec<(String, String)> {
    let Ok(root) = serde_json::from_str::<serde_json::Value>(text) else {
        return Vec::new();
    };
    let version = root.get("formatVersion");
    let one = version
        .and_then(|v| v.as_str())
        .is_some_and(|v| v.trim() == "1")
        || version.and_then(serde_json::Value::as_i64) == Some(1);
    if !one {
        return Vec::new();
    }
    let Some(groups) = root.get("groups").and_then(|g| g.as_object()) else {
        return Vec::new();
    };
    let mut out: Vec<(String, String)> = Vec::new();
    for (name, group) in groups.iter().take(1024) {
        let name = lenient_group(name);
        if name.is_empty() {
            continue;
        }
        let Some(instances) = group.get("instances").and_then(|i| i.as_array()) else {
            continue;
        };
        for folder in instances.iter().take(4096).filter_map(|v| v.as_str()) {
            // An instance is in one group; the first one named wins.
            if !folder.is_empty() && !out.iter().any(|(f, _)| f == folder) {
                out.push((folder.to_owned(), name.clone()));
            }
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    fn label(id: &str, name: &str) -> InstanceLabel {
        InstanceLabel {
            id: id.to_owned(),
            name: name.to_owned(),
            color: LabelColor::Green,
        }
    }

    fn draft(id: Option<&str>, name: &str) -> LabelDraft {
        LabelDraft {
            id: id.map(str::to_owned),
            name: name.to_owned(),
            color: LabelColor::Violet,
        }
    }

    #[test]
    fn text_loses_control_and_direction_characters() {
        assert_eq!(clean("  С\u{202E}бор\u{2066}ки \u{200F} "), "Сборки");
        assert_eq!(clean("a\n\t b\u{0007}c"), "a bc");
        assert_eq!(clean("\u{FEFF}"), "");
        assert_eq!(clean("PvP  1.8"), "PvP 1.8");
        // Letter and emoji joiners stay.
        assert_eq!(clean("مع الأصدقاء"), "مع الأصدقاء");
        assert_eq!(clean("👨\u{200D}👩"), "👨\u{200D}👩");
    }

    #[test]
    fn groups_are_bounded_and_empty_is_none() {
        assert_eq!(validate_group("  ").unwrap(), "");
        assert_eq!(
            validate_group(&"ж".repeat(MAX_GROUP_CHARS))
                .unwrap()
                .chars()
                .count(),
            40
        );
        assert!(validate_group(&"ж".repeat(MAX_GROUP_CHARS + 1)).is_err());
        assert_eq!(lenient_group(&"x".repeat(5000)).len(), MAX_GROUP_CHARS);
        assert_eq!(spelled("сборки".into(), ["", "Сборки", "Тесты"]), "Сборки");
        assert_eq!(spelled("Новая".into(), ["Сборки"]), "Новая");
    }

    #[test]
    fn labels_keep_ids_and_refuse_duplicates_and_junk() {
        let current = vec![label("a1", "PvP"), label("b2", "Сервер")];
        let out = validate_labels(
            &current,
            vec![draft(Some("b2"), " Сервер 2 "), draft(None, "Записываю")],
        )
        .unwrap();
        assert_eq!(out[0].id, "b2");
        assert_eq!(out[0].name, "Сервер 2");
        assert_eq!(out[0].color, LabelColor::Violet);
        assert!(valid_id(&out[1].id) && out[1].id != "a1" && out[1].id != "b2");
        assert!(validate_labels(&current, vec![draft(None, "pvp"), draft(None, "PVP")]).is_err());
        assert!(validate_labels(&current, vec![draft(Some("zz"), "x")]).is_err());
        assert!(
            validate_labels(
                &current,
                vec![draft(Some("a1"), "x"), draft(Some("a1"), "y")]
            )
            .is_err()
        );
        assert!(validate_labels(&current, vec![draft(None, "\u{202E}")]).is_err());
        assert!(validate_labels(&current, vec![draft(None, &"x".repeat(25))]).is_err());
        let many = (0..=MAX_LABELS)
            .map(|i| draft(None, &format!("m{i}")))
            .collect();
        assert!(validate_labels(&current, many).is_err());
    }

    #[test]
    fn an_installation_carries_known_labels_up_to_three() {
        let known = vec![
            label("a", "1"),
            label("b", "2"),
            label("c", "3"),
            label("d", "4"),
        ];
        let ids = |v: &[&str]| v.iter().map(|s| (*s).to_owned()).collect::<Vec<_>>();
        assert_eq!(
            validate_instance_labels(&known, &ids(&["a", "a", "b"])).unwrap(),
            ids(&["a", "b"])
        );
        assert!(validate_instance_labels(&known, &ids(&["a", "b", "c", "d"])).is_err());
        assert!(validate_instance_labels(&known, &ids(&["x"])).is_err());
    }

    #[test]
    fn files_are_read_leniently() {
        #[derive(Deserialize)]
        struct Instance {
            #[serde(default, deserialize_with = "read_group")]
            group: String,
            #[serde(default, deserialize_with = "read_instance_labels")]
            labels: Vec<String>,
        }
        let i: Instance = serde_json::from_str(
            r#"{"group": "Се\u202Eрвер", "labels": ["a", 5, "A B", "a", "b", "c", "d"]}"#,
        )
        .unwrap();
        assert_eq!(i.group, "Сервер");
        assert_eq!(i.labels, ["a", "b", "c"]);
        let i: Instance = serde_json::from_str(r#"{"group": 7, "labels": "x"}"#).unwrap();
        assert_eq!(i.group, "");
        assert!(i.labels.is_empty());

        #[derive(Deserialize)]
        struct Kept {
            #[serde(deserialize_with = "read_labels")]
            labels: Vec<InstanceLabel>,
            #[serde(deserialize_with = "read_collapsed")]
            collapsed: Vec<String>,
        }
        let k: Kept = serde_json::from_str(
            r##"{"labels": [
                {"id": "a", "name": "PvP", "color": "red"},
                {"id": "a", "name": "Again"},
                {"id": "b", "name": "pvp"},
                {"id": "C!", "name": "Bad id"},
                {"id": "d", "name": ""},
                {"id": "e", "name": "Odd colour", "color": "#ff0000"},
                "junk"
            ], "collapsed": ["Тесты", "тесты", "", 3]}"##,
        )
        .unwrap();
        assert_eq!(k.labels.len(), 2);
        assert_eq!(k.labels[0].color, LabelColor::Red);
        assert_eq!(k.labels[1].color, LabelColor::Grey);
        assert_eq!(k.collapsed, ["Тесты", ""]);
    }

    #[test]
    fn collapsed_groups_toggle() {
        let now = vec!["Тесты".to_owned()];
        assert_eq!(
            toggle_collapsed(&now, "тесты", false).unwrap(),
            Vec::<String>::new()
        );
        assert_eq!(toggle_collapsed(&now, "", true).unwrap(), ["Тесты", ""]);
        assert!(toggle_collapsed(&now, &"x".repeat(41), true).is_err());
        let full: Vec<String> = (0..MAX_COLLAPSED).map(|i| i.to_string()).collect();
        assert_eq!(
            toggle_collapsed(&full, "new", true).unwrap().len(),
            MAX_COLLAPSED
        );
    }

    #[test]
    fn prism_groups_are_read_from_its_format() {
        // As Prism Launcher 9 writes it (InstanceList::saveGroupList).
        let text = r#"{
            "formatVersion": "1",
            "groups": {
                "Modpacks": {"hidden": false, "icon": "", "instances": ["ATM9", "Create"]},
                "PvP": {"hidden": true, "instances": ["1.8.9", "ATM9"]},
                "": {"instances": ["x"]},
                "\u202Ebad": {"instances": ["Bad"]},
                "NoList": {"hidden": false}
            },
            "ungrouped": {"hidden": true}
        }"#;
        let groups = prism_groups(text);
        let of = |f: &str| groups.iter().find(|(k, _)| k == f).map(|(_, g)| g.as_str());
        assert_eq!(of("Create"), Some("Modpacks"));
        assert_eq!(of("1.8.9"), Some("PvP"));
        assert!(of("ATM9").is_some());
        assert_eq!(of("Bad"), Some("bad"));
        assert_eq!(of("x"), None);
        assert_eq!(
            prism_groups(r#"{"formatVersion": 1, "groups": {"A": {"instances": ["i"]}}}"#).len(),
            1
        );
        assert!(
            prism_groups(r#"{"formatVersion": "2", "groups": {"A": {"instances": ["i"]}}}"#)
                .is_empty()
        );
        assert!(prism_groups("not json").is_empty());
        assert!(prism_groups(r#"{"formatVersion": "1", "groups": []}"#).is_empty());
        assert!(prism_groups("[]").is_empty());
    }
}
