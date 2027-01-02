//! A touch layout made in another launcher, read into ours.
//! Three families of files are known: the PojavLauncher one (Amethyst,
//! MojoLauncher and the first Zalith Launcher keep it), Zalith Launcher 2 and Fold Craft
//! Launcher.
//!
//! The file comes from anyone: its size, its lists, its numbers and its formulas are
//! bounded, only known keys and cleaned words leave it, and what comes out is our own
//! file's JSON, which the game screen reads as it reads any other. Where a button goes is
//! counted for this phone's screen, since these launchers place a button by the screen.
use std::io::Read;

use serde_json::{Map, Value, json};

/// Longest file taken: a shared layout with its own styles and pictures passes 2 MB.
pub const MAX_BYTES: usize = 8 * 1024 * 1024;
/// Buttons read from one file, over all its layers, drawers and groups: every pair of
/// them is compared (`apart`).
const MAX_BUTTONS: usize = 400;
/// Values in a file: reading takes a hundred times the memory of a file of tiny ones.
const MAX_VALUES: usize = 200_000;
/// Files in an archive with a layout: it holds the layout and its pictures.
const MAX_ZIP_FILES: usize = 4000;
/// `TouchLayout.MAX_KEYS`, `MAX_TOGETHER` and `MAX_LABEL`.
pub(crate) const MAX_KEYS: usize = 24;
const MAX_TOGETHER: usize = 3;
const MAX_LABEL: usize = 10;
const MAX_LOST: usize = 40;
const MIN_SIZE: f64 = 0.6;
const MAX_SIZE: f64 = 1.8;
/// The game screen's own sizes and its safe area's edge (`TouchControls.kt`), in dp.
const EDGE: f64 = 14.0;
const MAIN: f64 = 50.0;
const SMALL: f64 = 34.0;
const ATTACK: f64 = 56.0;
const STICK: f64 = 122.0;

const MOUSE_LEFT: i64 = 10_000;
const MOUSE_RIGHT: i64 = 10_001;
const MOUSE_MIDDLE: i64 = 10_002;
const WHEEL_UP: i64 = 10_003;
const WHEEL_DOWN: i64 = 10_004;
const KEY_W: i64 = 51;
const KEY_A: i64 = 29;
const KEY_S: i64 = 47;
const KEY_D: i64 = 32;

/// The phone's screen held sideways: its size and cut-outs in dp, and pixels to a dp.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Screen {
    pub width: f64,
    pub height: f64,
    pub left: f64,
    pub top: f64,
    pub right: f64,
    pub bottom: f64,
    pub density: f64,
}

impl Screen {
    fn right_size(&self) -> bool {
        let edge = |v: f64| (0.0..=200.0).contains(&v);
        self.width - self.left - self.right >= 200.0
            && self.height - self.top - self.bottom >= 100.0
            && (300.0..=4000.0).contains(&self.width)
            && (200.0..=4000.0).contains(&self.height)
            && (0.5..=8.0).contains(&self.density)
            && [self.left, self.top, self.right, self.bottom]
                .into_iter()
                .all(edge)
    }

    /// A point of the whole screen as a share of the game screen's safe area.
    fn share(&self, x: f64, y: f64) -> (f64, f64) {
        let (l, t) = (self.left + EDGE, self.top + EDGE);
        let (w, h) = (
            self.width - self.right - EDGE - l,
            self.height - self.bottom - EDGE - t,
        );
        (((x - l) / w).clamp(0.0, 1.0), ((y - t) / h).clamp(0.0, 1.0))
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Family {
    Pojav,
    Zalith,
    Fcl,
}

impl Family {
    /// The launcher's own name, as its makers write it.
    pub fn name(self) -> &'static str {
        match self {
            Self::Pojav => "PojavLauncher",
            Self::Zalith => "Zalith Launcher",
            Self::Fcl => "FCL",
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Refusal {
    /// Not a layout of a launcher known here.
    NotALayout,
    /// A layout of a known launcher in a format newer than those read here.
    Newer(Family),
    /// A layout with no button that could be taken over.
    Empty,
}

#[derive(Debug, Clone, PartialEq)]
pub struct Imported {
    pub family: Family,
    /// Our own file (`launcher-touch.json`).
    pub layout: Value,
    /// The words on the buttons that have nothing like them here, or no room.
    pub lost: Vec<String>,
}

/// Where a button is shown: in the world, in the game's menus.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
struct Shown {
    game: bool,
    menus: bool,
}

/// A button of another launcher, its middle and size in dp.
#[derive(Debug, Clone, PartialEq)]
struct Button {
    name: String,
    keys: Vec<i64>,
    x: f64,
    y: f64,
    size: f64,
    opacity: f64,
    toggle: bool,
    shown: Shown,
    /// It does something that has no key here (hides the buttons, moves a cursor).
    other: bool,
    /// It opens from another button, so it is not on the screen by itself.
    folded: bool,
}

impl Found {
    fn full(&self) -> bool {
        self.buttons.len() >= MAX_BUTTONS
    }

    fn add(&mut self, button: Option<Button>) {
        if !self.full() {
            self.buttons.extend(button);
        }
    }
}

#[derive(Debug, Default)]
struct Found {
    buttons: Vec<Button>,
    /// The joystick, or the cross drawn as one control: its middle, size and look.
    stick: Option<(f64, f64, f64, bool)>,
}

/// Reads another launcher's file for this screen.
pub fn import(bytes: &[u8], screen: Screen) -> Result<Imported, Refusal> {
    if bytes.len() > MAX_BYTES || !screen.right_size() {
        return Err(Refusal::NotALayout);
    }
    let unpacked;
    let bytes = if bytes.starts_with(b"PK\x03\x04") {
        unpacked = from_zip(bytes).ok_or(Refusal::NotALayout)?;
        &unpacked
    } else {
        bytes
    };
    let values = bytes.iter().filter(|b| matches!(b, b'{' | b'[' | b','));
    if values.count() > MAX_VALUES {
        return Err(Refusal::NotALayout);
    }
    let text = String::from_utf8_lossy(bytes);
    let Ok(Value::Object(json)) = serde_json::from_str(text.trim_start_matches('\u{feff}')) else {
        return Err(Refusal::NotALayout);
    };
    let (family, found) = if json.contains_key("mControlDataList") {
        (Family::Pojav, pojav(&json, screen)?)
    } else if json.contains_key("layers") {
        (Family::Zalith, zalith(&json, screen)?)
    } else if json.contains_key("viewGroups") {
        (Family::Fcl, fcl(&json, screen)?)
    } else {
        return Err(Refusal::NotALayout);
    };
    let (layout, lost) = ours(found, screen).ok_or(Refusal::Empty)?;
    Ok(Imported {
        family,
        layout,
        lost,
    })
}

/// MojoLauncher keeps a layout with pictures as a ZIP with `layout.json` in it.
fn from_zip(bytes: &[u8]) -> Option<Vec<u8>> {
    // Counted first: the archive's whole list is made before it can be asked how long it is.
    let listed = bytes.windows(4).filter(|w| w == b"PK\x01\x02").count();
    if listed > MAX_ZIP_FILES {
        return None;
    }
    let mut zip = zip::ZipArchive::new(std::io::Cursor::new(bytes)).ok()?;
    let entry = zip.by_name("layout.json").ok()?;
    let mut out = Vec::new();
    entry
        .take(MAX_BYTES as u64 + 1)
        .read_to_end(&mut out)
        .ok()?;
    (out.len() <= MAX_BYTES).then_some(out)
}

fn list<'a>(json: &'a Map<String, Value>, key: &str) -> &'a [Value] {
    let all = json.get(key).and_then(Value::as_array);
    let all = all.map_or(&[][..], Vec::as_slice);
    &all[..all.len().min(MAX_BUTTONS)]
}

fn number(json: &Map<String, Value>, key: &str) -> Option<f64> {
    json.get(key)?.as_f64().filter(|v| v.is_finite())
}

fn flag(json: &Map<String, Value>, key: &str, usual: bool) -> bool {
    json.get(key).and_then(Value::as_bool).unwrap_or(usual)
}

fn word<'a>(json: &'a Map<String, Value>, key: &str) -> &'a str {
    json.get(key).and_then(Value::as_str).unwrap_or_default()
}

fn word_of<'a>(json: &'a Value, key: &str) -> &'a str {
    json.get(key).and_then(Value::as_str).unwrap_or_default()
}

/// A stranger's words made fit to show: one line, nothing that turns the text around.
pub(crate) fn cleaned(text: &str, most: usize) -> String {
    let line: String = text
        .chars()
        .take(200)
        .map(|c| if c.is_whitespace() { ' ' } else { c })
        .filter(|c| !c.is_control() && !hidden(*c))
        .collect();
    let line = line.split_whitespace().collect::<Vec<_>>().join(" ");
    let cut: String = line.chars().take(most).collect();
    cut.trim_end().to_owned()
}

fn hidden(c: char) -> bool {
    matches!(c, '\u{ad}' | '\u{61c}' | '\u{180e}' | '\u{200b}'..='\u{200f}' | '\u{2028}'..='\u{202e}'
        | '\u{2060}'..='\u{206f}' | '\u{feff}' | '\u{fff9}'..='\u{fffb}' | '\u{e0000}'..='\u{e007f}')
}

// ---- PojavLauncher, Amethyst, MojoLauncher, the first Zalith Launcher ----

/// The newest format of the family: 9, MojoLauncher's, whose keys are Android's.
const POJAV_NEWEST: f64 = 9.0;

fn pojav(json: &Map<String, Value>, screen: Screen) -> Result<Found, Refusal> {
    let version = number(json, "version").unwrap_or(1.0);
    if version > POJAV_NEWEST {
        return Err(Refusal::Newer(Family::Pojav));
    }
    let android = version >= 9.0;
    let mut found = Found::default();
    for one in list(json, "mControlDataList") {
        found.add(pojav_button(one, screen, android));
    }
    for drawer in list(json, "mDrawerDataList") {
        for one in drawer
            .as_object()
            .map_or(&[][..], |d| list(d, "buttonProperties"))
        {
            if found.full() {
                break;
            }
            found.add(pojav_button(one, screen, android).map(|b| Button { folded: true, ..b }));
        }
    }
    found.stick = list(json, "mJoystickDataList")
        .iter()
        .find_map(|one| pojav_button(one, screen, android))
        .map(|b| (b.x, b.y, b.size, false));
    Ok(found)
}

fn pojav_button(one: &Value, screen: Screen, android: bool) -> Option<Button> {
    let one = one.as_object()?;
    let side = |key: &str| {
        number(one, key)
            .filter(|v| (1.0..=2000.0).contains(v))
            .unwrap_or(50.0)
    };
    let (w, h) = (side("width"), side("height"));
    let d = screen.density;
    let names = Names {
        width: w * d,
        height: h * d,
        screen_width: screen.width * d,
        screen_height: screen.height * d,
        density: d,
    };
    // A formula of the screen from format 2 on, pixels of the maker's phone before it.
    let at = |formula: &str, plain: &str| {
        let text = word(one, formula);
        if text.is_empty() {
            number(one, plain)
        } else {
            formula_value(text, &names)
        }
    };
    let (left, top) = (at("dynamicX", "x")? / d, at("dynamicY", "y")? / d);
    let mut other = false;
    let mut keys = Vec::new();
    let codes = one.get("keycodes").and_then(Value::as_array);
    for code in codes.into_iter().flatten().take(8) {
        let Some(code) = code.as_i64() else { continue };
        match code {
            0 => {}
            -3 => keys.push(MOUSE_LEFT),
            -4 => keys.push(MOUSE_RIGHT),
            -6 => keys.push(MOUSE_MIDDLE),
            -7 => keys.push(WHEEL_UP),
            -8 => keys.push(WHEEL_DOWN),
            c if c > 0 => match if android { known(c) } else { from_glfw(c) } {
                Some(key) => keys.push(key),
                None => other = true,
            },
            // The keyboard and the launcher's menu: the game screen has its own.
            -1 | -9 => {}
            _ => other = true,
        }
    }
    let shown = Shown {
        game: flag(one, "displayInGame", true),
        menus: flag(one, "displayInMenu", true),
    };
    if keys.is_empty() && !other && !one.contains_key("forwardLock") {
        return None;
    }
    Some(Button {
        name: cleaned(word(one, "name"), 40),
        keys,
        x: left + w / 2.0,
        y: top + h / 2.0,
        size: w.min(h),
        opacity: number(one, "opacity").unwrap_or(1.0),
        toggle: flag(one, "isToggle", false),
        shown,
        other,
        folded: false,
    })
}

// ---- Zalith Launcher 2 ----

const ZALITH_NEWEST: f64 = 12.0;

fn zalith(json: &Map<String, Value>, screen: Screen) -> Result<Found, Refusal> {
    let version = number(json, "editorVersion").unwrap_or(1.0);
    if version > ZALITH_NEWEST {
        return Err(Refusal::Newer(Family::Zalith));
    }
    // The first format counted places in thousandths, the later ones in ten-thousandths.
    let whole = if version < 2.0 { 1000.0 } else { 10_000.0 };
    let mut found = Found::default();
    for layer in list(json, "layers") {
        let Some(layer) = layer.as_object() else {
            continue;
        };
        let folded = flag(layer, "hide", false);
        let outer = shown(word(layer, "visibilityType"));
        for one in list(layer, "normalButtons") {
            if found.full() {
                break;
            }
            let Some(b) = zalith_button(one, screen, whole) else {
                continue;
            };
            found.add(Some(Button {
                folded,
                shown: Shown {
                    game: b.shown.game && outer.game,
                    menus: b.shown.menus && outer.menus,
                },
                ..b
            }));
        }
        for one in list(layer, "joystickButtons") {
            let Some(one) = one.as_object() else { continue };
            let size = number(one, "sizePercentage")
                .unwrap_or(3000.0)
                .clamp(500.0, 10_000.0)
                / 10_000.0
                * screen.height;
            if let (None, Some((x, y))) = (found.stick, placed(one, screen, whole, size, size)) {
                found.stick = Some((x, y, size, false));
            }
        }
    }
    Ok(found)
}

/// The middle of a control placed by its share of the room the screen leaves it.
fn placed(
    one: &Map<String, Value>,
    screen: Screen,
    whole: f64,
    w: f64,
    h: f64,
) -> Option<(f64, f64)> {
    let at = one.get("position")?.as_object()?;
    Some(middle(
        number(at, "x")? / whole,
        number(at, "y")? / whole,
        screen,
        w,
        h,
    ))
}

fn middle(x: f64, y: f64, screen: Screen, w: f64, h: f64) -> (f64, f64) {
    (
        x.clamp(0.0, 1.0) * (screen.width - w) + w / 2.0,
        y.clamp(0.0, 1.0) * (screen.height - h) + h / 2.0,
    )
}

fn shown(word: &str) -> Shown {
    match word.to_ascii_lowercase().as_str() {
        "in_game" => Shown {
            game: true,
            menus: false,
        },
        "in_menu" | "menu" => Shown {
            game: false,
            menus: true,
        },
        _ => Shown {
            game: true,
            menus: true,
        },
    }
}

fn zalith_button(one: &Value, screen: Screen, whole: f64) -> Option<Button> {
    let one = one.as_object()?;
    let name = match one.get("text") {
        Some(Value::String(text)) => text.as_str(),
        Some(Value::Object(text)) => word(text, "default"),
        _ => "",
    };
    let empty = Map::new();
    let size = one
        .get("buttonSize")
        .and_then(Value::as_object)
        .unwrap_or(&empty);
    let side = |share: &str, reference: &str, dp: &str| {
        let v = if word(size, "type").eq_ignore_ascii_case("percentage") {
            let of = if word(size, reference).eq_ignore_ascii_case("screen_width") {
                screen.width
            } else {
                screen.height
            };
            number(size, share).map(|v| v / 10_000.0 * of)
        } else {
            number(size, dp)
        };
        v.unwrap_or(50.0).clamp(10.0, 600.0)
    };
    let w = side("widthPercentage", "widthReference", "widthDp");
    let h = side("heightPercentage", "heightReference", "heightDp");
    let (x, y) = placed(one, screen, whole, w, h)?;
    let mut keys = Vec::new();
    let mut other = false;
    for event in list(one, "clickEvents").iter().take(8) {
        let Some(event) = event.as_object() else {
            continue;
        };
        let key = word(event, "key");
        if word(event, "type") == "key" || key.starts_with("GLFW_") {
            match glfw_name(key) {
                Some(key) => keys.push(key),
                None => other = true,
            }
        } else if key.starts_with("launcher.event.scroll_up") {
            keys.push(WHEEL_UP);
        } else if key.starts_with("launcher.event.scroll_down") {
            keys.push(WHEEL_DOWN);
        } else if !matches!(
            key,
            "launcher.event.switch_im" | "launcher.event.switch_menu"
        ) {
            other = true;
        }
    }
    if keys.is_empty() && !other {
        return None;
    }
    Some(Button {
        name: cleaned(name, 40),
        keys,
        x,
        y,
        size: w.min(h),
        opacity: 1.0,
        toggle: flag(one, "isToggleable", false),
        shown: shown(word(one, "visibilityType")),
        other,
        folded: false,
    })
}

// ---- Fold Craft Launcher ----

const FCL_NEWEST: f64 = 21.0;

fn fcl(json: &Map<String, Value>, screen: Screen) -> Result<Found, Refusal> {
    if number(json, "controllerVersion").unwrap_or(1.0) > FCL_NEWEST {
        return Err(Refusal::Newer(Family::Fcl));
    }
    let groups = list(json, "viewGroups");
    // A layout may start with a menu alone and open its controls from there: then the
    // group with the most controls is the one to take.
    let open = |group: &Value| !word_of(group, "visibility").eq_ignore_ascii_case("invisible");
    let controls = |group: &Value| {
        let part = |key: &str| {
            let all = group["viewData"][key].as_array();
            all.map_or(&[][..], |all| &all[..all.len().min(MAX_BUTTONS)])
        };
        let mut known = Vec::new();
        let mut keys = 0;
        for b in part("buttonList")
            .iter()
            .filter_map(|b| fcl_button(b, screen))
        {
            keys += b.keys.len();
            known.extend(
                (b.keys.len() == 1)
                    .then(|| control(b.keys[0]))
                    .flatten()
                    .map(|c| c.0),
            );
        }
        known.sort_unstable();
        known.dedup();
        let walk = if part("directionList").is_empty() {
            0
        } else {
            10
        };
        // A whole keyboard on the screen is for typing.
        let play = if keys > 2 * MAX_KEYS {
            0
        } else {
            walk + known.len()
        };
        (play, keys)
    };
    let main = if groups.iter().any(|g| open(g) && controls(g).1 > 0) {
        None
    } else {
        (0..groups.len()).max_by_key(|i| controls(&groups[*i]))
    };
    let mut found = Found::default();
    for (i, group) in groups.iter().enumerate() {
        let folded = !open(group) && main != Some(i);
        let Some(group) = group.as_object() else {
            continue;
        };
        let Some(data) = group.get("viewData").and_then(Value::as_object) else {
            continue;
        };
        for one in list(data, "buttonList") {
            if found.full() {
                break;
            }
            found.add(fcl_button(one, screen).map(|b| Button { folded, ..b }));
        }
        for one in list(data, "directionList") {
            let at = one
                .as_object()
                .and_then(|one| one.get("baseInfo"))
                .and_then(Value::as_object);
            if let (None, false, Some((x, y, size))) =
                (found.stick, folded, at.and_then(|at| fcl_place(at, screen)))
            {
                // The look of the cross or of a joystick is kept in a list of styles.
                let style = one.get("style").and_then(Value::as_str).unwrap_or_default();
                let rocker = list(json, "directionStyles").iter().any(|s| {
                    s["name"].as_str() == Some(style) && s["styleType"].as_str() == Some("ROCKER")
                });
                found.stick = Some((x, y, size, !rocker));
            }
        }
    }
    Ok(found)
}

fn fcl_place(at: &Map<String, Value>, screen: Screen) -> Option<(f64, f64, f64)> {
    let side = |share: &str, dp: &str| {
        let v = if word(at, "sizeType").eq_ignore_ascii_case("percentage") {
            at.get(share).and_then(Value::as_object).and_then(|share| {
                let of = if word(share, "reference").eq_ignore_ascii_case("screen_width") {
                    screen.width
                } else {
                    screen.height
                };
                number(share, "size").map(|v| v / 1000.0 * of)
            })
        } else {
            number(at, dp)
        };
        v.unwrap_or(50.0).clamp(10.0, 600.0)
    };
    let (w, h) = (
        side("percentageWidth", "absoluteWidth"),
        side("percentageHeight", "absoluteHeight"),
    );
    let (x, y) = middle(
        number(at, "xPosition")? / 1000.0,
        number(at, "yPosition")? / 1000.0,
        screen,
        w,
        h,
    );
    Some((x, y, w.min(h)))
}

fn fcl_button(one: &Value, screen: Screen) -> Option<Button> {
    let one = one.as_object()?;
    let at = one.get("baseInfo")?.as_object()?;
    let (x, y, size) = fcl_place(at, screen)?;
    let events = one.get("event")?.as_object()?;
    let mut keys = Vec::new();
    let (mut other, mut toggle) = (false, false);
    // A button may do one thing held and another tapped: the first with keys is taken.
    for kind in [
        "pressEvent",
        "clickEvent",
        "longPressEvent",
        "doubleClickEvent",
    ] {
        let Some(event) = events.get(kind).and_then(Value::as_object) else {
            continue;
        };
        other |= ["openMenu", "switchTouchMode"]
            .iter()
            .any(|k| flag(event, k, false))
            || !list(event, "bindViewGroup").is_empty()
            || !word(event, "outputText").is_empty();
        if !keys.is_empty() {
            continue;
        }
        for code in list(event, "outputKeycodes").iter().take(8) {
            match code.as_i64().and_then(from_linux) {
                Some(key) => keys.push(key),
                None => other = true,
            }
        }
        toggle = !keys.is_empty() && flag(event, "autoKeep", false);
    }
    if keys.is_empty() && !other {
        return None;
    }
    Some(Button {
        name: cleaned(word(one, "text"), 40),
        keys,
        x,
        y,
        size,
        opacity: 1.0,
        toggle,
        shown: shown(word(at, "visibilityType")),
        other,
        folded: false,
    })
}

// ---- into our own file ----

/// The control of ours that a key alone stands for, and its usual size.
fn control(key: i64) -> Option<(&'static str, f64)> {
    Some(match key {
        62 => ("jump", MAIN),
        59 => ("sneak", MAIN),
        113 => ("sprint", MAIN),
        MOUSE_LEFT => ("attack", ATTACK),
        MOUSE_RIGHT => ("use", MAIN),
        33 => ("inventory", SMALL),
        48 => ("chat", SMALL),
        135 => ("view", SMALL),
        111 => ("pause", SMALL),
        // The buttons of "More", at the usual size of a button when they are out of it.
        45 => ("drop", MAIN),
        34 => ("swap", MAIN),
        61 => ("players", MAIN),
        MOUSE_MIDDLE => ("pick", MAIN),
        132 => ("screenshot", MAIN),
        131 => ("hideHud", MAIN),
        _ => return None,
    })
}

/// Our controls that a layout without them hides. Pause and "More" stay: they are the way
/// to the menu and to what the layout has no button for.
const HIDDEN: [&str; 7] = ["jump", "sneak", "sprint", "attack", "use", "chat", "view"];

fn sized(size: f64, usual: f64) -> f64 {
    rounded((size / usual).clamp(MIN_SIZE, MAX_SIZE))
}

/// Four digits are finer than a finger, and keep the file and its code short.
fn rounded(v: f64) -> f64 {
    (v * 10_000.0).round() / 10_000.0
}

fn place(x: f64, y: f64, size: f64, opacity: f64, screen: Screen) -> Map<String, Value> {
    let (x, y) = screen.share(x, y);
    let mut one = Map::new();
    one.insert("x".into(), json!(rounded(x)));
    one.insert("y".into(), json!(rounded(y)));
    one.insert("size".into(), json!(size));
    if opacity < 1.0 {
        one.insert("opacity".into(), json!(rounded(opacity.max(0.3))));
    }
    one
}

/// The cross made of four buttons: taken as one control when all four are there.
fn cross(buttons: &mut [Button]) -> Option<(f64, f64, f64, bool)> {
    let at = |key: i64| {
        buttons
            .iter()
            .position(|b| b.keys == [key] && b.shown.game && !b.folded)
    };
    let four = [at(KEY_W)?, at(KEY_A)?, at(KEY_S)?, at(KEY_D)?];
    let (mut low, mut high) = ((f64::MAX, f64::MAX), (f64::MIN, f64::MIN));
    for b in four.map(|i| &buttons[i]) {
        let half = b.size / 2.0;
        low = (low.0.min(b.x - half), low.1.min(b.y - half));
        high = (high.0.max(b.x + half), high.1.max(b.y + half));
    }
    Some((
        (low.0 + high.0) / 2.0,
        (low.1 + high.1) / 2.0,
        (high.0 - low.0).max(high.1 - low.1),
        true,
    ))
}

/// The size a button gets here, in dp.
fn drawn(b: &Button) -> f64 {
    let usual = match b.keys[..] {
        [key] => control(key).map_or(MAIN, |c| c.1),
        _ => MAIN,
    };
    sized(b.size, usual) * usual
}

/// Two buttons may lie this near, as a share of their size: a finger still tells them apart.
const CLOSE: f64 = 0.8;

/// The game screen keeps an edge that the other launchers do not, so a row at the very
/// edge moves in, onto the next one. Buttons that did not touch before are moved apart.
fn apart(buttons: &mut [Button], screen: Screen) {
    let before = buttons.to_vec();
    let on_screen = |b: &Button| !b.folded && !b.keys.is_empty() && b.shown.game;
    let bring_in = |b: &mut Button| {
        let half = drawn(b) / 2.0 + EDGE;
        let within = |v: f64, low: f64, high: f64| v.min(high - half).max(low + half);
        b.x = within(b.x, screen.left, screen.width - screen.right);
        b.y = within(b.y, screen.top, screen.height - screen.bottom);
    };
    buttons.iter_mut().for_each(bring_in);
    let middle = (screen.width / 2.0, screen.height / 2.0);
    for _ in 0..8 {
        let mut moved = false;
        for i in 0..buttons.len() {
            for j in i + 1..buttons.len() {
                let (a, b) = (&before[i], &before[j]);
                let touched =
                    (a.x - b.x).abs().max((a.y - b.y).abs()) < (a.size + b.size) / 2.0 - 1.0;
                if touched || !on_screen(a) || !on_screen(b) {
                    continue;
                }
                let need = (drawn(a) + drawn(b)) / 2.0;
                let (dx, dy) = (
                    (buttons[i].x - buttons[j].x).abs(),
                    (buttons[i].y - buttons[j].y).abs(),
                );
                if dx.max(dy) >= need * CLOSE {
                    continue;
                }
                // The one nearer the middle gives way, along the side they stood apart by.
                if (a.x - b.x).abs() > (a.y - b.y).abs() {
                    let far = (a.x - middle.0).abs() >= (b.x - middle.0).abs();
                    let (goes, stays) = if far { (j, i) } else { (i, j) };
                    let side = (before[goes].x - before[stays].x).signum();
                    buttons[goes].x = buttons[stays].x + side * need;
                } else {
                    let far = (a.y - middle.1).abs() >= (b.y - middle.1).abs();
                    let (goes, stays) = if far { (j, i) } else { (i, j) };
                    let side = (before[goes].y - before[stays].y).signum();
                    buttons[goes].y = buttons[stays].y + side * need;
                }
                moved = true;
            }
        }
        buttons.iter_mut().for_each(bring_in);
        if !moved {
            break;
        }
    }
}

fn ours(mut found: Found, screen: Screen) -> Option<(Value, Vec<String>)> {
    let walks = |b: &Button| {
        !b.keys.is_empty()
            && b.keys
                .iter()
                .all(|k| [KEY_W, KEY_A, KEY_S, KEY_D].contains(k))
    };
    // Some layouts push a button off the screens it is not for.
    found.buttons.retain(|b| {
        let (half, wide, high) = (b.size / 2.0, screen.width, screen.height);
        b.size.is_finite()
            && (-half..=wide + half).contains(&b.x)
            && (-half..=high + half).contains(&b.y)
    });
    let sound = |s: &(f64, f64, f64, bool)| [s.0, s.1, s.2].iter().all(|v| v.is_finite());
    let stick = found
        .stick
        .filter(sound)
        .or_else(|| cross(&mut found.buttons));
    if stick.is_some() {
        // The keys to walk, slantwise ones too, are the cross and the joystick themselves.
        found.buttons.retain(|b| !walks(b));
    }
    let mut controls = Map::new();
    let mut keys = Vec::new();
    let mut lost = Vec::new();
    if let Some((x, y, size, _)) = stick {
        controls.insert(
            "pad".into(),
            Value::Object(place(x, y, sized(size, STICK), 1.0, screen)),
        );
    }
    apart(&mut found.buttons, screen);
    let mut sneak_hold = false;
    let mut kept_usual = Vec::new();
    for b in found.buttons {
        if !b.shown.game && !b.shown.menus {
            continue;
        }
        let single = match b.keys[..] {
            [key] if !b.other => control(key),
            _ => None,
        };
        if b.folded {
            // Behind another button there: here only what the game screen shows anyway.
            match single {
                Some((id, _)) => kept_usual.push(id),
                None => lost.push(b.name),
            }
            continue;
        }
        if b.keys.is_empty() {
            lost.push(b.name);
            continue;
        }
        if let Some((id, usual)) = single
            && b.shown.game
            && !controls.contains_key(id)
        {
            if id == "sneak" {
                sneak_hold = !b.toggle;
            }
            let one = place(b.x, b.y, sized(b.size, usual), b.opacity, screen);
            controls.insert(id.into(), Value::Object(one));
            continue;
        }
        if single.is_some() && (b.shown.game || controls_menus(b.keys[0])) {
            // The second button of the same control, or one the menus have of their own.
            continue;
        }
        if keys.len() == MAX_KEYS {
            lost.push(b.name);
            continue;
        }
        keys.push(own_key(&b, screen));
    }
    if controls.is_empty() && keys.is_empty() {
        return None;
    }
    for id in HIDDEN {
        // Attack and use are off the screen by themselves unless a layout puts them there.
        if !controls.contains_key(id) && !kept_usual.contains(&id) && id != "attack" && id != "use"
        {
            controls.insert(id.into(), json!({"size": 1.0, "hidden": true}));
        }
    }
    let scheme = if stick.is_some_and(|s| s.3) {
        "pad"
    } else {
        "joystick"
    };
    lost.retain(|name| !name.is_empty());
    lost.dedup();
    lost.truncate(MAX_LOST);
    let layout = json!({
        "version": 2,
        "scheme": scheme,
        "sneakHold": sneak_hold,
        "controls": controls,
        "keys": keys,
    });
    Some((layout, lost))
}

/// What the game screen's own buttons and a finger do in the menus already.
fn controls_menus(key: i64) -> bool {
    matches!(key, 111 | MOUSE_LEFT | MOUSE_RIGHT | 59)
}

fn own_key(b: &Button, screen: Screen) -> Value {
    let mut codes: Vec<i64> = Vec::new();
    for key in &b.keys {
        if !codes.contains(key) && codes.len() < MAX_TOGETHER {
            codes.push(*key);
        }
    }
    let mut one = place(b.x, b.y, sized(b.size, MAIN), b.opacity, screen);
    one.insert("key".into(), json!(codes[0]));
    if codes.len() > 1 {
        one.insert("with".into(), json!(codes[1..]));
    }
    if codes.contains(&WHEEL_UP) || codes.contains(&WHEEL_DOWN) {
        one.insert("mode".into(), json!("once"));
    } else if b.toggle {
        one.insert("mode".into(), json!("toggle"));
    }
    let label = cleaned(&b.name, MAX_LABEL);
    if !label.is_empty() {
        one.insert("label".into(), json!(label));
    }
    match (b.shown.game, b.shown.menus) {
        (true, true) => {
            one.insert("where".into(), json!("both"));
        }
        (false, _) => {
            one.insert("where".into(), json!("menus"));
        }
        _ => {}
    }
    Value::Object(one)
}

// ---- keys ----

/// Android's key when it is one that a button of ours may send (`TouchLayout.KEYS`).
pub(crate) fn known(code: i64) -> Option<i64> {
    let right = match code {
        60 => 59,
        114 => 113,
        58 => 57,
        c => c,
    };
    let named = matches!(right, 7..=16 | 19..=22 | 29..=54 | 55 | 56 | 57 | 59 | 61 | 62 | 66..=76
        | 111 | 113 | 131..=142);
    named.then_some(right)
}

/// A GLFW key as Android's.
fn from_glfw(code: i64) -> Option<i64> {
    Some(match code {
        32 => 62,
        39 => 75,
        44 => 55,
        45 => 69,
        46 => 56,
        47 => 76,
        48..=57 => code - 48 + 7,
        59 => 74,
        61 => 70,
        65..=90 => code - 65 + 29,
        91 => 71,
        92 => 73,
        93 => 72,
        96 => 68,
        256 => 111,
        257 | 335 => 66,
        258 => 61,
        259 => 67,
        262 => 22,
        263 => 21,
        264 => 20,
        265 => 19,
        290..=301 => code - 290 + 131,
        // The number pad's digits press the row's: the game screen has no pad.
        320..=329 => code - 320 + 7,
        340 | 344 => 59,
        341 | 345 => 113,
        342 | 346 => 57,
        _ => return None,
    })
}

/// A key by its GLFW name, as Zalith Launcher 2 writes it.
fn glfw_name(name: &str) -> Option<i64> {
    match name {
        "GLFW_MOUSE_BUTTON_LEFT" | "GLFW_MOUSE_BUTTON_1" => return Some(MOUSE_LEFT),
        "GLFW_MOUSE_BUTTON_RIGHT" | "GLFW_MOUSE_BUTTON_2" => return Some(MOUSE_RIGHT),
        "GLFW_MOUSE_BUTTON_MIDDLE" | "GLFW_MOUSE_BUTTON_3" => return Some(MOUSE_MIDDLE),
        _ => {}
    }
    let key = name.strip_prefix("GLFW_KEY_")?;
    if let [one] = key.as_bytes()
        && (one.is_ascii_uppercase() || one.is_ascii_digit())
    {
        return from_glfw(i64::from(*one));
    }
    if let Some(n) = key.strip_prefix('F').and_then(|n| n.parse::<i64>().ok()) {
        return (1..=12).contains(&n).then(|| 130 + n);
    }
    if let Some(n) = key.strip_prefix("KP_").and_then(|n| n.parse::<i64>().ok()) {
        return (0..=9).contains(&n).then(|| 7 + n);
    }
    from_glfw(match key {
        "SPACE" => 32,
        "APOSTROPHE" => 39,
        "COMMA" => 44,
        "MINUS" => 45,
        "PERIOD" => 46,
        "SLASH" => 47,
        "SEMICOLON" => 59,
        "EQUAL" => 61,
        "LEFT_BRACKET" => 91,
        "BACKSLASH" => 92,
        "RIGHT_BRACKET" => 93,
        "GRAVE_ACCENT" => 96,
        "ESCAPE" => 256,
        "ENTER" | "KP_ENTER" => 257,
        "TAB" => 258,
        "BACKSPACE" => 259,
        "RIGHT" => 262,
        "LEFT" => 263,
        "DOWN" => 264,
        "UP" => 265,
        "LEFT_SHIFT" | "RIGHT_SHIFT" => 340,
        "LEFT_CONTROL" | "RIGHT_CONTROL" => 341,
        "LEFT_ALT" | "RIGHT_ALT" => 342,
        _ => return None,
    })
}

/// Linux's key as Android's; Fold Craft Launcher adds the mouse from 1000 on.
fn from_linux(code: i64) -> Option<i64> {
    /// The letters of the keyboard's rows, as Linux numbers them.
    const ROWS: [(i64, &str); 3] = [(16, "QWERTYUIOP"), (30, "ASDFGHJKL"), (44, "ZXCVBNM")];
    for (first, letters) in ROWS {
        let at = code
            .checked_sub(first)
            .and_then(|at| usize::try_from(at).ok());
        if let Some(letter) = at.and_then(|at| letters.as_bytes().get(at)) {
            return Some(i64::from(letter - b'A') + 29);
        }
    }
    Some(match code {
        1 => 111,
        2..=10 => code - 2 + 8,
        11 => 7,
        12 => 69,
        13 => 70,
        14 => 67,
        15 => 61,
        26 => 71,
        27 => 72,
        28 | 96 => 66,
        29 | 97 => 113,
        39 => 74,
        40 => 75,
        41 => 68,
        42 | 54 => 59,
        43 => 73,
        51 => 55,
        52 => 56,
        53 => 76,
        56 | 100 => 57,
        57 => 62,
        59..=68 => code - 59 + 131,
        87 | 88 => code - 87 + 141,
        103 => 19,
        105 => 21,
        106 => 22,
        108 => 20,
        1000 => MOUSE_LEFT,
        1001 => MOUSE_MIDDLE,
        1002 => MOUSE_RIGHT,
        1003 => WHEEL_UP,
        1004 => WHEEL_DOWN,
        _ => return None,
    })
}

// ---- the formulas of PojavLauncher's places ----

const MAX_FORMULA: usize = 8 * 1024;
const MAX_DEPTH: usize = 64;

/// What a formula may name, in pixels.
struct Names {
    width: f64,
    height: f64,
    screen_width: f64,
    screen_height: f64,
    density: f64,
}

impl Names {
    fn get(&self, name: &str) -> Option<f64> {
        Some(match name {
            "left" | "top" => 0.0,
            "right" => self.screen_width - self.width,
            "bottom" => self.screen_height - self.height,
            "width" => self.width,
            "height" => self.height,
            "screen_width" => self.screen_width,
            "screen_height" => self.screen_height,
            "margin" => (2.0 * self.density).trunc(),
            "preferred_scale" => 100.0,
            _ => return None,
        })
    }
}

/// A place's formula: numbers, `${names}`, `+ - * / ^`, brackets, `px()`, `dp()`, `abs()`.
/// None when it is anything else, or not a number a screen has.
fn formula_value(text: &str, names: &Names) -> Option<f64> {
    if text.len() > MAX_FORMULA {
        return None;
    }
    let mut f = Formula {
        rest: text,
        names,
        depth: 0,
    };
    let value = f.sum()?;
    f.space();
    (f.rest.is_empty() && value.is_finite() && value.abs() < 1e6).then_some(value)
}

struct Formula<'a> {
    rest: &'a str,
    names: &'a Names,
    depth: usize,
}

impl Formula<'_> {
    fn space(&mut self) {
        self.rest = self.rest.trim_start();
    }

    fn take(&mut self, sign: char) -> bool {
        self.space();
        match self.rest.strip_prefix(sign) {
            Some(rest) => {
                self.rest = rest;
                true
            }
            None => false,
        }
    }

    fn sum(&mut self) -> Option<f64> {
        let mut value = self.product()?;
        loop {
            if self.take('+') {
                value += self.product()?;
            } else if self.take('-') {
                value -= self.product()?;
            } else {
                return Some(value);
            }
        }
    }

    fn product(&mut self) -> Option<f64> {
        let mut value = self.signed()?;
        loop {
            if self.take('*') {
                value *= self.signed()?;
            } else if self.take('/') {
                value /= self.signed()?;
            } else {
                return Some(value);
            }
        }
    }

    fn signed(&mut self) -> Option<f64> {
        self.depth += 1;
        if self.depth > MAX_DEPTH {
            return None;
        }
        let value = if self.take('-') {
            -self.signed()?
        } else if self.take('+') {
            self.signed()?
        } else {
            let base = self.one()?;
            if self.take('^') {
                base.powf(self.signed()?)
            } else {
                base
            }
        };
        self.depth -= 1;
        Some(value)
    }

    fn one(&mut self) -> Option<f64> {
        if self.take('(') {
            let value = self.sum()?;
            return self.take(')').then_some(value);
        }
        if let Some(rest) = self.rest.strip_prefix("${") {
            let (name, rest) = rest.split_once('}')?;
            self.rest = rest;
            return self.names.get(name.trim());
        }
        let word = self
            .rest
            .find(|c: char| !c.is_ascii_alphabetic())
            .unwrap_or(self.rest.len());
        if word > 0 {
            let (name, rest) = self.rest.split_at(word);
            self.rest = rest;
            if !self.take('(') {
                return None;
            }
            let value = self.sum()?;
            if !self.take(')') {
                return None;
            }
            return match name {
                "px" => Some(value * self.names.density),
                "dp" => Some(value / self.names.density),
                "abs" => Some(value.abs()),
                _ => None,
            };
        }
        self.digits()
    }

    fn digits(&mut self) -> Option<f64> {
        let bytes = self.rest.as_bytes();
        let mut end = 0;
        while let Some(&b) = bytes.get(end) {
            let exponent = matches!(b, b'e' | b'E') && end > 0;
            let sign = matches!(b, b'+' | b'-') && end > 0 && matches!(bytes[end - 1], b'e' | b'E');
            if !(b.is_ascii_digit() || b == b'.' || exponent || sign) {
                break;
            }
            end += 1;
        }
        let (number, rest) = self.rest.split_at(end);
        self.rest = rest;
        number.parse().ok()
    }
}

#[cfg(test)]
mod tests {
    #![allow(clippy::unwrap_used)]
    use super::*;

    const PHONE: Screen = Screen {
        width: 888.0,
        height: 400.0,
        left: 0.0,
        top: 0.0,
        right: 0.0,
        bottom: 0.0,
        density: 3.0,
    };

    #[test]
    fn buttons_are_counted_over_the_whole_file() {
        let pojav = json!({"keycodes": [65], "dynamicX": "10", "dynamicY": "10"});
        let zalith = json!({"position": {"x": 5000, "y": 5000},
            "clickEvents": [{"type": "key", "key": "GLFW_KEY_H"}]});
        let fcl = json!({"baseInfo": {"xPosition": 500, "yPosition": 500},
            "event": {"pressEvent": {"outputKeycodes": [35]}}});
        let many = |one: &Value| vec![one.clone(); 300];
        let mut all = Vec::new();
        for (file, key) in [
            (
                json!({"version": 8, "mControlDataList": [], "mDrawerDataList":
                vec![json!({"buttonProperties": many(&pojav)}); 5]}),
                Family::Pojav,
            ),
            (
                json!({"editorVersion": 5, "layers":
                vec![json!({"normalButtons": many(&zalith)}); 5]}),
                Family::Zalith,
            ),
            (
                json!({"controllerVersion": 5, "viewGroups":
                vec![json!({"viewData": {"buttonList": many(&fcl)}}); 5]}),
                Family::Fcl,
            ),
        ] {
            let file = file.as_object().unwrap();
            let found = match key {
                Family::Pojav => super::pojav(file, PHONE),
                Family::Zalith => super::zalith(file, PHONE),
                Family::Fcl => super::fcl(file, PHONE),
            };
            all.push(found.unwrap().buttons.len());
        }
        assert_eq!(all, [MAX_BUTTONS; 3]);
    }

    #[test]
    fn a_file_of_countless_tiny_values_is_not_read() {
        let file = format!(r#"{{"layers":[{}0]}}"#, r#"{"":0},"#.repeat(MAX_VALUES));
        assert!(file.len() < MAX_BYTES);
        assert_eq!(import(file.as_bytes(), PHONE), Err(Refusal::NotALayout));
    }

    #[test]
    fn numbers_out_of_all_bounds_make_no_layout_of_them() {
        assert_eq!(from_linux(i64::MIN), None);
        let far = |key: i64, x: f64| Button {
            name: String::new(),
            keys: vec![key],
            x,
            y: 100.0,
            size: f64::MAX,
            opacity: 1.0,
            toggle: false,
            shown: Shown {
                game: true,
                menus: false,
            },
            other: false,
            folded: false,
        };
        let mut found = Found::default();
        for (key, x) in [
            (KEY_W, 1e308),
            (KEY_A, -1e308),
            (KEY_S, 1e308),
            (KEY_D, 0.0),
        ] {
            found.buttons.push(far(key, x));
        }
        if let Some((layout, _)) = ours(found, PHONE) {
            assert!(!layout.to_string().contains("null"), "{layout}");
        }
        let narrow = Screen {
            width: 300.0,
            left: 150.0,
            right: 122.0,
            ..PHONE
        };
        assert_eq!(import(b"{}", narrow), Err(Refusal::NotALayout));
    }

    fn read(json: Value) -> Result<Imported, Refusal> {
        import(json.to_string().as_bytes(), PHONE)
    }

    /// Where a control of the layout lands on the screen, in dp.
    fn at(one: &Value) -> (f64, f64) {
        let v = |key: &str, room: f64| (one[key].as_f64().unwrap() * (room - 28.0) + 14.0).round();
        (v("x", 888.0), v("y", 400.0))
    }

    fn pojav_file(buttons: Value) -> Value {
        json!({"version": 8, "scaledAt": 100, "mControlDataList": buttons, "mDrawerDataList": [], "mJoystickDataList": []})
    }

    #[test]
    fn a_pojav_layout_lands_where_its_formulas_say() {
        let button = |name: &str, code: i64, x: &str, y: &str| {
            json!({"name": name, "keycodes": [code, 0, 0, 0], "dynamicX": x, "dynamicY": y,
                "width": 50.0, "height": 50.0, "displayInGame": true, "displayInMenu": false, "isToggle": false})
        };
        let got = read(pojav_file(json!([
            button("Jump", 32, "${right} - ${margin}", "${bottom} - px(100)"),
            button("W", 87, "px(60)", "px(200)"),
            button("A", 65, "px(10)", "px(250)"),
            button("S", 83, "px(60)", "px(300)"),
            button("D", 68, "px(110)", "px(250)"),
            button("Zoom", 67, "0.5 * ${screen_width} - ${width} / 2", "0"),
            button("Hide", -2, "0", "0"),
            button("Fire", -3, "abs(-2) * (10^2)", "1.5e2"),
        ])))
        .unwrap();
        assert_eq!(got.family, Family::Pojav);
        let c = &got.layout["controls"];
        assert_eq!(at(&c["jump"]), (849.0, 275.0));
        assert_eq!(at(&c["pad"]), (85.0, 275.0));
        assert_eq!(at(&c["attack"]), (92.0, 75.0));
        assert_eq!(got.layout["scheme"], "pad");
        assert_eq!(got.layout["keys"].as_array().unwrap().len(), 1);
        assert_eq!(got.layout["keys"][0]["key"], 31);
        assert_eq!(got.layout["keys"][0]["label"], "Zoom");
        assert_eq!(c["sprint"]["hidden"], true);
        assert!(c.get("inventory").is_none());
        assert_eq!(got.lost, ["Hide"]);
    }

    #[test]
    fn a_mojo_bundle_keeps_androids_keys() {
        let layout = json!({"version": 9, "mControlDataList": [
            {"name": "Z", "keycodes": [54, 0, 0, 0], "dynamicX": "0", "dynamicY": "0", "width": 50, "height": 50}
        ]});
        let mut zip = zip::ZipWriter::new(std::io::Cursor::new(Vec::new()));
        zip.start_file("layout.json", zip::write::SimpleFileOptions::default())
            .unwrap();
        std::io::Write::write_all(&mut zip, layout.to_string().as_bytes()).unwrap();
        let bytes = zip.finish().unwrap().into_inner();
        let got = import(&bytes, PHONE).unwrap();
        assert_eq!(got.layout["keys"][0]["key"], 54);
        assert_eq!(got.layout["keys"][0]["where"], "both");
        assert_eq!(import(b"PK\x03\x04junk", PHONE), Err(Refusal::NotALayout));
    }

    #[test]
    fn a_zalith_layout_comes_over_by_its_shares() {
        let button = |name: &str, kind: &str, key: &str, x: i64, y: i64| {
            json!({"text": {"default": name, "matchQueue": []}, "position": {"x": x, "y": y},
                "buttonSize": {"type": "percentage", "widthPercentage": 1250, "heightPercentage": 1250,
                    "widthReference": "screen_height", "heightReference": "screen_height"},
                "visibilityType": "in_game", "clickEvents": [{"type": kind, "key": key}], "isToggleable": true})
        };
        let got = read(json!({"editorVersion": 12, "layers": [
            {"hide": false, "visibilityType": "always", "normalButtons": [
                button("S", "key", "GLFW_KEY_LEFT_SHIFT", 0, 10_000),
                button("PRI", "launcher_event", "GLFW_MOUSE_BUTTON_LEFT", 10_000, 0),
                button("F3", "key", "GLFW_KEY_F3", 5000, 5000),
                button("GUI", "switch_layer", "b7859a69d0d3", 0, 0),
            ], "joystickButtons": [{"position": {"x": 1000, "y": 8000}, "sizePercentage": 3000}]},
            {"hide": true, "visibilityType": "always", "normalButtons": [
                button("View", "key", "GLFW_KEY_F5", 0, 0),
                button("Map", "key", "GLFW_KEY_M", 0, 0),
            ]},
        ]}))
        .unwrap();
        let c = &got.layout["controls"];
        assert_eq!(at(&c["sneak"]), (39.0, 361.0));
        assert_eq!(at(&c["attack"]), (849.0, 39.0));
        assert_eq!(at(&c["pad"]), (137.0, 284.0));
        assert_eq!(got.layout["scheme"], "joystick");
        assert_eq!(got.layout["sneakHold"], false);
        assert_eq!(at(&got.layout["keys"][0]), (444.0, 200.0));
        assert_eq!(got.layout["keys"][0]["mode"], "toggle");
        // Behind the layer's switch: the view keeps its usual place, the map has none.
        assert!(c.get("view").is_none());
        assert_eq!(got.lost, ["GUI", "Map"]);
    }

    #[test]
    fn an_fcl_layout_comes_over_with_linux_keys() {
        let button = |text: &str, x: i64, event: Value| {
            json!({"text": text, "baseInfo": {"visibilityType": "IN_GAME", "xPosition": x, "yPosition": 1000,
                "sizeType": "ABSOLUTE", "absoluteWidth": 50, "absoluteHeight": 50}, "event": event})
        };
        let got = read(json!({"controllerVersion": 21, "directionStyles": [{"name": "Default", "styleType": "BUTTON"}],
            "viewGroups": [{"visibility": "VISIBLE", "viewData": {"buttonList": [
                button("up", 1000, json!({"pressEvent": {"outputKeycodes": [57]}})),
                button("sneak", 500, json!({"pressEvent": {"outputKeycodes": []}, "clickEvent": {"autoKeep": true, "outputKeycodes": [42]}})),
                button("two", 0, json!({"pressEvent": {"outputKeycodes": [29, 16]}})),
            ], "directionList": [{"style": "Default", "baseInfo": {"xPosition": 0, "yPosition": 1000, "sizeType": "PERCENTAGE",
                "percentageWidth": {"reference": "SCREEN_HEIGHT", "size": 500}, "percentageHeight": {"reference": "SCREEN_HEIGHT", "size": 500}}}]}}]}))
        .unwrap();
        let c = &got.layout["controls"];
        assert_eq!(at(&c["jump"]), (849.0, 361.0));
        assert_eq!(at(&c["pad"]), (100.0, 300.0));
        assert_eq!(c["pad"]["size"], json!(1.6393));
        assert_eq!(got.layout["scheme"], "pad");
        assert_eq!(got.layout["keys"][0]["key"], 113);
        assert_eq!(got.layout["keys"][0]["with"], json!([45]));
    }

    #[test]
    fn a_cut_out_moves_the_shares_not_the_buttons() {
        let notch = Screen {
            left: 40.0,
            ..PHONE
        };
        let (x, _) = notch.share(444.0, 200.0);
        assert!((x * (888.0 - 40.0 - 28.0) + 54.0 - 444.0).abs() < 1e-9);
        assert_eq!(notch.share(0.0, 0.0), (0.0, 0.0));
    }

    #[test]
    fn rows_at_the_edge_do_not_climb_onto_each_other() {
        let button = |code: i64, y: i64| {
            json!({"name": "", "keycodes": [code], "dynamicX": "px(2)", "dynamicY": format!("px({y})"),
                "width": 80, "height": 30})
        };
        let got = read(pojav_file(json!([button(256, 2), button(258, 34)]))).unwrap();
        let c = &got.layout["controls"];
        assert_eq!(at(&c["pause"]), (42.0, 29.0));
        assert_eq!(at(&c["players"]), (42.0, 59.0));
    }

    #[test]
    fn a_button_pushed_off_the_screen_leaves_its_place_to_the_next() {
        let button = |y: &str| json!({"name": "Inv", "keycodes": [69], "dynamicX": "px(400)", "dynamicY": y, "width": 40, "height": 40});
        let got = read(pojav_file(json!([
            button("2 * ${screen_width}"),
            button("px(100)")
        ])))
        .unwrap();
        assert_eq!(at(&got.layout["controls"]["inventory"]), (420.0, 120.0));
        assert!(got.layout["keys"].as_array().unwrap().is_empty());
    }

    #[test]
    fn controls_behind_a_start_menu_are_found() {
        let button = |text: &str, code: i64| json!({"text": text, "baseInfo": {"xPosition": 500, "yPosition": 500}, "event": {"pressEvent": {"outputKeycodes": [code]}}});
        let got = read(json!({"controllerVersion": 21, "viewGroups": [
            {"visibility": "VISIBLE", "viewData": {"buttonList": [{"text": "Start", "baseInfo": {"xPosition": 0, "yPosition": 0},
                "event": {"clickEvent": {"bindViewGroup": ["a"]}}}]}},
            {"visibility": "INVISIBLE", "viewData": {"buttonList": [button("m", 50)]}},
            {"visibility": "INVISIBLE", "viewData": {"buttonList": [button("j", 57), button("k", 37)]}},
        ]}))
        .unwrap();
        assert!(got.layout["controls"]["jump"].get("hidden").is_none());
        assert_eq!(got.layout["keys"][0]["label"], "k");
        assert_eq!(got.lost, ["Start", "m"]);
    }

    #[test]
    fn junk_is_refused_and_a_newer_format_says_so() {
        for text in [
            "",
            "[]",
            "{",
            "{}",
            r#"{"version":2,"controls":{}}"#,
            "\u{0}",
        ] {
            assert_eq!(
                import(text.as_bytes(), PHONE),
                Err(Refusal::NotALayout),
                "{text:?}"
            );
        }
        assert_eq!(
            import(&vec![b' '; MAX_BYTES + 1], PHONE),
            Err(Refusal::NotALayout)
        );
        let flat = Screen {
            height: f64::NAN,
            ..PHONE
        };
        assert_eq!(
            import(pojav_file(json!([])).to_string().as_bytes(), flat),
            Err(Refusal::NotALayout)
        );
        assert_eq!(
            read(json!({"version": 10, "mControlDataList": []})),
            Err(Refusal::Newer(Family::Pojav))
        );
        assert_eq!(
            read(json!({"editorVersion": 13, "layers": []})),
            Err(Refusal::Newer(Family::Zalith))
        );
        assert_eq!(
            read(json!({"controllerVersion": 22, "viewGroups": []})),
            Err(Refusal::Newer(Family::Fcl))
        );
        assert_eq!(read(pojav_file(json!([]))), Err(Refusal::Empty));
        // Wrong kinds everywhere take nothing and stop nothing.
        assert_eq!(
            read(
                json!({"mControlDataList": [1, null, {"keycodes": "32"}, {"keycodes": [32], "dynamicX": {}, "dynamicY": []}],
                "mDrawerDataList": {"a": 1}, "mJoystickDataList": [[]]})
            ),
            Err(Refusal::Empty)
        );
        assert_eq!(
            read(
                json!({"layers": [1, {"normalButtons": [{"position": 5}], "joystickButtons": "x"}]})
            ),
            Err(Refusal::Empty)
        );
        assert_eq!(
            read(
                json!({"viewGroups": [{"viewData": {"buttonList": [{"baseInfo": {}}], "directionList": [3]}}]})
            ),
            Err(Refusal::Empty)
        );
    }

    #[test]
    fn a_strangers_formula_ends_and_names_only_what_it_may() {
        let names = Names {
            width: 150.0,
            height: 150.0,
            screen_width: 2664.0,
            screen_height: 1200.0,
            density: 3.0,
        };
        let value = |text: &str| formula_value(text, &names);
        assert_eq!(value("2 + 3 * 4 ^ 2 / 8 - -1"), Some(9.0));
        assert_eq!(value("2 ^ 3 ^ 2"), Some(512.0));
        assert_eq!(value("(2.8*(10^-1)) * 10"), Some(2.8));
        assert_eq!(value("dp(px(7))"), Some(7.0));
        for text in [
            "", "1 +", "1 / 0", "0 / 0", "(1", "1)", "${home}", "${", "exec(1)", "abs 1", "1e999",
            "1 2", "10 ^ 400", "é",
        ] {
            assert_eq!(value(text), None, "{text}");
        }
        assert_eq!(value(&"(".repeat(5000)), None);
        assert_eq!(value(&"-".repeat(5000)), None);
        assert_eq!(value(&format!("{}1", "1+".repeat(3000))), Some(3001.0));
        assert_eq!(value(&"1".repeat(MAX_FORMULA + 1)), None);
    }

    #[test]
    fn words_are_cleaned_and_the_keys_end_at_their_most() {
        let buttons: Vec<Value> = (0..60)
            .map(|i| {
                json!({"name": format!("B\u{202e}{i}\n line that is far too long to show"), "keycodes": [90, 88, 67, 86],
                    "dynamicX": format!("px({i})"), "dynamicY": "0", "width": 1e9, "height": 5, "opacity": -4})
            })
            .collect();
        let got = read(pojav_file(json!(buttons))).unwrap();
        let keys = got.layout["keys"].as_array().unwrap();
        assert_eq!(keys.len(), MAX_KEYS);
        assert_eq!(keys[0]["label"], "B0 line th");
        assert_eq!(keys[0]["with"].as_array().unwrap().len(), MAX_TOGETHER - 1);
        assert_eq!(keys[0]["size"], json!(MIN_SIZE));
        assert_eq!(keys[0]["opacity"], json!(0.3));
        assert_eq!(got.lost.len(), 60 - MAX_KEYS);
        assert!(
            got.lost
                .iter()
                .all(|n| n.chars().count() <= 40 && !n.contains('\u{202e}'))
        );
    }
}
