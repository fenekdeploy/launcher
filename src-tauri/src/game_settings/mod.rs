//! Shared game settings between installations: the player sets controls,
//! sound, language and chat, and the interface once, and every installation gets
//! them. Graphics, resource packs and worlds stay each installation's own.
//!
//! The launcher keeps the values in `game-settings.json` of its data folder. Before
//! a launch it writes them into the installation's `options.txt` in the form that
//! file's version reads ([`options`]) and remembers what it wrote
//! (`instances/<id>/game-settings.json`). After the game, and before the next
//! launch, what differs from that is what the player changed in the game: it goes
//! back into the kept values, setting by setting, so two games open at once do not
//! undo each other.
//!
//! A file that is a link, too large or not UTF-8 is never touched. The first time
//! an installation is written, its own `options.txt` is copied to
//! `instances/<id>/options.own.txt`, which turning the shared settings off for it
//! puts back. Nothing of the values is logged or sent.

pub mod conflicts;
pub mod data_version;
pub mod gamepad;
pub mod keys;
pub mod language;
pub mod options;
pub mod packs;
pub mod servers;

#[cfg(test)]
mod tests;

use std::collections::BTreeMap;
use std::io;
use std::path::{Path, PathBuf};
use std::sync::Mutex;

use serde::{Deserialize, Serialize};

use crate::storage::document::{self, Loaded};
use crate::storage::paths::{DataRoot, InstanceId};
use options::{Form, Group, Lines};

const OPTIONS: &str = "options.txt";
/// The longest `options.txt` read (the game's own is a few kilobytes).
pub(crate) const MAX_OPTIONS_BYTES: u64 = 256 * 1024;
/// The most settings kept: vanilla has about 150, mods add their keys.
const MAX_VALUES: usize = 2048;

/// One change of the kept values at a time: launches and game exits of several
/// installations may meet.
static KEPT: Mutex<()> = Mutex::new(());

/// The choice in Settings → Game. A damaged stored value reads as its default.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Choice {
    pub on: bool,
    pub controls: bool,
    pub sound: bool,
    pub language: bool,
    pub interface: bool,
    pub servers: bool,
    /// The controller mod's own settings, between installations with the
    /// same mod.
    pub gamepad: bool,
    /// The installation the kept values were first taken from.
    pub from: Option<InstanceId>,
    /// The game's language, as [`language::Choice::stored`] writes it: empty
    /// for the launcher's, a game code, or missing in settings from before.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub lang: Option<String>,
}

impl Default for Choice {
    fn default() -> Self {
        Self {
            on: true,
            controls: true,
            sound: true,
            language: true,
            interface: true,
            servers: true,
            gamepad: true,
            from: None,
            lang: Some(String::new()),
        }
    }
}

impl<'de> Deserialize<'de> for Choice {
    fn deserialize<D: serde::Deserializer<'de>>(deserializer: D) -> Result<Self, D::Error> {
        let value = serde_json::Value::deserialize(deserializer)?;
        let Some(fields) = value.as_object() else {
            return Ok(Self::default());
        };
        let flag = |name: &str| {
            fields
                .get(name)
                .and_then(serde_json::Value::as_bool)
                .unwrap_or(true)
        };
        Ok(Self {
            on: flag("on"),
            controls: flag("controls"),
            sound: flag("sound"),
            language: flag("language"),
            interface: flag("interface"),
            servers: flag("servers"),
            gamepad: flag("gamepad"),
            from: fields
                .get("from")
                .and_then(serde_json::Value::as_str)
                .and_then(|id| id.parse().ok()),
            lang: fields
                .get("lang")
                .and_then(serde_json::Value::as_str)
                .and_then(|s| {
                    language::Choice::from_stored(Some(s))
                        .stored()
                        .map(str::to_owned)
                }),
        })
    }
}

/// A change of [`Choice`]; fields left out stay.
#[derive(Debug, Clone, Default, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct ChoicePatch {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub on: Option<bool>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub controls: Option<bool>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub sound: Option<bool>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub language: Option<bool>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub interface: Option<bool>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub servers: Option<bool>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub gamepad: Option<bool>,
    /// Take all the values from this installation now ("Change").
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub from: Option<InstanceId>,
    /// The game's language: empty for the launcher's, else a game code.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub lang: Option<String>,
}

impl Choice {
    pub fn apply(&mut self, patch: &ChoicePatch) {
        let set = |field: &mut bool, value: Option<bool>| {
            if let Some(value) = value {
                *field = value;
            }
        };
        set(&mut self.on, patch.on);
        set(&mut self.controls, patch.controls);
        set(&mut self.sound, patch.sound);
        set(&mut self.language, patch.language);
        set(&mut self.interface, patch.interface);
        set(&mut self.servers, patch.servers);
        set(&mut self.gamepad, patch.gamepad);
        if let Some(from) = patch.from {
            self.from = Some(from);
        }
        if let Some(lang) = &patch.lang
            && (lang.is_empty() || language::plain_code(lang))
        {
            self.lang = Some(lang.clone());
        }
    }

    /// The game's language choice.
    pub fn language(&self) -> language::Choice {
        language::Choice::from_stored(self.lang.as_deref())
    }

    /// The groups written, none while the whole is off.
    pub fn groups(&self) -> Vec<Group> {
        if !self.on {
            return Vec::new();
        }
        [
            (self.controls, Group::Controls),
            (self.sound, Group::Sound),
            (self.language, Group::Language),
            (self.interface, Group::Interface),
        ]
        .into_iter()
        .filter_map(|(on, group)| on.then_some(group))
        .collect()
    }
}

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
struct Kept {
    schema_version: u64,
    #[serde(default)]
    values: BTreeMap<String, String>,
}

impl Kept {
    fn new() -> Self {
        Self {
            schema_version: document::SCHEMA_VERSION,
            values: BTreeMap::new(),
        }
    }

    /// Only well-formed settings of a shared group, at most [`MAX_VALUES`].
    fn clean(mut self) -> Self {
        self.values.retain(|key, value| {
            options::plain_key(key)
                && options::group_of(key).is_some()
                && options::canonical_key(key) == key
                && options::plain_value(value)
        });
        while self.values.len() > MAX_VALUES {
            self.values.pop_last();
        }
        self
    }
}

fn kept_path(root: &DataRoot) -> PathBuf {
    root.path().join("game-settings.json")
}

fn written_path(root: &DataRoot, id: InstanceId) -> PathBuf {
    root.instance_dir(id).join("game-settings.json")
}

/// The installation's own `options.txt`, from before the first shared write.
pub fn own_path(root: &DataRoot, id: InstanceId) -> PathBuf {
    root.instance_dir(id).join("options.own.txt")
}

fn load(path: &Path) -> Kept {
    match document::load::<Kept>(path, None) {
        Ok(Loaded::Valid(kept) | Loaded::RecoveredFromBackup { value: kept, .. }) => kept.clean(),
        _ => Kept::new(),
    }
}

fn save(path: &Path, kept: &Kept) -> io::Result<()> {
    document::save(path, kept, None)
}

/// The kept values, as sync between devices reads them.
pub fn kept_values(root: &DataRoot) -> BTreeMap<String, String> {
    let _one = crate::sync::lock(&KEPT);
    load(&kept_path(root)).values
}

/// Values from the account's other devices: each well-formed one of a
/// shared group replaces this device's, and goes into installations with their
/// next launch. The number that changed.
pub fn take_values(root: &DataRoot, values: &BTreeMap<String, String>) -> io::Result<usize> {
    let _one = crate::sync::lock(&KEPT);
    let path = kept_path(root);
    let mut kept = load(&path);
    let mut changed = 0;
    for (key, value) in values {
        let sound = options::plain_key(key)
            && options::group_of(key).is_some()
            && options::canonical_key(key) == key
            && options::plain_value(value);
        if sound && kept.values.get(key) != Some(value) {
            kept.values.insert(key.clone(), value.clone());
            changed += 1;
        }
    }
    if changed > 0 {
        save(&path, &kept.clean())?;
    }
    Ok(changed)
}

/// The installation's `options.txt`: `Ok(None)` when there is none, an error for a
/// file that is not to be touched. The game in the sandbox may swap it at any time
/// so it is opened once, without following a link or waiting on a pipe, and
/// read from that handle up to a bound. Every reader of the game's `options.txt` reads
/// it through this.
pub(crate) fn read_options(game: &Path) -> io::Result<Option<String>> {
    crate::storage::plain::read_small(game, Path::new(OPTIONS), MAX_OPTIONS_BYTES)
        .map_err(|_| io::Error::other("options.txt is not a plain text file"))
}

/// The launcher's own copy of `options.txt` beside the game folder, which no game
/// writes.
fn read_options_file(path: &Path) -> io::Result<Option<String>> {
    match std::fs::symlink_metadata(path) {
        Err(e) if e.kind() == io::ErrorKind::NotFound => return Ok(None),
        Err(e) => return Err(e),
        Ok(meta) if !meta.is_file() || meta.len() > MAX_OPTIONS_BYTES => {
            return Err(io::Error::other("options.txt is not a plain file"));
        }
        Ok(_) => {}
    }
    let bytes = std::fs::read(path)?;
    String::from_utf8(bytes)
        .map(Some)
        .map_err(|_| io::Error::other("options.txt is not UTF-8"))
}

/// One value of the installation's own `options.txt` in `game` (the
/// difficulty of worlds before 1.8, which the game keeps there, not in the world).
/// None without the file, a line for `key`, or for a file not to be touched.
pub fn own_value(game: &Path, key: &str) -> Option<String> {
    let text = read_options(game).ok()??;
    Lines::parse(&text).get(key).map(str::to_owned)
}

/// Sets one value of the installation's own `options.txt` in `game`, which must be
/// there; the other lines stay as they are.
pub fn set_own_value(game: &Path, key: &str, value: &str) -> io::Result<()> {
    if !options::plain_key(key) || !options::plain_value(value) {
        return Err(io::Error::other("not a plain options.txt value"));
    }
    let _one = crate::sync::lock(&KEPT);
    let text = read_options(game)?.ok_or_else(|| io::Error::other("no options.txt"))?;
    let mut lines = Lines::parse(&text);
    lines.set(key, value);
    crate::storage::atomic::write(&game.join(OPTIONS), lines.text().as_bytes())
}

/// The shared settings a file holds, in kept form. A setting under its old and new
/// name is taken from the new one.
pub fn values_of(lines: &Lines, modifiers: bool) -> BTreeMap<String, String> {
    let form = Form {
        data: lines.data_version(),
        modifiers,
    };
    let mut values = BTreeMap::new();
    let mut old = Vec::new();
    for (key, value) in lines.pairs() {
        if !options::plain_key(key) || options::group_of(key).is_none() {
            continue;
        }
        let canonical = options::canonical_key(key);
        let Some(decoded) = options::decode(key, value, form) else {
            continue;
        };
        if canonical == key {
            values.insert(key.to_owned(), decoded);
        } else {
            old.push((canonical.to_owned(), decoded));
        }
    }
    for (key, value) in old {
        values.entry(key).or_insert(value);
    }
    values
}

/// Equal values; numbers that differ only in the last digits a float keeps (1.12
/// writes floats, 1.19 doubles) are the same.
fn same(a: &str, b: &str) -> bool {
    a == b || matches!((a.parse::<f64>(), b.parse::<f64>()), (Ok(x), Ok(y)) if (x - y).abs() < 1e-6)
}

fn enabled(groups: &[Group], key: &str) -> bool {
    options::group_of(key).is_some_and(|g| groups.contains(&g))
}

/// What [`take_back`] took in.
#[derive(Debug, Default)]
struct Taken {
    /// Anything.
    changed: bool,
    /// The language the player picked in the game over the one the launcher wrote
    ///
    lang: Option<String>,
}

/// Takes in what the player changed in the game since the launcher last wrote this
/// installation, and remembers the file as it is now.
fn take_back(
    root: &DataRoot,
    id: InstanceId,
    kept: &mut Kept,
    groups: &[Group],
    modifiers: bool,
) -> Taken {
    let mut taken = Taken::default();
    let path = written_path(root, id);
    if !path.is_file() {
        return taken;
    }
    let written = load(&path);
    let Ok(Some(text)) = read_options(&root.game_dir(id)) else {
        return taken;
    };
    let now = values_of(&Lines::parse(&text), modifiers);
    for (key, value) in &now {
        if !enabled(groups, key) {
            continue;
        }
        let new = match written.values.get(key) {
            Some(was) => {
                let changed = !same(was, value);
                if changed && key == "lang" && language::plain_code(value) {
                    taken.lang = Some(value.clone());
                }
                changed
            }
            // A setting the launcher did not write: a mod's new key, say.
            None => !kept.values.contains_key(key),
        };
        if new && (kept.values.len() < MAX_VALUES || kept.values.contains_key(key)) {
            kept.values.insert(key.clone(), value.clone());
            taken.changed = true;
        }
    }
    let mut remembered = Kept::new();
    remembered.values = now
        .into_iter()
        .filter(|(key, _)| enabled(groups, key))
        .collect();
    let _ = save(&path, &remembered);
    taken
}

/// Forge, NeoForge, Cleanroom and lwjgl3ify (Forge underneath) keep a key's
/// modifier in `options.txt`.
pub fn keeps_modifiers(loader: Option<crate::loader::LoaderKind>) -> bool {
    matches!(
        loader,
        Some(
            crate::loader::LoaderKind::Forge
                | crate::loader::LoaderKind::NeoForge
                | crate::loader::LoaderKind::Cleanroom
                | crate::loader::LoaderKind::Lwjgl3ify
        )
    )
}

/// Where the kept values come from while there are none: the installations played
/// most recently first, then `current`.
pub fn seed_order(root: &DataRoot, current: InstanceId, now: i64) -> Vec<InstanceId> {
    let mut order = played_order(root, now);
    if !order.contains(&current) {
        order.push(current);
    }
    order
}

/// The installations played, most recently first; after them those whose every run ended
/// before it came to play.
pub fn played_order(root: &DataRoot, now: i64) -> Vec<InstanceId> {
    let entries = crate::play_history::read(root, now);
    let (unplayed, played): (Vec<_>, Vec<_>) = entries.iter().rev().partition(|e| e.unplayed);
    let mut order: Vec<InstanceId> = Vec::new();
    for entry in played.into_iter().chain(unplayed) {
        if !order.contains(&entry.instance_id) {
            order.push(entry.instance_id);
        }
    }
    order
}

/// What [`before_launch`] did.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Done {
    /// The file was written.
    Written,
    /// Nothing to write, or a file not to be touched.
    Left,
    /// The kept values were empty and came from this installation first.
    Seeded(InstanceId),
}

/// Writes the kept values into the installation's `options.txt` before it starts.
///
/// `game` is the data version of the installation's game ([`data_version::of`]);
/// without it no new file is made. `seed` lists installations to take the values
/// from while there are none yet, the most recently played first. `modifiers` is
/// true for Forge and NeoForge, which keep a key's modifier.
pub fn before_launch(
    root: &DataRoot,
    id: InstanceId,
    game: Option<u32>,
    groups: &[Group],
    seed: &[InstanceId],
    modifiers: bool,
) -> io::Result<Done> {
    before_launch_in(root, id, game, groups, seed, modifiers, None, &|_| true).map(|(done, _)| done)
}

/// [`before_launch`] with the game's language: `lang` is the code the launcher
/// wants this installation to start in, and `has` tells whether its game has a
/// language: a game falls back to `en_us` for one it lacks and writes that back, which
/// would read as the player's choice, so no language it lacks is written. With the
/// language group on `lang` becomes the kept value and is written like the others;
/// with it off it goes only into a brand-new file. A language the player picked in
/// this installation's game since the last launch wins over it and is returned.
#[allow(clippy::too_many_arguments)]
pub fn before_launch_in(
    root: &DataRoot,
    id: InstanceId,
    game: Option<u32>,
    groups: &[Group],
    seed: &[InstanceId],
    modifiers: bool,
    lang: Option<&str>,
    has: &dyn Fn(&str) -> bool,
) -> io::Result<(Done, Option<String>)> {
    let _one = crate::sync::lock(&KEPT);
    let path = kept_path(root);
    let mut kept = load(&path);
    let mut seeded = None;
    if kept.values.is_empty() {
        for from in seed {
            if let Ok(Some(text)) = read_options(&root.game_dir(*from)) {
                kept.values = values_of(&Lines::parse(&text), false);
                kept = kept.clean();
                if !kept.values.is_empty() {
                    seeded = Some(*from);
                    break;
                }
            }
        }
    }
    let took = take_back(root, id, &mut kept, groups, modifiers);
    let chosen = took.lang.clone();
    let lang = lang.filter(|code| chosen.is_none() && language::plain_code(code) && has(code));
    let shared_lang = groups.contains(&Group::Language);
    let mut changed = took.changed || seeded.is_some();
    if let Some(code) = lang
        && shared_lang
        && kept.values.get("lang").map(String::as_str) != Some(code)
    {
        kept.values.insert("lang".to_owned(), code.to_owned());
        changed = true;
    }
    if changed {
        save(&path, &kept)?;
    }
    let game_dir = root.game_dir(id);
    let text = read_options(&game_dir)?;
    // The installation's own file, once, before the first shared write.
    let own = own_path(root, id);
    if let Some(text) = &text
        && !own.exists()
    {
        crate::storage::atomic::write(&own, text.as_bytes())?;
    }
    let made = text.is_none();
    let (mut lines, data, set_version) = match text {
        Some(text) => {
            let lines = Lines::parse(&text);
            let data = lines.data_version();
            match game {
                // Written by a newer game: brought down to this one's form.
                Some(game) if data > game => (lines, game, true),
                _ => (lines, data, false),
            }
        }
        None => match game {
            Some(game) => (Lines::empty(), game, game > 0),
            None => return Ok((seeded.map_or(Done::Left, Done::Seeded), chosen)),
        },
    };
    let form = Form { data, modifiers };
    let mut written = Kept::new();
    let before = lines.clone();
    for (key, value) in &kept.values {
        if !enabled(groups, key) || key == "lang" && !has(value) {
            continue;
        }
        let Some(encoded) = options::encode(key, value, form) else {
            continue;
        };
        for name in options::written_keys(key) {
            // An old name only where the game still has it.
            if name != key
                && lines.get(name).is_none()
                && !(made && data < options::old_name_until(name))
            {
                continue;
            }
            if let Some(value) = options::encode(name, value, form) {
                lines.set(name, &value);
            }
        }
        if let Some(back) = options::decode(key, &encoded, form) {
            written.values.insert(key.clone(), back);
        }
    }
    // The oldest games hold sound and music as switches; a volume there turns both
    // off. The game's own first file says so where the launcher already wrote
    // volumes into this one.
    let own_switches = || {
        read_options_file(&own)
            .ok()
            .flatten()
            .is_some_and(|text| options::switches(&Lines::parse(&text)))
    };
    if options::switches(&before) || (!made && own_switches()) {
        for key in options::SWITCHES {
            if let Some(value) = lines.get(key).map(options::switch_of) {
                lines.set(key, value);
                // What the game will give back unchanged: no change of the volume.
                let canonical = options::canonical_key(key);
                if let (Some(was), Some(back)) = (
                    written.values.get_mut(canonical),
                    options::decode(key, value, form),
                ) {
                    *was = back;
                }
            }
        }
    }
    if set_version {
        lines.set_data_version(data);
    }
    // The language group off: the game's own file is the player's, a new one starts
    // in the launcher's language.
    if made
        && !shared_lang
        && let Some(value) = lang.and_then(|code| options::encode("lang", code, form))
    {
        lines.set("lang", &value);
    }
    if lines != before || made && !written.values.is_empty() {
        std::fs::create_dir_all(&game_dir)?;
        crate::storage::atomic::write(&game_dir.join(OPTIONS), lines.text().as_bytes())?;
    }
    save(&written_path(root, id), &written)?;
    Ok((seeded.map_or(Done::Written, Done::Seeded), chosen))
}

/// Sets one key of an installation. `option` is the action's line
/// (`key_<id>`), `value` the key in kept form (`key.keyboard.r`, Forge's modifier
/// after it: `key.keyboard.r:SHIFT`). The file must be there and hold the action.
/// When the controls are shared for this installation (`groups` has them), the kept
/// values and what was written for it take the new key too, so every installation
/// gets it at its next start.
pub fn set_key(
    root: &DataRoot,
    id: InstanceId,
    option: &str,
    value: &str,
    groups: &[Group],
    modifiers: bool,
) -> io::Result<()> {
    let refused = || io::Error::new(io::ErrorKind::InvalidInput, "not a key of this file");
    if !option.starts_with("key_") || !options::plain_key(option) || !options::plain_value(value) {
        return Err(refused());
    }
    let _one = crate::sync::lock(&KEPT);
    let game = root.game_dir(id);
    let text = read_options(&game)?.ok_or_else(refused)?;
    let mut lines = Lines::parse(&text);
    let form = Form {
        data: lines.data_version(),
        modifiers,
    };
    let canonical = options::canonical_key(option);
    let names: Vec<&str> = options::written_keys(canonical)
        .into_iter()
        .filter(|name| lines.get(name).is_some())
        .collect();
    if names.is_empty() {
        return Err(refused());
    }
    for name in names {
        let encoded = options::encode(name, value, form).ok_or_else(refused)?;
        lines.set(name, &encoded);
    }
    crate::storage::atomic::write(&game.join(OPTIONS), lines.text().as_bytes())?;
    if enabled(groups, canonical) {
        let path = kept_path(root);
        let mut kept = load(&path);
        if kept.values.len() < MAX_VALUES || kept.values.contains_key(canonical) {
            kept.values.insert(canonical.to_owned(), value.to_owned());
            save(&path, &kept)?;
        }
        let written = written_path(root, id);
        if written.is_file() {
            let mut was = load(&written);
            was.values.insert(canonical.to_owned(), value.to_owned());
            let _ = save(&written, &was);
        }
    }
    Ok(())
}

/// After the game: what the player changed there goes into the kept values. Returns
/// the language the player picked in the game, if they did.
pub fn after_exit(
    root: &DataRoot,
    id: InstanceId,
    groups: &[Group],
    modifiers: bool,
) -> Option<String> {
    let _one = crate::sync::lock(&KEPT);
    let path = kept_path(root);
    let mut kept = load(&path);
    let taken = take_back(root, id, &mut kept, groups, modifiers);
    if taken.changed {
        let _ = save(&path, &kept);
    }
    taken.lang
}

/// Takes all the kept values from this installation's `options.txt` ("Change").
/// Returns whether it had any.
pub fn take_from(root: &DataRoot, id: InstanceId, modifiers: bool) -> io::Result<bool> {
    let _one = crate::sync::lock(&KEPT);
    let Some(text) = read_options(&root.game_dir(id))? else {
        return Ok(false);
    };
    let mut kept = Kept::new();
    kept.values = values_of(&Lines::parse(&text), modifiers);
    kept = kept.clean();
    if kept.values.is_empty() {
        return Ok(false);
    }
    save(&kept_path(root), &kept)?;
    // Each installation compares the game's changes with what it had now.
    let _ = std::fs::remove_file(written_path(root, id));
    Ok(true)
}

/// Forgets what the launcher last wrote into an installation (settings, servers, the
/// gamepad mod's files), after its folder came back from a backup: the files there are
/// the backup's, not changes made in the game, so the next start writes the shared
/// values over them and only adds the servers.
pub fn forget_written(root: &DataRoot, id: InstanceId) {
    let _one = crate::sync::lock(&KEPT);
    let _ = std::fs::remove_file(written_path(root, id));
    servers::forget_written(root, id);
    gamepad::forget_written(root, id);
}

/// Puts the installation's own settings back when the shared ones are turned off
/// for it: the shared lines of its file from before the first shared write. A file
/// of another game version since is left as it is. Returns whether it was written.
pub fn restore_own(root: &DataRoot, id: InstanceId) -> io::Result<bool> {
    let _one = crate::sync::lock(&KEPT);
    let _ = std::fs::remove_file(written_path(root, id));
    let own = own_path(root, id);
    let own_text = match std::fs::symlink_metadata(&own) {
        Ok(meta) if meta.is_file() && meta.len() <= MAX_OPTIONS_BYTES => {
            match String::from_utf8(std::fs::read(&own)?) {
                Ok(text) => text,
                Err(_) => return Ok(false),
            }
        }
        _ => return Ok(false),
    };
    let game_dir = root.game_dir(id);
    let Some(text) = read_options(&game_dir)? else {
        return Ok(false);
    };
    let (theirs, mut lines) = (Lines::parse(&own_text), Lines::parse(&text));
    if theirs.data_version() != lines.data_version() {
        return Ok(false);
    }
    let before = lines.clone();
    for (key, value) in theirs.pairs() {
        if options::plain_key(key) && options::group_of(key).is_some() {
            lines.set(key, value);
        }
    }
    let wrote = lines != before;
    if wrote {
        crate::storage::atomic::write(&game_dir.join(OPTIONS), lines.text().as_bytes())?;
    }
    // Back: the next turn to the shared settings keeps the lines of that day.
    let _ = std::fs::remove_file(&own);
    Ok(wrote)
}
