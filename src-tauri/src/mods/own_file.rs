//! Sharing a file the player made: a mod (often made with an AI), a
//! resource pack or a shader pack from an installation, or a world of it as a
//! map, with friends, by a link or with everyone in the catalog.
//!
//! The form starts filled from the file itself, as Fenek does it: the name
//! and description the mod or pack gives itself, and pictures found inside
//! it (its logo, then its items' textures). The player may change the words
//! and pick one of the pictures or their own. The file goes to the catalog in
//! an envelope (`player.json`, the file under `file/`, the icon and up to
//! [`MAX_SHOTS`] screenshots under `gallery/`), which the catalog checks again (services/mods player.rs); a shared file gets a code
//! for friends and links.

use std::io::{Read, Seek, Write};
use std::path::{Path, PathBuf};

use base64::Engine as _;
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use sha2::Digest as _;
use tauri::{AppHandle, Runtime};

use super::{Client, MAX_ANSWER_BYTES, line, our_id, server};
use crate::error::{LauncherError, LauncherResult};

/// The largest file the catalog takes (its `MAX_FILE`).
pub const MAX_FILE: u64 = 64 * 1024 * 1024;
/// The folders a player's own file is shared from, and its kind.
pub const FOLDERS: &[(&str, &str)] = &[
    ("mods", "mod"),
    ("resourcepacks", "resourcepack"),
    ("shaderpacks", "shader"),
];
/// Screenshots a share carries for its page, and one's bytes at most (the
/// catalog's `MAX_SHOTS` and `MAX_SHOT`).
pub const MAX_SHOTS: usize = 6;
pub const MAX_SHOT: usize = 2 * 1024 * 1024;
/// Where a world is shared from.
pub const WORLDS: &str = "saves";
/// Pictures found in a file and offered on the form.
pub const MAX_PICTURES: usize = 4;
/// A picture read from inside a file at most, and its largest side.
const MAX_PICTURE_BYTES: u64 = 512 * 1024;
const MAX_PICTURE_SIDE: u32 = 1024;
/// Entries of a jar or pack looked through for pictures and descriptors.
const MAX_ENTRIES: usize = 50_000;
/// A descriptor read at most.
const MAX_DESCRIPTOR: u64 = 256 * 1024;
const MAX_TITLE: usize = 80;
const MAX_SUMMARY: usize = 300;
/// A small picture is sent this large at least, its pixels kept sharp.
const ICON_SIDE: u32 = 128;
/// Descriptions mod templates ship with: they say nothing about the mod.
const TEMPLATE_WORDS: &[&str] = &[
    "this is an example description",
    "example mod",
    "description of your mod",
    "your mod description",
    "a mod template",
    "mod description here",
];

/// What the form starts with.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Draft {
    pub kind: String,
    pub file_name: String,
    pub size: u64,
    pub title: String,
    pub summary: String,
    /// `data:` addresses of PNG pictures found in the file, the best first.
    pub pictures: Vec<String>,
    /// A world's files that stay out of the map because the catalog refuses
    /// them (an archive, such as a zipped data pack, or code).
    pub left_out: Vec<String>,
}

/// The world a path names: `saves/<folder>`; none for any other path.
pub fn world_of(path: &str) -> Option<&str> {
    path.strip_prefix(WORLDS)?.strip_prefix('/')
}

/// A unique temporary envelope file that deletes itself on drop so concurrent
/// shares never collide and errors never leave partial files behind.
pub struct PartFile(PathBuf);

impl PartFile {
    pub fn unique(dir: &Path) -> Self {
        Self(dir.join(format!("share-file-{}.part", uuid::Uuid::new_v4())))
    }

    pub fn path(&self) -> &Path {
        &self.0
    }
}

impl Drop for PartFile {
    fn drop(&mut self) {
        let _ = std::fs::remove_file(&self.0);
    }
}

/// A file of the installation as the player names it: `<folder>/<name>`, a
/// plain name in one of [`FOLDERS`], opened once without following any link
/// along the path, as a regular file within the size limit.
pub fn resolve(
    game_dir: &Path,
    path: &str,
) -> LauncherResult<(std::fs::File, &'static str, String)> {
    let refused = || LauncherError::invalid_input("This file can’t be shared.");
    let (folder, name) = path.split_once('/').ok_or_else(refused)?;
    let kind = FOLDERS
        .iter()
        .find(|(f, _)| *f == folder)
        .map(|(_, k)| *k)
        .ok_or_else(refused)?;
    let wanted = if kind == "mod" { ".jar" } else { ".zip" };
    let plain = !name.is_empty()
        && name.len() <= 255
        && !name.starts_with('.')
        && !name.contains(['/', '\\', '\0'])
        && name != ".."
        && name.to_ascii_lowercase().ends_with(wanted);
    if !plain {
        return Err(refused());
    }
    let relative = Path::new(folder).join(name);
    // Walk every component without following links and refuse non-regular files.
    let file = crate::storage::plain::open(game_dir, &relative)
        .map_err(|_| refused())?
        .ok_or_else(refused)?;
    let meta = file.metadata().map_err(|_| refused())?;
    if !meta.is_file() {
        return Err(refused());
    }
    if meta.len() > MAX_FILE {
        return Err(LauncherError::invalid_input(
            "This file is larger than 64 MB and can’t be shared.",
        ));
    }
    if meta.len() == 0 {
        return Err(refused());
    }
    Ok((file, kind, name.to_owned()))
}

/// The name the file is sent under: the catalog takes letters, digits and
/// `- _ . +` only.
pub fn upload_name(name: &str, kind: &str) -> String {
    let wanted = if kind == "mod" { ".jar" } else { ".zip" };
    let stem = &name[..name.len().saturating_sub(wanted.len())];
    let mut out: String = stem
        .chars()
        .map(|c| {
            if c.is_ascii_alphanumeric() || matches!(c, '-' | '_' | '.' | '+') {
                c
            } else {
                '-'
            }
        })
        .collect();
    out = out.trim_start_matches('.').chars().take(90).collect();
    if out.chars().all(|c| !c.is_ascii_alphanumeric()) {
        out = "file".to_owned();
    }
    format!("{out}{wanted}")
}

fn clean(text: &str, max: usize) -> String {
    let one: String = text
        .chars()
        .map(|c| if c.is_control() { ' ' } else { c })
        .collect();
    one.split_whitespace()
        .collect::<Vec<_>>()
        .join(" ")
        .chars()
        .take(max)
        .collect()
}

fn template_text(text: &str) -> bool {
    let lower = text.to_lowercase();
    TEMPLATE_WORDS.iter().any(|w| lower.contains(w))
}

fn entry_bytes<R: Read + Seek>(
    zip: &mut zip::ZipArchive<R>,
    name: &str,
    max: u64,
) -> Option<Vec<u8>> {
    let entry = zip.by_name(name).ok()?;
    if entry.is_dir() || entry.size() > max {
        return None;
    }
    let mut bytes = Vec::new();
    entry.take(max + 1).read_to_end(&mut bytes).ok()?;
    (bytes.len() as u64 <= max).then_some(bytes)
}

/// The side of a PNG, read from its header without decoding it.
fn png_side(bytes: &[u8]) -> Option<(u32, u32)> {
    if bytes.len() < 24 || !bytes.starts_with(b"\x89PNG\r\n\x1a\n") || &bytes[12..16] != b"IHDR" {
        return None;
    }
    let w = u32::from_be_bytes(bytes[16..20].try_into().ok()?);
    let h = u32::from_be_bytes(bytes[20..24].try_into().ok()?);
    Some((w, h))
}

fn good_picture(bytes: &[u8], item: bool) -> bool {
    match png_side(bytes) {
        Some((w, h)) if item => w == h && (16..=64).contains(&w),
        Some((w, h)) => w > 0 && h > 0 && w <= MAX_PICTURE_SIDE && h <= MAX_PICTURE_SIDE,
        None => false,
    }
}

/// What a mod's descriptor says: its name, description and logo.
#[derive(Debug, Default, PartialEq, Eq)]
struct Described {
    name: Option<String>,
    description: Option<String>,
    logo: Option<String>,
    id: Option<String>,
}

fn from_json(text: &[u8]) -> Described {
    let Ok(value) = serde_json::from_slice::<Value>(text) else {
        return Described::default();
    };
    // Quilt keeps it under quilt_loader.metadata.
    let quilt = &value["quilt_loader"];
    let meta = if quilt.is_object() {
        &quilt["metadata"]
    } else {
        &value
    };
    let logo = match &meta["icon"] {
        Value::String(s) => Some(s.clone()),
        // A map of sizes: the largest.
        Value::Object(sizes) => sizes
            .iter()
            .filter_map(|(k, v)| Some((k.parse::<u32>().ok()?, v.as_str()?)))
            .max_by_key(|(k, _)| *k)
            .map(|(_, v)| v.to_owned()),
        _ => None,
    };
    let id = if quilt.is_object() {
        &quilt["id"]
    } else {
        &value["id"]
    };
    Described {
        name: meta["name"].as_str().map(str::to_owned),
        description: meta["description"].as_str().map(str::to_owned),
        logo,
        id: id.as_str().map(str::to_owned),
    }
}

/// `key = "value"`, `key='value'` or `key = '''value'''` of the first
/// `[[mods]]` of a Forge or NeoForge `mods.toml`, without a TOML reader: the
/// few keys a form needs.
fn from_toml(text: &[u8]) -> Described {
    let text = String::from_utf8_lossy(text);
    let mut out = Described::default();
    let mut in_mods = false;
    let mut lines = text.lines();
    while let Some(raw) = lines.next() {
        let trimmed = raw.trim();
        if trimmed.starts_with('[') {
            if in_mods && trimmed.starts_with("[[") {
                break;
            }
            in_mods = trimmed == "[[mods]]";
            // logoFile sits at the top in some mods.
            continue;
        }
        let Some((key, value)) = trimmed.split_once('=') else {
            continue;
        };
        let key = key.trim();
        let value = value.trim();
        let read = |first: &str, lines: &mut std::str::Lines<'_>| -> Option<String> {
            for quote in ["'''", "\"\"\""] {
                if let Some(rest) = first.strip_prefix(quote) {
                    if let Some(end) = rest.find(quote) {
                        return Some(rest[..end].to_owned());
                    }
                    let mut all = rest.to_owned();
                    for next in lines.by_ref().take(200) {
                        if let Some(end) = next.find(quote) {
                            all.push('\n');
                            all.push_str(&next[..end]);
                            return Some(all);
                        }
                        all.push('\n');
                        all.push_str(next);
                    }
                    return None;
                }
            }
            let quote = first.chars().next().filter(|c| *c == '"' || *c == '\'')?;
            let rest = &first[1..];
            rest.find(quote).map(|end| rest[..end].to_owned())
        };
        match key {
            "logoFile" if out.logo.is_none() => out.logo = read(value, &mut lines),
            "modId" if in_mods && out.id.is_none() => out.id = read(value, &mut lines),
            "displayName" if in_mods && out.name.is_none() => out.name = read(value, &mut lines),
            "description" if in_mods && out.description.is_none() => {
                out.description = read(value, &mut lines);
            }
            _ => {}
        }
    }
    out
}

/// What `pack.mcmeta` says a pack is: its description as plain text.
fn pack_description(text: &[u8]) -> Option<String> {
    let value: Value = serde_json::from_slice(text).ok()?;
    fn flat(v: &Value, out: &mut String, depth: u8) {
        if depth > 8 || out.len() > 1000 {
            return;
        }
        match v {
            Value::String(s) => out.push_str(s),
            Value::Array(list) => list.iter().for_each(|x| flat(x, out, depth + 1)),
            Value::Object(map) => {
                if let Some(t) = map.get("text") {
                    flat(t, out, depth + 1);
                }
                if let Some(extra) = map.get("extra") {
                    flat(extra, out, depth + 1);
                }
            }
            _ => {}
        }
    }
    let mut out = String::new();
    flat(&value["pack"]["description"], &mut out, 0);
    // Formatting codes (§a) are not words.
    let mut plain = String::new();
    let mut skip = false;
    for c in out.chars() {
        if skip {
            skip = false;
        } else if c == '§' {
            skip = true;
        } else {
            plain.push(c);
        }
    }
    Some(plain)
}

fn title_of_file(name: &str) -> String {
    let stem = name
        .rsplit_once('.')
        .map_or(name, |(stem, _)| stem)
        .replace(['-', '_'], " ");
    // Without a version number at the end.
    let words: Vec<&str> = stem
        .split_whitespace()
        .take_while(|w| !w.starts_with(|c: char| c.is_ascii_digit() || c == 'v'))
        .collect();
    let title = if words.is_empty() {
        stem.trim().to_owned()
    } else {
        words.join(" ")
    };
    clean(&title, MAX_TITLE)
}

fn data_url(bytes: &[u8]) -> String {
    format!(
        "data:image/png;base64,{}",
        base64::engine::general_purpose::STANDARD.encode(bytes)
    )
}

/// Reads the form's start from an already-opened file (blocking).
pub fn draft(mut file: std::fs::File, kind: &str, name: &str) -> LauncherResult<Draft> {
    let size = file
        .metadata()
        .map_err(|_| LauncherError::invalid_input("This file can’t be shared."))?
        .len();
    let mut draft = Draft {
        kind: kind.to_owned(),
        file_name: name.to_owned(),
        size,
        title: title_of_file(name),
        ..Draft::default()
    };
    if file.rewind().is_err() {
        return Ok(draft);
    }
    let Ok(mut zip) = zip::ZipArchive::new(std::io::BufReader::new(file)) else {
        return Ok(draft);
    };
    let names: Vec<String> = zip
        .file_names()
        .take(MAX_ENTRIES)
        .filter_map(|n| n.ok().map(|n| n.into_owned()))
        .collect();
    let mut pictures: Vec<Vec<u8>> = Vec::new();
    if kind == "mod" {
        let described = ["fabric.mod.json", "quilt.mod.json"]
            .iter()
            .find_map(|n| entry_bytes(&mut zip, n, MAX_DESCRIPTOR).map(|b| from_json(&b)))
            .or_else(|| {
                ["META-INF/neoforge.mods.toml", "META-INF/mods.toml"]
                    .iter()
                    .find_map(|n| entry_bytes(&mut zip, n, MAX_DESCRIPTOR).map(|b| from_toml(&b)))
            })
            .unwrap_or_default();
        if let Some(n) = described
            .name
            .as_deref()
            .map(|n| clean(n, MAX_TITLE))
            .filter(|n| n.chars().filter(|c| c.is_alphanumeric()).count() >= 2 && !template_text(n))
        {
            draft.title = n;
        }
        if let Some(d) = described
            .description
            .as_deref()
            .map(|d| clean(d, MAX_SUMMARY))
            .filter(|d| !d.is_empty() && !template_text(d))
        {
            draft.summary = d;
        }
        if let Some(logo) = described.logo.as_deref().map(|l| l.trim_start_matches('/'))
            && let Some(bytes) = entry_bytes(&mut zip, logo, MAX_PICTURE_BYTES)
            && good_picture(&bytes, false)
        {
            pictures.push(bytes);
        }
        // The items' pictures: the mod's own first.
        let own = described.id.unwrap_or_default();
        let mut items: Vec<&String> = names
            .iter()
            .filter(|n| {
                n.starts_with("assets/")
                    && n.ends_with(".png")
                    && (n.contains("/textures/item/") || n.contains("/textures/items/"))
            })
            .collect();
        items.sort_by_key(|n| {
            (
                !n.starts_with(&format!("assets/{own}/")),
                n.len(),
                n.to_owned(),
            )
        });
        for item in items {
            if pictures.len() >= MAX_PICTURES {
                break;
            }
            if let Some(bytes) = entry_bytes(&mut zip, item, MAX_PICTURE_BYTES)
                && good_picture(&bytes, true)
                && !pictures.contains(&bytes)
            {
                pictures.push(bytes);
            }
        }
    } else {
        if let Some(d) = entry_bytes(&mut zip, "pack.mcmeta", MAX_DESCRIPTOR)
            .and_then(|b| pack_description(&b))
            .map(|d| clean(&d, MAX_SUMMARY))
            .filter(|d| !d.is_empty())
        {
            draft.summary = d;
        }
        if let Some(bytes) = entry_bytes(&mut zip, "pack.png", MAX_PICTURE_BYTES)
            && good_picture(&bytes, false)
        {
            pictures.push(bytes);
        }
    }
    draft.pictures = pictures
        .iter()
        .take(MAX_PICTURES)
        .map(|b| data_url(b))
        .collect();
    Ok(draft)
}

/// What the player chose on the form.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct ShareForm {
    pub title: String,
    #[serde(default)]
    pub summary: String,
    /// friends, link or all.
    pub who: String,
    /// The picture: a `data:` address of a PNG, JPEG or WebP picture.
    #[serde(default)]
    pub picture: Option<String>,
    /// Screenshots for its page, the first its cover: `data:` addresses of
    /// PNG, JPEG or WebP pictures.
    #[serde(default)]
    pub shots: Vec<String>,
}

/// Where a screenshot of the form comes from: `screenshot:<file>` names one
/// of the installation's own screenshots, made again here at [`SHOT_WIDTH`]
/// pixels wide (only its pixels leave); anything else is a picture the player
/// picked, as a `data:` address.
pub const FROM_GAME: &str = "screenshot:";
/// The width an installation's screenshot is sent at, and a narrower one when
/// that is still too large.
const SHOT_WIDTH: u32 = 1280;
const SHOT_NARROW: u32 = 854;

/// The screenshots as sent: each a PNG, JPEG or WebP picture of at most
/// [`MAX_SHOT`] bytes, with the file extension it goes under; the catalog
/// decodes them. The installation's own screenshots are read from `root`'s
/// installation `id` (blocking).
pub fn shots_bytes_of(
    root: &crate::storage::paths::DataRoot,
    id: crate::storage::paths::InstanceId,
    shots: &[String],
) -> LauncherResult<Vec<(Vec<u8>, &'static str)>> {
    if shots.len() > MAX_SHOTS {
        return Err(LauncherError::invalid_input(
            "Choose at most 6 screenshots.",
        ));
    }
    shots
        .iter()
        .map(|shot| match shot.strip_prefix(FROM_GAME) {
            Some(file) => game_shot(root, id, file),
            None => shots_bytes(std::slice::from_ref(shot)).map(|mut one| one.remove(0)),
        })
        .collect()
}

/// One of the installation's screenshots, made again smaller as a plain PNG.
fn game_shot(
    root: &crate::storage::paths::DataRoot,
    id: crate::storage::paths::InstanceId,
    file: &str,
) -> LauncherResult<(Vec<u8>, &'static str)> {
    for width in [SHOT_WIDTH, SHOT_NARROW] {
        let opened = crate::gallery::resolve(root, id, file)?.file;
        let png = crate::gallery::make_thumbnail(opened, width)?;
        if png.len() <= MAX_SHOT {
            return Ok((png, "png"));
        }
    }
    Err(LauncherError::invalid_input(
        "This screenshot is too large. Choose a smaller one.",
    ))
}

/// The pictures the player picked, as sent: each a PNG, JPEG or WebP picture
/// of at most [`MAX_SHOT`] bytes, with the file extension it goes under.
pub fn shots_bytes(shots: &[String]) -> LauncherResult<Vec<(Vec<u8>, &'static str)>> {
    let bad = || LauncherError::invalid_input("A screenshot must be a PNG, JPEG or WebP picture.");
    if shots.len() > MAX_SHOTS {
        return Err(LauncherError::invalid_input(
            "Choose at most 6 screenshots.",
        ));
    }
    shots
        .iter()
        .map(|url| {
            let (_, encoded) = url.split_once(";base64,").ok_or_else(bad)?;
            if encoded.len() > MAX_SHOT / 3 * 4 + 4 {
                return Err(LauncherError::invalid_input(
                    "This screenshot is too large. Choose a smaller one.",
                ));
            }
            let bytes = base64::engine::general_purpose::STANDARD
                .decode(encoded)
                .map_err(|_| bad())?;
            let ext = if bytes.starts_with(b"\x89PNG\r\n\x1a\n") {
                "png"
            } else if bytes.starts_with(&[0xFF, 0xD8, 0xFF]) {
                "jpg"
            } else if bytes.len() > 12 && &bytes[..4] == b"RIFF" && &bytes[8..12] == b"WEBP" {
                "webp"
            } else {
                return Err(bad());
            };
            if bytes.len() > MAX_SHOT {
                return Err(bad());
            }
            Ok((bytes, ext))
        })
        .collect()
}

/// The picture as sent: checked, and a small PNG made larger with its
/// pixels kept sharp, so the catalog's thumbnail is not blurred.
pub fn picture_bytes(data_url: &str) -> LauncherResult<(Vec<u8>, &'static str)> {
    let bad = || LauncherError::invalid_input("The picture must be a PNG, JPEG or WebP picture.");
    let (_, encoded) = data_url.split_once(";base64,").ok_or_else(bad)?;
    if encoded.len() > 1024 * 1024 {
        return Err(bad());
    }
    let bytes = base64::engine::general_purpose::STANDARD
        .decode(encoded)
        .map_err(|_| bad())?;
    let bytes = match png_side(&bytes) {
        Some((w, h)) if w == h && w > 0 && w < ICON_SIDE => sharp_larger(&bytes).unwrap_or(bytes),
        _ => bytes,
    };
    let name = super::publish::icon_name(&bytes)?;
    Ok((bytes, name))
}

/// A small square PNG made [`ICON_SIDE`] or a little larger by repeating
/// each pixel; `None` when it does not decode.
fn sharp_larger(bytes: &[u8]) -> Option<Vec<u8>> {
    let mut decoder = png::Decoder::new(std::io::Cursor::new(bytes));
    decoder.set_transformations(png::Transformations::EXPAND | png::Transformations::STRIP_16);
    let mut reader = decoder.read_info().ok()?;
    let (w, h) = (reader.info().width, reader.info().height);
    if w != h || w == 0 || w > 64 {
        return None;
    }
    let mut buf = vec![0; reader.output_buffer_size()?];
    let info = reader.next_frame(&mut buf).ok()?;
    let rgba: Vec<u8> = match info.color_type {
        png::ColorType::Rgba => buf[..info.buffer_size()].to_vec(),
        png::ColorType::Rgb => buf[..info.buffer_size()]
            .chunks(3)
            .flat_map(|p| [p[0], p[1], p[2], 255])
            .collect(),
        png::ColorType::GrayscaleAlpha => buf[..info.buffer_size()]
            .chunks(2)
            .flat_map(|p| [p[0], p[0], p[0], p[1]])
            .collect(),
        png::ColorType::Grayscale => buf[..info.buffer_size()]
            .iter()
            .flat_map(|g| [*g, *g, *g, 255])
            .collect(),
        png::ColorType::Indexed => return None,
    };
    let factor = ICON_SIDE.div_ceil(w);
    let side = w * factor;
    let mut out = Vec::with_capacity((side * side * 4) as usize);
    for y in 0..side {
        let row = (y / factor) * w;
        for x in 0..side {
            let i = ((row + x / factor) * 4) as usize;
            out.extend_from_slice(&rgba[i..i + 4]);
        }
    }
    let mut encoded = Vec::new();
    {
        let mut encoder = png::Encoder::new(&mut encoded, side, side);
        encoder.set_color(png::ColorType::Rgba);
        encoder.set_depth(png::BitDepth::Eight);
        let mut writer = encoder.write_header().ok()?;
        writer.write_image_data(&out).ok()?;
    }
    Some(encoded)
}

/// Checks the form as the catalog does, and makes `player.json`.
pub fn meta(
    form: &ShareForm,
    kind: &str,
    game: &str,
    loader: Option<&str>,
) -> LauncherResult<Value> {
    let title = clean(&form.title, MAX_TITLE + 1);
    if title.chars().filter(|c| c.is_alphanumeric()).count() < 2
        || title.chars().count() > MAX_TITLE
    {
        return Err(LauncherError::invalid_input(
            "Give it a name between 2 and 80 characters long.",
        ));
    }
    let summary = clean(&form.summary, MAX_SUMMARY + 1);
    if summary.chars().count() > MAX_SUMMARY {
        return Err(LauncherError::invalid_input("The description is too long."));
    }
    if !matches!(form.who.as_str(), "friends" | "link" | "all") {
        return Err(LauncherError::invalid_input("Choose who gets it."));
    }
    Ok(json!({
        "kind": kind, "title": title, "summary": summary,
        // When it was shared: a new share of the same file is a new version.
        "version": chrono::Utc::now().format("%Y.%m.%d-%H%M%S").to_string(),
        "who": form.who, "game": game, "loader": loader,
    }))
}

/// Writes the envelope the catalog takes from an already-opened file (blocking), and gives
/// the SHA-256 of the file as it went in.
pub fn envelope(
    out: &Path,
    mut source: std::fs::File,
    upload_name: &str,
    meta: &Value,
    icon: Option<(&[u8], &str)>,
    shots: &[(Vec<u8>, &str)],
) -> LauncherResult<String> {
    let failed =
        |_: std::io::Error| LauncherError::internal("Couldn’t prepare the file for sharing.");
    let zip_failed = |_: zip::result::ZipError| {
        LauncherError::internal("Couldn’t prepare the file for sharing.")
    };
    let mut zip = zip::ZipWriter::new(std::fs::File::create(out).map_err(failed)?);
    let stored =
        zip::write::SimpleFileOptions::default().compression_method(zip::CompressionMethod::Stored);
    zip.start_file("player.json", stored).map_err(zip_failed)?;
    zip.write_all(meta.to_string().as_bytes()).map_err(failed)?;
    if let Some((bytes, name)) = icon {
        zip.start_file(name, stored).map_err(zip_failed)?;
        zip.write_all(bytes).map_err(failed)?;
    }
    for (i, (bytes, ext)) in shots.iter().take(MAX_SHOTS).enumerate() {
        zip.start_file(format!("gallery/{}.{ext}", i + 1), stored)
            .map_err(zip_failed)?;
        zip.write_all(bytes).map_err(failed)?;
    }
    zip.start_file(format!("file/{upload_name}"), stored)
        .map_err(zip_failed)?;
    source.rewind().map_err(failed)?;
    let mut hash = sha2::Sha256::new();
    let mut buffer = vec![0u8; 256 * 1024];
    let mut copied = 0u64;
    let mut source = source.take(MAX_FILE + 1);
    loop {
        let read = source.read(&mut buffer).map_err(failed)?;
        if read == 0 {
            break;
        }
        copied += read as u64;
        hash.update(&buffer[..read]);
        zip.write_all(&buffer[..read]).map_err(failed)?;
    }
    if copied > MAX_FILE {
        return Err(LauncherError::invalid_input(
            "This file is larger than 64 MB and can’t be shared.",
        ));
    }
    zip.finish().map_err(zip_failed)?;
    Ok(hex::encode(hash.finalize()))
}

/// The installation a file is shared from.
pub struct For {
    /// Its own folder, where the envelope is made.
    pub dir: PathBuf,
    pub game_dir: PathBuf,
    pub game: String,
    pub loader: Option<&'static str>,
}

/// Shares a file of the installation under the name and picture it gives itself, with no
/// form: a pack's own mods, and those a world with friends lacks. Its title and the answer;
/// no answer when the file is no longer the one meant by `sha256`, and nothing was sent.
pub async fn share_as_is<R: Runtime>(
    app: &AppHandle<R>,
    client: &Client,
    from: &For,
    path: &str,
    who: &str,
    sha256: Option<&str>,
    still_wanted: &(dyn Fn() -> bool + Send + Sync),
) -> LauncherResult<(String, Option<Uploaded>)> {
    let (file, kind, name) = resolve(&from.game_dir, path)?;
    let draft = {
        let name = name.clone();
        tauri::async_runtime::spawn_blocking(move || draft(file, kind, &name))
            .await
            .map_err(|_| LauncherError::internal("Couldn’t read the file."))??
    };
    let title = title_as_is(draft.title, &name);
    let form = ShareForm {
        title: title.clone(),
        summary: draft.summary,
        who: who.to_owned(),
        picture: draft.pictures.into_iter().next(),
        shots: Vec::new(),
    };
    let meta = meta(&form, kind, &from.game, from.loader)?;
    let picture = form.picture.as_deref().and_then(|p| picture_bytes(p).ok());
    let (file, _, _) = resolve(&from.game_dir, path)?;
    let part = PartFile::unique(&from.dir);
    let went_in = {
        let out = part.path().to_path_buf();
        let upload = upload_name(&name, kind);
        tauri::async_runtime::spawn_blocking(move || {
            envelope(
                &out,
                file,
                &upload,
                &meta,
                picture.as_ref().map(|(b, n)| (b.as_slice(), *n)),
                &[],
            )
        })
        .await
        .map_err(|_| LauncherError::internal("Couldn’t prepare the file."))??
    };
    if sha256.is_some_and(|meant| !meant.eq_ignore_ascii_case(&went_in)) {
        return Ok((title, None));
    }
    // Reading it took a while: the player may have signed in as somebody else meanwhile.
    if !still_wanted() {
        return Err(LauncherError::new(
            crate::error::ErrorCode::OperationCancelled,
            "The world change was interrupted.",
        ));
    }
    // Friends get it by the room or the pack it goes with: no code of its own.
    let uploaded = client.upload_own_file(app, part.path()).await?;
    Ok((title, Some(uploaded)))
}

/// The title a file shared as is goes by: its own, else its file name, which keeps its
/// extension where the name alone is too short for the catalog (`a.jar`). Cut to the
/// catalog's longest.
fn title_as_is(own: String, file: &str) -> String {
    let fit = |text: &str| {
        text.chars()
            .take(MAX_TITLE)
            .collect::<String>()
            .trim()
            .to_owned()
    };
    let named = |text: &str| fit(text).chars().filter(|c| c.is_alphanumeric()).count() >= 2;
    if named(&own) {
        return fit(&own);
    }
    let stem = match file.len().checked_sub(4) {
        Some(at) if file.is_char_boundary(at) && file[at..].eq_ignore_ascii_case(".jar") => {
            &file[..at]
        }
        _ => file,
    };
    fit(if named(stem) { stem } else { file })
}

/// What the catalog answered an upload of an own file, before any code is made for it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Uploaded {
    /// Taken as a new version of the player's own project.
    New {
        project_id: String,
        version_id: String,
        checking: bool,
    },
    /// In the catalog already, or refused.
    Answered(Shared),
}

/// What the catalog answered.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase", tag = "outcome")]
pub enum Shared {
    /// Shared: friends install it by its code; `checking` while the catalog
    /// still checks it.
    Shared {
        project_id: String,
        version_id: String,
        code: String,
        checking: bool,
    },
    /// The catalog has this very file: friends get it from there.
    InCatalog {
        project_id: String,
        slug: String,
        title: String,
    },
    /// Refused: `code` says why (`template_id`, `taken_id`, `not_allowed`,
    /// `not_a_mod`, `not_a_pack`, `wrong_loader`, `refused_by_scanner`,
    /// `too_big`, `words`, `not_a_world`, `players_data`, `bad_shot`), `paths` what it names (a mod ID, a slug, paths).
    Refused { code: String, paths: Vec<String> },
}

/// The refusals the form explains in Fenek's words.
const REFUSALS: &[&str] = &[
    "template_id",
    "taken_id",
    "not_allowed",
    "not_a_mod",
    "not_a_pack",
    "wrong_loader",
    "refused_by_scanner",
    "too_big",
    "words",
    "not_a_world",
    "players_data",
    "bad_shot",
];

fn refused(status: u16, value: &Value) -> Option<Shared> {
    let code = value["error"].as_str()?;
    (matches!(status, 400 | 413 | 422) && REFUSALS.contains(&code)).then(|| Shared::Refused {
        code: code.to_owned(),
        paths: value["paths"]
            .as_array()
            .into_iter()
            .flatten()
            .take(20)
            .filter_map(Value::as_str)
            .map(|p| line(p, 200))
            .collect(),
    })
}

impl Client {
    /// Sends an envelope; on success asks for the version's code.
    pub async fn share_own_file<R: Runtime>(
        &self,
        app: &AppHandle<R>,
        envelope: &Path,
    ) -> LauncherResult<Shared> {
        match self.upload_own_file(app, envelope).await? {
            Uploaded::New {
                project_id,
                version_id,
                checking,
            } => {
                let share = self.share(app, &version_id, None).await?;
                Ok(Shared::Shared {
                    project_id,
                    version_id,
                    code: share.code,
                    checking,
                })
            }
            Uploaded::Answered(shared) => Ok(shared),
        }
    }

    /// Uploads a player's own file without making a code for it: what passes a mod to a
    /// room's friends or along with a pack, who get it by the room or the pack.
    pub async fn upload_own_file<R: Runtime>(
        &self,
        app: &AppHandle<R>,
        envelope: &Path,
    ) -> LauncherResult<Uploaded> {
        let bytes = {
            let path = envelope.to_path_buf();
            tauri::async_runtime::spawn_blocking(move || std::fs::read(path))
                .await
                .map_err(|_| server())?
                .map_err(|_| LauncherError::internal("Couldn’t read the file."))?
        };
        let token = self.token(app).await?;
        let (status, value) = Self::answer(
            self.http
                .post(Self::url("/v1/files"))
                .bearer_auth(token)
                .header(reqwest::header::CONTENT_TYPE, "application/zip")
                .timeout(std::time::Duration::from_secs(600))
                .body(bytes),
            MAX_ANSWER_BYTES,
        )
        .await?;
        if status == 200
            && let Some(p) = value["inCatalog"].as_object()
        {
            let id = p.get("id").and_then(Value::as_str).filter(|i| our_id(i));
            return Ok(Uploaded::Answered(Shared::InCatalog {
                project_id: id.ok_or_else(server)?.to_owned(),
                slug: line(
                    p.get("slug").and_then(Value::as_str).unwrap_or_default(),
                    100,
                ),
                title: line(
                    p.get("title").and_then(Value::as_str).unwrap_or_default(),
                    200,
                ),
            }));
        }
        if status == 201 {
            let project = value["project"]["id"]
                .as_str()
                .filter(|i| our_id(i))
                .ok_or_else(server)?
                .to_owned();
            let version = value["version"]
                .as_str()
                .filter(|v| our_id(v))
                .ok_or_else(server)?
                .to_owned();
            let checking = value["checking"].as_bool().unwrap_or(false);
            return Ok(Uploaded::New {
                project_id: project,
                version_id: version,
                checking,
            });
        }
        if let Some(refused) = refused(status, &value) {
            return Ok(Uploaded::Answered(refused));
        }
        Err(super::publish_problem(status, &value))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_file_shared_as_is_always_has_a_title_the_catalog_takes() {
        let title = |own: &str, file: &str| title_as_is(own.to_owned(), file);
        assert_eq!(title("Better Trees", "trees.jar"), "Better Trees");
        assert_eq!(title("", "BetterTrees.JAR"), "BetterTrees");
        assert_eq!(title("x", "a.jar"), "a.jar");
        assert_eq!(title("", "+.jar"), "+.jar");
        assert_eq!(title("", "é.jar"), "é.jar");
        assert_eq!(title("", "ab"), "ab");
        let long = format!("{}.jar", "a".repeat(120));
        assert_eq!(title("", &long).chars().count(), MAX_TITLE);
        assert_eq!(title(&"b".repeat(120), "x.jar").chars().count(), MAX_TITLE);
        for file in ["a.jar", "+.jar", "Q.JAR", "é.jar", "ab", long.as_str()] {
            let form = ShareForm {
                title: title("", file),
                summary: String::new(),
                who: "friends".into(),
                picture: None,
                shots: Vec::new(),
            };
            assert!(
                meta(&form, "mod", "1.21.1", Some("fabric")).is_ok(),
                "{file}"
            );
        }
    }

    fn zip_of(entries: &[(&str, &[u8])]) -> tempfile::NamedTempFile {
        let file = tempfile::NamedTempFile::new().unwrap();
        let mut zip = zip::ZipWriter::new(file.reopen().unwrap());
        for (name, bytes) in entries {
            zip.start_file(*name, zip::write::SimpleFileOptions::default())
                .unwrap();
            zip.write_all(bytes).unwrap();
        }
        zip.finish().unwrap();
        file
    }

    fn png(side: u32) -> Vec<u8> {
        let mut out = Vec::new();
        {
            let mut e = png::Encoder::new(&mut out, side, side);
            e.set_color(png::ColorType::Rgba);
            e.set_depth(png::BitDepth::Eight);
            let mut w = e.write_header().unwrap();
            w.write_image_data(&vec![200; (side * side * 4) as usize])
                .unwrap();
        }
        out
    }

    #[test]
    fn the_envelope_tells_which_file_went_in() {
        let dir = tempfile::tempdir().unwrap();
        let (jar, out) = (dir.path().join("a.jar"), dir.path().join("out.zip"));
        std::fs::write(&jar, vec![7u8; 300_000]).unwrap();
        let mut file = std::fs::File::open(&jar).unwrap();
        // Read before, as the draft does: the whole file still goes in.
        file.read_exact(&mut [0u8; 10]).unwrap();
        let hash = envelope(&out, file, "a.jar", &json!({}), None, &[]).unwrap();
        assert_eq!(hash, hex::encode(sha2::Sha256::digest(vec![7u8; 300_000])));
        let mut zip = zip::ZipArchive::new(std::fs::File::open(&out).unwrap()).unwrap();
        let mut sent = Vec::new();
        zip.by_name("file/a.jar")
            .unwrap()
            .read_to_end(&mut sent)
            .unwrap();
        assert_eq!(sent, vec![7u8; 300_000]);
    }

    #[test]
    fn only_a_plain_file_of_a_shared_folder_is_taken() {
        let dir = tempfile::tempdir().unwrap();
        std::fs::create_dir_all(dir.path().join("mods")).unwrap();
        std::fs::create_dir_all(dir.path().join("config")).unwrap();
        std::fs::write(dir.path().join("mods/fire.jar"), b"x").unwrap();
        std::fs::write(dir.path().join("mods/empty.jar"), b"").unwrap();
        std::fs::write(dir.path().join("config/a.jar"), b"x").unwrap();
        let (_, kind, name) = resolve(dir.path(), "mods/fire.jar").unwrap();
        assert_eq!((kind, name.as_str()), ("mod", "fire.jar"));
        for bad in [
            "config/a.jar",
            "mods/empty.jar",
            "mods/missing.jar",
            "mods/../config/a.jar",
            "mods/fire.zip",
            "mods",
            "mods/",
            "mods/.jar",
            "resourcepacks/fire.jar",
        ] {
            assert!(resolve(dir.path(), bad).is_err(), "{bad}");
        }
        #[cfg(unix)]
        {
            std::os::unix::fs::symlink(
                dir.path().join("config/a.jar"),
                dir.path().join("mods/link.jar"),
            )
            .unwrap();
            assert!(resolve(dir.path(), "mods/link.jar").is_err());

            // A symlinked parent folder (e.g. resourcepacks -> outside) must also be refused.
            let outside = tempfile::tempdir().unwrap();
            std::fs::write(outside.path().join("secret.zip"), b"secret").unwrap();
            std::os::unix::fs::symlink(outside.path(), dir.path().join("resourcepacks")).unwrap();
            assert!(resolve(dir.path(), "resourcepacks/secret.zip").is_err());
        }
    }

    #[test]
    fn part_file_is_unique_and_removed_on_drop_even_after_error() {
        let dir = tempfile::tempdir().unwrap();
        let a = PartFile::unique(dir.path());
        let b = PartFile::unique(dir.path());
        assert_ne!(a.path(), b.path());
        let path_a = a.path().to_path_buf();
        std::fs::write(&path_a, b"partial").unwrap();
        assert!(path_a.exists());
        drop(a);
        assert!(!path_a.exists());
    }

    #[test]
    fn names_are_sent_in_the_catalogs_letters() {
        assert_eq!(
            upload_name("Fire Swords 1.0.jar", "mod"),
            "Fire-Swords-1.0.jar"
        );
        assert_eq!(upload_name("Мечи.zip", "resourcepack"), "file.zip");
        assert_eq!(upload_name("....jar", "mod"), "file.jar");
        assert_eq!(upload_name("..x.jar", "mod"), "x.jar");
    }

    #[test]
    fn a_mods_name_words_and_pictures_come_from_its_jar() {
        let logo = png(128);
        let sword = png(16);
        let other = png(32);
        let jar = zip_of(&[
            (
                "fabric.mod.json",
                br#"{"id":"fire_swords","name":"Fire Swords","description":"Five swords that set mobs on fire.","icon":"assets/fire_swords/icon.png"}"#,
            ),
            ("assets/fire_swords/icon.png", &logo),
            ("assets/fire_swords/textures/item/ice_sword.png", &other),
            ("assets/fire_swords/textures/item/fire_sword.png", &sword),
            ("assets/fire_swords/textures/block/x.png", &png(16)),
        ]);
        let d = draft(
            std::fs::File::open(jar.path()).unwrap(),
            "mod",
            "fire-swords-1.0.jar",
        )
        .unwrap();
        assert_eq!(d.title, "Fire Swords");
        assert_eq!(d.summary, "Five swords that set mobs on fire.");
        assert_eq!(d.pictures.len(), 3);
        assert_eq!(d.pictures[0], data_url(&logo));
    }

    #[test]
    fn a_templates_words_are_left_out() {
        let jar = zip_of(&[(
            "META-INF/neoforge.mods.toml",
            b"modLoader=\"javafml\"\n[[mods]]\nmodId=\"examplemod\"\ndisplayName=\"Example Mod\"\ndescription='''\nThis is an example description! Tell everyone what your mod is about!\n'''\n",
        )]);
        let d = draft(
            std::fs::File::open(jar.path()).unwrap(),
            "mod",
            "fire-swords-1.0.jar",
        )
        .unwrap();
        assert_eq!(d.title, "fire swords");
        assert_eq!(d.summary, "");
        let toml = from_toml(
            b"logoFile='logo.png'\n[[mods]]\nmodId = 'fire'\ndisplayName = \"Fire\"\ndescription = '''Hot\nswords'''\n[[dependencies.fire]]\nmodId='x'\n",
        );
        assert_eq!(toml.id.as_deref(), Some("fire"));
        assert_eq!(toml.name.as_deref(), Some("Fire"));
        assert_eq!(toml.description.as_deref(), Some("Hot\nswords"));
        assert_eq!(toml.logo.as_deref(), Some("logo.png"));
    }

    #[test]
    fn a_packs_words_come_from_its_mcmeta() {
        let pack = zip_of(&[
            (
                "pack.mcmeta",
                br#"{"pack":{"pack_format":34,"description":[{"text":"\u00a7aSoft "},"stone"]}}"#,
            ),
            ("pack.png", &png(64)),
        ]);
        let d = draft(
            std::fs::File::open(pack.path()).unwrap(),
            "resourcepack",
            "Soft_Stone.zip",
        )
        .unwrap();
        assert_eq!(d.title, "Soft Stone");
        assert_eq!(d.summary, "Soft stone");
        assert_eq!(d.pictures.len(), 1);
        // Junk is no draft's end.
        let junk = tempfile::NamedTempFile::new().unwrap();
        std::fs::write(junk.path(), b"not a zip").unwrap();
        assert_eq!(
            draft(std::fs::File::open(junk.path()).unwrap(), "mod", "a.jar")
                .unwrap()
                .pictures
                .len(),
            0
        );
    }

    #[test]
    fn a_small_picture_is_sent_larger_and_sharp() {
        let (bytes, name) = picture_bytes(&data_url(&png(16))).unwrap();
        assert_eq!(name, "icon.png");
        assert_eq!(png_side(&bytes), Some((128, 128)));
        let (bytes, _) = picture_bytes(&data_url(&png(200))).unwrap();
        assert_eq!(png_side(&bytes), Some((200, 200)));
        for bad in [
            "",
            "data:image/png;base64,???",
            "data:text/plain;base64,aGk=",
        ] {
            assert!(picture_bytes(bad).is_err(), "{bad}");
        }
    }

    #[test]
    fn screenshots_are_pictures_of_a_bounded_size_and_number() {
        let png = format!(
            "data:image/png;base64,{}",
            base64::engine::general_purpose::STANDARD.encode(b"\x89PNG\r\n\x1a\nrest")
        );
        let jpg = format!(
            "data:image/jpeg;base64,{}",
            base64::engine::general_purpose::STANDARD.encode([0xFF, 0xD8, 0xFF, 0xE0])
        );
        let webp = format!(
            "data:image/webp;base64,{}",
            base64::engine::general_purpose::STANDARD.encode(b"RIFF\0\0\0\0WEBPVP8 ")
        );
        let got = shots_bytes(&[png.clone(), jpg, webp]).unwrap();
        let exts: Vec<&str> = got.iter().map(|(_, e)| *e).collect();
        assert_eq!(exts, ["png", "jpg", "webp"]);
        assert!(shots_bytes(&vec![png.clone(); 7]).is_err());
        let big = format!(
            "data:image/png;base64,{}",
            base64::engine::general_purpose::STANDARD
                .encode([b"\x89PNG\r\n\x1a\n".as_slice(), &vec![0u8; MAX_SHOT]].concat())
        );
        for bad in [
            "data:text/plain;base64,aGk=".to_owned(),
            "junk".to_owned(),
            big,
        ] {
            assert!(shots_bytes(&[bad]).is_err());
        }
        assert_eq!(world_of("saves/Kira Island"), Some("Kira Island"));
        assert_eq!(world_of("mods/a.jar"), None);
        assert_eq!(world_of("savesx/a"), None);
    }

    #[test]
    fn the_form_is_checked_as_the_catalog_checks_it() {
        let form = ShareForm {
            title: " Fire\nSwords ".into(),
            summary: "Hot".into(),
            who: "friends".into(),
            picture: None,
            shots: Vec::new(),
        };
        let m = meta(&form, "mod", "1.21.1", Some("fabric")).unwrap();
        assert_eq!(m["title"], "Fire Swords");
        assert_eq!(m["who"], "friends");
        for bad in [
            ShareForm {
                title: "x".into(),
                ..form.clone()
            },
            ShareForm {
                title: "a".repeat(81),
                ..form.clone()
            },
            ShareForm {
                who: "everyone".into(),
                ..form.clone()
            },
            ShareForm {
                summary: "a".repeat(301),
                ..form.clone()
            },
        ] {
            assert!(meta(&bad, "mod", "1.21.1", Some("fabric")).is_err());
        }
    }

    #[test]
    fn refusals_the_form_explains_are_told_apart() {
        let r = refused(
            422,
            &json!({ "error": "template_id", "paths": ["examplemod"] }),
        );
        assert_eq!(
            r,
            Some(Shared::Refused {
                code: "template_id".into(),
                paths: vec!["examplemod".into()]
            })
        );
        assert_eq!(refused(400, &json!({ "error": "bad_meta" })), None);
        assert_eq!(refused(500, &json!({ "error": "template_id" })), None);
    }
}
