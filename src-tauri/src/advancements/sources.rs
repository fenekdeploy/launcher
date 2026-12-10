//! Where advancements are described: the game's jar, the jars of an
//! installation's mods and a world's datapacks, as zips or folders.
//!
//! All of them are someone else's files. A zip is read only when it holds at
//! most [`MAX_ENTRIES`] entries, each file through a limit on what it really
//! gives (never what its header claims), a folder without following links and
//! through at most [`MAX_ENTRIES`] entries; an advancement file is at most
//! [`MAX_DEFINITION`] bytes, and at most [`MAX_ADVANCEMENTS`] are kept.

use std::collections::{BTreeMap, HashMap, HashSet};
use std::fs;
use std::io::Read;
use std::path::{Path, PathBuf};

use serde_json::Value;

use super::text::{self, Text};

/// Entries of a zip or files of a folder looked at, at most.
pub const MAX_ENTRIES: usize = 100_000;
/// The largest advancement file read.
pub const MAX_DEFINITION: u64 = 64 * 1024;
/// Advancements kept from all sources, at most.
pub const MAX_ADVANCEMENTS: usize = 5_000;
/// The largest language file read (the game's own are about 600 KiB).
pub const MAX_LANGUAGE: u64 = 8 * 1024 * 1024;
/// The largest texture read for an icon.
pub const MAX_TEXTURE: u64 = 256 * 1024;
/// A picture's file, at most.
pub const MAX_PICTURE: u64 = 2 * 1024 * 1024;
/// How deep a datapack folder is walked.
const MAX_DEPTH: usize = 12;
/// The longest ID kept.
const MAX_ID: usize = 256;

/// One place advancements come from.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, serde::Serialize)]
#[serde(rename_all = "snake_case")]
pub enum Origin {
    Game,
    Mod,
    Datapack,
}

/// A zip or a folder, read through bounds. A folder keeps the folder two above
/// it and the way from there: each of its files is opened from there down.
pub enum Source {
    Zip(zip::ZipArchive<fs::File>),
    Folder { base: PathBuf, relative: PathBuf },
}

/// The folder two above `path` (a game's or a world's folder, for a mod jar in
/// `mods/` or a datapack in `datapacks/`) and the way from there to `path`.
fn from_above(path: &Path) -> Option<(PathBuf, PathBuf)> {
    let base = path.parent()?.parent()?;
    Some((
        base.to_path_buf(),
        path.strip_prefix(base).ok()?.to_path_buf(),
    ))
}

impl Source {
    /// Opens a jar, a zip or a folder; none for a link, a pipe, a junk zip or one
    /// with too many entries. A jar or zip is opened once from the folder two above
    /// it down, through no link and never waiting on a pipe, and read from
    /// that handle.
    pub fn open(path: &Path) -> Option<Source> {
        let (base, relative) = from_above(path)?;
        let meta = fs::symlink_metadata(path).ok()?;
        if meta.is_dir() {
            return Some(Source::Folder { base, relative });
        }
        let file = crate::storage::plain::open(&base, &relative).ok()??;
        let zip = zip::ZipArchive::new(file).ok()?;
        (zip.len() <= MAX_ENTRIES).then_some(Source::Zip(zip))
    }

    /// The names of its files under any of `prefixes` (`/`-separated, relative).
    pub fn names_under(&self, prefixes: &[&str]) -> Vec<String> {
        match self {
            Source::Zip(zip) => zip
                .file_names()
                .filter_map(Result::ok)
                .filter(|n| prefixes.iter().any(|p| n.starts_with(p)) && !n.ends_with('/'))
                .map(std::borrow::Cow::into_owned)
                .collect(),
            Source::Folder { base, relative } => {
                let root = base.join(relative);
                let mut out = Vec::new();
                let mut seen = 0usize;
                // `data/` is the only folder looked into.
                let mut stack = vec![(root.join("data"), "data".to_owned(), 0usize)];
                while let Some((dir, name, depth)) = stack.pop() {
                    let Ok(entries) = fs::read_dir(&dir) else {
                        continue;
                    };
                    for entry in entries.flatten() {
                        seen += 1;
                        if seen > MAX_ENTRIES {
                            return out;
                        }
                        let Some(file) = entry.file_name().to_str().map(str::to_owned) else {
                            continue;
                        };
                        let Ok(kind) = entry.file_type() else {
                            continue;
                        };
                        let relative = format!("{name}/{file}");
                        if kind.is_dir() && depth < MAX_DEPTH {
                            stack.push((entry.path(), relative, depth + 1));
                        } else if kind.is_file() && prefixes.iter().any(|p| relative.starts_with(p))
                        {
                            out.push(relative);
                        }
                    }
                }
                out
            }
        }
    }

    /// The bytes of the file `name`, when it is at most `most` bytes.
    pub fn read(&mut self, name: &str, most: u64) -> Option<Vec<u8>> {
        if name
            .split('/')
            .any(|p| p.is_empty() || p == "." || p == "..")
        {
            return None;
        }
        let mut bytes = Vec::new();
        match self {
            Source::Zip(zip) => {
                let entry = zip.by_name(name).ok()?;
                if !entry.is_file() {
                    return None;
                }
                entry.take(most + 1).read_to_end(&mut bytes).ok()?;
            }
            Source::Folder { base, relative } => {
                // From the folder above down, never through a link swapped in on
                // the way or for the file, never waiting on a pipe.
                let file = crate::storage::plain::open(base, &relative.join(name)).ok()??;
                if file.metadata().ok()?.len() > most {
                    return None;
                }
                bytes = crate::storage::plain::read_start(file, most + 1).ok()?;
            }
        }
        (bytes.len() as u64 <= most).then_some(bytes)
    }
}

/// How an advancement is drawn in the game's screen.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, serde::Serialize)]
#[serde(rename_all = "snake_case")]
pub enum Frame {
    Task,
    Goal,
    Challenge,
}

/// An advancement shown in the game (one with `display`).
#[derive(Debug, Clone)]
pub struct Definition {
    pub id: String,
    pub parent: Option<String>,
    pub title: Text,
    pub description: Text,
    /// The item it shows, `namespace:path`.
    pub icon: Option<String>,
    pub frame: Frame,
    pub hidden: bool,
    /// Groups of criteria; one from each group makes it done.
    pub requirements: Vec<Vec<String>>,
    /// What each group is about, for one with many; at most
    /// [`parts::MAX_PARTS`](super::parts::MAX_PARTS).
    pub subjects: Vec<Option<super::parts::Subject>>,
    pub origin: Origin,
}

/// A namespace or path of an ID: what the game accepts.
fn id_part(part: &str, path: bool) -> bool {
    !part.is_empty()
        && part.len() <= MAX_ID
        && part.bytes().all(|b| {
            b.is_ascii_lowercase()
                || b.is_ascii_digit()
                || matches!(b, b'_' | b'-' | b'.')
                || (path && b == b'/')
        })
        && !part
            .split('/')
            .any(|p| p.is_empty() || p == "." || p == "..")
}

/// `namespace:path`, with `minecraft:` when none is given; none when not an ID.
pub fn resource_id(text: &str) -> Option<String> {
    let (namespace, path) = text.split_once(':').unwrap_or(("minecraft", text));
    (id_part(namespace, false) && id_part(path, true)).then(|| format!("{namespace}:{path}"))
}

/// The advancement ID of a file in `data/<ns>/advancement[s]/<path>.json`
/// (`assets/` in 1.12), skipping the recipe ones (they are never shown).
fn id_of_file(name: &str) -> Option<String> {
    let mut parts = name.splitn(4, '/');
    let top = parts.next()?;
    let namespace = parts.next()?;
    let folder = parts.next()?;
    let rest = parts.next()?;
    if !matches!(top, "data" | "assets") || !matches!(folder, "advancement" | "advancements") {
        return None;
    }
    let path = rest.strip_suffix(".json")?;
    if path.starts_with("recipes/") {
        return None;
    }
    resource_id(&format!("{namespace}:{path}"))
}

/// Reads one advancement file; none for one that is not shown or not one.
pub fn parse_definition(id: &str, bytes: &[u8], origin: Origin) -> Option<Definition> {
    let value: Value = serde_json::from_slice(bytes).ok()?;
    let display = value.get("display")?.as_object()?;
    let title = Text::parse(display.get("title")?)?;
    let description = display
        .get("description")
        .and_then(Text::parse)
        .unwrap_or(Text::Plain(String::new()));
    // `item` before 1.20.5, `id` since.
    let icon = display.get("icon").and_then(|icon| {
        icon.get("id")
            .or_else(|| icon.get("item"))
            .and_then(Value::as_str)
            .and_then(resource_id)
    });
    let frame = match display.get("frame").and_then(Value::as_str) {
        Some("goal") => Frame::Goal,
        Some("challenge") => Frame::Challenge,
        _ => Frame::Task,
    };
    let hidden = display
        .get("hidden")
        .and_then(Value::as_bool)
        .unwrap_or(false);
    let parent = value
        .get("parent")
        .and_then(Value::as_str)
        .and_then(resource_id);
    let criteria: Vec<String> = value
        .get("criteria")
        .and_then(Value::as_object)
        .map(|c| c.keys().take(1000).cloned().collect())
        .unwrap_or_default();
    let requirements = value
        .get("requirements")
        .and_then(Value::as_array)
        .map(|groups| {
            groups
                .iter()
                .take(1000)
                .filter_map(Value::as_array)
                .map(|g| {
                    g.iter()
                        .take(1000)
                        .filter_map(|c| c.as_str().map(str::to_owned))
                        .collect::<Vec<_>>()
                })
                .filter(|g| !g.is_empty())
                .collect::<Vec<_>>()
        })
        .filter(|groups| !groups.is_empty())
        // Without `requirements` every criterion is needed.
        .unwrap_or_else(|| criteria.iter().map(|c| vec![c.clone()]).collect());
    let subjects = if requirements.len() > 1 {
        let criteria = value.get("criteria");
        requirements
            .iter()
            .take(super::parts::MAX_PARTS)
            .map(|group| {
                group
                    .iter()
                    .find_map(|name| super::parts::subject(criteria?.get(name)?))
            })
            .collect()
    } else {
        Vec::new()
    };
    Some(Definition {
        id: id.to_owned(),
        parent,
        title,
        description,
        icon,
        frame,
        hidden,
        requirements,
        subjects,
        origin,
    })
}

/// Everything the sources describe, before any language is chosen. A later
/// source replaces an earlier one's advancement of the same ID, as the game
/// does with datapacks; one whose file has no `display` hides it.
#[derive(Default)]
pub struct Described {
    pub definitions: BTreeMap<String, Definition>,
    /// Advancements a later source made invisible.
    pub removed: HashSet<String>,
    /// Advancements without `display`: the game shows none under them either
    /// (Occultism hangs its ritual tracking on one).
    pub silent: HashSet<String>,
}

impl Described {
    pub fn take(&mut self, source: &mut Source, origin: Origin) {
        let names = source.names_under(&["data/", "assets/"]);
        for name in names {
            let Some(id) = id_of_file(&name) else {
                continue;
            };
            if self.definitions.len() >= MAX_ADVANCEMENTS && !self.definitions.contains_key(&id) {
                break;
            }
            let Some(bytes) = source.read(&name, MAX_DEFINITION) else {
                continue;
            };
            match parse_definition(&id, &bytes, origin) {
                Some(found) => {
                    self.removed.remove(&id);
                    self.silent.remove(&id);
                    self.definitions.insert(id, found);
                }
                None => {
                    let unshown = serde_json::from_slice::<Value>(&bytes)
                        .is_ok_and(|v| v.is_object() && v.get("display").is_none());
                    if unshown && self.silent.len() < MAX_ADVANCEMENTS {
                        self.silent.insert(id.clone());
                    }
                    if origin != Origin::Game && self.definitions.remove(&id).is_some() {
                        self.removed.insert(id);
                    }
                }
            }
        }
    }

    /// The language keys the titles and descriptions need.
    pub fn keys(&self) -> HashSet<&str> {
        let mut keys = HashSet::new();
        for d in self.definitions.values() {
            d.title.keys(&mut keys);
            d.description.keys(&mut keys);
            for subject in d.subjects.iter().flatten() {
                keys.extend(subject.keys.iter().map(String::as_str));
            }
        }
        keys
    }
}

/// Reads the words of `wanted` from a jar's language files: `en_us` first,
/// then `language` over it. Keeps words already found (`keep`).
pub fn jar_words(
    source: &mut Source,
    namespaces: &[String],
    language: &str,
    wanted: &HashSet<&str>,
    words: &mut HashMap<String, String>,
) {
    let mut found = HashMap::new();
    for code in ["en_us", language] {
        for namespace in namespaces {
            for (ext, json) in [("json", true), ("lang", false)] {
                let name = format!("assets/{namespace}/lang/{code}.{ext}");
                if let Some(bytes) = source.read(&name, MAX_LANGUAGE) {
                    text::read_language(&bytes, json, wanted, &mut found, false);
                }
            }
        }
    }
    for (key, value) in found {
        words.entry(key).or_insert(value);
    }
}

/// The namespaces of the advancements and lang files a source has.
pub fn namespaces(source: &Source) -> Vec<String> {
    let mut out: Vec<String> = source
        .names_under(&["assets/"])
        .iter()
        .filter(|n| n.contains("/lang/"))
        .filter_map(|n| n.split('/').nth(1).map(str::to_owned))
        .filter(|n| id_part(n, false))
        .collect();
    out.sort();
    out.dedup();
    out.truncate(64);
    out
}

/// The texture an item's icon is drawn with, as names to try in a jar.
pub fn texture_names(item: &str) -> Vec<String> {
    let Some((namespace, path)) = item.split_once(':') else {
        return Vec::new();
    };
    let mut out = Vec::new();
    for folder in ["item", "block", "items", "blocks"] {
        out.push(format!("assets/{namespace}/textures/{folder}/{path}.png"));
    }
    // Items drawn in several states, and blocks with a face of their own.
    for suffix in ["_standby", "_00", "_16"] {
        out.push(format!(
            "assets/{namespace}/textures/item/{path}{suffix}.png"
        ));
        out.push(format!(
            "assets/{namespace}/textures/items/{path}{suffix}.png"
        ));
    }
    for side in ["_side", "_front", "_top"] {
        out.push(format!(
            "assets/{namespace}/textures/block/{path}{side}.png"
        ));
        out.push(format!(
            "assets/{namespace}/textures/blocks/{path}{side}.png"
        ));
    }
    // 1.12 names some items otherwise.
    for (new, old) in [("wooden_", "wood_"), ("golden_", "gold_")] {
        if let Some(rest) = path.strip_prefix(new) {
            out.push(format!("assets/{namespace}/textures/items/{old}{rest}.png"));
        }
    }
    out
}

/// The first square of a texture (an `animated` one, with a `.mcmeta` beside
/// it, is a strip of squares), written again as plain RGBA, as a
/// `data:image/png` URL. None when it is not such a PNG or larger than 256 px
/// a side. A texture that is not square and not animated is a sheet of
/// several pictures (Immersive Engineering's tool upgrades): none either.
pub fn icon_png(bytes: &[u8], animated: bool) -> Option<String> {
    let (side, rgba) = square(bytes, animated)?;
    png_url(side, &rgba)
}

/// The first square of a texture as plain RGBA, and its side.
pub fn square(bytes: &[u8], animated: bool) -> Option<(u32, Vec<u8>)> {
    const SIDE: u32 = 256;
    if bytes.len() as u64 > MAX_TEXTURE {
        return None;
    }
    let mut decoder = png::Decoder::new_with_limits(
        std::io::Cursor::new(bytes),
        png::Limits {
            bytes: (SIDE * SIDE * 4 * 32) as usize,
        },
    );
    decoder.set_transformations(png::Transformations::normalize_to_color8());
    let mut reader = decoder.read_info().ok()?;
    let mut pixels = vec![0; reader.output_buffer_size()?];
    let info = reader.next_frame(&mut pixels).ok()?;
    let width = info.width;
    if width == 0 || width > SIDE || info.height < width || (!animated && info.height != width) {
        return None;
    }
    let channels = match info.color_type {
        png::ColorType::Grayscale => 1,
        png::ColorType::GrayscaleAlpha => 2,
        png::ColorType::Rgb => 3,
        png::ColorType::Rgba => 4,
        png::ColorType::Indexed => return None,
    };
    let mut rgba = Vec::with_capacity((width * width * 4) as usize);
    for y in 0..width as usize {
        let row = pixels.get(y * info.line_size..)?;
        for x in 0..width as usize {
            let p = row.get(x * channels..x * channels + channels)?;
            rgba.extend_from_slice(&match channels {
                1 => [p[0], p[0], p[0], 255],
                2 => [p[0], p[0], p[0], p[1]],
                3 => [p[0], p[1], p[2], 255],
                _ => [p[0], p[1], p[2], p[3]],
            });
        }
    }
    Some((width, rgba))
}

/// RGBA pixels of a square as a `data:image/png` URL.
pub fn png_url(width: u32, rgba: &[u8]) -> Option<String> {
    png_url_sized(width, width, rgba)
}

/// A picture of at most `side` px each way (a chapter's picture, a quest
/// book's background), written again as plain RGBA, as a
/// `data:image/png` URL; the first square of an `animated` strip.
pub fn picture_png(bytes: &[u8], side: u32, animated: bool) -> Option<String> {
    if bytes.len() as u64 > MAX_PICTURE {
        return None;
    }
    let mut decoder = png::Decoder::new_with_limits(
        std::io::Cursor::new(bytes),
        png::Limits {
            bytes: (side * side * 4 * 8) as usize,
        },
    );
    decoder.set_transformations(png::Transformations::normalize_to_color8());
    let mut reader = decoder.read_info().ok()?;
    let mut pixels = vec![0; reader.output_buffer_size()?];
    let info = reader.next_frame(&mut pixels).ok()?;
    let width = info.width;
    let height = if animated && info.height > width {
        width
    } else {
        info.height
    };
    if width == 0 || height == 0 || width > side || height > side {
        return None;
    }
    let channels = match info.color_type {
        png::ColorType::Grayscale => 1,
        png::ColorType::GrayscaleAlpha => 2,
        png::ColorType::Rgb => 3,
        png::ColorType::Rgba => 4,
        png::ColorType::Indexed => return None,
    };
    let mut rgba = Vec::with_capacity((width * height * 4) as usize);
    for y in 0..height as usize {
        let row = pixels.get(y * info.line_size..)?;
        for x in 0..width as usize {
            let p = row.get(x * channels..x * channels + channels)?;
            rgba.extend_from_slice(&match channels {
                1 => [p[0], p[0], p[0], 255],
                2 => [p[0], p[0], p[0], p[1]],
                3 => [p[0], p[1], p[2], 255],
                _ => [p[0], p[1], p[2], p[3]],
            });
        }
    }
    png_url_sized(width, height, &rgba)
}

/// RGBA pixels as a `data:image/png` URL.
fn png_url_sized(width: u32, height: u32, rgba: &[u8]) -> Option<String> {
    use base64::Engine as _;
    let mut out = Vec::new();
    let mut encoder = png::Encoder::new(&mut out, width, height);
    encoder.set_color(png::ColorType::Rgba);
    encoder.set_depth(png::BitDepth::Eight);
    let mut writer = encoder.write_header().ok()?;
    writer.write_image_data(rgba).ok()?;
    writer.finish().ok()?;
    Some(format!(
        "data:image/png;base64,{}",
        base64::engine::general_purpose::STANDARD.encode(&out)
    ))
}
