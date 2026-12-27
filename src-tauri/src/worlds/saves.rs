//! The single-player worlds of an installation ("Installation worlds"): what
//! each `saves/<folder>/level.dat` says of its world, and the changes the
//! installation page makes to one (a copy, an icon, a zip, a new name, a delete
//! that a backup can undo, a world added from a zip).
//!
//! A world may have come from a zip or another launcher, so its `level.dat` is
//! somebody else's data: it is read with the bounds of [`super::map`] (packed
//! and unpacked size, depth, tags), names reach the page only as cleaned text,
//! and nothing of it goes to a log. A folder is used only when
//! [`valid_world_name`] takes its name and it is a real folder in this
//! installation's `saves`, never a link. Callers hold the activity permit for
//! any change, so the game of the installation is not running meanwhile (a
//! world open to friends, runs in that game).

use std::fs;
use std::io::{Read, Write};
use std::path::{Path, PathBuf};

use serde::{Deserialize, Serialize};
use uuid::Uuid;

use super::map::{self, nbt};
use crate::backup::store::valid_world_name;
use crate::error::{ErrorCode, LauncherError, LauncherResult};

/// Worlds read for one installation at most; a folder of thousands is not a list
/// anyone scrolls, and each costs a `level.dat` read.
pub const MAX_WORLDS: usize = 500;
/// Characters of a world's name kept, and the most a new name may have.
pub const NAME_CHARS: usize = 64;
/// The side of a world's icon as the game draws it.
pub const ICON_SIDE: u32 = 64;
/// A new icon's PNG as the page sends it, at most.
pub const ICON_BYTES: usize = 64 * 1024;
/// A world's zip brought in, at most.
const MAX_ARCHIVE: u64 = 8 * 1024 * 1024 * 1024;
/// A `level.dat` written back, packed, at most.
const LEVEL_BYTES: usize = 1024 * 1024;

fn not_a_world() -> LauncherError {
    LauncherError::invalid_input("This folder isn’t a Minecraft world.")
}

/// How the world is played, from `GameType` and the hardcore flag.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub enum Mode {
    Survival,
    Creative,
    Adventure,
    Spectator,
    Hardcore,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum Difficulty {
    Peaceful,
    Easy,
    Normal,
    Hard,
}

/// One world of the list on the installation page.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct SaveSummary {
    /// The folder in `saves`: what the game, a copy and a backup go by.
    pub folder: String,
    /// `LevelName` as plain text, or the folder when it has none.
    pub name: String,
    pub mode: Option<Mode>,
    /// Game ticks the world was open (`Time`, 20 a second); none when unknown.
    pub played_ticks: Option<u64>,
    /// When it was last played, milliseconds since 1970 (`LastPlayed`).
    pub last_played: Option<i64>,
    /// Its `icon.png`, decoded and written again, as a `data:` URL.
    pub icon: Option<String>,
}

/// Everything the details of a world show.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct SaveDetails {
    #[serde(flatten)]
    pub summary: SaveSummary,
    /// As text: a 64-bit seed does not fit a JavaScript number.
    pub seed: Option<String>,
    pub difficulty: Option<Difficulty>,
    pub cheats: Option<bool>,
    /// The game that last wrote it, as it names itself ("1.21.10").
    pub version: Option<String>,
    pub data_version: Option<i32>,
    /// The bytes of its files; none when there are too many to count.
    pub bytes: Option<u64>,
    /// Its difficulty, lock and cheats as the details change them; none
    /// when the launcher does not change this world's `level.dat`.
    pub rules: Option<super::level_rules::WorldRules>,
}

/// The latest time in milliseconds a date on the page can show (year 275760).
const MAX_TIME_MS: i64 = 8_640_000_000_000_000;

/// `saves/<folder>` of `game_dir` when `folder` is a world there: a name
/// [`valid_world_name`] takes, a real folder (not a link) with a `level.dat`.
pub fn world_dir(game_dir: &Path, folder: &str) -> LauncherResult<PathBuf> {
    if !valid_world_name(folder) || folder.len() > 255 || folder.starts_with('.') {
        return Err(LauncherError::invalid_input("This world name is invalid."));
    }
    // No link the game left in place of `saves` either.
    if !crate::sandbox::plain_way(game_dir, &Path::new("saves").join(folder).join("level.dat")) {
        return Err(not_a_world());
    }
    let dir = game_dir.join("saves").join(folder);
    let meta = fs::symlink_metadata(&dir).map_err(|_| not_a_world())?;
    let level = fs::symlink_metadata(dir.join("level.dat")).map_err(|_| not_a_world())?;
    if !meta.is_dir() || !level.is_file() {
        return Err(not_a_world());
    }
    Ok(dir)
}

/// Opens `relative` in the world folder `dir`, without following a link. The
/// game or the server owns the world's folder and the one that holds it (`saves`, or
/// the server's own folder) and may swap either for a link after a check: so the open
/// starts two folders above, in one of the launcher's, and no folder on the way down
/// may be a link.
pub(crate) fn open_in(dir: &Path, relative: &Path) -> std::io::Result<Option<fs::File>> {
    let (base, relative) = from_above(dir, relative)?;
    crate::storage::plain::open(base, &relative)
}

/// [`open_in`] for reading and writing, as a lock needs.
pub(crate) fn open_rw_in(dir: &Path, relative: &Path) -> std::io::Result<Option<fs::File>> {
    let (base, relative) = from_above(dir, relative)?;
    crate::storage::plain::open_rw(base, &relative)
}

/// The folder two above the world folder `dir`, and `relative` from there.
pub(crate) fn from_above<'a>(
    dir: &'a Path,
    relative: &Path,
) -> std::io::Result<(&'a Path, PathBuf)> {
    let outside = || std::io::Error::other("not a world folder");
    let world = dir.file_name().ok_or_else(outside)?;
    let holder = dir.parent().ok_or_else(outside)?;
    let held = holder.file_name().ok_or_else(outside)?;
    let base = holder.parent().ok_or_else(outside)?;
    Ok((base, Path::new(held).join(world).join(relative)))
}

/// Java's "modified UTF-8" of NBT strings as text: NUL as two bytes and a
/// character beyond the first 65 536 as two surrogates of three bytes each.
/// What does not decode becomes U+FFFD.
pub fn decode_text(bytes: &[u8]) -> String {
    let mut units: Vec<u16> = Vec::with_capacity(bytes.len());
    let mut i = 0;
    while i < bytes.len() {
        let b = bytes[i];
        let (unit, used) = if b < 0x80 {
            (u16::from(b), 1)
        } else if b & 0xE0 == 0xC0 && bytes.get(i + 1).is_some_and(|c| c & 0xC0 == 0x80) {
            (
                (u16::from(b & 0x1F) << 6) | u16::from(bytes[i + 1] & 0x3F),
                2,
            )
        } else if b & 0xF0 == 0xE0
            && bytes.get(i + 1).is_some_and(|c| c & 0xC0 == 0x80)
            && bytes.get(i + 2).is_some_and(|c| c & 0xC0 == 0x80)
        {
            (
                (u16::from(b & 0x0F) << 12)
                    | (u16::from(bytes[i + 1] & 0x3F) << 6)
                    | u16::from(bytes[i + 2] & 0x3F),
                3,
            )
        } else {
            (0xFFFD, 1)
        };
        units.push(unit);
        i += used;
    }
    char::decode_utf16(units)
        .map(|c| c.unwrap_or(char::REPLACEMENT_CHARACTER))
        .collect()
}

/// `text` in Java's modified UTF-8, the way the game writes NBT strings.
pub fn encode_text(text: &str) -> Vec<u8> {
    let mut out = Vec::with_capacity(text.len());
    for unit in text.encode_utf16() {
        match unit {
            1..=0x7F => out.push(unit as u8),
            0 | 0x80..=0x7FF => {
                out.push(0xC0 | (unit >> 6) as u8);
                out.push(0x80 | (unit & 0x3F) as u8);
            }
            _ => {
                out.push(0xE0 | (unit >> 12) as u8);
                out.push(0x80 | ((unit >> 6) & 0x3F) as u8);
                out.push(0x80 | (unit & 0x3F) as u8);
            }
        }
    }
    out
}

/// Characters that would hide or turn the text around them: controls, and the
/// marks that change the direction of what follows.
pub(super) fn hidden(c: char) -> bool {
    c.is_control()
        || matches!(c, '\u{200B}' | '\u{200E}' | '\u{200F}' | '\u{202A}'..='\u{202E}' | '\u{2066}'..='\u{2069}' | '\u{FEFF}')
}

/// A name for the page: what shows of `raw`, its spaces joined, at most
/// [`NAME_CHARS`] characters; none when nothing is left.
pub fn clean_name(raw: &str) -> Option<String> {
    let shown: String = raw
        .chars()
        .map(|c| if hidden(c) { ' ' } else { c })
        .collect();
    let name: String = shown
        .split_whitespace()
        .collect::<Vec<_>>()
        .join(" ")
        .chars()
        .take(NAME_CHARS)
        .collect();
    let name = name.trim().to_owned();
    (!name.is_empty()).then_some(name)
}

/// A name the player typed for a world, cleaned the same way; refused when
/// nothing of it is left or it is too long.
pub fn valid_new_name(raw: &str) -> LauncherResult<String> {
    if raw.chars().count() > NAME_CHARS {
        return Err(LauncherError::invalid_input("This world name is too long."));
    }
    clean_name(raw).ok_or_else(|| LauncherError::invalid_input("Enter a name for the world."))
}

/// A version name the game wrote ("1.21.10", "25w45a", "1.20.1-rc1"): letters,
/// digits and `.-_ +` only, at most 32 characters.
fn version_name(raw: &str) -> Option<String> {
    let ok = !raw.is_empty()
        && raw.len() <= 32
        && raw
            .chars()
            .all(|c| c.is_ascii_alphanumeric() || matches!(c, '.' | '-' | '_' | ' ' | '+'));
    ok.then(|| raw.to_owned())
}

/// What `level.dat` holds that the page shows; `None` for one that does not read.
#[derive(Debug, Default, PartialEq, Eq)]
struct Level {
    name: Option<String>,
    mode: Option<Mode>,
    played_ticks: Option<u64>,
    last_played: Option<i64>,
    seed: Option<i64>,
    difficulty: Option<Difficulty>,
    cheats: Option<bool>,
    version: Option<String>,
    data_version: Option<i32>,
}

fn number(tag: Option<&nbt::Tag<'_>>) -> Option<i64> {
    match tag? {
        nbt::Tag::Number(n) => Some(*n),
        _ => None,
    }
}

fn read_level(bytes: &[u8]) -> Option<Level> {
    let root = nbt::parse(bytes, &["Data"])?;
    let data = root.get("Data")?;
    let text = |tag: Option<&nbt::Tag<'_>>| match tag {
        Some(nbt::Tag::Text(raw)) => Some(decode_text(raw)),
        _ => None,
    };
    // Newer versions may keep the difficulty and hardcore in `difficulty_settings`.
    let settings = data.get("difficulty_settings");
    let hardcore = [
        data.get("hardcore"),
        settings.and_then(|s| s.get("hardcore")),
    ]
    .into_iter()
    .any(|tag| number(tag).is_some_and(|n| n != 0));
    let game_type = number(data.get("GameType"))
        .or_else(|| number(data.get("Player").and_then(|p| p.get("playerGameType"))));
    let mode = if hardcore {
        Some(Mode::Hardcore)
    } else {
        match game_type {
            Some(0) => Some(Mode::Survival),
            Some(1) => Some(Mode::Creative),
            Some(2) => Some(Mode::Adventure),
            Some(3) => Some(Mode::Spectator),
            _ => None,
        }
    };
    let difficulty = match number(data.get("Difficulty")) {
        Some(0) => Some(Difficulty::Peaceful),
        Some(1) => Some(Difficulty::Easy),
        Some(2) => Some(Difficulty::Normal),
        Some(3) => Some(Difficulty::Hard),
        _ => match text(settings.and_then(|s| s.get("difficulty"))).as_deref() {
            Some("peaceful") => Some(Difficulty::Peaceful),
            Some("easy") => Some(Difficulty::Easy),
            Some("normal") => Some(Difficulty::Normal),
            Some("hard") => Some(Difficulty::Hard),
            _ => None,
        },
    };
    let seed = number(data.get("WorldGenSettings").and_then(|w| w.get("seed")))
        .or_else(|| number(data.get("RandomSeed")));
    Some(Level {
        name: text(data.get("LevelName")).and_then(|n| clean_name(&n)),
        mode,
        played_ticks: number(data.get("Time")).and_then(|t| u64::try_from(t).ok()),
        // Past the latest time a JavaScript date holds (map makers write the
        // largest number to sort a map first) it is no time at all.
        last_played: number(data.get("LastPlayed")).filter(|t| (1..=MAX_TIME_MS).contains(t)),
        seed,
        difficulty,
        cheats: number(data.get("allowCommands")).map(|n| n != 0),
        version: text(data.get("Version").and_then(|v| v.get("Name")))
            .and_then(|v| version_name(&v)),
        data_version: data.get("DataVersion").and_then(nbt::Tag::int),
    })
}

fn level_of(dir: &Path) -> Level {
    map::level(dir)
        .and_then(|bytes| read_level(&bytes))
        .unwrap_or_default()
}

/// The seed in `data/minecraft/world_gen_settings.dat` (26.1 and later).
fn read_seed(bytes: &[u8]) -> Option<i64> {
    let root = nbt::parse(bytes, &["data"])?;
    number(root.get("data")?.get("seed"))
}

fn summary_of(dir: &Path, folder: &str, level: &Level) -> SaveSummary {
    SaveSummary {
        folder: folder.to_owned(),
        name: level
            .name
            .clone()
            .or_else(|| clean_name(folder))
            .unwrap_or_else(|| folder.to_owned()),
        mode: level.mode,
        played_ticks: level.played_ticks,
        last_played: level.last_played,
        icon: super::safety::save_icon(dir),
    }
}

/// The worlds of an installation's game folder, played last first, at most
/// [`MAX_WORLDS`]; with how many there are in all.
pub fn list(game_dir: &Path) -> (Vec<SaveSummary>, usize) {
    let folders = crate::backup::worlds(game_dir);
    let total = folders.len();
    let mut worlds: Vec<SaveSummary> = folders
        .iter()
        .filter_map(|folder| {
            let dir = world_dir(game_dir, folder).ok()?;
            Some(summary_of(&dir, folder, &level_of(&dir)))
        })
        .take(MAX_WORLDS)
        .collect();
    worlds.sort_by(|a, b| {
        b.last_played
            .cmp(&a.last_played)
            .then_with(|| a.name.to_lowercase().cmp(&b.name.to_lowercase()))
    });
    (worlds, total)
}

/// The details of the world `saves/<folder>`.
pub fn details(game_dir: &Path, folder: &str) -> LauncherResult<SaveDetails> {
    let dir = world_dir(game_dir, folder)?;
    let level = map::level(&dir)
        .and_then(|bytes| read_level(&bytes))
        .ok_or_else(|| LauncherError::invalid_input("Couldn’t read this world’s level.dat."))?;
    let seed = level
        .seed
        .or_else(|| map::world_gen(&dir).and_then(|bytes| read_seed(&bytes)));
    Ok(SaveDetails {
        summary: summary_of(&dir, folder, &level),
        seed: seed.map(|s| s.to_string()),
        difficulty: level.difficulty,
        cheats: level.cheats,
        version: level.version,
        data_version: level.data_version,
        bytes: super::safety::save_bytes(&dir, 100_000),
        rules: super::level_rules::rules(&dir),
    })
}

/// The unpacked `level.dat` with `Data.LevelName` set to `name`: the string's
/// bytes are replaced where they are, everything else stays byte for byte.
/// None when it has no `LevelName` string to replace or the result would not
/// read back with that name.
pub fn with_level_name(bytes: &[u8], name: &str) -> Option<Vec<u8>> {
    let root = nbt::parse(bytes, &["Data"])?;
    let nbt::Tag::Text(old) = root.get("Data")?.get("LevelName")? else {
        return None;
    };
    // The string's place in `bytes`: it is a slice of them.
    let start = (old.as_ptr() as usize).checked_sub(bytes.as_ptr() as usize)?;
    let end = start.checked_add(old.len())?;
    if start < 2 || end > bytes.len() {
        return None;
    }
    let new = encode_text(name);
    let length = u16::try_from(new.len()).ok()?;
    let mut out = Vec::with_capacity(bytes.len() + new.len());
    out.extend_from_slice(&bytes[..start - 2]);
    out.extend_from_slice(&length.to_be_bytes());
    out.extend_from_slice(&new);
    out.extend_from_slice(&bytes[end..]);
    // The same file but for the name, or nothing is written.
    let before = read_level(bytes)?;
    let after = read_level(&out)?;
    let same = Level {
        name: clean_name(name),
        ..before
    };
    (after == same).then_some(out)
}

/// Gives the world in `dir` the name `name` (already checked by
/// [`valid_new_name`]): a new `level.dat` is written beside the old one and
/// moved over it; the old one stays as `level.dat_old`, as the game keeps it.
pub fn rename(dir: &Path, name: &str) -> LauncherResult<()> {
    let unreadable = || LauncherError::invalid_input("Couldn’t read this world’s level.dat.");
    let bytes = map::level(dir).ok_or_else(unreadable)?;
    let changed = with_level_name(&bytes, name).ok_or_else(unreadable)?;
    write_level(dir, &changed, |e| {
        LauncherError::from_io(e, "Renaming the world")
    })
}

/// Packs `unpacked` and makes it the `level.dat` of the world in `dir`: written
/// beside it and moved over it, the old one kept as `level.dat_old` as the game
/// keeps it. Refused when it packs to more than the launcher reads back.
pub(super) fn write_level(
    dir: &Path,
    unpacked: &[u8],
    io: impl Fn(&std::io::Error) -> LauncherError,
) -> LauncherResult<()> {
    let unreadable = || LauncherError::invalid_input("Couldn’t read this world’s level.dat.");
    let mut packed = flate2::write::GzEncoder::new(Vec::new(), flate2::Compression::default());
    packed.write_all(unpacked).map_err(|e| io(&e))?;
    let packed = packed.finish().map_err(|e| io(&e))?;
    if packed.len() > LEVEL_BYTES {
        return Err(unreadable());
    }
    // The old file as it is, read through no link and kept by a rename, which
    // replaces a link the game left as `level.dat_old` instead of writing through it
    //
    let file = open_in(dir, Path::new("level.dat"))
        .map_err(|e| io(&e))?
        .ok_or_else(unreadable)?;
    let before =
        crate::storage::plain::read_start(file, LEVEL_BYTES as u64 + 1).map_err(|e| io(&e))?;
    if before.len() > LEVEL_BYTES {
        return Err(unreadable());
    }
    crate::storage::atomic::write(&dir.join("level.dat_old"), &before).map_err(|e| io(&e))?;
    crate::storage::atomic::write(&dir.join("level.dat"), &packed).map_err(|e| io(&e))
}

/// Copies `saves/<folder>` inside the same installation as a new world named
/// `name` (checked by [`valid_new_name`]); the copy's folder. The copy is
/// written beside the saves, without `session.lock`, and moved in whole.
pub fn duplicate(game_dir: &Path, folder: &str, name: &str) -> LauncherResult<String> {
    let source = world_dir(game_dir, folder)?;
    let saves = game_dir.join("saves");
    let (files, bytes) = super::safety::files_of(&source)?;
    super::safety::ensure_space(&saves, bytes)?;
    let target = crate::mods::world::free_name(&saves, &crate::mods::world::world_name(name));
    let staged = super::staged::Staged::copy(&saves);
    let copied = super::safety::copy_files(&files, staged.path()).and_then(|()| {
        if fs::symlink_metadata(saves.join(&target)).is_ok() {
            return Err(LauncherError::invalid_input(
                "A world with this name has just appeared. Try again.",
            ));
        }
        crate::storage::atomic::rename(staged.path(), &saves.join(&target))
            .map_err(|e| LauncherError::from_io(&e, "Copying the world"))
    });
    if let Err(error) = copied {
        let _ = fs::remove_dir_all(staged.path());
        return Err(error);
    }
    // A copy whose name cannot be written still is a copy; the game shows the old name.
    let _ = rename(&saves.join(&target), name);
    Ok(target)
}

/// The picture the page sends for a world's icon, as the PNG the game reads:
/// it must be a PNG of [`ICON_SIDE`]² pixels at most [`ICON_BYTES`]; it is
/// decoded and written again as plain RGBA, so only its pixels are kept.
pub fn clean_icon(png: &[u8]) -> LauncherResult<Vec<u8>> {
    let bad = || LauncherError::invalid_input("This picture can’t be used as a world icon.");
    if png.len() > ICON_BYTES {
        return Err(bad());
    }
    let (rgba, width, height) = super::safety::png_pixels(png).ok_or_else(bad)?;
    if width != ICON_SIDE || height != ICON_SIDE {
        return Err(bad());
    }
    super::safety::encode_png(&rgba, width, height).ok_or_else(bad)
}

/// Writes `png` (from [`clean_icon`]) as the world's `icon.png`.
pub fn set_icon(dir: &Path, png: &[u8]) -> LauncherResult<()> {
    let path = dir.join("icon.png");
    if fs::symlink_metadata(&path).is_ok_and(|m| !m.is_file()) {
        return Err(LauncherError::invalid_input(
            "This world’s icon isn’t a file.",
        ));
    }
    crate::storage::atomic::write(&path, png)
        .map_err(|e| LauncherError::from_io(&e, "Changing the world's icon"))
}

/// The file name a world's zip is offered under.
pub fn zip_name(name: &str) -> String {
    format!("{}.zip", crate::mods::world::world_name(name))
}

/// Writes the world `dir` as a zip at `destination`: its files under one
/// folder named `folder`, as the game's own worlds are shared, without
/// `session.lock` or links. Written beside `destination` and moved there whole.
pub fn export(dir: &Path, folder: &str, destination: &Path) -> LauncherResult<u64> {
    let (files, bytes) = super::safety::files_of(dir)?;
    let parent = destination
        .parent()
        .filter(|p| p.is_dir())
        .ok_or_else(|| LauncherError::invalid_input("Choose a folder that exists."))?;
    super::safety::ensure_space(parent, bytes)?;
    let file_name = destination
        .file_name()
        .and_then(|n| n.to_str())
        .unwrap_or("world.zip");
    let temp = parent.join(format!(".{file_name}.tmp-{}", Uuid::new_v4().simple()));
    let top = crate::mods::world::world_name(folder);
    let result = write_zip(&top, &files, None, &temp, None).and_then(|()| {
        crate::storage::atomic::rename(&temp, destination)
            .map_err(|e| LauncherError::from_io(&e, "Saving the world as zip"))
    });
    if result.is_err() {
        let _ = fs::remove_file(&temp);
    }
    result.map(|()| fs::metadata(destination).map_or(0, |m| m.len()))
}

/// Folders of a world (first part of the path, any case) that hold its
/// players' own things, statistics and progress: a shared map leaves them out
/// (the catalog refuses a map with them, services/mods player.rs).
const PLAYERS_DATA: &[&str] = &["playerdata", "players", "stats", "advancements"];
/// Files a shared map leaves out by their extension: archives and code, which
/// the catalog refuses inside a map.
const NOT_IN_A_MAP: &[&str] = &[
    "zip", "jar", "rar", "7z", "gz", "tar", "mrpack", "class", "jnilib", "litemod", "js", "jse",
    "wsh", "ws", "zs", "lua", "groovy", "exe", "dll", "so", "dylib", "bat", "cmd", "sh", "ps1",
    "vbs", "msi", "scr", "com", "app",
];
/// Paths named at most among what a map leaves out.
const MAX_LEFT_OUT: usize = 50;

/// What [`pack_map`] made.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct PackedMap {
    pub bytes: u64,
    /// Files left out because the catalog would refuse them (an archive, such
    /// as a zipped data pack, or code), as paths in the world.
    pub left_out: Vec<String>,
}

/// Whether a file of a world stays out of a shared map without a word: the
/// players' data, the lock and the game's old copies.
pub(crate) fn players_part(relative: &str) -> bool {
    let first = relative
        .split('/')
        .next()
        .unwrap_or_default()
        .to_ascii_lowercase();
    (PLAYERS_DATA.contains(&first.as_str()) && relative.len() > first.len())
        || first == "session.lock"
        // `level.dat_old`, `level.dat_new` and the like hold the player too.
        || (first.starts_with("level.dat") && first != "level.dat")
}

fn refused_in_a_map(relative: &str) -> bool {
    let name = relative
        .rsplit('/')
        .next()
        .unwrap_or_default()
        .to_ascii_lowercase();
    name.split('.').skip(1).any(|e| NOT_IN_A_MAP.contains(&e))
}

/// What [`pack_map`] would leave out of the world `dir` because the catalog
/// refuses it, as paths in the world.
pub fn map_left_out(dir: &Path) -> LauncherResult<Vec<String>> {
    let (files, _) = super::safety::files_of(dir)?;
    Ok(files
        .into_iter()
        .map(|(relative, ..)| relative)
        .filter(|relative| !players_part(relative) && refused_in_a_map(relative))
        .take(MAX_LEFT_OUT)
        .collect())
}

/// Writes the world `dir` as a map to share at `destination`: like
/// [`export`], but without its players' data (their folders and the single
/// player in `level.dat`), the game's old copies and what the catalog refuses
/// inside a map (named in [`PackedMap::left_out`]). At most `most` bytes.
pub fn pack_map(
    dir: &Path,
    folder: &str,
    destination: &Path,
    most: u64,
) -> LauncherResult<PackedMap> {
    let (files, _) = super::safety::files_of(dir)?;
    let level = super::level_rules::shared_level(dir).ok_or_else(|| {
        LauncherError::invalid_input("This world’s files can’t be read, so it can’t be shared.")
    })?;
    let mut left_out = Vec::new();
    let kept: Vec<_> = files
        .into_iter()
        .filter(|(relative, ..)| !players_part(relative))
        .filter(|(relative, ..)| {
            let refused = refused_in_a_map(relative);
            if refused && left_out.len() < MAX_LEFT_OUT {
                left_out.push(relative.clone());
            }
            !refused
        })
        .collect();
    let top = crate::mods::world::world_name(folder);
    // Stops as soon as the zip passes the bound: a world of gigabytes is
    // refused in moments, without a temporary file of its size.
    write_zip(&top, &kept, Some(&level), destination, Some(most))?;
    let bytes = fs::metadata(destination).map_or(0, |m| m.len());
    if bytes > most {
        return Err(too_big_to_share());
    }
    Ok(PackedMap { bytes, left_out })
}

fn too_big_to_share() -> LauncherError {
    LauncherError::invalid_input("This world is larger than 64 MB packed and can’t be shared.")
}

/// Writes `files` under the folder `top` into a zip at `path`, `level.dat` as
/// `level` when given; refused once the zip passes `most` bytes.
fn write_zip(
    top: &str,
    files: &[crate::backup::store::Found],
    level: Option<&[u8]>,
    path: &Path,
    most: Option<u64>,
) -> LauncherResult<()> {
    let past_most = || most.is_some_and(|most| fs::metadata(path).is_ok_and(|m| m.len() > most));
    use zip::write::SimpleFileOptions;
    let failed = |_: zip::result::ZipError| LauncherError::internal("Couldn’t save the zip file.");
    let file = fs::File::create(path)
        .map_err(|e| LauncherError::from_io(&e, "Saving the world as zip"))?;
    let mut zip = zip::ZipWriter::new(std::io::BufWriter::new(file));
    let options = SimpleFileOptions::default().compression_method(zip::CompressionMethod::Deflated);
    let mut buffer = vec![0u8; 256 * 1024];
    for (relative, full, meta) in files {
        if relative == "session.lock" {
            continue;
        }
        let entry = options.large_file(meta.len() > u64::from(u32::MAX));
        zip.start_file(format!("{top}/{relative}"), entry)
            .map_err(failed)?;
        if let Some(level) = level.filter(|_| relative.eq_ignore_ascii_case("level.dat")) {
            zip.write_all(level)
                .map_err(|e| LauncherError::from_io(&e, "Saving the world as zip"))?;
            continue;
        }
        let mut input = full
            .open()
            .map_err(|e| LauncherError::from_io(&e, "Reading the world"))?
            .take(meta.len().saturating_add(1));
        let mut written = 0u64;
        loop {
            let n = input
                .read(&mut buffer)
                .map_err(|e| LauncherError::from_io(&e, "Reading the world"))?;
            if n == 0 {
                break;
            }
            written += n as u64;
            zip.write_all(&buffer[..n])
                .map_err(|e| LauncherError::from_io(&e, "Saving the world as zip"))?;
            if past_most() {
                return Err(too_big_to_share());
            }
        }
        if written != meta.len() {
            return Err(LauncherError::new(
                ErrorCode::InvalidInput,
                "The world changed while it was being saved. Close the game and try again.",
            ));
        }
    }
    let writer = zip.finish().map_err(failed)?;
    let file = writer
        .into_inner()
        .map_err(|e| LauncherError::from_io(e.error(), "Saving the world as zip"))?;
    file.sync_all()
        .map_err(|e| LauncherError::from_io(&e, "Saving the world as zip"))
}

/// Adds the world in the zip `archive` to `game_dir`'s saves, with the checks
/// of a catalog map (`mods::world::unpack`): a name no world has, nothing
/// overwritten, plain names only, no links, bounded entries and bytes. The new
/// world's folder.
pub fn import_zip(game_dir: &Path, archive: &Path) -> LauncherResult<String> {
    let meta = fs::metadata(archive).map_err(|e| LauncherError::from_io(&e, "Reading the zip"))?;
    if !meta.is_file() || meta.len() > MAX_ARCHIVE {
        return Err(LauncherError::invalid_input(
            "This zip file is too large for a world.",
        ));
    }
    // world::unpack refuses a saves folder that is not a real folder.
    let saves = game_dir.join("saves");
    let stem = archive
        .file_stem()
        .and_then(|s| s.to_str())
        .unwrap_or("World");
    let name = crate::mods::world::world_name(stem);
    let cancel = crate::download::CancelToken::new();
    crate::mods::world::unpack(archive, &saves, &name, &cancel)
}

/// Moves the world `dir` out of the saves at once, then removes it; a world
/// half deleted never shows in the list. False when another program holds some of
/// its files: [`super::staged::sweep`] removes them later.
pub fn remove(dir: &Path) -> LauncherResult<bool> {
    let gone = super::staged::Staged::delete(dir.parent().ok_or_else(not_a_world)?);
    crate::storage::atomic::rename(dir, gone.path())
        .map_err(|e| LauncherError::from_io(&e, "Deleting the world"))?;
    Ok(fs::remove_dir_all(gone.path()).is_ok())
}

/// How long the backup of a deleted world is kept.
pub const KEEP_DELETED: chrono::Duration = chrono::Duration::days(7);

/// Deletes the backups of deleted worlds older than [`KEEP_DELETED`]; how many.
/// Whole installations' backups before a delete stay.
pub fn prune_deleted(store: &crate::backup::Store, now: chrono::DateTime<chrono::Utc>) -> usize {
    let old: Vec<String> = store
        .list()
        .into_iter()
        .filter(|s| {
            matches!(s.info.scope, crate::backup::Scope::World { .. })
                && s.info.reason == crate::backup::Reason::BeforeDelete
                && now - s.info.created_at > KEEP_DELETED
        })
        .map(|s| s.info.id)
        .collect();
    let deleted = old.iter().filter(|id| store.delete(id).is_ok()).count();
    if deleted > 0 {
        store.collect();
    }
    deleted
}

#[cfg(test)]
#[path = "saves_tests.rs"]
mod tests;
