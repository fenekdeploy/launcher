//! A world's FTB Quests in the launcher: the installation's quest
//! book, chapter by chapter, with what the player's team did in the world,
//! which quests are open now and the quests' places on each chapter's map.
//! Read without the game, from the book in `config/ftbquests/quests/` and the
//! progress in the save's `ftbquests/` folder; names and icons of items come
//! from the same jars as the advancements'.

pub mod book;
pub mod outline;
pub mod progress;
pub mod snbt;
pub mod theme;

#[cfg(test)]
mod tests;

use std::collections::{BTreeMap, HashMap, HashSet};
use std::fs;
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex, PoisonError};
use std::time::SystemTime;

use serde::Serialize;

use crate::advancements::{self, Inputs, Part};
use book::{Book, Needs};
use progress::Progress;

/// Quests offered to do next, at most.
pub const NEXT: usize = 3;
/// Books with their words and icons kept in memory.
const REMEMBERED: usize = 4;

/// Where a quest stands for the player.
#[derive(Debug, Clone, Copy, Serialize, PartialEq, Eq)]
#[serde(rename_all = "snake_case")]
pub enum State {
    Done,
    /// Its dependencies are done: it can be done now.
    Open,
    Locked,
}

/// One quest as the page shows it.
#[derive(Debug, Clone, Serialize, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct Quest {
    pub id: String,
    /// None when the book names it nowhere.
    pub title: Option<String>,
    pub description: Option<String>,
    /// An ID of the world's `icons`.
    pub icon: Option<String>,
    pub state: State,
    /// Begun: some of its tasks are done (the map draws it so).
    pub started: bool,
    /// Tasks done of a quest with more than one.
    pub tasks: Option<(usize, usize)>,
    /// The tasks not done yet of an open quest with many, when each has a name.
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub left: Vec<Part>,
    /// The title of the quest it waits for, while locked.
    pub after: Option<String>,
    /// Quests of the same chapter it follows, for the lines of the map.
    pub dependencies: Vec<String>,
    pub x: f64,
    pub y: f64,
    pub size: f64,
    /// `circle`, `square`, `hexagon`… as the book draws it.
    pub shape: String,
    pub optional: bool,
}

/// A picture on a chapter's map.
#[derive(Debug, Clone, Serialize, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct Image {
    /// A key of the world's `pictures`.
    pub picture: String,
    pub x: f64,
    pub y: f64,
    pub width: f64,
    pub height: f64,
    pub rotation: f64,
}

/// One chapter of the book.
#[derive(Debug, Clone, Serialize, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct Chapter {
    pub id: String,
    pub title: String,
    pub icon: Option<String>,
    pub done: usize,
    pub total: usize,
    pub quests: Vec<Quest>,
    /// Pictures on its map whose files the installation has.
    pub images: Vec<Image>,
}

/// A world's quests.
#[derive(Debug, Clone, Serialize, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct WorldQuests {
    pub done: usize,
    pub total: usize,
    pub chapters: Vec<Chapter>,
    /// Up to [`NEXT`] open quests to do next, by ID.
    pub next: Vec<String>,
    /// Item ID to its icon as a `data:image/png` URL.
    pub icons: BTreeMap<String, String>,
    /// The world has quest progress of the player's team.
    pub played: bool,
    /// How the chapters' maps are drawn, when the installation has FTB
    /// Quests' textures.
    pub look: Option<theme::Look>,
    /// A chapter picture's file to it as a `data:image/png` URL.
    pub pictures: BTreeMap<String, String>,
    /// A single-player world played by several: each player and their count,
    /// to choose whose progress is shown; empty for one player.
    pub players: Vec<PlayerQuests>,
}

/// A book with the names and icons of its items, in one language.
#[derive(Debug)]
struct Described {
    book: Book,
    names: HashMap<String, String>,
    icons: BTreeMap<String, String>,
    look: Option<theme::Look>,
    pictures: BTreeMap<String, String>,
}

type Stamp = (PathBuf, u64, Option<SystemTime>);
type Key = (Vec<Stamp>, String);

static REMEMBER: Mutex<Vec<(Key, Arc<Described>)>> = Mutex::new(Vec::new());

fn stamp(path: &Path) -> Stamp {
    let meta = fs::symlink_metadata(path).ok();
    (
        path.to_path_buf(),
        meta.as_ref().map_or(0, fs::Metadata::len),
        meta.and_then(|m| m.modified().ok()),
    )
}

/// The files a described book depends on: the book's own and the jars.
fn key_of(game_dir: &Path, inputs: &Inputs) -> Key {
    let dir = game_dir.join("config/ftbquests/quests");
    let mut files: Vec<Stamp> = ["data.snbt", "chapter_groups.snbt", "chapters", "lang"]
        .iter()
        .map(|name| stamp(&dir.join(name)))
        .collect();
    for sub in ["chapters", "lang"] {
        if let Ok(entries) = fs::read_dir(dir.join(sub)) {
            let mut inner: Vec<Stamp> = entries
                .flatten()
                .take(1_000)
                .map(|e| stamp(&e.path()))
                .collect();
            inner.sort_by(|a, b| a.0.cmp(&b.0));
            files.extend(inner);
        }
    }
    files.extend(
        std::iter::once(&inputs.game_jar)
            .chain(&inputs.mod_jars)
            .map(|p| stamp(p)),
    );
    (files, inputs.language.clone())
}

fn describe(game_dir: &Path, inputs: &Inputs) -> Option<Arc<Described>> {
    let key = key_of(game_dir, inputs);
    described(key, game_dir, inputs, || {
        let code = advancements::game_language_code(inputs);
        book::read_book(game_dir, &code)
    })
}

/// A book that came from elsewhere (a room's host), described by the
/// jars of `inputs`; remembered by its SHA-256 and the jars.
fn describe_given(
    game_dir: &Path,
    inputs: &Inputs,
    sha256: &str,
    book: Book,
) -> Option<Arc<Described>> {
    let files = std::iter::once(&inputs.game_jar)
        .chain(&inputs.mod_jars)
        .map(|p| stamp(p))
        .collect();
    let key = (files, format!("{}#{sha256}", inputs.language));
    described(key, game_dir, inputs, || Some(book))
}

fn described(
    key: Key,
    game_dir: &Path,
    inputs: &Inputs,
    read: impl FnOnce() -> Option<Book>,
) -> Option<Arc<Described>> {
    {
        let remembered = REMEMBER.lock().unwrap_or_else(PoisonError::into_inner);
        if let Some((_, found)) = remembered.iter().find(|(k, _)| *k == key) {
            return Some(found.clone());
        }
    }
    let book = read()?;
    let mut items: Vec<String> = book
        .chapters
        .iter()
        .flat_map(|c| {
            c.icon.iter().cloned().chain(c.quests.iter().flat_map(|q| {
                q.icon
                    .iter()
                    .cloned()
                    .chain(q.tasks.iter().filter_map(|t| t.item.clone()))
            }))
        })
        .collect();
    items.sort();
    items.dedup();
    let looks = advancements::item_looks(inputs, &items);
    let (look, pictures) = map_look(game_dir, inputs, &book);
    let built = Arc::new(Described {
        book,
        names: looks.names,
        icons: looks.icons,
        look,
        pictures,
    });
    let mut remembered = REMEMBER.lock().unwrap_or_else(PoisonError::into_inner);
    remembered.retain(|(k, _)| *k != key);
    remembered.push((key, built.clone()));
    while remembered.len() > REMEMBERED {
        remembered.remove(0);
    }
    Some(built)
}

/// Largest side of a shape's or the background's texture.
const TEXTURE_SIDE: u32 = 512;
/// Largest side of a chapter's picture.
const PICTURE_SIDE: u32 = 1_024;

/// How the maps are drawn, from FTB Quests' theme and textures (a pack's
/// KubeJS assets first), and the chapters' pictures.
fn map_look(
    game_dir: &Path,
    inputs: &Inputs,
    book: &Book,
) -> (Option<theme::Look>, BTreeMap<String, String>) {
    use crate::advancements::sources::{MAX_PICTURE, picture_png};
    let first = [game_dir.join("kubejs")];
    let props = advancements::asset_files(
        inputs,
        &first,
        &[theme::THEME_FILE.to_owned()],
        theme::MAX_THEME,
    )
    .remove(theme::THEME_FILE)
    .and_then(|b| String::from_utf8(b).ok())
    .map(|t: String| theme::properties(&t))
    .unwrap_or_default();
    let background = theme::background(&props);
    let mut shapes: Vec<String> = book
        .chapters
        .iter()
        .flat_map(|c| {
            c.quests
                .iter()
                .filter_map(|q| q.shape.clone())
                .chain(c.shape.clone())
        })
        .chain(book.shape.clone())
        .chain(std::iter::once("circle".to_owned()))
        .collect();
    shapes.sort();
    shapes.dedup();
    shapes.truncate(32);
    let mut files: Vec<String> = shapes
        .iter()
        .flat_map(|s| {
            theme::SHAPE_PARTS
                .iter()
                .filter_map(|p| theme::shape_file(s, p))
        })
        .collect();
    files.extend(background.iter().map(|b| b.0.clone()));
    let images: Vec<String> = book
        .chapters
        .iter()
        .flat_map(|c| c.images.iter().map(|i| i.file.clone()))
        .collect();
    files.extend(images.iter().cloned());
    files.sort();
    files.dedup();
    let found = advancements::asset_files(inputs, &first, &files, MAX_PICTURE);
    let draw =
        |file: &str, side: u32| -> Option<String> { picture_png(found.get(file)?, side, false) };
    let drawn_shapes: BTreeMap<String, theme::Shape> = shapes
        .iter()
        .filter_map(|s| {
            let part = |p: &str| draw(&theme::shape_file(s, p)?, TEXTURE_SIDE);
            Some((
                s.clone(),
                theme::Shape {
                    shape: part("shape")?,
                    background: part("background")?,
                    outline: part("outline")?,
                },
            ))
        })
        .collect();
    let pictures: BTreeMap<String, String> = images
        .iter()
        .filter_map(|file| Some((file.clone(), draw(file, PICTURE_SIDE)?)))
        .collect();
    // Without FTB Quests' own textures there is nothing of the game's look.
    let look = (!drawn_shapes.is_empty()).then(|| {
        let (texture, tint, tile) = background
            .map_or((None, String::new(), 64), |(file, tint, tile)| {
                (draw(&file, TEXTURE_SIDE), tint, tile)
            });
        theme::Look {
            background: texture,
            tile,
            tint: if tint.is_empty() {
                "rgba(255, 255, 255, 1.000)".to_owned()
            } else {
                tint
            },
            colours: theme::colours(&props),
            shapes: drawn_shapes,
        }
    });
    (look, pictures)
}

/// The quests of the world `save` of an installation for `player`; none when
/// the installation has no FTB Quests book or is not installed.
pub fn world(
    game_dir: &Path,
    inputs: &Inputs,
    save: &Path,
    player: Option<&uuid::Uuid>,
) -> Option<WorldQuests> {
    let described = describe(game_dir, inputs)?;
    let progress = progress::read_progress(save, player);
    let played = progress.is_some();
    Some(view(&described, &progress.unwrap_or_default(), played))
}

/// Players of a world asked about at once, at most.
pub const MAX_PLAYERS: usize = 64;

/// A player of a world shared with friends and how far their team got.
#[derive(Debug, Clone, Serialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct PlayerQuests {
    pub nick: String,
    /// Quests their team did; none when the world has no progress of theirs.
    pub done: Option<usize>,
    /// The team's UUID: players of one party share it.
    pub team: Option<String>,
    /// The book shows this player's progress.
    pub shown: bool,
}

/// A world's quests for each of its players, and the whole book for one.
#[derive(Debug, Clone, Serialize, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct SharedQuests {
    pub players: Vec<PlayerQuests>,
    /// The book for the player asked about, by nick.
    pub quests: WorldQuests,
    /// When the room's host last sent that player's progress, in
    /// seconds; none when read from the world itself.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub updated: Option<i64>,
    /// Who of the players did each quest, by its ID, in the players' order
    /// the room's team view draws their heads on the map.
    #[serde(skip_serializing_if = "BTreeMap::is_empty")]
    pub done_by: BTreeMap<String, Vec<String>>,
}

/// Most quest and player pairs [`done_by`] keeps.
const MAX_DONE_BY: usize = 20_000;

/// Who of `players` (a nick and the quests their team did) did each quest of
/// `quests`, by quest ID; a quest nobody did is left out.
pub fn done_by<'a>(
    quests: &WorldQuests,
    players: impl IntoIterator<Item = (&'a str, &'a HashSet<String>)>,
) -> BTreeMap<String, Vec<String>> {
    let players: Vec<_> = players.into_iter().take(MAX_PLAYERS).collect();
    let mut found: BTreeMap<String, Vec<String>> = BTreeMap::new();
    let mut kept = 0;
    for quest in quests.chapters.iter().flat_map(|c| &c.quests) {
        for (nick, done) in &players {
            if kept >= MAX_DONE_BY {
                return found;
            }
            if done.contains(&quest.id) {
                found
                    .entry(quest.id.clone())
                    .or_default()
                    .push((*nick).to_owned());
                kept += 1;
            }
        }
    }
    found
}

/// The quests of the world `save`, played by `players` (a nick with the
/// UUIDs the world may know them by: the offline one of the nick, a Microsoft
/// profile's), and the book for `chosen`, one of the nicks; none when the
/// book in `game_dir` cannot be read. The game's FTB Teams keeps no nicks, so
/// a team no nick leads to is not shown.
pub fn shared(
    game_dir: &Path,
    inputs: &Inputs,
    save: &Path,
    players: &[(String, Vec<uuid::Uuid>)],
    chosen: &str,
) -> Option<SharedQuests> {
    let described = describe(game_dir, inputs)?;
    let teams = progress::teams(save);
    let team_of = |uuids: &[uuid::Uuid]| uuids.iter().find_map(|u| progress::team_of(&teams, u));
    let mut done: HashMap<uuid::Uuid, usize> = HashMap::new();
    let listed = players
        .iter()
        .take(MAX_PLAYERS)
        .map(|(nick, uuids)| {
            let team = team_of(uuids);
            PlayerQuests {
                nick: nick.clone(),
                done: team.map(|t| {
                    *done
                        .entry(t.id)
                        .or_insert_with(|| view(&described, &t.progress, true).done)
                }),
                team: team.map(|t| t.id.hyphenated().to_string()),
                shown: nick.eq_ignore_ascii_case(chosen),
            }
        })
        .collect();
    let team = players
        .iter()
        .take(MAX_PLAYERS)
        .find(|(nick, _)| nick.eq_ignore_ascii_case(chosen))
        .and_then(|(_, uuids)| team_of(uuids));
    let quests = match team {
        Some(t) => view(&described, &t.progress, true),
        None => view(&described, &Progress::default(), false),
    };
    let done = players
        .iter()
        .take(MAX_PLAYERS)
        .filter_map(|(nick, uuids)| team_of(uuids).map(|t| (nick.as_str(), &t.progress.completed)));
    Some(SharedQuests {
        players: listed,
        done_by: done_by(&quests, done),
        quests,
        updated: None,
    })
}

/// The book of `game_dir` as the quests' view reads it, for a room's host to
/// send.
pub fn book_of(game_dir: &Path, inputs: &Inputs) -> Option<Book> {
    describe(game_dir, inputs).map(|d| d.book.clone())
}

/// The team each player plays in, with its progress, by nick; players with
/// no team in `save` are left out.
pub fn teams_of(
    save: &Path,
    players: &[(String, Vec<uuid::Uuid>)],
) -> Vec<(String, uuid::Uuid, Progress)> {
    let teams = progress::teams(save);
    players
        .iter()
        .take(MAX_PLAYERS)
        .filter_map(|(nick, uuids)| {
            let team = uuids.iter().find_map(|u| progress::team_of(&teams, u))?;
            Some((nick.clone(), team.id, team.progress.clone()))
        })
        .collect()
}

/// A room's quests from what its host sent: `book` read back from
/// the service (its SHA-256 `sha256`) and the progress of one member, with
/// the names, icons and look of this computer's room installation (its game
/// folder and jars).
pub fn from_host(
    game_dir: &Path,
    inputs: &Inputs,
    sha256: &str,
    book: Book,
    progress: Option<&Progress>,
) -> Option<WorldQuests> {
    let described = describe_given(game_dir, inputs, sha256, book)?;
    Some(match progress {
        Some(p) => view(&described, p, true),
        None => view(&described, &Progress::default(), false),
    })
}

/// Names read from the game's `usercache.json`, at most.
const MAX_CACHED: usize = 1_000;
/// The largest `usercache.json` read.
const MAX_CACHE_FILE: u64 = 1 << 20;

/// The players of a save's quest teams by name: the names the game keeps in
/// `usercache.json` beside the saves (each player who joined the world, a
/// friend in a single-player world opened for friends too) and this
/// launcher's profiles. A UUID without a name is left out.
pub fn save_players(
    game_dir: &Path,
    save: &Path,
    known: &[(uuid::Uuid, String)],
) -> Vec<(String, Vec<uuid::Uuid>)> {
    let teams = progress::teams(save);
    if teams.is_empty() {
        return Vec::new();
    }
    let mut budget = MAX_CACHE_FILE;
    let cached: Vec<(uuid::Uuid, String)> =
        crate::storage::plain::open(game_dir, Path::new("usercache.json"))
            .ok()
            .flatten()
            .and_then(|file| book::read(file, MAX_CACHE_FILE, &mut budget))
            .and_then(|text| serde_json::from_str::<serde_json::Value>(&text).ok())
            .and_then(|v| v.as_array().cloned())
            .into_iter()
            .flatten()
            .take(MAX_CACHED)
            .filter_map(|entry| {
                let name = entry.get("name")?.as_str()?;
                let valid = (3..=16).contains(&name.len())
                    && name.bytes().all(|b| b.is_ascii_alphanumeric() || b == b'_');
                let uuid = uuid::Uuid::parse_str(entry.get("uuid")?.as_str()?).ok()?;
                valid.then(|| (uuid, name.to_owned()))
            })
            .collect();
    let name_of = |uuid: &uuid::Uuid| {
        known
            .iter()
            .chain(&cached)
            .find(|(u, _)| u == uuid)
            .map(|(_, n)| n.clone())
    };
    let mut out: Vec<(String, Vec<uuid::Uuid>)> = Vec::new();
    let mut uuids: Vec<uuid::Uuid> = Vec::new();
    for team in &teams {
        uuids.push(team.id);
        let mut players: Vec<uuid::Uuid> = team.players.iter().copied().collect();
        players.sort();
        uuids.extend(players);
    }
    for uuid in uuids {
        let Some(name) = name_of(&uuid) else {
            continue;
        };
        if let Some((_, list)) = out.iter_mut().find(|(n, _)| n.eq_ignore_ascii_case(&name)) {
            if !list.contains(&uuid) {
                list.push(uuid);
            }
        } else if out.len() < MAX_PLAYERS {
            out.push((name, vec![uuid]));
        }
    }
    out
}

fn view(described: &Described, progress: &Progress, played: bool) -> WorldQuests {
    let book = &described.book;
    let all: HashMap<&str, &book::Quest> = book
        .chapters
        .iter()
        .flat_map(|c| c.quests.iter().map(|q| (q.id.as_str(), q)))
        .collect();
    let done = |id: &str| progress.completed.contains(id);
    let started = |id: &str| done(id) || progress.started.contains(id);
    let name_of = |q: &book::Quest| -> Option<String> {
        q.title
            .clone()
            .or_else(|| q.tasks.iter().find_map(|t| t.title.clone()))
            .or_else(|| {
                q.tasks
                    .iter()
                    .filter_map(|t| t.item.as_ref())
                    .chain(q.icon.as_ref())
                    .find_map(|i| described.names.get(i).cloned())
            })
    };
    let mut used: HashSet<String> = HashSet::new();
    let mut chapters = Vec::new();
    for chapter in &book.chapters {
        let mut quests = Vec::new();
        for q in &chapter.quests {
            let is_done = done(&q.id);
            if q.hidden && !is_done {
                continue;
            }
            let known: Vec<&str> = q
                .dependencies
                .iter()
                .map(String::as_str)
                .filter(|d| all.contains_key(d))
                .collect();
            let open = known.is_empty()
                || match q.needs {
                    Needs::AllDone => known.iter().all(|d| done(d)),
                    Needs::OneDone => known.iter().any(|d| done(d)),
                    Needs::AllStarted => known.iter().all(|d| started(d)),
                    Needs::OneStarted => known.iter().any(|d| started(d)),
                };
            let state = if is_done {
                State::Done
            } else if open {
                State::Open
            } else {
                State::Locked
            };
            let task_done = |t: &book::Task| {
                is_done || progress.tasks.get(&t.id).is_some_and(|n| *n >= t.count)
            };
            let tasks = (q.tasks.len() > 1).then(|| {
                (
                    q.tasks.iter().filter(|t| task_done(t)).count(),
                    q.tasks.len(),
                )
            });
            let left: Vec<Part> = if state == State::Open && q.tasks.len() > 1 {
                let named: Option<Vec<Part>> = q
                    .tasks
                    .iter()
                    .filter(|t| !task_done(t))
                    .map(|t| {
                        let name = t.title.clone().or_else(|| {
                            t.item
                                .as_ref()
                                .and_then(|i| described.names.get(i).cloned())
                        })?;
                        Some(Part {
                            name,
                            icon: t.item.clone().filter(|i| described.icons.contains_key(i)),
                        })
                    })
                    .collect();
                named.unwrap_or_default()
            } else {
                Vec::new()
            };
            // A quest that shows only once done is never named or drawn before then.
            let shown: Vec<&str> = known
                .iter()
                .copied()
                .filter(|d| done(d) || all.get(d).is_none_or(|dq| !dq.hidden))
                .collect();
            let after = (state == State::Locked)
                .then(|| {
                    shown
                        .iter()
                        .filter(|d| !done(d))
                        .find_map(|d| all.get(d).and_then(|dq| name_of(dq)))
                })
                .flatten();
            let icon = q
                .icon
                .iter()
                .chain(q.tasks.iter().filter_map(|t| t.item.as_ref()))
                .find(|i| described.icons.contains_key(*i))
                .cloned();
            used.extend(icon.iter().cloned());
            used.extend(left.iter().filter_map(|p| p.icon.clone()));
            quests.push(Quest {
                id: q.id.clone(),
                title: name_of(q),
                description: q.subtitle.clone().or_else(|| q.description.clone()),
                icon,
                state,
                started: is_done
                    || progress.started.contains(&q.id)
                    || q.tasks
                        .iter()
                        .any(|t| progress.tasks.get(&t.id).is_some_and(|n| *n > 0)),
                tasks,
                left,
                after,
                dependencies: shown.iter().map(|d| (*d).to_owned()).collect(),
                x: q.x,
                y: q.y,
                size: q.size,
                shape: q
                    .shape
                    .clone()
                    .or_else(|| chapter.shape.clone())
                    .or_else(|| book.shape.clone())
                    .unwrap_or_else(|| "circle".to_owned()),
                optional: q.optional,
            });
        }
        if quests.is_empty() {
            continue;
        }
        let icon = chapter
            .icon
            .iter()
            .filter(|i| described.icons.contains_key(*i))
            .cloned()
            .chain(quests.iter().filter_map(|q| q.icon.clone()))
            .next();
        used.extend(icon.iter().cloned());
        chapters.push(Chapter {
            id: chapter.id.clone(),
            title: chapter.title.clone().unwrap_or_else(|| chapter.id.clone()),
            icon,
            done: quests.iter().filter(|q| q.state == State::Done).count(),
            total: quests.len(),
            quests,
            images: chapter
                .images
                .iter()
                .filter(|i| described.pictures.contains_key(&i.file))
                .map(|i| Image {
                    picture: i.file.clone(),
                    x: i.x,
                    y: i.y,
                    width: i.width,
                    height: i.height,
                    rotation: i.rotation,
                })
                .collect(),
        });
    }
    let next = next_quests(&chapters);
    WorldQuests {
        done: chapters.iter().map(|c| c.done).sum(),
        total: chapters.iter().map(|c| c.total).sum(),
        next,
        icons: described
            .icons
            .iter()
            .filter(|(id, _)| used.contains(*id))
            .map(|(id, png)| (id.clone(), png.clone()))
            .collect(),
        chapters,
        played,
        look: described.look.clone(),
        pictures: described.pictures.clone(),
        players: Vec::new(),
    }
}

/// Open quests to do next: the first of each chapter begun, in the book's
/// order, then the next ones of those chapters; the first chapter's when
/// none is begun. Optional quests come after the others of a chapter.
fn next_quests(chapters: &[Chapter]) -> Vec<String> {
    let begun: Vec<&Chapter> = chapters
        .iter()
        .filter(|c| c.done > 0 && c.done < c.total)
        .collect();
    let pool: Vec<&Chapter> = if begun.is_empty() {
        chapters
            .iter()
            .filter(|c| c.done < c.total)
            .take(1)
            .collect()
    } else {
        begun
    };
    let open: Vec<Vec<&Quest>> = pool
        .iter()
        .map(|c| {
            let mut open: Vec<&Quest> =
                c.quests.iter().filter(|q| q.state == State::Open).collect();
            open.sort_by_key(|q| q.optional);
            open
        })
        .collect();
    let mut out = Vec::new();
    for round in 0..NEXT {
        for quests in &open {
            if out.len() >= NEXT {
                return out;
            }
            if let Some(q) = quests.get(round) {
                out.push(q.id.clone());
            }
        }
    }
    out
}
