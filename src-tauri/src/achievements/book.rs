//! The book of the launcher's own achievements: the signed kind
//! `achievements` (`shared/achievements.json`), with the copy the launcher was
//! built with when there is no signed one or it breaks a rule. A signed copy
//! replaces the built-in one as a whole.
//!
//! `{about, groups: [{id, items: [{id, icon, rule}]}]}`. Ids are 1 to 40 of
//! `a-z`, `0-9` and `_`, unique across the book; an icon is a chat emote's id of
//! the same letters, shown when the launcher has no drawing of its own for the id
//! (`src/features/achievements/icons/`). A rule names one of the facts the launcher keeps
//! ([`Rule`]); counts are 1 to [`MAX_COUNT`].
//!
//! An achievement added after a launcher was built comes whole with the signed book
//! `ship: true` in the repository's copy has the signing step add
//! its words in every language the launcher's catalogs hold (`words: {<tag>: {name,
//! how}}`, `how` a message with `{count}`) and its drawings (`picture`, `moving`: WebP
//! in Base64). The launcher's own catalog words and drawings win where it has them.

use std::collections::BTreeMap;

use base64::Engine as _;

use serde_json::{Map, Value};

pub const KIND: &str = "achievements";
const BUILT_IN: &str = include_str!("../../../shared/achievements.json");

/// Groups in a book, at most.
pub const MAX_GROUPS: usize = 32;
/// Achievements in a book, at most.
pub const MAX_ITEMS: usize = 300;
/// The largest count a rule asks for.
pub const MAX_COUNT: u64 = 1_000_000;
/// Words one event rule counts, at most.
const MAX_WORDS: usize = 16;
/// Languages one achievement's words come in, at most, and how long they are.
const MAX_LANGUAGES: usize = 96;
const MAX_NAME: usize = 80;
const MAX_HOW: usize = 400;
/// A still drawing and a moving one, at most.
const MAX_PICTURE: usize = 64 * 1024;
const MAX_MOVING: usize = 256 * 1024;

/// What earns an achievement.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Rule {
    /// Games played to the end.
    Games(u64),
    /// Hours in the game, over all installations.
    Hours(u64),
    /// The longest run of days in a row with a game.
    Streak(u64),
    /// Different game versions played.
    Versions(u64),
    /// A version before `1.<below>` played (alpha, beta and older count too).
    OldVersion(u64),
    /// A snapshot, pre-release or release candidate played.
    Snapshot,
    /// Different mod loaders played.
    Loaders(u64),
    /// Mods in one installation.
    Mods(u64),
    /// Hours in installations that hold the mod of this id.
    ModHours(String, u64),
    /// A Fenek account signed in.
    Account,
    /// Friends in the Fenek friends list.
    Friends(u64),
    /// Times the launcher noted one of these words of a statistics area.
    Event {
        area: String,
        words: Vec<String>,
        count: u64,
    },
    /// Never earned by playing: the team gives it by hand (beta testers,
    /// bloggers), and the account brings it ([`super::account`]).
    Hand,
    /// New players who came by the player's own invite link and have played: only the
    /// friends service knows them, so it counts them and gives the achievement.
    Invites(u64),
}

impl Rule {
    /// Whether the account brings it (`grant/<id>`) and nothing here earns it.
    pub fn given(&self) -> bool {
        matches!(self, Self::Hand | Self::Invites(_))
    }

    /// The fact this rule reads ([`super::facts`]) and the value it needs.
    pub fn need(&self) -> (String, u64) {
        match self {
            Self::Games(n) => ("games".to_owned(), *n),
            Self::Hours(n) => ("hours".to_owned(), *n),
            Self::Streak(n) => ("streak".to_owned(), *n),
            Self::Versions(n) => ("versions".to_owned(), *n),
            Self::OldVersion(below) => (format!("old_version:{below}"), 1),
            Self::Snapshot => ("snapshot".to_owned(), 1),
            Self::Loaders(n) => ("loaders".to_owned(), *n),
            Self::Mods(n) => ("mods".to_owned(), *n),
            Self::ModHours(id, n) => (format!("mod_hours:{id}"), *n),
            Self::Account => ("account".to_owned(), 1),
            Self::Friends(n) => ("friends".to_owned(), *n),
            Self::Event { area, words, count } => {
                (format!("event:{area}:{}", words.join(",")), *count)
            }
            Self::Hand => ("hand".to_owned(), 1),
            Self::Invites(n) => ("invites".to_owned(), *n),
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Item {
    pub id: String,
    pub icon: String,
    /// For a simple one, the game's item its trophy shows (`minecraft:cake`);
    /// a hard one opens a cosmetic instead.
    pub trophy: Option<String>,
    pub rule: Rule,
    /// Its name and how it is earned, by language tag, for a launcher without them.
    pub words: BTreeMap<String, (String, String)>,
    /// Its drawing and moving drawing (WebP), for a launcher without them.
    pub picture: Option<Vec<u8>>,
    pub moving: Option<Vec<u8>>,
}

impl Item {
    /// Its words in `language` (a tag), else in its base language, else in the source one.
    pub fn words_in(&self, language: &str) -> Option<&(String, String)> {
        let base = language.split('-').next().unwrap_or(language);
        self.words
            .get(language)
            .or_else(|| self.words.get(base))
            .or_else(|| self.words.get("en"))
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Group {
    pub id: String,
    pub items: Vec<Item>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Book {
    pub groups: Vec<Group>,
}

impl Book {
    pub fn items(&self) -> impl Iterator<Item = &Item> {
        self.groups.iter().flat_map(|g| g.items.iter())
    }

    /// The `(area, word)` pairs an event rule counts.
    pub fn heard(&self, area: &str, word: &str) -> bool {
        self.items().any(|i| {
            matches!(&i.rule, Rule::Event { area: a, words, .. }
                if a == area && words.iter().any(|w| w == word))
        })
    }
}

/// An id, an icon, a mod id or a statistics word: 1 to 40 of `a-z0-9_`.
pub fn plain(text: &str) -> bool {
    (1..=40).contains(&text.len())
        && text
            .bytes()
            .all(|b| b.is_ascii_lowercase() || b.is_ascii_digit() || b == b'_')
}

/// A game's item id, `space:path`: 3 to 64 of `a-z`, `0-9`, `_`, `.`, `-`, `/`
/// and one colon.
pub fn game_item(text: &str) -> bool {
    (3..=64).contains(&text.len())
        && text
            .split_once(':')
            .is_some_and(|(space, path)| !space.is_empty() && !path.is_empty())
        && text.bytes().filter(|b| *b == b':').count() == 1
        && !text.contains("..")
        && text.bytes().all(|b| {
            b.is_ascii_lowercase()
                || b.is_ascii_digit()
                || matches!(b, b'_' | b'.' | b'-' | b'/' | b':')
        })
}

fn only(object: &Map<String, Value>, keys: &[&str]) -> bool {
    object.keys().all(|k| keys.contains(&k.as_str()))
}

fn count(object: &Map<String, Value>) -> Option<u64> {
    object
        .get("count")?
        .as_u64()
        .filter(|n| (1..=MAX_COUNT).contains(n))
}

fn text(object: &Map<String, Value>, key: &str) -> Option<String> {
    object
        .get(key)?
        .as_str()
        .filter(|t| plain(t))
        .map(str::to_owned)
}

/// A language tag of a catalog: `en`, `pt-BR`, `zh-Hans`.
fn tag(text: &str) -> bool {
    (2..=12).contains(&text.len())
        && text.bytes().all(|b| b.is_ascii_alphanumeric() || b == b'-')
        && text.as_bytes()[0].is_ascii_lowercase()
}

/// A line people read: no control characters, no markup, bounded.
fn line(value: &Value, most: usize) -> Option<String> {
    let text = value.as_str()?;
    (!text.trim().is_empty()
        && text.chars().count() <= most
        && !text.chars().any(|c| c.is_control() || c == '<' || c == '>'))
    .then(|| text.to_owned())
}

fn words(value: Option<&Value>) -> Option<BTreeMap<String, (String, String)>> {
    let Some(value) = value else {
        return Some(BTreeMap::new());
    };
    let languages = value.as_object()?;
    if languages.len() > MAX_LANGUAGES {
        return None;
    }
    languages
        .iter()
        .map(|(language, text)| {
            let o = text.as_object()?;
            if !tag(language) || !only(o, &["name", "how"]) {
                return None;
            }
            Some((
                language.clone(),
                (
                    line(o.get("name")?, MAX_NAME)?,
                    line(o.get("how")?, MAX_HOW)?,
                ),
            ))
        })
        .collect()
}

/// A WebP drawing in Base64; `Err` when it is there but not one.
fn picture(value: Option<&Value>, most: usize) -> Result<Option<Vec<u8>>, ()> {
    let Some(value) = value else {
        return Ok(None);
    };
    let text = value.as_str().ok_or(())?;
    if text.len() > most.div_ceil(3) * 4 {
        return Err(());
    }
    let bytes = base64::engine::general_purpose::STANDARD
        .decode(text)
        .map_err(|_| ())?;
    let webp = bytes.len() > 12 && &bytes[..4] == b"RIFF" && &bytes[8..12] == b"WEBP";
    (webp && bytes.len() <= most)
        .then_some(Some(bytes))
        .ok_or(())
}

fn rule(value: &Value) -> Option<Rule> {
    let o = value.as_object()?;
    let kind = o.get("kind")?.as_str()?;
    let counted = |make: fn(u64) -> Rule| {
        only(o, &["kind", "count"])
            .then(|| count(o))
            .flatten()
            .map(make)
    };
    match kind {
        "games" => counted(Rule::Games),
        "hours" => counted(Rule::Hours),
        "streak" => counted(Rule::Streak),
        "versions" => counted(Rule::Versions),
        "loaders" => counted(Rule::Loaders),
        "mods" => counted(Rule::Mods),
        "friends" => counted(Rule::Friends),
        "invites" => counted(Rule::Invites),
        "snapshot" => only(o, &["kind"]).then_some(Rule::Snapshot),
        "account" => only(o, &["kind"]).then_some(Rule::Account),
        "hand" => only(o, &["kind"]).then_some(Rule::Hand),
        "old_version" => {
            let below = o.get("below")?.as_u64().filter(|n| (1..=100).contains(n))?;
            only(o, &["kind", "below"]).then_some(Rule::OldVersion(below))
        }
        "mod_hours" => only(o, &["kind", "mod", "count"])
            .then(|| Some(Rule::ModHours(text(o, "mod")?, count(o)?)))
            .flatten(),
        "event" => {
            if !only(o, &["kind", "area", "words", "count"]) {
                return None;
            }
            let words = o.get("words")?.as_array()?;
            if words.is_empty() || words.len() > MAX_WORDS {
                return None;
            }
            let words = words
                .iter()
                .map(|w| w.as_str().filter(|w| plain(w)).map(str::to_owned))
                .collect::<Option<Vec<_>>>()?;
            Some(Rule::Event {
                area: text(o, "area")?,
                words,
                count: count(o)?,
            })
        }
        _ => None,
    }
}

/// The book in `data`, or none when anything breaks a rule.
pub fn read(data: &Value) -> Option<Book> {
    let object = data.as_object()?;
    if !only(object, &["about", "groups"]) {
        return None;
    }
    let groups = object.get("groups")?.as_array()?;
    if groups.is_empty() || groups.len() > MAX_GROUPS {
        return None;
    }
    let mut seen = std::collections::HashSet::new();
    let mut book = Book { groups: Vec::new() };
    for group in groups {
        let g = group.as_object()?;
        if !only(g, &["id", "items"]) {
            return None;
        }
        let id = text(g, "id")?;
        if !seen.insert(format!("group:{id}")) {
            return None;
        }
        let mut items = Vec::new();
        for item in g.get("items")?.as_array()? {
            let i = item.as_object()?;
            if !only(
                i,
                &[
                    "id", "icon", "trophy", "rule", "ship", "words", "picture", "moving",
                ],
            ) || i.get("ship").is_some_and(|s| !s.is_boolean())
            {
                return None;
            }
            let id = text(i, "id")?;
            if !seen.insert(id.clone()) || seen.len() > MAX_ITEMS + MAX_GROUPS {
                return None;
            }
            items.push(Item {
                id,
                icon: text(i, "icon")?,
                trophy: match i.get("trophy") {
                    None => None,
                    Some(t) => Some(t.as_str().filter(|t| game_item(t))?.to_owned()),
                },
                rule: rule(i.get("rule")?)?,
                words: words(i.get("words"))?,
                picture: picture(i.get("picture"), MAX_PICTURE).ok()?,
                moving: picture(i.get("moving"), MAX_MOVING).ok()?,
            });
        }
        if items.is_empty() {
            return None;
        }
        book.groups.push(Group { id, items });
    }
    (book.items().count() <= MAX_ITEMS).then_some(book)
}

/// The signed book when it holds and passes, else the built-in one.
pub fn current() -> Book {
    crate::signed_data::current(KIND)
        .and_then(|data| read(&data))
        .map(with_invites)
        .unwrap_or_else(built_in)
}

/// The signed book names the rule `invites` as `hand` for launchers that do not know it
/// (`scripts/achievements-signed.mjs`): it comes back from the built-in book.
pub(super) fn with_invites(mut book: Book) -> Book {
    let own = built_in();
    for item in book.groups.iter_mut().flat_map(|g| g.items.iter_mut()) {
        if item.rule == Rule::Hand
            && let Some(known) = own.items().find(|i| i.id == item.id)
            && matches!(known.rule, Rule::Invites(_))
        {
            item.rule = known.rule.clone();
        }
    }
    book
}

/// The book the launcher was built with.
pub fn built_in() -> Book {
    serde_json::from_str(BUILT_IN)
        .ok()
        .and_then(|data| read(&data))
        .unwrap_or(Book { groups: Vec::new() })
}
