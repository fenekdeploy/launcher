//! How FTB Quests draws a chapter's map: its theme file
//! (`assets/ftbquests/ftb_quests_theme.txt`, which a pack may replace) names
//! the background texture and its tint, the colours of quests by state and of
//! the lines between them; each quest shape is three textures under
//! `assets/ftbquests/textures/shapes/<shape>/`. The launcher draws the map the
//! same way from the same files. The theme is a mod's or a pack's text: lines,
//! values and references are bounded, and textures are decoded and written
//! again like the item icons.

use std::collections::{BTreeMap, HashMap};

use serde::Serialize;

use crate::advancements::sources::resource_id;

/// The theme file, at most.
pub const MAX_THEME: u64 = 64 * 1024;
/// A theme line, at most.
const MAX_LINE: usize = 1_024;
/// `{{name}}` references followed inside each other, at most.
const MAX_REFERENCES: usize = 4;
/// Where the theme is.
pub const THEME_FILE: &str = "assets/ftbquests/ftb_quests_theme.txt";
/// The parts each shape is drawn from.
pub const SHAPE_PARTS: [&str; 3] = ["shape", "background", "outline"];

/// A colour as CSS wants it.
fn css(argb: u32) -> String {
    let a = (argb >> 24) & 0xff;
    let r = (argb >> 16) & 0xff;
    let g = (argb >> 8) & 0xff;
    let b = argb & 0xff;
    let alpha = f64::from(a) / 255.0;
    format!("rgba({r}, {g}, {b}, {alpha:.3})")
}

/// `#AARRGGBB` or `#RRGGBB` (opaque) as a CSS colour.
pub fn colour(text: &str) -> Option<String> {
    let hex = text.trim().strip_prefix('#')?;
    if !hex.bytes().all(|b| b.is_ascii_hexdigit()) {
        return None;
    }
    let value = u32::from_str_radix(hex, 16).ok()?;
    match hex.len() {
        6 => Some(css(0xff00_0000 | value)),
        8 => Some(css(value)),
        _ => None,
    }
}

/// The colours of the map.
#[derive(Debug, Clone, Serialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct Colours {
    pub done: String,
    pub started: String,
    pub not_started: String,
    pub locked: String,
    pub line_done: String,
    pub line_open: String,
    pub line_locked: String,
}

impl Default for Colours {
    /// FTB Quests' own.
    fn default() -> Self {
        Self {
            done: css(0xC856_FF56),
            started: css(0xC800_FFFF),
            not_started: css(0x96FF_FFFF),
            locked: css(0xFF99_9999),
            line_done: css(0xFF64_DC64),
            line_open: css(0xB4CC_A3A3),
            line_locked: css(0x64CC_A3A3),
        }
    }
}

/// A shape's three textures as `data:image/png` URLs.
#[derive(Debug, Clone, Serialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct Shape {
    pub shape: String,
    pub background: String,
    pub outline: String,
}

/// How the map is drawn.
#[derive(Debug, Clone, Serialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct Look {
    /// The background texture, tiled.
    pub background: Option<String>,
    /// The side of one tile at the game's scale.
    pub tile: u32,
    /// The background's tint (its alpha shows how much of it).
    pub tint: String,
    pub colours: Colours,
    /// By shape name.
    pub shapes: BTreeMap<String, Shape>,
}

/// The `[*]` part of a theme file: `key: value` lines.
pub fn properties(text: &str) -> HashMap<String, String> {
    let mut out = HashMap::new();
    let mut general = true;
    for line in text.lines().take(2_000) {
        let line = line.trim();
        if line.len() > MAX_LINE || line.is_empty() || line.starts_with("//") {
            continue;
        }
        if line.starts_with('[') {
            // Parts for one chapter or quest follow `[...]`; the launcher
            // draws with the general one.
            general = line == "[*]";
            continue;
        }
        if !general {
            continue;
        }
        if let Some((key, value)) = line.split_once(':') {
            let key = key.trim();
            if !key.is_empty()
                && key.len() <= 64
                && key.bytes().all(|b| b.is_ascii_alphanumeric() || b == b'_')
            {
                out.insert(key.to_owned(), value.trim().to_owned());
            }
        }
    }
    out
}

/// A property with its `{{name}}` references filled in.
pub fn value(props: &HashMap<String, String>, key: &str) -> Option<String> {
    let mut text = props.get(key)?.clone();
    for _ in 0..MAX_REFERENCES {
        let Some(start) = text.find("{{") else {
            return Some(text);
        };
        let end = start + text[start..].find("}}")?;
        let name = text[start + 2..end].trim();
        let inner = props.get(name).cloned().unwrap_or_default();
        text.replace_range(start..end + 2, &inner);
        if text.len() > MAX_LINE * 4 {
            return None;
        }
    }
    (!text.contains("{{")).then_some(text)
}

/// The background: its texture's file name in the assets, its tint and
/// tile side, from `background: <texture>; color=#AARRGGBB; tile_size=64`.
pub fn background(props: &HashMap<String, String>) -> Option<(String, String, u32)> {
    let text = value(props, "background")?;
    let mut parts = text.split(';').map(str::trim);
    let texture = resource_id(parts.next()?)?;
    let (namespace, path) = texture.split_once(':')?;
    if !path.ends_with(".png") {
        return None;
    }
    let mut tint = css(0xFFFF_FFFF);
    let mut tile = 64;
    for part in parts {
        if let Some(c) = part.strip_prefix("color=").and_then(colour) {
            tint = c;
        } else if let Some(t) = part
            .strip_prefix("tile_size=")
            .and_then(|t| t.trim().parse::<u32>().ok())
        {
            tile = t.clamp(8, 512);
        }
    }
    Some((format!("assets/{namespace}/{path}"), tint, tile))
}

/// The map's colours from the theme, FTB Quests' own where it has none.
pub fn colours(props: &HashMap<String, String>) -> Colours {
    let mut out = Colours::default();
    let pick = |key: &str, into: &mut String| {
        if let Some(c) = value(props, key).as_deref().and_then(colour) {
            *into = c;
        }
    };
    pick("quest_completed_color", &mut out.done);
    pick("quest_started_color", &mut out.started);
    pick("quest_not_started_color", &mut out.not_started);
    pick("quest_locked_color", &mut out.locked);
    pick("dependency_line_completed_color", &mut out.line_done);
    pick("dependency_line_uncompleted_color", &mut out.line_open);
    pick("dependency_line_unavailable_color", &mut out.line_locked);
    out
}

/// The file of one part of a shape.
pub fn shape_file(shape: &str, part: &str) -> Option<String> {
    (!shape.is_empty()
        && shape.len() <= 32
        && shape.bytes().all(|b| b.is_ascii_lowercase() || b == b'_'))
    .then(|| format!("assets/ftbquests/textures/shapes/{shape}/{part}.png"))
}

#[cfg(test)]
mod tests {
    use super::*;

    const THEME: &str = "[*]
background:          ftblibrary:textures/gui/background_squares.png; color=#DCFFFFFF; tile_size=64
widget_border:     #1B1D1E
button:                hollow_rectangle:{{widget_border}}
quest_completed_color:              #C856FF56
quest_locked_color:                 #999999
dependency_line_completed_color:    {{quest_completed_color}}
self: {{self}}
[chapter 1385B715792E61A1]
quest_completed_color: #FF0000FF
";

    #[test]
    fn a_theme_gives_the_background_and_colours() {
        let props = properties(THEME);
        assert_eq!(
            background(&props),
            Some((
                "assets/ftblibrary/textures/gui/background_squares.png".to_owned(),
                "rgba(255, 255, 255, 0.863)".to_owned(),
                64
            ))
        );
        assert_eq!(
            value(&props, "button").as_deref(),
            Some("hollow_rectangle:#1B1D1E")
        );
        // A reference to itself stops after a few rounds.
        assert_eq!(value(&props, "self"), None);
        let c = colours(&props);
        // The general part only: a chapter's own part does not change it.
        assert_eq!(c.done, "rgba(86, 255, 86, 0.784)");
        assert_eq!(c.locked, "rgba(153, 153, 153, 1.000)");
        assert_eq!(c.line_done, c.done);
        assert_eq!(c.started, Colours::default().started);
    }

    #[test]
    fn junk_themes_give_the_defaults() {
        assert_eq!(colour("#12"), None);
        assert_eq!(colour("#GGGGGGGG"), None);
        assert_eq!(colour("red"), None);
        let props =
            properties("background: ../../etc/passwd; color=#zz\nquest_locked_color: url(x)\n");
        assert_eq!(background(&props), None);
        assert_eq!(colours(&props), Colours::default());
        let props = properties("background: a:b.txt");
        assert_eq!(background(&props), None);
        let props = properties("background: a:b.png; tile_size=999999");
        assert_eq!(background(&props).map(|b| b.2), Some(512));
        assert_eq!(
            shape_file("circle", "shape").as_deref(),
            Some("assets/ftbquests/textures/shapes/circle/shape.png")
        );
        assert_eq!(shape_file("../x", "shape"), None);
        assert_eq!(shape_file("", "shape"), None);
    }
}
