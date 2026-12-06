//! A room's quest book as its host sends it to the worlds service and its
//! members read it back (`shared/quests-outline.md`), and a member's
//! progress in it as bitmaps in the book's order. What is sent is cleaned to
//! the format's rules first; what is read back is checked by them, as the
//! service checks it, since it comes from the network.

use std::collections::{BTreeMap, HashSet};

use base64::Engine as _;
use base64::engine::general_purpose::URL_SAFE_NO_PAD as B64;
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};

use super::book::{self, Book, Chapter, Image, Needs, Quest, Task};
use super::progress::Progress;

/// A book's body, at most, as the service takes it.
pub const BOOK_MAX: usize = 2 * 1024 * 1024;
const VERSION: u32 = 1;
const MAX_TEXT: usize = 200;
const MAX_RESOURCE: usize = 256;
const MAX_PLACE: f64 = 10_000.0;
const MAX_COUNT: u64 = 1_000_000_000_000;
/// Tasks short of done one member's progress names, at most.
pub const MAX_TASK_PROGRESS: usize = 256;

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct Outline {
    version: u32,
    shape: Option<String>,
    chapters: Vec<OChapter>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct OChapter {
    id: String,
    title: Option<String>,
    icon: Option<String>,
    shape: Option<String>,
    #[serde(default)]
    images: Vec<OImage>,
    quests: Vec<OQuest>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct OImage {
    file: String,
    x: f64,
    y: f64,
    width: f64,
    height: f64,
    rotation: f64,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct OQuest {
    id: String,
    title: Option<String>,
    subtitle: Option<String>,
    description: Option<String>,
    icon: Option<String>,
    #[serde(default)]
    tasks: Vec<OTask>,
    #[serde(default)]
    dependencies: Vec<String>,
    needs: String,
    x: f64,
    y: f64,
    size: f64,
    shape: Option<String>,
    #[serde(default)]
    hidden: bool,
    #[serde(default)]
    optional: bool,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct OTask {
    id: String,
    kind: String,
    item: Option<String>,
    count: u64,
    title: Option<String>,
}

fn reorders(c: char) -> bool {
    matches!(c, '\u{202A}'..='\u{202E}' | '\u{2066}'..='\u{2069}' | '\u{200E}' | '\u{200F}')
}

/// Words cleaned as the format wants them: one line, no control or direction
/// characters, single spaces, at most [`MAX_TEXT`] characters.
fn line(text: &str) -> Option<String> {
    let cleaned: String = text
        .chars()
        .map(|c| if c.is_whitespace() { ' ' } else { c })
        .filter(|c| !c.is_control() && !reorders(*c))
        .collect();
    let joined = cleaned.split_whitespace().collect::<Vec<_>>().join(" ");
    let cut: String = joined.chars().take(MAX_TEXT).collect();
    let cut = cut.trim_end();
    (!cut.is_empty()).then(|| cut.to_owned())
}

fn words_ok(text: Option<&String>) -> bool {
    text.is_none_or(|t| line(t).as_deref() == Some(t.as_str()) && t.chars().count() <= MAX_TEXT)
}

fn id_ok(text: &str) -> bool {
    text.len() == 16 && text.bytes().all(|b| matches!(b, b'0'..=b'9' | b'A'..=b'F'))
}

/// `namespace:path` as the format names items and files.
fn resource_ok(text: &str) -> bool {
    let Some((namespace, path)) = text.split_once(':') else {
        return false;
    };
    let part = |p: &str, slash: bool| {
        !p.is_empty()
            && p.bytes().all(|b| {
                b.is_ascii_lowercase()
                    || b.is_ascii_digit()
                    || matches!(b, b'_' | b'-' | b'.')
                    || (slash && b == b'/')
            })
    };
    text.len() <= MAX_RESOURCE
        && part(namespace, false)
        && namespace != "."
        && namespace != ".."
        && part(path, true)
        && !path
            .split('/')
            .any(|p| p.is_empty() || p == "." || p == "..")
}

fn item_ok(text: Option<&String>) -> bool {
    text.is_none_or(|t| resource_ok(t))
}

fn shape_ok(text: Option<&String>) -> bool {
    text.is_none_or(|s| {
        (1..=32).contains(&s.len()) && s.bytes().all(|b| b.is_ascii_lowercase() || b == b'_')
    })
}

fn kind_ok(text: &str) -> bool {
    text.len() <= 64
        && text
            .bytes()
            .all(|b| b.is_ascii_lowercase() || b.is_ascii_digit() || b"_:.-".contains(&b))
}

fn within(value: f64, low: f64, high: f64) -> bool {
    value.is_finite() && (low..=high).contains(&value)
}

fn picture_ok(file: &str) -> bool {
    file.strip_prefix("assets/")
        .and_then(|rest| rest.split_once('/'))
        .is_some_and(|(namespace, path)| {
            path.ends_with(".png") && resource_ok(&format!("{namespace}:{path}"))
        })
}

fn needs_name(needs: Needs) -> &'static str {
    match needs {
        Needs::AllDone => "all_done",
        Needs::OneDone => "one_done",
        Needs::AllStarted => "all_started",
        Needs::OneStarted => "one_started",
    }
}

fn needs_of(name: &str) -> Option<Needs> {
    Some(match name {
        "all_done" => Needs::AllDone,
        "one_done" => Needs::OneDone,
        "all_started" => Needs::AllStarted,
        "one_started" => Needs::OneStarted,
        _ => return None,
    })
}

fn clean(text: Option<&String>) -> Option<String> {
    text.and_then(|t| line(t))
}

fn resource(text: Option<&String>) -> Option<String> {
    text.filter(|t| resource_ok(t)).cloned()
}

fn shape(text: Option<&String>) -> Option<String> {
    text.filter(|s| shape_ok(Some(s))).cloned()
}

fn place(value: f64) -> f64 {
    if value.is_finite() {
        value.clamp(-MAX_PLACE, MAX_PLACE)
    } else {
        0.0
    }
}

/// The chapters and quests the outline holds: those with ids of the
/// format, each once, in the book's order. Bitmaps count in this order.
fn kept(book: &Book) -> Vec<(&Chapter, Vec<&Quest>)> {
    let mut chapters = HashSet::new();
    let mut quests = HashSet::new();
    book.chapters
        .iter()
        .filter(|c| id_ok(&c.id) && chapters.insert(c.id.as_str()))
        .map(|c| {
            let inside = c
                .quests
                .iter()
                .filter(|q| id_ok(&q.id) && quests.insert(q.id.as_str()))
                .collect();
            (c, inside)
        })
        .collect()
}

/// How much of a book's words go: all, or without descriptions, or without
/// subtitles too, when a large book would not fit otherwise.
#[derive(Clone, Copy, PartialEq, Eq)]
enum Words {
    All,
    NoDescriptions,
    TitlesOnly,
}

fn outline_of(book: &Book, words: Words) -> Outline {
    Outline {
        version: VERSION,
        shape: shape(book.shape.as_ref()),
        chapters: kept(book)
            .into_iter()
            .map(|(c, quests)| OChapter {
                id: c.id.clone(),
                title: clean(c.title.as_ref()),
                icon: resource(c.icon.as_ref()),
                shape: shape(c.shape.as_ref()),
                images: c
                    .images
                    .iter()
                    .filter(|i| picture_ok(&i.file))
                    .take(book::MAX_IMAGES)
                    .map(|i| OImage {
                        file: i.file.clone(),
                        x: place(i.x),
                        y: place(i.y),
                        width: i.width.clamp(0.1, 64.0),
                        height: i.height.clamp(0.1, 64.0),
                        rotation: i.rotation.clamp(-360.0, 360.0),
                    })
                    .collect(),
                quests: quests
                    .into_iter()
                    .map(|q| OQuest {
                        id: q.id.clone(),
                        title: clean(q.title.as_ref()),
                        subtitle: if words == Words::TitlesOnly {
                            None
                        } else {
                            clean(q.subtitle.as_ref())
                        },
                        description: if words == Words::All {
                            clean(q.description.as_ref())
                        } else {
                            None
                        },
                        icon: resource(q.icon.as_ref()),
                        tasks: q
                            .tasks
                            .iter()
                            .filter(|t| id_ok(&t.id))
                            .take(book::MAX_TASKS)
                            .map(|t| OTask {
                                id: t.id.clone(),
                                kind: if kind_ok(&t.kind) {
                                    t.kind.clone()
                                } else {
                                    String::new()
                                },
                                item: resource(t.item.as_ref()),
                                count: t.count.clamp(1, MAX_COUNT),
                                title: clean(t.title.as_ref()),
                            })
                            .collect(),
                        dependencies: q
                            .dependencies
                            .iter()
                            .filter(|d| id_ok(d))
                            .take(book::MAX_DEPENDENCIES)
                            .cloned()
                            .collect(),
                        needs: needs_name(q.needs).to_owned(),
                        x: place(q.x),
                        y: place(q.y),
                        size: if q.size.is_finite() {
                            q.size.clamp(0.25, 4.0)
                        } else {
                            1.0
                        },
                        shape: shape(q.shape.as_ref()),
                        hidden: q.hidden,
                        optional: q.optional,
                    })
                    .collect(),
            })
            .collect(),
    }
}

/// The book as the host sends it, with its SHA-256 as the service will
/// name it; none when it has no quests or does not fit even with the
/// quests' titles only.
pub fn body(book: &Book) -> Option<(Vec<u8>, String)> {
    for words in [Words::All, Words::NoDescriptions, Words::TitlesOnly] {
        let outline = outline_of(book, words);
        if outline.chapters.iter().all(|c| c.quests.is_empty()) {
            return None;
        }
        // Through a JSON value, as the worlds client sends it, so the SHA-256
        // is the one the service computes.
        let bytes = serde_json::to_vec(&serde_json::to_value(&outline).ok()?).ok()?;
        if bytes.len() <= BOOK_MAX {
            let sha = hex::encode(Sha256::digest(&bytes));
            return Some((bytes, sha));
        }
    }
    None
}

fn checked(outline: &Outline) -> bool {
    let mut chapters = HashSet::new();
    let mut quests = HashSet::new();
    let fine_quest = |q: &OQuest| {
        id_ok(&q.id)
            && words_ok(q.title.as_ref())
            && words_ok(q.subtitle.as_ref())
            && words_ok(q.description.as_ref())
            && item_ok(q.icon.as_ref())
            && q.tasks.len() <= book::MAX_TASKS
            && q.tasks.iter().all(|t| {
                id_ok(&t.id)
                    && kind_ok(&t.kind)
                    && item_ok(t.item.as_ref())
                    && (1..=MAX_COUNT).contains(&t.count)
                    && words_ok(t.title.as_ref())
            })
            && q.dependencies.len() <= book::MAX_DEPENDENCIES
            && q.dependencies.iter().all(|d| id_ok(d))
            && needs_of(&q.needs).is_some()
            && within(q.x, -MAX_PLACE, MAX_PLACE)
            && within(q.y, -MAX_PLACE, MAX_PLACE)
            && within(q.size, 0.25, 4.0)
            && shape_ok(q.shape.as_ref())
    };
    if outline.version != VERSION
        || outline.chapters.len() > book::MAX_CHAPTERS
        || !shape_ok(outline.shape.as_ref())
    {
        return false;
    }
    for c in &outline.chapters {
        let fine = id_ok(&c.id)
            && chapters.insert(c.id.as_str())
            && words_ok(c.title.as_ref())
            && item_ok(c.icon.as_ref())
            && shape_ok(c.shape.as_ref())
            && c.images.len() <= book::MAX_IMAGES
            && c.images.iter().all(|i| {
                picture_ok(&i.file)
                    && within(i.x, -MAX_PLACE, MAX_PLACE)
                    && within(i.y, -MAX_PLACE, MAX_PLACE)
                    && within(i.width, 0.1, 64.0)
                    && within(i.height, 0.1, 64.0)
                    && within(i.rotation, -360.0, 360.0)
            });
        if !fine {
            return false;
        }
        for q in &c.quests {
            if !fine_quest(q) || !quests.insert(q.id.as_str()) || quests.len() > book::MAX_QUESTS {
                return false;
            }
        }
    }
    !quests.is_empty()
}

/// A book read back from the service, when it is exactly as the format says.
pub fn read(body: &[u8]) -> Option<Book> {
    if body.len() > BOOK_MAX {
        return None;
    }
    let outline: Outline = serde_json::from_slice(body).ok()?;
    if !checked(&outline) {
        return None;
    }
    Some(Book {
        shape: outline.shape,
        chapters: outline
            .chapters
            .into_iter()
            .map(|c| Chapter {
                id: c.id,
                title: c.title,
                icon: c.icon,
                shape: c.shape,
                images: c
                    .images
                    .into_iter()
                    .map(|i| Image {
                        file: i.file,
                        x: i.x,
                        y: i.y,
                        width: i.width,
                        height: i.height,
                        rotation: i.rotation,
                    })
                    .collect(),
                quests: c
                    .quests
                    .into_iter()
                    .map(|q| Quest {
                        needs: needs_of(&q.needs).unwrap_or(Needs::AllDone),
                        id: q.id,
                        title: q.title,
                        subtitle: q.subtitle,
                        description: q.description,
                        icon: q.icon,
                        tasks: q
                            .tasks
                            .into_iter()
                            .map(|t| Task {
                                id: t.id,
                                kind: t.kind,
                                item: t.item,
                                count: t.count,
                                title: t.title,
                            })
                            .collect(),
                        dependencies: q.dependencies,
                        x: q.x,
                        y: q.y,
                        size: q.size,
                        shape: q.shape,
                        hidden: q.hidden,
                        optional: q.optional,
                    })
                    .collect(),
            })
            .collect(),
    })
}

/// The quests of a book in the outline's order: chapters in turn, the
/// quests of each in turn, each once.
fn order(book: &Book) -> Vec<&Quest> {
    kept(book)
        .into_iter()
        .flat_map(|(_, quests)| quests)
        .collect()
}

/// The quests' titles in the book's order, as bitmaps count them.
pub fn titles(book: &Book) -> Vec<Option<String>> {
    order(book).into_iter().map(|q| q.title.clone()).collect()
}

/// A member's progress as the host sends it.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Bits {
    pub done: String,
    pub started: String,
    pub tasks: BTreeMap<String, u64>,
}

fn bitmap(quests: &[&Quest], set: impl Fn(&str) -> bool) -> String {
    let mut bytes = vec![0u8; quests.len().div_ceil(8)];
    for (i, q) in quests.iter().enumerate() {
        if set(&q.id) {
            bytes[i / 8] |= 1 << (i % 8);
        }
    }
    B64.encode(bytes)
}

/// A team's progress in `book` as bitmaps, with the tasks short of done of
/// the quests not done (the first [`MAX_TASK_PROGRESS`] in the book's order).
pub fn bits(book: &Book, progress: &Progress) -> Bits {
    let quests = order(book);
    let mut tasks = BTreeMap::new();
    'quests: for q in &quests {
        if progress.completed.contains(&q.id) {
            continue;
        }
        for t in &q.tasks {
            if !id_ok(&t.id) {
                continue;
            }
            let Some(&n) = progress.tasks.get(&t.id) else {
                continue;
            };
            if n > 0 && n < t.count {
                if tasks.len() >= MAX_TASK_PROGRESS {
                    break 'quests;
                }
                tasks.insert(t.id.clone(), n.min(MAX_COUNT));
            }
        }
    }
    Bits {
        done: bitmap(&quests, |id| progress.completed.contains(id)),
        started: bitmap(&quests, |id| progress.started.contains(id)),
        tasks,
    }
}

/// A member's progress read back: the bitmaps of `book`'s quests, exactly
/// as long as the book, and the tasks of it.
pub fn progress(book: &Book, bits: &Bits) -> Option<Progress> {
    let quests = order(book);
    let read = |text: &str| -> Option<Vec<u8>> {
        let bytes = B64.decode(text).ok()?;
        (bytes.len() == quests.len().div_ceil(8)).then_some(bytes)
    };
    let (done, started) = (read(&bits.done)?, read(&bits.started)?);
    let has = |bytes: &[u8], i: usize| bytes[i / 8] & (1 << (i % 8)) != 0;
    let pick = |bytes: &[u8]| {
        quests
            .iter()
            .enumerate()
            .filter(|(i, _)| has(bytes, *i))
            .map(|(_, q)| q.id.clone())
            .collect()
    };
    if bits.tasks.len() > MAX_TASK_PROGRESS {
        return None;
    }
    Some(Progress {
        completed: pick(&done),
        started: pick(&started),
        tasks: bits
            .tasks
            .iter()
            .filter(|(id, n)| id_ok(id) && (1..=MAX_COUNT).contains(*n))
            .map(|(id, n)| (id.clone(), *n))
            .collect(),
    })
}

/// The token a host sends for a member's team: the same for one team in
/// one room, and no way back to the team's UUID.
pub fn team_token(room: &str, team: &uuid::Uuid) -> String {
    let digest = Sha256::digest(format!("d132-team:{room}:{}", team.hyphenated()).as_bytes());
    hex::encode(&digest[..8])
}

#[cfg(test)]
mod tests {
    use super::*;

    fn quest(id: &str, title: &str) -> Quest {
        Quest {
            id: id.to_owned(),
            title: Some(title.to_owned()),
            subtitle: None,
            description: Some("Chop a tree.".to_owned()),
            icon: Some("minecraft:oak_log".to_owned()),
            tasks: vec![Task {
                id: format!("{:0>16}", format!("A{}", &id[15..])),
                kind: "item".to_owned(),
                item: Some("minecraft:oak_log".to_owned()),
                count: 16,
                title: None,
            }],
            dependencies: vec![],
            needs: Needs::OneDone,
            x: 1.0,
            y: -2.0,
            size: 1.0,
            shape: None,
            hidden: false,
            optional: false,
        }
    }

    fn book(quests: Vec<Quest>) -> Book {
        Book {
            shape: Some("circle".to_owned()),
            chapters: vec![Chapter {
                id: "1000000000000000".to_owned(),
                title: Some("Welcome".to_owned()),
                icon: None,
                shape: None,
                images: vec![Image {
                    file: "assets/ftbquests/textures/a.png".to_owned(),
                    x: 0.0,
                    y: 0.0,
                    width: 1.0,
                    height: 1.0,
                    rotation: 0.0,
                }],
                quests,
            }],
        }
    }

    /// The format's own example (`shared/quests-outline.md`) reads.
    #[cfg(dev_tree)] // its shared/ file stays in the development repository
    #[test]
    fn the_formats_example_reads() {
        let doc = include_str!("../../../shared/quests-outline.md");
        let example = doc
            .split("```json")
            .nth(1)
            .and_then(|rest| rest.split("```").next())
            .unwrap();
        let read = read(example.as_bytes()).expect("the example is a book");
        assert_eq!(read.chapters[0].quests[0].tasks[0].count, 16);
    }

    #[test]
    fn a_book_goes_cleaned_and_comes_back_as_sent() {
        let mut messy = book(vec![
            quest("0000000000000001", "  Getting\tstarted \u{202e}"),
            quest("0000000000000002", "Second"),
            quest("0000000000000001", "Twice"),
        ]);
        messy.chapters[0].quests[1].icon = Some("../../etc/passwd".to_owned());
        messy.chapters[0].quests[1].x = 1e9;
        messy.chapters[0].quests[1].title = Some("x".repeat(300));
        let (bytes, sha) = body(&messy).unwrap();
        assert_eq!(sha, hex::encode(Sha256::digest(&bytes)));
        let back = read(&bytes).unwrap();
        let quests = &back.chapters[0].quests;
        assert_eq!(quests.len(), 2);
        assert_eq!(quests[0].title.as_deref(), Some("Getting started"));
        assert_eq!(quests[0].needs, Needs::OneDone);
        assert_eq!(quests[1].icon, None);
        assert_eq!(quests[1].x, MAX_PLACE);
        assert_eq!(quests[1].title.as_ref().unwrap().chars().count(), MAX_TEXT);
        assert_eq!(back.chapters[0].images.len(), 1);
        assert_eq!(body(&book(vec![])), None);
    }

    #[test]
    fn junk_from_the_network_is_no_book() {
        let (bytes, _) = body(&book(vec![quest("0000000000000001", "A")])).unwrap();
        let fine: serde_json::Value = serde_json::from_slice(&bytes).unwrap();
        let with = |path: &str, value: serde_json::Value| {
            let mut v = fine.clone();
            *v.pointer_mut(path).unwrap() = value;
            serde_json::to_vec(&v).unwrap()
        };
        let q = "/chapters/0/quests/0";
        for junk in [
            with("/version", 2.into()),
            with(&format!("{q}/id"), "1".into()),
            with(&format!("{q}/title"), "a\nb".into()),
            with(&format!("{q}/needs"), "maybe".into()),
            with(&format!("{q}/icon"), "a:../b".into()),
            with(&format!("{q}/size"), 9.0.into()),
            with("/chapters/0/images/0/file", "assets/../x.png".into()),
            with("/chapters/0/quests", serde_json::json!([])),
            b"{\"version\":1,\"chapters\":[],\"extra\":1}".to_vec(),
            b"[]".to_vec(),
        ] {
            assert_eq!(read(&junk), None, "{}", String::from_utf8_lossy(&junk));
        }
        let mut big = bytes.clone();
        big.resize(BOOK_MAX + 1, b' ');
        assert_eq!(read(&big), None);
    }

    #[test]
    fn a_large_book_goes_without_descriptions_and_then_subtitles() {
        let long = "word ".repeat(39);
        let quests: Vec<Quest> = (1..=book::MAX_QUESTS)
            .map(|i| {
                let mut q = quest(&format!("{i:016X}"), &format!("Quest {i}"));
                q.subtitle = Some(long.clone());
                q.description = Some(long.clone());
                q
            })
            .collect();
        let (bytes, _) = body(&book(quests)).unwrap();
        assert!(bytes.len() <= BOOK_MAX);
        let back = read(&bytes).unwrap();
        let quests = &back.chapters[0].quests;
        assert!(
            quests
                .iter()
                .all(|q| q.description.is_none() && q.subtitle.is_none())
        );
        assert_eq!(quests[0].title.as_deref(), Some("Quest 1"));
        assert_eq!(back.chapters[0].quests.len(), book::MAX_QUESTS);
    }

    #[test]
    fn progress_goes_as_bitmaps_in_the_books_order() {
        let b = book((1..=10).map(|i| quest(&format!("{i:016X}"), "Q")).collect());
        let mut made = Progress::default();
        made.completed
            .extend(["0000000000000001", "000000000000000A"].map(str::to_owned));
        made.completed.insert("FFFFFFFFFFFFFFFF".to_owned()); // not in the book
        made.started.insert("0000000000000002".to_owned());
        made.tasks.insert("000000000000000A".to_owned(), 99); // the quest is done
        made.tasks
            .insert(b.chapters[0].quests[2].tasks[0].id.clone(), 5);
        made.tasks
            .insert(b.chapters[0].quests[3].tasks[0].id.clone(), 16); // complete
        let sent = bits(&b, &made);
        assert_eq!(B64.decode(&sent.done).unwrap(), [0b0000_0001, 0b0000_0010]);
        assert_eq!(sent.tasks.len(), 1);
        let back = progress(&b, &sent).unwrap();
        assert_eq!(back.completed.len(), 2);
        assert!(back.started.contains("0000000000000002"));
        assert_eq!(back.tasks.values().copied().collect::<Vec<_>>(), [5]);
        let short = Bits {
            done: B64.encode([1u8]),
            ..sent.clone()
        };
        assert_eq!(progress(&b, &short), None);

        let room = "4f0b2c3e-5a1d-4c7e-9f00-1234567890ab";
        let team = uuid::Uuid::from_u128(7);
        let token = team_token(room, &team);
        assert_eq!(token.len(), 16);
        assert_eq!(token, team_token(room, &team));
        assert_ne!(token, team_token(room, &uuid::Uuid::from_u128(8)));
        assert!(!token.contains(&team.simple().to_string()[..8]));
    }
}
