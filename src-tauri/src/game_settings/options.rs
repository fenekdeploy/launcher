//! The lines of `options.txt` the shared game settings own, and how each one
//! is written in every version of the game.
//!
//! The launcher keeps one form of each value ("canonical": the newest game's, without
//! JSON quotes) and writes it in the form the file's own `version:` line names, so
//! the game's own upgrade of old files (its `Options*Fix`) sees what it expects. What
//! differs between versions was read from the games themselves (b1.7.3 to 26.4):
//!
//! - keys: LWJGL 2 codes before data version 1344 (1.13's snapshots), the
//!   intermediate `key.w` from 1344 to 1445 (never touched), `key.keyboard.w` after;
//! - JSON values from 3082 (22w12a): text options are quoted;
//! - the language code had capitals before 816 (1.11's snapshots): `pt_BR`;
//! - the interface scale went up to 3 until 1.12.2;
//! - the menu background blur was 0–1 before 3943 (1.21), 0–10 after;
//! - names that changed: the pairs in [`ALIASES`];
//! - sound and music were switches (`true`/`false`) from Classic c0.30 to Alpha 1.1.0,
//! volumes from Alpha 1.1.2 on: [`switches`] tells such a file, which no
//!   `version:` line does.

use super::keys::CODES;

/// Data version from which keys are names.
const KEY_NAMES: u32 = 1446;
/// Data versions with the intermediate key names (`key.w`), left as they are.
const KEY_INTERMEDIATE: std::ops::Range<u32> = 1344..1446;
/// Data version from which option values are JSON.
const JSON_VALUES: u32 = 3082;
/// Data version from which the language code is lower case.
const LOWER_LANGUAGE: u32 = 816;
/// Data version from which the interface scale may be over 3 (1.13).
const ANY_GUI_SCALE: u32 = 1344;
/// Data version from which the menu background blur is 0–10.
const BLUR_STEPS: u32 = 3943;

/// The longest key and value taken.
const MAX_KEY: usize = 128;
const MAX_VALUE: usize = 256;

/// A group of shared settings the player can turn off.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Group {
    Controls,
    Sound,
    Language,
    Interface,
}

const CONTROLS: &[&str] = &[
    "mouseSensitivity",
    "invertYMouse",
    "invertXMouse",
    "mouseWheelSensitivity",
    "discrete_mouse_scroll",
    "rawMouseInput",
    "toggleCrouch",
    "toggleSprint",
    "toggleAttack",
    "toggleUse",
    "sprintWindow",
    "autoJump",
    "ctrlClickEmulatesRightClick",
];

const SOUND: &[&str] = &[
    "sound",
    "music",
    "showSubtitles",
    "directionalAudio",
    "soundDevice",
    "musicFrequency",
    "musicToast",
    "showNowPlayingToast",
];

const LANGUAGE: &[&str] = &[
    "lang",
    "forceUnicodeFont",
    "japaneseGlyphVariants",
    "chatVisibility",
    "chatColors",
    "chatLinks",
    "chatLinksPrompt",
    "chatOpacity",
    "textBackgroundOpacity",
    "backgroundForChatOnly",
    "chatScale",
    "chatWidth",
    "chatHeightFocused",
    "chatHeightUnfocused",
    "chatLineSpacing",
    "chatDelay",
    "hideMatchedNames",
    "onlyShowSecureChat",
    "onlyShowSignedChat",
    "autoSuggestions",
    "saveChatDrafts",
    "narrator",
    "narratorHotkey",
];

const INTERFACE: &[&str] = &[
    "fov",
    "guiScale",
    "gamma",
    "bobView",
    "attackIndicator",
    "mainHand",
    "advancedItemTooltips",
    "heldItemTooltips",
    "showAutosaveIndicator",
    "showCape",
    "fovEffectScale",
    "screenEffectScale",
    "darknessEffectScale",
    "damageTiltStrength",
    "glintSpeed",
    "glintStrength",
    "highContrast",
    "highContrastBlockOutline",
    "menuBackgroundBlurriness",
    "panoramaScrollSpeed",
    "hideSplashTexts",
    "hideLightningFlashes",
    "darkMojangStudiosBackground",
    "notificationDisplayTime",
    "operatorItemsTab",
    "rotateWithMinecart",
];

/// Old and new names of one setting: `(old, new)`. The new one is kept; the old
/// one is written where the file has it, and in a new file for a game before
/// [`old_name_until`] (a game ignores a name it does not know).
pub const ALIASES: &[(&str, &str)] = &[
    ("key_key.swapHands", "key_key.swapOffhand"),
    ("key_key.socialInteractions", "key_key.otherPlayers"),
    ("sound", "soundCategory_master"),
    ("music", "soundCategory_music"),
    ("onlyShowSignedChat", "onlyShowSecureChat"),
    ("showCape", "modelPart_cape"),
    ("showNowPlayingToast", "musicToast"),
];

/// The data version from which a game no longer has an old name: 1 for names
/// only games without the `version:` line had (before 1.7.2 and 1.8).
pub fn old_name_until(old: &str) -> u32 {
    match old {
        "sound" | "music" | "showCape" => 1,
        // 1.16 (20w06a and on): the game renames it itself.
        "key_key.swapHands" => 2558,
        // The 1.19 snapshots only.
        "onlyShowSignedChat" => 3105,
        _ => u32::MAX,
    }
}

/// Options whose value is text, quoted from [`JSON_VALUES`] on.
const TEXT: &[&str] = &["mainHand", "soundDevice", "musicToast", "musicFrequency"];

/// The group a line of `options.txt` belongs to, or `None` for one the shared
/// settings never touch (graphics, resource packs, the last server and the rest).
pub fn group_of(key: &str) -> Option<Group> {
    if key.starts_with("key_") {
        return Some(Group::Controls);
    }
    if key.starts_with("soundCategory_") {
        return Some(Group::Sound);
    }
    if key.starts_with("modelPart_") {
        return Some(Group::Interface);
    }
    if CONTROLS.contains(&key) {
        Some(Group::Controls)
    } else if SOUND.contains(&key) {
        Some(Group::Sound)
    } else if LANGUAGE.contains(&key) {
        Some(Group::Language)
    } else if INTERFACE.contains(&key) {
        Some(Group::Interface)
    } else {
        None
    }
}

/// The name a setting is kept under.
pub fn canonical_key(key: &str) -> &str {
    ALIASES
        .iter()
        .find(|(old, _)| *old == key)
        .map_or(key, |(_, new)| new)
}

/// Every name a kept setting is written under.
pub fn written_keys(key: &str) -> Vec<&str> {
    let mut keys = vec![key];
    keys.extend(
        ALIASES
            .iter()
            .filter(|(_, new)| *new == key)
            .map(|(old, _)| *old),
    );
    keys
}

/// A key of the form the game writes: no separator, no space, no control.
pub fn plain_key(key: &str) -> bool {
    !key.is_empty()
        && key.len() <= MAX_KEY
        && key
            .bytes()
            .all(|b| b.is_ascii_graphic() && b != b':' && b != b'"' && b != b'\\')
}

/// A kept value: printable ASCII, short, nothing that could start another line.
pub fn plain_value(value: &str) -> bool {
    value.len() <= MAX_VALUE && value.bytes().all(|b| (b' '..=b'~').contains(&b))
}

/// The names the oldest games keep their sound and music under.
pub const SWITCHES: [&str; 2] = ["sound", "music"];

/// Whether a file of the game holds sound and music as switches (Classic c0.30 to
/// Alpha 1.1.0): a game of those reads any other value as off and plays no
/// sound at all.
pub fn switches(lines: &Lines) -> bool {
    SWITCHES
        .iter()
        .any(|key| matches!(lines.get(key), Some("true" | "false")))
}

/// A kept volume as such a game's switch: on for anything above silence.
pub fn switch_of(value: &str) -> &'static str {
    match value {
        "true" => "true",
        "false" => "false",
        _ if value.parse::<f64>().is_ok_and(|volume| volume > 0.0) => "true",
        _ => "false",
    }
}

/// How a file is written: its data version (0 for a file without the line, which
/// every game before 1.10 writes) and the loader of the game that reads it.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Form {
    pub data: u32,
    /// Forge and NeoForge keep a key's modifier after it (`:CONTROL`).
    pub modifiers: bool,
}

/// The value `options.txt` holds for `key` in `form`, or `None` when it cannot be
/// written there (a key that version has no code for).
pub fn encode(key: &str, canonical: &str, form: Form) -> Option<String> {
    if key.starts_with("key_") {
        return encode_binding(canonical, form);
    }
    match key {
        "lang" if form.data < LOWER_LANGUAGE => Some(upper_region(canonical)),
        "guiScale" if form.data < ANY_GUI_SCALE => {
            let scale: u32 = canonical.parse().ok()?;
            Some(scale.min(3).to_string())
        }
        "menuBackgroundBlurriness" if form.data < BLUR_STEPS => {
            let steps: u32 = canonical.parse().ok()?;
            Some(format!("{:.1}", f64::from(steps.min(10)) / 10.0))
        }
        "showNowPlayingToast" => Some((canonical == "pause_and_toast").to_string()),
        _ if TEXT.contains(&key) && form.data >= JSON_VALUES => Some(quote(canonical)),
        _ => Some(canonical.to_owned()),
    }
}

/// The kept form of a value `options.txt` holds for `key` in `form`, or `None`
/// when it is not understood (it is then never taken in).
pub fn decode(key: &str, value: &str, form: Form) -> Option<String> {
    let canonical = if key.starts_with("key_") {
        decode_binding(value, form)?
    } else {
        match key {
            "lang" => value.to_ascii_lowercase(),
            "menuBackgroundBlurriness" if form.data < BLUR_STEPS => {
                let blur: f64 = value.parse().ok()?;
                if !(0.0..=1.0).contains(&blur) {
                    return None;
                }
                // At most 10, by the check above.
                format!("{}", (blur * 10.0).round() as u32)
            }
            // A switch of the oldest games: on is full volume.
            "sound" | "music" if value == "true" => "1.0".to_owned(),
            "sound" | "music" if value == "false" => "0.0".to_owned(),
            "showNowPlayingToast" => match value {
                "true" => "pause_and_toast".to_owned(),
                "false" => "never".to_owned(),
                _ => return None,
            },
            _ if TEXT.contains(&key) && form.data >= JSON_VALUES => unquote(value)?,
            _ => value.to_owned(),
        }
    };
    plain_value(&canonical).then_some(canonical)
}

fn encode_binding(canonical: &str, form: Form) -> Option<String> {
    if KEY_INTERMEDIATE.contains(&form.data) {
        return None;
    }
    let (name, modifier) = match canonical.split_once(':') {
        Some((name, modifier)) => (name, Some(modifier)),
        None => (canonical, None),
    };
    let key = if form.data >= KEY_NAMES {
        name.to_owned()
    } else {
        code_of(name)?.to_string()
    };
    Some(match modifier {
        Some(modifier) if form.modifiers => format!("{key}:{modifier}"),
        _ => key,
    })
}

fn decode_binding(value: &str, form: Form) -> Option<String> {
    if KEY_INTERMEDIATE.contains(&form.data) {
        return None;
    }
    let (key, modifier) = match value.split_once(':') {
        Some((key, modifier)) if form.modifiers => (key, Some(modifier)),
        Some(_) => return None,
        None => (value, None),
    };
    if let Some(modifier) = modifier
        && !matches!(modifier, "NONE" | "CONTROL" | "SHIFT" | "ALT")
    {
        return None;
    }
    let name = if form.data >= KEY_NAMES {
        if !valid_name(key) {
            return None;
        }
        key.to_owned()
    } else {
        name_of(key.parse().ok()?)?
    };
    Some(match modifier {
        Some(modifier) if modifier != "NONE" => format!("{name}:{modifier}"),
        _ => name,
    })
}

/// A 1.13 key name: `key.keyboard.*`, `key.mouse.*` or `scancode.<n>`.
fn valid_name(name: &str) -> bool {
    (name.starts_with("key.keyboard.")
        || name.starts_with("key.mouse.")
        || name.starts_with("scancode."))
        && name.len() <= 64
        && name
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || b == b'.' || b == b'_')
}

/// LWJGL 2: mouse buttons are `button - 100`; keys come from the game's table.
fn code_of(name: &str) -> Option<i32> {
    match name {
        "key.mouse.left" => return Some(-100),
        "key.mouse.right" => return Some(-99),
        "key.mouse.middle" => return Some(-98),
        _ => {}
    }
    if let Some(button) = name.strip_prefix("key.mouse.") {
        // `key.mouse.4` is the fourth button: 3 counted from 0.
        let button: i32 = button.parse().ok()?;
        return (4..=16).contains(&button).then(|| button - 1 - 100);
    }
    CODES
        .iter()
        .find(|(_, n)| *n == name)
        .map(|(code, _)| *code)
}

fn name_of(code: i32) -> Option<String> {
    if code < 0 {
        let button = code + 100;
        return match button {
            0 => Some("key.mouse.left".to_owned()),
            1 => Some("key.mouse.right".to_owned()),
            2 => Some("key.mouse.middle".to_owned()),
            3..=15 => Some(format!("key.mouse.{}", button + 1)),
            _ => None,
        };
    }
    CODES
        .iter()
        .find(|(c, _)| *c == code)
        .map(|(_, name)| (*name).to_owned())
}

/// `pt_br` as games before 1.11 write it: `pt_BR`.
fn upper_region(code: &str) -> String {
    match code.split_once('_') {
        Some((language, region)) => format!("{language}_{}", region.to_ascii_uppercase()),
        None => code.to_owned(),
    }
}

fn quote(text: &str) -> String {
    let mut out = String::with_capacity(text.len() + 2);
    out.push('"');
    for c in text.chars() {
        if c == '"' || c == '\\' {
            out.push('\\');
        }
        out.push(c);
    }
    out.push('"');
    out
}

/// A JSON string of printable ASCII with only `\"` and `\\` escapes; also a bare
/// word, which the game's lenient reader takes too.
fn unquote(value: &str) -> Option<String> {
    let Some(inner) = value.strip_prefix('"') else {
        return (!value.contains(['"', '\\'])).then(|| value.to_owned());
    };
    let inner = inner.strip_suffix('"')?;
    let mut out = String::with_capacity(inner.len());
    let mut chars = inner.chars();
    while let Some(c) = chars.next() {
        match c {
            '\\' => match chars.next()? {
                c @ ('"' | '\\') => out.push(c),
                _ => return None,
            },
            '"' => return None,
            c => out.push(c),
        }
    }
    Some(out)
}

/// The lines of one `options.txt`, kept in order with their own line ending.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Lines {
    lines: Vec<String>,
    crlf: bool,
}

impl Lines {
    pub fn parse(text: &str) -> Self {
        let crlf = text.contains("\r\n");
        let lines = text
            .split('\n')
            .map(|l| l.strip_suffix('\r').unwrap_or(l).to_owned())
            .filter(|l| !l.is_empty())
            .collect();
        Self { lines, crlf }
    }

    pub fn empty() -> Self {
        Self {
            lines: Vec::new(),
            crlf: cfg!(windows),
        }
    }

    /// The data version the file says, 0 without the line.
    pub fn data_version(&self) -> u32 {
        self.get("version")
            .and_then(|v| v.trim().parse().ok())
            .unwrap_or(0)
    }

    /// The value of `key`: its last line, as the game reads it.
    pub fn get(&self, key: &str) -> Option<&str> {
        self.lines
            .iter()
            .rev()
            .filter_map(|l| l.split_once(':'))
            .find(|(k, _)| *k == key)
            .map(|(_, v)| v)
    }

    /// Every `key:value` line, in order.
    pub fn pairs(&self) -> impl Iterator<Item = (&str, &str)> {
        self.lines.iter().filter_map(|l| l.split_once(':'))
    }

    /// Sets `key` to `value`: its first line is changed and later copies go; a key
    /// not there is added at the end.
    pub fn set(&mut self, key: &str, value: &str) {
        let line = format!("{key}:{value}");
        let mut found = false;
        self.lines.retain_mut(|l| {
            if l.split_once(':').is_some_and(|(k, _)| k == key) {
                if found {
                    return false;
                }
                found = true;
                l.clone_from(&line);
            }
            true
        });
        if !found {
            self.lines.push(line);
        }
    }

    /// Puts `version:<n>` first, as the game writes it.
    pub fn set_data_version(&mut self, data: u32) {
        self.lines
            .retain(|l| !l.split_once(':').is_some_and(|(k, _)| k == "version"));
        self.lines.insert(0, format!("version:{data}"));
    }

    pub fn text(&self) -> String {
        let end = if self.crlf { "\r\n" } else { "\n" };
        let mut out = self.lines.join(end);
        out.push_str(end);
        out
    }
}
