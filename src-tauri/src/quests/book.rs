//! An installation's FTB Quests book: `config/ftbquests/quests/` with
//! `chapter_groups.snbt`, one file per chapter in `chapters/` and the words in
//! `lang/<code>.snbt` (or a `lang/<code>/` folder) since 1.21, or in the
//! chapter files before. The book is the pack author's text: ids, sizes,
//! counts and words are checked and bounded, links are not followed.

use std::collections::HashMap;
use std::fs;
use std::path::{Path, PathBuf};

use serde_json::Value;

use super::snbt;
use crate::advancements::sources::resource_id;
use crate::advancements::text;

/// One chapter or language file, at most.
pub const MAX_FILE: u64 = 4 * 1024 * 1024;
/// All the book's files together, at most.
pub const MAX_BOOK: u64 = 16 * 1024 * 1024;
/// Chapters read, at most.
pub const MAX_CHAPTERS: usize = 200;
/// Quests in the whole book, at most.
pub const MAX_QUESTS: usize = 5_000;
/// Tasks of one quest, at most.
pub const MAX_TASKS: usize = 64;
/// Dependencies of one quest, at most.
pub const MAX_DEPENDENCIES: usize = 64;
/// Files in a folder of chapters or of one language, at most.
const MAX_FOLDER: usize = 400;
/// The farthest a quest stands from the middle of its chapter.
const MAX_PLACE: f64 = 10_000.0;
/// Pictures on one chapter's map, at most.
pub const MAX_IMAGES: usize = 64;

/// How a quest's dependencies open it.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Needs {
    AllDone,
    OneDone,
    AllStarted,
    OneStarted,
}

/// One task of a quest.
#[derive(Debug, Clone, PartialEq)]
pub struct Task {
    pub id: String,
    /// `item`, `checkmark`, `kill`, a mod's own type…
    pub kind: String,
    /// The item to bring, for an item task.
    pub item: Option<String>,
    /// How many of it, or how much of the task's own measure.
    pub count: u64,
    /// The words the book gives the task.
    pub title: Option<String>,
}

/// One quest as the book has it.
#[derive(Debug, Clone, PartialEq)]
pub struct Quest {
    pub id: String,
    pub title: Option<String>,
    pub subtitle: Option<String>,
    /// The first line of its description that is plain words.
    pub description: Option<String>,
    pub icon: Option<String>,
    pub tasks: Vec<Task>,
    pub dependencies: Vec<String>,
    pub needs: Needs,
    pub x: f64,
    pub y: f64,
    /// Its size on the map; 1 is the usual.
    pub size: f64,
    pub shape: Option<String>,
    /// Shown only once done (`invisible`).
    pub hidden: bool,
    pub optional: bool,
}

/// A picture on a chapter's map.
#[derive(Debug, Clone, PartialEq)]
pub struct Image {
    /// Its file in the assets (`assets/<namespace>/<path>.png`).
    pub file: String,
    pub x: f64,
    pub y: f64,
    pub width: f64,
    pub height: f64,
    /// Degrees.
    pub rotation: f64,
}

/// One chapter as the book has it.
#[derive(Debug, Clone, PartialEq)]
pub struct Chapter {
    pub id: String,
    pub title: Option<String>,
    pub icon: Option<String>,
    pub quests: Vec<Quest>,
    /// The default shape of its quests.
    pub shape: Option<String>,
    pub images: Vec<Image>,
}

/// An installation's quest book.
#[derive(Debug, Clone, PartialEq)]
pub struct Book {
    pub chapters: Vec<Chapter>,
    /// The book's default shape of quests.
    pub shape: Option<String>,
}

/// An FTB Quests id: up to 16 hexadecimal digits, upper case.
pub fn quest_id(text: &str) -> Option<String> {
    (!text.is_empty() && text.len() <= 16 && text.bytes().all(|b| b.is_ascii_hexdigit()))
        .then(|| format!("{:0>16}", text.to_ascii_uppercase()))
}

/// Reads a file of at most `most` bytes, as opened by `storage::plain` (never
/// through a link, never waiting on a pipe), from that handle only.
pub(super) fn read(file: fs::File, most: u64, budget: &mut u64) -> Option<String> {
    let len = file.metadata().ok()?.len();
    if len > most || len > *budget {
        return None;
    }
    let bytes = crate::storage::plain::read_start(file, most + 1).ok()?;
    if bytes.len() as u64 > most || bytes.len() as u64 > *budget {
        return None;
    }
    *budget = budget.saturating_sub(bytes.len() as u64);
    String::from_utf8(bytes).ok()
}

/// The `.snbt` file at `relative` in `game_dir`, read through no link.
fn snbt_file(game_dir: &Path, relative: &Path, budget: &mut u64) -> Option<Value> {
    let file = crate::storage::plain::open(game_dir, relative).ok()??;
    snbt::parse(&read(file, MAX_FILE, budget)?)
}

/// The `.snbt` files of the folder `dir` in `game_dir` (reached and listed
/// through no link), by name, as paths in `game_dir`.
fn snbt_files(game_dir: &Path, dir: &Path) -> Vec<PathBuf> {
    if !crate::sandbox::plain_way(game_dir, &dir.join("x"))
        || !fs::symlink_metadata(game_dir.join(dir)).is_ok_and(|m| m.is_dir())
    {
        return Vec::new();
    }
    let mut out: Vec<_> = fs::read_dir(game_dir.join(dir))
        .map(|entries| {
            entries
                .flatten()
                .take(MAX_FOLDER * 4)
                .filter(|e| e.file_type().is_ok_and(|t| t.is_file()))
                .map(|e| dir.join(e.file_name()))
                .filter(|p| p.extension().is_some_and(|x| x == "snbt"))
                .collect()
        })
        .unwrap_or_default();
    out.sort();
    out.truncate(MAX_FOLDER);
    out
}

/// Words to show from the book: FTB Quests' `&` codes and the game's `§`
/// codes cut out, `\&` read as `&`, then the usual cleaning.
pub fn words(raw: &str) -> String {
    let mut out = String::new();
    let mut chars = raw.chars().peekable();
    while let Some(c) = chars.next() {
        match c {
            '\\' if chars.peek() == Some(&'&') => {
                out.push('&');
                chars.next();
            }
            '&' if chars
                .peek()
                .is_some_and(|n| n.is_ascii_hexdigit() || "klmnorKLMNOR".contains(*n)) =>
            {
                chars.next();
            }
            _ => out.push(c),
        }
    }
    text::clean(&out)
}

/// A line of words, not one of FTB Quests' `{...}` pictures or text objects.
fn plain(value: &Value) -> Option<String> {
    let line = value.as_str()?.trim();
    if line.is_empty() || line.starts_with('{') || line.starts_with('[') {
        return None;
    }
    let shown = words(line);
    (!shown.is_empty()).then_some(shown)
}

fn first_plain(value: &Value) -> Option<String> {
    match value {
        Value::Array(lines) => lines.iter().find_map(plain),
        _ => plain(value),
    }
}

/// An item id from `"ns:item"` or `{ id: "ns:item" }`.
fn item(value: &Value) -> Option<String> {
    let id = match value {
        Value::String(s) => s.as_str(),
        Value::Object(map) => map
            .get("id")
            .or_else(|| map.get("item"))
            .and_then(Value::as_str)?,
        _ => return None,
    };
    resource_id(id)
}

fn number(value: Option<&Value>) -> Option<f64> {
    value?.as_f64().filter(|f| f.is_finite())
}

fn shape(value: Option<&Value>) -> Option<String> {
    let s = value?.as_str()?;
    (!s.is_empty() && s.len() <= 32 && s.bytes().all(|b| b.is_ascii_lowercase() || b == b'_'))
        .then(|| s.to_owned())
}

/// The words of the book in one language: a `lang/<code>.snbt` file or the
/// files of a `lang/<code>/` folder.
fn language(game_dir: &Path, dir: &Path, code: &str, budget: &mut u64) -> HashMap<String, Value> {
    let mut out = HashMap::new();
    let lang = dir.join("lang");
    let mut files = vec![lang.join(format!("{code}.snbt"))];
    files.extend(snbt_files(game_dir, &lang.join(code)));
    for file in files {
        if let Some(Value::Object(map)) = snbt_file(game_dir, &file, budget) {
            for (key, value) in map {
                if key.len() <= 128 {
                    out.insert(key, value);
                }
            }
        }
    }
    out
}

/// The installation's quest book in `game_dir`, its words in the game's
/// language `code` (`en_us` where that has none); none when there is no book
/// FTB Quests 1.16+ writes.
pub fn read_book(game_dir: &Path, code: &str) -> Option<Book> {
    // Every file is read from `game_dir` down through no link.
    let dir = Path::new("config/ftbquests/quests");
    let mut budget = MAX_BOOK;
    // `data.snbt` marks a book; its absence is no book of this form.
    let data = snbt_file(game_dir, &dir.join("data.snbt"), &mut budget)?;
    let mut lang = language(game_dir, dir, "en_us", &mut budget);
    if code != "en_us" && code.bytes().all(|b| b.is_ascii_lowercase() || b == b'_') {
        lang.extend(language(game_dir, dir, code, &mut budget));
    }
    let groups: Vec<String> = snbt_file(game_dir, &dir.join("chapter_groups.snbt"), &mut budget)
        .and_then(|v| {
            v.get("chapter_groups")?.as_array().map(|list| {
                list.iter()
                    .filter_map(|g| quest_id(g.get("id")?.as_str()?))
                    .collect()
            })
        })
        .unwrap_or_default();
    let mut chapters = Vec::new();
    let mut quests_left = MAX_QUESTS;
    for file in snbt_files(game_dir, &dir.join("chapters")) {
        if chapters.len() >= MAX_CHAPTERS {
            break;
        }
        let Some(value) = snbt_file(game_dir, &file, &mut budget) else {
            continue;
        };
        let Some((order, chapter)) = read_chapter(&value, &lang, &groups, &mut quests_left) else {
            continue;
        };
        chapters.push((order, chapter));
    }
    if chapters.is_empty() {
        return None;
    }
    // The book's order: chapters without a group first, then group by group,
    // each by its `order_index`.
    chapters.sort_by_key(|(order, _)| *order);
    Some(Book {
        chapters: chapters.into_iter().map(|(_, c)| c).collect(),
        shape: shape(data.get("default_quest_shape")),
    })
}

fn title_of(lang: &HashMap<String, Value>, key: &str, own: Option<&Value>) -> Option<String> {
    lang.get(key)
        .and_then(first_plain)
        .or_else(|| own.and_then(first_plain))
}

type Order = (i64, i64);

fn read_chapter(
    value: &Value,
    lang: &HashMap<String, Value>,
    groups: &[String],
    quests_left: &mut usize,
) -> Option<(Order, Chapter)> {
    let id = quest_id(value.get("id")?.as_str()?)?;
    let group = value
        .get("group")
        .and_then(Value::as_str)
        .and_then(quest_id)
        .and_then(|g| groups.iter().position(|known| *known == g))
        .map_or(-1, |i| i as i64);
    let index = value
        .get("order_index")
        .and_then(Value::as_i64)
        .unwrap_or(0);
    let mut quests = Vec::new();
    for quest in value
        .get("quests")
        .and_then(Value::as_array)
        .into_iter()
        .flatten()
    {
        if *quests_left == 0 {
            break;
        }
        if let Some(quest) = read_quest(quest, lang) {
            *quests_left -= 1;
            quests.push(quest);
        }
    }
    let title = title_of(lang, &format!("chapter.{id}.title"), value.get("title")).or_else(|| {
        value
            .get("filename")
            .and_then(Value::as_str)
            .map(text::from_id)
    });
    Some((
        (group, index),
        Chapter {
            title,
            icon: value.get("icon").and_then(item),
            quests,
            shape: shape(value.get("default_quest_shape")),
            images: value
                .get("images")
                .and_then(Value::as_array)
                .into_iter()
                .flatten()
                .filter_map(read_image)
                .take(MAX_IMAGES)
                .collect(),
            id,
        },
    ))
}

fn read_image(value: &Value) -> Option<Image> {
    // A picture only the book's editor sees.
    if value.get("dev").and_then(Value::as_bool) == Some(true) {
        return None;
    }
    let id = resource_id(value.get("image")?.as_str()?)?;
    let (namespace, path) = id.split_once(':')?;
    if !path.ends_with(".png") {
        return None;
    }
    let place =
        |name: &str| number(value.get(name)).map_or(0.0, |v| v.clamp(-MAX_PLACE, MAX_PLACE));
    let size = |name: &str| number(value.get(name)).map_or(1.0, |v| v.clamp(0.1, 64.0));
    Some(Image {
        file: format!("assets/{namespace}/{path}"),
        x: place("x"),
        y: place("y"),
        width: size("width"),
        height: size("height"),
        rotation: number(value.get("rotation")).map_or(0.0, |r| r.clamp(-360.0, 360.0)),
    })
}

fn read_quest(value: &Value, lang: &HashMap<String, Value>) -> Option<Quest> {
    let id = quest_id(value.get("id")?.as_str()?)?;
    let tasks: Vec<Task> = value
        .get("tasks")
        .and_then(Value::as_array)
        .into_iter()
        .flatten()
        .take(MAX_TASKS)
        .filter_map(|t| {
            let id = quest_id(t.get("id")?.as_str()?)?;
            let kind = t.get("type").and_then(Value::as_str).unwrap_or("");
            let kind = kind.strip_prefix("ftbquests:").unwrap_or(kind);
            let kind = if kind.len() <= 64
                && kind
                    .bytes()
                    .all(|b| b.is_ascii_lowercase() || b.is_ascii_digit() || b"_:.-".contains(&b))
            {
                kind.to_owned()
            } else {
                String::new()
            };
            let count = t
                .get("count")
                .or_else(|| t.get("value"))
                .and_then(Value::as_f64)
                .filter(|c| c.is_finite() && *c >= 1.0)
                .map_or(1, |c| c.min(1e12) as u64);
            Some(Task {
                item: (kind == "item")
                    .then(|| t.get("item").and_then(item))
                    .flatten(),
                title: title_of(lang, &format!("task.{id}.title"), t.get("title")),
                id,
                kind,
                count,
            })
        })
        .collect();
    let dependencies = value
        .get("dependencies")
        .and_then(Value::as_array)
        .into_iter()
        .flatten()
        .take(MAX_DEPENDENCIES)
        .filter_map(|d| quest_id(d.as_str()?))
        .collect();
    let needs = match value.get("dependency_requirement").and_then(Value::as_str) {
        Some("one_completed") => Needs::OneDone,
        Some("all_started") => Needs::AllStarted,
        Some("one_started") => Needs::OneStarted,
        _ => Needs::AllDone,
    };
    let place =
        |name: &str| number(value.get(name)).map_or(0.0, |v| v.clamp(-MAX_PLACE, MAX_PLACE));
    Some(Quest {
        title: title_of(lang, &format!("quest.{id}.title"), value.get("title")),
        subtitle: title_of(
            lang,
            &format!("quest.{id}.quest_subtitle"),
            value.get("subtitle"),
        ),
        description: title_of(
            lang,
            &format!("quest.{id}.quest_desc"),
            value.get("description"),
        ),
        icon: value.get("icon").and_then(item),
        tasks,
        dependencies,
        needs,
        x: place("x"),
        y: place("y"),
        size: number(value.get("size")).map_or(1.0, |s| s.clamp(0.25, 4.0)),
        shape: shape(value.get("shape")),
        hidden: value.get("invisible").and_then(Value::as_bool) == Some(true),
        optional: value.get("optional").and_then(Value::as_bool) == Some(true),
        id,
    })
}
