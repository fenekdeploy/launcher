//! The nested jars a mod's own lists name: a loader opens such a file whatever it is
//! called and whatever it begins with.

use std::collections::HashSet;
use std::io::{Read, Seek};

/// The most a jar list's file is read to find the jars it names; a larger one is
/// not read.
const MAX_JAR_LIST: u64 = 1024 * 1024;
/// Forge's and NeoForge's list. Only a build tool writes it, as plain JSON.
const JARJAR: &str = "meta-inf/jarjar/metadata.json";
/// The files where a loader finds the nested jars it opens, as [`jar_path`] writes them.
const JAR_LISTS: [&str; 3] = ["fabric.mod.json", "quilt.mod.json", JARJAR];

/// What the jar lists of an archive name.
#[derive(Default)]
pub struct Listed {
    /// Every quoted string of the lists, however long, as an entry path ([`jar_path`]):
    /// a loader opens a nested jar by the path its list names, whatever it is called or
    /// begins with, and the lists are not parsed (a loader reads what a strict
    /// parser refuses, and a key written twice).
    pub names: HashSet<String>,
    /// What reading the lists cost.
    pub read: u64,
    /// A list that was there but not read whole (past its bound, or a read error), or
    /// that a loader may read another way than it is read here.
    pub unread: bool,
}

/// The strings of the archive's jar lists, each as an entry path.
pub fn listed_jars<R: Read + Seek>(zip: &mut zip::ZipArchive<R>) -> Listed {
    let mut listed = Listed::default();
    // By the path a loader finds them under, not by the name as it is written.
    let lists: Vec<(usize, bool)> = zip
        .file_names_raw()
        .enumerate()
        .filter_map(|(i, name)| {
            let path = jar_path(&String::from_utf8_lossy(name));
            JAR_LISTS
                .contains(&path.as_str())
                .then_some((i, path == JARJAR))
        })
        .collect();
    for (index, jarjar) in lists {
        let left = MAX_JAR_LIST.saturating_sub(listed.read);
        let mut bytes = Vec::new();
        let read = zip
            .by_index(index)
            .is_ok_and(|entry| entry.take(left + 1).read_to_end(&mut bytes).is_ok());
        listed.read = listed.read.saturating_add(bytes.len() as u64);
        if !read || bytes.len() as u64 > left {
            listed.unread = true;
            continue;
        }
        let (texts, plain) = quoted_strings(&bytes);
        if !plain || jarjar && !reads_one_way(&bytes, &texts) {
            listed.unread = true;
        }
        listed.names.extend(texts.iter().map(|text| jar_path(text)));
    }
    listed
}

/// Forge's list, as far as the paths go: each jar gives its own once, as a string.
#[derive(serde::Deserialize)]
struct JarJar {
    #[serde(default, rename = "jars")]
    _jars: Vec<JarJarEntry>,
}

#[derive(serde::Deserialize)]
struct JarJarEntry {
    #[serde(rename = "path")]
    _path: String,
}

/// Whether Forge finds in its list the strings (`texts`) that [`quoted_strings`] does. Its
/// own reader also reads letters past ASCII by the system's table, takes other values for a
/// path, and walks a path back up; no build tool writes any of these.
fn reads_one_way(list: &[u8], texts: &[String]) -> bool {
    let list = list.strip_prefix(b"\xEF\xBB\xBF").unwrap_or(list);
    list.is_ascii()
        && serde_json::from_slice::<JarJar>(list).is_ok()
        && !texts
            .iter()
            .any(|text| text.split(['/', '\\']).any(|part| part == ".."))
}

/// Every string in double quotes, with JSON's escapes undone (`\uXXXX`
/// and `\/` included); an unpaired surrogate becomes U+FFFD. And whether these are all the
/// strings any reader finds: not with a comment, other quotes or none, an escape JSON does
/// not have, or a string left open. Line breaks inside strings and commas too many are fine,
/// since mods' own descriptions have them.
fn quoted_strings(bytes: &[u8]) -> (Vec<String>, bool) {
    let text = String::from_utf8_lossy(bytes);
    let mut out = Vec::new();
    let mut plain = true;
    let mut word = String::new();
    let mut chars = text.strip_prefix('\u{feff}').unwrap_or(&text).chars();
    loop {
        let c = chars.next();
        if let Some(c) = c.filter(|c| c.is_ascii_alphanumeric() || matches!(c, '+' | '-' | '.')) {
            word.push(c);
            continue;
        }
        plain &= matches!(word.as_str(), "" | "true" | "false" | "null")
            || word.starts_with(|c: char| c == '-' || c.is_ascii_digit())
                && word.parse::<f64>().is_ok();
        word.clear();
        match c {
            None => break,
            Some('"') => {}
            Some(c) => {
                plain &= matches!(
                    c,
                    '{' | '}' | '[' | ']' | ':' | ',' | ' ' | '\t' | '\r' | '\n'
                );
                continue;
            }
        }
        let mut s = String::new();
        let mut pending_high: Option<u32> = None;
        let mut closed = false;
        while let Some(c) = chars.next() {
            let unit = match c {
                '"' => {
                    closed = true;
                    break;
                }
                '\\' => match chars.next() {
                    Some('u') => {
                        let hex: String = chars.by_ref().take(4).collect();
                        plain &= hex.len() == 4 && hex.bytes().all(|b| b.is_ascii_hexdigit());
                        u32::from_str_radix(&hex, 16).ok()
                    }
                    Some('n') => Some('\n' as u32),
                    Some('t') => Some('\t' as u32),
                    Some('r') => Some('\r' as u32),
                    Some('b') => Some(8),
                    Some('f') => Some(12),
                    Some(other) => {
                        plain &= matches!(other, '"' | '\\' | '/');
                        Some(other as u32)
                    }
                    None => None,
                },
                other => Some(other as u32),
            };
            let Some(unit) = unit else {
                continue;
            };
            if let Some(high) = pending_high.take() {
                if (0xdc00..0xe000).contains(&unit) {
                    let joined = 0x10000 + ((high - 0xd800) << 10) + (unit - 0xdc00);
                    s.push(char::from_u32(joined).unwrap_or('\u{fffd}'));
                    continue;
                }
                s.push('\u{fffd}');
            }
            if (0xd800..0xdc00).contains(&unit) {
                pending_high = Some(unit);
            } else {
                s.push(char::from_u32(unit).unwrap_or('\u{fffd}'));
            }
        }
        if pending_high.is_some() {
            s.push('\u{fffd}');
        }
        plain &= closed;
        out.push(s);
    }
    (out, plain)
}

/// A path as a loader resolves it in the jar: lowercased, without empty or `.`
/// parts, each `..` taken back with the part before it. An entry for one version of Java
/// (`META-INF/versions/<number>/`) goes by the path it stands in for, as Java finds it.
pub fn jar_path(path: &str) -> String {
    let lower = path.to_ascii_lowercase();
    let mut parts: Vec<&str> = Vec::new();
    for part in lower.split(['/', '\\']) {
        match part {
            "" | "." => {}
            ".." => {
                parts.pop();
            }
            _ => parts.push(part),
        }
    }
    if let ["meta-inf", "versions", number, _, ..] = parts[..]
        && number.bytes().all(|b| b.is_ascii_digit())
    {
        parts.drain(..3);
    }
    parts.join("/")
}
