//! The rules of a single-player world that its details change: the
//! difficulty, its lock, cheats, hardcore, the player's game mode and a few game
//! rules, written into the world's files.
//!
//! The files are somebody else's data and the game's own, so they are changed the
//! way the rename of changes `level.dat`, only stricter:
//! - only fields a file already has are written, never a new one;
//! - every field changed must be there once, of the type the game writes, and the
//!   whole file must read as NBT to its last byte, or nothing is written;
//! - the bytes are changed where they are, and the result is read again and
//!   compared tag by tag with the old file: only the fields asked for may differ;
//! - the old file stays as `<name>_old`, the new one is moved in whole;
//! - a world whose `session.lock` another program holds (the game, a server) is
//!   not touched, and the lock is held by us while the files are written;
//! - before the first change the launcher keeps a copy of the files and the rules
//!   for 7 days, which "Put it back" returns to.
//!
//! Three layouts are known. Up to 25.x `Data` has `Difficulty` (a byte, 0–3),
//! `DifficultyLocked` and the single player in `Player`. From 26.1 it has
//! `difficulty_settings` with `difficulty` as a word, `locked` and `hardcore`, and
//! the single player is `players/data/<singleplayer_uuid>.dat`. Before 1.8 a world
//! has no difficulty of its own: the game takes the one of its `options.txt`, for
//! all the installation's worlds. All keep `allowCommands`, `GameType` and (but
//! 26.1) `hardcore` at the top of `Data`. A world of any other shape is not changed.
//!
//! Game rules are `Data.GameRules`, strings "true" and "false", up to 25.x and
//! before 1.8. From 26.1 they are `data` of `data/minecraft/game_rules.dat` with
//! `minecraft:` names, bytes, and fire spreads within an int radius around a player
//! instead of a flag. Only rules a file has are shown and changed.

use std::fs::{self, File};
use std::io::Read as _;
use std::path::{Path, PathBuf};

use chrono::{DateTime, Utc};
use serde::{Deserialize, Serialize};

use super::map;
use super::saves::Difficulty;
use crate::error::{ErrorCode, LauncherError, LauncherResult};

/// Tags read at most, and how deep, as for any other `level.dat` ([`map`]).
const NBT_DEPTH: usize = 24;
const NBT_NODES: usize = 200_000;
/// A player's file read, packed and unpacked, at most.
const PLAYER_PACKED: u64 = 2 * 1024 * 1024;
const PLAYER_BYTES: u64 = 4 * 1024 * 1024;
/// How long the copy from before the first change is kept.
pub const KEEP_COPY: chrono::Duration = chrono::Duration::days(7);

const BYTE: u8 = 1;
const INT: u8 = 3;
const TEXT: u8 = 8;
const LIST: u8 = 9;
const COMPOUND: u8 = 10;
const INTS: u8 = 11;

/// Which `level.dat` layout a world has.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub enum Layout {
    /// 1.8 to 25.x: `Data.Difficulty` and `Data.DifficultyLocked`, bytes.
    Classic,
    /// 26.1 and later: `Data.difficulty_settings`.
    Settings,
    /// Before 1.8: the difficulty is the installation's, in `options.txt`.
    Options,
}

/// The player's game mode, as `GameType` and `playerGameType` number it.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum GameMode {
    Survival,
    Creative,
    Adventure,
    Spectator,
}

impl GameMode {
    fn from_number(n: i32) -> Option<Self> {
        Some(match n {
            0 => Self::Survival,
            1 => Self::Creative,
            2 => Self::Adventure,
            3 => Self::Spectator,
            _ => return None,
        })
    }

    fn number(self) -> i32 {
        match self {
            Self::Survival => 0,
            Self::Creative => 1,
            Self::Adventure => 2,
            Self::Spectator => 3,
        }
    }
}

/// The game rules the details change; none for a rule the world's files do not
/// have (or hold an odd value of).
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct GameRules {
    pub keep_inventory: Option<bool>,
    pub daylight_cycle: Option<bool>,
    pub weather_cycle: Option<bool>,
    pub mob_griefing: Option<bool>,
    pub fire_spread: Option<bool>,
    pub immediate_respawn: Option<bool>,
}

/// One of [`GameRules`], with where each layout keeps it.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Rule {
    KeepInventory,
    DaylightCycle,
    WeatherCycle,
    MobGriefing,
    FireSpread,
    ImmediateRespawn,
}

const ALL_RULES: [Rule; 6] = [
    Rule::KeepInventory,
    Rule::DaylightCycle,
    Rule::WeatherCycle,
    Rule::MobGriefing,
    Rule::FireSpread,
    Rule::ImmediateRespawn,
];

/// Fire's spread radius around a player that 26.1+ starts a world with: "on".
const FIRE_RADIUS: i32 = 128;

impl Rule {
    /// In `Data.GameRules` of `level.dat`, up to 25.x.
    fn classic(self) -> &'static [&'static str] {
        match self {
            Self::KeepInventory => &["Data", "GameRules", "keepInventory"],
            Self::DaylightCycle => &["Data", "GameRules", "doDaylightCycle"],
            Self::WeatherCycle => &["Data", "GameRules", "doWeatherCycle"],
            Self::MobGriefing => &["Data", "GameRules", "mobGriefing"],
            Self::FireSpread => &["Data", "GameRules", "doFireTick"],
            Self::ImmediateRespawn => &["Data", "GameRules", "doImmediateRespawn"],
        }
    }

    /// In `data` of `data/minecraft/game_rules.dat`, from 26.1.
    fn settings(self) -> &'static [&'static str] {
        match self {
            Self::KeepInventory => &["data", "minecraft:keep_inventory"],
            Self::DaylightCycle => &["data", "minecraft:advance_time"],
            Self::WeatherCycle => &["data", "minecraft:advance_weather"],
            Self::MobGriefing => &["data", "minecraft:mob_griefing"],
            Self::FireSpread => &["data", "minecraft:fire_spread_radius_around_player"],
            Self::ImmediateRespawn => &["data", "minecraft:immediate_respawn"],
        }
    }

    fn get(self, rules: &GameRules) -> Option<bool> {
        match self {
            Self::KeepInventory => rules.keep_inventory,
            Self::DaylightCycle => rules.daylight_cycle,
            Self::WeatherCycle => rules.weather_cycle,
            Self::MobGriefing => rules.mob_griefing,
            Self::FireSpread => rules.fire_spread,
            Self::ImmediateRespawn => rules.immediate_respawn,
        }
    }

    fn put(self, rules: &mut GameRules, on: Option<bool>) {
        let slot = match self {
            Self::KeepInventory => &mut rules.keep_inventory,
            Self::DaylightCycle => &mut rules.daylight_cycle,
            Self::WeatherCycle => &mut rules.weather_cycle,
            Self::MobGriefing => &mut rules.mob_griefing,
            Self::FireSpread => &mut rules.fire_spread,
            Self::ImmediateRespawn => &mut rules.immediate_respawn,
        };
        *slot = on;
    }
}

/// The values of a world's rules.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Values {
    pub difficulty: Difficulty,
    /// None when the world has no lock to change (before 1.9).
    pub locked: Option<bool>,
    /// The game keeps a hardcore world on Hard and locked by itself.
    pub hardcore: bool,
    /// None when the file has no `allowCommands`.
    pub cheats: Option<bool>,
    /// The mode of the one who plays the world on this computer; none when the
    /// files do not say it.
    pub mode: Option<GameMode>,
    /// Copies kept before game rules were changed have none: all unknown.
    #[serde(default)]
    pub game_rules: GameRules,
}

/// The rules as they were before the launcher's first change of the last 7 days.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Earlier {
    #[serde(flatten)]
    pub values: Values,
    /// When the launcher kept them, milliseconds since 1970.
    pub at: i64,
    /// The seed of the world they were kept from: another world made later
    /// under the same folder name is not offered them.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub world: Option<i64>,
}

/// What the details show of a world's rules, and what of them can change.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct WorldRules {
    pub layout: Layout,
    #[serde(flatten)]
    pub values: Values,
    /// Another program holds the world's `session.lock`: it is open there.
    pub in_use: bool,
    pub earlier: Option<Earlier>,
}

/// A change the details ask for; what is left out stays.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct RulesChange {
    pub difficulty: Option<Difficulty>,
    pub locked: Option<bool>,
    pub cheats: Option<bool>,
    pub mode: Option<GameMode>,
    /// False makes a hardcore world a normal one; true makes it hardcore (on Hard).
    pub hardcore: Option<bool>,
    /// The game rules to set; a rule left none stays.
    pub game_rules: Option<GameRules>,
}

fn cannot_change() -> LauncherError {
    LauncherError::invalid_input("The launcher can’t change this world’s rules yet.")
}

fn open_elsewhere() -> LauncherError {
    LauncherError::new(
        ErrorCode::InstanceBusy,
        "This world is open in the game. Close it there to change its rules.",
    )
}

// ---------------------------------------------------------------------------
// NBT, with where each tag's value lies in the bytes.

/// One step of a tag's path: a name in a compound or a place in a list.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Step<'a> {
    Name(&'a [u8]),
    Item(usize),
}

/// A tag of the file: its path from the root, its type and its value's bytes
/// (`start..end`, with the length in front for strings, lists and arrays). A
/// compound's value is empty: its tags follow it.
#[derive(Debug, Clone, PartialEq, Eq)]
struct Spot<'a> {
    path: Vec<Step<'a>>,
    kind: u8,
    start: usize,
    end: usize,
}

impl Spot<'_> {
    fn is(&self, path: &[&str]) -> bool {
        self.path.len() == path.len()
            && self
                .path
                .iter()
                .zip(path)
                .all(|(step, name)| *step == Step::Name(name.as_bytes()))
    }
}

struct Walker<'a> {
    bytes: &'a [u8],
    at: usize,
    spots: Vec<Spot<'a>>,
    path: Vec<Step<'a>>,
}

impl<'a> Walker<'a> {
    fn take(&mut self, n: usize) -> Option<&'a [u8]> {
        let end = self.at.checked_add(n)?;
        let slice = self.bytes.get(self.at..end)?;
        self.at = end;
        Some(slice)
    }

    fn length(&mut self, width: usize) -> Option<usize> {
        let b = self.take(4)?;
        let n = usize::try_from(i32::from_be_bytes([b[0], b[1], b[2], b[3]])).ok()?;
        (n.checked_mul(width)? <= self.bytes.len() - self.at).then_some(n)
    }

    fn name(&mut self) -> Option<&'a [u8]> {
        let b = self.take(2)?;
        let n = usize::from(u16::from_be_bytes([b[0], b[1]]));
        self.take(n)
    }

    fn tag(&mut self, kind: u8) -> Option<()> {
        if self.path.len() > NBT_DEPTH || self.spots.len() >= NBT_NODES {
            return None;
        }
        let start = self.at;
        let index = self.spots.len();
        self.spots.push(Spot {
            path: self.path.clone(),
            kind,
            start,
            end: start,
        });
        match kind {
            1 => drop(self.take(1)?),
            2 => drop(self.take(2)?),
            3 | 5 => drop(self.take(4)?),
            4 | 6 => drop(self.take(8)?),
            7 => {
                let n = self.length(1)?;
                self.take(n)?;
            }
            TEXT => drop(self.name()?),
            LIST => {
                let item = self.take(1)?[0];
                let n = self.length(usize::from(item != 0))?;
                if item == 0 && n > 0 {
                    return None;
                }
                self.spots[index].end = self.at;
                for i in 0..n {
                    self.path.push(Step::Item(i));
                    self.tag(item)?;
                    self.path.pop();
                }
                return Some(());
            }
            COMPOUND => {
                loop {
                    let kind = self.take(1)?[0];
                    if kind == 0 {
                        break;
                    }
                    let name = self.name()?;
                    self.path.push(Step::Name(name));
                    self.tag(kind)?;
                    self.path.pop();
                }
                return Some(());
            }
            11 => {
                let n = self.length(4)?;
                self.take(n * 4)?;
            }
            12 => {
                let n = self.length(8)?;
                self.take(n * 8)?;
            }
            _ => return None,
        }
        self.spots[index].end = self.at;
        Some(())
    }
}

/// Every tag of an unpacked `level.dat`, in file order; none unless the bytes are
/// one named root compound, within the bounds, with nothing after it.
fn spots(bytes: &[u8]) -> Option<Vec<Spot<'_>>> {
    let mut walker = Walker {
        bytes,
        at: 0,
        spots: Vec::new(),
        path: Vec::new(),
    };
    if walker.take(1)?[0] != COMPOUND {
        return None;
    }
    walker.name()?;
    walker.tag(COMPOUND)?;
    (walker.at == bytes.len()).then_some(walker.spots)
}

/// The one tag at `path`; none when it is missing or there twice.
fn one<'s, 'a>(spots: &'s [Spot<'a>], path: &[&str]) -> Option<&'s Spot<'a>> {
    let mut found = spots.iter().filter(|s| s.is(path));
    let first = found.next()?;
    found.next().is_none().then_some(first)
}

fn byte_at(bytes: &[u8], spots: &[Spot<'_>], path: &[&str]) -> Option<i8> {
    let spot = one(spots, path).filter(|s| s.kind == BYTE)?;
    Some(bytes[spot.start] as i8)
}

fn text_at(bytes: &[u8], spots: &[Spot<'_>], path: &[&str]) -> Option<String> {
    let spot = one(spots, path).filter(|s| s.kind == TEXT)?;
    let raw = bytes.get(spot.start + 2..spot.end)?;
    Some(super::saves::decode_text(raw))
}

/// Whether there is a tag at `path` at all, of any type, any number of times.
fn has(spots: &[Spot<'_>], path: &[&str]) -> bool {
    spots.iter().any(|s| s.is(path))
}

const DIFFICULTY: &[&str] = &["Data", "Difficulty"];
const LOCKED: &[&str] = &["Data", "DifficultyLocked"];
const SETTINGS: &[&str] = &["Data", "difficulty_settings"];
const WORD: &[&str] = &["Data", "difficulty_settings", "difficulty"];
const SETTINGS_LOCKED: &[&str] = &["Data", "difficulty_settings", "locked"];
const SETTINGS_HARDCORE: &[&str] = &["Data", "difficulty_settings", "hardcore"];
const HARDCORE: &[&str] = &["Data", "hardcore"];
const CHEATS: &[&str] = &["Data", "allowCommands"];
const GAME_TYPE: &[&str] = &["Data", "GameType"];
const DATA_VERSION: &[&str] = &["Data", "DataVersion"];
/// The single player's own mode, in `level.dat` up to 25.x.
const PLAYER_MODE: &[&str] = &["Data", "Player", "playerGameType"];
/// Who the single player is from 26.1: their file is `players/data/<uuid>.dat`.
const SINGLE_PLAYER: &[&str] = &["Data", "singleplayer_uuid"];
/// The mode at the root of a player's own file.
const OWN_MODE: &[&str] = &["playerGameType"];

fn from_byte(n: i8) -> Option<Difficulty> {
    Some(match n {
        0 => Difficulty::Peaceful,
        1 => Difficulty::Easy,
        2 => Difficulty::Normal,
        3 => Difficulty::Hard,
        _ => return None,
    })
}

fn to_byte(d: Difficulty) -> i8 {
    match d {
        Difficulty::Peaceful => 0,
        Difficulty::Easy => 1,
        Difficulty::Normal => 2,
        Difficulty::Hard => 3,
    }
}

fn from_word(word: &str) -> Option<Difficulty> {
    Some(match word {
        "peaceful" => Difficulty::Peaceful,
        "easy" => Difficulty::Easy,
        "normal" => Difficulty::Normal,
        "hard" => Difficulty::Hard,
        _ => return None,
    })
}

fn to_word(d: Difficulty) -> &'static str {
    match d {
        Difficulty::Peaceful => "peaceful",
        Difficulty::Easy => "easy",
        Difficulty::Normal => "normal",
        Difficulty::Hard => "hard",
    }
}

fn int_at(bytes: &[u8], spots: &[Spot<'_>], path: &[&str]) -> Option<i32> {
    let spot = one(spots, path).filter(|s| s.kind == INT)?;
    let b = bytes.get(spot.start..spot.end)?;
    Some(i32::from_be_bytes([b[0], b[1], b[2], b[3]]))
}

/// A flag the game writes as a byte 0 or 1; none for any other value or type.
fn flag(bytes: &[u8], spots: &[Spot<'_>], path: &[&str]) -> Option<bool> {
    match byte_at(bytes, spots, path)? {
        0 => Some(false),
        1 => Some(true),
        _ => None,
    }
}

/// An optional flag: absent is fine (`Ok(None)`), present but odd is not.
fn maybe_flag(bytes: &[u8], spots: &[Spot<'_>], path: &[&str]) -> Result<Option<bool>, ()> {
    if has(spots, path) {
        flag(bytes, spots, path).map(Some).ok_or(())
    } else {
        Ok(None)
    }
}

/// An optional mode: absent `Ok(None)`, present and known `Ok(Some)`, else `Err`.
fn maybe_mode(bytes: &[u8], spots: &[Spot<'_>], path: &[&str]) -> Result<Option<GameMode>, ()> {
    if has(spots, path) {
        int_at(bytes, spots, path)
            .and_then(GameMode::from_number)
            .map(Some)
            .ok_or(())
    } else {
        Ok(None)
    }
}

/// The single player of a 26.1+ world, from `Data.singleplayer_uuid`.
fn single_player(bytes: &[u8], spots: &[Spot<'_>]) -> Option<uuid::Uuid> {
    let spot = one(spots, SINGLE_PLAYER).filter(|s| s.kind == INTS)?;
    let raw = bytes.get(spot.start + 4..spot.end)?;
    let ints: [u8; 16] = raw.try_into().ok()?;
    Some(uuid::Uuid::from_bytes(ints))
}

/// The world's files as read, unpacked.
#[derive(Debug, Clone, Copy)]
struct Files<'a> {
    level: &'a [u8],
    /// The single player's own file of a 26.1+ world, when there is one.
    player: Option<&'a [u8]>,
    /// `difficulty:` of the installation's `options.txt`, for a world before 1.8.
    options: Option<Difficulty>,
    /// `data/minecraft/game_rules.dat` of a 26.1+ world, when there is one.
    rules: Option<&'a [u8]>,
}

/// What the files hold: the layout, the values, and whether the hardcore flag and
/// the mode can be written. None for files the launcher does not change: unknown
/// or mixed layout, a field there twice or of another type, junk.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
struct Read {
    layout: Layout,
    values: Values,
}

fn read(files: Files<'_>) -> Option<Read> {
    let bytes = files.level;
    let spots = spots(bytes)?;
    one(&spots, &["Data"]).filter(|s| s.kind == COMPOUND)?;
    let classic = has(&spots, DIFFICULTY);
    let settings = has(&spots, SETTINGS);
    let hardcore_top = maybe_flag(bytes, &spots, HARDCORE).ok()?;
    let cheats = maybe_flag(bytes, &spots, CHEATS).ok()?;
    // An odd mode only leaves the mode out.
    let world_mode = maybe_mode(bytes, &spots, GAME_TYPE).ok().flatten();
    let (layout, difficulty, locked, hardcore, own_mode) = match (classic, settings) {
        (true, false) => (
            Layout::Classic,
            from_byte(byte_at(bytes, &spots, DIFFICULTY)?)?,
            maybe_flag(bytes, &spots, LOCKED).ok()?,
            hardcore_top.unwrap_or(false),
            maybe_mode(bytes, &spots, PLAYER_MODE),
        ),
        (false, true) => {
            one(&spots, SETTINGS).filter(|s| s.kind == COMPOUND)?;
            let inner = maybe_flag(bytes, &spots, SETTINGS_HARDCORE).ok()?;
            let own = match files.player {
                Some(player) => player_mode(player),
                None => Ok(None),
            };
            (
                Layout::Settings,
                from_word(&text_at(bytes, &spots, WORD)?)?,
                maybe_flag(bytes, &spots, SETTINGS_LOCKED).ok()?,
                hardcore_top.unwrap_or(false) || inner.unwrap_or(false),
                own,
            )
        }
        // Before 1.8 (and before data versions): the installation's difficulty.
        (false, false) if !has(&spots, DATA_VERSION) => (
            Layout::Options,
            files.options?,
            None,
            hardcore_top.unwrap_or(false),
            maybe_mode(bytes, &spots, PLAYER_MODE),
        ),
        _ => return None,
    };
    let mode = match own_mode {
        Ok(Some(own)) => Some(own),
        Ok(None) => world_mode,
        Err(()) => None,
    };
    let game_rules = match layout {
        Layout::Settings => files.rules.map(settings_rules).unwrap_or_default(),
        Layout::Classic | Layout::Options => classic_rules(bytes, &spots),
    };
    Some(Read {
        layout,
        values: Values {
            difficulty,
            locked,
            hardcore,
            cheats,
            mode,
            game_rules,
        },
    })
}

/// The game rules of `Data.GameRules`: "true" or "false"; anything else, or a rule
/// there twice, leaves it out.
fn classic_rules(bytes: &[u8], spots: &[Spot<'_>]) -> GameRules {
    let mut rules = GameRules::default();
    for rule in ALL_RULES {
        let on = match text_at(bytes, spots, rule.classic()).as_deref() {
            Some("true") => Some(true),
            Some("false") => Some(false),
            _ => None,
        };
        rule.put(&mut rules, on);
    }
    rules
}

/// The game rules of a 26.1+ `game_rules.dat`: bytes 0 or 1, and fire's spread
/// radius (an int, -1 everywhere, 0 nowhere). A file that does not read has none.
fn settings_rules(file: &[u8]) -> GameRules {
    let mut rules = GameRules::default();
    let Some(tags) = spots(file) else {
        return rules;
    };
    if one(&tags, &["data"]).is_none_or(|s| s.kind != COMPOUND) {
        return rules;
    }
    for rule in ALL_RULES {
        let on = if rule == Rule::FireSpread {
            int_at(file, &tags, rule.settings())
                .filter(|n| *n >= -1)
                .map(|n| n != 0)
        } else {
            flag(file, &tags, rule.settings())
        };
        rule.put(&mut rules, on);
    }
    rules
}

/// The mode in a player's own file: `Err` for a file that does not read.
fn player_mode(player: &[u8]) -> Result<Option<GameMode>, ()> {
    let tags = spots(player).ok_or(())?;
    maybe_mode(player, &tags, OWN_MODE)
}

/// A new value for one tag.
#[derive(Debug, Clone, PartialEq, Eq)]
enum Value {
    Byte(i8),
    Int(i32),
    Text(&'static str),
}

impl Value {
    fn kind(&self) -> u8 {
        match self {
            Value::Byte(_) => BYTE,
            Value::Int(_) => INT,
            Value::Text(_) => TEXT,
        }
    }

    fn encoded(&self) -> Vec<u8> {
        match self {
            Value::Byte(b) => vec![*b as u8],
            Value::Int(i) => i.to_be_bytes().to_vec(),
            Value::Text(t) => {
                let raw = super::saves::encode_text(t);
                let mut out = (raw.len() as u16).to_be_bytes().to_vec();
                out.extend_from_slice(&raw);
                out
            }
        }
    }
}

type Edits = Vec<(&'static [&'static str], Value)>;

/// `bytes` with each tag of `edits` given its new value in place; none when a
/// tag is missing, there twice or of another type, or when the result does not
/// read as the same file but for those tags.
fn edited(bytes: &[u8], edits: &[(&'static [&'static str], Value)]) -> Option<Vec<u8>> {
    let before = spots(bytes)?;
    let mut places: Vec<(&Spot<'_>, Vec<u8>)> = Vec::with_capacity(edits.len());
    for (path, value) in edits {
        let spot = one(&before, path).filter(|s| s.kind == value.kind())?;
        places.push((spot, value.encoded()));
    }
    places.sort_by_key(|(spot, _)| spot.start);
    if places.windows(2).any(|w| w[0].0.end > w[1].0.start) {
        return None;
    }
    let mut out = Vec::with_capacity(bytes.len() + 64);
    let mut at = 0;
    for (spot, new) in &places {
        out.extend_from_slice(&bytes[at..spot.start]);
        out.extend_from_slice(new);
        at = spot.end;
    }
    out.extend_from_slice(&bytes[at..]);
    // Read back: the same tags in the same order, each with its old value but
    // the ones changed, which now hold exactly the new one.
    let after = spots(&out)?;
    if after.len() != before.len() {
        return None;
    }
    for (old, new) in before.iter().zip(&after) {
        if old.path != new.path || old.kind != new.kind {
            return None;
        }
        let wanted = edits
            .iter()
            .find(|(path, _)| old.is(path))
            .map(|(_, value)| value.encoded());
        let now = &out[new.start..new.end];
        match wanted {
            Some(value) if now != value.as_slice() => return None,
            None if now != &bytes[old.start..old.end] => return None,
            _ => {}
        }
    }
    Some(out)
}

/// What a change writes: new bytes of each file that changes, and the values after.
#[derive(Debug, Default)]
struct Plan {
    level: Option<Vec<u8>>,
    player: Option<Vec<u8>>,
    options: Option<Difficulty>,
    rules: Option<Vec<u8>>,
}

/// The values `change` asks of a world with `now`; refused when the world
/// cannot take them.
fn wanted(now: &Values, change: RulesChange) -> LauncherResult<Values> {
    let hardcore = change.hardcore.unwrap_or(now.hardcore);
    if hardcore
        && (change.difficulty.is_some_and(|d| d != Difficulty::Hard)
            || change.locked.is_some_and(|on| Some(on) != now.locked))
    {
        return Err(LauncherError::invalid_input(
            "In a hardcore world, the difficulty is always Hard and can’t be changed.",
        ));
    }
    if (change.locked.is_some() && now.locked.is_none())
        || (change.cheats.is_some() && now.cheats.is_none())
        || (change.mode.is_some() && now.mode.is_none())
    {
        return Err(cannot_change());
    }
    let mut game_rules = now.game_rules;
    if let Some(asked) = change.game_rules {
        for rule in ALL_RULES {
            if let Some(on) = rule.get(&asked) {
                if rule.get(&now.game_rules).is_none() {
                    return Err(cannot_change());
                }
                rule.put(&mut game_rules, Some(on));
            }
        }
    }
    Ok(Values {
        difficulty: if hardcore && !now.hardcore {
            Difficulty::Hard
        } else {
            change.difficulty.unwrap_or(now.difficulty)
        },
        locked: change.locked.or(now.locked),
        hardcore,
        cheats: change.cheats.or(now.cheats),
        mode: change.mode.or(now.mode),
        game_rules,
    })
}

/// The files with `change` made, and the values they then hold.
fn plan(files: Files<'_>, change: RulesChange) -> LauncherResult<(Plan, Values)> {
    let read_now = read(files).ok_or_else(cannot_change)?;
    let now = read_now.values;
    let after = wanted(&now, change)?;
    let layout = read_now.layout;
    let level_spots = spots(files.level).ok_or_else(cannot_change)?;
    let present = |path: &[&str]| has(&level_spots, path);
    let mut level: Edits = Vec::new();
    let mut player: Edits = Vec::new();
    let mut rules: Edits = Vec::new();
    let mut plan = Plan::default();
    if after.difficulty != now.difficulty {
        match layout {
            Layout::Classic => level.push((DIFFICULTY, Value::Byte(to_byte(after.difficulty)))),
            Layout::Settings => level.push((WORD, Value::Text(to_word(after.difficulty)))),
            Layout::Options => plan.options = Some(after.difficulty),
        }
    }
    if after.locked != now.locked
        && let Some(on) = after.locked
    {
        let path = if layout == Layout::Settings {
            SETTINGS_LOCKED
        } else {
            LOCKED
        };
        level.push((path, Value::Byte(i8::from(on))));
    }
    if after.cheats != now.cheats
        && let Some(on) = after.cheats
    {
        level.push((CHEATS, Value::Byte(i8::from(on))));
    }
    if after.hardcore != now.hardcore {
        let paths: &[&'static [&'static str]] = if layout == Layout::Settings {
            &[SETTINGS_HARDCORE, HARDCORE]
        } else {
            &[HARDCORE]
        };
        let mut any = false;
        for path in paths.iter().copied().filter(|p| present(p)) {
            level.push((path, Value::Byte(i8::from(after.hardcore))));
            any = true;
        }
        if !any {
            return Err(cannot_change());
        }
    }
    if after.mode != now.mode
        && let Some(mode) = after.mode
    {
        let n = Value::Int(mode.number());
        if present(GAME_TYPE) {
            level.push((GAME_TYPE, n.clone()));
        }
        if layout == Layout::Settings {
            if files.player.is_some() {
                player.push((OWN_MODE, n));
            }
        } else if present(PLAYER_MODE) {
            level.push((PLAYER_MODE, n));
        }
    }
    for rule in ALL_RULES {
        let (was, will) = (rule.get(&now.game_rules), rule.get(&after.game_rules));
        let Some(on) = will.filter(|_| will != was) else {
            continue;
        };
        match layout {
            Layout::Classic | Layout::Options => level.push((
                rule.classic(),
                Value::Text(if on { "true" } else { "false" }),
            )),
            Layout::Settings if rule == Rule::FireSpread => {
                rules.push((
                    rule.settings(),
                    Value::Int(if on { FIRE_RADIUS } else { 0 }),
                ));
            }
            Layout::Settings => rules.push((rule.settings(), Value::Byte(i8::from(on)))),
        }
    }
    if !level.is_empty() {
        plan.level = Some(edited(files.level, &level).ok_or_else(cannot_change)?);
    }
    if !rules.is_empty() {
        let bytes = files.rules.ok_or_else(cannot_change)?;
        plan.rules = Some(edited(bytes, &rules).ok_or_else(cannot_change)?);
    }
    if !player.is_empty() {
        let bytes = files.player.ok_or_else(cannot_change)?;
        plan.player = Some(edited(bytes, &player).ok_or_else(cannot_change)?);
    }
    // The files as they will be must read with exactly the values asked for.
    let check = Files {
        level: plan.level.as_deref().unwrap_or(files.level),
        player: plan.player.as_deref().or(files.player),
        options: plan.options.or(files.options),
        rules: plan.rules.as_deref().or(files.rules),
    };
    let read_after = read(check).ok_or_else(cannot_change)?;
    if read_after.values != after || read_after.layout != layout {
        return Err(cannot_change());
    }
    Ok((plan, after))
}

// ---------------------------------------------------------------------------
// The world's files.

/// A gzip NBT file of the world in `dir`, packed, read within bounds; `Ok(None)` when
/// it is not there. Never through a link, on the way or at the end.
fn packed_file(dir: &Path, relative: &Path, most: u64) -> Result<Option<Vec<u8>>, ()> {
    let Some(file) = super::saves::open_in(dir, relative).map_err(|_| ())? else {
        return Ok(None);
    };
    if file.metadata().map_err(|_| ())?.len() > most {
        return Err(());
    }
    crate::storage::plain::read_start(file, most)
        .map(Some)
        .map_err(|_| ())
}

fn gunzip(packed: &[u8], most: u64) -> Option<Vec<u8>> {
    let mut out = Vec::new();
    flate2::read::GzDecoder::new(packed)
        .take(most + 1)
        .read_to_end(&mut out)
        .ok()?;
    (out.len() as u64 <= most).then_some(out)
}

/// The single player's file of a 26.1+ world whose `level.dat` is `level`, inside the
/// world's folder.
fn player_path(level: &[u8]) -> Option<PathBuf> {
    let spots = spots(level)?;
    if !has(&spots, SETTINGS) {
        return None;
    }
    let who = single_player(level, &spots)?;
    Some(
        Path::new("players")
            .join("data")
            .join(format!("{}.dat", who.hyphenated())),
    )
}

/// The installation's difficulty in `options.txt`, for a world before 1.8.
fn options_difficulty(dir: &Path) -> Option<Difficulty> {
    let game = dir.parent()?.parent()?;
    let raw = crate::game_settings::own_value(game, "difficulty")?;
    from_byte(raw.trim().parse::<i8>().ok()?)
}

/// The world's files as they are: `level.dat` unpacked, the player's file of a
/// 26.1+ world (its packed bytes too, for the copy) and the `options.txt` value.
/// The paths are inside the world's folder.
struct Loaded {
    level_packed: Vec<u8>,
    level: Vec<u8>,
    player_path: Option<PathBuf>,
    player_packed: Option<Vec<u8>>,
    player: Option<Vec<u8>>,
    options: Option<Difficulty>,
    rules_path: Option<PathBuf>,
    rules_packed: Option<Vec<u8>>,
    rules: Option<Vec<u8>>,
}

/// A gzip file of the world, packed and unpacked; both none when it is not there.
type Both = (Option<Vec<u8>>, Option<Vec<u8>>);

/// A player's or game rules file, packed and unpacked, within the bounds; none for
/// one that is a link, too big or not gzip.
fn packed_and_unpacked(dir: &Path, relative: &Path) -> Option<Both> {
    match packed_file(dir, relative, PLAYER_PACKED).ok()? {
        Some(packed) => {
            let unpacked = gunzip(&packed, PLAYER_BYTES)?;
            Some((Some(packed), Some(unpacked)))
        }
        None => Some((None, None)),
    }
}

impl Loaded {
    fn from(dir: &Path) -> Option<Self> {
        let level_packed = packed_file(dir, Path::new("level.dat"), 1024 * 1024).ok()??;
        let level = map::level(dir)?;
        let player_path = player_path(&level);
        let (player_packed, player) = match &player_path {
            Some(path) => packed_and_unpacked(dir, path)?,
            None => (None, None),
        };
        let rules_path = spots(&level)
            .is_some_and(|s| has(&s, SETTINGS))
            .then(|| Path::new("data").join("minecraft").join("game_rules.dat"));
        let (rules_packed, rules) = match &rules_path {
            // A rules file that does not read only hides the game rules.
            Some(path) => packed_and_unpacked(dir, path).unwrap_or((None, None)),
            None => (None, None),
        };
        Some(Self {
            level_packed,
            level,
            player_path,
            player_packed,
            player,
            options: options_difficulty(dir),
            rules_path,
            rules_packed,
            rules,
        })
    }

    fn files(&self) -> Files<'_> {
        Files {
            level: &self.level,
            player: self.player.as_deref(),
            options: self.options,
            rules: self.rules.as_deref(),
        }
    }
}

/// Packs `unpacked` and makes it the file at `relative` in the world's folder `dir`,
/// the old one (`before`, as it was read) kept beside it as `<name>_old`, as the game
/// keeps its own. Both are written by a rename, which replaces a link the game left
/// there instead of writing through it, and only along real folders.
fn write_packed(dir: &Path, relative: &Path, unpacked: &[u8], before: &[u8]) -> LauncherResult<()> {
    use std::io::Write as _;
    let io = |e: std::io::Error| LauncherError::from_io(&e, "Changing the world's rules");
    let mut packed = flate2::write::GzEncoder::new(Vec::new(), flate2::Compression::default());
    packed.write_all(unpacked).map_err(io)?;
    let packed = packed.finish().map_err(io)?;
    if packed.len() as u64 > PLAYER_PACKED || !crate::sandbox::plain_way(dir, relative) {
        return Err(cannot_change());
    }
    let path = dir.join(relative);
    let mut old = path.as_os_str().to_owned();
    old.push("_old");
    crate::storage::atomic::write(Path::new(&old), before).map_err(io)?;
    crate::storage::atomic::write(&path, &packed).map_err(io)
}

// ---------------------------------------------------------------------------
// A shared map.

/// An unpacked `level.dat` without its single player (`Data.Player`: their
/// things, place and health); the same bytes when it has none. None when the
/// file does not read whole, so a map that cannot be cleaned is not shared.
fn without_player(level: &[u8]) -> Option<Vec<u8>> {
    let level = without(level, "Player", COMPOUND)?;
    without(&level, "singleplayer_uuid", INTS)
}

/// `level` with the tag `Data.<name>` of type `kind` cut out: the same bytes
/// when there is none; None when it is there twice, of another type, or what is
/// left does not read.
fn without(level: &[u8], name: &str, kind: u8) -> Option<Vec<u8>> {
    let tags = spots(level)?;
    let mut found = tags.iter().filter(|s| s.is(&["Data", name]));
    let Some(tag) = found.next() else {
        return Some(level.to_vec());
    };
    if found.next().is_some() || tag.kind != kind {
        return None;
    }
    // The tag's type, its name's length and the name come before its value.
    let head = tag.start.checked_sub(1 + 2 + name.len())?;
    let length = u16::try_from(name.len()).ok()?.to_be_bytes();
    if level.get(head..tag.start)? != [&[kind][..], &length, name.as_bytes()].concat() {
        return None;
    }
    let mut walker = Walker {
        bytes: level,
        at: tag.start,
        spots: Vec::new(),
        path: vec![Step::Name(b"Data"), Step::Name(name.as_bytes())],
    };
    walker.tag(kind)?;
    let mut out = Vec::with_capacity(level.len());
    out.extend_from_slice(&level[..head]);
    out.extend_from_slice(level.get(walker.at..)?);
    // What is left must still read, and without the tag.
    let still = has(&spots(&out)?, &["Data", name]);
    (!still).then_some(out)
}

/// The `level.dat` of the world in `dir` as a shared map carries it: packed
/// again without its single player. None when it is missing, a link, too big or
/// does not read whole.
pub fn shared_level(dir: &Path) -> Option<Vec<u8>> {
    use std::io::Write as _;
    packed_file(dir, Path::new("level.dat"), 1024 * 1024).ok()??;
    let level = map::level(dir)?;
    let cut = without_player(&level)?;
    let mut packed = flate2::write::GzEncoder::new(Vec::new(), flate2::Compression::default());
    packed.write_all(&cut).ok()?;
    packed.finish().ok()
}

// ---------------------------------------------------------------------------
// The copy from before the first change, kept 7 days.

/// Where the launcher keeps the copies: `world-rules` in its data folder.
pub fn copies_dir(data_root: &Path) -> PathBuf {
    data_root.join("world-rules")
}

/// The name of a world's copy: no world name or path goes in it.
pub fn copy_key(instance: &str, folder: &str) -> String {
    use sha2::Digest as _;
    hex::encode(sha2::Sha256::digest(
        format!("{instance}/{folder}").as_bytes(),
    ))
}

fn fresh(earlier: &Earlier, now: DateTime<Utc>) -> bool {
    let now = now.timestamp_millis();
    earlier.at <= now + 60_000 && now - earlier.at < KEEP_COPY.num_milliseconds()
}

/// The seed of the world in `dir`, as `level.dat` or, from 26.1, its world
/// generation file has it.
pub fn world_seed(dir: &Path) -> Option<i64> {
    let number = |tag: Option<&map::nbt::Tag<'_>>| match tag? {
        map::nbt::Tag::Number(n) => Some(*n),
        _ => None,
    };
    let level = map::level(dir)?;
    let root = map::nbt::parse(&level, &["Data"])?;
    let data = root.get("Data")?;
    number(data.get("WorldGenSettings").and_then(|w| w.get("seed")))
        .or_else(|| number(data.get("RandomSeed")))
        .or_else(|| {
            let bytes = map::world_gen(dir)?;
            let root = map::nbt::parse(&bytes, &["data"])?;
            number(root.get("data")?.get("seed"))
        })
}

/// The kept rules of the world in `dir` while they are fresh: none when they
/// were kept from another world of the same folder name.
pub fn earlier_of(copies: &Path, key: &str, dir: &Path, now: DateTime<Utc>) -> Option<Earlier> {
    let kept = earlier(copies, key, now)?;
    match kept.world {
        Some(seed) if world_seed(dir) != Some(seed) => None,
        _ => Some(kept),
    }
}

/// Forgets a world's copy: the world itself is gone.
pub fn forget(copies: &Path, key: &str) {
    remove_copy(&copies.join(key));
}

/// The kept rules of a world's copy while it is fresh.
pub fn earlier(copies: &Path, key: &str, now: DateTime<Utc>) -> Option<Earlier> {
    let path = copies.join(key).join("rules.json");
    let meta = fs::symlink_metadata(&path).ok()?;
    if !meta.is_file() || meta.len() > 4096 {
        return None;
    }
    let earlier: Earlier = serde_json::from_slice(&fs::read(&path).ok()?).ok()?;
    fresh(&earlier, now).then_some(earlier)
}

/// Keeps the world's files and `values` before the first change, unless a fresh
/// copy is there; written beside and moved in whole.
fn keep_first(
    place: Place<'_>,
    loaded: &Loaded,
    values: Values,
    now: DateTime<Utc>,
) -> std::io::Result<()> {
    let (copies, key) = (place.copies, place.key);
    if earlier_of(copies, key, place.dir, now).is_some() {
        return Ok(());
    }
    fs::create_dir_all(copies)?;
    let target = copies.join(key);
    let temp = copies.join(format!(".{key}.{}", uuid::Uuid::new_v4().simple()));
    fs::create_dir(&temp)?;
    let made = (|| {
        fs::write(temp.join("level.dat"), &loaded.level_packed)?;
        if let Some(player) = &loaded.player_packed {
            fs::write(temp.join("player.dat"), player)?;
        }
        if let Some(rules) = &loaded.rules_packed {
            fs::write(temp.join("game_rules.dat"), rules)?;
        }
        let earlier = Earlier {
            values,
            at: now.timestamp_millis(),
            world: world_seed(place.dir),
        };
        fs::write(temp.join("rules.json"), serde_json::to_vec(&earlier)?)?;
        remove_copy(&target);
        fs::rename(&temp, &target)
    })();
    if made.is_err() {
        let _ = fs::remove_dir_all(&temp);
    }
    made
}

/// Removes a copy's folder; never follows a link.
fn remove_copy(path: &Path) {
    match fs::symlink_metadata(path) {
        Ok(meta) if meta.is_dir() => drop(fs::remove_dir_all(path)),
        Ok(_) => drop(fs::remove_file(path)),
        Err(_) => {}
    }
}

/// Copies older than 7 days, and leftovers of a copy cut short, go. Returns how
/// many were removed.
pub fn prune(copies: &Path, now: DateTime<Utc>) -> usize {
    let Ok(entries) = fs::read_dir(copies) else {
        return 0;
    };
    let mut removed = 0;
    for entry in entries.flatten().take(10_000) {
        let name = entry.file_name();
        let Some(name) = name.to_str() else { continue };
        let ours = name.len() == 64 && name.bytes().all(|b| b.is_ascii_hexdigit());
        let cut_short = name.starts_with('.') && name.len() > 65;
        if (ours && earlier(copies, name, now).is_none()) || cut_short {
            remove_copy(&entry.path());
            removed += 1;
        }
    }
    removed
}

// ---------------------------------------------------------------------------
// The world's session.lock.

/// The world's `session.lock`, locked by us; it unlocks when dropped. `Ok(None)`
/// when the world has none (it was never opened, or before 1.16 the game did not
/// lock it). `Err` when another program holds it, or it is not a plain file.
struct SessionHold(Option<File>);

impl SessionHold {
    fn take(dir: &Path) -> Result<Self, ()> {
        // Opened for writing, as a write lock needs; nothing is written to it. From
        // above the world folder down, through no link and never waiting on a pipe
        // a link the game swaps in is refused, not opened. On Windows the
        // game's own handle may refuse a second one: in use.
        let Some(file) =
            super::saves::open_rw_in(dir, Path::new("session.lock")).map_err(|_| ())?
        else {
            return Ok(Self(None));
        };
        if lock(&file) {
            Ok(Self(Some(file)))
        } else {
            Err(())
        }
    }
}

impl Drop for SessionHold {
    fn drop(&mut self) {
        if let Some(file) = &self.0 {
            unlock(file);
        }
    }
}

/// Java locks `session.lock` with `FileChannel.tryLock`: a POSIX record lock on
/// Linux and macOS (which `flock` does not see on Linux), `LockFileEx` on Windows.
#[cfg(unix)]
fn lock(file: &File) -> bool {
    use rustix::fs::{FlockOperation, fcntl_lock};
    match fcntl_lock(file, FlockOperation::NonBlockingLockExclusive) {
        Ok(()) => true,
        // A file system without record locks: nothing can hold it either.
        Err(e) => e == rustix::io::Errno::NOLCK || e == rustix::io::Errno::NOSYS,
    }
}

#[cfg(unix)]
fn unlock(file: &File) {
    use rustix::fs::{FlockOperation, fcntl_lock};
    let _ = fcntl_lock(file, FlockOperation::NonBlockingUnlock);
}

#[cfg(not(unix))]
fn lock(file: &File) -> bool {
    file.try_lock().is_ok()
}

#[cfg(not(unix))]
fn unlock(file: &File) {
    let _ = file.unlock();
}

/// Whether another program has the world in `dir` open.
pub fn in_use(dir: &Path) -> bool {
    SessionHold::take(dir).is_err()
}

// ---------------------------------------------------------------------------

/// The rules of the world in `dir` (a folder [`super::saves::world_dir`] took);
/// none when the launcher does not change this world's files. `earlier` is left
/// out: the caller knows where the copies are.
pub fn rules(dir: &Path) -> Option<WorldRules> {
    let loaded = Loaded::from(dir)?;
    let found = read(loaded.files())?;
    Some(WorldRules {
        layout: found.layout,
        values: found.values,
        in_use: in_use(dir),
        earlier: None,
    })
}

/// Whether every world of the installation keeps a value of `rule` in its `level.dat`
/// (up to 1.21.10). A world made before the game had the rule takes the rule's default
/// when it is opened, as a new world does. A world that does not read counts as such.
pub fn every_world_has(game_dir: &Path, rule: &str) -> bool {
    crate::backup::worlds(game_dir).iter().all(|folder| {
        super::saves::world_dir(game_dir, folder)
            .ok()
            .and_then(|dir| map::level(&dir))
            .is_some_and(|level| {
                spots(&level).is_some_and(|s| has(&s, &["Data", "GameRules", rule]))
            })
    })
}

/// Where a world's change is made and its copy kept.
#[derive(Debug, Clone, Copy)]
pub struct Place<'a> {
    /// The world's folder, from [`super::saves::world_dir`].
    pub dir: &'a Path,
    /// [`copies_dir`] of the data folder.
    pub copies: &'a Path,
    /// [`copy_key`] of the installation and world.
    pub key: &'a str,
}

/// Makes `change` in the world; its rules after. The caller holds the
/// installation's permit, so its own game is not running.
pub fn set(
    place: Place<'_>,
    change: RulesChange,
    now: DateTime<Utc>,
) -> LauncherResult<WorldRules> {
    let _hold = SessionHold::take(place.dir).map_err(|()| open_elsewhere())?;
    prune(place.copies, now);
    let loaded = Loaded::from(place.dir).ok_or_else(cannot_change)?;
    let before = read(loaded.files()).ok_or_else(cannot_change)?;
    let (plan, after) = plan(loaded.files(), change)?;
    if plan.level.is_some()
        || plan.player.is_some()
        || plan.options.is_some()
        || plan.rules.is_some()
    {
        keep_first(place, &loaded, before.values, now)
            .map_err(|e| LauncherError::from_io(&e, "Changing the world's rules"))?;
        if let (Some(bytes), Some(path), Some(before)) =
            (&plan.player, &loaded.player_path, &loaded.player_packed)
        {
            write_packed(place.dir, path, bytes, before)?;
        }
        if let (Some(bytes), Some(path), Some(before)) =
            (&plan.rules, &loaded.rules_path, &loaded.rules_packed)
        {
            write_packed(place.dir, path, bytes, before)?;
        }
        if let Some(bytes) = &plan.level {
            super::saves::write_level(place.dir, bytes, |e| {
                LauncherError::from_io(e, "Changing the world's rules")
            })?;
        }
        if let Some(d) = plan.options {
            let game = place
                .dir
                .parent()
                .and_then(Path::parent)
                .ok_or_else(cannot_change)?;
            crate::game_settings::set_own_value(game, "difficulty", &to_byte(d).to_string())
                .map_err(|e| LauncherError::from_io(&e, "Changing the world's rules"))?;
        }
    }
    Ok(WorldRules {
        layout: before.layout,
        values: after,
        in_use: false,
        earlier: earlier_of(place.copies, place.key, place.dir, now),
    })
}

#[cfg(test)]
#[path = "level_rules_tests.rs"]
mod tests;
