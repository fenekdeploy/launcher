//! Titles and descriptions of advancements: text components, as the
//! game writes them, and the language files that give their words.
//!
//! Everything here comes from jars and datapacks, so it is bounded and kept as
//! plain words: formatting, click and hover parts are dropped, the game's `§`
//! colour codes are cut out, and a text never grows past [`MAX_TEXT`] chars.

use std::collections::{HashMap, HashSet};

use serde_json::Value;

/// The longest title or description kept, in chars.
pub const MAX_TEXT: usize = 200;
/// How deep a text component may nest.
const MAX_DEPTH: usize = 8;
/// Parts of one text component read, at most.
const MAX_PARTS: usize = 64;

/// A title or description before its language is known.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Text {
    /// Words given as they are.
    Plain(String),
    /// A key of the language files, with the words to use when no file has it.
    Key(String, Option<String>),
    /// Parts shown one after another.
    Joined(Vec<Text>),
}

impl Text {
    /// Reads a text component: a string, a list, or an object with `text` or
    /// `translate` (and `extra`). Anything else gives no text.
    pub fn parse(value: &Value) -> Option<Text> {
        let mut parts = 0;
        parse(value, 0, &mut parts)
    }

    /// The keys this text needs from the language files.
    pub fn keys<'a>(&'a self, into: &mut HashSet<&'a str>) {
        match self {
            Text::Plain(_) => {}
            Text::Key(key, _) => {
                into.insert(key);
            }
            Text::Joined(parts) => parts.iter().for_each(|p| p.keys(into)),
        }
    }

    /// Whether a key in it is in no file and has no fallback: the game then
    /// shows the bare key.
    pub fn missing(&self, words: &HashMap<String, String>) -> bool {
        match self {
            Text::Plain(_) => false,
            Text::Key(key, fallback) => fallback.is_none() && !words.contains_key(key),
            Text::Joined(parts) => parts.iter().any(|p| p.missing(words)),
        }
    }

    /// The words, with keys looked up in `words`; a key no file has shows its
    /// fallback or the key itself, as in the game.
    pub fn resolve(&self, words: &HashMap<String, String>) -> String {
        let mut out = String::new();
        self.write(words, &mut out);
        clean(&out)
    }

    fn write(&self, words: &HashMap<String, String>, out: &mut String) {
        if out.chars().count() > MAX_TEXT {
            return;
        }
        match self {
            Text::Plain(text) => out.push_str(text),
            Text::Key(key, fallback) => match words.get(key) {
                // Arguments are not given in advancements; their places are dropped.
                Some(found) => out.push_str(&found.replace("%s", "").replace("%1$s", "")),
                None => out.push_str(fallback.as_deref().unwrap_or(key)),
            },
            Text::Joined(parts) => parts.iter().for_each(|p| p.write(words, out)),
        }
    }
}

fn parse(value: &Value, depth: usize, parts: &mut usize) -> Option<Text> {
    *parts += 1;
    if depth > MAX_DEPTH || *parts > MAX_PARTS {
        return None;
    }
    match value {
        Value::String(text) => Some(Text::Plain(bounded(text))),
        Value::Number(n) => Some(Text::Plain(n.to_string())),
        Value::Bool(b) => Some(Text::Plain(b.to_string())),
        Value::Array(items) => {
            let list: Vec<Text> = items
                .iter()
                .take(MAX_PARTS)
                .filter_map(|item| parse(item, depth + 1, parts))
                .collect();
            (!list.is_empty()).then_some(Text::Joined(list))
        }
        Value::Object(map) => {
            let head = if let Some(key) = map.get("translate").and_then(Value::as_str) {
                let fallback = map.get("fallback").and_then(Value::as_str).map(bounded);
                Some(Text::Key(bounded(key), fallback))
            } else {
                map.get("text").and_then(|t| parse(t, depth + 1, parts))
            };
            let extra: Vec<Text> = map
                .get("extra")
                .and_then(Value::as_array)
                .into_iter()
                .flatten()
                .take(MAX_PARTS)
                .filter_map(|item| parse(item, depth + 1, parts))
                .collect();
            match (head, extra.is_empty()) {
                (head, true) => head,
                (Some(head), false) => {
                    let mut all = vec![head];
                    all.extend(extra);
                    Some(Text::Joined(all))
                }
                (None, false) => Some(Text::Joined(extra)),
            }
        }
        Value::Null => None,
    }
}

/// At most a little more than [`MAX_TEXT`] chars of `text`.
/// A title made from an advancement ID for one whose words no file has:
/// `farmersdelight:main/cook_rice` gives «Cook rice».
pub fn from_id(id: &str) -> String {
    let last = id.rsplit(['/', ':']).next().unwrap_or(id);
    let words = last.replace(['_', '-', '.'], " ");
    let words = words.split_whitespace().collect::<Vec<_>>().join(" ");
    let mut chars = words.chars();
    match chars.next() {
        Some(first) => clean(&(first.to_uppercase().collect::<String>() + chars.as_str())),
        None => clean(id),
    }
}

fn bounded(text: &str) -> String {
    text.chars().take(MAX_TEXT * 2).collect()
}

/// Plain words to show: the game's `§` codes cut out, controls and
/// direction marks dropped, spaces folded, at most [`MAX_TEXT`] chars.
pub fn clean(text: &str) -> String {
    let mut out = String::new();
    let mut chars = text.chars();
    let mut space = false;
    while let Some(c) = chars.next() {
        if c == '§' {
            chars.next();
            continue;
        }
        if c.is_whitespace() {
            space = !out.is_empty();
            continue;
        }
        if c.is_control() || is_direction_mark(c) {
            continue;
        }
        if space {
            out.push(' ');
            space = false;
        }
        out.push(c);
    }
    if out.chars().count() > MAX_TEXT {
        out = out.chars().take(MAX_TEXT - 1).collect();
        out.push('…');
    }
    out
}

/// Marks that would turn the text around the words on the page.
fn is_direction_mark(c: char) -> bool {
    matches!(
        c,
        '\u{200e}' | '\u{200f}' | '\u{061c}' | '\u{202a}'..='\u{202e}' | '\u{2066}'..='\u{2069}'
    )
}

/// Takes from a language file the words of `wanted` keys into `words`
/// (without replacing what is there when `keep` is set). A JSON object of
/// strings since 1.13, `key=value` lines before.
pub fn read_language(
    bytes: &[u8],
    json: bool,
    wanted: &HashSet<&str>,
    words: &mut HashMap<String, String>,
    keep: bool,
) {
    let mut put = |key: &str, value: &str| {
        if wanted.contains(key) && !(keep && words.contains_key(key)) {
            words.insert(key.to_owned(), bounded(value));
        }
    };
    if json {
        if let Ok(Value::Object(map)) = serde_json::from_slice::<Value>(bytes) {
            for (key, value) in &map {
                if let Some(value) = value.as_str() {
                    put(key, value);
                }
            }
        }
    } else {
        let text = String::from_utf8_lossy(bytes);
        for line in text.lines() {
            if line.starts_with('#') {
                continue;
            }
            if let Some((key, value)) = line.split_once('=') {
                put(key.trim(), value);
            }
        }
    }
}

/// The game's name of a language for the launcher's (BCP 47) one: `de` is
/// `de_de`, `pt-BR` is `pt_br`. A language the game names otherwise is
/// listed; for the rest the first file of the language in `known` is taken.
pub fn game_language(tag: &str, known: &[String]) -> Option<String> {
    let lower = tag.to_ascii_lowercase();
    let named = match lower.as_str() {
        // The game's own language, in its jar only: never in the index's list.
        "en" | "en-us" => Some("en_us"),
        "ar" => Some("ar_sa"),
        "uk" => Some("uk_ua"),
        "be" => Some("be_by"),
        "kk" => Some("kk_kz"),
        "ja" => Some("ja_jp"),
        "ko" => Some("ko_kr"),
        "zh" | "zh-hans" | "zh-cn" => Some("zh_cn"),
        "zh-hant" | "zh-tw" => Some("zh_tw"),
        "es-419" => Some("es_mx"),
        "pt" => Some("pt_pt"),
        "sv" => Some("sv_se"),
        "cs" => Some("cs_cz"),
        "el" => Some("el_gr"),
        "he" => Some("he_il"),
        "fa" => Some("fa_ir"),
        "hi" => Some("hi_in"),
        "vi" => Some("vi_vn"),
        "da" => Some("da_dk"),
        "et" => Some("et_ee"),
        "ka" => Some("ka_ge"),
        "hy" => Some("hy_am"),
        "sr" => Some("sr_sp"),
        _ => None,
    };
    if let Some(name) = named {
        return Some(name.to_owned());
    }
    let mut parts = lower.split('-');
    let language = parts.next()?;
    if !(2..=3).contains(&language.len()) || !language.bytes().all(|b| b.is_ascii_lowercase()) {
        return None;
    }
    if let Some(region) = parts.find(|p| p.len() == 2) {
        let name = format!("{language}_{region}");
        if known.contains(&name) {
            return Some(name);
        }
    }
    let same = format!("{language}_{language}");
    if known.contains(&same) {
        return Some(same);
    }
    known
        .iter()
        .filter(|k| k.split('_').next() == Some(language))
        .min()
        .cloned()
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn the_games_own_english_is_never_taken_for_another() {
        let known = ["en_au".to_owned(), "en_gb".to_owned()];
        assert_eq!(game_language("en-us", &known).as_deref(), Some("en_us"));
        assert_eq!(game_language("en-gb", &known).as_deref(), Some("en_gb"));
    }

    fn words(pairs: &[(&str, &str)]) -> HashMap<String, String> {
        pairs
            .iter()
            .map(|(k, v)| ((*k).to_owned(), (*v).to_owned()))
            .collect()
    }

    #[test]
    fn components_become_plain_words() {
        let w = words(&[("advancements.story.mine_diamond.title", "Алмазы!")]);
        let key =
            Text::parse(&json!({"translate": "advancements.story.mine_diamond.title"})).unwrap();
        assert_eq!(key.resolve(&w), "Алмазы!");
        let plain = Text::parse(&json!("§6Gold§r  rush\n")).unwrap();
        assert_eq!(plain.resolve(&w), "Gold rush");
        let joined = Text::parse(&json!({"text": "A", "extra": ["B", {"text": "C",
            "clickEvent": {"action": "open_url", "value": "https://x"}}]}))
        .unwrap();
        assert_eq!(joined.resolve(&w), "ABC");
        let missing = Text::parse(&json!({"translate": "mod.a.title", "fallback": "Fb"})).unwrap();
        assert_eq!(missing.resolve(&w), "Fb");
        let bare = Text::parse(&json!({"translate": "mod.b.title"})).unwrap();
        assert_eq!(bare.resolve(&w), "mod.b.title");
    }

    #[test]
    fn names_come_from_ids_where_no_words_are() {
        assert_eq!(from_id("farmersdelight:main/cook_rice"), "Cook rice");
        assert_eq!(from_id("mod:a/b-c.d"), "B c d");
        assert_eq!(from_id("mod:__"), "mod:__");
        let w = words(&[]);
        assert!(
            Text::parse(&json!({"translate": "x.title"}))
                .unwrap()
                .missing(&w)
        );
        assert!(
            !Text::parse(&json!({"translate": "x", "fallback": "X"}))
                .unwrap()
                .missing(&w)
        );
        assert!(!Text::parse(&json!("Plain")).unwrap().missing(&w));
    }

    #[test]
    fn junk_and_deep_components_are_bounded() {
        assert!(Text::parse(&json!(null)).is_none());
        assert!(Text::parse(&json!({"color": "red"})).is_none());
        let mut deep = json!("x");
        for _ in 0..100 {
            deep = json!({"text": "", "extra": [deep]});
        }
        let text = Text::parse(&deep).map(|t| t.resolve(&HashMap::new()));
        assert!(text.unwrap_or_default().len() <= 1);
        let long = "я".repeat(10_000);
        let shown = Text::parse(&json!(long)).unwrap().resolve(&HashMap::new());
        assert_eq!(shown.chars().count(), MAX_TEXT);
        let wide = json!(vec![json!("ab"); 10_000]);
        let shown = Text::parse(&wide).unwrap().resolve(&HashMap::new());
        assert!(shown.chars().count() <= MAX_TEXT);
        let marks = Text::parse(&json!("a\u{202e}b\u{2066}c\u{0007}")).unwrap();
        assert_eq!(marks.resolve(&HashMap::new()), "abc");
    }

    #[test]
    fn language_files_give_only_wanted_words() {
        let wanted: HashSet<&str> = ["a.title", "b.title"].into_iter().collect();
        let mut w = HashMap::new();
        read_language(
            br#"{"a.title":"A","x":"X","b.title":7}"#,
            true,
            &wanted,
            &mut w,
            false,
        );
        assert_eq!(w.len(), 1);
        read_language(b"# c\nb.title=B=b\nzzz\n", false, &wanted, &mut w, false);
        assert_eq!(w["b.title"], "B=b");
        read_language(br#"{"a.title":"Other"}"#, true, &wanted, &mut w, true);
        assert_eq!(w["a.title"], "A");
        read_language(b"\xff\xfe junk", true, &wanted, &mut w, false);
        read_language(b"\xff\xfe=junk", false, &wanted, &mut w, false);
        assert_eq!(w.len(), 2);
    }

    #[test]
    fn launcher_languages_map_to_the_games() {
        let known: Vec<String> = [
            "de_de", "pt_br", "pt_pt", "es_es", "es_ar", "fr_ca", "fr_fr",
        ]
        .map(str::to_owned)
        .to_vec();
        // Not in `known`: the game's own files have it under its name.
        assert_eq!(game_language("ru", &known), None);
        let with_ru = vec!["ru_ru".to_owned()];
        assert_eq!(game_language("ru", &with_ru).as_deref(), Some("ru_ru"));
        assert_eq!(game_language("en", &known).as_deref(), Some("en_us"));
        assert_eq!(game_language("ar", &known).as_deref(), Some("ar_sa"));
        assert_eq!(game_language("de", &known).as_deref(), Some("de_de"));
        assert_eq!(game_language("pt-BR", &known).as_deref(), Some("pt_br"));
        assert_eq!(game_language("fr", &known).as_deref(), Some("fr_fr"));
        assert_eq!(game_language("es", &known).as_deref(), Some("es_es"));
        assert_eq!(game_language("../x", &known), None);
        assert_eq!(game_language("tlh", &known), None);
    }
}
