//! An installation's touch controls on a phone, as the card "Touch controls"
//! shows and sets them (stage 5).
//!
//! The game screen keeps where the player put the buttons in `launcher-touch.json` in
//! the game's folder (`TouchLayout.kt`). The card reads which ready layout it is and
//! writes one by its place alone (`{"version":2,"preset":N}` with how the player looks
//! around), which the game screen builds as its editor does. A mod in the same folder
//! could write the file too: it is read as anyone's, bounded, and never followed through
//! a link; only known words come out of it.
use std::io::Read;
use std::path::{Path, PathBuf};
use std::sync::Mutex;

use base64::Engine as _;
use base64::engine::general_purpose::URL_SAFE_NO_PAD;
use serde::Serialize;
use serde_json::{Map, Value, json};

use crate::error::{LauncherError, LauncherResult};
use crate::touch_import::{MAX_KEYS, cleaned, known};

pub const FILE: &str = "launcher-touch.json";
/// As the game screen reads it.
const MAX_BYTES: u64 = 16 * 1024;
const FORMAT: i64 = 2;
/// The ready layouts, in the order of the game screen's `TouchLayout.PRESET_NAMES`.
pub const PRESETS: [&str; 7] = [
    "usual", "bedrock", "fight", "build", "large", "minimal", "left",
];
const SCHEMES: [&str; 3] = ["pad", "joystick", "crosshair"];
const MIN_SENSITIVITY: f64 = 0.25;
const MAX_SENSITIVITY: f64 = 3.0;

/// What the installation's file says.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum TouchState {
    /// No file: the layout for every installation without its own, or the usual one.
    None,
    /// A ready layout, untouched.
    Preset,
    /// The player's own, changed in the editor.
    Own,
    /// A file the game screen will not read: it plays with the usual layout.
    Broken,
}

#[derive(Debug, Clone, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct TouchLayoutView {
    pub state: TouchState,
    /// One of [`PRESETS`] while `state` is `preset`.
    pub preset: Option<&'static str>,
    /// One of the schemes while there is a file the game reads.
    pub scheme: Option<&'static str>,
    /// The layout the game screen will play with ([`clean`]), for its picture.
    pub layout: Value,
    /// The change "Undo" would still take back ([`undoable`]).
    pub undo: Option<u64>,
}

/// The file as JSON, `None` when there is none, `Err(())` when it is not one the game
/// screen reads (too long, not a plain file, not a layout).
fn read_json(game_dir: &Path) -> Result<Option<Map<String, Value>>, ()> {
    let text = match crate::storage::plain::read_small(game_dir, Path::new(FILE), MAX_BYTES) {
        Ok(Some(text)) => text,
        Ok(None) => return Ok(None),
        Err(_) => return Err(()),
    };
    let Ok(Value::Object(json)) = serde_json::from_str::<Value>(&text) else {
        return Err(());
    };
    match whole(&json, "version") {
        Some(1..=FORMAT) => Ok(Some(json)),
        _ => Err(()),
    }
}

/// A whole number only, as the game screen reads it (TouchLayout.kt `whole`): `1.0` is 1,
/// `1.5` and `"1"` are none, so the card and the game never name different layouts.
fn whole(json: &Map<String, Value>, key: &str) -> Option<i64> {
    let n = json.get(key)?;
    if let Some(i) = n.as_i64() {
        return Some(i);
    }
    let f = n.as_f64()?;
    (f.fract() == 0.0 && f >= f64::from(i32::MIN) && f <= f64::from(i32::MAX)).then_some(f as i64)
}

fn preset_of(json: &Map<String, Value>) -> Option<usize> {
    whole(json, "preset")
        .and_then(|n| usize::try_from(n).ok())
        .filter(|&n| n < PRESETS.len())
}

/// The controls a layout may name (`TouchLayout.IDS`, `EXTRAS`).
const CONTROLS: [&str; 12] = [
    "pad",
    "jump",
    "sprint",
    "sneak",
    "attack",
    "use",
    "inventory",
    "chat",
    "view",
    "pause",
    "more",
    "mods",
];
const EXTRAS: [&str; 7] = [
    "drop",
    "swap",
    "players",
    "pick",
    "screenshot",
    "hideHud",
    "gyro",
];
const MOD: &str = "mod:";
const MAX_MODS: usize = 64;
const MODES: [&str; 3] = ["hold", "toggle", "once"];
const WHERES: [&str; 3] = ["game", "menus", "both"];
const MAX_TOGETHER: usize = 3;
const MAX_LABEL: usize = 10;

fn bounded(json: &Map<String, Value>, key: &str, low: f64, high: f64) -> f64 {
    let value = json.get(key).and_then(Value::as_f64);
    let value = value.filter(|v| v.is_finite()).unwrap_or(1.0);
    short(value.clamp(low, high))
}

/// Four digits, as the game screen writes them.
fn short(value: f64) -> f64 {
    (value * 10_000.0).round() / 10_000.0
}

fn mod_button(id: &str) -> bool {
    id.strip_prefix(MOD).is_some_and(|name| {
        (1..=64).contains(&name.len())
            && name
                .bytes()
                .all(|b| matches!(b, b'a'..=b'z' | b'0'..=b'9' | b'_' | b'-'))
    })
}

/// A control's or a key's place, size and how well it is seen.
fn place(one: &Map<String, Value>) -> Map<String, Value> {
    let mut out = Map::new();
    let share = |key: &str| {
        let value = one.get(key).and_then(Value::as_f64);
        value.filter(|v| v.is_finite()).map(|v| v.clamp(0.0, 1.0))
    };
    if let (Some(x), Some(y)) = (share("x"), share("y")) {
        out.insert("x".into(), json!(short(x)));
        out.insert("y".into(), json!(short(y)));
    }
    out.insert("size".into(), json!(bounded(one, "size", 0.6, 1.8)));
    let seen = bounded(one, "opacity", 0.3, 1.0);
    if seen < 1.0 {
        out.insert("opacity".into(), json!(seen));
    }
    out
}

fn key_code(value: &Value) -> Option<i64> {
    let code = value.as_i64()?;
    ((10_000..=10_004).contains(&code) || known(code) == Some(code)).then_some(code)
}

/// A button of the player's own, or none when the game screen would leave it out.
fn own_key(one: &Value) -> Option<Value> {
    let one = one.as_object()?;
    let first = key_code(one.get("key")?)?;
    let mut out = place(one);
    if !out.contains_key("x") {
        return None;
    }
    let mut with: Vec<i64> = Vec::new();
    let more = one.get("with").and_then(Value::as_array);
    for code in more.into_iter().flatten().take(MAX_TOGETHER - 1) {
        if let Some(code) = key_code(code)
            && code != first
            && !with.contains(&code)
        {
            with.push(code);
        }
    }
    let said = |key: &str, known: &[&'static str]| {
        let word = one.get(key).and_then(Value::as_str)?;
        known.iter().find(|k| **k == word).copied()
    };
    let wheel = |code: &i64| matches!(code, 10_003 | 10_004);
    let mode = if wheel(&first) || with.iter().any(wheel) {
        "once"
    } else {
        said("mode", &MODES).unwrap_or("hold")
    };
    let place = said("where", &WHERES).unwrap_or("game");
    let label = one.get("label").and_then(Value::as_str).unwrap_or_default();
    let label = cleaned(label, MAX_LABEL);
    out.insert("key".into(), json!(first));
    if !with.is_empty() {
        out.insert("with".into(), json!(with));
    }
    if mode != "hold" {
        out.insert("mode".into(), json!(mode));
    }
    if place != "game" {
        out.insert("where".into(), json!(place));
    }
    if !label.is_empty() {
        out.insert("label".into(), json!(label));
    }
    Some(Value::Object(out))
}

/// A layout from anyone (a file, a message, the interface) with only what the game screen
/// reads (`TouchLayout.parse`), each number bounded; `None` when it is no layout.
pub fn clean(json: &Value) -> Option<Value> {
    let json = json.as_object()?;
    if !matches!(whole(json, "version"), Some(1..=FORMAT)) {
        return None;
    }
    let flag = |key: &str, usual: bool| json.get(key).and_then(Value::as_bool).unwrap_or(usual);
    let mut out = Map::new();
    out.insert("version".into(), json!(FORMAT));
    let preset = preset_of(json);
    if let Some(n) = preset {
        out.insert("preset".into(), json!(n));
    }
    if flag("autoMods", false) {
        out.insert("autoMods".into(), json!(true));
    }
    let turn = bounded(json, "sensitivity", MIN_SENSITIVITY, MAX_SENSITIVITY);
    out.insert("sensitivity".into(), json!(turn));
    out.insert("invertY".into(), json!(flag("invertY", false)));
    out.insert("vibrate".into(), json!(flag("vibrate", true)));
    if preset.is_some() && !json.contains_key("controls") && !json.contains_key("keys") {
        return Some(Value::Object(out));
    }
    out.insert("opacity".into(), json!(bounded(json, "opacity", 0.3, 1.0)));
    out.insert("scheme".into(), json!(scheme_of(json)));
    let hold = json.get("holdMs").and_then(Value::as_f64);
    let hold = hold.filter(|v| v.is_finite()).unwrap_or(300.0);
    out.insert("holdMs".into(), json!(hold.clamp(150.0, 600.0) as i64));
    out.insert("sneakHold".into(), json!(flag("sneakHold", false)));
    out.insert("leftHanded".into(), json!(flag("leftHanded", false)));
    let mut controls = Map::new();
    let given = json.get("controls").and_then(Value::as_object);
    let mut mods = 0;
    for (id, one) in given.into_iter().flatten() {
        let Some(one) = one.as_object() else { continue };
        let extra = EXTRAS.contains(&id.as_str());
        let of_mod = mod_button(id) && mods < MAX_MODS;
        if !extra && !of_mod && !CONTROLS.contains(&id.as_str()) {
            continue;
        }
        let mut at = place(one);
        if extra && !at.contains_key("x") {
            continue;
        }
        mods += usize::from(of_mod);
        let hidden = one.get("hidden").and_then(Value::as_bool);
        at.insert("hidden".into(), json!(hidden.unwrap_or(false)));
        controls.insert(id.clone(), Value::Object(at));
    }
    out.insert("controls".into(), Value::Object(controls));
    let keys = json.get("keys").and_then(Value::as_array);
    let keys: Vec<Value> = keys
        .into_iter()
        .flatten()
        .take(MAX_KEYS)
        .filter_map(own_key)
        .collect();
    out.insert("keys".into(), json!(keys));
    Some(Value::Object(out))
}

/// The scheme a layout is played with: a ready one by its place alone is built from it,
/// the fights' with the crosshair.
fn scheme_of(json: &Map<String, Value>) -> &'static str {
    let alone = !json.contains_key("controls") && !json.contains_key("keys");
    match (preset_of(json), alone) {
        (Some(2), true) => "crosshair",
        (Some(_), true) => "joystick",
        _ => json
            .get("scheme")
            .and_then(Value::as_str)
            .and_then(|s| SCHEMES.iter().find(|k| **k == s).copied())
            .unwrap_or("joystick"),
    }
}

/// What a layout is, for a card: how the player walks and hits, and how many buttons are
/// the player's own.
#[derive(Debug, Clone, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct TouchFound {
    pub layout: Value,
    pub scheme: &'static str,
    pub preset: Option<&'static str>,
    pub keys: usize,
}

impl TouchFound {
    /// `None` when `json` is no layout.
    pub fn of(json: &Value) -> Option<Self> {
        let layout = clean(json)?;
        let map = layout.as_object()?;
        Some(Self {
            scheme: scheme_of(map),
            preset: preset_of(map).map(|n| PRESETS[n]),
            keys: map
                .get("keys")
                .and_then(Value::as_array)
                .map_or(0, Vec::len),
            layout,
        })
    }
}

/// How the player looks around is theirs, not the layout's.
const LOOK: [&str; 3] = ["sensitivity", "invertY", "vibrate"];

fn with_look(layout: &Value, from: &Value) -> Value {
    let mut out = layout.clone();
    if let Some(map) = out.as_object_mut() {
        for key in LOOK {
            match from.get(key) {
                Some(value) => map.insert(key.into(), value.clone()),
                None => map.remove(key),
            };
        }
    }
    out
}

/// A layout as someone else gets it: without how this player looks around and which of
/// this player's mods stay in the row, only where buttons are.
fn shared(layout: &Value) -> Value {
    let mut out = layout.clone();
    if let Some(map) = out.as_object_mut() {
        for key in LOOK {
            map.remove(key);
        }
        map.remove("autoMods");
        if let Some(controls) = map.get_mut("controls").and_then(Value::as_object_mut) {
            controls.retain(|id, one| !id.starts_with(MOD) || one.get("x").is_some());
        }
    }
    out
}

/// The file a player saves to give away.
pub fn to_file(layout: &Value) -> Vec<u8> {
    let layout = shared(layout);
    match serde_json::to_vec_pretty(&layout) {
        // Laid out for reading, unless that alone makes it longer than a layout may be.
        Ok(text) if text.len() as u64 <= MAX_BYTES => text,
        _ => layout.to_string().into_bytes(),
    }
}

const CODE: &str = "LT2.";
const CODES: [&str; 2] = ["LT2.", "LT1."];
const MAX_CODE: usize = 4096;
/// How much of a longer text is searched for a code.
const MAX_TEXT: usize = 16 * 1024;

/// The layout as the code the game screen copies (`TouchLayout.code`).
pub fn code(layout: &Value) -> String {
    let text = shared(layout).to_string();
    let mut packer = flate2::read::ZlibEncoder::new(text.as_bytes(), flate2::Compression::best());
    let mut packed = Vec::new();
    // Reading from memory into memory does not fail.
    let _ = packer.read_to_end(&mut packed);
    format!("{CODE}{}", URL_SAFE_NO_PAD.encode(packed))
}

/// The layout of the first code in `text` (`TouchLayout.fromCode`): a code comes from
/// anyone, so what it unpacks to is held to the file's own size. `Err(true)`: a code of a
/// newer launcher.
pub fn from_code(text: &str) -> Result<TouchFound, bool> {
    let mut cut = text.len().min(MAX_TEXT);
    while !text.is_char_boundary(cut) {
        cut -= 1;
    }
    let text = text.get(..cut).unwrap_or_default();
    let at = CODES.iter().filter_map(|c| text.find(c)).min();
    let body = &text[at.ok_or(false)? + CODE.len()..];
    let end = body
        .find(|c: char| !c.is_ascii_alphanumeric() && c != '-' && c != '_')
        .unwrap_or(body.len());
    if end == 0 || end > MAX_CODE {
        return Err(false);
    }
    let packed = URL_SAFE_NO_PAD.decode(&body[..end]).map_err(|_| false)?;
    let mut out = Vec::new();
    flate2::read::ZlibDecoder::new(&packed[..])
        .take(MAX_BYTES + 1)
        .read_to_end(&mut out)
        .map_err(|_| false)?;
    from_json(&out)
}

/// Our own file, or what a code holds. `Err(true)`: made by a newer launcher.
pub fn from_json(bytes: &[u8]) -> Result<TouchFound, bool> {
    if bytes.len() as u64 > MAX_BYTES {
        return Err(false);
    }
    let json: Value = serde_json::from_slice(bytes).map_err(|_| false)?;
    TouchFound::of(&json).ok_or_else(|| {
        let ours = json.get("controls").is_some() || json.get("preset").is_some();
        let version = json.as_object().and_then(|j| whole(j, "version"));
        ours && version.is_some_and(|v| v > FORMAT)
    })
}

/// Which layout the installation's game screen will take: its own, else the one for every
/// installation (`for_all`, a file in the app's own folder), else the usual one.
pub fn read(game_dir: &Path, for_all: Option<&Path>) -> TouchLayoutView {
    let usual = || json!({"version": FORMAT, "preset": 0});
    let (state, layout) = match read_json(game_dir) {
        Ok(Some(json)) => (None, clean(&Value::Object(json))),
        Ok(None) => (Some(TouchState::None), for_all.and_then(read_for_all)),
        Err(()) => (Some(TouchState::Broken), None),
    };
    let layout = layout.or_else(|| clean(&usual())).unwrap_or_else(usual);
    let named = layout.as_object().cloned().unwrap_or_default();
    let preset = preset_of(&named);
    TouchLayoutView {
        state: state.unwrap_or(if preset.is_some() {
            TouchState::Preset
        } else {
            TouchState::Own
        }),
        preset: preset.filter(|_| state.is_none()).map(|n| PRESETS[n]),
        scheme: state.is_none().then(|| scheme_of(&named)),
        layout,
        undo: None,
    }
}

fn read_for_all(file: &Path) -> Option<Value> {
    let name = file.file_name()?;
    let text = crate::storage::plain::read_small(file.parent()?, Path::new(name), MAX_BYTES);
    clean(&serde_json::from_str(&text.ok()??).ok()?)
}

/// What the layouts put last took the place of, so "Undo" puts it back: each folder's file
/// as it was, none where there was none, an error where it could not be read. Kept while the launcher runs, for the last change
/// alone, which its number names.
#[derive(Debug)]
struct Replaced {
    number: u64,
    files: Vec<Was>,
    /// The same files as the change left them: the game's editor may write them after it.
    left: Vec<Was>,
}

impl Replaced {
    /// Whether the files are still as the last change left them.
    fn untouched(&self) -> bool {
        !self.files.is_empty()
            && self
                .left
                .iter()
                .all(|(dir, name, then)| text_of(dir, name) == *then)
    }
}

type Was = (PathBuf, String, Result<Option<String>, ()>);

fn text_of(dir: &Path, name: &str) -> Result<Option<String>, ()> {
    crate::storage::plain::read_small(dir, Path::new(name), MAX_BYTES).map_err(|_| ())
}

static REPLACED: Mutex<Replaced> = Mutex::new(Replaced {
    number: 0,
    files: Vec::new(),
    left: Vec::new(),
});

fn replaced() -> std::sync::MutexGuard<'static, Replaced> {
    REPLACED
        .lock()
        .unwrap_or_else(std::sync::PoisonError::into_inner)
}

/// Changes these files with `act`, what was there kept for [`undo`]; of several, all are
/// changed or none. `kept` is held from before the layout there is read until the files
/// are written, so two changes never mix.
fn change(
    kept: &mut Replaced,
    files: &[(&Path, &str)],
    act: impl FnOnce() -> LauncherResult<()>,
) -> LauncherResult<u64> {
    let files: Vec<_> = files
        .iter()
        .map(|(dir, name)| (dir.to_path_buf(), (*name).to_owned(), text_of(dir, name)))
        .collect();
    if let Err(e) = act() {
        if files.len() > 1 {
            let _ = put_back(&files);
        }
        return Err(e);
    }
    kept.number += 1;
    let now = files
        .iter()
        .map(|(dir, name, _)| (dir.clone(), name.clone(), text_of(dir, name)));
    kept.left = now.collect();
    kept.files = files;
    Ok(kept.number)
}

/// A file that is as it was, one that could not be read then or now too, stays untouched.
fn put_back(files: &[Was]) -> LauncherResult<()> {
    let mut all = Ok(());
    for (dir, name, was) in files {
        if text_of(dir, name) == *was {
            continue;
        }
        let one = match was {
            Ok(Some(text)) => write(dir, name, text),
            Ok(None) | Err(()) => remove(dir, name),
        };
        all = all.and(one);
    }
    all
}

/// The last change while [`undo`] would take it back.
pub fn undoable() -> Option<u64> {
    let kept = replaced();
    kept.untouched().then_some(kept.number)
}

/// Puts back what the change `number` replaced, while it is the last one and nothing, such
/// as the game's own editor, has written the layout since.
pub fn undo(number: u64) -> LauncherResult<()> {
    let mut kept = replaced();
    if kept.number != number || !kept.untouched() {
        return Err(LauncherError::invalid_input(
            "This layout change can’t be undone anymore.",
        ));
    }
    put_back(&kept.files)?;
    kept.files.clear();
    Ok(())
}

/// Puts a ready layout in the installation, or takes the file away (`None`): the game
/// screen then takes the layout for every installation without its own, or the usual one.
/// The change's number, for [`undo`].
pub fn set(game_dir: &Path, preset: Option<&str>) -> LauncherResult<u64> {
    let Some(name) = preset else {
        return change(&mut replaced(), &[(game_dir, FILE)], || {
            remove(game_dir, FILE)
        });
    };
    let index = PRESETS
        .iter()
        .position(|p| *p == name)
        .ok_or_else(|| LauncherError::invalid_input("This ready-made layout does not exist."))?;
    put(game_dir, &json!({"version": FORMAT, "preset": index}))
}

/// Someone's layout without both Pause and "More" shows Pause: Back pauses too, which a
/// child may not know.
fn with_way_out(mut layout: Value) -> Value {
    let hidden = |id: &str| layout["controls"][id]["hidden"] == json!(true);
    if hidden("pause")
        && hidden("more")
        && let Some(pause) = layout["controls"]["pause"].as_object_mut()
    {
        pause.remove("hidden");
    }
    layout
}

/// Puts a layout in the installation, how the player looks around kept from the one there.
/// Written whole or not at all.
pub fn put(game_dir: &Path, layout: &Value) -> LauncherResult<u64> {
    let layout = with_way_out(clean(layout).ok_or_else(not_a_layout)?);
    if !game_dir.is_dir() {
        return Err(LauncherError::invalid_input(
            "The installation’s game folder doesn’t exist yet.",
        ));
    }
    let mut kept = replaced();
    let layout = with_look(&layout, &read(game_dir, None).layout);
    change(&mut kept, &[(game_dir, FILE)], || {
        write(game_dir, FILE, &layout.to_string())
    })
}

/// Puts a layout in every installation: it becomes the one of those without their own
/// (`for_all`), and the ones that had their own (`game_dirs`) give it up.
pub fn put_everywhere(
    for_all: &Path,
    game_dirs: &[PathBuf],
    layout: &Value,
) -> LauncherResult<u64> {
    let layout = with_way_out(clean(layout).ok_or_else(not_a_layout)?);
    let (Some(folder), Some(name)) = (for_all.parent(), for_all.file_name()) else {
        return Err(not_written());
    };
    let name = name.to_str().ok_or_else(not_written)?;
    let mut kept = replaced();
    let look = read_for_all(for_all)
        .or_else(|| {
            let own = game_dirs.iter().map(|dir| read(dir, None));
            own.filter(|v| matches!(v.state, TouchState::Own | TouchState::Preset))
                .map(|v| v.layout)
                .next()
        })
        .unwrap_or_else(|| json!({}));
    let layout = with_look(&layout, &look);
    let mut files = vec![(folder, name)];
    files.extend(
        game_dirs
            .iter()
            .filter(|dir| std::fs::symlink_metadata(dir.join(FILE)).is_ok())
            .map(|dir| (dir.as_path(), FILE)),
    );
    change(&mut kept, &files, || {
        write(folder, name, &layout.to_string())?;
        files[1..]
            .iter()
            .try_for_each(|(dir, name)| remove(dir, name))
    })
}

fn write(folder: &Path, name: &str, text: &str) -> LauncherResult<()> {
    // A link in its place, to a folder too, is replaced by the file.
    let folder_there = std::fs::symlink_metadata(folder.join(name)).is_ok_and(|m| m.is_dir());
    if text.len() as u64 > MAX_BYTES || folder_there {
        return Err(not_written());
    }
    crate::storage::plain::replace(folder, name, text.as_bytes(), false).map_err(|_| not_written())
}

/// Takes the file away, never through a link in the folder's place; a link in the file's
/// own place goes, not what it leads to.
fn remove(folder: &Path, name: &str) -> LauncherResult<()> {
    if std::fs::symlink_metadata(folder.join(name)).is_ok_and(|m| m.is_symlink()) {
        write(folder, name, "")?;
    }
    crate::storage::plain::remove(folder, Path::new(name))
        .map(drop)
        .map_err(|_| not_written())
}

fn not_written() -> LauncherError {
    LauncherError::internal("Couldn’t save the touch layout.")
}

fn not_a_layout() -> LauncherError {
    LauncherError::invalid_input("This is not a touch layout.")
}

#[cfg(test)]
mod tests {
    #![allow(clippy::unwrap_used)]
    use super::*;

    #[test]
    fn a_layout_of_someone_else_leaves_a_way_to_the_menu() {
        let _turn = turn();
        let dir = tempfile::tempdir().unwrap();
        let hidden = |ids: &[&str]| {
            let all = ids
                .iter()
                .map(|id| ((*id).to_owned(), json!({"size": 1.0, "hidden": true})));
            json!({"version": 2, "controls": all.collect::<Map<_, _>>(), "keys": []})
        };
        let pause = |layout: &Value| {
            put(dir.path(), layout).unwrap();
            read(dir.path()).layout["controls"]["pause"]["hidden"] == json!(true)
        };
        assert!(!pause(&hidden(&["pause", "more"])));
        assert!(pause(&hidden(&["pause"])));
        let all = dir.path().join("all.json");
        put_everywhere(&all, &[], &hidden(&["pause", "more"])).unwrap();
        let all = read_for_all(&all).unwrap();
        assert!(all["controls"]["pause"]["hidden"] != json!(true));
    }

    // "Undo" keeps one change for the whole launcher: the tests that change take turns.
    static TURN: Mutex<()> = Mutex::new(());

    fn turn() -> std::sync::MutexGuard<'static, ()> {
        TURN.lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner)
    }

    fn read(dir: &Path) -> TouchLayoutView {
        super::read(dir, None)
    }

    fn set(dir: &Path, preset: Option<&str>) -> LauncherResult<TouchLayoutView> {
        super::set(dir, preset).map(|_| read(dir))
    }

    fn with(text: &str) -> tempfile::TempDir {
        let dir = tempfile::tempdir().unwrap();
        std::fs::write(dir.path().join(FILE), text).unwrap();
        dir
    }

    #[test]
    fn the_layout_is_read_as_the_game_screen_reads_it() {
        let dir = tempfile::tempdir().unwrap();
        assert_eq!(read(dir.path()).state, TouchState::None);
        let own = with(r#"{"version":2,"scheme":"pad","controls":{"jump":{"size":1.2}}}"#);
        let view = read(own.path());
        assert_eq!((view.state, view.preset), (TouchState::Own, None));
        assert_eq!(view.scheme, Some("pad"));
        let kept = with(r#"{"version":2,"preset":3,"scheme":"joystick","controls":{}}"#);
        assert_eq!(read(kept.path()).preset, Some("build"));
        let alone = with(r#"{"version":2,"preset":2}"#);
        assert_eq!(read(alone.path()).scheme, Some("crosshair"));
        let old = with(r#"{"version":1,"opacity":0.5,"controls":{}}"#);
        assert_eq!(read(old.path()).state, TouchState::Own);
        // A whole number written with a point is that number, as on the game screen.
        let point = with(r#"{"version":2.0,"preset":1.0,"controls":{}}"#);
        assert_eq!(read(point.path()).preset, Some("bedrock"));
        let unknown = with("{\"version\":2,\"scheme\":\"wasd\\u202e\",\"controls\":{}}");
        assert_eq!(read(unknown.path()).scheme, Some("joystick"));
    }

    #[test]
    fn junk_reads_as_broken_and_names_nothing() {
        for text in [
            "",
            "[]",
            "not json",
            r#"{"version":3}"#,
            r#"{"version":"2"}"#,
            r#"{"version":0}"#,
            r#"{"preset":1}"#,
        ] {
            assert_eq!(read(with(text).path()).state, TouchState::Broken, "{text}");
        }
        let big = format!(r#"{{"version":2,"pad":"{}"}}"#, "x".repeat(17 * 1024));
        assert_eq!(read(with(&big).path()).state, TouchState::Broken);
        for preset in ["-1", "7", "99999999999999999999", "1.5", "\"bedrock\""] {
            let dir = with(&format!(
                r#"{{"version":2,"preset":{preset},"controls":{{}}}}"#
            ));
            let view = read(dir.path());
            assert_eq!(view.preset, None, "{preset}");
        }
        let dir = tempfile::tempdir().unwrap();
        std::fs::create_dir(dir.path().join(FILE)).unwrap();
        assert_eq!(read(dir.path()).state, TouchState::Broken);
    }

    #[cfg(unix)]
    #[test]
    fn a_link_is_not_followed() {
        let _turn = turn();
        let outside = with(r#"{"version":2,"preset":1}"#);
        let dir = tempfile::tempdir().unwrap();
        std::os::unix::fs::symlink(outside.path().join(FILE), dir.path().join(FILE)).unwrap();
        assert_eq!(read(dir.path()).state, TouchState::Broken);
        // Setting a layout replaces the link, never the file it points at.
        set(dir.path(), Some("usual")).unwrap();
        assert!(
            !std::fs::symlink_metadata(dir.path().join(FILE))
                .unwrap()
                .is_symlink()
        );
        assert_eq!(
            std::fs::read_to_string(outside.path().join(FILE)).unwrap(),
            r#"{"version":2,"preset":1}"#
        );
    }

    #[cfg(target_os = "linux")]
    #[test]
    fn a_pipe_in_the_file_place_does_not_hold_the_read() {
        let dir = tempfile::tempdir().unwrap();
        crate::test_script::fifo(dir.path().join(FILE));
        assert_eq!(read(dir.path()).state, TouchState::Broken);
        assert!(crate::storage::plain::read_small(dir.path(), Path::new(FILE), 64).is_err());
    }

    #[test]
    fn a_ready_layout_keeps_how_the_player_looks_around() {
        let _turn = turn();
        let dir =
            with(r#"{"version":2,"sensitivity":2.5,"invertY":true,"vibrate":false,"controls":{}}"#);
        let view = set(dir.path(), Some("fight")).unwrap();
        assert_eq!(view.state, TouchState::Preset);
        assert_eq!(view.preset, Some("fight"));
        let json: Value =
            serde_json::from_str(&std::fs::read_to_string(dir.path().join(FILE)).unwrap()).unwrap();
        assert_eq!(
            json,
            json!({"version":2,"preset":2,"sensitivity":2.5,"invertY":true,"vibrate":false})
        );
        let wild = with(r#"{"version":2,"sensitivity":1e300,"invertY":"yes","controls":{}}"#);
        set(wild.path(), Some("usual")).unwrap();
        let json: Value =
            serde_json::from_str(&std::fs::read_to_string(wild.path().join(FILE)).unwrap())
                .unwrap();
        assert_eq!(json["sensitivity"], json!(MAX_SENSITIVITY));
        assert_eq!(json["invertY"], json!(false));
        // From a broken file only the usual look.
        let broken = with("{");
        set(broken.path(), Some("left")).unwrap();
        assert_eq!(read(broken.path()).preset, Some("left"));
    }

    #[test]
    fn only_known_layouts_are_written_and_taking_one_away_leaves_none() {
        let _turn = turn();
        let dir = with(r#"{"version":2,"controls":{}}"#);
        for name in ["", "own", "USUAL", "usual ", "../usual", "left\u{0}"] {
            assert!(set(dir.path(), Some(name)).is_err(), "{name:?}");
        }
        assert_eq!(read(dir.path()).state, TouchState::Own);
        assert_eq!(set(dir.path(), None).unwrap().state, TouchState::None);
        assert_eq!(set(dir.path(), None).unwrap().state, TouchState::None);
        let gone = tempfile::tempdir().unwrap();
        assert!(set(&gone.path().join("missing"), Some("usual")).is_err());
        let folder = tempfile::tempdir().unwrap();
        std::fs::create_dir(folder.path().join(FILE)).unwrap();
        assert!(set(folder.path(), Some("usual")).is_err());
        assert!(set(folder.path(), None).is_err());
    }

    fn full() -> Value {
        let keys: Vec<Value> = (0..40)
            .map(|n| {
                json!({"key": 29 + n % 26, "with": [113, 10_001], "x": f64::from(n) * 0.0237, "y": 0.123_456_7 + f64::from(n) * 0.0191,
                    "size": 0.6 + f64::from(n) * 0.027, "opacity": 0.35 + f64::from(n) * 0.013, "mode": "toggle",
                    "label": format!("\u{41a}\u{43b}\u{430}\u{432}\u{438}\u{448}\u{430}{n}"), "where": "both"})
            })
            .collect();
        let controls: Map<String, Value> = CONTROLS
            .iter()
            .chain(&EXTRAS)
            .enumerate()
            .map(|(n, id)| {
                let n = n as f64;
                ((*id).to_owned(), json!({"x": 0.0373 * n, "y": 0.9 - 0.0291 * n, "size": 0.7 + 0.03 * n, "opacity": 0.31 + 0.017 * n}))
            })
            .collect();
        json!({"version": 2, "scheme": "crosshair", "sensitivity": 2.0, "controls": controls, "keys": keys})
    }

    #[test]
    fn a_code_gives_the_layout_back_and_a_full_one_fits_a_message() {
        let layout = clean(&full()).unwrap();
        assert_eq!(layout["keys"].as_array().unwrap().len(), MAX_KEYS);
        assert!((layout.to_string().len() as u64) < MAX_BYTES);
        let code = code(&layout);
        assert!(code.len() < 1900, "{}", code.len());
        let got = from_code(&format!("My layout:\n{code} !")).unwrap();
        assert_eq!((got.keys, got.scheme), (MAX_KEYS, "crosshair"));
        assert_eq!(got.layout["controls"], layout["controls"]);
        assert_eq!(got.layout["keys"], layout["keys"]);
        // How the player looks around is not sent.
        assert_eq!(got.layout["sensitivity"], json!(1.0));
        let file = to_file(&layout);
        assert_eq!(from_json(&file).unwrap(), got);
    }

    #[test]
    fn a_ready_layout_goes_as_its_name() {
        let layout = clean(&json!({"version": 2, "preset": 2, "invertY": true})).unwrap();
        let got = from_code(&code(&layout)).unwrap();
        assert_eq!(
            (got.preset, got.scheme, got.keys),
            (Some("fight"), "crosshair", 0)
        );
        assert!(got.layout.get("controls").is_none());
    }

    #[test]
    fn a_strangers_layout_brings_only_what_the_game_screen_reads() {
        let wild = json!({"version": 2, "scheme": "x", "opacity": -5, "holdMs": 1e12, "url": "https://x.example",
            "controls": {"jump": {"x": 7, "y": -3, "size": 99, "run": "x"}, "drop": {"size": 1}, "mod:../x": {"size": 1},
                "mod:zoom": {"x": 0.5}, "nope": {"x": 0.1, "y": 0.1}, "use": 7},
            "keys": [7, {"key": 29}, {"key": 9999, "x": 0.1, "y": 0.1}, {"key": "29", "x": 0.1, "y": 0.1},
                {"key": 10_003, "with": [29, 29, 30, 31], "x": 0.1, "y": 0.1, "mode": "hold", "label": "\u{202e}a\u{0}b<b>cdefghijk", "where": "?"}]});
        let got = TouchFound::of(&wild).unwrap();
        assert_eq!(
            got.layout,
            json!({"version": 2, "scheme": "joystick", "opacity": 0.3, "holdMs": 600, "sensitivity": 1.0, "invertY": false,
                "vibrate": true, "sneakHold": false, "leftHanded": false,
                "controls": {"jump": {"x": 1.0, "y": 0.0, "size": 1.8, "hidden": false}, "mod:zoom": {"size": 1.0, "hidden": false}},
                "keys": [{"key": 10_003, "with": [29], "x": 0.1, "y": 0.1, "size": 1.0, "mode": "once", "label": "ab<b>cdefg"}]})
        );
        for bad in [
            json!([]),
            json!({}),
            json!({"version": 3}),
            json!("x"),
            json!(null),
        ] {
            assert_eq!(TouchFound::of(&bad), None, "{bad}");
        }
    }

    #[test]
    fn junk_codes_are_refused() {
        let bomb = {
            let zeros = vec![b' '; 40 * 1024 * 1024];
            let mut out = Vec::new();
            flate2::read::ZlibEncoder::new(&zeros[..], flate2::Compression::best())
                .take(3000)
                .read_to_end(&mut out)
                .unwrap();
            format!("LT2.{}", URL_SAFE_NO_PAD.encode(out))
        };
        let good = code(&clean(&full()).unwrap());
        for text in [
            "",
            "LT2.",
            "LT2.a",
            "LT3.eNqrVg",
            "hello",
            &bomb,
            &good[..good.len() / 2],
            &format!("LT2.{}", "A".repeat(5000)),
            &"я".repeat(20_000),
        ] {
            assert_eq!(from_code(text), Err(false), "{}", text.len());
        }
        assert_eq!(from_json(br#"{"version":3,"controls":{}}"#), Err(true));
        assert_eq!(from_json(br#"{"version":3}"#), Err(false));
    }

    #[test]
    fn a_received_layout_keeps_how_the_player_looks_and_can_be_undone() {
        let _turn = turn();
        let old = r#"{"version":2,"sensitivity":2.5,"invertY":true,"controls":{}}"#;
        let dir = with(old);
        let number = put(dir.path(), &full()).unwrap();
        let view = read(dir.path());
        assert_eq!(view.layout["sensitivity"], json!(2.5));
        assert_eq!(view.layout["invertY"], json!(true));
        assert!(undo(number + 1).is_err() && undo(number.wrapping_sub(1)).is_err());
        undo(number).unwrap();
        assert!(undo(number).is_err(), "undone once");
        let text = std::fs::read_to_string(dir.path().join(FILE)).unwrap();
        assert_eq!(text, old);
        assert!(put(dir.path(), &json!({"version": 9})).is_err());
        // Where there was none, there is none again.
        let empty = tempfile::tempdir().unwrap();
        let number = super::set(empty.path(), Some("fight")).unwrap();
        undo(number).unwrap();
        assert_eq!(read(empty.path()).state, TouchState::None);
    }

    #[test]
    fn what_the_player_moved_in_the_game_is_not_undone() {
        let _turn = turn();
        let dir = with(r#"{"version":2,"preset":3}"#);
        let number = super::set(dir.path(), Some("fight")).unwrap();
        assert_eq!(undoable(), Some(number));
        let moved = r#"{"version":2,"controls":{"jump":{"x":0.5,"y":0.5}}}"#;
        std::fs::write(dir.path().join(FILE), moved).unwrap();
        assert_eq!(undoable(), None);
        assert!(undo(number).is_err());
        let text = std::fs::read_to_string(dir.path().join(FILE)).unwrap();
        assert_eq!(text, moved);
        // Taken away and arranged anew in the game: the same.
        let number = super::set(dir.path(), None).unwrap();
        std::fs::write(dir.path().join(FILE), moved).unwrap();
        assert!(undoable().is_none() && undo(number).is_err());
    }

    #[test]
    fn a_change_that_fails_leaves_the_files_and_the_last_undo() {
        let _turn = turn();
        let app = tempfile::tempdir().unwrap();
        let for_all = app.path().join("launcher-touch-default.json");
        let first = with(r#"{"version":2,"preset":3}"#);
        let blocked = tempfile::tempdir().unwrap();
        std::fs::create_dir(blocked.path().join(FILE)).unwrap();
        let number = super::set(first.path(), Some("fight")).unwrap();
        let dirs = [first.path().to_path_buf(), blocked.path().to_path_buf()];
        assert!(put_everywhere(&for_all, &dirs, &full()).is_err());
        assert!(!for_all.exists());
        assert_eq!(read(first.path()).preset, Some("fight"));
        undo(number).unwrap();
        assert_eq!(read(first.path()).preset, Some("build"));
    }

    #[cfg(unix)]
    #[test]
    fn a_failed_change_leaves_what_it_could_not_read() {
        let _turn = turn();
        let app = tempfile::tempdir().unwrap();
        let first = with(r#"{"version":2,"preset":3}"#);
        let blocked = tempfile::tempdir().unwrap();
        std::fs::create_dir(blocked.path().join(FILE)).unwrap();
        // Not text: it reads as an error, and the change stops before it.
        let odd = tempfile::tempdir().unwrap();
        std::fs::write(odd.path().join(FILE), [0xff, 0xfe]).unwrap();
        let dirs = [&first, &blocked, &odd].map(|dir| dir.path().to_path_buf());
        assert!(put_everywhere(&app.path().join("all.json"), &dirs, &full()).is_err());
        assert_eq!(read(first.path()).preset, Some("build"));
        assert_eq!(std::fs::read(odd.path().join(FILE)).unwrap(), [0xff, 0xfe]);
    }

    #[cfg(unix)]
    #[test]
    fn a_layout_is_not_taken_away_through_a_link() {
        let _turn = turn();
        let real = with(r#"{"version":2,"preset":3}"#);
        let around = tempfile::tempdir().unwrap();
        let folder = around.path().join("game");
        std::os::unix::fs::symlink(real.path(), &folder).unwrap();
        assert!(super::set(&folder, None).is_err());
        assert!(real.path().join(FILE).is_file());
        // A link in the file's own place goes alone.
        let dir = tempfile::tempdir().unwrap();
        std::os::unix::fs::symlink(real.path().join(FILE), dir.path().join(FILE)).unwrap();
        super::set(dir.path(), None).unwrap();
        assert!(std::fs::symlink_metadata(dir.path().join(FILE)).is_err());
        assert!(real.path().join(FILE).is_file());
    }

    #[cfg(unix)]
    #[test]
    fn a_link_in_the_place_of_the_file_is_replaced() {
        let _turn = turn();
        let elsewhere = tempfile::tempdir().unwrap();
        let dir = tempfile::tempdir().unwrap();
        std::os::unix::fs::symlink(elsewhere.path(), dir.path().join(FILE)).unwrap();
        put(dir.path(), &full()).unwrap();
        let meta = std::fs::symlink_metadata(dir.path().join(FILE)).unwrap();
        assert!(meta.is_file());
    }

    #[test]
    fn a_code_in_a_long_text_and_a_large_file_are_read() {
        let good = code(&full());
        let found = from_code(&good).unwrap();
        for lead in ["", "a"] {
            let text = format!("{lead}{good} {}", "\u{1F600}".repeat(8000));
            assert_eq!(from_code(&text).unwrap().layout, found.layout);
        }
        let controls: Map<String, Value> = (0..350)
            .map(|i| (format!("mod:a{i}"), json!({"x": 0.5, "y": 0.5})))
            .collect();
        let large = json!({"version": 2, "controls": controls});
        assert!(serde_json::to_vec_pretty(&large).unwrap().len() as u64 > MAX_BYTES);
        assert!(to_file(&large).len() as u64 <= MAX_BYTES);
    }

    #[test]
    fn a_layout_for_every_installation_takes_the_place_of_their_own() {
        let _turn = turn();
        let app = tempfile::tempdir().unwrap();
        let for_all = app.path().join("launcher-touch-default.json");
        let own = with(r#"{"version":2,"preset":3,"sensitivity":2.0}"#);
        let none = tempfile::tempdir().unwrap();
        let dirs = [own.path().to_path_buf(), none.path().to_path_buf()];
        let number = put_everywhere(&for_all, &dirs, &full()).unwrap();
        for dir in &dirs {
            let view = super::read(dir, Some(&for_all));
            assert_eq!(view.state, TouchState::None);
            assert_eq!(view.layout["keys"].as_array().unwrap().len(), MAX_KEYS);
            assert_eq!(view.layout["sensitivity"], json!(2.0));
        }
        undo(number).unwrap();
        assert!(!for_all.exists());
        assert_eq!(read(own.path()).preset, Some("build"));
        assert_eq!(
            super::read(none.path(), Some(&for_all)).layout["preset"],
            json!(0)
        );
    }
}
