//! A world's data packs, on and off (C). On is the game's own `datapacks`
//! folder in the world; off is `datapacks-off` beside it, which the game never
//! reads. Turning a pack off or on moves its zip or folder between the two, so
//! a copy, a zip or a backup of the world carries both.

use std::fs;
use std::io::Read;
use std::path::{Path, PathBuf};

use serde::Serialize;

use crate::error::{LauncherError, LauncherResult};

/// The folder the game reads packs from.
pub const ON: &str = "datapacks";
/// The folder packs wait in while off.
pub const OFF: &str = "datapacks-off";
/// The packs listed at most, on and off together.
pub const MAX_PACKS: usize = 200;
/// A pack's file or folder name, at most, in characters.
const FILE_CHARS: usize = 128;
/// A `pack.mcmeta` read, at most.
const META_BYTES: u64 = 64 * 1024;
/// A pack's description shown, at most, in characters.
const DESCRIPTION_CHARS: usize = 160;

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Datapack {
    /// Its file or folder name, the same on and off.
    pub file: String,
    /// Its name to show: the file without `.zip`.
    pub name: String,
    pub description: Option<String>,
    pub on: bool,
    pub folder: bool,
}

fn no_such() -> LauncherError {
    LauncherError::invalid_input("This world has no such data pack.")
}

/// Whether `file` can be a pack's own name in a packs folder: one plain part,
/// no hidden or control characters, not a dot file, not too long.
pub fn valid_file(file: &str) -> bool {
    !file.is_empty()
        && file.chars().count() <= FILE_CHARS
        && !file.starts_with('.')
        && !file.ends_with(['.', ' '])
        && !file.contains(['/', '\\', ':', '*', '?', '"', '<', '>', '|'])
        && !file.chars().any(super::saves::hidden)
}

fn is_zip(file: &str) -> bool {
    file.len() > 4
        && file.is_char_boundary(file.len() - 4)
        && file[file.len() - 4..].eq_ignore_ascii_case(".zip")
}

/// The packs of the world in `world`, on and off, by name. A link, a file that is
/// not a zip and a folder without `pack.mcmeta` are not packs.
pub fn list(world: &Path) -> LauncherResult<Vec<Datapack>> {
    let mut packs = Vec::new();
    for (folder, on) in [(ON, true), (OFF, false)] {
        let dir = world.join(folder);
        let Ok(meta) = fs::symlink_metadata(&dir) else {
            continue;
        };
        if !meta.is_dir() {
            continue;
        }
        let entries =
            fs::read_dir(&dir).map_err(|e| LauncherError::from_io(&e, "Reading the data packs"))?;
        for entry in entries.flatten().take(MAX_PACKS * 4) {
            if packs.len() >= MAX_PACKS {
                break;
            }
            let Some(file) = entry.file_name().to_str().map(str::to_owned) else {
                continue;
            };
            if !valid_file(&file) {
                continue;
            }
            let Some(pack) = read(world, folder, &file, on) else {
                continue;
            };
            // The same pack on and off: the one the game reads counts.
            if packs.iter().any(|p: &Datapack| p.file == file) {
                continue;
            }
            packs.push(pack);
        }
    }
    packs.sort_by(|a, b| {
        a.name
            .to_lowercase()
            .cmp(&b.name.to_lowercase())
            .then(a.file.cmp(&b.file))
    });
    Ok(packs)
}

/// The pack `file` in the folder `held` of the world `world`. Each file is
/// opened once from the world folder down, through no link and never waiting
/// on a pipe the game left.
fn read(world: &Path, held: &str, file: &str, on: bool) -> Option<Datapack> {
    let at = Path::new(held).join(file);
    let meta = fs::symlink_metadata(world.join(&at)).ok()?;
    let (folder, raw) = if meta.is_dir() {
        let mcmeta = super::saves::open_in(world, &at.join("pack.mcmeta")).ok()??;
        (
            true,
            crate::storage::plain::read_start(mcmeta, META_BYTES).ok(),
        )
    } else if meta.is_file() && is_zip(file) {
        let zip = super::saves::open_in(world, &at).ok()??;
        (false, zip_meta(zip))
    } else {
        return None;
    };
    let name = if folder {
        file.to_owned()
    } else {
        file[..file.len() - 4].to_owned()
    };
    Some(Datapack {
        file: file.to_owned(),
        name,
        description: raw.as_deref().and_then(description),
        on,
        folder,
    })
}

/// The `pack.mcmeta` at the top of the zip in `path`, when it is small.
fn zip_meta(file: fs::File) -> Option<Vec<u8>> {
    let mut archive = zip::ZipArchive::new(file).ok()?;
    let entry = archive.by_name("pack.mcmeta").ok()?;
    if entry.size() > META_BYTES {
        return None;
    }
    let mut bytes = Vec::new();
    entry.take(META_BYTES).read_to_end(&mut bytes).ok()?;
    Some(bytes)
}

/// The description in a `pack.mcmeta`: a string, or the text of a text component
/// or a list of them; formatting codes and hidden characters dropped, spaces joined.
pub fn description(raw: &[u8]) -> Option<String> {
    let value: serde_json::Value = serde_json::from_slice(raw).ok()?;
    let mut text = String::new();
    gather(value.get("pack")?.get("description")?, &mut text, 0);
    let mut shown = String::new();
    let mut chars = text.chars();
    while let Some(c) = chars.next() {
        if c == '§' {
            chars.next();
        } else if super::saves::hidden(c) {
            shown.push(' ');
        } else {
            shown.push(c);
        }
    }
    let joined: String = shown
        .split_whitespace()
        .collect::<Vec<_>>()
        .join(" ")
        .chars()
        .take(DESCRIPTION_CHARS)
        .collect();
    (!joined.is_empty()).then_some(joined)
}

fn gather(value: &serde_json::Value, out: &mut String, depth: usize) {
    if depth > 8 || out.len() > DESCRIPTION_CHARS * 4 {
        return;
    }
    match value {
        serde_json::Value::String(s) => out.push_str(s),
        serde_json::Value::Array(items) => {
            for item in items.iter().take(64) {
                gather(item, out, depth + 1);
            }
        }
        serde_json::Value::Object(map) => {
            if let Some(serde_json::Value::String(s)) = map.get("text") {
                out.push_str(s);
            }
            if let Some(extra) = map.get("extra") {
                gather(extra, out, depth + 1);
            }
        }
        _ => {}
    }
}

/// Turns the pack `file` of the world in `world` on or off: moves it from one
/// folder to the other. Refused when it is not there, is a link or not a pack,
/// or a pack of the same name waits on the other side.
pub fn set(world: &Path, file: &str, on: bool) -> LauncherResult<()> {
    if !valid_file(file) {
        return Err(no_such());
    }
    let (from, to) = if on { (OFF, ON) } else { (ON, OFF) };
    let source: PathBuf = world.join(from).join(file);
    let from_dir = fs::symlink_metadata(world.join(from)).map_err(|_| no_such())?;
    if !from_dir.is_dir() {
        return Err(no_such());
    }
    read(world, from, file, !on).ok_or_else(no_such)?;
    let target_dir = world.join(to);
    match fs::symlink_metadata(&target_dir) {
        Ok(m) if m.is_dir() => {}
        Ok(_) => {
            return Err(LauncherError::invalid_input(
                "The world’s data pack folder isn’t actually a folder.",
            ));
        }
        Err(_) => fs::create_dir(&target_dir)
            .map_err(|e| LauncherError::from_io(&e, "Moving the data pack"))?,
    }
    let target = target_dir.join(file);
    if fs::symlink_metadata(&target).is_ok() {
        return Err(LauncherError::invalid_input(
            "A data pack with this name is already there.",
        ));
    }
    crate::storage::atomic::rename(&source, &target)
        .map_err(|e| LauncherError::from_io(&e, "Moving the data pack"))
}

#[cfg(test)]
#[path = "datapacks_tests.rs"]
mod tests;
