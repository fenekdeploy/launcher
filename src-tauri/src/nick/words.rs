//! The words free nicks are made of, and the first names behind the quiet
//! hint against a real name and age: the signed kind `nick-words`
//! (`shared/nick-words.json`), with the copy the launcher was built with when
//! there is no signed one or it breaks a rule. A signed copy replaces the
//! built-in one as a whole.
//!
//! `{about, adjectives, nouns, stop, names}`: adjectives and nouns are 2 to 10
//! ASCII letters, written as they go into a nick (`Swift`, `Fox`); stop words
//! (a joined nick must not hold one) are 3 to 16 lower-case ASCII letters, and
//! names 4 to 16. Every list holds at most [`MAX_ENTRIES`].

use serde_json::Value;

use super::api::is_nick;

pub const KIND: &str = "nick-words";
pub const MAX_ENTRIES: usize = 2_000;
const BUILT_IN: &str = include_str!("../../../shared/nick-words.json");

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Words {
    pub adjectives: Vec<String>,
    pub nouns: Vec<String>,
    pub stop: Vec<String>,
    pub names: Vec<String>,
}

fn list(
    object: &serde_json::Map<String, Value>,
    key: &str,
    ok: fn(&str) -> bool,
) -> Option<Vec<String>> {
    let items = object.get(key)?.as_array()?;
    if items.len() > MAX_ENTRIES {
        return None;
    }
    items
        .iter()
        .map(|v| v.as_str().filter(|s| ok(s)).map(str::to_owned))
        .collect()
}

fn part(word: &str) -> bool {
    (2..=10).contains(&word.len()) && word.bytes().all(|b| b.is_ascii_alphabetic())
}

fn lower(word: &str) -> bool {
    (3..=16).contains(&word.len()) && word.bytes().all(|b| b.is_ascii_lowercase())
}

/// A first name is 4 letters or more: shorter ones sit inside too many words.
fn name(word: &str) -> bool {
    word.len() >= 4 && lower(word)
}

/// The lists of one `data`, or none when anything breaks a rule.
pub fn read(data: &Value) -> Option<Words> {
    let object = data.as_object()?;
    if object.keys().any(|k| {
        !matches!(
            k.as_str(),
            "about" | "adjectives" | "nouns" | "stop" | "names"
        )
    }) {
        return None;
    }
    let words = Words {
        adjectives: list(object, "adjectives", part)?,
        nouns: list(object, "nouns", part)?,
        stop: list(object, "stop", lower)?,
        names: list(object, "names", name)?,
    };
    (!words.adjectives.is_empty() && !words.nouns.is_empty()).then_some(words)
}

/// The signed lists when they hold and pass, else the built-in ones.
pub fn current() -> Words {
    crate::signed_data::current(KIND)
        .and_then(|data| read(&data))
        .or_else(|| read(&serde_json::from_str(BUILT_IN).ok()?))
        .unwrap_or_else(|| Words {
            adjectives: vec!["Swift".into()],
            nouns: vec!["Fox".into()],
            stop: Vec::new(),
            names: Vec::new(),
        })
}

/// A random number below `n` (n > 0).
fn below(n: usize) -> usize {
    let mut bytes = [0u8; 8];
    if getrandom::fill(&mut bytes).is_err() {
        return 0;
    }
    (u64::from_le_bytes(bytes) % n as u64) as usize
}

impl Words {
    /// Holds a stop word anywhere, whatever the case.
    pub fn rude(&self, nick: &str) -> bool {
        let lower = nick.to_ascii_lowercase();
        self.stop.iter().any(|w| lower.contains(w.as_str()))
    }

    /// Looks like a first name with an age or a year (`Masha_2015`, `ivan12`):
    /// a hint only, never a refusal.
    pub fn personal(&self, nick: &str) -> bool {
        let lower = nick.to_ascii_lowercase();
        let digits: Vec<&str> = lower
            .split(|c: char| !c.is_ascii_digit())
            .filter(|d| !d.is_empty())
            .collect();
        let age_or_year = digits.iter().any(|d| {
            d.len() <= 2 || (d.len() == 4 && (d.starts_with("19") || d.starts_with("20")))
        });
        age_or_year && self.names.iter().any(|n| lower.contains(n.as_str()))
    }

    /// One nick made of the words: `SwiftFox`, `SwiftFox_42` or `Fox42`; none
    /// when this pick breaks the rule or holds a stop word.
    pub fn one(&self) -> Option<String> {
        let adjective = &self.adjectives[below(self.adjectives.len())];
        let noun = &self.nouns[below(self.nouns.len())];
        let number = 10 + below(90);
        let nick = match below(3) {
            0 => format!("{adjective}{noun}"),
            1 => format!("{adjective}{noun}_{number}"),
            _ => format!("{noun}{number}"),
        };
        (is_nick(&nick) && !self.rude(&nick)).then_some(nick)
    }

    /// Up to `n` different nicks to ask Minecraft about.
    pub fn candidates(&self, n: usize) -> Vec<String> {
        let mut out: Vec<String> = Vec::new();
        for _ in 0..n * 8 {
            if out.len() == n {
                break;
            }
            if let Some(nick) = self.one()
                && !out.iter().any(|o| o.eq_ignore_ascii_case(&nick))
            {
                out.push(nick);
            }
        }
        out
    }
}
